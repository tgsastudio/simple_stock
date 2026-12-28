use super::*;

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
const ID_SET_LIGHT: i32 = 330;

const OPACITY_STEPS: [f32; 8] = [1.0, 0.92, 0.85, 0.75, 0.65, 0.50, 0.35, 0.25];

const ABOUT_VER_DIV_Y: i32 = 105;
const ABOUT_MID_DIV_Y: i32 = 174;
const ABOUT_AUTHOR_LBL_Y: i32 = 182;
const ABOUT_AUTHOR_EDIT_Y: i32 = 204;
const ABOUT_AUTHOR_EDIT_W: i32 = 408;
const ABOUT_AUTHOR_MIN_IDEAL_H: i32 = 56;
const ABOUT_FAQ_EDIT_H: i32 = 84;
const ABOUT_MIN_AUTHOR_H: i32 = 20;
const ABOUT_MIN_FAQ_H: i32 = 24;
const ABOUT_LBL_H: i32 = 20;
const ABOUT_LBL_GAP: i32 = 2;
const ABOUT_SEC_GAP: i32 = 8;
const ABOUT_BOT_DIV_GAP: i32 = 8;
const ABOUT_BTN_GAP: i32 = 10;
const ABOUT_BTN_H: i32 = 26;
const ABOUT_BOT_MARGIN: i32 = 14;
const ABOUT_AUTHOR_EDIT_STYLE: u32 =
    WS_BORDER | ES_MULTILINE_STYLE | ES_AUTOVSCROLL | ES_READONLY_STYLE | WS_TABSTOP;
const ABOUT_FAQ_EDIT_STYLE: u32 =
    WS_BORDER | WS_VSCROLL | ES_MULTILINE_STYLE | ES_READONLY_STYLE | WS_TABSTOP;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AboutTabLayout {
    outer_w: i32,
    outer_h: i32,
    client_h_l: i32,
    author_y_l: i32,
    author_h_l: i32,
    author_needs_scroll: bool,
    faq_lbl_y_l: i32,
    faq_y_l: i32,
    faq_h_l: i32,
    bot_div_y_l: i32,
    btn_y_l: i32,
}

/// 依語系與 DPI 以 Win32 GDI 動態量測「作者的話」完整顯示且無垂直卷軸所需的邏輯高度
pub(super) fn measure_about_author_height_l(lang: Lang, dpi: u32) -> i32 {
    let scale = dpi as f32 / 96.0;
    let pad_x = sc(dpi, 8);
    let text_w = (sc(dpi, ABOUT_AUTHOR_EDIT_W) - pad_x * 2 - 4).max(sc(dpi, 120));
    let text_h_px = unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        if dc.is_null() {
            return ABOUT_AUTHOR_MIN_IDEAL_H;
        }
        let f = font_regular_for_lang(lang, sc(dpi, 12));
        let old = SelectObject(dc, f as _);
        let w = to_wide(lang.about_author_body());
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: text_w,
            bottom: 0,
        };
        DrawTextW(
            dc,
            w.as_ptr(),
            -1,
            &mut rc,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(f as _);
        DeleteDC(dc);
        rc.bottom.max(0)
    };
    // 加上上下 5l 內距 + 邊框與行尾微幅餘裕（共 16l），確保 EDIT 無需捲動即可完整呈現
    let text_h_l = (text_h_px as f32 / scale).ceil() as i32;
    (text_h_l + 16).max(ABOUT_AUTHOR_MIN_IDEAL_H)
}

/// 依 DPI、螢幕工作區高度與「作者的話」理想高度計算「關於」分頁配置：
/// 若預設外框超過 `wa_h - sc(dpi, 16)`，優先壓縮本即可捲動的「常見問題」高度，
/// 仍不足時再壓縮「作者的話」並自動啟用垂直卷軸，確保底部操作按鈕完整落在工作區內。
fn compute_about_tab_layout(dpi: u32, work_area_h: i32, ideal_author_h_l: i32) -> AboutTabLayout {
    let ideal_author_h_l = ideal_author_h_l.max(ABOUT_MIN_AUTHOR_H);
    let default_client_h_l = ABOUT_AUTHOR_EDIT_Y
        + ideal_author_h_l
        + ABOUT_SEC_GAP
        + ABOUT_LBL_H
        + ABOUT_LBL_GAP
        + ABOUT_FAQ_EDIT_H
        + ABOUT_BOT_DIV_GAP
        + ABOUT_BTN_GAP
        + ABOUT_BTN_H
        + ABOUT_BOT_MARGIN;
    let (outer_w, default_outer_h) = dlg_outer_size(dpi, 444, default_client_h_l);
    let max_outer_h = work_area_h - sc(dpi, 16);
    let excess_px = (default_outer_h - max_outer_h).max(0);

    let avail_faq = ABOUT_FAQ_EDIT_H - ABOUT_MIN_FAQ_H;
    let avail_author = ideal_author_h_l - ABOUT_MIN_AUTHOR_H;
    let total_avail = avail_faq + avail_author;

    let shrink_l = if excess_px > 0 && total_avail > 0 {
        let scale = dpi as f32 / 96.0;
        ((excess_px as f32 / scale).ceil() as i32).clamp(0, total_avail)
    } else {
        0
    };

    // 優先壓縮「常見問題」（原本即可捲動），維持「作者的話」完整無卷軸；超矮螢幕才壓縮「作者的話」
    let shrink_faq = shrink_l.min(avail_faq);
    let shrink_author = (shrink_l - shrink_faq).min(avail_author);

    let author_h_l = ideal_author_h_l - shrink_author;
    let faq_h_l = ABOUT_FAQ_EDIT_H - shrink_faq;
    let faq_lbl_y_l = ABOUT_AUTHOR_EDIT_Y + author_h_l + ABOUT_SEC_GAP;
    let faq_y_l = faq_lbl_y_l + ABOUT_LBL_H + ABOUT_LBL_GAP;
    let bot_div_y_l = faq_y_l + faq_h_l + ABOUT_BOT_DIV_GAP;
    let btn_y_l = bot_div_y_l + ABOUT_BTN_GAP;
    let client_h_l = btn_y_l + ABOUT_BTN_H + ABOUT_BOT_MARGIN;
    let (_, outer_h) = dlg_outer_size(dpi, 444, client_h_l);

    AboutTabLayout {
        outer_w,
        outer_h,
        client_h_l,
        author_y_l: ABOUT_AUTHOR_EDIT_Y,
        author_h_l,
        author_needs_scroll: author_h_l < ideal_author_h_l,
        faq_lbl_y_l,
        faq_y_l,
        faq_h_l,
        bot_div_y_l,
        btn_y_l,
    }
}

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
    bot_div_y: Cell<i32>,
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
    let btn_w = sc(st.dpi, 84);
    let btn_h = sc(st.dpi, 26);
    unsafe {
        let (wa_x, wa_y, wa_w, wa_h) = monitor_work_area(dlg);
        let (target_h, btn_y) = if tab == 3 {
            let ideal_author_h_l = measure_about_author_height_l(st.lang, st.dpi);
            let layout = compute_about_tab_layout(st.dpi, wa_h, ideal_author_h_l);
            st.bot_div_y.set(sc(st.dpi, layout.bot_div_y_l));
            let author_edit = GetDlgItem(dlg, ID_SET_ABOUT_AUTHOR);
            if !author_edit.is_null() {
                SetWindowPos(
                    author_edit,
                    ptr::null_mut(),
                    sc(st.dpi, 18),
                    sc(st.dpi, layout.author_y_l),
                    sc(st.dpi, ABOUT_AUTHOR_EDIT_W),
                    sc(st.dpi, layout.author_h_l),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                ShowScrollBar(
                    author_edit,
                    SB_VERT,
                    if layout.author_needs_scroll { 1 } else { 0 },
                );
                apply_multiline_edit_padding(author_edit, st.dpi);
            }
            let faq_lbl = GetDlgItem(dlg, ID_SET_ABOUT_FAQ_LBL);
            if !faq_lbl.is_null() {
                SetWindowPos(
                    faq_lbl,
                    ptr::null_mut(),
                    sc(st.dpi, 18),
                    sc(st.dpi, layout.faq_lbl_y_l),
                    sc(st.dpi, ABOUT_AUTHOR_EDIT_W),
                    sc(st.dpi, ABOUT_LBL_H),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let faq_edit = GetDlgItem(dlg, ID_SET_ABOUT_FAQ);
            if !faq_edit.is_null() {
                SetWindowPos(
                    faq_edit,
                    ptr::null_mut(),
                    sc(st.dpi, 18),
                    sc(st.dpi, layout.faq_y_l),
                    sc(st.dpi, ABOUT_AUTHOR_EDIT_W),
                    sc(st.dpi, layout.faq_h_l),
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                apply_multiline_edit_padding(faq_edit, st.dpi);
            }
            (layout.outer_h, sc(st.dpi, layout.btn_y_l))
        } else {
            st.bot_div_y.set(sc(st.dpi, 204));
            (dlg_outer_size(st.dpi, 444, 260).1, sc(st.dpi, 216))
        };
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
                LIGHT_SURFACE.bg
            } else if is_active {
                LIGHT_SURFACE.card_bg
            } else if is_pressed {
                LIGHT_SURFACE.dlg_btn_hover
            } else if is_hovered {
                LIGHT_SURFACE.dlg_btn_idle
            } else {
                LIGHT_SURFACE.bg
            },
            if is_disabled {
                LIGHT_SURFACE.dlg_btn_disabled_txt
            } else if is_active {
                rgb(22, 92, 192)
            } else if is_hovered {
                rgb(48, 66, 98)
            } else {
                LIGHT_SURFACE.text_muted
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
            (
                LIGHT_SURFACE.dlg_btn_disabled_bg,
                LIGHT_SURFACE.dlg_btn_disabled_border,
                LIGHT_SURFACE.dlg_btn_disabled_txt,
            )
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
                rgb(204, 228, 212)
            } else if is_hovered {
                rgb(214, 236, 221)
            } else {
                rgb(228, 242, 232)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LossAlertParseError {
    InvalidNumber,
    OutOfRange,
}

fn format_loss_alert_input(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        return "0".to_string();
    }
    let rounded = v.round();
    if (v - rounded).abs() < 1e-6 {
        format!("{}", rounded as i64)
    } else {
        let s = format!("{v:.6}");
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() || trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

fn parse_loss_alert_pct_detail(raw: &str) -> Result<f64, LossAlertParseError> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_suffix('%').unwrap_or(trimmed).trim();
    match parse_optional_nonneg_decimal(trimmed) {
        Ok(v) if v <= 100.0 => Ok(v),
        Ok(_) => Err(LossAlertParseError::OutOfRange),
        Err(()) => Err(LossAlertParseError::InvalidNumber),
    }
}

/// 解析虧損警示百分比（`0..=100`，支援尾隨 `%`，拒絕空白／負數／超過 100／非數字）
fn parse_loss_alert_pct(raw: &str) -> Result<f64, ()> {
    parse_loss_alert_pct_detail(raw).map_err(|_| ())
}

#[derive(Debug, Clone, Copy)]
struct SettingsFormSnapshot<'a> {
    lang_idx: usize,
    color_idx: usize,
    opacity_idx: usize,
    refresh_idx: usize,
    smart_market_hours: bool,
    pause_when_minimized: bool,
    include_us_extended: bool,
    dark_mode: bool,
    always_on_top: bool,
    autostart_checked: bool,
    loss_alert_raw: &'a str,
}

/// 依初始設定與表單快照純邏輯判定設定是否有未儲存變更
fn is_settings_form_dirty(
    init: &AppConfig,
    autostart_supported: bool,
    initial_autostart: bool,
    form: &SettingsFormSnapshot<'_>,
) -> bool {
    let init_lang_idx = match init.language {
        LanguageSetting::Auto => 0,
        LanguageSetting::ZhTw => 1,
        LanguageSetting::ZhCn => 2,
        LanguageSetting::En => 3,
        LanguageSetting::Ja => 4,
    };
    if form.lang_idx != init_lang_idx {
        return true;
    }
    let init_color_idx = match init.color_scheme {
        ColorScheme::TwRedUp => 0,
        ColorScheme::UsGreenUp => 1,
        ColorScheme::AutoByMarket => 2,
    };
    if form.color_idx != init_color_idx {
        return true;
    }
    let mut init_op_idx = 0usize;
    let mut best = f32::MAX;
    for (i, &val) in OPACITY_STEPS.iter().enumerate() {
        let d = (val - init.opacity).abs();
        if d < best {
            best = d;
            init_op_idx = i;
        }
    }
    if form.opacity_idx != init_op_idx {
        return true;
    }
    let modes = RefreshMode::all();
    let init_ref_idx = modes
        .iter()
        .position(|m| *m == init.refresh_mode)
        .unwrap_or(1);
    if form.refresh_idx != init_ref_idx {
        return true;
    }
    if form.smart_market_hours != init.smart_market_hours
        || form.pause_when_minimized != init.pause_when_minimized
        || form.include_us_extended != init.include_us_extended
        || form.dark_mode != init.dark_mode
        || form.always_on_top != init.always_on_top
    {
        return true;
    }
    if autostart_supported && form.autostart_checked != initial_autostart {
        return true;
    }
    match parse_loss_alert_pct(form.loss_alert_raw) {
        Ok(v) => (v - init.loss_alert_pct).abs() > 1e-6,
        Err(()) => true,
    }
}

/// 判斷設定對話框目前控制項是否與初始快照不同（有未儲存的變更）
fn settings_is_dirty(hwnd: HWND, st: &SettingsState<'_>) -> bool {
    let lang_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_LANG), CB_GETCURSEL, 0, 0) } as usize;
    let color_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_COLOR), CB_GETCURSEL, 0, 0) } as usize;
    let opacity_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_OPACITY), CB_GETCURSEL, 0, 0) } as usize;
    let refresh_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_REFRESH), CB_GETCURSEL, 0, 0) } as usize;
    let loss_raw = get_ctrl_text(hwnd, ID_SET_LOSS_ALERT);
    let form = SettingsFormSnapshot {
        lang_idx,
        color_idx,
        opacity_idx,
        refresh_idx,
        smart_market_hours: is_checked(hwnd, ID_SET_SMART_HRS),
        pause_when_minimized: is_checked(hwnd, ID_SET_PAUSE_MIN),
        include_us_extended: is_checked(hwnd, ID_SET_US_EXT),
        dark_mode: is_checked(hwnd, ID_SET_DARK),
        always_on_top: is_checked(hwnd, ID_SET_TOP),
        autostart_checked: is_checked(hwnd, ID_SET_AUTOSTART),
        loss_alert_raw: &loss_raw,
    };
    is_settings_form_dirty(
        &st.init,
        st.autostart_supported,
        st.initial_autostart,
        &form,
    )
}

/// 背景檢查更新結束並重新啟用「檢查更新」按鈕後，若設定對話框仍為前景視窗且焦點因停用而遺失，將焦點還原至該按鈕
fn restore_check_update_focus(hwnd: HWND) {
    unsafe {
        let btn = GetDlgItem(hwnd, ID_SET_CHECK_UPD);
        if btn.is_null() || IsWindowEnabled(btn) == 0 || IsWindowVisible(btn) == 0 {
            return;
        }
        let cur_focus = GetFocus();
        if GetForegroundWindow() == hwnd && (cur_focus.is_null() || cur_focus == hwnd) {
            SetFocus(btn);
        }
    }
}

fn handle_settings_erase_bkgnd(hwnd: HWND, hdc: HDC, st: &SettingsState<'_>) {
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
            for div_y_l in [ABOUT_VER_DIV_Y, ABOUT_MID_DIV_Y] {
                let div_r = RECT {
                    left: sc(st.dpi, 18),
                    top: sc(st.dpi, div_y_l),
                    right: rc.right - sc(st.dpi, 18),
                    bottom: sc(st.dpi, div_y_l) + div_h,
                };
                FillRect(hdc, &div_r, div_brush);
            }
        }
        let bot_y = st.bot_div_y.get();
        let bot_div = RECT {
            left: sc(st.dpi, 16),
            top: bot_y,
            right: rc.right - sc(st.dpi, 16),
            bottom: bot_y + div_h,
        };
        FillRect(hdc, &bot_div, div_brush);
        DeleteObject(div_brush as _);
    }
}

fn handle_settings_ctlcolor_static(
    st: &SettingsState<'_>,
    hdc: HDC,
    ctrl_hwnd: HWND,
) -> Option<LRESULT> {
    let ctrl_id = unsafe { GetDlgCtrlID(ctrl_hwnd) };
    if ctrl_id == ID_SET_ABOUT_AUTHOR || ctrl_id == ID_SET_ABOUT_FAQ {
        unsafe {
            SetTextColor(hdc, st.theme.text_col);
            SetBkColor(hdc, st.theme.edit_bg);
            SetBkMode(hdc, OPAQUE as i32);
        }
        return Some(st.theme.edit_brush as LRESULT);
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
        return Some(st.theme.bg_brush as LRESULT);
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
        return Some(st.theme.bg_brush as LRESULT);
    }
    None
}

fn handle_settings_async_update(hwnd: HWND, st: &SettingsState<'_>) {
    let mut upd_disconnected = false;
    let recv_res = {
        let mut rx_opt = st.update_rx.borrow_mut();
        if let Some(rx) = rx_opt.as_ref() {
            match rx.try_recv() {
                Ok(res) => {
                    *rx_opt = None;
                    Some(res)
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    *rx_opt = None;
                    upd_disconnected = true;
                    None
                }
            }
        } else {
            None
        }
    };
    if upd_disconnected {
        set_ctrl_enabled(hwnd, ID_SET_CHECK_UPD, true);
        set_ctrl_text(
            hwnd,
            ID_SET_UPD_STATUS,
            &st.lang
                .update_failed(&UpdateError::Network.summary(st.lang)),
        );
        restore_check_update_focus(hwnd);
    }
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
        restore_check_update_focus(hwnd);
    }
}

fn handle_settings_check_update(hwnd: HWND, st: &SettingsState<'_>) {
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
}

fn handle_settings_save(hwnd: HWND, st: &SettingsState<'_>) {
    let modes = RefreshMode::all();
    let r_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_REFRESH), CB_GETCURSEL, 0, 0) } as usize;
    let smart_market_hours = is_checked(hwnd, ID_SET_SMART_HRS);
    let pause_when_minimized = is_checked(hwnd, ID_SET_PAUSE_MIN);
    let include_us_extended = is_checked(hwnd, ID_SET_US_EXT);

    let l_idx = unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_LANG), CB_GETCURSEL, 0, 0) };
    let language = match l_idx {
        1 => LanguageSetting::ZhTw,
        2 => LanguageSetting::ZhCn,
        3 => LanguageSetting::En,
        4 => LanguageSetting::Ja,
        _ => LanguageSetting::Auto,
    };

    let c_idx = unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_COLOR), CB_GETCURSEL, 0, 0) };
    let color_scheme = match c_idx {
        1 => ColorScheme::UsGreenUp,
        2 => ColorScheme::AutoByMarket,
        _ => ColorScheme::TwRedUp,
    };

    let o_idx =
        unsafe { SendMessageW(GetDlgItem(hwnd, ID_SET_OPACITY), CB_GETCURSEL, 0, 0) } as usize;

    let dark_mode = is_checked(hwnd, ID_SET_DARK);
    let always_on_top = is_checked(hwnd, ID_SET_TOP);
    let loss_raw = get_ctrl_text(hwnd, ID_SET_LOSS_ALERT);
    let loss_val = match parse_loss_alert_pct_detail(&loss_raw) {
        Ok(v) => v,
        Err(err) => {
            let msg = match err {
                LossAlertParseError::OutOfRange => st.lang.invalid_percent_msg(),
                LossAlertParseError::InvalidNumber => st.lang.invalid_number_msg(),
            };
            switch_settings_tab(hwnd, st, 1);
            show_themed_message(
                hwnd,
                st.lang.settings_title(),
                msg,
                MsgKind::Warn,
                st.dark,
                st.lang,
            );
            unsafe {
                SetFocus(GetDlgItem(hwnd, ID_SET_LOSS_ALERT));
            }
            return;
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

    // 啟用時一律重寫（修正失效路徑）；停用時僅在原本已啟用才移除。
    // 先處理登錄檔再寫入設定檔，避免登錄檔失敗時設定檔與 st.saved 已提前提交。
    let mut autostart_changed = false;
    if st.autostart_supported {
        let new_autostart = is_checked(hwnd, ID_SET_AUTOSTART);
        if new_autostart || st.initial_autostart != new_autostart {
            if !set_windows_autostart(new_autostart) {
                show_themed_message(
                    hwnd,
                    st.lang.settings_title(),
                    st.lang.autostart_failed(),
                    MsgKind::Warn,
                    st.dark,
                    st.lang,
                );
                return;
            }
            autostart_changed = new_autostart != st.initial_autostart;
        }
    }

    let save_res = {
        let mut cb = st.save_fn.borrow_mut();
        cb(&new_cfg)
    };
    if let Err((lang, err)) = save_res {
        if autostart_changed {
            let _ = set_windows_autostart(st.initial_autostart);
        }
        show_save_failed_alert(hwnd, st.dark, lang, &err);
        return;
    }
    *st.cfg.borrow_mut() = new_cfg;
    st.saved.set(true);

    st.done.store(true, Ordering::Release);
}

fn try_cancel_settings_dialog(hwnd: HWND, st: &SettingsState<'_>) {
    // 關閉前若有未儲存的變更，先確認是否捨棄
    if !st.saved.get()
        && settings_is_dirty(hwnd, st)
        && !confirm_discard_changes(hwnd, st.lang, st.dark, st.lang.unsaved_changes_title())
    {
        return;
    }
    st.done.store(true, Ordering::Release);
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
        handle_settings_erase_bkgnd(hwnd, wparam as HDC, st);
        return 1;
    }

    let ctl_static_res = if msg == WM_CTLCOLORSTATIC && lparam != 0 {
        handle_settings_ctlcolor_static(st, wparam as HDC, lparam as HWND)
    } else {
        None
    };
    if let Some(res) = ctl_static_res {
        return res;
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
            handle_settings_async_update(hwnd, st);
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if (ID_SET_TAB_GENERAL..=ID_SET_TAB_ABOUT).contains(&id) {
                switch_settings_tab(hwnd, st, (id - ID_SET_TAB_GENERAL) as usize);
            } else if id == ID_SET_CHECK_UPD {
                handle_settings_check_update(hwnd, st);
            } else if id == ID_SET_DOWNLOAD {
                let url_opt = st.download_url.borrow().clone();
                if let Some(url) = url_opt {
                    open_url_in_browser(&url);
                }
            } else if id == ID_SET_WEBSITE || id == ID_SET_REPORT_ISSUE {
                // 兩者皆刻意導向 GitHub Wiki
                open_url_in_browser(GITHUB_WIKI_URL);
            } else if id == ID_SET_SAVE || id == IDOK {
                handle_settings_save(hwnd, st);
            } else if id == ID_SET_CANCEL || id == IDCANCEL {
                try_cancel_settings_dialog(hwnd, st);
            }
            0
        }
        WM_CLOSE => {
            try_cancel_settings_dialog(hwnd, st);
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

fn build_settings_tab_general(
    dlg: HWND,
    dpi: u32,
    dark: bool,
    lang: Lang,
    cfg: &AppConfig,
    font: HFONT,
) -> (Vec<HWND>, HWND, bool, bool) {
    let mut ctrls = Vec::new();
    ctrls.push(create_ctrl(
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
    ctrls.push(cb_lang);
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

    ctrls.push(create_ctrl(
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
    ctrls.push(chk_autostart);
    set_checked(dlg, ID_SET_AUTOSTART, initial_autostart);
    if !autostart_supported {
        unsafe {
            EnableWindow(chk_autostart, 0);
        }
    }
    (ctrls, cb_lang, autostart_supported, initial_autostart)
}

fn build_settings_tab_appearance(
    dlg: HWND,
    dpi: u32,
    dark: bool,
    lang: Lang,
    cfg: &AppConfig,
    font: HFONT,
    small_font: HFONT,
) -> Vec<HWND> {
    let mut ctrls = Vec::new();
    ctrls.push(create_ctrl(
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
    ctrls.push(cb_col);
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

    ctrls.push(create_ctrl(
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
    ctrls.push(cb_op);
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

    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_loss_alert(),
        SS_NOPREFIX | SS_CENTERIMAGE,
        18,
        130,
        150,
        24,
        0,
        font,
    ));
    let loss_init = format_loss_alert_input(cfg.loss_alert_pct);
    ctrls.push(create_ctrl(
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
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.loss_alert_hint(),
        SS_NOPREFIX | SS_CENTERIMAGE,
        252,
        130,
        110,
        24,
        0,
        small_font,
    ));

    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.label_theme_color(),
        SS_NOPREFIX | SS_CENTERIMAGE,
        18,
        164,
        150,
        24,
        0,
        font,
    ));
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.theme_dark(),
        BS_AUTORADIOBUTTON as u32 | WS_GROUP | WS_TABSTOP,
        178,
        164,
        110,
        24,
        ID_SET_DARK,
        font,
    ));
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.theme_light(),
        BS_AUTORADIOBUTTON as u32,
        294,
        164,
        110,
        24,
        ID_SET_LIGHT,
        font,
    ));
    set_checked(dlg, ID_SET_DARK, cfg.dark_mode);
    set_checked(dlg, ID_SET_LIGHT, !cfg.dark_mode);
    ctrls
}

fn build_settings_tab_refresh(
    dlg: HWND,
    dpi: u32,
    dark: bool,
    lang: Lang,
    cfg: &AppConfig,
    font: HFONT,
) -> Vec<HWND> {
    let mut ctrls = Vec::new();
    ctrls.push(create_ctrl(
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
    ctrls.push(cb_ref);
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

    ctrls.push(create_ctrl(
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

    ctrls.push(create_ctrl(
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

    ctrls.push(create_ctrl(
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
    ctrls
}

#[allow(clippy::too_many_arguments)]
fn build_settings_tab_about(
    dlg: HWND,
    dpi: u32,
    dark: bool,
    lang: Lang,
    is_store: bool,
    font: HFONT,
    font_semi: HFONT,
    small_font: HFONT,
) -> Vec<HWND> {
    let mut ctrls = Vec::new();
    let is_dev = option_env!("STOCK_TW_IS_DEV") == Some("1");
    let ver_str = lang.about_version_label(env!("CARGO_PKG_VERSION"), is_store, is_dev);
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &ver_str,
        SS_NOPREFIX,
        18,
        55,
        208,
        22,
        0,
        font_semi,
    ));
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_check_update(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        230,
        52,
        104,
        26,
        ID_SET_CHECK_UPD,
        font,
    ));
    if is_store {
        ctrls.push(create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            lang.btn_go_website(),
            BS_OWNERDRAW as u32 | WS_TABSTOP,
            338,
            52,
            88,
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
            338,
            52,
            88,
            26,
            ID_SET_DOWNLOAD,
            font,
        );
        unsafe {
            EnableWindow(btn_dl, 0);
        }
        ctrls.push(btn_dl);
    }
    ctrls.push(create_ctrl(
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
        83,
        408,
        20,
        ID_SET_UPD_STATUS,
        small_font,
    ));
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.dpapi_encrypted_note(),
        SS_NOPREFIX,
        18,
        112,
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
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        &cfg_path_str,
        SS_PATHELLIPSIS | SS_NOPREFIX,
        18,
        148,
        408,
        20,
        0,
        small_font,
    ));

    // 作者的話區塊（依語系與 DPI 動態加高至無卷軸，極矮螢幕才由 switch_settings_tab 降級開卷軸）
    let init_author_h = measure_about_author_height_l(lang, dpi);
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.about_author_title(),
        SS_NOPREFIX,
        18,
        ABOUT_AUTHOR_LBL_Y,
        ABOUT_AUTHOR_EDIT_W,
        ABOUT_LBL_H,
        ID_SET_ABOUT_AUTHOR_LBL,
        font_semi,
    ));
    let author_edit = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        lang.about_author_body(),
        ABOUT_AUTHOR_EDIT_STYLE,
        18,
        ABOUT_AUTHOR_EDIT_Y,
        ABOUT_AUTHOR_EDIT_W,
        init_author_h,
        ID_SET_ABOUT_AUTHOR,
        small_font,
    );
    apply_multiline_edit_padding(author_edit, dpi);
    ctrls.push(author_edit);

    // 常見問題區塊（可垂直捲動）
    let init_faq_lbl_y = ABOUT_AUTHOR_EDIT_Y + init_author_h + ABOUT_SEC_GAP;
    ctrls.push(create_ctrl(
        dlg,
        dpi,
        dark,
        "STATIC",
        lang.about_faq_title(),
        SS_NOPREFIX,
        18,
        init_faq_lbl_y,
        ABOUT_AUTHOR_EDIT_W,
        ABOUT_LBL_H,
        ID_SET_ABOUT_FAQ_LBL,
        font_semi,
    ));
    let faq_edit = create_ctrl(
        dlg,
        dpi,
        dark,
        "EDIT",
        lang.about_faq_body(),
        ABOUT_FAQ_EDIT_STYLE,
        18,
        init_faq_lbl_y + ABOUT_LBL_H + ABOUT_LBL_GAP,
        ABOUT_AUTHOR_EDIT_W,
        ABOUT_FAQ_EDIT_H,
        ID_SET_ABOUT_FAQ,
        small_font,
    );
    apply_multiline_edit_padding(faq_edit, dpi);
    ctrls.push(faq_edit);
    ctrls
}

fn create_settings_footer_buttons(
    dlg: HWND,
    dpi: u32,
    dark: bool,
    lang: Lang,
    font: HFONT,
    small_font: HFONT,
) {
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));
    let font_semi = font_semibold_for_lang(lang, sc(dpi, 13));
    let small_font = font_regular_for_lang(lang, sc(dpi, 12));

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

    // --- Tab 0..3 與底部按鈕（維持原始建立順序以確保 Tab 鍵順序一致）---
    let (tab0_ctrls, cb_lang, autostart_supported, initial_autostart) =
        build_settings_tab_general(dlg, dpi, dark, lang, cfg, font);
    let tab1_ctrls = build_settings_tab_appearance(dlg, dpi, dark, lang, cfg, font, small_font);
    let tab2_ctrls = build_settings_tab_refresh(dlg, dpi, dark, lang, cfg, font);
    let is_store = is_microsoft_store_package();
    let tab3_ctrls =
        build_settings_tab_about(dlg, dpi, dark, lang, is_store, font, font_semi, small_font);
    let tab_ctrls = [tab0_ctrls, tab1_ctrls, tab2_ctrls, tab3_ctrls];

    create_settings_footer_buttons(dlg, dpi, dark, lang, font, small_font);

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
        bot_div_y: Cell::new(sc(dpi, 204)),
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
    }

    run_modal_loop(parent, dlg, cb_lang, &state.done);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_tab_fits_192dpi_work_area_and_clamps_compact_screens() {
        // 192 DPI (200%) @ 1080p 工作區 984px：4 語系皆須完整顯示「作者的話」無卷軸且不超出工作區
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            let ideal_h = measure_about_author_height_l(lang, 192);
            let layout_192 = compute_about_tab_layout(192, 984, ideal_h);
            assert!(
                layout_192.outer_h <= 984 - sc(192, 16),
                "192 DPI {:?} 外框高度應 <= 952px，實際 {}",
                lang,
                layout_192.outer_h
            );
            assert!(
                !layout_192.author_needs_scroll,
                "192 DPI {:?} 作者的話應完整顯示無卷軸 (ideal={}, actual={})",
                lang, ideal_h, layout_192.author_h_l
            );
            assert_eq!(layout_192.author_h_l, ideal_h);
            assert!(layout_192.faq_h_l >= ABOUT_MIN_FAQ_H);
            assert!(layout_192.btn_y_l + ABOUT_BTN_H < layout_192.client_h_l);
        }

        // 240 DPI (250%) @ 1080p 工作區 984px：須觸發動態壓縮並使外框 <= wa_h - sc(240, 16)
        let ideal_240 = measure_about_author_height_l(Lang::ZhTw, 240);
        let layout_240 = compute_about_tab_layout(240, 984, ideal_240);
        assert!(
            layout_240.outer_h <= 984 - sc(240, 16),
            "240 DPI 應壓縮至工作區安全高度內: outer_h={} > {}",
            layout_240.outer_h,
            984 - sc(240, 16)
        );
        assert!(layout_240.author_h_l >= ABOUT_MIN_AUTHOR_H);
        assert!(layout_240.faq_h_l >= ABOUT_MIN_FAQ_H);
        assert!(layout_240.author_y_l + layout_240.author_h_l < layout_240.faq_lbl_y_l);
        assert!(layout_240.faq_lbl_y_l + ABOUT_LBL_H <= layout_240.faq_y_l);
        assert!(layout_240.faq_y_l + layout_240.faq_h_l < layout_240.bot_div_y_l);
        assert!(layout_240.bot_div_y_l < layout_240.btn_y_l);
        assert!(layout_240.btn_y_l + ABOUT_BTN_H < layout_240.client_h_l);
        assert_eq!(
            layout_240.author_needs_scroll,
            layout_240.author_h_l < ideal_240
        );

        // 288 DPI (300%) @ 1440p/4K 工作區 (1340px) 與臨界工作區 (1160px)：須壓縮至工作區內；
        // 極端超矮工作區 (984px) 下亦須安全夾至最小底線且按鈕不重疊、不超出客戶區
        let ideal_288 = measure_about_author_height_l(Lang::Ja, 288);
        for wa_h in [1340, 1160] {
            let layout_288 = compute_about_tab_layout(288, wa_h, ideal_288);
            assert!(
                layout_288.outer_h <= wa_h - sc(288, 16),
                "288 DPI @ wa_h={wa_h} 應壓縮至工作區安全高度內: outer_h={} > {}",
                layout_288.outer_h,
                wa_h - sc(288, 16)
            );
            assert!(layout_288.btn_y_l + ABOUT_BTN_H < layout_288.client_h_l);
        }
        let clamped_288 = compute_about_tab_layout(288, 984, ideal_288);
        assert_eq!(clamped_288.author_h_l, ABOUT_MIN_AUTHOR_H);
        assert_eq!(clamped_288.faq_h_l, ABOUT_MIN_FAQ_H);
        assert!(clamped_288.faq_y_l + clamped_288.faq_h_l < clamped_288.bot_div_y_l);
        assert!(clamped_288.bot_div_y_l < clamped_288.btn_y_l);
        assert!(clamped_288.btn_y_l + ABOUT_BTN_H < clamped_288.client_h_l);

        // 168 DPI (175%) @ 768p 矮工作區 720px：須觸發動態壓縮並保留完整按鈕空間
        let ideal_168 = measure_about_author_height_l(Lang::En, 168);
        let layout_168 = compute_about_tab_layout(168, 720, ideal_168);
        assert!(
            layout_168.outer_h <= 720 - sc(168, 16),
            "168 DPI 矮螢幕應壓縮至工作區安全高度內: outer_h={} > {}",
            layout_168.outer_h,
            720 - sc(168, 16)
        );
        assert!(layout_168.author_needs_scroll);
        assert!(layout_168.btn_y_l + ABOUT_BTN_H < layout_168.client_h_l);

        // P1-12：作者的話唯讀多行編輯框預設無 WS_VSCROLL，且維持 WS_TABSTOP 供純鍵盤焦點進入
        assert_eq!(
            ABOUT_AUTHOR_EDIT_STYLE & WS_VSCROLL,
            0,
            "ID_SET_ABOUT_AUTHOR 預設不應帶 WS_VSCROLL"
        );
        assert_ne!(
            ABOUT_AUTHOR_EDIT_STYLE & WS_TABSTOP,
            0,
            "ID_SET_ABOUT_AUTHOR 必須啟用 WS_TABSTOP"
        );
        assert_ne!(
            ABOUT_FAQ_EDIT_STYLE & WS_VSCROLL,
            0,
            "ID_SET_ABOUT_FAQ 必須啟用 WS_VSCROLL"
        );
        assert_ne!(
            ABOUT_FAQ_EDIT_STYLE & WS_TABSTOP,
            0,
            "ID_SET_ABOUT_FAQ 必須啟用 WS_TABSTOP"
        );
    }

    #[test]
    fn non_about_tabs_and_bottom_buttons_stay_within_dialog_bounds() {
        const NON_ABOUT_CLIENT_W: i32 = 444;
        const NON_ABOUT_CLIENT_H: i32 = 260;
        const BOT_DIV_Y: i32 = 204;
        const BTN_Y: i32 = 216;
        const BTN_H: i32 = 26;

        // 頂部分頁按鈕列 (y=10, h=28) 須位於頂部分隔線 (y=42) 之上，且不超出客戶區右緣
        const {
            assert!(16 + 3 * 104 + 98 < NON_ABOUT_CLIENT_W - 12);
            assert!(BOT_DIV_Y < BTN_Y);
            assert!(BTN_Y + BTN_H <= NON_ABOUT_CLIENT_H - 12);
            assert!(426 <= NON_ABOUT_CLIENT_W - 12);
        }

        // 非「關於」分頁所有控制項最底緣：
        // Tab 0: Store版 autostart checkbox y=130, h=42 -> 172 (一般版 h=24 -> 154)
        // Tab 1: theme radio row (label_theme_color / ID_SET_DARK / ID_SET_LIGHT) y=164, h=24 -> 188
        // Tab 2: chk_us_ext y=150, h=24 -> 174
        for max_ctrl_bottom in [172, 188, 174] {
            assert!(max_ctrl_bottom < BOT_DIV_Y);
        }

        for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
            let (outer_w, outer_h) = dlg_outer_size(dpi, NON_ABOUT_CLIENT_W, NON_ABOUT_CLIENT_H);
            assert!(outer_w > sc(dpi, NON_ABOUT_CLIENT_W));
            assert!(outer_h > sc(dpi, NON_ABOUT_CLIENT_H));
            assert!(sc(dpi, 10) + sc(dpi, 28) < sc(dpi, 42));
            assert!(sc(dpi, BOT_DIV_Y) < sc(dpi, BTN_Y));
            // 底部按鈕左右邊界（問題回報 x=18..96、儲存 250..334、取消 342..426）
            assert!(sc(dpi, 96) < sc(dpi, 250));
            assert!(sc(dpi, 334) < sc(dpi, 342));
        }
    }

    #[test]
    fn settings_dirty_check_detects_every_field_and_invalid_loss_alert() {
        let init = AppConfig {
            language: LanguageSetting::ZhTw,
            color_scheme: ColorScheme::TwRedUp,
            opacity: 0.85,
            refresh_mode: RefreshMode::Balanced15s,
            smart_market_hours: true,
            pause_when_minimized: true,
            include_us_extended: false,
            dark_mode: true,
            always_on_top: false,
            loss_alert_pct: 10.0,
            ..AppConfig::default()
        };

        let base_form = SettingsFormSnapshot {
            lang_idx: 1,
            color_idx: 0,
            opacity_idx: 2,
            refresh_idx: 1,
            smart_market_hours: true,
            pause_when_minimized: true,
            include_us_extended: false,
            dark_mode: true,
            always_on_top: false,
            autostart_checked: false,
            loss_alert_raw: "10",
        };
        assert!(!is_settings_form_dirty(&init, true, false, &base_form));

        // 1) 下拉選單變更（語系 / 配色 / 透明度 / 刷新頻率）
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                lang_idx: 3,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                color_idx: 1,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                opacity_idx: 0,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                refresh_idx: 0,
                ..base_form
            }
        ));

        // 2) 勾選框變更
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                smart_market_hours: false,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                pause_when_minimized: false,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                include_us_extended: true,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                dark_mode: false,
                ..base_form
            }
        ));
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                always_on_top: true,
                ..base_form
            }
        ));

        // 3) 開機自動啟動（僅在支援時才列入變更判定）
        assert!(is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                autostart_checked: true,
                ..base_form
            }
        ));
        assert!(!is_settings_form_dirty(
            &init,
            false,
            false,
            &SettingsFormSnapshot {
                autostart_checked: true,
                ..base_form
            }
        ));

        // 4) 虧損警示百分比（同數值格式如 "10%" 不算變更；空字串 / 非法 / 超界 / 不同數值皆算變更）
        assert!(!is_settings_form_dirty(
            &init,
            true,
            false,
            &SettingsFormSnapshot {
                loss_alert_raw: " 10.0% ",
                ..base_form
            }
        ));
        for changed in ["15", "", "abc", "-5", "101"] {
            assert!(
                is_settings_form_dirty(
                    &init,
                    true,
                    false,
                    &SettingsFormSnapshot {
                        loss_alert_raw: changed,
                        ..base_form
                    }
                ),
                "loss_alert_raw={changed:?} should be dirty"
            );
        }
    }

    #[test]
    fn test_parse_loss_alert_pct() {
        // 合法邊界與格式（0..=100、小數、千分位、尾隨 % 與前後空白）
        assert_eq!(parse_loss_alert_pct("0"), Ok(0.0));
        assert_eq!(parse_loss_alert_pct("0%"), Ok(0.0));
        assert_eq!(parse_loss_alert_pct(" 10 "), Ok(10.0));
        assert_eq!(parse_loss_alert_pct("12.5%"), Ok(12.5));
        assert_eq!(parse_loss_alert_pct(" 15.25 % "), Ok(15.25));
        assert_eq!(parse_loss_alert_pct("100"), Ok(100.0));
        assert_eq!(parse_loss_alert_pct("100%"), Ok(100.0));
        assert_eq!(parse_loss_alert_pct("100.00%"), Ok(100.0));
        assert_eq!(parse_loss_alert_pct(".5%"), Ok(0.5));

        // 拒絕空白、負數、>100、非數字、重複 %
        assert!(parse_loss_alert_pct("").is_err());
        assert!(parse_loss_alert_pct("   ").is_err());
        assert!(parse_loss_alert_pct("%").is_err());
        assert!(parse_loss_alert_pct("-1").is_err());
        assert!(parse_loss_alert_pct("-0.1%").is_err());
        assert!(parse_loss_alert_pct("100.01").is_err());
        assert!(parse_loss_alert_pct("101%").is_err());
        assert!(parse_loss_alert_pct("abc").is_err());
        assert!(parse_loss_alert_pct("10%%").is_err());
        assert!(parse_loss_alert_pct("1e2").is_err());

        // 區分超界與無效數字錯誤類型
        assert_eq!(
            parse_loss_alert_pct_detail("150%"),
            Err(LossAlertParseError::OutOfRange)
        );
        assert_eq!(
            parse_loss_alert_pct_detail("-5%"),
            Err(LossAlertParseError::InvalidNumber)
        );
        assert_eq!(
            parse_loss_alert_pct_detail(""),
            Err(LossAlertParseError::InvalidNumber)
        );
    }

    #[test]
    fn loss_alert_high_precision_roundtrip_does_not_trigger_dirty_check() {
        assert_eq!(format_loss_alert_input(7.0), "7");
        assert_eq!(format_loss_alert_input(7.5), "7.5");
        assert_eq!(format_loss_alert_input(7.125), "7.125");
        assert_eq!(format_loss_alert_input(0.0), "0");
        assert_eq!(format_loss_alert_input(100.0), "100");
        assert_eq!(format_loss_alert_input(12.345678), "12.345678");

        let init = AppConfig {
            language: LanguageSetting::ZhTw,
            color_scheme: ColorScheme::TwRedUp,
            opacity: 0.85,
            refresh_mode: RefreshMode::Balanced15s,
            smart_market_hours: true,
            pause_when_minimized: true,
            include_us_extended: false,
            dark_mode: true,
            always_on_top: false,
            loss_alert_pct: 7.125,
            ..AppConfig::default()
        };
        let loss_init = format_loss_alert_input(init.loss_alert_pct);
        let form = SettingsFormSnapshot {
            lang_idx: 1,
            color_idx: 0,
            opacity_idx: 2,
            refresh_idx: 1,
            smart_market_hours: true,
            pause_when_minimized: true,
            include_us_extended: false,
            dark_mode: true,
            always_on_top: false,
            autostart_checked: false,
            loss_alert_raw: &loss_init,
        };
        assert!(!is_settings_form_dirty(&init, true, false, &form));
    }
}
