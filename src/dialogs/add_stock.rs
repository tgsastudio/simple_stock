use super::validation::{
    PositionPairError, has_unsaved_add_position_input, parse_and_validate_position_pair,
};
use super::*;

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

const ADD_LIST_Y: i32 = 180;
const ADD_DEFAULT_LIST_H: i32 = 112;
const ADD_MIN_LIST_H: i32 = 24;
const ADD_BTN_GAP: i32 = 12;
const ADD_BTN_H: i32 = 27;
const ADD_BOT_MARGIN: i32 = 15;

fn compute_add_stock_layout(dpi: u32, work_area_h: i32) -> ClampedScrollDlgLayout {
    compute_clamped_scroll_layout(
        dpi,
        work_area_h,
        442,
        ADD_LIST_Y,
        ADD_DEFAULT_LIST_H,
        ADD_MIN_LIST_H,
        ADD_BTN_GAP,
        ADD_BTN_H,
        ADD_BOT_MARGIN,
    )
}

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
    in_child_modal: Cell<bool>,
    pending_verify_msg: Cell<bool>,
    pending_search_msg: Cell<bool>,
    done: AtomicBool,
    alive: Arc<AtomicBool>,
    save_fn: SaveItemFn<'a, StockItem>,
}

fn add_stock_has_unsaved_position(hwnd: HWND) -> bool {
    has_unsaved_add_position_input(
        &get_ctrl_text(hwnd, ID_ADD_SHARES),
        &get_ctrl_text(hwnd, ID_ADD_COST),
    )
}

/// 關閉「新增自選股」前檢查未儲存的持股輸入；使用者取消捨棄時留存視窗並恢復焦點
fn handle_add_stock_close_request(hwnd: HWND, st: &AddStockState<'_>) {
    let prev_focus = unsafe { GetFocus() };
    if add_stock_has_unsaved_position(hwnd) {
        st.in_child_modal.set(true);
        let confirmed = confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.add_title());
        st.in_child_modal.set(false);
        if !confirmed {
            unsafe {
                let sh = GetDlgItem(hwnd, ID_ADD_SHARES);
                let co = GetDlgItem(hwnd, ID_ADD_COST);
                let preferred = if prev_focus == co { co } else { sh };
                if IsWindowEnabled(preferred) != 0 {
                    SetFocus(preferred);
                } else {
                    SetFocus(GetDlgItem(hwnd, ID_ADD_CLOSE));
                }
                if st.pending_verify_msg.replace(false) {
                    PostMessageW(hwnd, WM_APP_DLG_ASYNC, 1, 0);
                }
                if st.pending_search_msg.replace(false) {
                    PostMessageW(hwnd, WM_APP_DLG_ASYNC, 0, 0);
                }
            }
            return;
        }
    }
    st.alive.store(false, Ordering::Release);
    *st.verify_rx.borrow_mut() = None;
    *st.search_rx.borrow_mut() = None;
    st.done.store(true, Ordering::Release);
}

fn read_add_position(hwnd: HWND, st: &AddStockState<'_>) -> Option<(f64, f64)> {
    let shares_raw = get_ctrl_text(hwnd, ID_ADD_SHARES);
    let cost_raw = get_ctrl_text(hwnd, ID_ADD_COST);
    match parse_and_validate_position_pair(&shares_raw, &cost_raw) {
        Ok(pair) => Some(pair),
        Err(err) => {
            let (msg, focus_id) = match err {
                PositionPairError::InvalidShares => (st.lang.invalid_number_msg(), ID_ADD_SHARES),
                PositionPairError::InvalidCost => (st.lang.invalid_number_msg(), ID_ADD_COST),
                PositionPairError::PartialPosition { zero_shares } => (
                    st.lang.invalid_partial_position_msg(),
                    if zero_shares {
                        ID_ADD_SHARES
                    } else {
                        ID_ADD_COST
                    },
                ),
            };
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
            unsafe {
                SetFocus(GetDlgItem(hwnd, focus_id));
            }
            None
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PushStockOutcome {
    Added,
    Duplicate,
    SaveFailed(Lang, String),
}

fn try_commit_stock<F>(
    existing_keys: &[String],
    added: &mut Vec<StockItem>,
    item: StockItem,
    mut save_fn: F,
) -> PushStockOutcome
where
    F: FnMut(&StockItem) -> Result<(), (Lang, String)>,
{
    let key = item.key();
    if existing_keys.iter().any(|k| k == &key) {
        return PushStockOutcome::Duplicate;
    }
    if let Err((lang, err)) = save_fn(&item) {
        return PushStockOutcome::SaveFailed(lang, err);
    }
    added.push(item);
    PushStockOutcome::Added
}

fn try_push_stock(hwnd: HWND, st: &AddStockState<'_>, item: StockItem) {
    let outcome = {
        let mut added = st.added.borrow_mut();
        try_commit_stock(&st.existing_keys, &mut added, item, |it| {
            let mut cb = st.save_fn.borrow_mut();
            cb(it)
        })
    };
    match outcome {
        PushStockOutcome::Duplicate => {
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
        }
        PushStockOutcome::SaveFailed(lang, err) => {
            st.status_is_error.set(false);
            set_ctrl_text(hwnd, ID_ADD_STATUS, st.lang.search_results_header());
            show_save_failed_alert(hwnd, st.dark, lang, &err);
        }
        PushStockOutcome::Added => {
            st.status_is_error.set(false);
            st.done.store(true, Ordering::Release);
        }
    }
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
                if st.in_child_modal.get() {
                    st.pending_verify_msg.set(true);
                    return 0;
                }
                let mut disconnected = false;
                let recv_verify = {
                    let mut rx_opt = st.verify_rx.borrow_mut();
                    if let Some(rx) = rx_opt.as_ref() {
                        match rx.try_recv() {
                            Ok(res) => {
                                *rx_opt = None;
                                Some(res)
                            }
                            Err(TryRecvError::Empty) => None,
                            Err(TryRecvError::Disconnected) => {
                                *rx_opt = None;
                                disconnected = true;
                                None
                            }
                        }
                    } else {
                        None
                    }
                };
                if disconnected {
                    set_ctrl_enabled(hwnd, ID_ADD_DIRECT, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SEARCH, true);
                    set_ctrl_enabled(hwnd, ID_ADD_LIST, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SYM, true);
                    set_ctrl_enabled(hwnd, ID_ADD_MARKET, true);
                    set_ctrl_enabled(hwnd, ID_ADD_SHARES, true);
                    set_ctrl_enabled(hwnd, ID_ADD_COST, true);
                    st.status_is_error.set(true);
                    set_ctrl_text(
                        hwnd,
                        ID_ADD_STATUS,
                        &QuoteError::new(QuoteErrorKind::NetworkConnect).summary(st.lang),
                    );
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                    }
                }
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
                            unsafe {
                                SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                            }
                        }
                    }
                }
                return 0;
            }
            if st.in_child_modal.get() {
                st.pending_search_msg.set(true);
                return 0;
            }
            let mut search_disconnected = false;
            let recv_res = {
                let mut rx_opt = st.search_rx.borrow_mut();
                if let Some(rx) = rx_opt.as_ref() {
                    match rx.try_recv() {
                        Ok(res) => {
                            *rx_opt = None;
                            Some(res)
                        }
                        Err(TryRecvError::Empty) => None,
                        Err(TryRecvError::Disconnected) => {
                            *rx_opt = None;
                            search_disconnected = true;
                            None
                        }
                    }
                } else {
                    None
                }
            };
            if search_disconnected {
                set_ctrl_enabled(hwnd, ID_ADD_SEARCH, true);
                set_ctrl_enabled(hwnd, ID_ADD_DIRECT, true);
                set_ctrl_enabled(hwnd, ID_ADD_LIST, true);
                st.status_is_error.set(true);
                set_ctrl_text(
                    hwnd,
                    ID_ADD_STATUS,
                    &QuoteError::new(QuoteErrorKind::SearchConnect).summary(st.lang),
                );
                unsafe {
                    SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                }
            }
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
                            font_regular_for_lang(st.lang, sc(st.dpi, 13))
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
                        unsafe {
                            SetFocus(if is_empty {
                                GetDlgItem(hwnd, ID_ADD_SYM)
                            } else {
                                lb
                            });
                        }
                    }
                    Err(qe) => {
                        st.status_is_error.set(true);
                        set_ctrl_text(hwnd, ID_ADD_STATUS, &qe.summary(st.lang));
                        unsafe {
                            SetFocus(GetDlgItem(hwnd, ID_ADD_SYM));
                        }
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
                handle_add_stock_close_request(hwnd, st);
            }
            0
        }
        WM_CLOSE => {
            handle_add_stock_close_request(hwnd, st);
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

    let (_, _, _, wa_h) = parent_work_area(parent);
    let layout = compute_add_stock_layout(dpi, wa_h);
    let (dlg_w, dlg_h) = (layout.outer_w, layout.outer_h);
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));
    let small_font = font_regular_for_lang(lang, sc(dpi, 12));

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
        SS_NOPREFIX | SS_CENTERIMAGE,
        18,
        109,
        90,
        25,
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
        SS_NOPREFIX | SS_CENTERIMAGE,
        230,
        109,
        82,
        25,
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
        ADD_LIST_Y,
        406,
        layout.scroll_h_l,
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
        layout.btn_y_l,
        118,
        ADD_BTN_H,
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
        layout.btn_y_l,
        84,
        ADD_BTN_H,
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
        in_child_modal: Cell::new(false),
        pending_verify_msg: Cell::new(false),
        pending_search_msg: Cell::new(false),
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
    }

    run_modal_loop(parent, dlg, ed_sym, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
        DeleteObject(small_font as _);
    }
    state.added.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_stock_layout_fits_compact_and_high_dpi_work_areas() {
        for &(dpi, wa_h) in &[
            (96, 720),
            (144, 720),
            (192, 720),
            (192, 984),
            (240, 984),
            (288, 984),
            (288, 1340),
        ] {
            let l = compute_add_stock_layout(dpi, wa_h);
            assert!(
                l.outer_h <= wa_h - sc(dpi, 16),
                "dpi={dpi} wa_h={wa_h}: outer_h ({}) > safe ({})",
                l.outer_h,
                wa_h - sc(dpi, 16)
            );
            assert!(l.scroll_h_l >= ADD_MIN_LIST_H);
            assert!(ADD_LIST_Y + l.scroll_h_l < l.btn_y_l);
            assert!(l.btn_y_l + ADD_BTN_H < l.client_h_l);
        }
    }

    #[test]
    fn try_commit_stock_rolls_back_on_save_error_and_rejects_duplicates() {
        let item = StockItem {
            symbol: "2330".into(),
            name: "TSMC".into(),
            market: Market::Tw,
            shares: 100.0,
            avg_cost: 900.0,
        };
        let existing = vec!["Tw:2317".to_string()];

        // 1) save_fn 回傳 Err 時，不可將股票加入 added，且須回傳 SaveFailed
        let mut added = Vec::new();
        let res = try_commit_stock(&existing, &mut added, item.clone(), |_| {
            Err((Lang::ZhTw, "disk full".to_string()))
        });
        assert_eq!(
            res,
            PushStockOutcome::SaveFailed(Lang::ZhTw, "disk full".to_string())
        );
        assert!(added.is_empty());

        // 2) 重複項目不可呼叫 save_fn 亦不可加入 added
        let mut save_called = false;
        let dup_existing = vec!["Tw:2330".to_string()];
        let res_dup = try_commit_stock(&dup_existing, &mut added, item.clone(), |_| {
            save_called = true;
            Ok(())
        });
        assert_eq!(res_dup, PushStockOutcome::Duplicate);
        assert!(!save_called);
        assert!(added.is_empty());

        // 3) save_fn 回傳 Ok 時，才將股票加入 added
        let res_ok = try_commit_stock(&existing, &mut added, item.clone(), |_| Ok(()));
        assert_eq!(res_ok, PushStockOutcome::Added);
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].key(), "Tw:2330");
    }
}
