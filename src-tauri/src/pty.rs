//! ConPTY 交互式终端会话。
//!
//! 为诊断页提供可输入、可补全、会话内目录与环境设置延续的真终端：
//! 后端通过 Windows 伪控制台启动交互式 CMD，前端 xterm.js 订阅 `pty-output`
//! 事件，按键内容经 `pty-write` 回流到伪控制台；尺寸变化经 `pty-resize` 同步。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use crate::encoding::decode_bytes;

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::thread::JoinHandle;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
#[cfg(windows)]
use windows_sys::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
#[cfg(windows)]
use windows_sys::Win32::System::Pipes::CreatePipe;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTUPINFOEXW, STARTUPINFOW,
    TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
#[cfg(windows)]
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};

/// 交互式终端会话登记，按 `pty_id` 隔离。
static PTYS: OnceLock<Mutex<HashMap<String, PtySession>>> = OnceLock::new();

fn ptys() -> &'static Mutex<HashMap<String, PtySession>> {
    PTYS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(windows)]
struct PtySession {
    hpcon: HPCON,
    /// 写入伪控制台（子进程 stdin），存句柄原始值便于跨线程持有。
    in_write: usize,
    /// 从伪控制台读取（子进程 stdout/stderr）。
    out_read: usize,
    h_process: usize,
    h_thread: usize,
    /// 交互式 shell 自身进程 ID，用于枚举其后代命令进程。
    pid: u32,
    reader: Option<JoinHandle<()>>,
}

/// 启动一个交互式 CMD 伪控制台会话。
#[tauri::command]
pub fn pty_start(app: AppHandle, pty_id: String, cols: u16, rows: u16) -> Result<(), String> {
    #[cfg(windows)]
    {
        unsafe { create_session(&app, &pty_id, cols, rows) }
    }
    #[cfg(not(windows))]
    {
        let _ = (&app, &pty_id, cols, rows);
        Err("当前平台不支持终端会话".to_string())
    }
}

#[cfg(windows)]
unsafe fn create_session(
    app: &AppHandle,
    pty_id: &str,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };

    let mut h_in_read: HANDLE = std::ptr::null_mut();
    let mut h_in_write: HANDLE = std::ptr::null_mut();
    let mut h_out_read: HANDLE = std::ptr::null_mut();
    let mut h_out_write: HANDLE = std::ptr::null_mut();

    if CreatePipe(&mut h_in_read, &mut h_in_write, &sa, 0) == 0 {
        return Err("创建终端输入管道失败".to_string());
    }
    if CreatePipe(&mut h_out_read, &mut h_out_write, &sa, 0) == 0 {
        CloseHandle(h_in_read);
        CloseHandle(h_in_write);
        return Err("创建终端输出管道失败".to_string());
    }

    let mut hpcon: HPCON = 0;
    let coord = COORD {
        X: cols as i16,
        Y: rows as i16,
    };
    let hr = CreatePseudoConsole(coord, h_in_read, h_out_write, 0, &mut hpcon);
    if (hr as u32) & 0x8000_0000 != 0 {
        let win32 = (hr as u32) & 0x0000_FFFF;
        CloseHandle(h_in_read);
        CloseHandle(h_in_write);
        CloseHandle(h_out_read);
        CloseHandle(h_out_write);
        return Err(format!(
            "创建伪控制台失败：HRESULT {hr:#x}（Win32 错误码 {win32}）"
        ));
    }

    // 初始化进程属性列表，把伪控制台句柄绑定给新进程。
    let mut list_size: usize = 0;
    InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut list_size);
    let mut attr_list: Vec<u8> = vec![0u8; list_size];
    if InitializeProcThreadAttributeList(attr_list.as_mut_ptr() as _, 1, 0, &mut list_size) == 0 {
        ClosePseudoConsole(hpcon);
        CloseHandle(h_in_read);
        CloseHandle(h_in_write);
        CloseHandle(h_out_read);
        CloseHandle(h_out_write);
        return Err("初始化进程属性列表失败".to_string());
    }
    UpdateProcThreadAttribute(
        attr_list.as_mut_ptr() as _,
        0,
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
        hpcon as usize as *const c_void,
        std::mem::size_of::<HPCON>(),
        std::ptr::null_mut(),
        std::ptr::null(),
    );

    let mut startup_info = std::mem::zeroed::<STARTUPINFOW>();
    startup_info.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    let startup_ex = STARTUPINFOEXW {
        StartupInfo: startup_info,
        lpAttributeList: attr_list.as_mut_ptr() as _,
    };

    // `cmd.exe /k`：启动后保留交互式会话，退出后终端仍可重启。
    let mut cmd_line: Vec<u16> = "cmd.exe /k\0".encode_utf16().collect();
    let mut pi = PROCESS_INFORMATION {
        hProcess: std::ptr::null_mut(),
        hThread: std::ptr::null_mut(),
        dwProcessId: 0,
        dwThreadId: 0,
    };

    // 继承应用进程的当前工作目录；取不到或目录不可访问时回退到用户主目录。
    let start_dir = std::env::current_dir()
        .ok()
        .filter(|path| path.is_dir())
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_dir())
        })
        .map(|path| {
            path.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        });

    let ok = CreateProcessW(
        std::ptr::null(),
        cmd_line.as_mut_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        0,
        EXTENDED_STARTUPINFO_PRESENT,
        std::ptr::null(),
        start_dir.as_ref().map_or(std::ptr::null(), |dir| dir.as_ptr()),
        &startup_ex as *const STARTUPINFOEXW as *const STARTUPINFOW,
        &mut pi,
    );
    if ok == 0 {
        let err = GetLastError();
        DeleteProcThreadAttributeList(attr_list.as_mut_ptr() as _);
        ClosePseudoConsole(hpcon);
        CloseHandle(h_in_read);
        CloseHandle(h_in_write);
        CloseHandle(h_out_read);
        CloseHandle(h_out_write);
        return Err(format!("启动终端子进程失败（Win32 错误码 {err}）"));
    }

    // 父进程关闭已交给伪控制台持有两端的管道句柄。
    CloseHandle(h_in_read);
    CloseHandle(h_out_write);

    let app_clone = app.clone();
    let tid = pty_id.to_string();
    let out_read = h_out_read as usize;
    let h_process = pi.hProcess as usize;
    let reader = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            let mut read: u32 = 0;
            let r = ReadFile(
                out_read as HANDLE,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            );
            if r == 0 || read == 0 {
                break;
            }
            let data = decode_bytes(&buf[..read as usize]);
            let _ = app_clone.emit_to(
                "main",
                "pty-output",
                serde_json::json!({ "pty_id": tid, "data": data }),
            );
        }
        let mut code: u32 = 1;
        GetExitCodeProcess(h_process as HANDLE, &mut code);
        let _ = app_clone.emit_to(
            "main",
            "pty-exit",
            serde_json::json!({ "pty_id": tid, "code": code }),
        );
    });

    DeleteProcThreadAttributeList(attr_list.as_mut_ptr() as _);

    // 同 id 旧会话先摘除并在后台回收，避免直接覆盖登记造成伪控制台、管道句柄与子进程泄漏。
    if let Some(old) = ptys().lock().unwrap().remove(pty_id) {
        tauri::async_runtime::spawn_blocking(move || unsafe { close_session(old) });
    }

    ptys().lock().unwrap().insert(
        pty_id.to_string(),
        PtySession {
            hpcon,
            in_write: h_in_write as usize,
            out_read,
            h_process,
            h_thread: pi.hThread as usize,
            pid: pi.dwProcessId,
            reader: Some(reader),
        },
    );
    Ok(())
}

/// 把前端键入的内容写入伪控制台 stdin。
#[tauri::command]
pub fn pty_write(pty_id: String, data: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        let sessions = ptys().lock().unwrap();
        let Some(session) = sessions.get(&pty_id) else {
            return Ok(());
        };
        unsafe {
            let bytes = data.as_bytes();
            let mut written: u32 = 0;
            WriteFile(
                session.in_write as HANDLE,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (pty_id, data);
    }
    Ok(())
}

/// 同步终端尺寸（列、行）到伪控制台。
#[tauri::command]
pub fn pty_resize(pty_id: String, cols: u16, rows: u16) -> Result<(), String> {
    #[cfg(windows)]
    {
        let sessions = ptys().lock().unwrap();
        let Some(session) = sessions.get(&pty_id) else {
            return Ok(());
        };
        unsafe {
            ResizePseudoConsole(
                session.hpcon,
                COORD {
                    X: cols as i16,
                    Y: rows as i16,
                },
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (pty_id, cols, rows);
    }
    Ok(())
}

/// 终止会话：先从注册表移除，后台回收，避免阻塞界面的重启请求。
#[tauri::command]
pub fn pty_stop(pty_id: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        let session = ptys().lock().unwrap().remove(&pty_id);
        if let Some(session) = session {
            tauri::async_runtime::spawn_blocking(move || unsafe { close_session(session) });
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pty_id;
    }
    Ok(())
}

/// 查询会话 shell 是否仍有存活的后代进程（即命令是否还在运行）。
/// 枚举系统进程并沿父进程链向上追溯，存在最终归属于该 shell 的进程即视为在跑。
/// 枚举失败时保守返回 true（保持执行中），避免误判命令结束。
#[tauri::command]
pub fn pty_has_child(pty_id: String) -> Result<bool, String> {
    #[cfg(windows)]
    {
        let shell_pid = {
            let sessions = ptys().lock().unwrap();
            sessions.get(&pty_id).map(|s| s.pid)
        };
        let Some(shell_pid) = shell_pid else {
            return Ok(false);
        };
        if shell_pid == 0 {
            return Ok(false);
        }
        Ok(unsafe { has_descendant(shell_pid) })
    }
    #[cfg(not(windows))]
    {
        let _ = pty_id;
        Ok(false)
    }
}

#[cfg(windows)]
unsafe fn has_descendant(shell_pid: u32) -> bool {
    use std::collections::HashMap;

    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap.is_null() || snap == (-1isize as HANDLE) {
        return true;
    }

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..std::mem::zeroed()
    };
    let mut parents: HashMap<u32, u32> = HashMap::new();

    let mut ok = Process32FirstW(snap, &mut entry);
    while ok != 0 {
        parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
        ok = Process32NextW(snap, &mut entry);
    }
    let _ = CloseHandle(snap);

    for (&pid, &ppid) in &parents {
        if pid == shell_pid {
            continue;
        }
        let mut cur = ppid;
        let mut guard = 0u32;
        loop {
            if cur == shell_pid {
                return true;
            }
            if cur == 0 {
                break;
            }
            match parents.get(&cur) {
                Some(&parent) => cur = parent,
                None => break,
            }
            guard += 1;
            if guard > 64 {
                break;
            }
        }
    }
    false
}

#[cfg(windows)]
unsafe fn close_session(mut session: PtySession) {
    if session.h_process != 0 {
        TerminateProcess(session.h_process as HANDLE, 1);
    }
    if session.in_write != 0 {
        CloseHandle(session.in_write as HANDLE);
    }
    // ClosePseudoConsole 会关闭输出写端；此时必须让 reader 继续排空管道。
    // 先 join 会让 reader 永远卡在 ReadFile，导致重启时整个窗口未响应。
    if session.hpcon != 0 {
        ClosePseudoConsole(session.hpcon);
    }
    if session.h_process != 0 {
        WaitForSingleObject(session.h_process as HANDLE, 2000);
    }
    if let Some(reader) = session.reader.take() {
        let _ = reader.join();
    }
    if session.h_process != 0 {
        CloseHandle(session.h_process as HANDLE);
    }
    if session.h_thread != 0 {
        CloseHandle(session.h_thread as HANDLE);
    }
    if session.out_read != 0 {
        CloseHandle(session.out_read as HANDLE);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn stopping_session_does_not_wait_for_reader_on_command_thread() {
        let id = format!("pty-stop-test-{}", std::process::id());
        let (release_reader, wait_for_release) = mpsc::channel::<()>();
        let reader = std::thread::spawn(move || {
            let _ = wait_for_release.recv();
        });
        ptys().lock().unwrap().insert(
            id.clone(),
            PtySession {
                hpcon: 0,
                in_write: 0,
                out_read: 0,
                h_process: 0,
                h_thread: 0,
                pid: 0,
                reader: Some(reader),
            },
        );

        let (done, stopped) = mpsc::channel();
        let caller = std::thread::spawn(move || {
            let _ = done.send(pty_stop(id));
        });
        let result = stopped.recv_timeout(Duration::from_millis(500));
        drop(release_reader);
        caller.join().unwrap();
        assert!(result.unwrap().is_ok());
    }

    #[test]
    fn closing_pseudoconsole_unblocks_output_reader() {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        let mut in_read: HANDLE = std::ptr::null_mut();
        let mut in_write: HANDLE = std::ptr::null_mut();
        let mut out_read: HANDLE = std::ptr::null_mut();
        let mut out_write: HANDLE = std::ptr::null_mut();
        let mut hpcon: HPCON = 0;
        unsafe {
            assert_ne!(CreatePipe(&mut in_read, &mut in_write, &sa, 0), 0);
            assert_ne!(CreatePipe(&mut out_read, &mut out_write, &sa, 0), 0);
            assert_eq!(
                CreatePseudoConsole(COORD { X: 80, Y: 24 }, in_read, out_write, 0, &mut hpcon),
                0
            );
            CloseHandle(in_read);
            CloseHandle(out_write);
        }

        let read_handle = out_read as usize;
        let reader = std::thread::spawn(move || unsafe {
            let mut buf = [0u8; 256];
            let mut read = 0;
            while ReadFile(
                read_handle as HANDLE,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            ) != 0 && read != 0
            {}
        });
        let session = PtySession {
            hpcon,
            in_write: in_write as usize,
            out_read: read_handle,
            h_process: 0,
            h_thread: 0,
            pid: 0,
            reader: Some(reader),
        };
        let (done, closed) = mpsc::channel();
        std::thread::spawn(move || {
            unsafe { close_session(session) };
            let _ = done.send(());
        });
        assert!(closed.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
