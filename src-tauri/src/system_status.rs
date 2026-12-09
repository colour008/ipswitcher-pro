//! 本机系统状态和网络套接字统计采集。
//!
//! 后台线程按固定周期采样并写入共享缓存，前端命令直接读缓存快照，
//! 不在 invoke 路径上做系统调用，避免阻塞 UI 线程。

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::State;

/// 单个磁盘分区占用快照。
#[derive(Default, Clone, Serialize)]
pub struct DiskUsage {
    name: String,
    used: u64,
    total: u64,
}

#[derive(Default, Clone, Serialize)]
pub struct SocketCounts {
    tcp_established: Option<u64>,
    udp_endpoints: Option<u64>,
    sampled_at_ms: Option<u64>,
}

/// 本机系统状态快照（序列化给前端侧边栏监控卡）。
#[derive(Default, Clone, Serialize)]
pub struct SystemStatus {
    host_name: String,
    os_name: String,
    /// 系统代际：`win11` / `win10`，供前端选择对应 Windows 图标
    os_family: String,
    cpu_usage: f32,
    /// CPU 型号名称；读取不到时为空串
    cpu_name: String,
    mem_used: u64,
    mem_total: u64,
    /// 显卡型号名称；读取不到时为空串
    gpu_name: String,
    /// GPU 3D 引擎聚合占用率（0~100）
    gpu_usage: f32,
    disks: Vec<DiskUsage>,
}

/// 共享状态：最近一次快照 + 采集开关 + 运行态激活标志。
/// 开关关闭或窗口不可见（最小化/隐藏）时后台线程不做任何系统调用，仅空转等待，降低 CPU 占用。
#[derive(Default)]
pub struct SystemStatusState {
    pub snapshot: Mutex<SystemStatus>,
    /// 用户在设置页的采集开关（持久化）
    pub enabled: AtomicBool,
    /// 运行态：主窗口可见且未最小化时为 true，跟随前端可见性临时切换
    pub active: AtomicBool,
}

pub type SystemStatusCache = Arc<SystemStatusState>;

#[cfg(windows)]
mod win {
    use super::{DiskUsage, SocketCounts, SystemStatus};
    use std::ffi::c_void;
    use std::mem::{offset_of, size_of};
    use std::os::windows::ffi::OsStringExt;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, FILETIME, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_TCP_STATE_ESTAB,
        TCP_TABLE_OWNER_PID_CONNECTIONS, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
    };
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhOpenQueryW, PdhRemoveCounter,
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_DOUBLE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    };
    use windows_sys::Win32::System::SystemInformation::{
        GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    use windows_sys::Win32::System::WindowsProgramming::{
        GetComputerNameW, DRIVE_FIXED, DRIVE_REMOVABLE,
    };

    fn filetime_to_u64(ft: &FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    fn computer_name() -> String {
        let mut buf = [0u16; 256];
        let mut size = buf.len() as u32;
        // SAFETY: buf 容量由 size 限定，GetComputerNameW 不会越界写入
        let ok = unsafe { GetComputerNameW(buf.as_mut_ptr(), &mut size) };
        if ok == 0 {
            return String::new();
        }
        std::ffi::OsString::from_wide(&buf[..size as usize])
            .to_string_lossy()
            .into_owned()
    }

    /// 读取注册表中的系统版本信息，返回 (友好名, 代际)。
    fn os_info() -> (String, String) {
        use winreg::{enums::{HKEY_LOCAL_MACHINE, KEY_READ}, RegKey};

        let key = match RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ)
        {
            Ok(k) => k,
            Err(_) => return ("Windows".to_string(), "win10".to_string()),
        };

        let product: String = key.get_value::<String, _>("ProductName").unwrap_or_default();
        let display: String = key.get_value::<String, _>("DisplayVersion").unwrap_or_default();
        let build: u32 = key.get_value::<u32, _>("CurrentBuildNumber")
            .ok()
            .or_else(|| {
                key.get_value::<String, _>("CurrentBuildNumber")
                    .ok()
                    .and_then(|s| s.parse().ok())
            })
            .unwrap_or(0);

        let family = if build >= 22000 { "win11" } else { "win10" };

        // ProductName 在 Win11 上仍可能标注为 "Windows 10"，按内部版本号纠正前缀
        let mut name = product.trim().to_string();
        if family == "win11" {
            name = name.replacen("Windows 10", "Windows 11", 1);
        }
        let name = if display.trim().is_empty() {
            name
        } else {
            format!("{name} ({})", display.trim())
        };
        (name, family.to_string())
    }

    /// CPU 两次采样之间的时间戳基线。
    pub(crate) struct CpuSample {
        idle: u64,
        kernel: u64,
        user: u64,
        has_prev: bool,
    }

    impl Default for CpuSample {
        fn default() -> Self {
            Self { idle: 0, kernel: 0, user: 0, has_prev: false }
        }
    }

    /// 读取一次系统时间计数；与上一次采样差值计算 CPU 占用率（0~100）。
    pub(crate) fn sample_cpu(prev: &mut CpuSample) -> f32 {
        let mut idle = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        // SAFETY: 三个出参均为有效可写的 FILETIME 指针
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return 0.0;
        }
        let idle = filetime_to_u64(&idle);
        let kernel = filetime_to_u64(&kernel);
        let user = filetime_to_u64(&user);

        if !prev.has_prev {
            *prev = CpuSample { idle, kernel, user, has_prev: true };
            return 0.0;
        }

        let idle_delta = idle - prev.idle;
        let total_delta = (kernel + user) - (prev.kernel + prev.user);
        *prev = CpuSample { idle, kernel, user, has_prev: true };

        if total_delta == 0 {
            return 0.0;
        }
        let usage = (1.0 - (idle_delta as f64 / total_delta as f64)).clamp(0.0, 1.0);
        (usage * 100.0) as f32
    }

    fn sample_memory() -> (u64, u64) {
        let mut stat = MEMORYSTATUSEX::default();
        stat.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: stat 为有效可写结构体，长度字段已设置
        let ok = unsafe { GlobalMemoryStatusEx(&mut stat) };
        if ok == 0 {
            return (0, 0);
        }
        let used = stat.ullTotalPhys.saturating_sub(stat.ullAvailPhys);
        (used, stat.ullTotalPhys)
    }

    /// GPU 占用率采集：基于 PDH 性能计数器（任务管理器同源），聚合所有 3D 引擎实例。
    pub(crate) struct GpuMonitor {
        query: PDH_HQUERY,
        counter: PDH_HCOUNTER,
        ready: bool,
    }

    impl GpuMonitor {
        pub(crate) fn new() -> Self {
            let mut query: PDH_HQUERY = std::ptr::null_mut();
            let mut counter: PDH_HCOUNTER = std::ptr::null_mut();
            let path: Vec<u16> = "\\GPU Engine(*engtype_3D)\\Utilization Percentage"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: path 以 NUL 结尾；query/counter 出参指针有效
            let ready = unsafe {
                PdhOpenQueryW(std::ptr::null(), 0, &mut query) == 0
                    && PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) == 0
            };
            Self { query, counter, ready }
        }

        fn sample(&mut self) -> f32 {
            if !self.ready {
                return 0.0;
            }
            // SAFETY: query 为有效句柄
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return 0.0;
            }
            let mut buf_size: u32 = 0;
            let mut count: u32 = 0;
            // 先查询实例数组所需缓冲区大小（buf_size 为含实例名的总字节数）
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut count,
                    std::ptr::null_mut(),
                )
            };
            if status != PDH_MORE_DATA || count == 0 || buf_size == 0 {
                return 0.0;
            }
            // 按 PDH 返回的总字节数向上取整分配结构数组，兼顾对齐与实例名空间
            let item_size = core::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let cap = (buf_size as usize + item_size - 1) / item_size;
            let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
                vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); cap];
            let items_ptr = items.as_mut_ptr();
            // SAFETY: items 容量字节数 >= buf_size，FFI 按 count 写入实例项
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut count,
                    items_ptr,
                )
            };
            if status != 0 {
                return 0.0;
            }
            let mut sum = 0.0f64;
            for i in 0..count as usize {
                let item = unsafe { &*items_ptr.add(i) };
                let cs = item.FmtValue.CStatus;
                if cs == PDH_CSTATUS_VALID_DATA || cs == PDH_CSTATUS_NEW_DATA {
                    sum += unsafe { item.FmtValue.Anonymous.doubleValue };
                }
            }
            sum.clamp(0.0, 100.0) as f32
        }
    }

    impl Drop for GpuMonitor {
        fn drop(&mut self) {
            if !self.ready {
                return;
            }
            unsafe {
                PdhRemoveCounter(self.counter);
                PdhCloseQuery(self.query);
            }
        }
    }

    /// 读取注册表中的 CPU 型号名称（ProcessorNameString）。
    fn cpu_name() -> String {
        use winreg::{enums::{HKEY_LOCAL_MACHINE, KEY_READ}, RegKey};
        let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", KEY_READ)
        else {
            return String::new();
        };
        let name = key.get_value::<String, _>("ProcessorNameString").unwrap_or_default();
        // 压缩内部连续空白并去除首尾空格
        name.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// 读取注册表中首个显示适配器的型号描述。
    fn gpu_name() -> String {
        use winreg::{enums::{HKEY_LOCAL_MACHINE, KEY_READ}, RegKey};
        let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(class, KEY_READ)
        else {
            return String::new();
        };
        for sub in root.enum_keys().flatten() {
            if let Ok(k) = root.open_subkey_with_flags(&sub, KEY_READ) {
                let desc = k.get_value::<String, _>("DriverDesc").unwrap_or_default();
                let desc = desc.trim().to_string();
                if !desc.is_empty() {
                    return desc;
                }
            }
        }
        String::new()
    }

    /// 枚举本地固定盘与可移动盘（U 盘 / 移动硬盘），返回各分区占用；
    /// 网络盘、光驱、RAM 盘等不纳入。
    fn sample_disks() -> Vec<DiskUsage> {
        // SAFETY: GetLogicalDrives 无出参，返回盘符位掩码
        let mask = unsafe { GetLogicalDrives() };
        let mut disks = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            // SAFETY: root 以 NUL 结尾，路径指针有效
            let drive_type = unsafe { GetDriveTypeW(root.as_ptr()) };
            if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE {
                continue;
            }
            let mut free_avail: u64 = 0;
            let mut total: u64 = 0;
            let mut total_free: u64 = 0;
            // SAFETY: 三个出参均为有效 u64 指针
            let ok = unsafe {
                GetDiskFreeSpaceExW(root.as_ptr(), &mut free_avail, &mut total, &mut total_free)
            };
            if ok == 0 || total == 0 {
                continue;
            }
            let used = total.saturating_sub(total_free);
            disks.push(DiskUsage {
                name: format!("{letter}:"),
                used,
                total,
            });
        }
        disks
    }

    // 四张表顺序读取，共用一块按 DWORD 对齐的缓冲区。
    fn socket_table(
        buffer: &mut Vec<u32>,
        query: impl Fn(*mut c_void, &mut u32) -> u32,
    ) -> Option<&[u32]> {
        let word_size = size_of::<u32>();
        for _ in 0..3 {
            let capacity_bytes = buffer.len() * word_size;
            let mut bytes = u32::try_from(capacity_bytes).ok()?;
            let ptr = if buffer.is_empty() {
                std::ptr::null_mut()
            } else {
                buffer.as_mut_ptr().cast()
            };
            match query(ptr, &mut bytes) {
                NO_ERROR => return buffer.get(..bytes as usize / word_size),
                ERROR_INSUFFICIENT_BUFFER if bytes as usize > capacity_bytes => {
                    let words = (bytes as usize).div_ceil(word_size);
                    buffer.try_reserve_exact(words - buffer.len()).ok()?;
                    buffer.resize(words, 0);
                }
                _ => return None,
            }
        }
        None
    }

    fn tcp_established(buffer: &mut Vec<u32>, family: u32) -> Option<u64> {
        let table = socket_table(buffer, |ptr, bytes| {
            // SAFETY: socket_table 提供系统 API 所需的对齐缓冲区、字节长度或空指针。
            unsafe { GetExtendedTcpTable(ptr, bytes, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) }
        })?;
        let (rows_offset, row_size, state_offset) = if family == u32::from(AF_INET) {
            (
                offset_of!(MIB_TCPTABLE_OWNER_PID, table),
                size_of::<MIB_TCPROW_OWNER_PID>(),
                offset_of!(MIB_TCPROW_OWNER_PID, dwState),
            )
        } else {
            (
                offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
                size_of::<MIB_TCP6ROW_OWNER_PID>(),
                offset_of!(MIB_TCP6ROW_OWNER_PID, dwState),
            )
        };
        let word_size = size_of::<u32>();
        let rows = *table.first()? as usize;
        let row_words = row_size / word_size;
        let start = rows_offset / word_size;
        let end = start.checked_add(rows.checked_mul(row_words)?)?;
        let state_word = state_offset / word_size;
        let count = table.get(start..end)?
            .chunks_exact(row_words)
            .filter(|row| row[state_word] == MIB_TCP_STATE_ESTAB as u32)
            .count();
        Some(count as u64)
    }

    fn udp_endpoints(buffer: &mut Vec<u32>, family: u32) -> Option<u64> {
        let table = socket_table(buffer, |ptr, bytes| {
            // SAFETY: socket_table 提供系统 API 所需的对齐缓冲区、字节长度或空指针。
            unsafe { GetExtendedUdpTable(ptr, bytes, 0, family, UDP_TABLE_OWNER_PID, 0) }
        })?;
        // IPv4 和 IPv6 表的首个 DWORD 都是本地端点数。
        table.first().copied().map(u64::from)
    }

    pub(super) fn sample_sockets(buffer: &mut Vec<u32>) -> SocketCounts {
        let tcp_v4 = tcp_established(buffer, AF_INET.into());
        let tcp_v6 = tcp_established(buffer, AF_INET6.into());
        let udp_v4 = udp_endpoints(buffer, AF_INET.into());
        let udp_v6 = udp_endpoints(buffer, AF_INET6.into());
        SocketCounts {
            tcp_established: tcp_v4.zip(tcp_v6).map(|(v4, v6)| v4 + v6),
            udp_endpoints: udp_v4.zip(udp_v6).map(|(v4, v6)| v4 + v6),
            sampled_at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok()),
        }
    }

    /// 执行一轮完整采样，写入快照。
    pub(crate) fn snapshot(cpu: &mut CpuSample, gpu: &mut GpuMonitor) -> SystemStatus {
        static IDENTITY: std::sync::OnceLock<SystemStatus> = std::sync::OnceLock::new();
        let identity = IDENTITY.get_or_init(|| {
            let (os_name, os_family) = os_info();
            SystemStatus {
                host_name: computer_name(),
                os_name,
                os_family,
                cpu_name: cpu_name(),
                gpu_name: gpu_name(),
                ..SystemStatus::default()
            }
        });
        let cpu_usage = sample_cpu(cpu);
        let (mem_used, mem_total) = sample_memory();
        let disks = sample_disks();
        let gpu_usage = gpu.sample();
        SystemStatus {
            cpu_usage,
            mem_used,
            mem_total,
            gpu_usage,
            disks,
            ..identity.clone()
        }
    }
}

/// 启动后台采样线程，周期刷新共享缓存。开关关闭时空转等待，不执行采样。
pub fn spawn_system_monitor(cache: SystemStatusCache) {
    #[cfg(windows)]
    {
        std::thread::spawn(move || {
            let mut cpu = win::CpuSample::default();
            let mut gpu = win::GpuMonitor::new();
            loop {
                if !cache.enabled.load(Ordering::Relaxed)
                    || !cache.active.load(Ordering::Relaxed)
                {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
                // CPU 占用需要两次采样之间的差值：先取基线，间隔后再算占用
                win::sample_cpu(&mut cpu);
                std::thread::sleep(Duration::from_millis(400));
                if !cache.enabled.load(Ordering::Relaxed)
                    || !cache.active.load(Ordering::Relaxed)
                {
                    continue;
                }
                let snapshot = win::snapshot(&mut cpu, &mut gpu);
                if let Ok(mut guard) = cache.snapshot.lock() {
                    *guard = snapshot;
                }
                std::thread::sleep(Duration::from_millis(1600));
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = cache;
    }
}

/// 读取最近一次采样的系统状态快照。
#[tauri::command]
pub fn get_system_status(cache: State<'_, SystemStatusCache>) -> SystemStatus {
    cache.snapshot.lock().map(|guard| guard.clone()).unwrap_or_default()
}

#[tauri::command]
pub async fn get_socket_counts() -> SocketCounts {
    #[cfg(windows)]
    {
        static BUFFER: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        BUFFER.lock()
            .map(|mut buffer| win::sample_sockets(&mut buffer))
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    SocketCounts::default()
}

/// 同步采集开关：关闭后后台线程停止系统调用，恢复后继续按周期采样。
pub fn set_enabled(cache: &SystemStatusCache, enabled: bool) {
    cache.enabled.store(enabled, Ordering::Relaxed);
}

/// 同步运行态激活：主窗口最小化/隐藏时置 false，后台线程暂停采样；可见时置 true 恢复。
pub fn set_active(cache: &SystemStatusCache, active: bool) {
    cache.active.store(active, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_system_status_active(cache: State<'_, SystemStatusCache>, active: bool) {
    set_active(&cache, active);
}
