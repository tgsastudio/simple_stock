//! Win32 工具函式與數值格式化輔助模組
//! 提供 UTF-16 字串轉換、GDI 色彩轉換、螢幕邊界查詢、Windows 11 深色標題列、瀏覽器開啟與千分位格式化。

use crate::i18n::Lang;
use std::ptr;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_CALCRECT, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DrawTextW, FF_DONTCARE, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, GetMonitorInfoW, HDC, HFONT, HGDIOBJ, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow, OUT_DEFAULT_PRECIS,
    SelectObject, SetTextColor,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetLastActivePopup, GetSystemMetrics, GetWindowRect, IsIconic, IsWindow, IsZoomed,
    SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
};

/// 將 Rust `&str` 轉換為以 `\0` 結尾的 Windows UTF-16 寬字串
pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 組合 Win32 GDI `COLORREF`（格式為 `0x00BBGGRR`）
#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// 查詢目前 Windows 虛擬螢幕的可視邊界 `(x, y, width, height)`（支援多螢幕）
pub fn virtual_screen_bounds() -> (i32, i32, i32, i32) {
    unsafe {
        let x = GetSystemMetrics(76); // SM_XVIRTUALSCREEN
        let y = GetSystemMetrics(77); // SM_YVIRTUALSCREEN
        let w = GetSystemMetrics(78).max(800); // SM_CXVIRTUALSCREEN
        let h = GetSystemMetrics(79).max(600); // SM_CYVIRTUALSCREEN
        (x, y, w, h)
    }
}

unsafe fn work_area_from_monitor(hmon: HMONITOR) -> Option<(i32, i32, i32, i32)> {
    if hmon.is_null() {
        return None;
    }
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(hmon, &mut mi) } != 0 {
        let r: RECT = mi.rcWork;
        let w = (r.right - r.left).max(400);
        let h = (r.bottom - r.top).max(300);
        Some((r.left, r.top, w, h))
    } else {
        None
    }
}

/// 查詢指定視窗所在螢幕的可用工作區 `(x, y, width, height)`（自動扣除 Windows 工作列）
pub fn monitor_work_area(hwnd: HWND) -> (i32, i32, i32, i32) {
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    unsafe { work_area_from_monitor(hmon) }.unwrap_or_else(virtual_screen_bounds)
}

/// 判斷視窗矩形 `(x, y, w, h)` 是否已偏離工作區 `(wa_x, wa_y, wa_w, wa_h)`（可視重疊不足 80×40 px），
/// 若已偏離則回傳夾回工作區內的新 `(x, y)`，否則回傳 `None`。
pub fn clamp_window_to_work_area(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    work_area: (i32, i32, i32, i32),
) -> Option<(i32, i32)> {
    let (wa_x, wa_y, wa_w, wa_h) = work_area;
    let ov_w = ((x.saturating_add(w)).min(wa_x.saturating_add(wa_w)) - x.max(wa_x)).max(0);
    let ov_h = ((y.saturating_add(h)).min(wa_y.saturating_add(wa_h)) - y.max(wa_y)).max(0);
    if ov_w >= w.min(80) && ov_h >= h.min(40) && y >= wa_y - 40 {
        return None;
    }
    let max_x = (wa_x + wa_w - w).max(wa_x);
    let max_y = (wa_y + wa_h - h).max(wa_y);
    Some((x.clamp(wa_x, max_x), y.clamp(wa_y, max_y)))
}

/// 若視窗已偏離所在螢幕工作區（如外接螢幕拔除或休眠喚醒後），將其夾回可視工作區內並回傳 `true`
pub fn ensure_window_on_screen(hwnd: HWND) -> bool {
    if hwnd.is_null()
        || unsafe { IsWindow(hwnd) == 0 || IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 }
    {
        return false;
    }
    let mut r: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return false;
    }
    let w = (r.right - r.left).max(1);
    let h = (r.bottom - r.top).max(1);
    let work_area = unsafe {
        let hmon = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        work_area_from_monitor(hmon)
    }
    .unwrap_or_else(|| monitor_work_area(hwnd));
    if let Some((nx, ny)) = clamp_window_to_work_area(r.left, r.top, w, h, work_area)
        && (nx, ny) != (r.left, r.top)
    {
        unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                nx,
                ny,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        return true;
    }
    false
}

/// 確保主視窗及其作用中模態彈出視窗皆位於可視工作區內
pub fn ensure_window_and_popup_on_screen(hwnd: HWND) {
    ensure_window_on_screen(hwnd);
    let popup = unsafe { GetLastActivePopup(hwnd) };
    if !popup.is_null() && popup != hwnd && unsafe { IsWindow(popup) != 0 } {
        ensure_window_on_screen(popup);
    }
}

/// 依語系選用 Windows 內建原生 UI 字型，避免非繁中系統字型回退或英日文字寬過寬
pub fn ui_font_face(lang: crate::i18n::Lang) -> &'static str {
    match lang {
        crate::i18n::Lang::ZhTw => "Microsoft JhengHei UI",
        crate::i18n::Lang::ZhCn => "Microsoft YaHei UI",
        crate::i18n::Lang::Ja => "Yu Gothic UI",
        crate::i18n::Lang::En => "Segoe UI",
    }
}

/// 建立指定語系的 Windows 內建 ClearType UI 字型（零額外字型檔記憶體）
pub fn create_ui_font_for_lang(lang: crate::i18n::Lang, height_px: i32, weight: u32) -> HFONT {
    let face = to_wide(ui_font_face(lang));
    unsafe {
        CreateFontW(
            -height_px,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

pub fn font_regular_for_lang(lang: crate::i18n::Lang, height_px: i32) -> HFONT {
    create_ui_font_for_lang(lang, height_px, FW_NORMAL)
}

pub fn font_semibold_for_lang(lang: crate::i18n::Lang, height_px: i32) -> HFONT {
    create_ui_font_for_lang(lang, height_px, FW_SEMIBOLD)
}

pub fn font_bold_for_lang(lang: crate::i18n::Lang, height_px: i32) -> HFONT {
    create_ui_font_for_lang(lang, height_px, FW_BOLD)
}

/// 透過 Windows DWM API 設定深色或淺色視窗標題列（Windows 10/11 支援）
pub fn apply_dark_title_bar(hwnd: HWND, dark: bool) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: HWND,
            dw_attribute: u32,
            pv_attribute: *const core::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }
    const DWMWA_USE_IMMUTABLE_DARK_MODE: u32 = 20;
    let val: i32 = if dark { 1 } else { 0 };
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMUTABLE_DARK_MODE,
            &val as *const i32 as *const core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// 檢查外部連結是否屬於允許開啟的安全協定（僅允許 `https://` 與 `ms-windows-store://`）
pub fn is_allowed_external_url(url: &str) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("ms-windows-store://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return false;
    }
    !url.chars().any(|c| {
        c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '@' | '\\')
    })
}

/// 使用預設瀏覽器或系統協定開啟指定網址；回傳 `true` 表示 `ShellExecuteW` 成功派送
pub fn open_url_in_browser(url: &str) -> bool {
    if !is_allowed_external_url(url) {
        return false;
    }
    let op = to_wide("open");
    let target = to_wide(url);
    let rc = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (rc as isize) > 32
}

/// Windows 開機自動啟動（HKCU\...\Run）登錄檔存取，查詢與寫入共用同一組宣告
mod autostart_reg {
    use super::to_wide;
    use std::ptr;

    pub type Hkey = *mut core::ffi::c_void;
    pub const HKEY_CURRENT_USER: Hkey = (-2147483647i32 as isize) as Hkey;
    pub const KEY_READ: u32 = 0x0002_0019;
    pub const KEY_SET_VALUE: u32 = 0x0002;
    pub const REG_SZ: u32 = 1;
    pub const REG_EXPAND_SZ: u32 = 2;
    pub const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;

    pub const SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    pub const VALUE_NAME: &str = "Stock TW";

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn RegOpenKeyExW(
            hkey: Hkey,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut Hkey,
        ) -> i32;
        pub fn RegQueryValueExW(
            hkey: Hkey,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        pub fn RegCreateKeyExW(
            hkey: Hkey,
            lp_sub_key: *const u16,
            reserved: u32,
            lp_class: *const u16,
            dw_options: u32,
            sam_desired: u32,
            lp_security_attributes: *const core::ffi::c_void,
            phk_result: *mut Hkey,
            lpdw_disposition: *mut u32,
        ) -> i32;
        pub fn RegSetValueExW(
            hkey: Hkey,
            lp_value_name: *const u16,
            reserved: u32,
            dw_type: u32,
            lp_data: *const u8,
            cb_data: u32,
        ) -> i32;
        pub fn RegDeleteValueW(hkey: Hkey, lp_value_name: *const u16) -> i32;
        pub fn RegCloseKey(hkey: Hkey) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32;
    }

    /// 是否以 MSIX 封裝身分執行（封裝應用程式的 HKCU Run 寫入會被虛擬化而不生效）
    pub fn is_packaged() -> bool {
        let mut len: u32 = 0;
        let rc = unsafe { GetCurrentPackageFullName(&mut len, ptr::null_mut()) };
        rc == 0 || rc == ERROR_INSUFFICIENT_BUFFER
    }

    /// 讀取目前登錄的啟動命令（未設定時回傳 `None`）
    pub fn read_command() -> Option<String> {
        let subkey = to_wide(SUBKEY);
        let val_name = to_wide(VALUE_NAME);
        unsafe {
            let mut hkey: Hkey = ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return None;
            }
            let mut val_type: u32 = 0;
            let mut cb: u32 = 0;
            let st = RegQueryValueExW(
                hkey,
                val_name.as_ptr(),
                ptr::null_mut(),
                &mut val_type,
                ptr::null_mut(),
                &mut cb,
            );
            let mut result = None;
            if st == 0 && (val_type == REG_SZ || val_type == REG_EXPAND_SZ) && cb > 2 {
                let mut buf = vec![0u16; (cb as usize).div_ceil(2) + 1];
                let mut cb2 = (buf.len() * 2) as u32;
                let st2 = RegQueryValueExW(
                    hkey,
                    val_name.as_ptr(),
                    ptr::null_mut(),
                    &mut val_type,
                    buf.as_mut_ptr() as *mut u8,
                    &mut cb2,
                );
                if st2 == 0 {
                    let n = (cb2 as usize / 2).min(buf.len());
                    let s = String::from_utf16_lossy(&buf[..n]);
                    result = Some(s.trim_end_matches('\0').to_string());
                }
            }
            RegCloseKey(hkey);
            result
        }
    }
}

fn autostart_command() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| format!("\"{}\"", p.display()))
}

/// 目前執行環境是否支援以登錄檔設定開機自動啟動（MSIX 封裝版不支援）
pub fn should_force_store_from_env(val: Option<&std::ffi::OsStr>) -> bool {
    val.is_some_and(|v| v == "1")
}

/// 統一偵測是否執行於 Microsoft Store (MSIX) 容器或透過 `STOCK_TW_FORCE_STORE=1` 模擬 Store 版
pub fn is_microsoft_store_or_forced() -> bool {
    should_force_store_from_env(std::env::var_os("STOCK_TW_FORCE_STORE").as_deref())
        || autostart_reg::is_packaged()
}

/// 判斷目前環境是否支援寫入 Windows 開機自動啟動（MSIX／Store 版不支援）
pub fn is_autostart_supported() -> bool {
    !is_microsoft_store_or_forced()
}

/// 查詢是否已啟用 Windows 開機自動啟動（讀取 HKCU\...\Run 中的 "Stock TW" 機碼）
pub fn is_windows_autostart_enabled() -> bool {
    autostart_reg::read_command().is_some()
}

/// 設定或取消 Windows 開機自動啟動；啟用時一律以目前執行檔路徑覆寫，
/// 以修正搬移安裝目錄或從開發路徑執行後遺留的失效路徑。回傳是否成功。
pub fn set_windows_autostart(enabled: bool) -> bool {
    use autostart_reg::*;
    let subkey = to_wide(SUBKEY);
    let val_name = to_wide(VALUE_NAME);
    unsafe {
        let mut hkey: Hkey = ptr::null_mut();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut hkey,
            ptr::null_mut(),
        );
        if status != 0 {
            return false;
        }
        let ok = if enabled {
            match autostart_command() {
                Some(cmd) => {
                    let data_w = to_wide(&cmd);
                    let byte_len = (data_w.len() * std::mem::size_of::<u16>()) as u32;
                    RegSetValueExW(
                        hkey,
                        val_name.as_ptr(),
                        0,
                        REG_SZ,
                        data_w.as_ptr() as *const u8,
                        byte_len,
                    ) == 0
                }
                None => false,
            }
        } else {
            let del = RegDeleteValueW(hkey, val_name.as_ptr());
            del == 0 || del == ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(hkey);
        ok
    }
}

/// 設定或解除防止系統與螢幕進入休眠（透過 Windows `SetThreadExecutionState`）
pub fn set_prevent_sleep(prevent: bool) {
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
    }
    let flags = if prevent {
        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    unsafe {
        SetThreadExecutionState(flags);
    }
}

/// 將 UTF-8 文字複製到 Windows 系統剪貼簿（CF_UNICODETEXT）；成功回傳 `true`
pub fn copy_to_clipboard(text: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_UNICODETEXT: u32 = 13;

    // 以 UTF-16 編碼並附帶字串結尾的 null 終止字元
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = (wide.len() * std::mem::size_of::<u16>()) as usize;
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let hglobal = GlobalAlloc(GMEM_MOVEABLE, byte_len);
        if hglobal.is_null() {
            CloseClipboard();
            return false;
        }
        let locked = GlobalLock(hglobal) as *mut u16;
        if locked.is_null() {
            GlobalFree(hglobal);
            CloseClipboard();
            return false;
        }
        ptr::copy_nonoverlapping(wide.as_ptr(), locked, wide.len());
        GlobalUnlock(hglobal);
        let ok = !SetClipboardData(CF_UNICODETEXT, hglobal).is_null();
        if !ok {
            GlobalFree(hglobal);
        }
        CloseClipboard();
        ok
    }
}

/// 載入應用程式正式圖示（assets/icon.ico 編入的第一個 ICON 資源），供各視窗標題列使用。
/// 回傳 HICON 的位址值（失敗時回傳 0）。
pub fn load_app_icon() -> isize {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LoadImageW};
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    // 1 = 第一個 ICON 資源；0x0000_8040 = LR_DEFAULTSIZE | LR_SHARED（注意不可用 ptr::dangling::<u16>()，其值為對齊數 2）
    unsafe {
        LoadImageW(
            hinst,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            0,
            0,
            0x0000_8040,
        ) as isize
    }
}

/// 統一漲跌顏色組合（前景文字色與膠囊／標籤淡底色）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriceColors {
    pub fg: u32,
    pub fill: u32,
}

/// 全專案淺色模式表面與對比度調色盤（單一真相來源：主視窗、詳情子視窗與所有對話框共用）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightSurfacePalette {
    pub bg: u32,
    pub card_bg: u32,
    pub card_hover: u32,
    pub card_border: u32,
    pub divider: u32,
    pub grid: u32,
    pub text_muted: u32,
    pub text_dim: u32,
    pub pill_idle: u32,
    pub pill_hover: u32,
    pub pill_active: u32,
    pub well_bg: u32,
    pub well_hover: u32,
    pub well_border: u32,
    pub well_line: u32,
    pub dlg_btn_idle: u32,
    pub dlg_btn_hover: u32,
    pub dlg_btn_pressed: u32,
    pub dlg_btn_border: u32,
    pub dlg_btn_disabled_bg: u32,
    pub dlg_btn_disabled_border: u32,
    pub dlg_btn_disabled_txt: u32,
}

/// 方案 1（柔和冷灰）淺色模式統一調色盤
pub const LIGHT_SURFACE: LightSurfacePalette = LightSurfacePalette {
    bg: rgb(235, 239, 245),
    card_bg: rgb(255, 255, 255),
    card_hover: rgb(248, 250, 254),
    card_border: rgb(210, 218, 230),
    divider: rgb(214, 221, 233),
    grid: rgb(228, 233, 241),
    text_muted: rgb(84, 94, 110),
    text_dim: rgb(122, 134, 152),
    pill_idle: rgb(223, 229, 239),
    pill_hover: rgb(212, 221, 235),
    pill_active: rgb(206, 226, 255),
    well_bg: rgb(224, 230, 240),
    well_hover: rgb(215, 223, 236),
    well_border: rgb(198, 208, 224),
    well_line: rgb(204, 213, 227),
    dlg_btn_idle: rgb(224, 230, 240),
    dlg_btn_hover: rgb(214, 222, 236),
    dlg_btn_pressed: rgb(204, 214, 230),
    dlg_btn_border: rgb(184, 196, 214),
    dlg_btn_disabled_bg: rgb(224, 229, 237),
    dlg_btn_disabled_border: rgb(200, 208, 220),
    dlg_btn_disabled_txt: rgb(138, 148, 164),
};

/// 依深／淺色主題與是否使用紅色，回傳全專案統一的漲跌前景色與淡底色
pub fn price_colors(dark: bool, use_red: bool) -> PriceColors {
    match (dark, use_red) {
        (true, true) => PriceColors {
            fg: rgb(248, 92, 92),
            fill: rgb(58, 26, 32),
        },
        (true, false) => PriceColors {
            fg: rgb(52, 211, 130),
            fill: rgb(22, 54, 38),
        },
        (false, true) => PriceColors {
            fg: rgb(205, 38, 38),
            fill: rgb(254, 226, 226),
        },
        (false, false) => PriceColors {
            fg: rgb(16, 128, 68),
            fill: rgb(220, 252, 231),
        },
    }
}

/// 依深／淺色主題與市場紅漲綠跌規則回傳漲跌／平盤前景色
pub fn price_fg_color(dark: bool, red_up: bool, change: f64) -> u32 {
    if !change.is_finite() || change.abs() < 1e-6 {
        return if dark {
            rgb(190, 195, 205)
        } else {
            rgb(80, 85, 95)
        };
    }
    let is_up = change > 0.0;
    let use_red = (is_up && red_up) || (!is_up && !red_up);
    price_colors(dark, use_red).fg
}

/// 依與 `price_fg_color` 一致的平盤門檻回傳漲跌正負號前綴（嚴格大於 `1e-6` 回傳 `"+"`，平盤／下跌／非有限值回傳 `""`）
pub fn price_change_sign(change: f64) -> &'static str {
    if change.is_finite() && change > 1e-6 {
        "+"
    } else {
        ""
    }
}

/// 將極接近零的百分比正規化為 `0.0`，避免四捨五入出現 `-0.00%`
pub fn norm_zero_pct(pct: f64) -> f64 {
    if !pct.is_finite() || pct.abs() < 0.005 {
        0.0
    } else {
        pct
    }
}

/// 全專案統一百分比格式化（自動處理 `NaN`/`Inf` 與 `-0.00%`）
/// - `show_plus = true`：非負值前加 `+`（例：`"+1.23%"`、`"+0.00%"`、`"-1.23%"`）
/// - `show_plus = false`：僅負值保留 `-`（例：`"1.23%"`、`"0.00%"`、`"-1.23%"`）
pub fn format_percent(val: f64, show_plus: bool) -> String {
    if !val.is_finite() {
        return "--".to_string();
    }
    let norm = norm_zero_pct(val);
    if show_plus && norm >= 0.0 {
        format!("+{norm:.2}%")
    } else {
        format!("{norm:.2}%")
    }
}

/// 將數值格式化為帶千分位逗號的字串
pub fn format_number(val: f64, decimals: usize) -> String {
    if !val.is_finite() {
        return "--".to_string();
    }
    let neg = val < 0.0;
    let abs = val.abs();
    let formatted = format!("{abs:.decimals$}");
    let mut parts = formatted.split('.');
    let int_part = parts.next().unwrap_or("0");
    let dec_part = parts.next();

    let mut with_commas = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (i, ch) in int_part.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            with_commas.push(',');
        }
        with_commas.push(ch);
    }
    let int_commas: String = with_commas.chars().rev().collect();

    let is_zero = int_part.bytes().all(|b| b == b'0')
        && dec_part.is_none_or(|d| d.bytes().all(|b| b == b'0'));
    let prefix = if neg && !is_zero { "-" } else { "" };
    match dec_part {
        Some(d) => format!("{prefix}{int_commas}.{d}"),
        None => format!("{prefix}{int_commas}"),
    }
}

/// 格式化持股數量（整數不顯示小數點，零股自動去除尾端多餘 0）
pub fn format_shares(shares: f64) -> String {
    if !shares.is_finite() {
        return "--".to_string();
    }
    if (shares - shares.round()).abs() < 1e-6 {
        format_number(shares, 0)
    } else {
        format_number(shares, 4)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn compact_cjk_units(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::ZhTw => ("萬", "億"),
        Lang::ZhCn => ("万", "亿"),
        Lang::Ja => ("万", "億"),
        Lang::En => ("", ""),
    }
}

/// 依語系將成交量精簡格式化（小於 10,000 顯示完整千分位整數；以上轉為 萬/億 或 K/M/B）
pub fn format_compact_volume(vol: u64, lang: Lang) -> String {
    if vol < 10_000 {
        return format_number(vol as f64, 0);
    }
    match lang {
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => {
            let (u_wan, u_yi) = compact_cjk_units(lang);
            if vol >= 100_000_000 {
                let v = vol as f64 / 100_000_000.0;
                format!("{}{u_yi}", format_number(v, 2))
            } else {
                let w = vol as f64 / 10_000.0;
                if w >= 1000.0 {
                    format!("{}{u_wan}", format_number(w, 0))
                } else {
                    format!("{}{u_wan}", format_number(w, 2))
                }
            }
        }
        Lang::En => {
            if vol >= 1_000_000_000 {
                format!("{}B", format_number(vol as f64 / 1e9, 2))
            } else if vol >= 1_000_000 {
                format!("{}M", format_number(vol as f64 / 1e6, 2))
            } else {
                format!("{}K", format_number(vol as f64 / 1e3, 2))
            }
        }
    }
}

/// 依語系將金額（損益／市值／成本）精簡格式化（小於 10,000 顯示千分位整數；以上轉為 萬/億 或 K/M/B）
pub fn format_compact_amount(val: f64, lang: Lang) -> String {
    if !val.is_finite() {
        return "--".to_string();
    }
    let val = if val == 0.0 { 0.0 } else { val };
    let neg = val < 0.0;
    let abs = val.abs();
    let sign = if neg { "-" } else { "" };

    if abs < 10_000.0 {
        return format_number(val, 0);
    }
    match lang {
        Lang::ZhTw | Lang::ZhCn | Lang::Ja => {
            let (u_wan, u_yi) = compact_cjk_units(lang);
            if abs >= 100_000_000.0 {
                format!("{sign}{}{u_yi}", format_number(abs / 1e8, 2))
            } else {
                let w = abs / 1e4;
                if w >= 1000.0 {
                    format!("{sign}{}{u_wan}", format_number(w, 1))
                } else {
                    format!("{sign}{}{u_wan}", format_number(w, 2))
                }
            }
        }
        Lang::En => {
            if abs >= 1_000_000_000.0 {
                format!("{sign}{}B", format_number(abs / 1e9, 2))
            } else if abs >= 1_000_000.0 {
                format!("{sign}{}M", format_number(abs / 1e6, 2))
            } else {
                let k = abs / 1e3;
                if k >= 100.0 {
                    format!("{sign}{}K", format_number(k, 1))
                } else {
                    format!("{sign}{}K", format_number(k, 2))
                }
            }
        }
    }
}

/// 以 GDI `DrawTextW(DT_CALCRECT)` 量測單行文字在指定字型下的像素寬度
pub fn measure_text_width_gdi(dc: HDC, text: &str, font: HFONT) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let wide = to_wide(text);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        let old_f: HGDIOBJ = SelectObject(dc, font as _);
        DrawTextW(
            dc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut rc,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old_f);
    }
    (rc.right - rc.left).max(0)
}

fn draw_text_with_font(dc: HDC, text: &str, rc: &RECT, color: u32, font: HFONT, flags: u32) {
    let wide = to_wide(text);
    let mut r = *rc;
    unsafe {
        let old_f: HGDIOBJ = SelectObject(dc, font as _);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut r,
            flags,
        );
        SelectObject(dc, old_f);
    }
}

/// 依序嘗試字型清單繪製文字，挑出第一個能完整容納於 `rc` 寬度的字型；
/// 若皆無法容納則使用最後一個字型並加上 `DT_END_ELLIPSIS`，回傳是否發生截斷 (`true` = 已截斷)。
pub fn draw_text_fit(
    dc: HDC,
    text: &str,
    rc: &RECT,
    color: u32,
    fonts: &[HFONT],
    flags: u32,
) -> bool {
    if fonts.is_empty() {
        return false;
    }
    let avail_w = (rc.right - rc.left).max(0);
    for &f in fonts {
        if measure_text_width_gdi(dc, text, f) <= avail_w {
            draw_text_with_font(dc, text, rc, color, f, flags | DT_NOPREFIX);
            return false;
        }
    }
    let fallback = *fonts.last().unwrap();
    draw_text_with_font(
        dc,
        text,
        rc,
        color,
        fallback,
        flags | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_external_url_scheme_whitelist() {
        assert!(is_allowed_external_url(
            "https://github.com/tgsastudio/simple_stock/releases"
        ));
        assert!(is_allowed_external_url(
            "ms-windows-store://pdp/?productid=9MX5CQC9PMW0"
        ));

        assert!(!is_allowed_external_url(""));
        assert!(!is_allowed_external_url("http://example.com"));
        assert!(!is_allowed_external_url("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_external_url("javascript:alert(1)"));
        assert!(!is_allowed_external_url("ms-windows-store:invalid"));
        assert!(!is_allowed_external_url(" https://example.com"));
        assert!(!is_allowed_external_url("https://"));
        assert!(!is_allowed_external_url("https:///path"));
        assert!(!is_allowed_external_url("https://?q=1"));
        assert!(!is_allowed_external_url("ms-windows-store://"));
        assert!(!is_allowed_external_url("https://example.com/a b"));
        assert!(!is_allowed_external_url("https://example.com/\n"));
        assert!(!is_allowed_external_url("https://example.com/\"q\""));
        assert!(!is_allowed_external_url("https://example.com/'q'"));
        assert!(!is_allowed_external_url("https://example.com/<tag>"));
        assert!(!is_allowed_external_url("https://trusted.com@evil.com"));
        assert!(!is_allowed_external_url("https://example.com\\path"));
    }

    #[test]
    fn test_format_number_no_negative_zero() {
        assert_eq!(format_number(f64::NAN, 2), "--");
        assert_eq!(format_number(f64::INFINITY, 2), "--");
        assert_eq!(format_number(f64::NEG_INFINITY, 0), "--");
        assert_eq!(format_number(0.0, 2), "0.00");
        assert_eq!(format_number(-0.0, 2), "0.00");
        assert_eq!(format_number(-0.0001, 2), "0.00");
        assert_eq!(format_number(-0.4, 0), "0");
        assert_eq!(format_number(-1234.5, 2), "-1,234.50");
        assert_eq!(format_number(1234.5, 2), "1,234.50");
    }

    #[test]
    fn test_format_shares_commas_and_non_finite() {
        assert_eq!(format_shares(f64::NAN), "--");
        assert_eq!(format_shares(f64::INFINITY), "--");
        assert_eq!(format_shares(f64::NEG_INFINITY), "--");
        assert_eq!(format_shares(0.0), "0");
        assert_eq!(format_shares(-0.0), "0");
        assert_eq!(format_shares(-0.00001), "0");
        assert_eq!(format_shares(0.25), "0.25");
        assert_eq!(format_shares(1234.5), "1,234.5");
        assert_eq!(format_shares(1000.0), "1,000");
        assert_eq!(format_shares(1_000_000.125), "1,000,000.125");
        assert_eq!(format_shares(-1234.5), "-1,234.5");
    }

    #[test]
    fn test_format_compact_volume_all_langs() {
        // Below 10,000 -> exact integer with commas across all languages
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::Ja, Lang::En] {
            assert_eq!(format_compact_volume(0, lang), "0");
            assert_eq!(format_compact_volume(9_999, lang), "9,999");
        }

        // ZhTw
        assert_eq!(format_compact_volume(10_000, Lang::ZhTw), "1.00萬");
        assert_eq!(format_compact_volume(123_500, Lang::ZhTw), "12.35萬");
        assert_eq!(format_compact_volume(12_345_678, Lang::ZhTw), "1,235萬");
        assert_eq!(format_compact_volume(629_561_600, Lang::ZhTw), "6.30億");
        assert_eq!(format_compact_volume(1_500_000_000, Lang::ZhTw), "15.00億");

        // ZhCn
        assert_eq!(format_compact_volume(10_000, Lang::ZhCn), "1.00万");
        assert_eq!(format_compact_volume(12_345_678, Lang::ZhCn), "1,235万");
        assert_eq!(format_compact_volume(629_561_600, Lang::ZhCn), "6.30亿");
        assert_eq!(format_compact_volume(1_500_000_000, Lang::ZhCn), "15.00亿");

        // Ja
        assert_eq!(format_compact_volume(10_000, Lang::Ja), "1.00万");
        assert_eq!(format_compact_volume(12_345_678, Lang::Ja), "1,235万");
        assert_eq!(format_compact_volume(629_561_600, Lang::Ja), "6.30億");
        assert_eq!(format_compact_volume(1_500_000_000, Lang::Ja), "15.00億");

        // En
        assert_eq!(format_compact_volume(10_000, Lang::En), "10.00K");
        assert_eq!(format_compact_volume(12_345_678, Lang::En), "12.35M");
        assert_eq!(format_compact_volume(629_561_600, Lang::En), "629.56M");
        assert_eq!(format_compact_volume(1_500_000_000, Lang::En), "1.50B");
    }

    #[test]
    fn test_format_compact_amount_all_langs() {
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::Ja, Lang::En] {
            assert_eq!(format_compact_amount(f64::NAN, lang), "--");
            assert_eq!(format_compact_amount(f64::INFINITY, lang), "--");
            assert_eq!(format_compact_amount(f64::NEG_INFINITY, lang), "--");
            assert_eq!(format_compact_amount(0.0, lang), "0");
            assert_eq!(format_compact_amount(-0.0, lang), "0");
            assert_eq!(format_compact_amount(9_999.0, lang), "9,999");
            assert_eq!(format_compact_amount(-9_999.0, lang), "-9,999");
        }

        // ZhTw
        assert_eq!(format_compact_amount(10_000.0, Lang::ZhTw), "1.00萬");
        assert_eq!(format_compact_amount(-10_000.0, Lang::ZhTw), "-1.00萬");
        assert_eq!(format_compact_amount(12_345_678.0, Lang::ZhTw), "1,234.6萬");
        assert_eq!(
            format_compact_amount(-12_345_678.0, Lang::ZhTw),
            "-1,234.6萬"
        );
        assert_eq!(format_compact_amount(629_561_600.0, Lang::ZhTw), "6.30億");
        assert_eq!(
            format_compact_amount(-1_500_000_000.0, Lang::ZhTw),
            "-15.00億"
        );

        // ZhCn
        assert_eq!(format_compact_amount(10_000.0, Lang::ZhCn), "1.00万");
        assert_eq!(
            format_compact_amount(-12_345_678.0, Lang::ZhCn),
            "-1,234.6万"
        );
        assert_eq!(format_compact_amount(629_561_600.0, Lang::ZhCn), "6.30亿");
        assert_eq!(
            format_compact_amount(1_500_000_000.0, Lang::ZhCn),
            "15.00亿"
        );

        // Ja
        assert_eq!(format_compact_amount(10_000.0, Lang::Ja), "1.00万");
        assert_eq!(format_compact_amount(12_345_678.0, Lang::Ja), "1,234.6万");
        assert_eq!(format_compact_amount(-629_561_600.0, Lang::Ja), "-6.30億");
        assert_eq!(format_compact_amount(1_500_000_000.0, Lang::Ja), "15.00億");

        // En
        assert_eq!(format_compact_amount(10_000.0, Lang::En), "10.00K");
        assert_eq!(format_compact_amount(-10_000.0, Lang::En), "-10.00K");
        assert_eq!(format_compact_amount(150_000.0, Lang::En), "150.0K");
        assert_eq!(format_compact_amount(12_345_678.0, Lang::En), "12.35M");
        assert_eq!(format_compact_amount(-629_561_600.0, Lang::En), "-629.56M");
        assert_eq!(format_compact_amount(1_500_000_000.0, Lang::En), "1.50B");
    }

    #[test]
    fn test_format_percent_and_price_colors_consistency() {
        assert_eq!(format_percent(-0.004, false), "0.00%");
        assert_eq!(format_percent(-0.004, true), "+0.00%");
        assert_eq!(format_percent(0.004, false), "0.00%");
        assert_eq!(format_percent(1.234, false), "1.23%");
        assert_eq!(format_percent(1.234, true), "+1.23%");
        assert_eq!(format_percent(-1.234, false), "-1.23%");
        assert_eq!(format_percent(f64::NAN, false), "--");
        assert_eq!(format_percent(f64::INFINITY, true), "--");
        assert_eq!(price_fg_color(true, true, 1.0), price_colors(true, true).fg);
        assert_eq!(
            price_fg_color(true, false, 1.0),
            price_colors(true, false).fg
        );
        assert_eq!(
            price_fg_color(false, true, -1.0),
            price_colors(false, false).fg
        );
    }

    #[test]
    fn test_basic_win32_helpers_and_price_thresholds() {
        assert_eq!(to_wide(""), vec![0u16]);
        assert_eq!(to_wide("AB"), vec![b'A' as u16, b'B' as u16, 0]);
        assert_eq!(to_wide("台"), vec![0x53F0, 0]);

        assert_eq!(rgb(0x12, 0x34, 0x56), 0x0056_3412);
        assert_eq!(rgb(255, 0, 0), 0x0000_00FF);
        assert_eq!(rgb(0, 255, 0), 0x0000_FF00);
        assert_eq!(rgb(0, 0, 255), 0x00FF_0000);

        assert_eq!(ui_font_face(Lang::ZhTw), "Microsoft JhengHei UI");
        assert_eq!(ui_font_face(Lang::ZhCn), "Microsoft YaHei UI");
        assert_eq!(ui_font_face(Lang::Ja), "Yu Gothic UI");
        assert_eq!(ui_font_face(Lang::En), "Segoe UI");

        let (_x, _y, w, h) = monitor_work_area(ptr::null_mut());
        assert!(w >= 400 && h >= 300);

        // 平盤門檻 1e-6 與非有限值一致性
        assert_eq!(price_change_sign(0.0), "");
        assert_eq!(price_change_sign(-0.0), "");
        assert_eq!(price_change_sign(1e-7), "");
        assert_eq!(price_change_sign(-1e-7), "");
        assert_eq!(price_change_sign(1e-6), "");
        assert_eq!(price_change_sign(1.1e-6), "+");
        assert_eq!(price_change_sign(-1.0), "");
        assert_eq!(price_change_sign(f64::NAN), "");
        assert_eq!(price_change_sign(f64::INFINITY), "");
        assert_eq!(price_change_sign(f64::NEG_INFINITY), "");

        let dark_flat = rgb(190, 195, 205);
        let light_flat = rgb(80, 85, 95);
        for flat in [0.0, -0.0, 1e-7, -1e-7, f64::NAN, f64::INFINITY] {
            assert_eq!(price_fg_color(true, true, flat), dark_flat);
            assert_eq!(price_fg_color(true, false, flat), dark_flat);
            assert_eq!(price_fg_color(false, true, flat), light_flat);
            assert_eq!(price_fg_color(false, false, flat), light_flat);
        }
    }

    #[test]
    fn test_gdi_text_measurement_and_draw_text_fit() {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DT_LEFT, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        };

        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        assert!(!screen_dc.is_null());
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        assert!(!mem_dc.is_null());

        let large_font = font_regular_for_lang(Lang::En, 24);
        let small_font = font_regular_for_lang(Lang::En, 11);
        assert!(!large_font.is_null() && !small_font.is_null());

        assert_eq!(measure_text_width_gdi(mem_dc, "", large_font), 0);
        let text = "NVIDIA Corporation";
        let large_w = measure_text_width_gdi(mem_dc, text, large_font);
        let small_w = measure_text_width_gdi(mem_dc, text, small_font);
        assert!(large_w > small_w && small_w > 0);

        // 1. 空字型清單不截斷並安全回傳 false
        let wide_rc = RECT {
            left: 0,
            top: 0,
            right: large_w + 20,
            bottom: 40,
        };
        assert!(!draw_text_fit(
            mem_dc,
            text,
            &wide_rc,
            rgb(255, 255, 255),
            &[],
            DT_LEFT,
        ));

        // 2. 寬度介於 small_w 與 large_w 之間時，應成功回退至小字型且不觸發截斷
        let mid_rc = RECT {
            left: 0,
            top: 0,
            right: small_w,
            bottom: 40,
        };
        assert!(!draw_text_fit(
            mem_dc,
            text,
            &mid_rc,
            rgb(255, 255, 255),
            &[large_font, small_font],
            DT_LEFT,
        ));

        // 3. 寬度小於最小字型所需寬度時，須回傳 true（DT_END_ELLIPSIS）
        let narrow_rc = RECT {
            left: 0,
            top: 0,
            right: (small_w / 2).max(1),
            bottom: 40,
        };
        assert!(draw_text_fit(
            mem_dc,
            text,
            &narrow_rc,
            rgb(255, 255, 255),
            &[large_font, small_font],
            DT_LEFT,
        ));

        unsafe {
            DeleteObject(large_font as _);
            DeleteObject(small_font as _);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }

    #[test]
    fn test_clamp_window_to_work_area_cases() {
        let wa = (0, 0, 1920, 1040);

        // 1. 完全在螢幕內 -> 不調整
        assert_eq!(clamp_window_to_work_area(100, 100, 480, 560, wa), None);

        // 2. Windows DWM 隱形邊框微負座標（可視重疊足夠且 y >= wa_y - 40）-> 不誤動
        assert_eq!(clamp_window_to_work_area(-7, 180, 480, 560, wa), None);
        assert_eq!(clamp_window_to_work_area(-7, -7, 480, 560, wa), None);
        assert_eq!(clamp_window_to_work_area(1840, 100, 480, 560, wa), None);

        // 3. 副螢幕拔除後完全 off-screen（右側／左側／上方／下方）-> 拉回工作區內
        assert_eq!(
            clamp_window_to_work_area(2200, 100, 480, 560, wa),
            Some((1440, 100))
        );
        assert_eq!(
            clamp_window_to_work_area(-1920, 200, 480, 560, wa),
            Some((0, 200))
        );
        assert_eq!(
            clamp_window_to_work_area(200, -100, 480, 560, wa),
            Some((200, 0))
        );
        assert_eq!(
            clamp_window_to_work_area(200, 1020, 480, 560, wa),
            Some((200, 480))
        );

        // 4. 視窗大於工作區且偏離可視區 -> 安全夾回工作區左上角
        assert_eq!(
            clamp_window_to_work_area(-300, -200, 2200, 1400, wa),
            Some((0, 0))
        );
        assert_eq!(
            clamp_window_to_work_area(1500, 800, 2200, 1400, (100, 50, 1280, 720)),
            Some((100, 50))
        );
    }
}
