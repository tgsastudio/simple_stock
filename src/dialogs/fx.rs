use super::*;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FxPairCheckError {
    SameCurrency,
    Duplicate,
}

/// 驗證新增貨幣對是否合法（不同幣別且尚未重複加入）
fn validate_new_fx_pair(pair: &FxPair, existing_keys: &[String]) -> Result<(), FxPairCheckError> {
    if !pair.is_valid() {
        Err(FxPairCheckError::SameCurrency)
    } else if existing_keys.iter().any(|k| k == &pair.key()) {
        Err(FxPairCheckError::Duplicate)
    } else {
        Ok(())
    }
}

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
                match validate_new_fx_pair(&pair, &st.existing_keys) {
                    Err(FxPairCheckError::SameCurrency) => {
                        set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_same_currency());
                    }
                    Err(FxPairCheckError::Duplicate) => {
                        set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_duplicate());
                    }
                    Ok(()) => {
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
                }
            } else if id == ID_FX_ADD_OK || id == IDOK {
                let b_idx = combo_sel_index(hwnd, ID_FX_ADD_BASE).min(COMMON_CURRENCIES.len() - 1);
                let q_idx = combo_sel_index(hwnd, ID_FX_ADD_QUOTE).min(COMMON_CURRENCIES.len() - 1);
                let pair = FxPair::new(COMMON_CURRENCIES[b_idx], COMMON_CURRENCIES[q_idx]);
                match validate_new_fx_pair(&pair, &st.existing_keys) {
                    Err(FxPairCheckError::SameCurrency) => {
                        set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_same_currency());
                    }
                    Err(FxPairCheckError::Duplicate) => {
                        set_ctrl_text(hwnd, ID_FX_ADD_HINT, st.lang.fx_err_duplicate());
                    }
                    Ok(()) => {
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));
    let font_sm = font_regular_for_lang(lang, sc(dpi, 12));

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

/// 依原始字串與格式化後字串計算維持相同非逗號字元數的新游標位置
fn remap_caret_for_thousands(raw: &str, formatted: &str, sel_end: usize) -> usize {
    let non_comma_before = raw.chars().take(sel_end).filter(|&c| c != ',').count();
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
    new_pos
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

        let w = to_wide(&formatted);
        SetWindowTextW(ctrl, w.as_ptr());

        let new_pos = remap_caret_for_thousands(&raw, &formatted, sel_end as usize);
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
    let font = font_regular_for_lang(lang, sc(dpi, 14));
    let font_sm = font_regular_for_lang(lang, sc(dpi, 12));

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

        // 1e15 上限邊界測試
        assert_eq!(
            parse_amount_input("1000000000000000"),
            Some(1_000_000_000_000_000.0)
        );
        assert_eq!(parse_amount_input("1000000000000001"), None);

        // 千分位格式化游標保留測試
        // "1000" 在尾端(4) -> "1,000" 尾端(5)
        assert_eq!(remap_caret_for_thousands("1000", "1,000", 4), 5);
        // "1000" 在 '1' 後(1 -> 非逗號1字元) -> "1,000" 在 '1' 後 ',' 前(1)
        assert_eq!(remap_caret_for_thousands("1000", "1,000", 1), 1);
        // "1000" 在第 1 個 '0' 後(2 -> 非逗號2字元) -> "1,000" 在 "1,0" 後(3)
        assert_eq!(remap_caret_for_thousands("1000", "1,000", 2), 3);
        // "1,2345" 在 '5' 前(5 -> 非逗號4字元) -> "12,345" 在 '5' 前(5)
        assert_eq!(remap_caret_for_thousands("1,2345", "12,345", 5), 5);
        // "1000.25" 在小數點後(6 -> 5非逗號) -> "1,000.25"(7)
        assert_eq!(remap_caret_for_thousands("1000.25", "1,000.25", 6), 7);
    }

    #[test]
    fn test_validate_new_fx_pair() {
        let existing = vec!["USD/TWD".to_string(), "JPY/TWD".to_string()];
        assert_eq!(
            validate_new_fx_pair(&FxPair::new("USD", "USD"), &existing),
            Err(FxPairCheckError::SameCurrency)
        );
        assert_eq!(
            validate_new_fx_pair(&FxPair::new("usd", "twd"), &existing),
            Err(FxPairCheckError::Duplicate)
        );
        assert_eq!(
            validate_new_fx_pair(&FxPair::new("EUR", "TWD"), &existing),
            Ok(())
        );
    }
}
