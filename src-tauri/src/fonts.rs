//! 系统已安装字体枚举，供诊断终端选择字体（含 Nerd Font，保证 Oh My Posh 图标完整显示）。

#[cfg(windows)]
use std::collections::HashSet;

#[cfg(windows)]
use windows_sys::Win32::Foundation::LPARAM;
#[cfg(windows)]
use windows_sys::Win32::Graphics::Gdi::{
    CreateDCW, DeleteDC, EnumFontFamiliesExW, DEFAULT_CHARSET, LOGFONTW, TEXTMETRICW,
};

/// 从以 NUL 结尾的 u16 数组取出字体族名。
#[cfg(windows)]
fn face_name(name: &[u16; 32]) -> String {
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    String::from_utf16_lossy(&name[..end]).trim().to_string()
}

/// GDI 字体枚举回调：把每个字体族名收集到 lparam 指向的 Vec。
#[cfg(windows)]
unsafe extern "system" fn enum_font_proc(
    logfont: *const LOGFONTW,
    _text_metric: *const TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    let fonts = &mut *(lparam as *mut Vec<String>);
    if let Some(lf) = logfont.as_ref() {
        let name = face_name(&lf.lfFaceName);
        // 过滤以 @ 开头的竖排（横向旋转）字体，终端用不到。
        if !name.is_empty() && !name.starts_with('@') {
            fonts.push(name);
        }
    }
    1 // 继续枚举
}

/// 列出系统当前已安装的全部字体族名（去重、按名称排序）。
#[tauri::command]
pub fn list_system_fonts() -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        let display: Vec<u16> = "DISPLAY\0".encode_utf16().collect();
        let hdc = unsafe { CreateDCW(display.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null()) };
        if hdc.is_null() {
            return Err("无法获取显示设备上下文以枚举字体".to_string());
        }

        let mut fonts: Vec<String> = Vec::new();
        let mut logfont: LOGFONTW = unsafe { std::mem::zeroed() };
        logfont.lfCharSet = DEFAULT_CHARSET;

        let result = unsafe {
            EnumFontFamiliesExW(
                hdc,
                &logfont,
                Some(enum_font_proc),
                &mut fonts as *mut Vec<String> as LPARAM,
                0,
            )
        };
        unsafe { DeleteDC(hdc) };

        if result == 0 {
            return Err("枚举系统字体失败".to_string());
        }

        let mut seen = HashSet::new();
        let mut fonts: Vec<String> = fonts
            .into_iter()
            .filter(|name| seen.insert(name.clone()))
            .collect();
        fonts.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        Ok(fonts)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}
