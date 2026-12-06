//! DPI 感知 + 深淺色主題原生 Win32 對話框模組
//! 包含三個與主視窗視覺一致的輕量原生對話框（零 OpenGL 開銷）：
//! 1. 編輯持股對話框（持有數量 / 持有成本 / 即時總成本與收益預覽）
//! 2. 新增自選股對話框（代碼輸入 / 市場切換 / 線上非同步搜尋 / 持股成本選填）
//! 3. 設定對話框（刷新頻率 / 省電開關 / 語系 / 配色 / 透明度 / 深淺色 / 置頂 / GitHub 檢查更新）

use crate::config::{AppConfig, ColorScheme, FxPair, LanguageSetting, Market, RefreshMode, StockItem};
use crate::i18n::{Lang, resolve_lang};
use crate::quote::{
    FxQuoteData, SearchResult, format_fx_rate, fx_decimals, guess_market, search_symbols,
    verify_stock_symbol,
};
use crate::updater::{
    GITHUB_WIKI_URL, UpdateCheckResult, check_for_updates, is_microsoft_store_package,
    open_store_update_page,
};
use crate::win32_util::{
    apply_dark_title_bar, font_regular, font_semibold, format_number, format_shares,
    is_autostart_supported, is_windows_autostart_enabled, monitor_work_area, open_url_in_browser,
    rgb, set_windows_autostart, to_wide, virtual_screen_bounds,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    FillRect, HBRUSH, HDC, HFONT, InvalidateRect, OPAQUE, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_OWNERDRAW, BS_PUSHBUTTON,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL, GWLP_USERDATA, GetClientRect, GetDlgCtrlID,
    GetDlgItem, GetMessageW, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, HMENU, IDC_ARROW, IsDialogMessageW, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LBS_NOTIFY, LoadCursorW, MB_ICONWARNING, MB_OK, MSG, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DRAWITEM, WM_ERASEBKGND, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WM_APP_DLG_ASYNC: u32 = WM_APP + 10;
const IDCANCEL: i32 = 2;
const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;
const EN_CHANGE: u16 = 0x0300;
const LBN_DBLCLK: u16 = 2;
const LBN_SELCHANGE: u16 = 1;
const SS_PATHELLIPSIS: u32 = 0x0000_8000;
const SS_NOPREFIX: u32 = 0x0000_0080;
const ES_MULTILINE_STYLE: u32 = 0x0004;
const ES_READONLY_STYLE: u32 = 0x0800;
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
        let (bg_col, edit_bg, text_col) = if dark {
            (rgb(24, 29, 39), rgb(35, 42, 56), rgb(232, 238, 246))
        } else {
            (rgb(246, 248, 252), rgb(255, 255, 255), rgb(24, 28, 36))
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
            DeleteObject(self.bg_brush as _);
            DeleteObject(self.edit_brush as _);
        }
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

fn get_ctrl_text(hwnd: HWND, id: i32) -> String {
    unsafe {
        let ctrl = GetDlgItem(hwnd, id);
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
        }
        ctrl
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

fn parse_finite_nonneg(raw: &str) -> Option<f64> {
    let v = raw.trim().replace(',', "").parse::<f64>().ok()?;
    if v.is_finite() && v >= 0.0 {
        Some(if v == 0.0 { 0.0 } else { v })
    } else {
        None
    }
}

/// 檢查直接加入自選股時的股票代碼格式（不含空白、中文或無效字元）
fn is_valid_stock_symbol_format(sym: &str, market: Market) -> bool {
    let s = sym.trim();
    if s.is_empty() || s.len() > 20 {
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
        return Ok(0.0);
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

/// 驗證對話框內數值輸入欄位；格式錯誤時跳出警告並將游標聚焦回該欄位
fn validate_decimal_field(hwnd: HWND, ctrl_id: i32, lang: Lang, title: &str) -> Option<f64> {
    let raw = get_ctrl_text(hwnd, ctrl_id);
    match parse_optional_nonneg_decimal(&raw) {
        Ok(v) => Some(v),
        Err(()) => {
            let msg = to_wide(lang.invalid_number_msg());
            let ttl = to_wide(title);
            unsafe {
                MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
                SetFocus(GetDlgItem(hwnd, ctrl_id));
            }
            None
        }
    }
}

fn run_modal_loop(parent: HWND, dlg: HWND, done_flag: &AtomicBool) {
    unsafe {
        if !parent.is_null() {
            EnableWindow(parent, 0);
        }
        ShowWindow(dlg, SW_SHOW);
        SetForegroundWindow(dlg);

        let mut msg: MSG = std::mem::zeroed();
        let mut quit_code: Option<i32> = None;
        while !done_flag.load(Ordering::Acquire) {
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

        if !parent.is_null() {
            EnableWindow(parent, 1);
            SetForegroundWindow(parent);
        }
        DestroyWindow(dlg);
        if let Some(code) = quit_code {
            PostQuitMessage(code);
        }
    }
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

struct EditPosState {
    item: StockItem,
    current_price: Option<f64>,
    lang: Lang,
    theme: DlgTheme,
    result: Option<(f64, f64)>,
    done: AtomicBool,
}

unsafe extern "system" fn edit_pos_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditPosState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u16;
            if (id == ID_EP_SHARES || id == ID_EP_COST) && code == EN_CHANGE {
                update_edit_pos_preview(hwnd, st);
            } else if id == ID_EP_SAVE {
                let Some(shares) =
                    validate_decimal_field(hwnd, ID_EP_SHARES, st.lang, st.lang.edit_pos_title())
                else {
                    return 0;
                };
                let Some(cost) =
                    validate_decimal_field(hwnd, ID_EP_COST, st.lang, st.lang.edit_pos_title())
                else {
                    return 0;
                };
                st.result = Some((shares, cost));
                st.done.store(true, Ordering::Release);
            } else if id == ID_EP_CLEAR {
                st.result = Some((0.0, 0.0));
                st.done.store(true, Ordering::Release);
            } else if id == ID_EP_CANCEL || id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn update_edit_pos_preview(hwnd: HWND, st: &EditPosState) {
    let shares = parse_finite_nonneg(&get_ctrl_text(hwnd, ID_EP_SHARES)).unwrap_or(0.0);
    let cost = parse_finite_nonneg(&get_ctrl_text(hwnd, ID_EP_COST)).unwrap_or(0.0);
    let basis = shares * cost;
    if shares > 0.0 && cost > 0.0 && basis.is_finite() {
        let dec = if st.item.market == Market::Tw { 0 } else { 2 };
        let mut text = format!(
            "{}{}",
            st.lang.label_cost_basis(),
            format_number(basis, dec)
        );
        if let Some(p) = st.current_price.filter(|p| p.is_finite()) {
            let profit = shares * p - basis;
            let pct = (profit / basis) * 100.0;
            let sign = if profit > 0.0 { "+" } else { "" };
            text.push_str(&format!(
                "  |  {}: {sign}{} ({sign}{pct:.2}%)",
                st.lang.label_pnl(),
                format_number(profit, dec)
            ));
        }
        set_ctrl_text(hwnd, ID_EP_PREVIEW, &text);
    } else {
        set_ctrl_text(hwnd, ID_EP_PREVIEW, "");
    }
}

/// 開啟「編輯持股」對話框，回傳 `Some((shares, avg_cost))` 或 `None`
pub fn open_edit_position_dialog(
    parent: HWND,
    item: &StockItem,
    current_price: Option<f64>,
    cfg: &AppConfig,
) -> Option<(f64, f64)> {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_EditPosDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(edit_pos_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 360);
    let dlg_h = sc(dpi, 200);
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
    if dlg.is_null() {
        return None;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);

    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let shares_init = if item.shares > 0.0 {
        format_shares(item.shares).replace(',', "")
    } else {
        String::new()
    };
    let cost_init = if item.avg_cost > 0.0 {
        format!("{:.2}", item.avg_cost)
    } else {
        String::new()
    };

    create_ctrl(dlg, dpi, dark, "STATIC", lang.label_shares(), SS_NOPREFIX, 18, 20, 92, 22, 0, font);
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

    create_ctrl(dlg, dpi, dark, "STATIC", lang.label_avg_cost(), SS_NOPREFIX, 18, 54, 92, 22, 0, font);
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

    create_ctrl(dlg, dpi, dark, "STATIC", "", SS_NOPREFIX, 18, 86, 316, 24, ID_EP_PREVIEW, font);

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_save(),
        BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
        66,
        122,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        156,
        122,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        246,
        122,
        82,
        26,
        ID_EP_CANCEL,
        font,
    );

    let mut state = Box::new(EditPosState {
        item: item.clone(),
        current_price,
        lang,
        theme: DlgTheme::new(cfg.dark_mode),
        result: None,
        done: AtomicBool::new(false),
    });
    update_edit_pos_preview(dlg, &state);

    unsafe {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut *state as *mut EditPosState) as isize);
        SetFocus(ed_shares);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
    }
    state.result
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

struct AddStockState {
    lang: Lang,
    dark: bool,
    theme: DlgTheme,
    existing_keys: Vec<String>,
    added: RefCell<Vec<StockItem>>,
    results: RefCell<Vec<SearchResult>>,
    search_rx: RefCell<Option<Receiver<Result<Vec<SearchResult>, String>>>>,
    verify_rx: RefCell<Option<Receiver<(StockItem, Result<String, String>)>>>,
    status_is_error: Cell<bool>,
    done: AtomicBool,
    alive: Arc<AtomicBool>,
}

fn read_add_position(hwnd: HWND, st: &AddStockState) -> Option<(f64, f64)> {
    let Some(shares) = validate_decimal_field(hwnd, ID_ADD_SHARES, st.lang, st.lang.add_title())
    else {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_number_msg());
        return None;
    };
    let Some(avg_cost) = validate_decimal_field(hwnd, ID_ADD_COST, st.lang, st.lang.add_title())
    else {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_number_msg());
        return None;
    };
    Some((shares, avg_cost))
}

fn try_push_stock(hwnd: HWND, st: &AddStockState, item: StockItem) {
    let key = item.key();
    if st.existing_keys.iter().any(|k| k == &key) {
        st.status_is_error.set(true);
        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.add_err_duplicate());
        let msg = to_wide(st.lang.add_err_duplicate());
        let ttl = to_wide(st.lang.add_title());
        unsafe {
            MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
        }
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
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AddStockState };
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
                    unsafe {
                        EnableWindow(GetDlgItem(hwnd, ID_ADD_DIRECT), 1);
                        EnableWindow(GetDlgItem(hwnd, ID_ADD_SEARCH), 1);
                    }
                    match verify_res {
                        Ok(real_name) => {
                            item.name = real_name;
                            try_push_stock(hwnd, st, item);
                        }
                        Err(_) => {
                            st.status_is_error.set(true);
                            set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.symbol_not_found());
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
                let lb = unsafe { GetDlgItem(hwnd, ID_ADD_LIST) };
                unsafe {
                    SendMessageW(lb, LB_RESETCONTENT, 0, 0);
                }
                match res {
                    Ok(list) => {
                        let is_empty = list.is_empty();
                        st.status_is_error.set(is_empty);
                        for r in &list {
                            let line = format!(
                                "[{}] {} - {} ({})",
                                r.market.badge(),
                                r.symbol,
                                r.name,
                                r.exchange
                            );
                            let w = to_wide(&line);
                            unsafe {
                                SendMessageW(lb, LB_ADDSTRING, 0, w.as_ptr() as isize);
                            }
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
                    Err(e) => {
                        st.status_is_error.set(true);
                        set_ctrl_text(hwnd, ID_ADD_STATUS, &e);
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
                    let idx = if guess_market(&sym) == Market::Tw { 0 } else { 1 };
                    unsafe {
                        SendMessageW(cb, CB_SETCURSEL, idx, 0);
                    }
                }
            } else if id == ID_ADD_SEARCH {
                let query = get_ctrl_text(hwnd, ID_ADD_SYM).trim().to_string();
                if !query.is_empty() {
                    st.status_is_error.set(false);
                    set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.searching());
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
                }
            } else if id == ID_ADD_DIRECT {
                let sym = get_ctrl_text(hwnd, ID_ADD_SYM).trim().to_uppercase();
                if !sym.is_empty() && st.verify_rx.borrow().is_none() {
                    let cb = unsafe { GetDlgItem(hwnd, ID_ADD_MARKET) };
                    let mkt = if unsafe { SendMessageW(cb, CB_GETCURSEL, 0, 0) } == 0 {
                        Market::Tw
                    } else {
                        Market::Us
                    };
                    if !is_valid_stock_symbol_format(&sym, mkt) {
                        st.status_is_error.set(true);
                        set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.invalid_symbol_format_msg());
                        let msg = to_wide(st.lang.invalid_symbol_format_msg());
                        let ttl = to_wide(st.lang.add_title());
                        unsafe {
                            MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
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
                        unsafe {
                            EnableWindow(GetDlgItem(hwnd, ID_ADD_DIRECT), 0);
                            EnableWindow(GetDlgItem(hwnd, ID_ADD_SEARCH), 0);
                        }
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
                }
            } else if id == ID_ADD_LIST && (code == LBN_DBLCLK || code == LBN_SELCHANGE) {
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
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.alive.store(false, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「新增自選股」對話框
pub fn open_add_stock_dialog(parent: HWND, cfg: &AppConfig) -> Vec<StockItem> {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_AddStockDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(add_stock_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 456);
    let dlg_h = sc(dpi, 376);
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
    if dlg.is_null() {
        return Vec::new();
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let small_font = font_regular(sc(dpi, 12));

    // 頂部輸入提示
    create_ctrl(dlg, dpi, dark, "STATIC", lang.add_prompt(), SS_NOPREFIX, 18, 14, 408, 20, 0, small_font);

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
        306,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        332,
        37,
        92,
        27,
        ID_ADD_SEARCH,
        font,
    );

    // 市場選擇（與下方欄位統一對齊 x=112）
    create_ctrl(dlg, dpi, dark, "STATIC", lang.label_market(), SS_NOPREFIX, 18, 78, 90, 22, 0, font);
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
    create_ctrl(dlg, dpi, dark, "STATIC", lang.label_shares(), SS_NOPREFIX, 18, 112, 90, 22, 0, font);
    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        112,
        109,
        104,
        25,
        ID_ADD_SHARES,
        font,
    );
    create_ctrl(dlg, dpi, dark, "STATIC", lang.label_avg_cost(), SS_NOPREFIX, 230, 112, 82, 22, 0, font);
    create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        "",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        316,
        109,
        108,
        25,
        ID_ADD_COST,
        font,
    );

    // 線上搜尋結果列表（加大高度，雙擊直接加入）
    create_ctrl(dlg, dpi, dark, "STATIC", lang.search_results_header(), SS_NOPREFIX, 18, 148, 406, 20, ID_ADD_STATUS, small_font);
    create_ctrl(
        dlg,
        dpi,
        dark,
        "LISTBOX",
        "",
        WS_BORDER | WS_VSCROLL | WS_TABSTOP | LBS_NOTIFY as u32,
        18,
        170,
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
        BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
        214,
        296,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        340,
        296,
        84,
        27,
        ID_ADD_CLOSE,
        font,
    );

    let mut state = Box::new(AddStockState {
        lang,
        dark,
        theme: DlgTheme::new(cfg.dark_mode),
        existing_keys: cfg.watchlist.iter().map(|s| s.key()).collect(),
        added: RefCell::new(Vec::new()),
        results: RefCell::new(Vec::new()),
        search_rx: RefCell::new(None),
        verify_rx: RefCell::new(None),
        status_is_error: Cell::new(false),
        done: AtomicBool::new(false),
        alive: Arc::new(AtomicBool::new(true)),
    });

    unsafe {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&*state as *const AddStockState) as isize);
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

struct SettingsState {
    cfg: RefCell<AppConfig>,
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
    update_rx: RefCell<Option<Receiver<Result<UpdateCheckResult, String>>>>,
    download_url: RefCell<Option<String>>,
}

fn switch_settings_tab(dlg: HWND, st: &SettingsState, tab: usize) {
    if tab >= 4 {
        return;
    }
    st.active_tab.set(tab);
    let (target_h, btn_y) = if tab == 3 {
        (sc(st.dpi, 540), sc(st.dpi, 460))
    } else {
        (sc(st.dpi, 286), sc(st.dpi, 206))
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

fn draw_settings_tab(st: &SettingsState, dis: &DRAWITEMSTRUCT, tab_idx: usize) {
    let is_active = tab_idx == st.active_tab.get();
    let is_pressed = (dis.itemState & ODS_SELECTED) != 0;
    let (bg_col, txt_col, accent_col) = if st.dark {
        (
            if is_active {
                rgb(38, 46, 62)
            } else if is_pressed {
                rgb(32, 39, 52)
            } else {
                rgb(24, 29, 39)
            },
            if is_active {
                rgb(238, 244, 255)
            } else {
                rgb(154, 166, 188)
            },
            rgb(78, 161, 255),
        )
    } else {
        (
            if is_active {
                rgb(255, 255, 255)
            } else if is_pressed {
                rgb(234, 240, 249)
            } else {
                rgb(246, 248, 252)
            },
            if is_active {
                rgb(22, 92, 192)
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

        if is_active {
            let bar_h = sc(st.dpi, 2).max(2);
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

fn draw_custom_button(
    st: &SettingsState,
    dis: &DRAWITEMSTRUCT,
    label: &str,
    bg_col: u32,
    border_col: u32,
    txt_col: u32,
    font: HFONT,
) {
    unsafe {
        let hdc = dis.hDC;
        let rc = dis.rcItem;
        let bg_brush = CreateSolidBrush(bg_col);
        FillRect(hdc, &rc, bg_brush);
        DeleteObject(bg_brush as _);

        let border_brush = CreateSolidBrush(border_col);
        let bw = sc(st.dpi, 1).max(1);
        let top = RECT { left: rc.left, top: rc.top, right: rc.right, bottom: rc.top + bw };
        let bot = RECT { left: rc.left, top: rc.bottom - bw, right: rc.right, bottom: rc.bottom };
        let lft = RECT { left: rc.left, top: rc.top, right: rc.left + bw, bottom: rc.bottom };
        let rgt = RECT { left: rc.right - bw, top: rc.top, right: rc.right, bottom: rc.bottom };
        FillRect(hdc, &top, border_brush);
        FillRect(hdc, &bot, border_brush);
        FillRect(hdc, &lft, border_brush);
        FillRect(hdc, &rgt, border_brush);
        DeleteObject(border_brush as _);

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

fn draw_blue_primary_button(st: &SettingsState, dis: &DRAWITEMSTRUCT, label: &str) {
    let is_pressed = (dis.itemState & ODS_SELECTED) != 0;
    let bg_col = if is_pressed {
        rgb(18, 48, 108)
    } else {
        rgb(22, 61, 134)
    };
    draw_custom_button(
        st,
        dis,
        label,
        bg_col,
        rgb(45, 91, 171),
        rgb(255, 255, 255),
        st.tab_font,
    );
}

fn draw_green_issue_button(st: &SettingsState, dis: &DRAWITEMSTRUCT, label: &str) {
    let is_pressed = (dis.itemState & ODS_SELECTED) != 0;
    let (bg_col, border_col, txt_col) = if st.dark {
        (
            if is_pressed { rgb(24, 36, 29) } else { rgb(30, 44, 36) },
            rgb(68, 108, 84),
            rgb(148, 204, 168),
        )
    } else {
        (
            if is_pressed { rgb(224, 238, 228) } else { rgb(238, 246, 240) },
            rgb(154, 194, 168),
            rgb(48, 104, 68),
        )
    };
    draw_custom_button(st, dis, label, bg_col, border_col, txt_col, st.small_font);
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const SettingsState };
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
                sc(st.dpi, 448)
            } else {
                sc(st.dpi, 194)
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
                let btn_dl = unsafe { GetDlgItem(hwnd, ID_SET_DOWNLOAD) };
                match res {
                    Ok(info) if info.has_update => {
                        st.cfg.borrow_mut().last_update_check = chrono::Utc::now().timestamp();
                        *st.download_url.borrow_mut() = Some(info.download_url);
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_available(&info.latest_version),
                        );
                        unsafe {
                            EnableWindow(btn_dl, 1);
                        }
                    }
                    Ok(info) => {
                        st.cfg.borrow_mut().last_update_check = chrono::Utc::now().timestamp();
                        set_ctrl_text(
                            hwnd,
                            ID_SET_UPD_STATUS,
                            &st.lang.update_up_to_date(&info.latest_version),
                        );
                    }
                    Err(e) => {
                        set_ctrl_text(hwnd, ID_SET_UPD_STATUS, &st.lang.update_failed(&e));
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
                            &st.lang.update_failed("Microsoft Store unavailable"),
                        );
                    }
                } else if st.update_rx.borrow().is_none() {
                    set_ctrl_text(hwnd, ID_SET_UPD_STATUS, st.lang.update_checking());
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
            } else if id == ID_SET_WEBSITE {
                open_url_in_browser(GITHUB_WIKI_URL);
            } else if id == ID_SET_REPORT_ISSUE {
                open_url_in_browser(GITHUB_WIKI_URL);
            } else if id == ID_SET_SAVE {
                let modes = RefreshMode::all();
                let r_idx = unsafe {
                    SendMessageW(GetDlgItem(hwnd, ID_SET_REFRESH), CB_GETCURSEL, 0, 0)
                } as usize;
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

                let o_idx = unsafe {
                    SendMessageW(GetDlgItem(hwnd, ID_SET_OPACITY), CB_GETCURSEL, 0, 0)
                } as usize;

                let dark_mode = is_checked(hwnd, ID_SET_DARK);
                let always_on_top = is_checked(hwnd, ID_SET_TOP);
                let loss_cleaned = get_ctrl_text(hwnd, ID_SET_LOSS_ALERT).replace('%', "");
                let loss_trimmed = loss_cleaned.trim();
                let loss_val = match parse_optional_nonneg_decimal(loss_trimmed) {
                    Ok(v) if v <= 100.0 => v,
                    Ok(_) => {
                        switch_settings_tab(hwnd, st, 0);
                        let msg = to_wide(st.lang.invalid_percent_msg());
                        let ttl = to_wide(st.lang.settings_title());
                        unsafe {
                            MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
                            SetFocus(GetDlgItem(hwnd, ID_SET_LOSS_ALERT));
                        }
                        return 0;
                    }
                    Err(()) => {
                        switch_settings_tab(hwnd, st, 0);
                        let msg = to_wide(st.lang.invalid_number_msg());
                        let ttl = to_wide(st.lang.settings_title());
                        unsafe {
                            MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
                            SetFocus(GetDlgItem(hwnd, ID_SET_LOSS_ALERT));
                        }
                        return 0;
                    }
                };

                {
                    let mut cfg = st.cfg.borrow_mut();
                    if r_idx < modes.len() {
                        cfg.refresh_mode = modes[r_idx];
                    }
                    cfg.smart_market_hours = smart_market_hours;
                    cfg.pause_when_minimized = pause_when_minimized;
                    cfg.include_us_extended = include_us_extended;
                    cfg.language = language;
                    cfg.color_scheme = color_scheme;
                    if o_idx < OPACITY_STEPS.len() {
                        cfg.opacity = OPACITY_STEPS[o_idx];
                    }
                    cfg.dark_mode = dark_mode;
                    cfg.always_on_top = always_on_top;
                    cfg.loss_alert_pct = loss_val;
                }

                // 啟用時一律重寫（修正失效路徑）；停用時僅在原本已啟用才移除
                if st.autostart_supported {
                    let new_autostart = is_checked(hwnd, ID_SET_AUTOSTART);
                    if (new_autostart || st.initial_autostart != new_autostart)
                        && !set_windows_autostart(new_autostart)
                    {
                        let msg = to_wide(st.lang.autostart_failed());
                        let ttl = to_wide(st.lang.settings_title());
                        unsafe {
                            MessageBoxW(hwnd, msg.as_ptr(), ttl.as_ptr(), MB_OK | MB_ICONWARNING);
                        }
                    }
                }

                st.saved.set(true);
                st.done.store(true, Ordering::Release);
            } else if id == ID_SET_CANCEL || id == IDCANCEL {
                st.done.store(true, Ordering::Release);
            }
            0
        }
        WM_CLOSE => {
            st.done.store(true, Ordering::Release);
            0
        }
        WM_DESTROY => {
            st.alive.store(false, Ordering::Release);
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「設定」對話框（四個分頁：一般 / 外觀 / 刷新 / 關於）
pub fn open_settings_dialog(parent: HWND, cfg: &mut AppConfig) -> Option<AppConfig> {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_SettingsDlg_v2");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 460);
    let dlg_h = sc(dpi, 286);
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
        BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        18,
        130,
        408,
        24,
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
    let ver_str = if is_store {
        format!("Stock TW v{} (Store)", env!("CARGO_PKG_VERSION"))
    } else {
        format!("Stock TW v{} (GitHub)", env!("CARGO_PKG_VERSION"))
    };
    tab_ctrls[3].push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &ver_str,
        SS_NOPREFIX,
        18,
        61,
        206,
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
        234,
        58,
        92,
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
            BS_PUSHBUTTON as u32 | WS_TABSTOP,
            334,
            58,
            92,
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
            BS_PUSHBUTTON as u32 | WS_TABSTOP,
            334,
            58,
            92,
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
        if is_store { lang.store_update_note() } else { "" },
        SS_NOPREFIX,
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
        WS_BORDER | ES_MULTILINE_STYLE | ES_READONLY_STYLE,
        18,
        218,
        408,
        88,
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
        316,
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
        338,
        408,
        102,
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
        208,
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
        BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
        250,
        206,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        342,
        206,
        84,
        26,
        ID_SET_CANCEL,
        font,
    );

    let mut state = Box::new(SettingsState {
        cfg: RefCell::new(cfg.clone()),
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
    });
    switch_settings_tab(dlg, &state, 0);

    unsafe {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&*state as *const SettingsState) as isize);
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
    download: bool,
    done: AtomicBool,
}

unsafe extern "system" fn update_prompt_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut UpdatePromptState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if id == ID_UPD_DL {
                st.download = true;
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
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 376);
    let dlg_h = sc(dpi, 158);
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
    if dlg.is_null() {
        return false;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);
    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));

    let body = lang.update_prompt_body(env!("CARGO_PKG_VERSION"), latest_version);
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
        44,
        0,
        font,
    );

    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_download_update(),
        BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
        142,
        78,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        256,
        78,
        96,
        28,
        ID_UPD_CLOSE,
        font,
    );

    let mut state = Box::new(UpdatePromptState {
        theme: DlgTheme::new(cfg.dark_mode),
        download: false,
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(
            dlg,
            GWLP_USERDATA,
            (&mut *state as *mut UpdatePromptState) as isize,
        );
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
    }
    state.download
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

struct AddFxState {
    theme: DlgTheme,
    lang: Lang,
    existing_keys: Vec<String>,
    result: Option<FxPair>,
    done: AtomicBool,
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
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AddFxState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    if let Some(res) = st.theme.handle_color_msg(hwnd, msg, wparam) {
        return res;
    }

    match msg {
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
                    st.result = Some(pair);
                    st.done.store(true, Ordering::Release);
                }
            } else if id == ID_FX_ADD_OK || id == 1 {
                let b_idx = combo_sel_index(hwnd, ID_FX_ADD_BASE).min(COMMON_CURRENCIES.len() - 1);
                let q_idx = combo_sel_index(hwnd, ID_FX_ADD_QUOTE).min(COMMON_CURRENCIES.len() - 1);
                let pair = FxPair::new(COMMON_CURRENCIES[b_idx], COMMON_CURRENCIES[q_idx]);
                if !pair.is_valid() {
                    set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_same_currency());
                } else if st.existing_keys.iter().any(|k| k == &pair.key()) {
                    set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_duplicate());
                } else {
                    st.result = Some(pair);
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
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 開啟「新增貨幣對」原生對話框，成功回傳 `Some(FxPair)`
pub fn open_add_fx_dialog(parent: HWND, cfg: &AppConfig) -> Option<FxPair> {
    let lang = resolve_lang(cfg.language);
    let dpi = dpi_of(parent);
    let cls_name = to_wide("StockTW_AddFxDlg_v1");
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };

    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(add_fx_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 356);
    let dlg_h = sc(dpi, 256);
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
    if dlg.is_null() {
        return None;
    }
    apply_dark_title_bar(dlg, cfg.dark_mode);

    let dark = cfg.dark_mode;
    let font = font_regular(sc(dpi, 13));
    let font_sm = font_regular(sc(dpi, 12));

    create_ctrl(dlg, dpi, dark, "STATIC", lang.fx_base_label(), SS_NOPREFIX, 16, 20, 42, 22, 0, font);
    let cb_base = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        60,
        16,
        88,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        156,
        16,
        32,
        26,
        ID_FX_ADD_SWAP,
        font,
    );
    create_ctrl(dlg, dpi, dark, "STATIC", lang.fx_quote_label(), SS_NOPREFIX, 196, 20, 42, 22, 0, font);
    let cb_quote = create_ctrl(
        dlg,
        dpi,
        dark,
        "COMBOBOX",
        "",
        CBS_DROPDOWNLIST as u32 | WS_VSCROLL | WS_TABSTOP,
        240,
        16,
        88,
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
            BS_PUSHBUTTON as u32 | WS_TABSTOP,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
        166,
        180,
        76,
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
        BS_DEFPUSHBUTTON as u32 | WS_TABSTOP,
        250,
        180,
        78,
        28,
        ID_FX_ADD_OK,
        font,
    );

    let mut state = Box::new(AddFxState {
        theme: DlgTheme::new(cfg.dark_mode),
        lang,
        existing_keys: cfg.fx_watchlist.iter().map(|p| p.key()).collect(),
        result: None,
        done: AtomicBool::new(false),
    });

    unsafe {
        SetWindowLongPtrW(dlg, GWLP_USERDATA, (&mut *state as *mut AddFxState) as isize);
    }

    run_modal_loop(parent, dlg, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(font_sm as _);
    }
    state.result.take()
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
        && q.rate.is_finite() && q.rate > 0.0 {
            return Some(q.rate);
        }
    let rev_key = format!("{}/{}", to.to_uppercase(), from.to_uppercase());
    if let Some(q) = fx_quotes.get(&rev_key)
        && q.rate.is_finite() && q.rate > 0.0 {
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
            && q.rate.is_finite() && q.rate > 0.0 {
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
        if from_top {
            let txt = get_ctrl_text(hwnd, ID_FXC_AMT1);
            let out = parse_amount_input(&txt)
                .map(|a| format_converted_amount(a * r, r))
                .unwrap_or_default();
            set_ctrl_text(hwnd, ID_FXC_AMT2, &out);
        } else {
            let txt = get_ctrl_text(hwnd, ID_FXC_AMT2);
            let inv_r = 1.0 / r;
            let out = parse_amount_input(&txt)
                .map(|a| format_converted_amount(a / r, inv_r))
                .unwrap_or_default();
            set_ctrl_text(hwnd, ID_FXC_AMT1, &out);
        }

        let info = format!(
            "{} 1 {c1} = {} {c2}",
            st.lang.fx_spot_short(),
            format_fx_rate(r)
        );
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
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }

    let dlg_w = sc(dpi, 356);
    let dlg_h = sc(dpi, 238);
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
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
        BS_PUSHBUTTON as u32 | WS_TABSTOP,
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
        assert_eq!(format_amount_input_live("1234567.89").as_deref(), Some("1,234,567.89"));
        assert_eq!(format_amount_input_live("1000.").as_deref(), Some("1,000."));
        assert_eq!(format_amount_input_live("1000.00").as_deref(), Some("1,000.00"));
        assert_eq!(format_amount_input_live("0.25").as_deref(), Some("0.25"));
        assert_eq!(format_amount_input_live("").as_deref(), Some(""));
        assert_eq!(format_amount_input_live("abc"), None);
    }

    #[test]
    fn test_parse_optional_nonneg_decimal() {
        assert_eq!(parse_optional_nonneg_decimal(""), Ok(0.0));
        assert_eq!(parse_optional_nonneg_decimal("   "), Ok(0.0));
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
    }
}
