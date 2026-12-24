//! DPI 感知 + 深淺色主題原生 Win32 對話框模組
//! 包含三個與主視窗視覺一致的輕量原生對話框（零 OpenGL 開銷）：
//! 1. 編輯持股對話框（持有數量 / 持有成本 / 即時總成本與收益預覽）
//! 2. 新增自選股對話框（代碼輸入 / 市場切換 / 線上非同步搜尋 / 持股成本選填）
//! 3. 設定對話框（刷新頻率 / 省電開關 / 語系 / 配色 / 透明度 / 深淺色 / 置頂 / GitHub 檢查更新）

use crate::config::{
    AppConfig, ColorScheme, FxPair, LanguageSetting, Market, RefreshMode, StockItem,
};
use crate::i18n::{Lang, QuoteError, UpdateError, resolve_lang};
use crate::quote::{
    FxQuoteData, SearchResult, format_fx_rate, fx_decimals, guess_market, search_symbols,
    verify_stock_symbol,
};
use crate::updater::{
    GITHUB_WIKI_URL, UpdateCheckResult, check_for_updates, is_microsoft_store_package,
    open_store_update_page,
};
use crate::win32_util::{
    apply_dark_title_bar, copy_to_clipboard, font_bold, font_regular, font_semibold, format_number,
    format_shares, is_autostart_supported, is_windows_autostart_enabled, measure_text_width_gdi,
    monitor_work_area, open_url_in_browser, rgb, set_windows_autostart, to_wide,
    virtual_screen_bounds,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreatePen, CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_TOP, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetDC, GetStockObject, HBRUSH, HDC, HFONT, InvalidateRect,
    NULL_BRUSH, OPAQUE, PAINTSTRUCT, PS_DOT, PS_SOLID, Polygon, ReleaseDC, RoundRect, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, IsWindowEnabled, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_OWNERDRAW, CB_ADDSTRING, CB_GETCURSEL,
    CB_SETCURSEL, CBS_DROPDOWNLIST, CallWindowProcW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect,
    GetDlgCtrlID, GetDlgItem, GetMessageW, GetPropW, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IsDialogMessageW, IsWindow,
    LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LBS_NOTIFY, LoadCursorW, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, RemovePropW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetPropW, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DRAWITEM, WM_ENABLE, WM_ERASEBKGND, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETFONT,
    WM_SETICON, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WM_APP_DLG_ASYNC: u32 = WM_APP + 10;
const WM_MOUSELEAVE: u32 = 0x02A3;
const DM_GETDEFID: u32 = 0x0400;
const DC_HASDEFID: usize = 0x534B;
const IDCANCEL: i32 = 2;
const IDOK: i32 = 1;
const IDNO: i32 = 7;
const IDYES: i32 = 6;
const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;
const EN_CHANGE: u16 = 0x0300;
const LBN_DBLCLK: u16 = 2;
const LBN_SELCHANGE: u16 = 1;
const SS_PATHELLIPSIS: u32 = 0x0000_8000;
const SS_ENDELLIPSIS: u32 = 0x0000_4000;
const SS_NOPREFIX: u32 = 0x0000_0080;
const BS_MULTILINE: u32 = 0x0000_2000;
const ES_MULTILINE_STYLE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_READONLY_STYLE: u32 = 0x0800;
const WS_HSCROLL: u32 = 0x0010_0000;
const LB_SETHORIZONTALEXTENT: u32 = 0x0194;
const EM_SETMARGINS_MSG: u32 = 0x00D3;
const EC_LEFTMARGIN_FLAG: usize = 0x0001;
const EC_RIGHTMARGIN_FLAG: usize = 0x0002;

/// 套用 Windows 10/11 原生深色控制項主題（按鈕、下拉選單與捲軸）
fn apply_ctrl_theme(ctrl: HWND, dark: bool, class: &str) {
    #[link(name = "uxtheme")]
    unsafe extern "system" {
        fn SetWindowTheme(
            hwnd: HWND,
            psz_sub_app_name: *const u16,
            psz_sub_id_list: *const u16,
        ) -> i32;
    }
    if ctrl.is_null() {
        return;
    }
    let theme_name = if dark {
        if class.eq_ignore_ascii_case("COMBOBOX") {
            "DarkMode_CFD"
        } else {
            "DarkMode_Explorer"
        }
    } else {
        "Explorer"
    };
    let w = to_wide(theme_name);
    unsafe {
        SetWindowTheme(ctrl, w.as_ptr(), ptr::null());
    }
}

fn dlg_bg_color(dark: bool) -> u32 {
    if dark {
        rgb(24, 29, 39)
    } else {
        rgb(246, 248, 252)
    }
}

/// 對話框深淺色主題畫刷快取
struct DlgTheme {
    bg_col: u32,
    edit_bg: u32,
    text_col: u32,
    bg_brush: HBRUSH,
    edit_brush: HBRUSH,
}

impl DlgTheme {
    fn new(dark: bool) -> Self {
        let bg_col = dlg_bg_color(dark);
        let (edit_bg, text_col) = if dark {
            (rgb(35, 42, 56), rgb(232, 238, 246))
        } else {
            (rgb(255, 255, 255), rgb(24, 28, 36))
        };
        unsafe {
            Self {
                bg_col,
                edit_bg,
                text_col,
                bg_brush: CreateSolidBrush(bg_col),
                edit_brush: CreateSolidBrush(edit_bg),
            }
        }
    }

    fn handle_color_msg(&self, hwnd: HWND, msg: u32, wparam: WPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_ERASEBKGND => {
                    let hdc = wparam as HDC;
                    let mut rc: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut rc);
                    FillRect(hdc, &rc, self.bg_brush);
                    Some(1)
                }
                WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                    let hdc = wparam as HDC;
                    SetTextColor(hdc, self.text_col);
                    SetBkColor(hdc, self.bg_col);
                    SetBkMode(hdc, TRANSPARENT as i32);
                    Some(self.bg_brush as LRESULT)
                }
                WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                    let hdc = wparam as HDC;
                    SetTextColor(hdc, self.text_col);
                    SetBkColor(hdc, self.edit_bg);
                    Some(self.edit_brush as LRESULT)
                }
                _ => None,
            }
        }
    }

    fn destroy(&mut self) {
        unsafe {
            if !self.bg_brush.is_null() {
                DeleteObject(self.bg_brush as _);
                self.bg_brush = ptr::null_mut();
            }
            if !self.edit_brush.is_null() {
                DeleteObject(self.edit_brush as _);
                self.edit_brush = ptr::null_mut();
            }
        }
    }
}

impl Drop for DlgTheme {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn dpi_of(parent: HWND) -> u32 {
    if parent.is_null() {
        96
    } else {
        unsafe { GetDpiForWindow(parent).max(96) }
    }
}

fn sc(dpi: u32, px: i32) -> i32 {
    ((px as f32) * (dpi as f32) / 96.0).round() as i32
}

/// 依邏輯客戶區尺寸與對話框視窗樣式，透過 `AdjustWindowRectExForDpi` 精確計算外框像素尺寸
fn dlg_outer_size(dpi: u32, client_w_l: i32, client_h_l: i32) -> (i32, i32) {
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: sc(dpi, client_w_l),
        bottom: sc(dpi, client_h_l),
    };
    unsafe {
        AdjustWindowRectExForDpi(
            &mut wr,
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0,
            WS_EX_DLGMODALFRAME,
            dpi,
        );
    }
    (wr.right - wr.left, wr.bottom - wr.top)
}

fn get_hwnd_text(ctrl: HWND) -> String {
    unsafe {
        if ctrl.is_null() {
            return String::new();
        }
        let len = GetWindowTextLengthW(ctrl);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(ctrl, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

fn get_ctrl_text(hwnd: HWND, id: i32) -> String {
    unsafe { get_hwnd_text(GetDlgItem(hwnd, id)) }
}

fn set_ctrl_enabled(hwnd: HWND, id: i32, enabled: bool) {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            EnableWindow(ctrl, if enabled { 1 } else { 0 });
            InvalidateRect(ctrl, ptr::null(), 0);
        }
    }
}

/// 共用自繪圓角按鈕繪製核心（先以母對話框底色填滿圓角邊角，再繪圓角外框與可選鍵盤焦點框）
#[allow(clippy::too_many_arguments)]
fn draw_themed_button_colors(
    hdc: HDC,
    rc: RECT,
    label: &str,
    dark: bool,
    bg_col: u32,
    border_col: u32,
    txt_col: u32,
    focus_col: u32,
    item_state: u32,
    font: HFONT,
    dpi: u32,
) {
    unsafe {
        let dlg_br = CreateSolidBrush(dlg_bg_color(dark));
        FillRect(hdc, &rc, dlg_br);
        DeleteObject(dlg_br as _);

        let rad = sc(dpi, 5).max(3);
        let br = CreateSolidBrush(bg_col);
        let pen = CreatePen(PS_SOLID, 1, border_col);
        let old_br = SelectObject(hdc, br as _);
        let old_pen = SelectObject(hdc, pen as _);
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, rad, rad);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_br);
        DeleteObject(pen as _);
        DeleteObject(br as _);

        if (item_state & ODS_FOCUS) != 0 && (item_state & ODS_DISABLED) == 0 {
            let inset = sc(dpi, 3).max(2);
            if rc.right - rc.left > inset * 2 + 2 && rc.bottom - rc.top > inset * 2 + 2 {
                let focus_rad = (rad - sc(dpi, 1)).max(2);
                let fpen = CreatePen(PS_DOT, 1, focus_col);
                let old_fp = SelectObject(hdc, fpen as _);
                let old_fb = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
                SetBkMode(hdc, TRANSPARENT as i32);
                RoundRect(
                    hdc,
                    rc.left + inset,
                    rc.top + inset,
                    rc.right - inset,
                    rc.bottom - inset,
                    focus_rad,
                    focus_rad,
                );
                SelectObject(hdc, old_fb);
                SelectObject(hdc, old_fp);
                DeleteObject(fpen as _);
            }
        }

        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, txt_col);
        let old_f = SelectObject(hdc, font as _);
        let w = to_wide(label);
        let mut tr = rc;
        DrawTextW(
            hdc,
            w.as_ptr(),
            (w.len().saturating_sub(1)) as i32,
            &mut tr,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, old_f);
    }
}

fn btn_hover_prop() -> *const u16 {
    static PROP: OnceLock<Vec<u16>> = OnceLock::new();
    PROP.get_or_init(|| to_wide("StockTW_BtnHover")).as_ptr()
}

fn btn_orig_proc_prop() -> *const u16 {
    static PROP: OnceLock<Vec<u16>> = OnceLock::new();
    PROP.get_or_init(|| to_wide("StockTW_BtnOrigProc")).as_ptr()
}

fn is_btn_hovered(hwnd: HWND) -> bool {
    !hwnd.is_null() && unsafe { !GetPropW(hwnd, btn_hover_prop()).is_null() }
}

unsafe extern "system" fn ownerdraw_btn_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let orig = GetPropW(hwnd, btn_orig_proc_prop()) as isize;
        match msg {
            WM_MOUSEMOVE => {
                if GetPropW(hwnd, btn_hover_prop()).is_null() {
                    SetPropW(hwnd, btn_hover_prop(), 1usize as _);
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
            }
            WM_MOUSELEAVE => {
                if !GetPropW(hwnd, btn_hover_prop()).is_null() {
                    RemovePropW(hwnd, btn_hover_prop());
                    InvalidateRect(hwnd, ptr::null(), 0);
                }
            }
            WM_ENABLE => {
                if wparam == 0 && !GetPropW(hwnd, btn_hover_prop()).is_null() {
                    RemovePropW(hwnd, btn_hover_prop());
                }
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, btn_hover_prop());
                RemovePropW(hwnd, btn_orig_proc_prop());
            }
            _ => {}
        }
        if orig != 0 {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(orig);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

/// 繪製主題化對話框按鈕（支援停用態 `ODS_DISABLED`、懸停態、按下態 `ODS_SELECTED` 與鍵盤焦點框 `ODS_FOCUS`）
#[allow(clippy::too_many_arguments)]
fn draw_themed_dlg_button(
    dis: &DRAWITEMSTRUCT,
    label: &str,
    dark: bool,
    primary: bool,
    font: HFONT,
    dpi: u32,
) {
    let item_state = dis.itemState;
    let disabled = (item_state & ODS_DISABLED) != 0;
    let pressed = (item_state & ODS_SELECTED) != 0;
    let hovered = !disabled && !pressed && is_btn_hovered(dis.hwndItem);
    let (bg, border, txt) = if disabled {
        if dark {
            (rgb(30, 36, 48), rgb(46, 54, 72), rgb(94, 106, 128))
        } else {
            (rgb(234, 238, 244), rgb(208, 214, 224), rgb(150, 160, 176))
        }
    } else if primary {
        (
            if pressed {
                rgb(18, 48, 108)
            } else if hovered {
                rgb(32, 82, 172)
            } else {
                rgb(22, 61, 134)
            },
            if hovered {
                rgb(74, 128, 218)
            } else {
                rgb(45, 91, 171)
            },
            rgb(255, 255, 255),
        )
    } else if dark {
        (
            if pressed {
                rgb(32, 39, 52)
            } else if hovered {
                rgb(58, 70, 92)
            } else {
                rgb(42, 50, 66)
            },
            if hovered {
                rgb(86, 104, 136)
            } else {
                rgb(62, 74, 96)
            },
            rgb(232, 238, 246),
        )
    } else {
        (
            if pressed {
                rgb(220, 228, 240)
            } else if hovered {
                rgb(226, 234, 246)
            } else {
                rgb(238, 242, 248)
            },
            if hovered {
                rgb(146, 166, 198)
            } else {
                rgb(192, 204, 222)
            },
            rgb(32, 42, 58),
        )
    };
    let focus_col = if dark || primary {
        rgb(147, 197, 253)
    } else {
        rgb(37, 99, 235)
    };
    draw_themed_button_colors(
        dis.hDC, dis.rcItem, label, dark, bg, border, txt, focus_col, item_state, font, dpi,
    );
}

fn set_ctrl_text(hwnd: HWND, id: i32, text: &str) {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            let w = to_wide(text);
            SetWindowTextW(ctrl, w.as_ptr());
        }
    }
}

fn is_checked(hwnd: HWND, id: i32) -> bool {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        !ctrl.is_null() && SendMessageW(ctrl, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
    }
}

fn set_checked(hwnd: HWND, id: i32, checked: bool) {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            SendMessageW(
                ctrl,
                BM_SETCHECK,
                if checked { BST_CHECKED } else { BST_UNCHECKED },
                0,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn create_ctrl(
    parent: HWND,
    dpi: u32,
    dark: bool,
    class: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let wc = to_wide(class);
        let wt = to_wide(text);
        let ctrl = CreateWindowExW(
            0,
            wc.as_ptr(),
            wt.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            sc(dpi, x),
            sc(dpi, y),
            sc(dpi, w),
            sc(dpi, h),
            parent,
            id as isize as HMENU,
            hinst,
            ptr::null(),
        );
        if !ctrl.is_null() {
            if !font.is_null() {
                SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
            }
            if class.eq_ignore_ascii_case("BUTTON")
                || class.eq_ignore_ascii_case("COMBOBOX")
                || class.eq_ignore_ascii_case("LISTBOX")
            {
                apply_ctrl_theme(ctrl, dark, class);
            }
            if class.eq_ignore_ascii_case("BUTTON") && (style & 0xF) == BS_OWNERDRAW as u32 {
                let orig = SetWindowLongPtrW(
                    ctrl,
                    GWLP_WNDPROC,
                    ownerdraw_btn_wndproc as *const () as usize as isize,
                );
                if orig != 0 {
                    SetPropW(ctrl, btn_orig_proc_prop(), orig as _);
                }
            }
        }
        ctrl
    }
}

/// 套用應用程式正式圖示到視窗（WNDCLASS.hIcon 已設，這裡再補 WM_SETICON 以相容 Win11）。
fn set_dlg_icon(dlg: HWND) {
    let icon = crate::win32_util::load_app_icon();
    if icon != 0 && !dlg.is_null() {
        unsafe {
            SendMessageW(dlg, WM_SETICON, 0, icon as LPARAM);
            SendMessageW(dlg, WM_SETICON, 1, icon as LPARAM);
        }
    }
}

fn center_pos(parent: HWND, dlg_w: i32, dlg_h: i32) -> (i32, i32) {
    unsafe {
        let (vx, vy, vw, vh) = virtual_screen_bounds();
        let mut r = RECT {
            left: vx + 100,
            top: vy + 100,
            right: vx + 580,
            bottom: vy + 600,
        };
        if !parent.is_null() {
            GetWindowRect(parent, &mut r);
        }
        let min_x = vx + 10;
        let max_x = (vx + vw - dlg_w - 10).max(min_x);
        let min_y = vy + 10;
        let max_y = (vy + vh - dlg_h - 10).max(min_y);
        let cx = (r.left + ((r.right - r.left) - dlg_w) / 2).clamp(min_x, max_x);
        let cy = (r.top + ((r.bottom - r.top) - dlg_h) / 2).clamp(min_y, max_y);
        (cx, cy)
    }
}

/// 檢查直接加入自選股時的股票代碼格式（不含空白、中文或無效字元，且須含至少一個英數字元）
fn is_valid_stock_symbol_format(sym: &str, market: Market) -> bool {
    let s = sym.trim();
    if s.is_empty() || s.len() > 20 || !s.chars().any(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    match market {
        Market::Tw => s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'),
        Market::Us => s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^')),
    }
}

/// 嚴格解析選填非負十進位數值（空白視為 0.0；非空白僅允許數字、千分位逗號與最多一個小數點）
fn parse_optional_nonneg_decimal(raw: &str) -> Result<f64, ()> {
    let clean = raw.trim().replace(',', "");
    if clean.is_empty() {
        return Err(()); // 讓呼叫者顯示警告，禁止靜默 fallback 為 0
    }
    let mut dot_count = 0u32;
    let mut has_digit = false;
    for ch in clean.chars() {
        if ch.is_ascii_digit() {
            has_digit = true;
        } else if ch == '.' {
            dot_count += 1;
            if dot_count > 1 {
                return Err(());
            }
        } else {
            return Err(());
        }
    }
    if !has_digit {
        return Err(());
    }
    match clean.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(if v == 0.0 { 0.0 } else { v }),
        _ => Err(()),
    }
}

/// 驗證對話框內數值輸入欄位；格式錯誤時跳出主題警示框並將游標聚焦回該欄位
fn validate_decimal_field(
    hwnd: HWND,
    ctrl_id: i32,
    lang: Lang,
    dark: bool,
    title: &str,
) -> Option<f64> {
    let raw = get_ctrl_text(hwnd, ctrl_id);
    match parse_optional_nonneg_decimal(&raw) {
        Ok(v) => Some(v),
        Err(()) => {
            show_themed_message(
                hwnd,
                title,
                lang.invalid_number_msg(),
                MsgKind::Warn,
                dark,
                lang,
            );
            unsafe {
                SetFocus(GetDlgItem(hwnd, ctrl_id));
            }
            None
        }
    }
}

fn run_modal_loop(parent: HWND, dlg: HWND, done_flag: &AtomicBool) {
    unsafe {
        let parent_was_enabled = !parent.is_null() && IsWindowEnabled(parent) != 0;
        if parent_was_enabled {
            EnableWindow(parent, 0);
        }
        ShowWindow(dlg, SW_SHOW);
        SetForegroundWindow(dlg);

        let mut msg: MSG = std::mem::zeroed();
        let mut quit_code: Option<i32> = None;
        while !done_flag.load(Ordering::Acquire) && IsWindow(dlg) != 0 {
            let gm = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if gm <= 0 {
                if gm == 0 {
                    quit_code = Some(msg.wParam as i32);
                }
                break;
            }
            if IsDialogMessageW(dlg, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if parent_was_enabled && IsWindow(parent) != 0 {
            EnableWindow(parent, 1);
            SetForegroundWindow(parent);
        }
        if IsWindow(dlg) != 0 {
            DestroyWindow(dlg);
        }
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }
    }
}

/// 交易式存檔失敗提示（保持既有對話框與使用者輸入不關閉）
pub fn show_save_failed_alert(hwnd: HWND, dark: bool, lang: Lang, err: &str) {
    show_themed_message(
        hwnd,
        "Stock TW",
        &lang.save_failed_msg(err),
        MsgKind::Warn,
        dark,
        lang,
    );
}

/// 有未儲存變更時，於關閉前跳出主題確認框；回傳 `true` 表示使用者確認捨棄（是）
fn confirm_discard_changes(hwnd: HWND, lang: Lang, dark: bool, title: &str) -> bool {
    show_themed_message(
        hwnd,
        title,
        lang.unsaved_changes_body(),
        MsgKind::Confirm,
        dark,
        lang,
    ) == MsgResult::Yes
}

// ============================================================================
// 1. 編輯持股對話框（持有數量 / 持有成本 / 即時預覽）
// ============================================================================

const ID_EP_SHARES: i32 = 101;
const ID_EP_COST: i32 = 102;
const ID_EP_PREVIEW: i32 = 103;
const ID_EP_SAVE: i32 = 104;
const ID_EP_CLEAR: i32 = 105;
const ID_EP_CANCEL: i32 = 106;

type SaveResult = Result<(), (Lang, String)>;
type SavePositionFn<'a> = RefCell<Box<dyn FnMut(f64, f64) -> SaveResult + 'a>>;
type SaveItemFn<'a, T> = RefCell<Box<dyn FnMut(&T) -> SaveResult + 'a>>;
type SearchRx = RefCell<Option<Receiver<Result<Vec<SearchResult>, QuoteError>>>>;
type VerifyRx = RefCell<Option<Receiver<(StockItem, Result<String, QuoteError>)>>>;

struct EditPosState<'a> {
    item: StockItem,
    current_price: Option<f64>,
    lang: Lang,
    dark: bool,
    dpi: u32,
    theme: DlgTheme,
    font: HFONT,
    result: Cell<Option<(f64, f64)>>,
    done: AtomicBool,
    /// 初始持股數量與成本字串（用於判斷是否有未儲存的變更）
    shares_init: String,
    cost_init: String,
    save_fn: SavePositionFn<'a>,
}

impl EditPosState<'_> {
    /// 目前輸入是否與初始值不同（trim 後比對）→ 有未儲存的變更
    fn is_dirty(&self, hwnd: HWND) -> bool {
        get_ctrl_text(hwnd, ID_EP_SHARES).trim() != self.shares_init.trim()
            || get_ctrl_text(hwnd, ID_EP_COST).trim() != self.cost_init.trim()
    }
}

unsafe extern "system" fn edit_pos_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const EditPosState<'_> };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_EP_SAVE as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let label = match id {
                    ID_EP_SAVE => st.lang.btn_save(),
                    ID_EP_CLEAR => st.lang.btn_clear_pos(),
                    ID_EP_CANCEL => st.lang.btn_cancel(),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, id == ID_EP_SAVE, st.font, st.dpi);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            if (id == ID_EP_SHARES || id == ID_EP_COST) && code == EN_CHANGE {
                update_edit_pos_preview(hwnd, st);
            } else if id == ID_EP_SAVE || id == IDOK {
                let Some(shares) = validate_decimal_field(
                    hwnd,
                    ID_EP_SHARES,
                    st.lang,
                    st.dark,
                    st.lang.edit_pos_title(),
                ) else {
                    return 0;
                };
                let Some(cost) = validate_decimal_field(
                    hwnd,
                    ID_EP_COST,
                    st.lang,
                    st.dark,
                    st.lang.edit_pos_title(),
                ) else {
                    return 0;
                };
                if (shares > 0.0) != (cost > 0.0) {
                    show_themed_message(
                        hwnd,
                        st.lang.edit_pos_title(),
                        st.lang.invalid_partial_position_msg(),
                        MsgKind::Warn,
                        st.dark,
                        st.lang,
                    );
                    let focus_id = if shares == 0.0 {
                        ID_EP_SHARES
                    } else {
                        ID_EP_COST
                    };
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, focus_id));
                    }
                    return 0;
                }
                let save_res = {
                    let mut cb = st.save_fn.borrow_mut();
                    cb(shares, cost)
                };
                if let Err((lang, err)) = save_res {
                    show_save_failed_alert(hwnd, st.dark, lang, &err);
                    return 0;
                }
                st.result.set(Some((shares, cost)));
                st.done.store(true, Ordering::Release);
            } else if id == ID_EP_CLEAR {
                let save_res = {
                    let mut cb = st.save_fn.borrow_mut();
                    cb(0.0, 0.0)
                };
                if let Err((lang, err)) = save_res {
                    show_save_failed_alert(hwnd, st.dark, lang, &err);
                    return 0;
                }
                st.result.set(Some((0.0, 0.0)));
                st.done.store(true, Ordering::Release);
            } else if id == ID_EP_CANCEL || id == IDCANCEL {
                // 關閉前若有未儲存的變更，先確認是否捨棄
                if st.is_dirty(hwnd)
                    && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.edit_pos_title())
                {
                    // 使用者選擇繼續編輯：保留對話框並將焦點移回持股數量欄
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_EP_SHARES));
                    }
                    return 0;
                }
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            // 關閉前若有未儲存的變更，先確認是否捨棄
            if st.is_dirty(hwnd)
                && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.edit_pos_title())
            {
                return 0;
            }
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn update_edit_pos_preview(hwnd: HWND, st: &EditPosState<'_>) {
    let shares = parse_optional_nonneg_decimal(&get_ctrl_text(hwnd, ID_EP_SHARES)).unwrap_or(0.0);
    let cost = parse_optional_nonneg_decimal(&get_ctrl_text(hwnd, ID_EP_COST)).unwrap_or(0.0);
    let basis = shares * cost;
    if shares > 0.0 && cost > 0.0 && basis.is_finite() {
        let dec = if st.item.market == Market::Tw { 0 } else { 2 };
        let cost_part = format!(
            "{}{}",
            st.lang.label_cost_basis(),
            format_number(basis, dec)
        );
        let compact_cost = || {
            format!(
                "{}{}",
                st.lang.label_cost_basis(),
                crate::win32_util::format_compact_amount(basis, st.lang)
            )
        };
        let preview_bounds = unsafe {
            let ctrl = GetDlgItem(hwnd, ID_EP_PREVIEW);
            let mut rc: RECT = std::mem::zeroed();
            if !ctrl.is_null() && GetClientRect(ctrl, &mut rc) != 0 {
                let avail_w = (rc.right - rc.left).max(0);
                let hdc = GetDC(ctrl);
                if !hdc.is_null() {
                    Some((ctrl, hdc, avail_w))
                } else {
                    None
                }
            } else {
                None
            }
        };
        let text = if let Some(p) = st.current_price.filter(|p| p.is_finite()) {
            let market_val = shares * p;
            let pnl = market_val - basis;
            let pct = (pnl / basis) * 100.0;
            if market_val.is_finite() && pnl.is_finite() && pct.is_finite() {
                let sign = if pnl > 0.0 { "+" } else { "" };
                let pnl_part = format!(
                    "{}: {sign}{} ({sign}{pct:.2}%)",
                    st.lang.label_pnl(),
                    format_number(pnl, dec)
                );
                let single_line = format!("{cost_part}  |  {pnl_part}");
                if let Some((_, hdc, avail_w)) = preview_bounds {
                    if measure_text_width_gdi(hdc, &single_line, st.font) <= avail_w {
                        single_line
                    } else {
                        let cost_line =
                            if measure_text_width_gdi(hdc, &cost_part, st.font) > avail_w {
                                compact_cost()
                            } else {
                                cost_part
                            };
                        let pnl_line = if measure_text_width_gdi(hdc, &pnl_part, st.font) > avail_w
                        {
                            format!(
                                "{}: {sign}{} ({sign}{pct:.2}%)",
                                st.lang.label_pnl(),
                                crate::win32_util::format_compact_amount(pnl, st.lang)
                            )
                        } else {
                            pnl_part
                        };
                        format!("{cost_line}\r\n{pnl_line}")
                    }
                } else {
                    single_line
                }
            } else if let Some((_, hdc, avail_w)) = preview_bounds {
                if measure_text_width_gdi(hdc, &cost_part, st.font) > avail_w {
                    compact_cost()
                } else {
                    cost_part
                }
            } else {
                cost_part
            }
        } else if let Some((_, hdc, avail_w)) = preview_bounds {
            if measure_text_width_gdi(hdc, &cost_part, st.font) > avail_w {
                compact_cost()
            } else {
                cost_part
            }
        } else {
            cost_part
        };
        if let Some((ctrl, hdc, _)) = preview_bounds {
            unsafe {
                ReleaseDC(ctrl, hdc);
            }
        }
        set_ctrl_text(hwnd, ID_EP_PREVIEW, &text);
    } else {
        set_ctrl_text(hwnd, ID_EP_PREVIEW, "");
    }
}

/// 開啟「編輯持股」對話框（不直接執行檔案交易存檔，供個股詳情視窗回傳結果後排程存檔）
pub fn open_edit_position_dialog(
    parent: HWND,
    item: &StockItem,
    current_price: Option<f64>,
    cfg: &AppConfig,
) -> Option<(f64, f64)> {
    open_edit_position_dialog_with_save(parent, item, current_price, cfg, |_, _| Ok(()))
}

/// 開啟「編輯持股」對話框並於送出時透過 `save_fn` 交易式寫入；失敗時彈出警示並保留使用者輸入
pub fn open_edit_position_dialog_with_save<F>(
    parent: HWND,
    item: &StockItem,
    current_price: Option<f64>,
    cfg: &AppConfig,
    save_fn: F,
) -> Option<(f64, f64)>
where
    F: FnMut(f64, f64) -> Result<(), (Lang, String)>,
{
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_EditPosDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(edit_pos_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 352, 184);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(&format!(
        "{} - {} {}",
        lang.edit_pos_title(),
        item.symbol,
        item.name
    ));

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return None;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);

    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let (shares_init, cost_init) = if item.has_position() {
        (
            format_shares(item.shares).replace(',', ""),
            format!("{:.2}", item.avg_cost),
        )
    } else {
        ("0".to_string(), "0".to_string())
    };

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_shares(),
        SS_NOPREFIX,
        18,
        20,
        92,
        22,
        0,
        font,
    );
    let ed_shares = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        &shares_init,
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        114,
        17,
        214,
        24,
        ID_EP_SHARES,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_avg_cost(),
        SS_NOPREFIX,
        18,
        54,
        92,
        22,
        0,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        &cost_init,
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        114,
        51,
        214,
        24,
        ID_EP_COST,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        "",
        SS_NOPREFIX,
        18,
        86,
        316,
        42,
        ID_EP_PREVIEW,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_save(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        66,
        140,
        82,
        26,
        ID_EP_SAVE,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_clear_pos(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        156,
        140,
        82,
        26,
        ID_EP_CLEAR,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_cancel(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        246,
        140,
        82,
        26,
        ID_EP_CANCEL,
        font,
    );

    let mut state = Box::new(EditPosState {
        item: item.clone(),
        current_price,
        lang,
        dark: cfg.dark_mode,
        dpi,
        theme: DlgTheme::new(cfg.dark_mode),
        font,
        result: Cell::new(None),
        done: AtomicBool::new(false),
        shares_init: shares_init.clone(),
        cost_init: cost_init.clone(),
        save_fn: RefCell::new(Box::new(save_fn)),
    });
    update_edit_pos_preview(dlg, &state);

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const EditPosState<'_>) as isize,
        );
        SetFocus(ed_shares);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
    }
    state.result.get()
}

// ============================================================================
// 2. 新增自選股對話框（支援直接加入與背景線上搜尋）
// ============================================================================

const ID_ADD_SYM: i32 = 201;
const ID_ADD_SEARCH: i32 = 202;
const ID_ADD_MARKET: i32 = 203;
const ID_ADD_SHARES: i32 = 205;
const ID_ADD_COST: i32 = 206;
const ID_ADD_DIRECT: i32 = 207;
const ID_ADD_LIST: i32 = 208;
const ID_ADD_STATUS: i32 = 209;
const ID_ADD_CLOSE: i32 = 210;

struct AddStockState<'a> {
    lang: Lang,
    dark: bool,
    dpi: u32,
    theme: DlgTheme,
    font: HFONT,
    existing_keys: Vec<String>,
    added: RefCell<Vec<StockItem>>,
    results: RefCell<Vec<SearchResult>>,
    search_rx: SearchRx,
    verify_rx: VerifyRx,
    status_is_error: Cell<bool>,
    done: AtomicBool,
    alive: Arc<AtomicBool>,
    save_fn: SaveItemFn<'a, StockItem>,
}

fn add_stock_has_unsaved_position(hwnd: HWND) -> bool {
    [ID_ADD_SHARES, ID_ADD_COST].iter().any(|&id| {
        let raw = get_ctrl_text(hwnd, id);
        if raw.trim().is_empty() {
            return false;
        }
        match parse_optional_nonneg_decimal(&raw) {
            Ok(v) => v != 0.0,
            Err(()) => true,
        }
    })
}

fn read_add_position(hwnd: HWND, st: &AddStockState<'_>) -> Option<(f64, f64)> {
    let Some(shares) =
        validate_decimal_field(hwnd, ID_ADD_SHARES, st.lang, st.dark, st.lang.add_title())
    else {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_number_msg());
        return None;
    };
    let Some(avg_cost) =
        validate_decimal_field(hwnd, ID_ADD_COST, st.lang, st.dark, st.lang.add_title())
    else {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_number_msg());
        return None;
    };
    if (shares > 0.0) != (avg_cost > 0.0) {
        let msg = st.lang.invalid_partial_position_msg();
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, msg);
        show_themed_message(
            hwnd,
            st.lang.add_title(),
            msg,
            MsgKind::Warn,
            st.dark,
            st.lang,
        );
        let focus_id = if shares == 0.0 {
            ID_ADD_SHARES
        } else {
            ID_ADD_COST
        };
        unsafe {
            SetFocus(GetDlgItem(hwnd, focus_id));
        }
        return None;
    }
    Some((shares, avg_cost))
}

fn try_push_stock(hwnd: HWND, st: &AddStockState<'_>, item: StockItem) {
    let key = item.key();
    if st.existing_keys.iter().any(|k| k == &key) {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.add_err_duplicate());
        show_themed_message(
            hwnd,
            st.lang.add_title(),
            st.lang.add_err_duplicate(),
            MsgKind::Warn,
            st.dark,
            st.lang,
        );
        return;
    }
    let save_res = {
        let mut cb = st.save_fn.borrow_mut();
        cb(&item)
    };
    if let Err((lang, err)) = save_res {
        st.status_is_error.set(false);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.search_results_header());
        show_save_failed_alert(hwnd, st.dark, lang, &err);
        return;
    }
    st.status_is_error.set(false);
    st.added.borrow_mut().push(item);
    st.done.store(true, Ordering::Release);
}

unsafe extern "system" fn add_stock_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AddStockState<'_> };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if msg == WM_CTLCOLORSTATIC && lparam != 0 {
        let ctrl_id = unsafe { GetDlgCtrlID(lparam as HWND) };
        if ctrl_id == ID_ADD_STATUS && st.status_is_error.get() {
            let hdc = wparam as HDC;
            let err_col = if st.dark {
                rgb(248, 113, 113)
            } else {
                rgb(200, 30, 30)
            };
            unsafe {
                SetTextColor(hdc, err_col);
                SetBkColor(hdc, st.theme.bg_col);
                SetBkMode(hdc, TRANSPARENT as i32);
            }
            return st.theme.bg_brush as LRESULT;
        }
    }

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_ADD_DIRECT as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let label = match id {
                    ID_ADD_SEARCH => st.lang.btn_search(),
                    ID_ADD_DIRECT => st.lang.btn_add_direct(),
                    ID_ADD_CLOSE => st.lang.btn_close(),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, id == ID_ADD_DIRECT, st.font, st.dpi);
                return 1;
            }
            0
        }
        WM_APP_DLG_ASYNC => {
            if wparam == 1 {
                let recv_verify = {
                    let mut rx_opt = st.verify_rx.borrow_mut();
                    if let Some(rx) = rx_opt.as_ref() {
                        match rx.try_recv() {
                            Ok(res) => {
                                *rx_opt = None;
                                Some(res)
                            }
                            Err(_) => None,
                        }
                    } else {
                        None
                    }
                };
                if let Some((mut item, verify_res)) = recv_verify {
                    set_ctrl_enabled(hwnd, ID_ADD_DIRECT, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SEARCH, true);
                    set_ctrl_enabled(hwnd, ID_ADD_LIST, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SYM, true);
                    set_ctrl_enabled(hwnd, ID_ADD_MARKET, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SHARES, true);
                    set_ctrl_enabled(hwnd, ID_ADD_COST, true);
                    match verify_res {
                        Ok(real_name) => {
                            item.name = real_name;
                            try_push_stock(hwnd, st, item);
                        }
                        Err(qe) => {
                            st.status_is_error.set(true);
                            if qe.is_network_error() {
                                let msg = qe.summary(st.lang);
                                set_ctrl_text(hwnd, ID_ADD_STATUS, &msg);
                                show_themed_message(
                                    hwnd,
                                    st.lang.add_title(),
                                    &msg,
                                    MsgKind::Warn,
                                    st.dark,
                                    st.lang,
                                );
                            } else {
                                set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.symbol_not_found());
                            }
                        }
                    }
                }
                return 0;
            }
            let recv_res = {
                let mut rx_opt = st.search_rx.borrow_mut();
                if let Some(rx) = rx_opt.as_ref() {
                    match rx.try_recv() {
                        Ok(res) => {
                            *rx_opt = None;
                            Some(res)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                }
            };
            if let Some(res) = recv_res {
                set_ctrl_enabled(hwnd, ID_ADD_SEARCH, true);
                set_ctrl_enabled(hwnd, ID_ADD_DIRECT, true);
                set_ctrl_enabled(hwnd, ID_ADD_LIST, true);
                let lb = unsafe { GetDlgItem(hwnd, ID_ADD_LIST) };
                unsafe {
                    SendMessageW(lb, LB_RESETCONTENT, 0, 0);
                    SendMessageW(lb, LB_SETHORIZONTALEXTENT, 0, 0);
                }
                match res {
                    Ok(list) => {
                        let is_empty = list.is_empty();
                        st.status_is_error.set(is_empty);
                        let mut max_w: i32 = 0;
                        let hdc = if !is_empty {
                            unsafe { CreateCompatibleDC(ptr::null_mut()) }
                        } else {
                            ptr::null_mut()
                        };
                        let list_font = if !hdc.is_null() {
                            font_regular(sc(st.dpi, 13))
                        } else {
                            ptr::null_mut()
                        };
                        for r in &list {
                            let line = format!(
                                "[{}] {} - {} ({})",
                                r.market.badge(),
                                r.symbol,
                                r.name,
                                r.exchange
                            );
                            if !hdc.is_null() && !list_font.is_null() {
                                let w_px = measure_text_width_gdi(hdc, &line, list_font);
                                if w_px > max_w {
                                    max_w = w_px;
                                }
                            }
                            let w = to_wide(&line);
                            unsafe {
                                SendMessageW(lb, LB_ADDSTRING, 0, w.as_ptr() as isize);
                            }
                        }
                        if !list_font.is_null() {
                            unsafe {
                                DeleteObject(list_font as _);
                            }
                        }
                        if !hdc.is_null() {
                            unsafe {
                                DeleteDC(hdc);
                            }
                        }
                        let extent = if is_empty || max_w <= 0 {
                            0
                        } else {
                            (max_w + sc(st.dpi, 24)) as usize
                        };
                        unsafe {
                            SendMessageW(lb, LB_SETHORIZONTALEXTENT, extent, 0);
                        }
                        *st.results.borrow_mut() = list;
                        set_ctrl_text(
                            hwnd,
                            ID_ADD_STATUS,
                            if is_empty {
                                st.lang.search_no_results()
                            } else {
                                st.lang.search_results_header()
                            },
                        );
                    }
                    Err(qe) => {
                        st.status_is_error.set(true);
                        set_ctrl_text(hwnd, ID_ADD_STATUS, &qe.summary(st.lang));
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            if id == ID_ADD_SYM && code == EN_CHANGE {
                if st.status_is_error.get() {
                    st.status_is_error.set(false);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.search_results_header());
                }
                let sym = get_ctrl_text(hwnd, ID_ADD_SYM);
                if !sym.trim().is_empty() {
                    let cb = unsafe { GetDlgItem(hwnd, ID_ADD_MARKET) };
                    let idx = if guess_market(&sym) == Market::Tw {
                        0
                    } else {
                        1
                    };
                    unsafe {
                        SendMessageW(cb, CB_SETCURSEL, idx, 0);
                    }
                }
            } else if id == ID_ADD_SEARCH {
                if st.search_rx.borrow().is_some() || st.verify_rx.borrow().is_some() {
                    return 0;
                }
                let query = get_ctrl_text(hwnd, ID_ADD_SYM).trim().to_string();
                if query.is_empty() {
                    st.status_is_error.set(true);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_symbol_format_msg());
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                    }
                    return 0;
                }
                st.status_is_error.set(false);
                set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.searching());
                set_ctrl_enabled(hwnd, ID_ADD_SEARCH, false);
                set_ctrl_enabled(hwnd, ID_ADD_DIRECT, false);
                set_ctrl_enabled(hwnd, ID_ADD_LIST, false);
                let (tx, rx) = mpsc::channel();
                *st.search_rx.borrow_mut() = Some(rx);
                let hwnd_num = hwnd as usize;
                let alive = st.alive.clone();
                thread::spawn(move || {
                    let r = search_symbols(&query);
                    if alive.load(Ordering::Acquire) {
                        let _ = tx.send(r);
                        unsafe {
                            PostMessageW(hwnd_num as HWND, WM_APP_DLG_ASYNC, 0, 0);
                        }
                    }
                });
            } else if id == ID_ADD_DIRECT || id == IDOK {
                if st.search_rx.borrow().is_some() || st.verify_rx.borrow().is_some() {
                    return 0;
                }
                let sym = get_ctrl_text(hwnd, ID_ADD_SYM).trim().to_uppercase();
                if sym.is_empty() {
                    st.status_is_error.set(true);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_symbol_format_msg());
                    show_themed_message(
                        hwnd,
                        st.lang.add_title(),
                        st.lang.invalid_symbol_format_msg(),
                        MsgKind::Warn,
                        st.dark,
                        st.lang,
                    );
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                    }
                    return 0;
                }
                let cb = unsafe { GetDlgItem(hwnd, ID_ADD_MARKET) };
                let mkt = if unsafe { SendMessageW(cb, CB_GETCURSEL, 0, 0) } == 0 {
                    Market::Tw
                } else {
                    Market::Us
                };
                if !is_valid_stock_symbol_format(&sym, mkt) {
                    st.status_is_error.set(true);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_symbol_format_msg());
                    show_themed_message(
                        hwnd,
                        st.lang.add_title(),
                        st.lang.invalid_symbol_format_msg(),
                        MsgKind::Warn,
                        st.dark,
                        st.lang,
                    );
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                    }
                    return 0;
                }
                let Some((shares, avg_cost)) = read_add_position(hwnd, st) else {
                    return 0;
                };
                let matched_name = {
                    let results = st.results.borrow();
                    results
                        .iter()
                        .find(|r| r.market == mkt && r.symbol.eq_ignore_ascii_case(&sym))
                        .map(|r| r.name.clone())
                };
                let item = StockItem {
                    symbol: sym.clone(),
                    name: matched_name.clone().unwrap_or_else(|| sym.clone()),
                    market: mkt,
                    shares,
                    avg_cost,
                };
                if st.existing_keys.iter().any(|k| k == &item.key()) || matched_name.is_some() {
                    try_push_stock(hwnd, st, item);
                } else {
                    st.status_is_error.set(false);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.verifying_symbol());
                    set_ctrl_enabled(hwnd, ID_ADD_DIRECT, false);
                    set_ctrl_enabled(hwnd, ID_ADD_SEARCH, false);
                    set_ctrl_enabled(hwnd, ID_ADD_LIST, false);
                    set_ctrl_enabled(hwnd, ID_ADD_SYM, false);
                    set_ctrl_enabled(hwnd, ID_ADD_MARKET, false);
                    set_ctrl_enabled(hwnd, ID_ADD_SHARES, false);
                    set_ctrl_enabled(hwnd, ID_ADD_COST, false);
                    let (tx, rx) = mpsc::channel();
                    *st.verify_rx.borrow_mut() = Some(rx);
                    let hwnd_num = hwnd as usize;
                    let alive = st.alive.clone();
                    thread::spawn(move || {
                        let res = verify_stock_symbol(&sym, mkt);
                        if alive.load(Ordering::Acquire) {
                            let _ = tx.send((item, res));
                            unsafe {
                                PostMessageW(hwnd_num as HWND, WM_APP_DLG_ASYNC, 1, 0);
                            }
                        }
                    });
                }
            } else if id == ID_ADD_LIST && (code == LBN_DBLCLK || code == LBN_SELCHANGE) {
                if code == LBN_DBLCLK && st.verify_rx.borrow().is_some() {
                    return 0;
                }
                let lb = unsafe { GetDlgItem(hwnd, ID_ADD_LIST) };
                let sel = unsafe { SendMessageW(lb, LB_GETCURSEL, 0, 0) };
                let picked = if sel >= 0 {
                    st.results.borrow().get(sel as usize).cloned()
                } else {
                    None
                };
                if let Some(r) = picked {
                    if code == LBN_DBLCLK {
                        let Some((shares, avg_cost)) = read_add_position(hwnd, st) else {
                            return 0;
                        };
                        let item = StockItem {
                            symbol: r.symbol,
                            name: r.name,
                            market: r.market,
                            shares,
                            avg_cost,
                        };
                        try_push_stock(hwnd, st, item);
                    } else {
                        set_ctrl_text(hwnd, ID_ADD_SYM, &r.symbol);
                        let cb = unsafe { GetDlgItem(hwnd, ID_ADD_MARKET) };
                        let idx = if r.market == Market::Tw { 0 } else { 1 };
                        unsafe {
                            SendMessageW(cb, CB_SETCURSEL, idx, 0);
                        }
                    }
                }
            } else if id == ID_ADD_CLOSE || id == IDCANCEL {
                if add_stock_has_unsaved_position(hwnd)
                    && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.add_title())
                {
                    return 0;
                }
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            if add_stock_has_unsaved_position(hwnd)
                && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.add_title())
            {
                return 0;
            }
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.alive.store(false, Ordering::Release);
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「新增自選股」對話框（透過 `save_fn` 交易式寫入；失敗時彈出警示並保留使用者輸入）
pub fn open_add_stock_dialog<F>(parent: HWND, cfg: &AppConfig, save_fn: F) -> Vec<StockItem>
where
    F: FnMut(&StockItem) -> Result<(), (Lang, String)>,
{
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_AddStockDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(add_stock_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 442, 346);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.add_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return Vec::new();
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let small_font = font_regular(sc(dpi, 12));

    // 頂部輸入提示
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.add_prompt(),
        SS_NOPREFIX,
        18,
        14,
        408,
        20,
        0,
        small_font,
    );

    // 代碼輸入 + 線上搜尋按鈕
    let ed_sym = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        18,
        38,
        290,
        25,
        ID_ADD_SYM,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_search(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        316,
        37,
        108,
        27,
        ID_ADD_SEARCH,
        font,
    );

    // 市場選擇（與下方欄位統一對齊 x=112）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_market(),
        SS_NOPREFIX,
        18,
        78,
        90,
        22,
        0,
        font,
    );
    let cb_mkt = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
        112,
        75,
        136,
        120,
        ID_ADD_MARKET,
        font,
    );
    unsafe {
        let w1 = to_wide(lang.market_tw());
        let w2 = to_wide(lang.market_us());
        SendMessageW(cb_mkt, CB_ADDSTRING, 0, w1.as_ptr() as isize);
        SendMessageW(cb_mkt, CB_ADDSTRING, 0, w2.as_ptr() as isize);
        SendMessageW(cb_mkt, CB_SETCURSEL, 0, 0);
    }

    // 持有數量與持有成本（選填，整齊雙欄對齊）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_shares(),
        SS_NOPREFIX,
        18,
        112,
        90,
        22,
        0,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "0",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        112,
        109,
        104,
        25,
        ID_ADD_SHARES,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_avg_cost(),
        SS_NOPREFIX,
        230,
        112,
        82,
        22,
        0,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "0",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        316,
        109,
        108,
        25,
        ID_ADD_COST,
        font,
    );

    // 線上搜尋結果列表（加大高度，雙擊直接加入）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.search_results_header(),
        SS_NOPREFIX,
        18,
        144,
        406,
        34,
        ID_ADD_STATUS,
        small_font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "LISTBOX",
        "",
        WS_BORDER | WS_VSCROLL | WS_HSCROLL | WS_TABSTOP | LBS_NOTIFY as u32,
        18,
        180,
        406,
        112,
        ID_ADD_LIST,
        font,
    );

    // 底部操作按鈕（右對齊精巧比例）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_add_direct(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        214,
        304,
        118,
        27,
        ID_ADD_DIRECT,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_close(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        340,
        304,
        84,
        27,
        ID_ADD_CLOSE,
        font,
    );

    let mut state = Box::new(AddStockState {
        lang,
        dark,
        dpi,
        theme: DlgTheme::new(cfg.dark_mode),
        font,
        existing_keys: cfg.watchlist.iter().map(|s| s.key()).collect(),
        added: RefCell::new(Vec::new()),
        results: RefCell::new(Vec::new()),
        search_rx: RefCell::new(None),
        verify_rx: RefCell::new(None),
        status_is_error: Cell::new(false),
        done: AtomicBool::new(false),
        alive: Arc::new(AtomicBool::new(true)),
        save_fn: RefCell::new(Box::new(save_fn)),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const AddStockState<'_>) as isize,
        );
        SetFocus(ed_sym);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(small_font as _);
    }
    state.added.into_inner()
}

// ============================================================================
// 3. 設定對話框（分頁介面：一般 / 外觀 / 刷新 / 關於 + Windows 自動啟動）
// ============================================================================

const ID_SET_REFRESH: i32 = 301;
const ID_SET_SMART_HRS: i32 = 302;
const ID_SET_PAUSE_MIN: i32 = 303;
const ID_SET_US_EXT: i32 = 304;
const ID_SET_LANG: i32 = 305;
const ID_SET_COLOR: i32 = 306;
const ID_SET_OPACITY: i32 = 307;
const ID_SET_DARK: i32 = 308;
const ID_SET_TOP: i32 = 309;
const ID_SET_CHECK_UPD: i32 = 310;
const ID_SET_UPD_STATUS: i32 = 311;
const ID_SET_DOWNLOAD: i32 = 312;
const ID_SET_SAVE: i32 = 313;
const ID_SET_CANCEL: i32 = 314;
const ID_SET_AUTOSTART: i32 = 315;
const ID_SET_LOSS_ALERT: i32 = 316;
const ID_SET_TAB_GENERAL: i32 = 320;
const ID_SET_TAB_APPEARANCE: i32 = 321;
const ID_SET_TAB_REFRESH: i32 = 322;
const ID_SET_TAB_ABOUT: i32 = 323;
const ID_SET_ABOUT_AUTHOR_LBL: i32 = 324;
const ID_SET_ABOUT_AUTHOR: i32 = 325;
const ID_SET_ABOUT_FAQ_LBL: i32 = 326;
const ID_SET_ABOUT_FAQ: i32 = 327;
const ID_SET_WEBSITE: i32 = 328;
const ID_SET_REPORT_ISSUE: i32 = 329;

const OPACITY_STEPS: [f32; 8] = [1.0, 0.92, 0.85, 0.75, 0.65, 0.50, 0.35, 0.25];

struct SettingsState<'a> {
    cfg: RefCell<AppConfig>,
    /// 開啟對話框時的初始設定快照（用於判斷是否有未儲存的變更）
    init: AppConfig,
    lang: Lang,
    dark: bool,
    is_store: bool,
    dpi: u32,
    dlg_w: i32,
    theme: DlgTheme,
    tab_font: HFONT,
    tab_font_active: HFONT,
    small_font: HFONT,
    active_tab: Cell<usize>,
    tab_btns: [HWND; 4],
    tab_ctrls: [Vec<HWND>; 4],
    initial_autostart: bool,
    autostart_supported: bool,
    saved: Cell<bool>,
    done: AtomicBool,
    alive: Arc<AtomicBool>,
    update_rx: RefCell<Option<Receiver<Result<UpdateCheckResult, UpdateError>>>>,
    download_url: RefCell<Option<String>>,
    save_fn: SaveItemFn<'a, AppConfig>,
}

fn switch_settings_tab(dlg: HWND, st: &SettingsState<'_>, tab: usize) {
    if tab >= 4 {
        return;
    }
    st.active_tab.set(tab);
    let (target_h, btn_y) = if tab == 3 {
        (dlg_outer_size(st.dpi, 444, 516).1, sc(st.dpi, 472))
    } else {
        (dlg_outer_size(st.dpi, 444, 260).1, sc(st.dpi, 216))
    };
    let btn_w = sc(st.dpi, 84);
    let btn_h = sc(st.dpi, 26);
    unsafe {
        let (wa_x, wa_y, wa_w, wa_h) = monitor_work_area(dlg);
        let mut wr: RECT = std::mem::zeroed();
        let mut pos_flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        let mut new_x = 0;
        let mut new_y = 0;
        if GetWindowRect(dlg, &mut wr) != 0 {
            let max_x = (wa_x + wa_w - st.dlg_w).max(wa_x);
            let max_y = (wa_y + wa_h - target_h).max(wa_y);
            let cx = wr.left.clamp(wa_x, max_x);
            let cy = wr.top.clamp(wa_y, max_y);
            if cx != wr.left || cy != wr.top {
                new_x = cx;
                new_y = cy;
                pos_flags = SWP_NOZORDER | SWP_NOACTIVATE;
            }
        }
        SetWindowPos(
            dlg,
            ptr::null_mut(),
            new_x,
            new_y,
            st.dlg_w,
            target_h,
            pos_flags,
        );
        let save_btn = GetDlgItem(dlg, ID_SET_SAVE);
        if !save_btn.is_null() {
            SetWindowPos(
                save_btn,
                ptr::null_mut(),
                sc(st.dpi, 250),
                btn_y,
                btn_w,
                btn_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let cancel_btn = GetDlgItem(dlg, ID_SET_CANCEL);
        if !cancel_btn.is_null() {
            SetWindowPos(
                cancel_btn,
                ptr::null_mut(),
                sc(st.dpi, 342),
                btn_y,
                btn_w,
                btn_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let issue_btn = GetDlgItem(dlg, ID_SET_REPORT_ISSUE);
        if !issue_btn.is_null() {
            SetWindowPos(
                issue_btn,
                ptr::null_mut(),
                sc(st.dpi, 18),
                btn_y + sc(st.dpi, 2),
                sc(st.dpi, 78),
                sc(st.dpi, 22),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        for (i, ctrls) in st.tab_ctrls.iter().enumerate() {
            let cmd = if i == tab { SW_SHOW } else { SW_HIDE };
            for &h in ctrls {
                if !h.is_null() {
                    ShowWindow(h, cmd);
                }
            }
        }
        for &tb in &st.tab_btns {
            if !tb.is_null() {
                InvalidateRect(tb, ptr::null(), 0);
            }
        }
        InvalidateRect(dlg, ptr::null(), 1);
    }
}

fn draw_settings_tab(st: &SettingsState<'_>, dis: &DRAWITEMSTRUCT, tab_idx: usize) {
    let is_active = tab_idx == st.active_tab.get();
    let is_disabled = (dis.itemState & ODS_DISABLED) != 0;
    let is_pressed = (dis.itemState & ODS_SELECTED) != 0;
    let is_hovered = !is_disabled && !is_pressed && is_btn_hovered(dis.hwndItem);
    let is_focused = (dis.itemState & ODS_FOCUS) != 0 && !is_disabled;
    let (bg_col, txt_col, accent_col) = if st.dark {
        (
            if is_disabled {
                rgb(24, 29, 39)
            } else if is_active {
                rgb(38, 46, 62)
            } else if is_pressed {
                rgb(32, 39, 52)
            } else if is_hovered {
                rgb(32, 40, 54)
            } else {
                rgb(24, 29, 39)
            },
            if is_disabled {
                rgb(94, 106, 128)
            } else if is_active {
                rgb(238, 244, 255)
            } else if is_hovered {
                rgb(206, 218, 236)
            } else {
                rgb(154, 166, 188)
            },
            rgb(78, 161, 255),
        )
    } else {
        (
            if is_disabled {
                rgb(246, 248, 252)
            } else if is_active {
                rgb(255, 255, 255)
            } else if is_pressed {
                rgb(234, 240, 249)
            } else if is_hovered {
                rgb(236, 242, 250)
            } else {
                rgb(246, 248, 252)
            },
            if is_disabled {
                rgb(150, 160, 176)
            } else if is_active {
                rgb(22, 92, 192)
            } else if is_hovered {
                rgb(48, 66, 98)
            } else {
                rgb(94, 104, 122)
            },
            rgb(28, 110, 214),
        )
    };

    let label = match tab_idx {
        0 => st.lang.tab_general(),
        1 => st.lang.tab_appearance(),
        2 => st.lang.tab_refresh(),
        _ => st.lang.tab_about(),
    };

    unsafe {
        let hdc = dis.hDC;
        let rc = dis.rcItem;
        let bg_brush = CreateSolidBrush(bg_col);
        FillRect(hdc, &rc, bg_brush);
        DeleteObject(bg_brush as _);

        let bar_h = sc(st.dpi, 2).max(2);
        if is_active && !is_disabled {
            let bar_rc = RECT {
                left: rc.left + sc(st.dpi, 6),
                top: rc.bottom - bar_h,
                right: rc.right - sc(st.dpi, 6),
                bottom: rc.bottom,
            };
            let accent_brush = CreateSolidBrush(accent_col);
            FillRect(hdc, &bar_rc, accent_brush);
            DeleteObject(accent_brush as _);
        }

        if is_focused {
            let inset = sc(st.dpi, 3).max(2);
            let bot_inset = if is_active {
                (bar_h + sc(st.dpi, 2)).max(inset)
            } else {
                inset
            };
            if rc.right - rc.left > inset * 2 + 2 && rc.bottom - rc.top > inset + bot_inset + 2 {
                let focus_col = if st.dark {
                    rgb(147, 197, 253)
                } else {
                    rgb(37, 99, 235)
                };
                let fpen = CreatePen(PS_DOT, 1, focus_col);
                let old_fp = SelectObject(hdc, fpen as _);
                let old_fb = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
                SetBkMode(hdc, TRANSPARENT as i32);
                RoundRect(
                    hdc,
                    rc.left + inset,
                    rc.top + inset,
                    rc.right - inset,
                    rc.bottom - bot_inset,
                    sc(st.dpi, 3).max(2),
                    sc(st.dpi, 3).max(2),
                );
                SelectObject(hdc, old_fb);
                SelectObject(hdc, old_fp);
                DeleteObject(fpen as _);
            }
        }

        let font = if is_active {
            st.tab_font_active
        } else {
            st.tab_font
        };
        let old_font = SelectObject(hdc, font as _);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, txt_col);
        let mut txt_rc = rc;
        let w = to_wide(label);
        DrawTextW(
            hdc,
            w.as_ptr(),
            (w.len() as i32) - 1,
            &mut txt_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, old_font);
    }
}

fn draw_blue_primary_button(st: &SettingsState<'_>, dis: &DRAWITEMSTRUCT, label: &str) {
    draw_themed_dlg_button(dis, label, st.dark, true, st.tab_font, st.dpi);
}

fn draw_green_issue_button(st: &SettingsState<'_>, dis: &DRAWITEMSTRUCT, label: &str) {
    let is_disabled = (dis.itemState & ODS_DISABLED) != 0;
    let is_pressed = (dis.itemState & ODS_SELECTED) != 0;
    let is_hovered = !is_disabled && !is_pressed && is_btn_hovered(dis.hwndItem);
    let (bg_col, border_col, txt_col) = if is_disabled {
        if st.dark {
            (rgb(30, 36, 48), rgb(46, 54, 72), rgb(94, 106, 128))
        } else {
            (rgb(234, 238, 244), rgb(208, 214, 224), rgb(150, 160, 176))
        }
    } else if st.dark {
        (
            if is_pressed {
                rgb(24, 36, 29)
            } else if is_hovered {
                rgb(40, 60, 48)
            } else {
                rgb(30, 44, 36)
            },
            if is_hovered {
                rgb(86, 136, 104)
            } else {
                rgb(68, 108, 84)
            },
            rgb(148, 204, 168),
        )
    } else {
        (
            if is_pressed {
                rgb(214, 234, 220)
            } else if is_hovered {
                rgb(222, 242, 228)
            } else {
                rgb(238, 246, 240)
            },
            if is_hovered {
                rgb(118, 172, 138)
            } else {
                rgb(154, 194, 168)
            },
            rgb(48, 104, 68),
        )
    };
    let focus_col = if st.dark {
        rgb(147, 197, 253)
    } else {
        rgb(48, 104, 68)
    };
    draw_themed_button_colors(
        dis.hDC,
        dis.rcItem,
        label,
        st.dark,
        bg_col,
        border_col,
        txt_col,
        focus_col,
        dis.itemState,
        st.small_font,
        st.dpi,
    );
}

/// 判斷設定對話框目前控制項是否與初始快照不同（有未儲存的變更）
fn settings_is_dirty(hwnd: HWND, st: &SettingsState<'_>) -> bool {
    let init = &st.init;
    // 語系
    let l_idx = unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_LANG), CB_GETCURSEL, 0, 0) } as usize;
    let init_lang_idx = match init.language {
        LanguageSetting::Auto => 0,
        LanguageSetting::ZhTw => 1,
        LanguageSetting::ZhCn => 2,
        LanguageSetting::En => 3,
        LanguageSetting::Ja => 4,
    };
    if l_idx != init_lang_idx {
        return true;
    }
    // 漲跌配色
    let c_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_COLOR), CB_GETCURSEL, 0, 0) } as usize;
    let init_color_idx = match init.color_scheme {
        ColorScheme::TwRedUp => 0,
        ColorScheme::UsGreenUp => 1,
        ColorScheme::AutoByMarket => 2,
    };
    if c_idx != init_color_idx {
        return true;
    }
    // 浮動透明度（以最接近的步階索引比對，避免非整數百分比造成誤判）
    let o_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_OPACITY), CB_GETCURSEL, 0, 0) } as usize;
    let mut init_op_idx = 0usize;
    let mut best = f32::MAX;
    for (i, &val) in OPACITY_STEPS.iter().enumerate() {
        let d = (val - init.opacity).abs();
        if d < best {
            best = d;
            init_op_idx = i;
        }
    }
    if o_idx != init_op_idx {
        return true;
    }
    // 刷新頻率
    let modes = RefreshMode::all();
    let r_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_REFRESH), CB_GETCURSEL, 0, 0) } as usize;
    let init_ref_idx = modes
        .iter()
        .position(|m| *m == init.refresh_mode)
        .unwrap_or(1);
    if r_idx != init_ref_idx {
        return true;
    }
    // 各項勾選開關
    if is_checked(hwnd, ID_SET_SMART_HRS) != init.smart_market_hours {
        return true;
    }
    if is_checked(hwnd, ID_SET_PAUSE_MIN) != init.pause_when_minimized {
        return true;
    }
    if is_checked(hwnd, ID_SET_US_EXT) != init.include_us_extended {
        return true;
    }
    if is_checked(hwnd, ID_SET_DARK) != init.dark_mode {
        return true;
    }
    if is_checked(hwnd, ID_SET_TOP) != init.always_on_top {
        return true;
    }
    if st.autostart_supported && is_checked(hwnd, ID_SET_AUTOSTART) != st.initial_autostart {
        return true;
    }
    // 虧損警示門檻（留空視為 0；格式錯誤視為有變更）
    let loss_raw = get_ctrl_text(hwnd, ID_SET_LOSS_ALERT);
    let loss_trimmed = loss_raw.trim();
    let loss_trimmed = loss_trimmed
        .strip_suffix('%')
        .unwrap_or(loss_trimmed)
        .trim();
    match parse_optional_nonneg_decimal(loss_trimmed) {
        Ok(v) => (v - init.loss_alert_pct).abs() > 1e-6,
        Err(()) => true,
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SettingsState<'_> };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if msg == WM_ERASEBKGND {
        let hdc = wparam as HDC;
        let active_tab = st.active_tab.get();
        unsafe {
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(hdc, &rc, st.theme.bg_brush);
            let div_col = if st.dark {
                rgb(46, 54, 72)
            } else {
                rgb(216, 222, 232)
            };
            let div_brush = CreateSolidBrush(div_col);
            let div_h = sc(st.dpi, 1).max(1);
            let top_div = RECT {
                left: sc(st.dpi, 16),
                top: sc(st.dpi, 42),
                right: rc.right - sc(st.dpi, 16),
                bottom: sc(st.dpi, 42) + div_h,
            };
            FillRect(hdc, &top_div, div_brush);
            if active_tab == 3 {
                let mid_div = RECT {
                    left: sc(st.dpi, 18),
                    top: sc(st.dpi, 186),
                    right: rc.right - sc(st.dpi, 18),
                    bottom: sc(st.dpi, 186) + div_h,
                };
                FillRect(hdc, &mid_div, div_brush);
            }
            let bot_y = if active_tab == 3 {
                sc(st.dpi, 460)
            } else {
                sc(st.dpi, 204)
            };
            let bot_div = RECT {
                left: sc(st.dpi, 16),
                top: bot_y,
                right: rc.right - sc(st.dpi, 16),
                bottom: bot_y + div_h,
            };
            FillRect(hdc, &bot_div, div_brush);
            DeleteObject(div_brush as _);
        }
        return 1;
    }

    if msg == WM_CTLCOLORSTATIC && lparam != 0 {
        let ctrl_id = unsafe { GetDlgCtrlID(lparam as HWND) };
        let hdc = wparam as HDC;
        if ctrl_id == ID_SET_ABOUT_AUTHOR || ctrl_id == ID_SET_ABOUT_FAQ {
            unsafe {
                SetTextColor(hdc, st.theme.text_col);
                SetBkColor(hdc, st.theme.edit_bg);
                SetBkMode(hdc, OPAQUE as i32);
            }
            return st.theme.edit_brush as LRESULT;
        }
        if ctrl_id == ID_SET_ABOUT_AUTHOR_LBL || ctrl_id == ID_SET_ABOUT_FAQ_LBL {
            let lbl_col = if st.dark {
                rgb(245, 175, 55)
            } else {
                rgb(22, 92, 192)
            };
            unsafe {
                SetTextColor(hdc, lbl_col);
                SetBkColor(hdc, st.theme.bg_col);
                SetBkMode(hdc, TRANSPARENT as i32);
            }
            return st.theme.bg_brush as LRESULT;
        }
        if ctrl_id == ID_SET_UPD_STATUS && st.is_store {
            let note_col = if st.dark {
                rgb(56, 189, 248)
            } else {
                rgb(22, 92, 192)
            };
            unsafe {
                SetTextColor(hdc, note_col);
                SetBkColor(hdc, st.theme.bg_col);
                SetBkMode(hdc, TRANSPARENT as i32);
            }
            return st.theme.bg_brush as LRESULT;
        }
    }

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_SET_SAVE as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                if (ID_SET_TAB_GENERAL..=ID_SET_TAB_ABOUT).contains(&id) {
                    draw_settings_tab(st, dis, (id - ID_SET_TAB_GENERAL) as usize);
                    return 1;
                }
                if id == ID_SET_CHECK_UPD {
                    draw_blue_primary_button(st, dis, st.lang.btn_check_update());
                    return 1;
                }
                if id == ID_SET_REPORT_ISSUE {
                    draw_green_issue_button(st, dis, st.lang.btn_report_issue());
                    return 1;
                }
                let (label, primary) = match id {
                    ID_SET_WEBSITE => (st.lang.btn_go_website(), false),
                    ID_SET_DOWNLOAD => (st.lang.btn_download_update(), false),
                    ID_SET_SAVE => (st.lang.btn_save(), true),
                    ID_SET_CANCEL => (st.lang.btn_cancel(), false),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, primary, st.tab_font, st.dpi);
                return 1;
            }
            0
        }
        WM_APP_DLG_ASYNC => {
            let recv_res = {
                let mut rx_opt = st.update_rx.borrow_mut();
                if let Some(rx) = rx_opt.as_ref() {
                    match rx.try_recv() {
                        Ok(res) => {
                            *rx_opt = None;
                            Some(res)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                }
            };
            if let Some(res) = recv_res {
                set_ctrl_enabled(hwnd, ID_SET_CHECK_UPD, true);
                match res {
                    Ok(info) if info.has_update => {
                        st.cfg.borrow_mut().last_update_check = chrono::Utc::now().timestamp();
                        *st.download_url.borrow_mut() = Some(info.download_url);
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_available(&info.latest_version),
                        );
                        set_ctrl_enabled(hwnd, ID_SET_DOWNLOAD, true);
                    }
                    Ok(info) => {
                        st.cfg.borrow_mut().last_update_check = chrono::Utc::now().timestamp();
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_up_to_date(&info.latest_version),
                        );
                    }
                    Err(ue) => {
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_failed(&ue.summary(st.lang)),
                        );
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if (ID_SET_TAB_GENERAL..=ID_SET_TAB_ABOUT).contains(&id) {
                switch_settings_tab(hwnd, st, (id - ID_SET_TAB_GENERAL) as usize);
            } else if id == ID_SET_CHECK_UPD {
                if st.is_store {
                    if !open_store_update_page() {
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_failed(st.lang.store_unavailable()),
                        );
                    }
                } else if st.update_rx.borrow().is_none() {
                    set_ctrl_text(hwnd, ID_SET_UPD_STATUS, st.lang.update_checking());
                    *st.download_url.borrow_mut() = None;
                    set_ctrl_enabled(hwnd, ID_SET_CHECK_UPD, false);
                    set_ctrl_enabled(hwnd, ID_SET_DOWNLOAD, false);
                    let (tx, rx) = mpsc::channel();
                    *st.update_rx.borrow_mut() = Some(rx);
                    let hwnd_num = hwnd as usize;
                    let alive = st.alive.clone();
                    thread::spawn(move || {
                        let res = check_for_updates(env!("CARGO_PKG_VERSION"));
                        if alive.load(Ordering::Acquire) {
                            let _ = tx.send(res);
                            unsafe {
                                PostMessageW(hwnd_num as HWND, WM_APP_DLG_ASYNC, 0, 0);
                            }
                        }
                    });
                }
            } else if id == ID_SET_DOWNLOAD {
                let url_opt = st.download_url.borrow().clone();
                if let Some(url) = url_opt {
                    open_url_in_browser(&url);
                }
            } else if id == ID_SET_WEBSITE || id == ID_SET_REPORT_ISSUE {
                // 兩者皆刻意導向 GitHub Wiki
                open_url_in_browser(GITHUB_WIKI_URL);
            } else if id == ID_SET_SAVE || id == IDOK {
                let modes = RefreshMode::all();
                let r_idx =
                    unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_REFRESH), CB_GETCURSEL, 0, 0) }
                        as usize;
                let smart_market_hours = is_checked(hwnd, ID_SET_SMART_HRS);
                let pause_when_minimized = is_checked(hwnd, ID_SET_PAUSE_MIN);
                let include_us_extended = is_checked(hwnd, ID_SET_US_EXT);

                let l_idx =
                    unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_LANG), CB_GETCURSEL, 0, 0) };
                let language = match l_idx {
                    1 => LanguageSetting::ZhTw,
                    2 => LanguageSetting::ZhCn,
                    3 => LanguageSetting::En,
                    4 => LanguageSetting::Ja,
                    _ => LanguageSetting::Auto,
                };

                let c_idx =
                    unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_COLOR), CB_GETCURSEL, 0, 0) };
                let color_scheme = match c_idx {
                    1 => ColorScheme::UsGreenUp,
                    2 => ColorScheme::AutoByMarket,
                    _ => ColorScheme::TwRedUp,
                };

                let o_idx =
                    unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_OPACITY), CB_GETCURSEL, 0, 0) }
                        as usize;

                let dark_mode = is_checked(hwnd, ID_SET_DARK);
                let always_on_top = is_checked(hwnd, ID_SET_TOP);
                let loss_raw = get_ctrl_text(hwnd, ID_SET_LOSS_ALERT);
                let loss_trimmed = loss_raw.trim();
                let loss_trimmed = loss_trimmed
                    .strip_suffix('%')
                    .unwrap_or(loss_trimmed)
                    .trim();
                let loss_val = match parse_optional_nonneg_decimal(loss_trimmed) {
                    Ok(v) if v <= 100.0 => v,
                    Ok(_) => {
                        switch_settings_tab(hwnd, st, 1);
                        show_themed_message(
                            hwnd,
                            st.lang.settings_title(),
                            st.lang.invalid_percent_msg(),
                            MsgKind::Warn,
                            st.dark,
                            st.lang,
                        );
                        unsafe {
                            SetFocus(GetDlgItem(hwnd, ID_SET_LOSS_ALERT));
                        }
                        return 0;
                    }
                    Err(()) => {
                        switch_settings_tab(hwnd, st, 1);
                        show_themed_message(
                            hwnd,
                            st.lang.settings_title(),
                            st.lang.invalid_number_msg(),
                            MsgKind::Warn,
                            st.dark,
                            st.lang,
                        );
                        unsafe {
                            SetFocus(GetDlgItem(hwnd, ID_SET_LOSS_ALERT));
                        }
                        return 0;
                    }
                };

                let mut new_cfg = st.cfg.borrow().clone();
                if r_idx < modes.len() {
                    new_cfg.refresh_mode = modes[r_idx];
                }
                new_cfg.smart_market_hours = smart_market_hours;
                new_cfg.pause_when_minimized = pause_when_minimized;
                new_cfg.include_us_extended = include_us_extended;
                new_cfg.language = language;
                new_cfg.color_scheme = color_scheme;
                if o_idx < OPACITY_STEPS.len() {
                    new_cfg.opacity = OPACITY_STEPS[o_idx];
                }
                new_cfg.dark_mode = dark_mode;
                new_cfg.always_on_top = always_on_top;
                new_cfg.loss_alert_pct = loss_val;

                let save_res = {
                    let mut cb = st.save_fn.borrow_mut();
                    cb(&new_cfg)
                };
                if let Err((lang, err)) = save_res {
                    show_save_failed_alert(hwnd, st.dark, lang, &err);
                    return 0;
                }
                *st.cfg.borrow_mut() = new_cfg;
                st.saved.set(true);

                // 啟用時一律重寫（修正失效路徑）；停用時僅在原本已啟用才移除
                if st.autostart_supported {
                    let new_autostart = is_checked(hwnd, ID_SET_AUTOSTART);
                    if (new_autostart || st.initial_autostart != new_autostart)
                        && !set_windows_autostart(new_autostart)
                    {
                        show_themed_message(
                            hwnd,
                            st.lang.settings_title(),
                            st.lang.autostart_failed(),
                            MsgKind::Warn,
                            st.dark,
                            st.lang,
                        );
                        return 0;
                    }
                }

                st.done.store(true, Ordering::Release);
            } else if id == ID_SET_CANCEL || id == IDCANCEL {
                // 關閉前若有未儲存的變更，先確認是否捨棄
                if !st.saved.get()
                    && settings_is_dirty(hwnd, st)
                    && !confirm_discard_changes(
                        hwnd,
                        st.lang,
                        st.dark,
                        st.lang.unsaved_changes_title(),
                    )
                {
                    return 0;
                }
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            // 關閉前若有未儲存的變更，先確認是否捨棄
            if !st.saved.get()
                && settings_is_dirty(hwnd, st)
                && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.unsaved_changes_title())
            {
                return 0;
            }
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.alive.store(false, Ordering::Release);
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「設定」對話框（四個分頁：一般 / 外觀 / 刷新 / 關於；儲存時透過 `save_fn` 交易式寫入）
pub fn open_settings_dialog<F>(parent: HWND, cfg: &mut AppConfig, save_fn: F) -> Option<AppConfig>
where
    F: FnMut(&AppConfig) -> Result<(), (Lang, String)>,
{
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_SettingsDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 444, 260);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.settings_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return None;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let font_semi = font_semibold(sc(dpi, 13));
    let small_font = font_regular(sc(dpi, 12));

    // 頂部分頁列（一般 / 外觀 / 刷新 / 關於）
    let tab_labels = [
        lang.tab_general(),
        lang.tab_appearance(),
        lang.tab_refresh(),
        lang.tab_about(),
    ];
    let tab_ids = [
        ID_SET_TAB_GENERAL,
        ID_SET_TAB_APPEARANCE,
        ID_SET_TAB_REFRESH,
        ID_SET_TAB_ABOUT,
    ];
    let mut tab_btns = [ptr::null_mut(); 4];
    for i in 0..4 {
        tab_btns[i] = create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            tab_labels[i],
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            16 + (i as i32) * 104,
            10,
            98,
            28,
            tab_ids[i],
            font,
        );
    }

    let mut tab_ctrls: [Vec<HWND>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];

    // --- Tab 0: 一般（語系、視窗置頂、開機自動啟動）---
    tab_ctrls[0].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_language(),
        SS_NOPREFIX,
        18,
        61,
        150,
        22,
        0,
        font,
    ));
    let cb_lang = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
        178,
        58,
        248,
        200,
        ID_SET_LANG,
        font,
    );
    tab_ctrls[0].push(cb_lang);
    for ls in [
        LanguageSetting::Auto,
        LanguageSetting::ZhTw,
        LanguageSetting::ZhCn,
        LanguageSetting::En,
        LanguageSetting::Ja,
    ] {
        let w = to_wide(lang.lang_setting_label(ls));
        unsafe {
            SendMessageW(cb_lang, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
    }
    let cur_lang = match cfg.language {
        LanguageSetting::Auto => 0,
        LanguageSetting::ZhTw => 1,
        LanguageSetting::ZhCn => 2,
        LanguageSetting::En => 3,
        LanguageSetting::Ja => 4,
    };
    unsafe {
        SendMessageW(cb_lang, CB_SETCURSEL, cur_lang, 0);
    }

    tab_ctrls[0].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.chk_always_on_top(),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        98,
        408,
        24,
        ID_SET_TOP,
        font,
    ));
    set_checked(dlg, ID_SET_TOP, cfg.always_on_top);

    let autostart_supported = is_autostart_supported();
    let initial_autostart = autostart_supported && is_windows_autostart_enabled();
    let (autostart_style, autostart_h) = if autostart_supported {
        (BS_AUTOCHECKBOX as u32 | WS_TABSTOP, 24)
    } else {
        (BS_AUTOCHECKBOX as u32 | BS_MULTILINE | WS_TABSTOP, 42)
    };
    let chk_autostart = create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        if autostart_supported {
            lang.chk_autostart()
        } else {
            lang.autostart_unsupported()
        },
        autostart_style,
        18,
        130,
        408,
        autostart_h,
        ID_SET_AUTOSTART,
        font,
    );
    tab_ctrls[0].push(chk_autostart);
    set_checked(dlg, ID_SET_AUTOSTART, initial_autostart);
    if !autostart_supported {
        unsafe {
            EnableWindow(chk_autostart, 0);
        }
    }

    // --- Tab 1: 外觀（漲跌配色、浮動透明度、深色主題）---
    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_color_scheme(),
        SS_NOPREFIX,
        18,
        61,
        150,
        22,
        0,
        font,
    ));
    let cb_col = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
        178,
        58,
        248,
        120,
        ID_SET_COLOR,
        font,
    );
    tab_ctrls[1].push(cb_col);
    for cs in [
        ColorScheme::TwRedUp,
        ColorScheme::UsGreenUp,
        ColorScheme::AutoByMarket,
    ] {
        let w = to_wide(lang.color_scheme_label(cs));
        unsafe {
            SendMessageW(cb_col, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
    }
    let cur_col = match cfg.color_scheme {
        ColorScheme::TwRedUp => 0,
        ColorScheme::UsGreenUp => 1,
        ColorScheme::AutoByMarket => 2,
    };
    unsafe {
        SendMessageW(cb_col, CB_SETCURSEL, cur_col, 0);
    }

    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.slider_opacity(),
        SS_NOPREFIX,
        18,
        97,
        150,
        22,
        0,
        font,
    ));
    let cb_op = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
        178,
        94,
        248,
        160,
        ID_SET_OPACITY,
        font,
    );
    tab_ctrls[1].push(cb_op);
    let mut best_op_idx = 0usize;
    let mut best_diff = f32::MAX;
    for (i, &val) in OPACITY_STEPS.iter().enumerate() {
        let label = format!("{}%", (val * 100.0).round() as i32);
        let w = to_wide(&label);
        unsafe {
            SendMessageW(cb_op, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        let d = (val - cfg.opacity).abs();
        if d < best_diff {
            best_diff = d;
            best_op_idx = i;
        }
    }
    unsafe {
        SendMessageW(cb_op, CB_SETCURSEL, best_op_idx, 0);
    }

    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_loss_alert(),
        SS_NOPREFIX,
        18,
        133,
        150,
        22,
        0,
        font,
    ));
    let loss_init = if (cfg.loss_alert_pct - cfg.loss_alert_pct.round()).abs() < 1e-6 {
        format!("{}", cfg.loss_alert_pct.round() as i32)
    } else {
        format!("{:.2}", cfg.loss_alert_pct)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        &loss_init,
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        178,
        130,
        68,
        24,
        ID_SET_LOSS_ALERT,
        font,
    ));
    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.loss_alert_hint(),
        SS_NOPREFIX,
        252,
        133,
        110,
        22,
        0,
        small_font,
    ));

    tab_ctrls[1].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.chk_dark(),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        164,
        408,
        24,
        ID_SET_DARK,
        font,
    ));
    set_checked(dlg, ID_SET_DARK, cfg.dark_mode);

    // --- Tab 2: 刷新（刷新頻率、開盤感知、最小化暫停、美股盤前盤後）---
    tab_ctrls[2].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.sec_refresh(),
        SS_NOPREFIX,
        18,
        61,
        150,
        22,
        0,
        font,
    ));
    let cb_ref = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
        178,
        58,
        248,
        180,
        ID_SET_REFRESH,
        font,
    );
    tab_ctrls[2].push(cb_ref);
    let modes = RefreshMode::all();
    let mut cur_ref = 1usize;
    for (i, m) in modes.iter().enumerate() {
        let w = to_wide(lang.refresh_label(*m));
        unsafe {
            SendMessageW(cb_ref, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        if *m == cfg.refresh_mode {
            cur_ref = i;
        }
    }
    unsafe {
        SendMessageW(cb_ref, CB_SETCURSEL, cur_ref, 0);
    }

    tab_ctrls[2].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.chk_smart_hours(),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        94,
        408,
        24,
        ID_SET_SMART_HRS,
        font,
    ));
    set_checked(dlg, ID_SET_SMART_HRS, cfg.smart_market_hours);

    tab_ctrls[2].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.chk_pause_min(),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        122,
        408,
        24,
        ID_SET_PAUSE_MIN,
        font,
    ));
    set_checked(dlg, ID_SET_PAUSE_MIN, cfg.pause_when_minimized);

    tab_ctrls[2].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.chk_us_ext(),
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        150,
        408,
        24,
        ID_SET_US_EXT,
        font,
    ));
    set_checked(dlg, ID_SET_US_EXT, cfg.include_us_extended);

    // --- Tab 3: 關於（版本、檢查更新、DPAPI 加密提示、設定檔路徑）---
    let is_store = is_microsoft_store_package();
    let ver_str = lang.about_version_label(env!("CARGO_PKG_VERSION"), is_store);
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &ver_str,
        SS_NOPREFIX,
        18,
        61,
        182,
        22,
        0,
        font,
    ));
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_check_update(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        204,
        58,
        112,
        26,
        ID_SET_CHECK_UPD,
        font,
    ));
    if is_store {
        tab_ctrls[3].push(create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            lang.btn_go_website(),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            322,
            58,
            104,
            26,
            ID_SET_WEBSITE,
            font,
        ));
    } else {
        let btn_dl = create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            lang.btn_download_update(),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            322,
            58,
            104,
            26,
            ID_SET_DOWNLOAD,
            font,
        );
        unsafe {
            EnableWindow(btn_dl, 0);
        }
        tab_ctrls[3].push(btn_dl);
    }
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        if is_store {
            lang.store_update_note()
        } else {
            ""
        },
        SS_NOPREFIX | SS_ENDELLIPSIS,
        18,
        92,
        408,
        22,
        ID_SET_UPD_STATUS,
        small_font,
    ));
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.dpapi_encrypted_note(),
        SS_NOPREFIX,
        18,
        118,
        408,
        34,
        0,
        small_font,
    ));
    let cfg_path_str = format!(
        "{}{}",
        lang.config_file_label(),
        AppConfig::config_path().display()
    );
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &cfg_path_str,
        SS_PATHELLIPSIS | SS_NOPREFIX,
        18,
        156,
        408,
        22,
        0,
        small_font,
    ));

    // 作者的話區塊
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.about_author_title(),
        SS_NOPREFIX,
        18,
        196,
        408,
        20,
        ID_SET_ABOUT_AUTHOR_LBL,
        font_semi,
    ));
    let author_edit = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        lang.about_author_body(),
        WS_BORDER | WS_VSCROLL | ES_MULTILINE_STYLE | ES_AUTOVSCROLL | ES_READONLY_STYLE,
        18,
        218,
        408,
        98,
        ID_SET_ABOUT_AUTHOR,
        small_font,
    );
    let margin_px = sc(dpi, 8) as usize;
    let margins = (margin_px << 16) | (margin_px & 0xFFFF);
    unsafe {
        SendMessageW(
            author_edit,
            EM_SETMARGINS_MSG,
            EC_LEFTMARGIN_FLAG | EC_RIGHTMARGIN_FLAG,
            margins as LPARAM,
        );
    }
    tab_ctrls[3].push(author_edit);

    // 常見問題區塊（可垂直捲動）
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.about_faq_title(),
        SS_NOPREFIX,
        18,
        324,
        408,
        20,
        ID_SET_ABOUT_FAQ_LBL,
        font_semi,
    ));
    let faq_edit = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        lang.about_faq_body(),
        WS_BORDER | WS_VSCROLL | ES_MULTILINE_STYLE | ES_READONLY_STYLE | WS_TABSTOP,
        18,
        346,
        408,
        106,
        ID_SET_ABOUT_FAQ,
        small_font,
    );
    unsafe {
        SendMessageW(
            faq_edit,
            EM_SETMARGINS_MSG,
            EC_LEFTMARGIN_FLAG | EC_RIGHTMARGIN_FLAG,
            margins as LPARAM,
        );
    }
    tab_ctrls[3].push(faq_edit);

    // 底部操作按鈕（跨分頁固定顯示）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_report_issue(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        18,
        218,
        78,
        22,
        ID_SET_REPORT_ISSUE,
        small_font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_save(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        250,
        216,
        84,
        26,
        ID_SET_SAVE,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_cancel(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        342,
        216,
        84,
        26,
        ID_SET_CANCEL,
        font,
    );

    let mut state = Box::new(SettingsState {
        cfg: RefCell::new(cfg.clone()),
        init: cfg.clone(),
        lang,
        dark,
        is_store,
        dpi,
        dlg_w,
        theme: DlgTheme::new(cfg.dark_mode),
        tab_font: font,
        tab_font_active: font_semi,
        small_font,
        active_tab: Cell::new(0),
        tab_btns,
        tab_ctrls,
        initial_autostart,
        autostart_supported,
        saved: Cell::new(false),
        done: AtomicBool::new(false),
        alive: Arc::new(AtomicBool::new(true)),
        update_rx: RefCell::new(None),
        download_url: RefCell::new(None),
        save_fn: RefCell::new(Box::new(save_fn)),
    });
    switch_settings_tab(dlg, &state, 0);

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const SettingsState<'_>) as isize,
        );
        SetFocus(cb_lang);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(font_semi as _);
        DeleteObject(small_font as _);
    }
    if state.saved.get() {
        Some(state.cfg.into_inner())
    } else {
        let updated_check = state.cfg.into_inner().last_update_check;
        if updated_check != cfg.last_update_check {
            cfg.last_update_check = updated_check;
        }
        None
    }
}

// ============================================================================
// 4. 新版本更新提示對話框（前往下載 / 關閉）
// ============================================================================

const ID_UPD_DL: i32 = 401;
const ID_UPD_CLOSE: i32 = 402;

struct UpdatePromptState {
    theme: DlgTheme,
    lang: Lang,
    dark: bool,
    dpi: u32,
    font: HFONT,
    download: Cell<bool>,
    done: AtomicBool,
}

unsafe extern "system" fn update_prompt_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const UpdatePromptState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_UPD_DL as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let label = match id {
                    ID_UPD_DL => st.lang.btn_download_update(),
                    ID_UPD_CLOSE => st.lang.btn_close(),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, id == ID_UPD_DL, st.font, st.dpi);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if id == ID_UPD_DL || id == IDOK {
                st.download.set(true);
                st.done.store(true, Ordering::Release);
            } else if id == ID_UPD_CLOSE || id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 顯示發現新版本的提示對話框，回傳 `true` 表示使用者點擊「前往下載」
pub fn open_update_prompt_dialog(parent: HWND, cfg: &AppConfig, latest_version: &str) -> bool {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_UpdatePromptDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(update_prompt_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let body = lang.update_prompt_body(env!("CARGO_PKG_VERSION"), latest_version);
    let body_h_phys = wrap_height(dpi, 13, sc(dpi, 334), &body);
    let scale = dpi as f32 / 96.0;
    let body_h_l = ((body_h_phys as f32 / scale).ceil() as i32).max(44);
    let btn_y_l = 18 + body_h_l + 16;
    let client_h_l = btn_y_l + 28 + 16;
    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 370, client_h_l);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.update_prompt_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return false;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &body,
        SS_NOPREFIX,
        18,
        18,
        334,
        body_h_l,
        0,
        font,
    );

    let btn_dl = create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_download_update(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        142,
        btn_y_l,
        104,
        28,
        ID_UPD_DL,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_close(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        256,
        btn_y_l,
        96,
        28,
        ID_UPD_CLOSE,
        font,
    );

    let mut state = Box::new(UpdatePromptState {
        theme: DlgTheme::new(cfg.dark_mode),
        lang,
        dark,
        dpi,
        font,
        download: Cell::new(false),
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const UpdatePromptState) as isize,
        );
        SetFocus(btn_dl);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
    }
    state.download.get()
}

// ============================================================================
// 5. 新增貨幣對對話框（輕量原生深／淺色）
// ============================================================================

const CBN_SELCHANGE: u16 = 1;

pub const COMMON_CURRENCIES: &[&str] = &[
    "USD", "TWD", "JPY", "CNY", "EUR", "HKD", "GBP", "KRW", "AUD", "CAD", "SGD", "CHF", "THB",
    "VND", "MYR", "NZD",
];

const POPULAR_FX_PAIRS: &[(&str, &str)] = &[
    ("USD", "TWD"),
    ("JPY", "TWD"),
    ("CNY", "TWD"),
    ("EUR", "TWD"),
    ("KRW", "TWD"),
    ("USD", "JPY"),
];

const ID_FX_ADD_BASE: i32 = 501;
const ID_FX_ADD_QUOTE: i32 = 502;
const ID_FX_ADD_SWAP: i32 = 503;
const ID_FX_ADD_HINT: i32 = 504;
const ID_FX_ADD_OK: i32 = 505;
const ID_FX_ADD_CANCEL: i32 = 506;
const ID_FX_ADD_QUICK_BASE: i32 = 510;

struct AddFxState<'a> {
    theme: DlgTheme,
    lang: Lang,
    dark: bool,
    dpi: u32,
    font: HFONT,
    font_sm: HFONT,
    existing_keys: Vec<String>,
    result: RefCell<Option<FxPair>>,
    done: AtomicBool,
    save_fn: SaveItemFn<'a, FxPair>,
}

fn combo_sel_index(hwnd: HWND, id: i32) -> usize {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if ctrl.is_null() {
            return 0;
        }
        let idx = SendMessageW(ctrl, CB_GETCURSEL, 0, 0) as i32;
        if idx < 0 { 0 } else { idx as usize }
    }
}

fn set_combo_sel(hwnd: HWND, id: i32, idx: usize) {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if !ctrl.is_null() {
            SendMessageW(ctrl, CB_SETCURSEL, idx, 0);
        }
    }
}

unsafe extern "system" fn add_fx_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AddFxState<'_> };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_FX_ADD_OK as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let (font, primary) = if id >= ID_FX_ADD_QUICK_BASE
                    && id < ID_FX_ADD_QUICK_BASE + POPULAR_FX_PAIRS.len() as i32
                {
                    (st.font_sm, false)
                } else if id == ID_FX_ADD_OK {
                    (st.font, true)
                } else if id == ID_FX_ADD_SWAP || id == ID_FX_ADD_CANCEL {
                    (st.font, false)
                } else {
                    return 0;
                };
                let label = get_hwnd_text(dis.hwndItem);
                draw_themed_dlg_button(dis, &label, st.dark, primary, font, st.dpi);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            if id == ID_FX_ADD_SWAP {
                let b = combo_sel_index(hwnd, ID_FX_ADD_BASE);
                let q = combo_sel_index(hwnd, ID_FX_ADD_QUOTE);
                set_combo_sel(hwnd, ID_FX_ADD_BASE, q);
                set_combo_sel(hwnd, ID_FX_ADD_QUOTE, b);
                set_ctrl_text(hwnd, ID_FX_ADD_HINT, "");
            } else if (ID_FX_ADD_BASE == id || ID_FX_ADD_QUOTE == id) && code == CBN_SELCHANGE {
                set_ctrl_text(hwnd, ID_FX_ADD_HINT, "");
            } else if id >= ID_FX_ADD_QUICK_BASE
                && id < ID_FX_ADD_QUICK_BASE + POPULAR_FX_PAIRS.len() as i32
            {
                let (b, q) = POPULAR_FX_PAIRS[(id - ID_FX_ADD_QUICK_BASE) as usize];
                let pair = FxPair::new(b, q);
                if st.existing_keys.iter().any(|k| k == &pair.key()) {
                    set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_duplicate());
                } else {
                    let save_res = {
                        let mut cb = st.save_fn.borrow_mut();
                        cb(&pair)
                    };
                    if let Err((lang, err)) = save_res {
                        show_save_failed_alert(hwnd, st.dark, lang, &err);
                        return 0;
                    }
                    *st.result.borrow_mut() = Some(pair);
                    st.done.store(true, Ordering::Release);
                }
            } else if id == ID_FX_ADD_OK || id == IDOK {
                let b_idx = combo_sel_index(hwnd, ID_FX_ADD_BASE).min(COMMON_CURRENCIES.len() - 1);
                let q_idx = combo_sel_index(hwnd, ID_FX_ADD_QUOTE).min(COMMON_CURRENCIES.len() - 1);
                let pair = FxPair::new(COMMON_CURRENCIES[b_idx], COMMON_CURRENCIES[q_idx]);
                if !pair.is_valid() {
                    set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_same_currency());
                } else if st.existing_keys.iter().any(|k| k == &pair.key()) {
                    set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_duplicate());
                } else {
                    let save_res = {
                        let mut cb = st.save_fn.borrow_mut();
                        cb(&pair)
                    };
                    if let Err((lang, err)) = save_res {
                        show_save_failed_alert(hwnd, st.dark, lang, &err);
                        return 0;
                    }
                    *st.result.borrow_mut() = Some(pair);
                    st.done.store(true, Ordering::Release);
                }
            } else if id == ID_FX_ADD_CANCEL || id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「新增貨幣對」原生對話框（透過 `save_fn` 交易式寫入；失敗時彈出警示並保留選擇）
pub fn open_add_fx_dialog<F>(parent: HWND, cfg: &AppConfig, save_fn: F) -> Option<FxPair>
where
    F: FnMut(&FxPair) -> Result<(), (Lang, String)>,
{
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_AddFxDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(add_fx_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 348, 224);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.fx_add_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return None;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);

    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let font_sm = font_regular(sc(dpi, 12));

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.fx_base_label(),
        SS_NOPREFIX,
        16,
        20,
        48,
        22,
        0,
        font,
    );
    let cb_base = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        66,
        16,
        84,
        240,
        ID_FX_ADD_BASE,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        "⇄",
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        158,
        16,
        32,
        26,
        ID_FX_ADD_SWAP,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.fx_quote_label(),
        SS_NOPREFIX,
        198,
        20,
        48,
        22,
        0,
        font,
    );
    let cb_quote = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        248,
        16,
        84,
        240,
        ID_FX_ADD_QUOTE,
        font,
    );

    unsafe {
        for &cur in COMMON_CURRENCIES {
            let w = to_wide(cur);
            SendMessageW(cb_base, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            SendMessageW(cb_quote, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
        }
        // 預設選 EUR -> TWD（若 EUR/TWD 不在預設清單中，方便直接新增）
        SendMessageW(cb_base, CB_SETCURSEL, 4, 0); // EUR
        SendMessageW(cb_quote, CB_SETCURSEL, 1, 0); // TWD
    }

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.fx_popular_pairs(),
        SS_NOPREFIX,
        16,
        58,
        200,
        20,
        0,
        font_sm,
    );

    for (i, &(b, q)) in POPULAR_FX_PAIRS.iter().enumerate() {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        let lbl = format!("{b}/{q}");
        create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            &lbl,
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            16 + col * 106,
            82 + row * 34,
            98,
            28,
            ID_FX_ADD_QUICK_BASE + i as i32,
            font_sm,
        );
    }

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        "",
        SS_NOPREFIX,
        16,
        154,
        316,
        20,
        ID_FX_ADD_HINT,
        font_sm,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_cancel(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        158,
        180,
        84,
        28,
        ID_FX_ADD_CANCEL,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.fx_btn_add(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        250,
        180,
        82,
        28,
        ID_FX_ADD_OK,
        font,
    );

    let mut state = Box::new(AddFxState {
        theme: DlgTheme::new(cfg.dark_mode),
        lang,
        dark,
        dpi,
        font,
        font_sm,
        existing_keys: cfg.fx_watchlist.iter().map(|p| p.key()).collect(),
        result: RefCell::new(None),
        done: AtomicBool::new(false),
        save_fn: RefCell::new(Box::new(save_fn)),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const AddFxState<'_>) as isize,
        );
        SetFocus(cb_base);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(font_sm as _);
    }
    state.result.into_inner()
}

// ============================================================================
// 6. 快速換匯計算機對話框（支援雙向即時換算與台銀買賣價參考）
// ============================================================================

const ID_FXC_AMT1: i32 = 601;
const ID_FXC_CUR1: i32 = 602;
const ID_FXC_SWAP: i32 = 603;
const ID_FXC_AMT2: i32 = 604;
const ID_FXC_CUR2: i32 = 605;
const ID_FXC_INFO: i32 = 606;
const ID_FXC_BOT_WEB: i32 = 613;
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;

struct FxConverterState {
    theme: DlgTheme,
    lang: Lang,
    dark: bool,
    dpi: u32,
    font_sm: HFONT,
    currencies: Vec<String>,
    fx_quotes: HashMap<String, FxQuoteData>,
    updating: Cell<bool>,
    done: AtomicBool,
}

/// 依已取得的外匯報價計算 `from -> to` 匯率（支援直接、反向與透過 TWD 交叉換算）
pub fn resolve_fx_rate(
    from: &str,
    to: &str,
    fx_quotes: &HashMap<String, FxQuoteData>,
) -> Option<f64> {
    if from.eq_ignore_ascii_case(to) {
        return Some(1.0);
    }
    let direct_key = format!("{}/{}", from.to_uppercase(), to.to_uppercase());
    if let Some(q) = fx_quotes.get(&direct_key)
        && q.rate.is_finite()
        && q.rate > 0.0
    {
        return Some(q.rate);
    }
    let rev_key = format!("{}/{}", to.to_uppercase(), from.to_uppercase());
    if let Some(q) = fx_quotes.get(&rev_key)
        && q.rate.is_finite()
        && q.rate > 0.0
    {
        let inv = 1.0 / q.rate;
        if inv.is_finite() && inv > 0.0 {
            return Some(inv);
        }
    }
    // 透過 TWD 交叉換算
    let to_twd = |cur: &str| -> Option<f64> {
        if cur.eq_ignore_ascii_case("TWD") {
            return Some(1.0);
        }
        let k = format!("{}/TWD", cur.to_uppercase());
        if let Some(q) = fx_quotes.get(&k)
            && q.rate.is_finite()
            && q.rate > 0.0
        {
            return Some(q.rate);
        }
        None
    };
    if let (Some(f_twd), Some(t_twd)) = (to_twd(from), to_twd(to)) {
        let cross = f_twd / t_twd;
        if cross.is_finite() && cross > 0.0 {
            return Some(cross);
        }
    }
    None
}

fn parse_amount_input(raw: &str) -> Option<f64> {
    let cleaned = raw.trim().replace(',', "");
    if cleaned.is_empty() {
        return None;
    }
    // 拒絕科學記號（如 1e3）與非法字元，僅接受十進位數字與小數點（允許 -0 並正規化為 0）
    let body = cleaned.strip_prefix('-').unwrap_or(&cleaned);
    if body.is_empty()
        || body.bytes().filter(|&b| b == b'.').count() > 1
        || !body.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return None;
    }
    let val = cleaned.parse::<f64>().ok()?;
    if !val.is_finite() || val > 1e15 {
        return None;
    }
    if val == 0.0 {
        Some(0.0)
    } else if val > 0.0 {
        Some(val)
    } else {
        None
    }
}

fn format_converted_amount(val: f64, effective_rate: f64) -> String {
    if !val.is_finite() || val < 0.0 {
        return String::new();
    }
    let norm = if val.abs() < 1e-12 { 0.0 } else { val };
    let dec = fx_decimals(effective_rate);
    format_number(norm, dec)
}

/// 輸入金額時即時補上千分位逗號（保留使用者正在輸入的小數點與尾端 0）
fn format_amount_input_live(raw: &str) -> Option<String> {
    let stripped: String = raw.chars().filter(|&c| c != ',').collect();
    if stripped.is_empty() {
        return Some(String::new());
    }
    if stripped.bytes().filter(|&b| b == b'.').count() > 1
        || !stripped.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return None;
    }
    let (int_part, frac_part) = match stripped.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (stripped.as_str(), None),
    };
    let int_trimmed = int_part.trim_start_matches('0');
    let int_clean = if int_trimmed.is_empty() {
        if int_part.is_empty() { "" } else { "0" }
    } else {
        int_trimmed
    };
    let mut with_commas = String::with_capacity(int_clean.len() + int_clean.len() / 3);
    for (idx, ch) in int_clean.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            with_commas.push(',');
        }
        with_commas.push(ch);
    }
    let mut out: String = with_commas.chars().rev().collect();
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    Some(out)
}

/// 格式化指定金額輸入欄的千分位並精準保留游標位置（須在 `st.updating == true` 下呼叫）
fn format_edit_thousands_keep_caret(hwnd: HWND, id: i32) {
    let raw = get_ctrl_text(hwnd, id);
    let Some(formatted) = format_amount_input_live(&raw) else {
        return;
    };
    if formatted == raw {
        return;
    }
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
        if ctrl.is_null() {
            return;
        }
        let mut sel_start: u32 = 0;
        let mut sel_end: u32 = 0;
        SendMessageW(
            ctrl,
            EM_GETSEL,
            (&mut sel_start as *mut u32) as usize,
            (&mut sel_end as *mut u32) as LPARAM,
        );
        let non_comma_before = raw
            .chars()
            .take(sel_end as usize)
            .filter(|&c| c != ',')
            .count();

        let w = to_wide(&formatted);
        SetWindowTextW(ctrl, w.as_ptr());

        let mut new_pos: usize = 0;
        let mut seen: usize = 0;
        for ch in formatted.chars() {
            if seen >= non_comma_before {
                break;
            }
            new_pos += ch.len_utf16();
            if ch != ',' {
                seen += 1;
            }
        }
        SendMessageW(ctrl, EM_SETSEL, new_pos, new_pos as LPARAM);
    }
}

fn recalc_fx_converter(hwnd: HWND, st: &FxConverterState, from_top: bool) {
    if st.updating.get() || st.currencies.is_empty() {
        return;
    }
    st.updating.set(true);

    // 同步為目前正在輸入的欄位補上千分位並保留游標位置
    format_edit_thousands_keep_caret(hwnd, if from_top { ID_FXC_AMT1 } else { ID_FXC_AMT2 });

    let i1 = combo_sel_index(hwnd, ID_FXC_CUR1).min(st.currencies.len() - 1);
    let i2 = combo_sel_index(hwnd, ID_FXC_CUR2).min(st.currencies.len() - 1);
    let c1 = &st.currencies[i1];
    let c2 = &st.currencies[i2];

    let rate = resolve_fx_rate(c1, c2, &st.fx_quotes);

    if let Some(r) = rate {
        let src_txt = get_ctrl_text(hwnd, if from_top { ID_FXC_AMT1 } else { ID_FXC_AMT2 });
        let parsed = parse_amount_input(&src_txt);
        let invalid_non_empty = !src_txt.trim().is_empty() && parsed.is_none();
        if from_top {
            let out = parsed
                .map(|a| format_converted_amount(a * r, r))
                .unwrap_or_default();
            set_ctrl_text(hwnd, ID_FXC_AMT2, &out);
        } else {
            let inv_r = 1.0 / r;
            let out = parsed
                .map(|a| format_converted_amount(a / r, inv_r))
                .unwrap_or_default();
            set_ctrl_text(hwnd, ID_FXC_AMT1, &out);
        }

        let info = if invalid_non_empty {
            st.lang.fx_invalid_amount().to_string()
        } else {
            format!(
                "{} 1 {c1} = {} {c2}",
                st.lang.fx_spot_short(),
                format_fx_rate(r)
            )
        };
        set_ctrl_text(hwnd, ID_FXC_INFO, &info);
    } else {
        // 無匯率時清空對應輸出框，不寫入 "--" 污染可編輯輸入欄，改由資訊列提示
        if from_top {
            set_ctrl_text(hwnd, ID_FXC_AMT2, "");
        } else {
            set_ctrl_text(hwnd, ID_FXC_AMT1, "");
        }
        set_ctrl_text(hwnd, ID_FXC_INFO, st.lang.fx_rate_unavailable());
    }

    st.updating.set(false);
}

unsafe extern "system" fn fx_converter_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const FxConverterState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // 使用共用參考 &FxConverterState（搭配 Cell<bool>），避免 set_ctrl_text 同步觸發 EN_CHANGE 重入時產生別名 &mut UB
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let label = match id {
                    ID_FXC_SWAP => st.lang.fx_swap_btn(),
                    ID_FXC_BOT_WEB => st.lang.ctx_fx_open_bot_web(),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, false, st.font_sm, st.dpi);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            if id == ID_FXC_AMT1 && code == EN_CHANGE {
                recalc_fx_converter(hwnd, st, true);
            } else if id == ID_FXC_AMT2 && code == EN_CHANGE {
                recalc_fx_converter(hwnd, st, false);
            } else if (id == ID_FXC_CUR1 || id == ID_FXC_CUR2) && code == CBN_SELCHANGE {
                recalc_fx_converter(hwnd, st, true);
            } else if id == ID_FXC_SWAP {
                let i1 = combo_sel_index(hwnd, ID_FXC_CUR1);
                let i2 = combo_sel_index(hwnd, ID_FXC_CUR2);
                set_combo_sel(hwnd, ID_FXC_CUR1, i2);
                set_combo_sel(hwnd, ID_FXC_CUR2, i1);
                recalc_fx_converter(hwnd, st, true);
            } else if id == ID_FXC_BOT_WEB {
                open_url_in_browser("https://rate.bot.com.tw/xrt?Lang=zh-TW");
            } else if id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「快速換匯計算機」輕量原生對話框
pub fn open_fx_converter_dialog(
    parent: HWND,
    initial_pair: &FxPair,
    fx_quotes: &HashMap<String, FxQuoteData>,
    cfg: &AppConfig,
) {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_FxConverterDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(fx_converter_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 348, 202);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.fx_converter_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);

    // 整理可選幣別（確保初始幣別與已關注的貨幣皆在其中）
    let mut currencies: Vec<String> = Vec::new();
    let mut push_cur = |c: &str| {
        let up = c.to_uppercase();
        if !up.is_empty() && !currencies.contains(&up) {
            currencies.push(up);
        }
    };
    push_cur(&initial_pair.base);
    push_cur(&initial_pair.quote);
    for p in &cfg.fx_watchlist {
        push_cur(&p.base);
        push_cur(&p.quote);
    }
    for &c in COMMON_CURRENCIES {
        push_cur(c);
    }

    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 14));
    let font_sm = font_regular(sc(dpi, 12));

    let ed_amt1 = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "1,000",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        16,
        18,
        220,
        28,
        ID_FXC_AMT1,
        font,
    );
    let cb1 = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        244,
        18,
        88,
        240,
        ID_FXC_CUR1,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.fx_swap_btn(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        128,
        54,
        96,
        26,
        ID_FXC_SWAP,
        font_sm,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        16,
        88,
        220,
        28,
        ID_FXC_AMT2,
        font,
    );
    let cb2 = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        244,
        88,
        88,
        240,
        ID_FXC_CUR2,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        "",
        SS_NOPREFIX,
        16,
        128,
        318,
        22,
        ID_FXC_INFO,
        font_sm,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.ctx_fx_open_bot_web(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        16,
        158,
        316,
        28,
        ID_FXC_BOT_WEB,
        font_sm,
    );

    let idx1 = currencies
        .iter()
        .position(|c| c.eq_ignore_ascii_case(&initial_pair.base))
        .unwrap_or(0);
    let idx2 = currencies
        .iter()
        .position(|c| c.eq_ignore_ascii_case(&initial_pair.quote))
        .unwrap_or(1.min(currencies.len().saturating_sub(1)));

    unsafe {
        for cur in &currencies {
            let w = to_wide(cur);
            SendMessageW(cb1, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            SendMessageW(cb2, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
        }
        SendMessageW(cb1, CB_SETCURSEL, idx1, 0);
        SendMessageW(cb2, CB_SETCURSEL, idx2, 0);
    }

    let mut state = Box::new(FxConverterState {
        theme: DlgTheme::new(cfg.dark_mode),
        lang,
        dark,
        dpi,
        font_sm,
        currencies,
        fx_quotes: fx_quotes.clone(),
        updating: Cell::new(false),
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const FxConverterState) as isize,
        );
    }
    recalc_fx_converter(dlg, &state, true);
    unsafe {
        SetFocus(ed_amt1);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(font_sm as _);
    }
}

// ============================================================================
// 6. 錯誤詳情對話框（唯讀完整錯誤 + 可能原因 + 複製 / 重新整理 / 關閉）
// ============================================================================

const ID_ED_COPY: i32 = 601;
const ID_ED_REFRESH: i32 = 602;
const ID_ED_CLOSE: i32 = 603;

struct ErrorDetailState {
    theme: DlgTheme,
    lang: Lang,
    dark: bool,
    dpi: u32,
    font: HFONT,
    error: String,
    /// 使用者是否按下「重新整理」（供主視窗送 ForceRefresh）
    refresh: Cell<bool>,
    done: AtomicBool,
}

unsafe extern "system" fn error_detail_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ErrorDetailState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => ((DC_HASDEFID << 16) | (ID_ED_REFRESH as usize)) as LRESULT,
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = dis.CtlID as i32;
                let label = match id {
                    ID_ED_COPY => st.lang.btn_copy_error(),
                    ID_ED_REFRESH => st.lang.btn_refresh(),
                    ID_ED_CLOSE => st.lang.btn_close(),
                    _ => return 0,
                };
                draw_themed_dlg_button(dis, label, st.dark, id == ID_ED_REFRESH, st.font, st.dpi);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if id == ID_ED_COPY {
                // 複製完整錯誤訊息到剪貼簿，方便使用者回報；失敗時明確提示
                if !copy_to_clipboard(&st.error) {
                    show_themed_message(
                        hwnd,
                        st.lang.error_detail_title(),
                        st.lang.copy_failed_msg(),
                        MsgKind::Warn,
                        st.dark,
                        st.lang,
                    );
                }
            } else if id == ID_ED_REFRESH || id == IDOK {
                st.refresh.set(true);
                st.done.store(true, Ordering::Release);
            } else if id == ID_ED_CLOSE || id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「錯誤詳情」對話框；回傳 `true` 表示使用者按下「重新整理」
pub fn open_error_detail_dialog(parent: HWND, err: &str, cfg: &AppConfig) -> bool {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_ErrorDetailDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(error_detail_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let (dlg_w, dlg_h) = dlg_outer_size(dpi, 420, 316);
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title = to_wide(lang.error_detail_title());

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return false;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let font_sm = font_regular(sc(dpi, 12));

    // 上方：可能原因提示（靜態文字，自動換行；高度加大以容納英/日文於各 DPI 的換行）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.possible_causes(),
        SS_NOPREFIX,
        18,
        16,
        384,
        72,
        0,
        font_sm,
    );

    // 中段：唯讀多行完整錯誤（可垂直捲動）
    let ed_err = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        err,
        WS_BORDER | WS_VSCROLL | ES_MULTILINE_STYLE | ES_READONLY_STYLE | WS_TABSTOP,
        18,
        96,
        384,
        160,
        0,
        font_sm,
    );
    let margin_px = sc(dpi, 8) as usize;
    let margins = (margin_px << 16) | (margin_px & 0xFFFF);
    unsafe {
        SendMessageW(
            ed_err,
            EM_SETMARGINS_MSG,
            EC_LEFTMARGIN_FLAG | EC_RIGHTMARGIN_FLAG,
            margins as LPARAM,
        );
    }

    // 底部：複製錯誤 / 重新整理 / 關閉
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_copy_error(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        18,
        272,
        110,
        28,
        ID_ED_COPY,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_refresh(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        140,
        272,
        110,
        28,
        ID_ED_REFRESH,
        font,
    );
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_close(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        292,
        272,
        110,
        28,
        ID_ED_CLOSE,
        font,
    );

    let mut state = Box::new(ErrorDetailState {
        theme: DlgTheme::new(cfg.dark_mode),
        lang,
        dark: cfg.dark_mode,
        dpi,
        font,
        error: err.to_string(),
        refresh: Cell::new(false),
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&*state as *const ErrorDetailState) as isize,
        );
        SetFocus(ed_err);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(font_sm as _);
    }
    state.refresh.get()
}

// ============================================================================
// 7. 自繪主題訊息框（取代原生 MessageBoxW；深/淺色一致、DPI 自適配、動態高度）
// ============================================================================

/// 訊息框類型：警示（琥珀、確定）／確認（藍、是/否）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgKind {
    Warn,
    Confirm,
}

/// 訊息框結果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgResult {
    Ok,
    Yes,
    No,
}

const ID_MSG_OK: i32 = IDOK;
const ID_MSG_YES: i32 = IDYES;
const ID_MSG_NO: i32 = IDNO;

/// 量測文字在指定 DPI/字型/可用寬下的換行高度（供動態決定對話框高度）
fn wrap_height(dpi: u32, font_px: i32, avail_w: i32, text: &str) -> i32 {
    let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
    let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
    if hdc.is_null() {
        return s(font_px + 8);
    }
    let font = font_regular(s(font_px));
    let old = unsafe { SelectObject(hdc, font as _) };
    let w = to_wide(text);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: avail_w.max(1),
        bottom: 0,
    };
    unsafe {
        DrawTextW(
            hdc,
            w.as_ptr(),
            (w.len().saturating_sub(1)) as i32,
            &mut r,
            DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK,
        );
    }
    let h = r.bottom - r.top;
    unsafe {
        SelectObject(hdc, old);
        DeleteObject(font as _);
        DeleteDC(hdc);
    }
    h.max(s(font_px + 6))
}

struct MsgBoxState {
    kind: MsgKind,
    lang: Lang,
    dark: bool,
    dpi: u32,
    theme: DlgTheme,
    btn_font: HFONT,
    icon_font: HFONT,
    icon_r: RECT,
    result: Cell<MsgResult>,
    done: AtomicBool,
}

/// 繪製 owner-draw 按鈕（primary=藍色主操作；secondary=深色/淺色次要）
fn draw_msg_button(st: &MsgBoxState, dis: &DRAWITEMSTRUCT, primary: bool) {
    let id = unsafe { GetDlgCtrlID(dis.hwndItem) as i32 };
    let label = match id {
        ID_MSG_OK => st.lang.btn_ok(),
        ID_MSG_YES => st.lang.btn_yes(),
        _ => st.lang.btn_no(),
    };
    draw_themed_dlg_button(dis, label, st.dark, primary, st.btn_font, st.dpi);
}

unsafe extern "system" fn msgbox_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const MsgBoxState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &*ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        DM_GETDEFID => {
            let def_id = match st.kind {
                MsgKind::Warn => ID_MSG_OK,
                MsgKind::Confirm => ID_MSG_NO,
            };
            ((DC_HASDEFID << 16) | (def_id as usize)) as LRESULT
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null() {
                let (bg, border, fg) = match st.kind {
                    MsgKind::Warn if st.dark => {
                        (rgb(58, 44, 22), rgb(183, 121, 31), rgb(245, 185, 66))
                    }
                    MsgKind::Warn => (rgb(254, 245, 220), rgb(217, 152, 24), rgb(180, 110, 10)),
                    MsgKind::Confirm if st.dark => {
                        (rgb(22, 61, 134), rgb(45, 91, 171), rgb(255, 255, 255))
                    }
                    MsgKind::Confirm => (rgb(219, 234, 254), rgb(37, 99, 235), rgb(37, 99, 235)),
                };
                let r = st.icon_r;
                unsafe {
                    let br = CreateSolidBrush(bg);
                    let op = SelectObject(hdc, br as _);
                    let pen = CreatePen(PS_SOLID, 2, border);
                    let opn = SelectObject(hdc, pen as _);
                    // 警示＝三角形；確認＝圓角徽章
                    let (cx, cy) = match st.kind {
                        MsgKind::Warn => {
                            let pts = [
                                POINT {
                                    x: (r.left + r.right) / 2,
                                    y: r.top,
                                },
                                POINT {
                                    x: r.right,
                                    y: r.bottom,
                                },
                                POINT {
                                    x: r.left,
                                    y: r.bottom,
                                },
                            ];
                            Polygon(hdc, pts.as_ptr(), 3);
                            // 三角形視覺中心約在高度 62% 處
                            (
                                (r.left + r.right) / 2,
                                r.top + (r.bottom - r.top) * 62 / 100,
                            )
                        }
                        MsgKind::Confirm => {
                            RoundRect(hdc, r.left, r.top, r.right, r.bottom, 10, 10);
                            ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
                        }
                    };
                    SelectObject(hdc, opn);
                    SelectObject(hdc, op);
                    DeleteObject(br as _);
                    DeleteObject(pen as _);

                    // 驚嘆號：先量測字寬高，再精準置中於 (cx, cy)
                    SetBkMode(hdc, TRANSPARENT as i32);
                    SetTextColor(hdc, fg);
                    let old_f = SelectObject(hdc, st.icon_font as _);
                    let w = to_wide("!");
                    let mut mr = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    DrawTextW(
                        hdc,
                        w.as_ptr(),
                        -1,
                        &mut mr,
                        DT_CALCRECT | DT_NOPREFIX | DT_SINGLELINE,
                    );
                    let tw = mr.right - mr.left;
                    let th = mr.bottom - mr.top;
                    let tr = RECT {
                        left: cx - tw / 2,
                        top: cy - th / 2,
                        right: cx - tw / 2 + tw,
                        bottom: cy - th / 2 + th,
                    };
                    let mut tr2 = tr;
                    DrawTextW(
                        hdc,
                        w.as_ptr(),
                        -1,
                        &mut tr2,
                        DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    SelectObject(hdc, old_f);
                    EndPaint(hwnd, &ps);
                }
            }
            0
        }
        WM_DRAWITEM => {
            if lparam != 0 {
                let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = unsafe { GetDlgCtrlID(dis.hwndItem) as i32 };
                let primary = match st.kind {
                    MsgKind::Warn => id == ID_MSG_OK,
                    MsgKind::Confirm => id == ID_MSG_NO, // 確認類以「否」為安全預設
                };
                draw_msg_button(st, dis, primary);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            st.result.set(match id {
                ID_MSG_OK => match st.kind {
                    MsgKind::Warn => MsgResult::Ok,
                    MsgKind::Confirm => MsgResult::No,
                },
                ID_MSG_YES => MsgResult::Yes,
                IDCANCEL => match st.kind {
                    MsgKind::Warn => MsgResult::Ok,    // Esc 關閉警示＝確定
                    MsgKind::Confirm => MsgResult::No, // Esc＝否（安全）
                },
                _ => MsgResult::No,
            });
            st.done.store(true, Ordering::Release);
            0
        }
        WM_CLOSE => {
            st.result.set(match st.kind {
                MsgKind::Warn => MsgResult::Ok,
                MsgKind::Confirm => MsgResult::No,
            });
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.done.store(true, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 顯示自繪主題訊息框（模態）。警示類回傳 Ok；確認類回傳 Yes/No。
pub fn show_themed_message(
    parent: HWND,
    title: &str,
    body: &str,
    kind: MsgKind,
    dark: bool,
    lang: Lang,
) -> MsgResult {
    let dpi = dpi_of(parent);
    let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
    let cls_name = to_wide("StockTW_MsgBoxDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(msgbox_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hIcon: crate::win32_util::load_app_icon() as _,
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    // 版面一律以「邏輯座標」配置（create_ctrl 內部會做一次 sc() 縮放，不可再傳實體座標）。
    // 僅「視窗外框尺寸」與「WM_PAINT 圖示座標」使用實體像素。
    let scale = dpi as f32 / 96.0;
    let client_w_l = 380i32;
    let pad_l = 16i32;
    let icon_w_l = 40i32;
    let gap_l = 12i32;
    let btn_w_l = 64i32;
    let btn_h_l = 22i32;
    let text_avail_l = client_w_l - pad_l * 2 - icon_w_l - gap_l;
    // body 靜態文字（邏輯）：先以實體量測再換回邏輯，至少一行高
    let body_h_phys = wrap_height(dpi, 13, s(text_avail_l), body);
    let body_h_l = ((body_h_phys as f32 / scale).ceil() as i32).max(19);
    let content_top_l = 16i32;
    let body_area_h_l = body_h_l.max(icon_w_l);
    let buttons_y_l = content_top_l + body_area_h_l + 14;
    let client_h_l = buttons_y_l + btn_h_l + 16;
    // 客戶區 → 視窗外框（含標題列/邊框）
    let mut wr = RECT {
        left: 0,
        top: 0,
        right: s(client_w_l),
        bottom: s(client_h_l),
    };
    unsafe {
        AdjustWindowRectExForDpi(
            &mut wr,
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0,
            WS_EX_DLGMODALFRAME,
            dpi,
        );
    }
    let dlg_w = wr.right - wr.left;
    let dlg_h = wr.bottom - wr.top;
    let (px, py) = center_pos(parent, dlg_w, dlg_h);
    let title_w = to_wide(title);

    let dlg = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            cls_name.as_ptr(),
            title_w.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            px,
            py,
            dlg_w,
            dlg_h,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    set_dlg_icon(dlg);
    if dlg.is_null() {
        return match kind {
            MsgKind::Warn => MsgResult::Ok,
            MsgKind::Confirm => MsgResult::No,
        };
    }
    apply_dark_title_bar(dlg, dark);

    let body_font = font_regular(s(13));
    let btn_font = font_semibold(s(12));
    let icon_font = font_bold(s(20));

    // body 靜態文字（邏輯座標；自動換行、主題色）
    create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        body,
        SS_NOPREFIX,
        pad_l + icon_w_l + gap_l,
        content_top_l + (body_area_h_l - body_h_l) / 2,
        text_avail_l,
        body_h_l,
        0,
        body_font,
    );

    // 按鈕（owner-draw，邏輯座標）
    let by = buttons_y_l;
    let focus_btn = match kind {
        MsgKind::Warn => create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            "",
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            client_w_l - pad_l - btn_w_l,
            by,
            btn_w_l,
            btn_h_l,
            ID_MSG_OK,
            btn_font,
        ),
        MsgKind::Confirm => {
            let btn_no = create_ctrl(
                dlg,
                dpi,
                dark,
                "BUTTON",
                "",
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                client_w_l - pad_l - btn_w_l,
                by,
                btn_w_l,
                btn_h_l,
                ID_MSG_NO,
                btn_font,
            );
            create_ctrl(
                dlg,
                dpi,
                dark,
                "BUTTON",
                "",
                BS_OWNERDRAW as u32 | WS_TABSTOP,
                client_w_l - pad_l - btn_w_l * 2 - gap_l,
                by,
                btn_w_l,
                btn_h_l,
                ID_MSG_YES,
                btn_font,
            );
            btn_no
        }
    };

    // 圖示徽章座標（實體，供 WM_PAINT 直接繪製）
    let icon_top_l = content_top_l + (body_area_h_l - icon_w_l) / 2;
    let mut state = Box::new(MsgBoxState {
        kind,
        lang,
        dark,
        dpi,
        theme: DlgTheme::new(dark),
        btn_font,
        icon_font,
        icon_r: RECT {
            left: s(pad_l),
            top: s(icon_top_l),
            right: s(pad_l + icon_w_l),
            bottom: s(icon_top_l + icon_w_l),
        },
        result: Cell::new(match kind {
            MsgKind::Warn => MsgResult::Ok,
            MsgKind::Confirm => MsgResult::No,
        }),
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&*state as *const MsgBoxState) as isize);
        SetFocus(focus_btn);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(body_font as _);
        DeleteObject(btn_font as _);
        DeleteObject(icon_font as _);
    }
    state.result.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fx_converter_rate_resolution_and_input_guards() {
        let mut quotes = HashMap::new();
        quotes.insert(
            "USD/TWD".to_string(),
            FxQuoteData {
                key: "USD/TWD".into(),
                rate: 32.5,
                prev_close: 32.4,
                change: 0.1,
                change_percent: 0.31,
                updated_at: "12:00:00".into(),
            },
        );
        quotes.insert(
            "JPY/TWD".to_string(),
            FxQuoteData {
                key: "JPY/TWD".into(),
                rate: 0.2,
                prev_close: 0.2,
                change: 0.0,
                change_percent: 0.0,
                updated_at: "12:00:00".into(),
            },
        );
        // 異常資料（0 或 NaN）應被安全忽略
        quotes.insert(
            "BAD/TWD".to_string(),
            FxQuoteData {
                key: "BAD/TWD".into(),
                rate: 0.0,
                prev_close: 0.0,
                change: 0.0,
                change_percent: 0.0,
                updated_at: "12:00:00".into(),
            },
        );
        // 同幣別
        assert_eq!(resolve_fx_rate("USD", "USD", &quotes), Some(1.0));
        // 直接與反向
        assert_eq!(resolve_fx_rate("USD", "TWD", &quotes), Some(32.5));
        let inv = resolve_fx_rate("TWD", "USD", &quotes).unwrap();
        assert!((inv - 1.0 / 32.5).abs() < 1e-9);
        // 透過 TWD 交叉換算 USD -> JPY
        let cross = resolve_fx_rate("USD", "JPY", &quotes).unwrap();
        assert!((cross - 162.5).abs() < 1e-9);
        // 無資料與異常值安全回傳 None
        assert_eq!(resolve_fx_rate("BAD", "TWD", &quotes), None);
        assert_eq!(resolve_fx_rate("GBP", "CHF", &quotes), None);

        // 金額輸入例外防護（含 -0 正規化與拒絕科學記號 1e3）
        assert_eq!(parse_amount_input("1,234.5"), Some(1234.5));
        assert_eq!(parse_amount_input("0"), Some(0.0));
        let neg_zero = parse_amount_input("-0").unwrap();
        assert_eq!(neg_zero, 0.0);
        assert!(!neg_zero.is_sign_negative());
        assert_eq!(parse_amount_input(""), None);
        assert_eq!(parse_amount_input("-100"), None);
        assert_eq!(parse_amount_input("abc"), None);
        assert_eq!(parse_amount_input("NaN"), None);
        assert_eq!(parse_amount_input("inf"), None);
        assert_eq!(parse_amount_input("1e3"), None);
        assert_eq!(parse_amount_input("1E5"), None);
        assert_eq!(parse_amount_input("1e20"), None);

        // 極小匯率（如 KRW -> TWD = 0.0234）保留 4 位小數，不截斷為 2 位
        assert_eq!(format_converted_amount(10.0 * 0.0234, 0.0234), "0.2340");
        // 極小反向匯率溢位防護（1.0 / 1e-320 == Inf）
        quotes.insert(
            "TINY/TWD".to_string(),
            FxQuoteData {
                key: "TINY/TWD".into(),
                rate: 1e-320,
                prev_close: 1e-320,
                change: 0.0,
                change_percent: 0.0,
                updated_at: "12:00:00".into(),
            },
        );
        assert_eq!(resolve_fx_rate("TWD", "TINY", &quotes), None);

        // 即時千分位格式化測試（保留小數點與尾端 0）
        assert_eq!(format_amount_input_live("1000").as_deref(), Some("1,000"));
        assert_eq!(
            format_amount_input_live("1234567.89").as_deref(),
            Some("1,234,567.89")
        );
        assert_eq!(format_amount_input_live("1000.").as_deref(), Some("1,000."));
        assert_eq!(
            format_amount_input_live("1000.00").as_deref(),
            Some("1,000.00")
        );
        assert_eq!(format_amount_input_live("0.25").as_deref(), Some("0.25"));
        assert_eq!(format_amount_input_live("").as_deref(), Some(""));
        assert_eq!(format_amount_input_live("abc"), None);
    }

    #[test]
    fn test_parse_optional_nonneg_decimal() {
        // 空欄位/純空白不可靜默 fallback 為 0，須回傳 Err 讓呼叫者顯示警告
        assert!(parse_optional_nonneg_decimal("").is_err());
        assert!(parse_optional_nonneg_decimal("   ").is_err());
        assert_eq!(parse_optional_nonneg_decimal("0"), Ok(0.0));
        assert_eq!(parse_optional_nonneg_decimal("100"), Ok(100.0));
        assert_eq!(parse_optional_nonneg_decimal("12.345"), Ok(12.345));
        assert_eq!(parse_optional_nonneg_decimal("1,234.56"), Ok(1234.56));
        assert_eq!(parse_optional_nonneg_decimal(".5"), Ok(0.5));

        assert!(parse_optional_nonneg_decimal("-1").is_err());
        assert!(parse_optional_nonneg_decimal("+10").is_err());
        assert!(parse_optional_nonneg_decimal("abc").is_err());
        assert!(parse_optional_nonneg_decimal("100a").is_err());
        assert!(parse_optional_nonneg_decimal("12.3.4").is_err());
        assert!(parse_optional_nonneg_decimal(".").is_err());
        assert!(parse_optional_nonneg_decimal("1e5").is_err());
        assert!(parse_optional_nonneg_decimal("NaN").is_err());
        assert!(parse_optional_nonneg_decimal("inf").is_err());
    }

    #[test]
    fn test_stock_symbol_format_validation() {
        assert!(is_valid_stock_symbol_format("2330", Market::Tw));
        assert!(is_valid_stock_symbol_format("00631L", Market::Tw));
        assert!(is_valid_stock_symbol_format("2330.TW", Market::Tw));
        assert!(is_valid_stock_symbol_format("NVDA", Market::Us));
        assert!(is_valid_stock_symbol_format("BRK-B", Market::Us));
        assert!(is_valid_stock_symbol_format("BRK.B", Market::Us));
        assert!(is_valid_stock_symbol_format("^GSPC", Market::Us));

        assert!(!is_valid_stock_symbol_format("", Market::Tw));
        assert!(!is_valid_stock_symbol_format("台積電", Market::Tw));
        assert!(!is_valid_stock_symbol_format("2330 0050", Market::Tw));
        assert!(!is_valid_stock_symbol_format("AAPL!", Market::Us));
        assert!(!is_valid_stock_symbol_format("蘋果", Market::Us));
        assert!(!is_valid_stock_symbol_format("...", Market::Tw));
        assert!(!is_valid_stock_symbol_format("-", Market::Us));
        assert!(!is_valid_stock_symbol_format("^", Market::Us));
    }

    /// 以 GDI DT_CALCRECT 實測字串在指定 DPI/字型大小/字重/可用寬度下的尺寸。
    /// 回傳 (single_line_width, wrapped_height)。
    fn measure_w(dpi: u32, font_px: i32, weight: u32, avail_w: i32, text: &str) -> (i32, i32) {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
            DeleteDC, DrawTextW, SelectObject,
        };
        let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        assert!(!hdc.is_null());
        let font = crate::win32_util::create_ui_font(s(font_px), weight);
        let old = unsafe { SelectObject(hdc, font as _) };
        let w = to_wide(text);
        let mut r1 = RECT {
            left: 0,
            top: 0,
            right: avail_w,
            bottom: 0,
        };
        unsafe {
            DrawTextW(
                hdc,
                w.as_ptr(),
                (w.len() - 1) as i32,
                &mut r1,
                DT_CALCRECT | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER,
            );
        }
        let single_w = r1.right - r1.left;
        let mut r2 = RECT {
            left: 0,
            top: 0,
            right: avail_w,
            bottom: 0,
        };
        unsafe {
            DrawTextW(
                hdc,
                w.as_ptr(),
                (w.len() - 1) as i32,
                &mut r2,
                DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK,
            );
        }
        let wrapped_h = r2.bottom - r2.top;
        unsafe {
            SelectObject(hdc, old);
            DeleteObject(font as _);
            DeleteDC(hdc);
        }
        (single_w, wrapped_h)
    }

    fn measure(dpi: u32, font_px: i32, avail_w: i32, text: &str) -> (i32, i32) {
        measure_w(dpi, font_px, 400, avail_w, text)
    }

    /// 量測 4 語系 × 多 DPI 的全專案固定尺寸控制項與主視窗／詳情視窗邊界，
    /// 任何語系/解析度跑版（單行超寬或換行高度超過控制項）都會讓測試失敗。
    #[test]
    fn new_strings_fit_across_dpi_and_langs() {
        // 常見縮放：100/125/150/175/200/250/300%
        let dpis = [96u32, 120, 144, 168, 192, 240, 288];
        let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
        let sc = |dpi: u32, px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;

        for &dpi in &dpis {
            let scale = dpi as f32 / 96.0;
            for &lang in &langs {
                // 1) 錯誤詳情「可能原因」：固定靜態 384x72 邏輯、12px 字、換行
                let causes_box_h = sc(dpi, 72);
                let (_, h) = measure(dpi, 12, sc(dpi, 384), lang.possible_causes());
                assert!(
                    h <= causes_box_h,
                    "possible_causes 跑版 @{}dpi {:?}: 高 {} > 容高 {}",
                    dpi,
                    lang,
                    h,
                    causes_box_h
                );

                // 2) 主視窗總收益列「無持股／尚無報價提示」：
                //    - 標準預設 (480 -> 可用 400+) 以 12px 單行可完整容納
                //    - 浮動預設 (320 -> 可用 284) 經 draw_text_fit 降級 10px (xs) 亦可完整容納不出現 '...'
                let std_avail = sc(dpi, 400);
                let (w1, _) = measure(dpi, 12, std_avail, lang.hint_no_position_summary());
                let (w2, _) = measure(dpi, 12, std_avail, lang.hint_no_quote_yet());
                assert!(
                    w1 <= std_avail,
                    "hint_no_position_summary 標準寬跑版 @{}dpi {:?}",
                    dpi,
                    lang
                );
                assert!(
                    w2 <= std_avail,
                    "hint_no_quote_yet 標準寬跑版 @{}dpi {:?}",
                    dpi,
                    lang
                );

                let float_avail = sc(dpi, 284);
                let (fw1, _) = measure(dpi, 10, float_avail, lang.hint_no_position_summary());
                let (fw2, _) = measure(dpi, 10, float_avail, lang.hint_no_quote_yet());
                assert!(
                    fw1 <= float_avail,
                    "hint_no_position_summary 浮動預設 284 @10px 超寬 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    fw1,
                    float_avail
                );
                assert!(
                    fw2 <= float_avail,
                    "hint_no_quote_yet 浮動預設 284 @10px 超寬 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    fw2,
                    float_avail
                );

                // 3) 主視窗空清單提示（股票 & 匯率）：浮動最小寬 260（扣 pad+h_pad 後可用寬 224）折行後高度須 <= 80
                let empty_avail = sc(dpi, 224);
                let empty_max_h = sc(dpi, 80);
                let (_, eh1) = measure(dpi, 13, empty_avail, lang.empty_watchlist());
                let (_, eh2) = measure(dpi, 13, empty_avail, lang.empty_fx_watchlist());
                assert!(
                    eh1 <= empty_max_h,
                    "empty_watchlist 折行溢高 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    eh1,
                    empty_max_h
                );
                assert!(
                    eh2 <= empty_max_h,
                    "empty_fx_watchlist 折行溢高 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    eh2,
                    empty_max_h
                );

                // 4) 主視窗頂部工具列膠囊按鈕（Pin=28, Float=36, Std=34, Set=32）
                for (lbl, bw) in [
                    (lang.btn_top_pin(), 28),
                    (lang.mode_floating(), 36),
                    (lang.mode_standard(), 34),
                    (lang.btn_top_settings(), 32),
                ] {
                    let box_w = sc(dpi, bw - 2);
                    let (tw, _) = measure(dpi, 12, box_w, lbl);
                    assert!(
                        tw <= box_w,
                        "主視窗頂部按鈕 '{}' 超出寬 {} @{}dpi {:?}: tw={}",
                        lbl,
                        bw,
                        dpi,
                        lang,
                        tw
                    );
                }

                // 5) 設定視窗「關於」分頁：Check Updates (semibold 13, w=112) 與 Download/Website (regular 13, w=104)
                let chk_upd_box = sc(dpi, 112 - 4);
                let (cu_w, _) = measure_w(dpi, 13, 600, chk_upd_box, lang.btn_check_update());
                assert!(
                    cu_w <= chk_upd_box,
                    "btn_check_update 超出 112px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    cu_w,
                    chk_upd_box
                );
                for dl_lbl in [lang.btn_download_update(), lang.btn_go_website()] {
                    let dl_box = sc(dpi, 104 - 4);
                    let (dl_w, _) = measure(dpi, 13, dl_box, dl_lbl);
                    assert!(
                        dl_w <= dl_box,
                        "關於分頁右側按鈕 '{}' 超出 104px @{}dpi {:?}",
                        dl_lbl,
                        dpi,
                        lang
                    );
                }
                let ver_box = sc(dpi, 182);
                for is_store in [true, false] {
                    let ver_lbl = lang.about_version_label("99.99.99", is_store);
                    let (vw, _) = measure(dpi, 13, ver_box, &ver_lbl);
                    assert!(
                        vw <= ver_box,
                        "about_version_label '{}' 超出 182px @{}dpi {:?}: {} > {}",
                        ver_lbl,
                        dpi,
                        lang,
                        vw,
                        ver_box
                    );
                }
                let upd_status_box = sc(dpi, 408);
                for upd_msg in [
                    lang.update_failed(&UpdateError::Network.summary(lang)),
                    lang.update_failed(lang.store_unavailable()),
                ] {
                    let (uw, _) = measure(dpi, 12, upd_status_box, &upd_msg);
                    assert!(
                        uw <= upd_status_box,
                        "ID_SET_UPD_STATUS '{}' 超出 408px @{}dpi {:?}: {} > {}",
                        upd_msg,
                        dpi,
                        lang,
                        uw,
                        upd_status_box
                    );
                }

                // 6) 設定視窗「一般」分頁 Store 版開機自動啟動多行 Checkbox (w~384, h=42)
                let store_chk_h = sc(dpi, 42);
                let (_, sh) = measure(dpi, 13, sc(dpi, 384), lang.autostart_unsupported());
                assert!(
                    sh <= store_chk_h,
                    "autostart_unsupported 雙行高度超出 42px @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    sh,
                    store_chk_h
                );

                // 7) 新增自選股對話框：線上搜尋按鈕 (w=108)、頂部提示 (408x20, 12px)、直接加入按鈕 (w=118, 13px) 與雙行驗證狀態列 (406x34, 12px)
                let search_btn_box = sc(dpi, 108 - 6);
                let (sb_w, _) = measure(dpi, 13, search_btn_box, lang.btn_search());
                assert!(
                    sb_w <= search_btn_box,
                    "btn_search 超出 108px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    sb_w,
                    search_btn_box
                );
                let (ap_w, ap_h) = measure(dpi, 12, sc(dpi, 408), lang.add_prompt());
                assert!(
                    ap_w <= sc(dpi, 408) && ap_h <= sc(dpi, 20),
                    "add_prompt 超出 408x20 @{}dpi {:?}: {}x{} > {}x{}",
                    dpi,
                    lang,
                    ap_w,
                    ap_h,
                    sc(dpi, 408),
                    sc(dpi, 20)
                );
                let add_direct_box = sc(dpi, 118 - 6);
                let (ad_w, _) = measure(dpi, 13, add_direct_box, lang.btn_add_direct());
                assert!(
                    ad_w <= add_direct_box,
                    "btn_add_direct 超出 118px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    ad_w,
                    add_direct_box
                );
                let rep_box = sc(dpi, 78 - 6);
                let (rep_w, _) = measure(dpi, 12, rep_box, lang.btn_report_issue());
                assert!(
                    rep_w <= rep_box,
                    "ID_SET_REPORT_ISSUE 超出 78px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    rep_w,
                    rep_box
                );
                let (_, dpapi_h) = measure(dpi, 12, sc(dpi, 408), lang.dpapi_encrypted_note());
                assert!(
                    dpapi_h <= sc(dpi, 34),
                    "dpapi_encrypted_note 超出 408x34 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    dpapi_h,
                    sc(dpi, 34)
                );
                let add_status_h = sc(dpi, 34);
                let search_conn_err =
                    QuoteError::new(crate::i18n::QuoteErrorKind::SearchConnect).summary(lang);
                for st_msg in [
                    lang.invalid_symbol_format_msg(),
                    lang.invalid_number_msg(),
                    lang.symbol_not_found(),
                    lang.invalid_partial_position_msg(),
                    search_conn_err.as_str(),
                ] {
                    let (_, mh) = measure(dpi, 12, sc(dpi, 406), st_msg);
                    assert!(
                        mh <= add_status_h,
                        "ID_ADD_STATUS 訊息溢高 @{}dpi {:?}: {} > {} ({})",
                        dpi,
                        lang,
                        mh,
                        add_status_h,
                        st_msg
                    );
                }

                // 8) 新版本更新提示彈窗：動態高度 body_h_l 須能完整容納換行實體高度（含日文 3 行）
                let upd_body = lang.update_prompt_body("1.4.4", "1.4.5");
                let upd_w = sc(dpi, 334);
                let (_, upd_phys_h) = measure(dpi, 13, upd_w, &upd_body);
                let body_h_l = ((upd_phys_h as f32 / scale).ceil() as i32).max(44);
                assert!(
                    upd_phys_h <= sc(dpi, body_h_l),
                    "update_prompt_body 動態高度不足 @{}dpi {:?}: phys={} > box={}",
                    dpi,
                    lang,
                    upd_phys_h,
                    sc(dpi, body_h_l)
                );

                // 9) 新增貨幣對對話框：基準/目標標籤 (w=48) 與取消按鈕 (w=84)
                for fx_lbl in [lang.fx_base_label(), lang.fx_quote_label()] {
                    let (lw, _) = measure(dpi, 13, sc(dpi, 48), fx_lbl);
                    assert!(
                        lw <= sc(dpi, 48),
                        "FX 標籤 '{}' 超出 48px @{}dpi {:?}",
                        fx_lbl,
                        dpi,
                        lang
                    );
                }
                let (cancel_w, _) = measure(dpi, 13, sc(dpi, 84 - 6), lang.btn_cancel());
                assert!(
                    cancel_w <= sc(dpi, 84 - 6),
                    "FX 取消鈕超出 84px @{}dpi {:?}",
                    dpi,
                    lang
                );

                // 10) 個股詳情視窗：窄視窗下無持股提示折行高度 <= 90，精簡持倉金額可放入最小欄值寬
                let (_, nph) = measure(dpi, 11, sc(dpi, 225), lang.no_position_hint());
                assert!(
                    nph <= sc(dpi, 90),
                    "detail no_position_hint 折行溢高 @{}dpi {:?}",
                    dpi,
                    lang
                );
                let compact_sample = format!(
                    "+{}",
                    crate::win32_util::format_compact_amount(138_250_000.0, lang)
                );
                let (cw, _) = measure_w(dpi, 10, 700, sc(dpi, 80), &compact_sample);
                assert!(
                    cw <= sc(dpi, 68),
                    "detail 精簡大額損益 '{}' 過寬 @{}dpi {:?}: {}",
                    compact_sample,
                    dpi,
                    lang,
                    cw
                );
            }
        }

        // 11) 鍵盤提示：標準預設左側可用寬約 368 邏輯，驗證各語系/解析度可容納
        for &dpi in &dpis {
            let left_avail = sc(dpi, 368);
            for &lang in &langs {
                let (w, _) = measure(dpi, 12, left_avail, lang.hint_keyboard());
                assert!(
                    w <= left_avail,
                    "hint_keyboard 跑版 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    w,
                    left_avail
                );
            }
        }

        // 12) 編輯持股對話框兩行預覽（含大金額與極端精簡回退）：固定 316x42 邏輯、13px 字
        for &dpi in &dpis {
            let preview_w = sc(dpi, 316);
            let preview_h = sc(dpi, 42);
            for &lang in &langs {
                let line1 = format!("{}12,500,000", lang.label_cost_basis());
                let line2 = format!(
                    "{}: +{} (+99999.99%)",
                    lang.label_pnl(),
                    crate::win32_util::format_compact_amount(5_000_000_000_000.0, lang)
                );
                let two_line = format!("{line1}\r\n{line2}");
                let (w1, _) = measure(dpi, 13, preview_w, &line1);
                let (w2, _) = measure(dpi, 13, preview_w, &line2);
                let (_, h) = measure(dpi, 13, preview_w, &two_line);
                assert!(
                    w1 <= preview_w,
                    "edit_pos_preview line1 超寬 @{}dpi {:?}",
                    dpi,
                    lang
                );
                assert!(
                    w2 <= preview_w,
                    "edit_pos_preview line2 超寬 @{}dpi {:?}",
                    dpi,
                    lang
                );
                assert!(
                    h <= preview_h,
                    "edit_pos_preview 兩行高度超界 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    h,
                    preview_h
                );
            }
        }

        // 13) 全對話框 dlg_outer_size 外框與內部控制項安全邊距驗證（96–288 DPI）
        //     (name, client_w_l, client_h_l, max_ctrl_right_l, max_ctrl_bottom_l)
        let dlg_specs = [
            ("EditPosition", 352, 184, 334, 166),
            ("AddStock", 442, 346, 424, 331),
            ("Settings(Normal)", 444, 260, 426, 244),
            ("Settings(About)", 444, 516, 426, 500),
            ("AddFx", 348, 224, 332, 208),
            ("FxConverter", 348, 202, 334, 186),
            ("ErrorDetail", 420, 316, 402, 300),
        ];
        for &dpi in &dpis {
            for &(name, cw_l, ch_l, mr_l, mb_l) in &dlg_specs {
                let (win_w, win_h) = dlg_outer_size(dpi, cw_l, ch_l);
                let cw_px = sc(dpi, cw_l);
                let ch_px = sc(dpi, ch_l);
                assert!(
                    win_w > cw_px && win_h > ch_px,
                    "{name} 外框未含非客戶區 @{}dpi",
                    dpi
                );
                assert!(
                    cw_px - sc(dpi, mr_l) >= sc(dpi, 12),
                    "{name} 右側安全邊距不足 @{}dpi: client_w={} ctrl_r={}",
                    dpi,
                    cw_px,
                    sc(dpi, mr_l)
                );
                assert!(
                    ch_px - sc(dpi, mb_l) >= sc(dpi, 12),
                    "{name} 底部安全邊距不足 @{}dpi: client_h={} ctrl_b={}",
                    dpi,
                    ch_px,
                    sc(dpi, mb_l)
                );
            }
        }
    }

    /// 自繪主題訊息框：最長文案（存檔失敗）× 4 語系 × 多 DPI 的動態高度須落在合理範圍，
    /// 確保對話框不會過矮（截斷）或過高（超出螢幕）。
    #[test]
    fn themed_msgbox_body_sizing_bounded() {
        let bodies = [
            Lang::ZhTw.save_failed_msg("disk full"),
            Lang::ZhCn.save_failed_msg("disk full"),
            Lang::En.save_failed_msg("disk full"),
            Lang::Ja.save_failed_msg("disk full"),
        ];
        for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
            let scale = dpi as f32 / 96.0;
            // text_avail = 380 - 16*2 - 40 - 12（邏輯）→ 實體
            let avail = ((380.0 - 32.0 - 40.0 - 12.0) * scale).round() as i32;
            for body in &bodies {
                let h = wrap_height(dpi, 13, avail, body);
                let logical = h as f32 / scale;
                assert!(
                    logical >= 13.0,
                    "msgbox body 過矮 @{}dpi: 邏輯高 {} < 13",
                    dpi,
                    logical
                );
                assert!(
                    logical <= 150.0,
                    "msgbox body 過高 @{}dpi: 邏輯高 {} > 150（對話框會超出螢幕）",
                    dpi,
                    logical
                );
            }
        }
    }

    /// 多解析度「幾何」驗證：對 96–288 DPI 逐一以 AdjustWindowRectExForDpi 換算外框，
    /// 斷言「按鈕完整落在客戶區內、標題列/邊框高度 > 0」，鎖死解析度造成的跑版。
    #[test]
    fn msgbox_geometry_button_in_client_all_dpi() {
        for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
            let scale = dpi as f32 / 96.0;
            let s = |px: i32| ((px as f32) * scale).round() as i32;
            // 與 show_themed_message 相同邏輯配置
            let client_w_l = 380i32;
            let pad_l = 16i32;
            let icon_w_l = 40i32;
            let gap_l = 12i32;
            let btn_w_l = 64i32;
            let btn_h_l = 22i32;
            let text_avail_l = client_w_l - pad_l * 2 - icon_w_l - gap_l;
            let body_h_phys = wrap_height(dpi, 13, s(text_avail_l), "此股票已在自選股清單中");
            let body_h_l = ((body_h_phys as f32 / scale).round() as i32).max(19);
            let content_top_l = 16i32;
            let body_area_h_l = body_h_l.max(icon_w_l);
            let buttons_y_l = content_top_l + body_area_h_l + 14;
            let client_h_l = buttons_y_l + btn_h_l + 16;

            let mut wr = RECT {
                left: 0,
                top: 0,
                right: s(client_w_l),
                bottom: s(client_h_l),
            };
            unsafe {
                AdjustWindowRectExForDpi(
                    &mut wr,
                    WS_POPUP | WS_CAPTION | WS_SYSMENU,
                    0,
                    WS_EX_DLGMODALFRAME,
                    dpi,
                );
            }
            let win_w = wr.right - wr.left;
            let win_h = wr.bottom - wr.top;
            let client_w_px = s(client_w_l);
            let client_h_px = s(client_h_l);
            // 標題列/邊框（外框 − 客戶區）應為正
            assert!(win_h - client_h_px > 0, "外框高未含標題列 @{}dpi", dpi);
            assert!(win_w >= client_w_px, "外框寬 < 客戶區 @{}dpi", dpi);

            // 按鈕（邏輯 → 實體）須完整落在客戶區內
            let btn_x_l = client_w_l - pad_l - btn_w_l;
            let btn_right_px = s(btn_x_l + btn_w_l);
            let btn_bottom_px = s(buttons_y_l + btn_h_l);
            assert!(
                btn_x_l >= 0 && btn_right_px <= client_w_px,
                "按鈕水平超出客戶區 @{}dpi: right={} client_w={}",
                dpi,
                btn_right_px,
                client_w_px
            );
            assert!(
                buttons_y_l >= 0 && btn_bottom_px <= client_h_px,
                "按鈕垂直超出客戶區 @{}dpi: bottom={} client_h={}",
                dpi,
                btn_bottom_px,
                client_h_px
            );
        }
    }
}
