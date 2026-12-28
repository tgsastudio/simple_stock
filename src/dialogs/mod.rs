//! DPI 感知 + 深淺色主題原生 Win32 對話框模組
//! 包含三個與主視窗視覺一致的輕量原生對話框（零 OpenGL 開銷）：
//! 1. 編輯持股對話框（持有數量 / 持有成本 / 即時總成本與收益預覽）
//! 2. 新增自選股對話框（代碼輸入 / 市場切換 / 線上非同步搜尋 / 持股成本選填）
//! 3. 設定對話框（刷新頻率 / 省電開關 / 語系 / 配色 / 透明度 / 深淺色 / 置頂 / GitHub 檢查更新）

use crate::config::{
    AppConfig, ColorScheme, FxPair, LanguageSetting, Market, RefreshMode, StockItem,
};
use crate::gdi_util::scale_px;
use crate::i18n::{Lang, QuoteError, QuoteErrorKind, UpdateError, resolve_lang};
use crate::quote::{
    FxQuoteData, SearchResult, format_fx_rate, fx_decimals, guess_market, search_symbols,
    verify_stock_symbol,
};
use crate::updater::{
    GITHUB_WIKI_URL, UpdateCheckResult, check_for_updates, is_microsoft_store_package,
    open_store_update_page,
};
#[cfg(test)]
use crate::win32_util::create_ui_font_for_lang;
use crate::win32_util::{
    LIGHT_SURFACE, apply_dark_title_bar, copy_to_clipboard, font_bold_for_lang,
    font_regular_for_lang, font_semibold_for_lang, format_number, format_shares,
    is_autostart_supported, is_windows_autostart_enabled, measure_text_width_gdi,
    monitor_work_area, open_url_in_browser, rgb, set_windows_autostart, to_wide,
    virtual_screen_bounds,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateCompatibleDC, CreatePen, CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_TOP, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetDC, GetStockObject, GetTextMetricsW, GetWindowDC, HBRUSH,
    HDC, HFONT, InvalidateRect, NULL_BRUSH, OPAQUE, PAINTSTRUCT, PS_DOT, PS_SOLID, Polygon,
    RDW_FRAME, RDW_INVALIDATE, RedrawWindow, ReleaseDC, RoundRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, ShowScrollBar,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, IsWindowEnabled, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_OWNERDRAW, CB_ADDSTRING,
    CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CallWindowProcW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, GetClientRect,
    GetDlgCtrlID, GetDlgItem, GetForegroundWindow, GetMessageW, GetPropW, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IsDialogMessageW,
    IsWindow, IsWindowVisible, LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LBS_NOTIFY,
    LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RemovePropW, SB_VERT, SW_HIDE,
    SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
    SetForegroundWindow, SetPropW, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORDLG,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_ENABLE,
    WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_PRINTCLIENT,
    WM_SETFOCUS, WM_SETFONT, WM_SETICON, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_DLGMODALFRAME, WS_GROUP, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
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
const BM_GETSTATE_MSG: u32 = 0x00F2;
const BM_SETSTATE_MSG: u32 = 0x00F3;
const BST_CHECKED_FLAG: usize = 0x0001;
const BST_PUSHED_FLAG: usize = 0x0004;
const BST_FOCUS_FLAG: usize = 0x0008;
const WM_QUERYUISTATE_MSG: u32 = 0x0129;
const UISF_HIDEFOCUS_FLAG: usize = 0x0001;
const BST_CHECKED: usize = 1;
const EN_CHANGE: u16 = 0x0300;
const LBN_DBLCLK: u16 = 2;
const LBN_SELCHANGE: u16 = 1;
const SS_PATHELLIPSIS: u32 = 0x0000_8000;
const SS_ENDELLIPSIS: u32 = 0x0000_4000;
const SS_CENTERIMAGE: u32 = 0x0000_0200;
const SS_NOPREFIX: u32 = 0x0000_0080;
const BS_MULTILINE: u32 = 0x0000_2000;
const ES_MULTILINE_STYLE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_READONLY_STYLE: u32 = 0x0800;
const WS_HSCROLL: u32 = 0x0010_0000;
const LB_SETHORIZONTALEXTENT: u32 = 0x0194;
const EM_SETRECT_MSG: u32 = 0x00B3;
const EM_SETMARGINS_MSG: u32 = 0x00D3;
const EC_LEFTMARGIN_FLAG: usize = 0x0001;
const EC_RIGHTMARGIN_FLAG: usize = 0x0002;
const HTCLIENT_VAL: LRESULT = 1;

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
        LIGHT_SURFACE.bg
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
    scale_px(dpi, px)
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

struct DarkRadioState {
    orig_proc: isize,
    dpi: u32,
}

fn dark_radio_state_prop() -> *const u16 {
    static PROP: OnceLock<Vec<u16>> = OnceLock::new();
    PROP.get_or_init(|| to_wide("SSTK_DARK_RADIO")).as_ptr()
}

/// 繪製深色模式 Radio 按鈕：優先使用 `OpenThemeData(hwnd, "BUTTON")` 繪製 Windows 11 原生深色圓點，
/// 若無主題則以 GDI 繪製，文字一律以深色高對比白字輸出（繞過 `DarkMode_Explorer` `BP_RADIOBUTTON` 黑字 Bug）。
unsafe fn paint_dark_radio(hwnd: HWND, hdc: HDC, dpi: u32) {
    #[link(name = "uxtheme")]
    unsafe extern "system" {
        fn OpenThemeData(hwnd: HWND, psz_class_list: *const u16) -> isize;
        fn CloseThemeData(htheme: isize) -> i32;
        fn GetThemePartSize(
            htheme: isize,
            hdc: HDC,
            part_id: i32,
            state_id: i32,
            prc: *const RECT,
            e_size: i32,
            psz: *mut SIZE,
        ) -> i32;
        fn DrawThemeBackground(
            htheme: isize,
            hdc: HDC,
            part_id: i32,
            state_id: i32,
            prect: *const RECT,
            pclip_rect: *const RECT,
        ) -> i32;
    }

    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let bg_brush = CreateSolidBrush(dlg_bg_color(true));
        FillRect(hdc, &rc, bg_brush);
        DeleteObject(bg_brush as _);

        let enabled = IsWindowEnabled(hwnd) != 0;
        let st_bits = SendMessageW(hwnd, BM_GETSTATE_MSG, 0, 0) as usize;
        let checked = (st_bits & BST_CHECKED_FLAG) != 0;
        let pressed = (st_bits & BST_PUSHED_FLAG) != 0;
        let focused = (st_bits & BST_FOCUS_FLAG) != 0;
        let hovered = enabled && is_btn_hovered(hwnd);

        // BP_RADIOBUTTON = 2; RBS_UNCHECKED*=1..4, RBS_CHECKED*=5..8
        let base = if checked { 5 } else { 1 };
        let state_id = if !enabled {
            base + 3
        } else if pressed {
            base + 2
        } else if hovered {
            base + 1
        } else {
            base
        };

        let cls = to_wide("BUTTON");
        let htheme = OpenThemeData(hwnd, cls.as_ptr());
        let mut glyph_sz = SIZE {
            cx: sc(dpi, 14),
            cy: sc(dpi, 14),
        };
        if htheme != 0 {
            let _ = GetThemePartSize(
                htheme,
                hdc,
                2,
                state_id,
                ptr::null(),
                1, // TS_TRUE
                &mut glyph_sz,
            );
        }
        let gw = glyph_sz.cx.max(sc(dpi, 12));
        let gh = glyph_sz.cy.max(sc(dpi, 12));
        let gy = rc.top + ((rc.bottom - rc.top - gh) / 2).max(0);
        let glyph_rc = RECT {
            left: rc.left,
            top: gy,
            right: rc.left + gw,
            bottom: gy + gh,
        };
        if htheme != 0 {
            DrawThemeBackground(htheme, hdc, 2, state_id, &glyph_rc, ptr::null());
            CloseThemeData(htheme);
        } else {
            // 無系統視覺主題時的 GDI 備援圓點
            let ring_col = if checked {
                rgb(96, 184, 255)
            } else {
                rgb(154, 166, 188)
            };
            let fill_col = if checked {
                rgb(96, 184, 255)
            } else {
                rgb(35, 42, 56)
            };
            let pen = CreatePen(PS_SOLID, 1, ring_col);
            let br = CreateSolidBrush(fill_col);
            let old_p = SelectObject(hdc, pen as _);
            let old_b = SelectObject(hdc, br as _);
            windows_sys::Win32::Graphics::Gdi::Ellipse(
                hdc,
                glyph_rc.left,
                glyph_rc.top,
                glyph_rc.right,
                glyph_rc.bottom,
            );
            SelectObject(hdc, old_b);
            SelectObject(hdc, old_p);
            DeleteObject(br as _);
            DeleteObject(pen as _);
            if checked {
                let inset = (gw / 4).max(3);
                let dot_br = CreateSolidBrush(rgb(18, 22, 30));
                let dot_pen = CreatePen(PS_SOLID, 1, rgb(18, 22, 30));
                let old_p2 = SelectObject(hdc, dot_pen as _);
                let old_b2 = SelectObject(hdc, dot_br as _);
                windows_sys::Win32::Graphics::Gdi::Ellipse(
                    hdc,
                    glyph_rc.left + inset,
                    glyph_rc.top + inset,
                    glyph_rc.right - inset,
                    glyph_rc.bottom - inset,
                );
                SelectObject(hdc, old_b2);
                SelectObject(hdc, old_p2);
                DeleteObject(dot_br as _);
                DeleteObject(dot_pen as _);
            }
        }

        let len = GetWindowTextLengthW(hwnd);
        if len > 0 {
            let mut buf = vec![0u16; len as usize + 1];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if got > 0 {
                let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
                let old_f = if !font.is_null() {
                    SelectObject(hdc, font as _)
                } else {
                    ptr::null_mut()
                };
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(
                    hdc,
                    if enabled {
                        rgb(232, 238, 246)
                    } else {
                        rgb(120, 132, 152)
                    },
                );
                let mut txt_rc = RECT {
                    left: glyph_rc.right + sc(dpi, 6),
                    top: rc.top,
                    right: rc.right,
                    bottom: rc.bottom,
                };
                DrawTextW(
                    hdc,
                    buf.as_ptr(),
                    got,
                    &mut txt_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );

                let ui_state = SendMessageW(hwnd, WM_QUERYUISTATE_MSG, 0, 0) as usize;
                if focused && enabled && (ui_state & UISF_HIDEFOCUS_FLAG) == 0 {
                    let mut meas = txt_rc;
                    DrawTextW(
                        hdc,
                        buf.as_ptr(),
                        got,
                        &mut meas,
                        DT_CALCRECT | DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    let th = (meas.bottom - meas.top).max(1);
                    let ty = rc.top + ((rc.bottom - rc.top - th) / 2).max(0);
                    let foc_rc = RECT {
                        left: (txt_rc.left - 2).max(glyph_rc.right + 1),
                        top: (ty - 1).max(rc.top),
                        right: (meas.right + 2).min(rc.right),
                        bottom: (ty + th + 1).min(rc.bottom),
                    };
                    let pen = CreatePen(PS_DOT, 1, rgb(147, 197, 253));
                    let old_p = SelectObject(hdc, pen as _);
                    let old_b = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
                    RoundRect(
                        hdc,
                        foc_rc.left,
                        foc_rc.top,
                        foc_rc.right,
                        foc_rc.bottom,
                        3,
                        3,
                    );
                    SelectObject(hdc, old_b);
                    SelectObject(hdc, old_p);
                    DeleteObject(pen as _);
                }

                if !old_f.is_null() {
                    SelectObject(hdc, old_f);
                }
            }
        }
    }
}

/// Windows 11 `DarkMode_Explorer` 主題下 `BP_RADIOBUTTON` 漏設文字色（會強制畫成黑字），
/// 此 subclass 保留 `BS_AUTORADIOBUTTON` 全部原生互動與原生圓點，僅接管繪製以輸出清晰深色白字。
unsafe extern "system" fn dark_radio_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state_ptr = GetPropW(hwnd, dark_radio_state_prop()) as *mut DarkRadioState;
        let (orig, dpi) = if !state_ptr.is_null() {
            ((*state_ptr).orig_proc, (*state_ptr).dpi)
        } else {
            (0, 96)
        };

        match msg {
            WM_ERASEBKGND => return 1,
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
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !hdc.is_null() {
                    paint_dark_radio(hwnd, hdc, dpi);
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_PRINTCLIENT => {
                let hdc = wparam as HDC;
                if !hdc.is_null() {
                    paint_dark_radio(hwnd, hdc, dpi);
                    return 0;
                }
            }
            WM_NCDESTROY => {
                RemovePropW(hwnd, btn_hover_prop());
                let raw = RemovePropW(hwnd, dark_radio_state_prop()) as *mut DarkRadioState;
                if !raw.is_null() {
                    drop(Box::from_raw(raw));
                }
            }
            _ => {}
        }

        let res = if orig != 0 {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(orig);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        };

        // 原生 BUTTON 在點擊／切換／失焦時會繞過 WM_PAINT 直接 GetDC 繪製黑字，立即強制走自繪覆蓋
        if matches!(
            msg,
            BM_SETCHECK
                | BM_SETSTATE_MSG
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_KEYDOWN
                | WM_KEYUP
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_ENABLE
        ) {
            InvalidateRect(hwnd, ptr::null(), 0);
            UpdateWindow(hwnd);
        }
        res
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
            (
                LIGHT_SURFACE.dlg_btn_disabled_bg,
                LIGHT_SURFACE.dlg_btn_disabled_border,
                LIGHT_SURFACE.dlg_btn_disabled_txt,
            )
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
                LIGHT_SURFACE.dlg_btn_pressed
            } else if hovered {
                LIGHT_SURFACE.dlg_btn_hover
            } else {
                LIGHT_SURFACE.dlg_btn_idle
            },
            if hovered {
                rgb(132, 154, 190)
            } else {
                LIGHT_SURFACE.dlg_btn_border
            },
            rgb(28, 36, 52),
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

struct SingleEditPad {
    orig_proc: isize,
    dark: bool,
    pad_x: i32,
    pad_y: i32,
}

fn edit_pad_prop() -> *const u16 {
    static PROP: OnceLock<Vec<u16>> = OnceLock::new();
    PROP.get_or_init(|| to_wide("StockTW_SingleEditPad"))
        .as_ptr()
}

fn measure_font_line_height(font: HFONT, fallback_px: i32) -> i32 {
    if font.is_null() {
        return fallback_px;
    }
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        if dc.is_null() {
            return fallback_px;
        }
        let old = SelectObject(dc, font as _);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let ok = GetTextMetricsW(dc, &mut tm) != 0;
        SelectObject(dc, old);
        DeleteDC(dc);
        if ok && tm.tmHeight > 0 {
            tm.tmHeight
        } else {
            fallback_px
        }
    }
}

/// 單行 EDIT 子類化：透過 WM_NCCALCSIZE / WM_NCPAINT 讓文字在輸入框內垂直置中並具左右內距，
/// 同時保持原生單行 EDIT 行為（Tab、Enter、IME、ES_AUTOHSCROLL）。
unsafe extern "system" fn single_line_edit_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let raw = unsafe { GetPropW(hwnd, edit_pad_prop()) } as *mut SingleEditPad;
    if raw.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let orig_proc = unsafe { (*raw).orig_proc };
    let dark = unsafe { (*raw).dark };
    let pad_x = unsafe { (*raw).pad_x };
    let pad_y = unsafe { (*raw).pad_y };
    let border = 1i32;

    match msg {
        WM_NCCALCSIZE => {
            if lparam != 0 {
                // wparam==0 時 lparam 為 *mut RECT；wparam!=0 時為 *mut NCCALCSIZE_PARAMS（首欄位即 rgrc[0]: RECT）
                let rc = unsafe { &mut *(lparam as *mut RECT) };
                let avail_w = (rc.right - rc.left - 2 * border).max(0);
                let avail_h = (rc.bottom - rc.top - 2 * border).max(0);
                let inset_x = border + pad_x.min(avail_w / 3);
                let inset_y = border + pad_y.min(avail_h / 2);
                rc.left += inset_x;
                rc.right = (rc.right - inset_x).max(rc.left);
                rc.top += inset_y;
                rc.bottom = (rc.bottom - inset_y).max(rc.top);
            }
            0
        }
        WM_NCPAINT => unsafe {
            let hdc = GetWindowDC(hwnd);
            if !hdc.is_null() {
                let mut wr: RECT = std::mem::zeroed();
                GetWindowRect(hwnd, &mut wr);
                let w = wr.right - wr.left;
                let h = wr.bottom - wr.top;
                let focused = GetFocus() == hwnd;
                let border_col = if focused {
                    if dark {
                        rgb(88, 162, 248)
                    } else {
                        rgb(46, 125, 232)
                    }
                } else if dark {
                    rgb(96, 108, 128)
                } else {
                    rgb(176, 184, 198)
                };
                let bg_col = if dark {
                    rgb(35, 42, 56)
                } else {
                    rgb(255, 255, 255)
                };

                // 繪製外框四邊（1px）
                let bdr_br = CreateSolidBrush(border_col);
                let top_b = RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: border,
                };
                let bot_b = RECT {
                    left: 0,
                    top: (h - border).max(0),
                    right: w,
                    bottom: h,
                };
                let left_b = RECT {
                    left: 0,
                    top: border,
                    right: border,
                    bottom: (h - border).max(border),
                };
                let right_b = RECT {
                    left: (w - border).max(0),
                    top: border,
                    right: w,
                    bottom: (h - border).max(border),
                };
                FillRect(hdc, &top_b, bdr_br);
                FillRect(hdc, &bot_b, bdr_br);
                FillRect(hdc, &left_b, bdr_br);
                FillRect(hdc, &right_b, bdr_br);
                DeleteObject(bdr_br as _);

                // 以輸入框底色填滿邊框與客戶區之間的上下左右內距帶
                let avail_w = (w - 2 * border).max(0);
                let avail_h = (h - 2 * border).max(0);
                let px = pad_x.min(avail_w / 3);
                let py = pad_y.min(avail_h / 2);
                let bg_br = CreateSolidBrush(bg_col);
                if py > 0 {
                    let top_p = RECT {
                        left: border,
                        top: border,
                        right: (w - border).max(border),
                        bottom: border + py,
                    };
                    let bot_p = RECT {
                        left: border,
                        top: (h - border - py).max(border),
                        right: (w - border).max(border),
                        bottom: (h - border).max(border),
                    };
                    FillRect(hdc, &top_p, bg_br);
                    FillRect(hdc, &bot_p, bg_br);
                }
                if px > 0 {
                    let left_p = RECT {
                        left: border,
                        top: border,
                        right: border + px,
                        bottom: (h - border).max(border),
                    };
                    let right_p = RECT {
                        left: (w - border - px).max(border),
                        top: border,
                        right: (w - border).max(border),
                        bottom: (h - border).max(border),
                    };
                    FillRect(hdc, &left_p, bg_br);
                    FillRect(hdc, &right_p, bg_br);
                }
                DeleteObject(bg_br as _);
                ReleaseDC(hwnd, hdc);
            }
            0
        },
        WM_NCHITTEST => HTCLIENT_VAL,
        WM_SETFOCUS | WM_KILLFOCUS => unsafe {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(orig_proc);
            let res = CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam);
            RedrawWindow(
                hwnd,
                ptr::null(),
                ptr::null_mut(),
                RDW_FRAME | RDW_INVALIDATE,
            );
            res
        },
        WM_NCDESTROY => unsafe {
            RemovePropW(hwnd, edit_pad_prop());
            drop(Box::from_raw(raw));
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(orig_proc);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        },
        _ => unsafe {
            let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(orig_proc);
            CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
        },
    }
}

/// 多行 EDIT 套用上下左右內距（避免文字貼齊上框線與左右邊框）
fn apply_multiline_edit_padding(ctrl: HWND, dpi: u32) {
    if ctrl.is_null() {
        return;
    }
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(ctrl, &mut rc);
        let pad_x = sc(dpi, 8);
        let pad_y = sc(dpi, 5);
        if rc.right - rc.left > pad_x * 2 && rc.bottom - rc.top > pad_y * 2 {
            rc.left += pad_x;
            rc.right -= pad_x;
            rc.top += pad_y;
            rc.bottom -= pad_y;
            SendMessageW(ctrl, EM_SETRECT_MSG, 0, &rc as *const RECT as LPARAM);
        } else {
            let margin_px = pad_x as usize;
            let margins = (margin_px << 16) | (margin_px & 0xFFFF);
            SendMessageW(
                ctrl,
                EM_SETMARGINS_MSG,
                EC_LEFTMARGIN_FLAG | EC_RIGHTMARGIN_FLAG,
                margins as LPARAM,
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
        let is_single_line_edit =
            class.eq_ignore_ascii_case("EDIT") && (style & ES_MULTILINE_STYLE) == 0;
        // 單行 EDIT 由 single_line_edit_wndproc 自繪 1px 外框與內距，移除 WS_BORDER 避免 ComCtl32 重複繪製內框線
        let create_style = if is_single_line_edit {
            style & !WS_BORDER
        } else {
            style
        };
        let ctrl = CreateWindowExW(
            0,
            wc.as_ptr(),
            wt.as_ptr(),
            WS_CHILD | WS_VISIBLE | create_style,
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
            if dark
                && class.eq_ignore_ascii_case("BUTTON")
                && (style & 0xF) == BS_AUTORADIOBUTTON as u32
            {
                let orig = SetWindowLongPtrW(
                    ctrl,
                    GWLP_WNDPROC,
                    dark_radio_wndproc as *const () as usize as isize,
                );
                if orig != 0 {
                    let st = Box::new(DarkRadioState {
                        orig_proc: orig,
                        dpi,
                    });
                    SetPropW(ctrl, dark_radio_state_prop(), Box::into_raw(st) as _);
                }
            }
            if is_single_line_edit {
                // 清空 EDIT 內建左右 margin，改由 WM_NCCALCSIZE 的 pad_x 精準控制左右留白
                SendMessageW(
                    ctrl,
                    EM_SETMARGINS_MSG,
                    EC_LEFTMARGIN_FLAG | EC_RIGHTMARGIN_FLAG,
                    0,
                );
                let ctrl_h_px = sc(dpi, h);
                let line_h = measure_font_line_height(font, sc(dpi, 15));
                let pad_y = ((ctrl_h_px - 2 - line_h) / 2).max(0);
                let pad_x = sc(dpi, 4).max(3);
                let orig = SetWindowLongPtrW(
                    ctrl,
                    GWLP_WNDPROC,
                    single_line_edit_wndproc as *const () as usize as isize,
                );
                if orig != 0 {
                    let state = Box::new(SingleEditPad {
                        orig_proc: orig,
                        dark,
                        pad_x,
                        pad_y,
                    });
                    SetPropW(ctrl, edit_pad_prop(), Box::into_raw(state) as _);
                    SetWindowPos(
                        ctrl,
                        ptr::null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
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

fn parent_work_area(parent: HWND) -> (i32, i32, i32, i32) {
    if !parent.is_null() && unsafe { IsWindow(parent) != 0 } {
        monitor_work_area(parent)
    } else {
        virtual_screen_bounds()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ClampedScrollDlgLayout {
    outer_w: i32,
    outer_h: i32,
    #[cfg_attr(not(test), allow(dead_code))]
    client_h_l: i32,
    scroll_h_l: i32,
    btn_y_l: i32,
}

/// 依 DPI 與螢幕工作區高度動態計算含可捲動區之對話框版面，必要時壓縮捲動區高度確保底部按鈕可見
#[allow(clippy::too_many_arguments)]
fn compute_clamped_scroll_layout(
    dpi: u32,
    work_area_h: i32,
    client_w_l: i32,
    scroll_y_l: i32,
    default_scroll_h_l: i32,
    min_scroll_h_l: i32,
    btn_gap_l: i32,
    btn_h_l: i32,
    bot_margin_l: i32,
) -> ClampedScrollDlgLayout {
    let default_client_h_l = scroll_y_l + default_scroll_h_l + btn_gap_l + btn_h_l + bot_margin_l;
    let (outer_w, default_outer_h) = dlg_outer_size(dpi, client_w_l, default_client_h_l);
    let max_outer_h = work_area_h - sc(dpi, 16);
    let excess_px = (default_outer_h - max_outer_h).max(0);
    let avail_shrink = (default_scroll_h_l - min_scroll_h_l).max(0);
    let shrink_l = if excess_px > 0 && avail_shrink > 0 {
        let scale = dpi as f32 / 96.0;
        ((excess_px as f32 / scale).ceil() as i32).clamp(0, avail_shrink)
    } else {
        0
    };
    let scroll_h_l = default_scroll_h_l - shrink_l;
    let btn_y_l = scroll_y_l + scroll_h_l + btn_gap_l;
    let client_h_l = btn_y_l + btn_h_l + bot_margin_l;
    let (_, outer_h) = dlg_outer_size(dpi, client_w_l, client_h_l);
    ClampedScrollDlgLayout {
        outer_w,
        outer_h,
        client_h_l,
        scroll_h_l,
        btn_y_l,
    }
}

fn center_pos(parent: HWND, dlg_w: i32, dlg_h: i32) -> (i32, i32) {
    unsafe {
        let has_parent = !parent.is_null() && IsWindow(parent) != 0;
        let (wa_x, wa_y, wa_w, wa_h) = parent_work_area(parent);
        let mut r = RECT {
            left: wa_x,
            top: wa_y,
            right: wa_x + wa_w,
            bottom: wa_y + wa_h,
        };
        if has_parent {
            let mut pr: RECT = std::mem::zeroed();
            if GetWindowRect(parent, &mut pr) != 0 {
                r = pr;
            }
        }
        let margin_x = 10.min(((wa_w - dlg_w) / 2).max(0));
        let margin_y = 10.min(((wa_h - dlg_h) / 2).max(0));
        let min_x = wa_x + margin_x;
        let max_x = (wa_x + wa_w - dlg_w - margin_x).max(min_x);
        let min_y = wa_y + margin_y;
        let max_y = (wa_y + wa_h - dlg_h - margin_y).max(min_y);
        let cx = (r.left + ((r.right - r.left) - dlg_w) / 2).clamp(min_x, max_x);
        let cy = (r.top + ((r.bottom - r.top) - dlg_h) / 2).clamp(min_y, max_y);
        (cx, cy)
    }
}

mod add_stock;
mod edit_position;
mod fx;
mod msgbox;
mod settings;
mod validation;

pub use add_stock::open_add_stock_dialog;
pub use edit_position::open_edit_position_dialog_with_save;
pub use fx::{open_add_fx_dialog, open_fx_converter_dialog};
pub use msgbox::{
    MsgKind, MsgResult, open_error_detail_dialog, open_update_prompt_dialog, show_themed_message,
};
pub use settings::open_settings_dialog;
use validation::{is_valid_stock_symbol_format, parse_optional_nonneg_decimal};

fn run_modal_loop(parent: HWND, dlg: HWND, initial_focus: HWND, done_flag: &AtomicBool) {
    unsafe {
        let parent_was_enabled = !parent.is_null() && IsWindowEnabled(parent) != 0;
        if parent_was_enabled {
            EnableWindow(parent, 0);
        }
        ShowWindow(dlg, SW_SHOW);
        SetForegroundWindow(dlg);
        if !initial_focus.is_null() {
            SetFocus(initial_focus);
        }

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

type SaveResult = Result<(), (Lang, String)>;
type SavePositionFn<'a> = RefCell<Box<dyn FnMut(f64, f64) -> SaveResult + 'a>>;
type SaveItemFn<'a, T> = RefCell<Box<dyn FnMut(&T) -> SaveResult + 'a>>;
type SearchRx = RefCell<Option<Receiver<Result<Vec<SearchResult>, QuoteError>>>>;
type VerifyRx = RefCell<Option<Receiver<(StockItem, Result<String, QuoteError>)>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_clamped_scroll_layout_clamps_extreme_short_viewport() {
        for &dpi in &[96u32, 144, 192, 240, 288] {
            // 1) 充足高度：不壓縮，維持預設捲動區高度
            let normal = compute_clamped_scroll_layout(dpi, 2000, 442, 180, 112, 24, 12, 27, 15);
            assert_eq!(normal.scroll_h_l, 112);
            assert_eq!(normal.btn_y_l, 180 + 112 + 12);
            assert_eq!(normal.client_h_l, normal.btn_y_l + 27 + 15);

            // 2) 極端超矮視窗（excess_px > avail_shrink）：捲動區安全夾至 min_scroll_h_l，且按鈕仍在客戶區內
            let tiny = compute_clamped_scroll_layout(dpi, 180, 442, 180, 112, 24, 12, 27, 15);
            assert_eq!(tiny.scroll_h_l, 24);
            assert_eq!(tiny.btn_y_l, 180 + 24 + 12);
            assert_eq!(tiny.client_h_l, tiny.btn_y_l + 27 + 15);
            assert!(tiny.outer_h < normal.outer_h);

            // 3) 臨界工作區：觸發部分壓縮時外框高度須 <= work_area_h - sc(dpi, 16)
            let (_, full_h) = dlg_outer_size(dpi, 442, 180 + 112 + 12 + 27 + 15);
            let tight_wa_h = full_h - sc(dpi, 10);
            let tight =
                compute_clamped_scroll_layout(dpi, tight_wa_h, 442, 180, 112, 24, 12, 27, 15);
            assert!(tight.scroll_h_l >= 24 && tight.scroll_h_l < 112);
            assert!(tight.outer_h <= tight_wa_h - sc(dpi, 16));
        }
    }
}
