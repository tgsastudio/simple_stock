use super::validation::{
    PositionPairError, is_position_edit_dirty, parse_and_validate_position_pair,
};
use super::*;

// ============================================================================
// 1. 編輯持股對話框（持有數量 / 持有成本 / 即時預覽）
// ============================================================================

const ID_EP_SHARES: i32 = 101;
const ID_EP_COST: i32 = 102;
const ID_EP_PREVIEW: i32 = 103;
const ID_EP_SAVE: i32 = 104;
const ID_EP_CLEAR: i32 = 105;
const ID_EP_CANCEL: i32 = 106;

/// 判斷點擊「清除持股」前是否需要彈出確認框（已有持股或使用者已修改輸入欄時皆須確認）
fn should_confirm_clear_position(
    has_position: bool,
    shares_cur: &str,
    cost_cur: &str,
    shares_init: &str,
    cost_init: &str,
) -> bool {
    has_position || is_position_edit_dirty(shares_cur, cost_cur, shares_init, cost_init)
}

/// 依持股輸入驗證錯誤決定對應警示文字與應聚焦的控制項 ID
fn resolve_position_error_ui(err: PositionPairError, lang: Lang) -> (&'static str, i32) {
    match err {
        PositionPairError::InvalidShares => (lang.invalid_number_msg(), ID_EP_SHARES),
        PositionPairError::InvalidCost => (lang.invalid_number_msg(), ID_EP_COST),
        PositionPairError::PartialPosition { zero_shares } => (
            lang.invalid_partial_position_msg(),
            if zero_shares {
                ID_EP_SHARES
            } else {
                ID_EP_COST
            },
        ),
    }
}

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
        is_position_edit_dirty(
            &get_ctrl_text(hwnd, ID_EP_SHARES),
            &get_ctrl_text(hwnd, ID_EP_COST),
            &self.shares_init,
            &self.cost_init,
        )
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
                let shares_raw = get_ctrl_text(hwnd, ID_EP_SHARES);
                let cost_raw = get_ctrl_text(hwnd, ID_EP_COST);
                let (shares, cost) = match parse_and_validate_position_pair(&shares_raw, &cost_raw)
                {
                    Ok(pair) => pair,
                    Err(err) => {
                        let (msg, focus_id) = resolve_position_error_ui(err, st.lang);
                        show_themed_message(
                            hwnd,
                            st.lang.edit_pos_title(),
                            msg,
                            MsgKind::Warn,
                            st.dark,
                            st.lang,
                        );
                        unsafe {
                            SetFocus(GetDlgItem(hwnd, focus_id));
                        }
                        return 0;
                    }
                };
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
                if should_confirm_clear_position(
                    st.item.has_position(),
                    &get_ctrl_text(hwnd, ID_EP_SHARES),
                    &get_ctrl_text(hwnd, ID_EP_COST),
                    &st.shares_init,
                    &st.cost_init,
                ) && show_themed_message(
                    hwnd,
                    st.lang.edit_pos_title(),
                    st.lang.confirm_clear_pos_msg(),
                    MsgKind::Confirm,
                    st.dark,
                    st.lang,
                ) != MsgResult::Yes
                {
                    unsafe {
                        SetFocus(GetDlgItem(hwnd, ID_EP_SHARES));
                    }
                    return 0;
                }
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
                // 使用者選擇繼續編輯：保留對話框並將焦點移回持股數量欄
                unsafe {
                    SetFocus(GetDlgItem(hwnd, ID_EP_SHARES));
                }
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
                let sign = crate::win32_util::price_change_sign(pnl);
                let pct_str = crate::win32_util::format_percent(
                    pct,
                    crate::win32_util::norm_zero_pct(pct) > 0.0,
                );
                let pnl_part = format!(
                    "{}: {sign}{} ({pct_str})",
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
                                "{}: {sign}{} ({pct_str})",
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

/// 格式化持有平均成本輸入初始字串：超過 2 位小數時保留最多 6 位小數並去除尾端多餘 `0`，否則維持 2 位小數
fn format_avg_cost_input(cost: f64) -> String {
    if !cost.is_finite() {
        return "0.00".to_string();
    }
    if (cost * 100.0 - (cost * 100.0).round()).abs() > 1e-6 {
        let s = format!("{cost:.6}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() || trimmed == "-0" {
            "0.00".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        format!("{cost:.2}")
    }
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));
    let (shares_init, cost_init) = if item.has_position() {
        (
            format_shares(item.shares).replace(',', ""),
            format_avg_cost_input(item.avg_cost),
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
        SS_NOPREFIX | SS_CENTERIMAGE,
        18,
        17,
        92,
        24,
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
        SS_NOPREFIX | SS_CENTERIMAGE,
        18,
        51,
        92,
        24,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_avg_cost_input_preserves_high_precision_when_needed() {
        assert_eq!(format_avg_cost_input(100.0), "100.00");
        assert_eq!(format_avg_cost_input(12.5), "12.50");
        assert_eq!(format_avg_cost_input(12.34), "12.34");
        assert_eq!(format_avg_cost_input(0.0), "0.00");
        assert_eq!(format_avg_cost_input(0.1234), "0.1234");
        assert_eq!(format_avg_cost_input(0.000123), "0.000123");
        assert_eq!(format_avg_cost_input(123.456789), "123.456789");
        assert_eq!(format_avg_cost_input(12.345000), "12.345");
        assert_eq!(format_avg_cost_input(f64::NAN), "0.00");
    }

    #[test]
    fn clear_position_and_error_focus_guards() {
        // 無持股且未修改輸入 -> 不必再彈確認框
        assert!(!should_confirm_clear_position(false, "0", "0", "0", "0"));
        assert!(!should_confirm_clear_position(
            false, " 0 ", " 0 ", "0", "0"
        ));

        // 原本有持股 -> 即使未修改輸入也必須確認
        assert!(should_confirm_clear_position(
            true, "100", "50.00", "100", "50.00"
        ));

        // 原本無持股但使用者剛輸入數值 -> 有未儲存內容也必須確認
        assert!(should_confirm_clear_position(false, "10", "0", "0", "0"));
        assert!(should_confirm_clear_position(false, "0", "50.5", "0", "0"));

        // 錯誤焦點引導對應正確控制項 ID
        assert_eq!(
            resolve_position_error_ui(PositionPairError::InvalidShares, Lang::ZhTw).1,
            ID_EP_SHARES
        );
        assert_eq!(
            resolve_position_error_ui(PositionPairError::InvalidCost, Lang::En).1,
            ID_EP_COST
        );
        assert_eq!(
            resolve_position_error_ui(
                PositionPairError::PartialPosition { zero_shares: true },
                Lang::Ja
            )
            .1,
            ID_EP_SHARES
        );
        assert_eq!(
            resolve_position_error_ui(
                PositionPairError::PartialPosition { zero_shares: false },
                Lang::ZhCn
            )
            .1,
            ID_EP_COST
        );
    }
}
