use super::*;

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
    let body_h_phys = wrap_height(lang, dpi, 13, sc(dpi, 334), &body);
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));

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
    }

    run_modal_loop(parent, dlg, btn_dl, &state.done);
    state.theme.destroy();
    unsafe {
        DeleteObject(font as _);
    }
    state.download.get()
}

// ============================================================================
// 6. 錯誤詳情對話框（唯讀完整錯誤 + 可能原因 + 複製 / 重新整理 / 關閉）
// ============================================================================

const ID_ED_COPY: i32 = 601;
const ID_ED_REFRESH: i32 = 602;
const ID_ED_CLOSE: i32 = 603;

const ED_EDIT_Y: i32 = 96;
const ED_DEFAULT_EDIT_H: i32 = 160;
const ED_MIN_EDIT_H: i32 = 36;
const ED_BTN_GAP: i32 = 16;
const ED_BTN_H: i32 = 28;
const ED_BOT_MARGIN: i32 = 16;

fn compute_error_detail_layout(dpi: u32, work_area_h: i32) -> ClampedScrollDlgLayout {
    compute_clamped_scroll_layout(
        dpi,
        work_area_h,
        420,
        ED_EDIT_Y,
        ED_DEFAULT_EDIT_H,
        ED_MIN_EDIT_H,
        ED_BTN_GAP,
        ED_BTN_H,
        ED_BOT_MARGIN,
    )
}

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

    let (_, _, _, wa_h) = parent_work_area(parent);
    let layout = compute_error_detail_layout(dpi, wa_h);
    let (dlg_w, dlg_h) = (layout.outer_w, layout.outer_h);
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
    let font = font_regular_for_lang(lang, sc(dpi, 13));
    let font_sm = font_regular_for_lang(lang, sc(dpi, 12));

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
        ED_EDIT_Y,
        384,
        layout.scroll_h_l,
        0,
        font_sm,
    );
    apply_multiline_edit_padding(ed_err, dpi);

    // 底部：複製錯誤 / 重新整理 / 關閉
    create_ctrl(
        dlg,
        dpi,
        dark,
        "BUTTON",
        lang.btn_copy_error(),
        BS_OWNERDRAW as u32 | WS_TABSTOP,
        18,
        layout.btn_y_l,
        110,
        ED_BTN_H,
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
        layout.btn_y_l,
        110,
        ED_BTN_H,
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
        layout.btn_y_l,
        110,
        ED_BTN_H,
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
    }

    run_modal_loop(parent, dlg, ed_err, &state.done);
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

/// 量測文字在指定語系/DPI/字型/可用寬下的換行高度（供動態決定對話框高度）
fn wrap_height(lang: Lang, dpi: u32, font_px: i32, avail_w: i32, text: &str) -> i32 {
    let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
    let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
    if hdc.is_null() {
        return s(font_px + 8);
    }
    let font = font_regular_for_lang(lang, s(font_px));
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
            let notify = ((wparam >> 16) & 0xFFFF) as u16;
            if let Some(res) = resolve_msgbox_command(st.kind, id, notify) {
                st.result.set(res);
                st.done.store(true, Ordering::Release);
            }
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

fn resolve_msgbox_command(kind: MsgKind, id: i32, notify: u16) -> Option<MsgResult> {
    if notify != 0 {
        return None;
    }
    match id {
        ID_MSG_OK => Some(match kind {
            MsgKind::Warn => MsgResult::Ok,
            MsgKind::Confirm => MsgResult::No,
        }),
        ID_MSG_YES => Some(MsgResult::Yes),
        ID_MSG_NO => Some(MsgResult::No),
        IDCANCEL => Some(match kind {
            MsgKind::Warn => MsgResult::Ok,    // Esc 關閉警示＝確定
            MsgKind::Confirm => MsgResult::No, // Esc＝否（安全）
        }),
        _ => None,
    }
}

/// Win32 原生多行 EDIT 控制項僅辨識 `\r\n` 換行，將獨立 `\n` 正規化為 `\r\n`。
fn normalize_edit_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

const MSG_CLIENT_W_L: i32 = 380;
const MSG_PAD_L: i32 = 16;
const MSG_ICON_W_L: i32 = 40;
const MSG_GAP_L: i32 = 12;
const MSG_BTN_W_L: i32 = 64;
const MSG_BTN_H_L: i32 = 22;
const MSG_CONTENT_TOP_L: i32 = 16;
const MSG_BTN_GAP_L: i32 = 14;
const MSG_BOTTOM_L: i32 = 16;
const MSG_MIN_BODY_H_L: i32 = 19;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ThemedMessageLayout {
    client_h_l: i32,
    body_h_l: i32,
    body_area_h_l: i32,
    buttons_y_l: i32,
    outer_w: i32,
    outer_h: i32,
    body_scrollable: bool,
}

/// 依 DPI 與螢幕工作區高度夾限主題訊息框高度；超長訊息改以可捲動編輯區呈現，
/// 確保底部按鈕永遠落在工作區內且內容不被截斷。
fn compute_themed_message_layout(
    dpi: u32,
    work_area_h: i32,
    ideal_body_h_l: i32,
) -> ThemedMessageLayout {
    let body_h_l = ideal_body_h_l.max(MSG_MIN_BODY_H_L);
    let ideal_body_area_h_l = body_h_l.max(MSG_ICON_W_L);
    let ideal_buttons_y_l = MSG_CONTENT_TOP_L + ideal_body_area_h_l + MSG_BTN_GAP_L;
    let ideal_client_h_l = ideal_buttons_y_l + MSG_BTN_H_L + MSG_BOTTOM_L;
    let (outer_w, ideal_outer_h) = dlg_outer_size(dpi, MSG_CLIENT_W_L, ideal_client_h_l);
    let max_outer_h = work_area_h - sc(dpi, 16);
    if ideal_outer_h <= max_outer_h || ideal_body_area_h_l <= MSG_ICON_W_L {
        return ThemedMessageLayout {
            client_h_l: ideal_client_h_l,
            body_h_l,
            body_area_h_l: ideal_body_area_h_l,
            buttons_y_l: ideal_buttons_y_l,
            outer_w,
            outer_h: ideal_outer_h,
            body_scrollable: false,
        };
    }

    let excess_px = ideal_outer_h - max_outer_h;
    let scale = dpi as f32 / 96.0;
    let shrink_l =
        ((excess_px as f32 / scale).ceil() as i32).clamp(0, ideal_body_area_h_l - MSG_ICON_W_L);
    let body_area_h_l = ideal_body_area_h_l - shrink_l;
    let buttons_y_l = MSG_CONTENT_TOP_L + body_area_h_l + MSG_BTN_GAP_L;
    let client_h_l = buttons_y_l + MSG_BTN_H_L + MSG_BOTTOM_L;
    let (_, outer_h) = dlg_outer_size(dpi, MSG_CLIENT_W_L, client_h_l);
    ThemedMessageLayout {
        client_h_l,
        body_h_l: body_area_h_l,
        body_area_h_l,
        buttons_y_l,
        outer_w,
        outer_h,
        body_scrollable: true,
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
    let client_w_l = MSG_CLIENT_W_L;
    let pad_l = MSG_PAD_L;
    let icon_w_l = MSG_ICON_W_L;
    let gap_l = MSG_GAP_L;
    let btn_w_l = MSG_BTN_W_L;
    let btn_h_l = MSG_BTN_H_L;
    let text_avail_l = client_w_l - pad_l * 2 - icon_w_l - gap_l;
    // body 靜態文字（邏輯）：先以實體量測再換回邏輯，至少一行高
    let body_h_phys = wrap_height(lang, dpi, 13, s(text_avail_l), body);
    let ideal_body_h_l = ((body_h_phys as f32 / scale).ceil() as i32).max(MSG_MIN_BODY_H_L);
    let (_, _, _, wa_h) = parent_work_area(parent);
    let layout = compute_themed_message_layout(dpi, wa_h, ideal_body_h_l);
    let body_h_l = layout.body_h_l;
    let content_top_l = MSG_CONTENT_TOP_L;
    let body_area_h_l = layout.body_area_h_l;
    let buttons_y_l = layout.buttons_y_l;
    let (dlg_w, dlg_h) = (layout.outer_w, layout.outer_h);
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

    let body_font = font_regular_for_lang(lang, s(13));
    let btn_font = font_semibold_for_lang(lang, s(12));
    let icon_font = font_bold_for_lang(lang, s(20));

    // body 靜態文字（邏輯座標；自動換行、主題色）；超長訊息改為唯讀可捲動編輯區
    let body_x_l = pad_l + icon_w_l + gap_l;
    if layout.body_scrollable {
        let edit_body = normalize_edit_newlines(body);
        let body_edit = create_ctrl(
            dlg,
            dpi,
            dark,
            "EDIT",
            &edit_body,
            WS_BORDER | WS_VSCROLL | ES_MULTILINE_STYLE | ES_READONLY_STYLE | WS_TABSTOP,
            body_x_l,
            content_top_l,
            text_avail_l,
            body_h_l,
            0,
            body_font,
        );
        apply_multiline_edit_padding(body_edit, dpi);
    } else {
        create_ctrl(
            dlg,
            dpi,
            dark,
            "STATIC",
            body,
            SS_NOPREFIX,
            body_x_l,
            content_top_l + (body_area_h_l - body_h_l) / 2,
            text_avail_l,
            body_h_l,
            0,
            body_font,
        );
    }

    // 按鈕（owner-draw，邏輯座標）
    let by = buttons_y_l;
    let focus_btn = match kind {
        MsgKind::Warn => create_ctrl(
            dlg,
            dpi,
            dark,
            "BUTTON",
            lang.btn_ok(),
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
                lang.btn_no(),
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
                lang.btn_yes(),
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
    }

    run_modal_loop(parent, dlg, focus_btn, &state.done);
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

    /// 以 GDI DT_CALCRECT 實測字串在指定語系/DPI/字型大小/字重/可用寬度下的尺寸。
    /// 回傳 (single_line_width, wrapped_height)。
    fn measure_w(
        lang: Lang,
        dpi: u32,
        font_px: i32,
        weight: u32,
        avail_w: i32,
        text: &str,
    ) -> (i32, i32) {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
            DeleteDC, DrawTextW, SelectObject,
        };
        let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let hdc = unsafe { CreateCompatibleDC(ptr::null_mut()) };
        assert!(!hdc.is_null());
        let font = create_ui_font_for_lang(lang, s(font_px), weight);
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

    fn measure(lang: Lang, dpi: u32, font_px: i32, avail_w: i32, text: &str) -> (i32, i32) {
        measure_w(lang, dpi, font_px, 400, avail_w, text)
    }

    /// 量測 4 語系 × 多 DPI 的全專案固定尺寸控制項與主視窗／詳情視窗邊界，
    /// 任何語系/解析度跑版（單行超寬或換行高度超過控制項）都會讓測試失敗。
    #[test]
    fn new_strings_fit_across_dpi_and_langs() {
        // 常見縮放：100/125/150/175/200/250/300%
        let dpis = [96u32, 120, 144, 168, 192, 240, 288];
        let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
        let sc = |dpi: u32, px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let mut errs: Vec<String> = Vec::new();
        macro_rules! check {
            ($cond:expr, $($arg:tt)*) => {
                if !$cond {
                    errs.push(format!($($arg)*));
                }
            };
        }

        for &dpi in &dpis {
            let scale = dpi as f32 / 96.0;
            for &lang in &langs {
                // 1) 錯誤詳情「可能原因」與底部三按鈕 (w=110, 13px)
                let causes_box_h = sc(dpi, 72);
                let (_, h) = measure(lang, dpi, 12, sc(dpi, 384), lang.possible_causes());
                check!(
                    h <= causes_box_h,
                    "possible_causes 跑版 @{}dpi {:?}: 高 {} > 容高 {}",
                    dpi,
                    lang,
                    h,
                    causes_box_h
                );
                let ed_btn_box = sc(dpi, 110 - 6);
                for (name, lbl) in [
                    ("btn_copy_error", lang.btn_copy_error()),
                    ("btn_refresh", lang.btn_refresh()),
                    ("btn_close", lang.btn_close()),
                ] {
                    let (bw, _) = measure(lang, dpi, 13, ed_btn_box, lbl);
                    check!(
                        bw <= ed_btn_box,
                        "錯誤詳情按鈕 {} '{}' 超出 110px @{}dpi {:?}: {} > {}",
                        name,
                        lbl,
                        dpi,
                        lang,
                        bw,
                        ed_btn_box
                    );
                }

                // 2) 主視窗總收益列「無持股／尚無報價提示」：
                let std_avail = sc(dpi, 400);
                let (w1, _) = measure(lang, dpi, 12, std_avail, lang.hint_no_position_summary());
                let (w2, _) = measure(lang, dpi, 12, std_avail, lang.hint_no_quote_yet());
                check!(
                    w1 <= std_avail,
                    "hint_no_position_summary 標準寬跑版 @{}dpi {:?}",
                    dpi,
                    lang
                );
                check!(
                    w2 <= std_avail,
                    "hint_no_quote_yet 標準寬跑版 @{}dpi {:?}",
                    dpi,
                    lang
                );

                let float_avail = sc(dpi, 284);
                let (fw1, _) = measure(lang, dpi, 10, float_avail, lang.hint_no_position_summary());
                let (fw2, _) = measure(lang, dpi, 10, float_avail, lang.hint_no_quote_yet());
                check!(
                    fw1 <= float_avail,
                    "hint_no_position_summary 浮動預設 284 @10px 超寬 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    fw1,
                    float_avail
                );
                check!(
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
                let (_, eh1) = measure(lang, dpi, 13, empty_avail, lang.empty_watchlist());
                let (_, eh2) = measure(lang, dpi, 13, empty_avail, lang.empty_fx_watchlist());
                check!(
                    eh1 <= empty_max_h,
                    "empty_watchlist 折行溢高 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    eh1,
                    empty_max_h
                );
                check!(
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
                    let (tw, _) = measure(lang, dpi, 12, box_w, lbl);
                    check!(
                        tw <= box_w,
                        "主視窗頂部按鈕 '{}' 超出寬 {} @{}dpi {:?}: tw={}",
                        lbl,
                        bw,
                        dpi,
                        lang,
                        tw
                    );
                }

                // 5) 設定視窗：
                //    - 4 個分頁按鈕 (w=98, semibold 13px)
                let tab_box = sc(dpi, 98 - 6);
                for (tname, tlbl) in [
                    ("tab_general", lang.tab_general()),
                    ("tab_appearance", lang.tab_appearance()),
                    ("tab_refresh", lang.tab_refresh()),
                    ("tab_about", lang.tab_about()),
                ] {
                    let (tw, _) = measure_w(lang, dpi, 13, 600, tab_box, tlbl);
                    check!(
                        tw <= tab_box,
                        "設定分頁按鈕 {} '{}' 超出 98px @{}dpi {:?}: {} > {}",
                        tname,
                        tlbl,
                        dpi,
                        lang,
                        tw,
                        tab_box
                    );
                }
                //    - 底部儲存/取消按鈕 (w=84, regular 13px)
                let set_btn_box = sc(dpi, 84 - 6);
                for (bname, blbl) in [
                    ("btn_save", lang.btn_save()),
                    ("btn_cancel", lang.btn_cancel()),
                ] {
                    let (bw, _) = measure(lang, dpi, 13, set_btn_box, blbl);
                    check!(
                        bw <= set_btn_box,
                        "設定底部按鈕 {} '{}' 超出 84px @{}dpi {:?}: {} > {}",
                        bname,
                        blbl,
                        dpi,
                        lang,
                        bw,
                        set_btn_box
                    );
                }
                //    - 外觀分頁虧損警示提示 (w=110, h=22, regular 12px)
                let loss_hint_w = sc(dpi, 110);
                let loss_hint_h = sc(dpi, 22);
                let (lhw, lhh) = measure(lang, dpi, 12, loss_hint_w, lang.loss_alert_hint());
                check!(
                    lhw <= loss_hint_w && lhh <= loss_hint_h,
                    "loss_alert_hint '{}' 超出 110x22 @{}dpi {:?}: {}x{} > {}x{}",
                    lang.loss_alert_hint(),
                    dpi,
                    lang,
                    lhw,
                    lhh,
                    loss_hint_w,
                    loss_hint_h
                );
                //    - 「關於」分頁：Check Updates (semibold 13, w=104) 與 Download/Website (regular 13, w=88)
                let chk_upd_box = sc(dpi, 104 - 4);
                let (cu_w, _) = measure_w(lang, dpi, 13, 600, chk_upd_box, lang.btn_check_update());
                check!(
                    cu_w <= chk_upd_box,
                    "btn_check_update 超出 104px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    cu_w,
                    chk_upd_box
                );
                for dl_lbl in [lang.btn_download_update(), lang.btn_go_website()] {
                    let dl_box = sc(dpi, 88 - 4);
                    let (dl_w, _) = measure(lang, dpi, 13, dl_box, dl_lbl);
                    check!(
                        dl_w <= dl_box,
                        "關於分頁右側按鈕 '{}' 超出 88px @{}dpi {:?}: {} > {}",
                        dl_lbl,
                        dpi,
                        lang,
                        dl_w,
                        dl_box
                    );
                }
                let ver_box = sc(dpi, 208);
                for is_store in [true, false] {
                    for is_dev in [false, true] {
                        let ver_lbl = lang.about_version_label("99.99.99", is_store, is_dev);
                        let (vw, _) = measure_w(lang, dpi, 13, 600, ver_box, &ver_lbl);
                        check!(
                            vw <= ver_box,
                            "about_version_label '{}' 超出 208px @{}dpi {:?}: {} > {}",
                            ver_lbl,
                            dpi,
                            lang,
                            vw,
                            ver_box
                        );
                    }
                }
                let upd_status_box = sc(dpi, 408);
                let upd_checking = lang.update_checking();
                let upd_up_to_date = lang.update_up_to_date("99.99.99");
                let upd_available = lang.update_available("99.99.99");
                let upd_fail_net = lang.update_failed(&UpdateError::Network.summary(lang));
                let upd_fail_http = lang.update_failed(&UpdateError::HttpStatus(503).summary(lang));
                let upd_fail_timeout = lang.update_failed(&UpdateError::Timeout.summary(lang));
                let upd_fail_invalid =
                    lang.update_failed(&UpdateError::InvalidResponse.summary(lang));
                let upd_fail_store = lang.update_failed(lang.store_unavailable());
                for upd_msg in [
                    lang.store_update_note(),
                    upd_up_to_date.as_str(),
                    upd_available.as_str(),
                    upd_checking,
                    upd_fail_net.as_str(),
                    upd_fail_http.as_str(),
                    upd_fail_timeout.as_str(),
                    upd_fail_invalid.as_str(),
                    upd_fail_store.as_str(),
                ] {
                    let (uw, _) = measure(lang, dpi, 12, upd_status_box, upd_msg);
                    check!(
                        uw <= upd_status_box,
                        "ID_SET_UPD_STATUS '{}' 超出 408px @{}dpi {:?}: {} > {}",
                        upd_msg,
                        dpi,
                        lang,
                        uw,
                        upd_status_box
                    );
                }

                //    - 設定分頁靜態標籤 (150x22, regular 13px)、下拉選單選項 (w=248 扣箭頭剩 220px, regular 13px) 與勾選框 (w=408 扣方框剩 384px, regular 13px)
                let set_lbl_w = sc(dpi, 150);
                let set_lbl_h = sc(dpi, 22);
                for (lname, llbl) in [
                    ("label_language", lang.label_language()),
                    ("label_color_scheme", lang.label_color_scheme()),
                    ("slider_opacity", lang.slider_opacity()),
                    ("label_loss_alert", lang.label_loss_alert()),
                    ("sec_refresh", lang.sec_refresh()),
                ] {
                    let (lw, lh) = measure(lang, dpi, 13, set_lbl_w, llbl);
                    check!(
                        lw <= set_lbl_w && lh <= set_lbl_h,
                        "設定標籤 {} '{}' 超出 150x22 @{}dpi {:?}: {}x{} > {}x{}",
                        lname,
                        llbl,
                        dpi,
                        lang,
                        lw,
                        lh,
                        set_lbl_w,
                        set_lbl_h
                    );
                }
                let cb_avail_w = sc(dpi, 248 - 28);
                for ls in [
                    LanguageSetting::Auto,
                    LanguageSetting::ZhTw,
                    LanguageSetting::ZhCn,
                    LanguageSetting::En,
                    LanguageSetting::Ja,
                ] {
                    let opt = lang.lang_setting_label(ls);
                    let (ow, _) = measure(lang, dpi, 13, cb_avail_w, opt);
                    check!(
                        ow <= cb_avail_w,
                        "語系選項 '{}' 超出 220px @{}dpi {:?}: {} > {}",
                        opt,
                        dpi,
                        lang,
                        ow,
                        cb_avail_w
                    );
                }
                for cs in [
                    ColorScheme::TwRedUp,
                    ColorScheme::UsGreenUp,
                    ColorScheme::AutoByMarket,
                ] {
                    let opt = lang.color_scheme_label(cs);
                    let (ow, _) = measure(lang, dpi, 13, cb_avail_w, opt);
                    check!(
                        ow <= cb_avail_w,
                        "配色選項 '{}' 超出 220px @{}dpi {:?}: {} > {}",
                        opt,
                        dpi,
                        lang,
                        ow,
                        cb_avail_w
                    );
                }
                for rm in RefreshMode::all() {
                    let opt = lang.refresh_label(rm);
                    let (ow, _) = measure(lang, dpi, 13, cb_avail_w, opt);
                    check!(
                        ow <= cb_avail_w,
                        "刷新下拉選項 '{}' 超出 220px @{}dpi {:?}: {} > {}",
                        opt,
                        dpi,
                        lang,
                        ow,
                        cb_avail_w
                    );
                }
                let chk_avail_w = sc(dpi, 408 - 24);
                let chk_h = sc(dpi, 24);
                for (cname, clbl) in [
                    ("chk_always_on_top", lang.chk_always_on_top()),
                    ("chk_autostart", lang.chk_autostart()),
                    ("chk_smart_hours", lang.chk_smart_hours()),
                    ("chk_pause_min", lang.chk_pause_min()),
                    ("chk_us_ext", lang.chk_us_ext()),
                ] {
                    let (cw, ch) = measure(lang, dpi, 13, chk_avail_w, clbl);
                    check!(
                        cw <= chk_avail_w && ch <= chk_h,
                        "勾選框 {} '{}' 超出 384x24 @{}dpi {:?}: {}x{} > {}x{}",
                        cname,
                        clbl,
                        dpi,
                        lang,
                        cw,
                        ch,
                        chk_avail_w,
                        chk_h
                    );
                }
                let (tlw, tlh) = measure(lang, dpi, 13, set_lbl_w, lang.label_theme_color());
                check!(
                    tlw <= set_lbl_w && tlh <= chk_h,
                    "設定標籤 label_theme_color '{}' 超出 150x24 @{}dpi {:?}: {}x{} > {}x{}",
                    lang.label_theme_color(),
                    dpi,
                    lang,
                    tlw,
                    tlh,
                    set_lbl_w,
                    chk_h
                );
                let radio_avail_w = sc(dpi, 90);
                for (rname, rlbl) in [
                    ("theme_dark", lang.theme_dark()),
                    ("theme_light", lang.theme_light()),
                ] {
                    let (rw, rh) = measure(lang, dpi, 13, radio_avail_w, rlbl);
                    check!(
                        rw <= radio_avail_w && rh <= chk_h,
                        "單選鈕 {} '{}' 超出 90x24 @{}dpi {:?}: {}x{} > {}x{}",
                        rname,
                        rlbl,
                        dpi,
                        lang,
                        rw,
                        rh,
                        radio_avail_w,
                        chk_h
                    );
                }
                //    - 「關於」分頁子標題 (408x20, semibold 13px) 與設定檔前綴標籤 (SS_PATHELLIPSIS, 408x20, regular 12px)
                let about_ttl_w = sc(dpi, 408);
                let about_ttl_h = sc(dpi, 20);
                for (tname, tlbl) in [
                    ("about_author_title", lang.about_author_title()),
                    ("about_faq_title", lang.about_faq_title()),
                ] {
                    let (tw, th) = measure_w(lang, dpi, 13, 600, about_ttl_w, tlbl);
                    check!(
                        tw <= about_ttl_w && th <= about_ttl_h,
                        "關於標題 {} '{}' 超出 408x20 @{}dpi {:?}: {}x{} > {}x{}",
                        tname,
                        tlbl,
                        dpi,
                        lang,
                        tw,
                        th,
                        about_ttl_w,
                        about_ttl_h
                    );
                }
                let (cf_w, cf_h) = measure(lang, dpi, 12, about_ttl_w, lang.config_file_label());
                check!(
                    cf_w <= sc(dpi, 160) && cf_h <= about_ttl_h,
                    "config_file_label '{}' 過寬或溢高 @{}dpi {:?}: {}x{}",
                    lang.config_file_label(),
                    dpi,
                    lang,
                    cf_w,
                    cf_h
                );

                // 6) 設定視窗「一般」分頁 Store 版開機自動啟動多行 Checkbox (w~384, h=42)
                let store_chk_h = sc(dpi, 42);
                let (_, sh) = measure(lang, dpi, 13, sc(dpi, 384), lang.autostart_unsupported());
                check!(
                    sh <= store_chk_h,
                    "autostart_unsupported 雙行高度超出 42px @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    sh,
                    store_chk_h
                );

                // 7) 新增自選股對話框：線上搜尋按鈕 (w=108)、頂部提示 (408x20, 12px)、直接加入按鈕 (w=118, 13px) 與雙行驗證狀態列 (406x34, 12px)
                let search_btn_box = sc(dpi, 108 - 6);
                let (sb_w, _) = measure(lang, dpi, 13, search_btn_box, lang.btn_search());
                check!(
                    sb_w <= search_btn_box,
                    "btn_search 超出 108px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    sb_w,
                    search_btn_box
                );
                let (ap_w, ap_h) = measure(lang, dpi, 12, sc(dpi, 408), lang.add_prompt());
                check!(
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
                let (ad_w, _) = measure(lang, dpi, 13, add_direct_box, lang.btn_add_direct());
                check!(
                    ad_w <= add_direct_box,
                    "btn_add_direct 超出 118px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    ad_w,
                    add_direct_box
                );
                let rep_box = sc(dpi, 78 - 6);
                let (rep_w, _) = measure(lang, dpi, 12, rep_box, lang.btn_report_issue());
                check!(
                    rep_w <= rep_box,
                    "ID_SET_REPORT_ISSUE 超出 78px 按鈕 @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    rep_w,
                    rep_box
                );
                let (_, dpapi_h) =
                    measure(lang, dpi, 12, sc(dpi, 408), lang.dpapi_encrypted_note());
                check!(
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
                let net_timeout_err = QuoteError::new(QuoteErrorKind::NetworkTimeout)
                    .with_source("Yahoo")
                    .with_target("AAPL")
                    .summary(lang);
                let net_conn_err = QuoteError::new(QuoteErrorKind::NetworkConnect)
                    .with_source("Yahoo")
                    .with_target("AAPL")
                    .summary(lang);
                let tw_conn_err = QuoteError::new(QuoteErrorKind::TwConnectionFailed).summary(lang);
                let http_err = QuoteError::new(QuoteErrorKind::HttpStatus(503))
                    .with_source("Yahoo")
                    .with_target("AAPL")
                    .summary(lang);
                for st_msg in [
                    lang.invalid_symbol_format_msg(),
                    lang.invalid_number_msg(),
                    lang.symbol_not_found(),
                    lang.invalid_partial_position_msg(),
                    lang.searching(),
                    lang.verifying_symbol(),
                    lang.search_no_results(),
                    lang.add_err_duplicate(),
                    search_conn_err.as_str(),
                    net_timeout_err.as_str(),
                    net_conn_err.as_str(),
                    tw_conn_err.as_str(),
                    http_err.as_str(),
                ] {
                    let (_, mh) = measure(lang, dpi, 12, sc(dpi, 406), st_msg);
                    check!(
                        mh <= add_status_h,
                        "ID_ADD_STATUS 訊息溢高 @{}dpi {:?}: {} > {} ({})",
                        dpi,
                        lang,
                        mh,
                        add_status_h,
                        st_msg
                    );
                }
                // cb_mkt 市場下拉選單選項 (w=136 扣下拉箭頭剩 ~108px, regular 13px)
                let add_mkt_avail = sc(dpi, 136 - 28);
                for (mname, mlbl) in [
                    ("market_tw", lang.market_tw()),
                    ("market_us", lang.market_us()),
                ] {
                    let (mw, _) = measure(lang, dpi, 13, add_mkt_avail, mlbl);
                    check!(
                        mw <= add_mkt_avail,
                        "AddStock cb_mkt {} '{}' 超出 108px @{}dpi {:?}: {} > {}",
                        mname,
                        mlbl,
                        dpi,
                        lang,
                        mw,
                        add_mkt_avail
                    );
                }
                // AddStock 其餘窄控制項（label_avg_cost=82px, label_market=90px, label_shares=90px, btn_close=84px）
                for (lname, llbl, lw_l) in [
                    ("label_avg_cost", lang.label_avg_cost(), 82),
                    ("label_market", lang.label_market(), 90),
                    ("label_shares", lang.label_shares(), 90),
                ] {
                    let avail = sc(dpi, lw_l);
                    let (lw, _) = measure(lang, dpi, 13, avail, llbl);
                    check!(
                        lw <= avail,
                        "AddStock 標籤 {} '{}' 超出 {}px @{}dpi {:?}: {} > {}",
                        lname,
                        llbl,
                        lw_l,
                        dpi,
                        lang,
                        lw,
                        avail
                    );
                }
                let add_close_box = sc(dpi, 84 - 6);
                let (add_close_w, _) = measure(lang, dpi, 13, add_close_box, lang.btn_close());
                check!(
                    add_close_w <= add_close_box,
                    "AddStock btn_close '{}' 超出 84px @{}dpi {:?}: {} > {}",
                    lang.btn_close(),
                    dpi,
                    lang,
                    add_close_w,
                    add_close_box
                );

                // 7.5) 主視窗個股卡第 1 列持股膠囊 (36px 寬, badge 11px 粗體) 與狀態列右側刷新模式 (120px 上限, 12px)
                let pos_pill_box = sc(dpi, 36 - 6);
                let (pos_w, _) =
                    measure_w(lang, dpi, 11, 700, pos_pill_box, lang.btn_edit_pos_short());
                check!(
                    pos_w <= pos_pill_box,
                    "btn_edit_pos_short '{}' 超出 36px 膠囊 @{}dpi {:?}: {} > {}",
                    lang.btn_edit_pos_short(),
                    dpi,
                    lang,
                    pos_w,
                    pos_pill_box
                );
                let refresh_max = sc(dpi, 120);
                for rm in RefreshMode::all() {
                    let rlbl = lang.refresh_label(rm);
                    let (rw, _) = measure(lang, dpi, 12, refresh_max, rlbl);
                    check!(
                        rw <= refresh_max,
                        "refresh_label({:?}) '{}' 超出 120px @{}dpi {:?}: {} > {}",
                        rm,
                        rlbl,
                        dpi,
                        lang,
                        rw,
                        refresh_max
                    );
                }

                // 8) 新版本更新提示彈窗：動態高度 body_h_l 須能完整容納換行實體高度（含日文 3 行），且兩顆按鈕不溢出
                let upd_body = lang.update_prompt_body("1.4.4", "1.4.5");
                let upd_w = sc(dpi, 334);
                let (_, upd_phys_h) = measure(lang, dpi, 13, upd_w, &upd_body);
                let body_h_l = ((upd_phys_h as f32 / scale).ceil() as i32).max(44);
                check!(
                    upd_phys_h <= sc(dpi, body_h_l),
                    "update_prompt_body 動態高度不足 @{}dpi {:?}: phys={} > box={}",
                    dpi,
                    lang,
                    upd_phys_h,
                    sc(dpi, body_h_l)
                );
                let upd_dl_box = sc(dpi, 104 - 6);
                let (upd_dl_w, _) = measure(lang, dpi, 13, upd_dl_box, lang.btn_download_update());
                check!(
                    upd_dl_w <= upd_dl_box,
                    "UpdatePrompt btn_download_update '{}' 超出 104px @{}dpi {:?}: {} > {}",
                    lang.btn_download_update(),
                    dpi,
                    lang,
                    upd_dl_w,
                    upd_dl_box
                );
                let upd_close_box = sc(dpi, 96 - 6);
                let (upd_close_w, _) = measure(lang, dpi, 13, upd_close_box, lang.btn_close());
                check!(
                    upd_close_w <= upd_close_box,
                    "UpdatePrompt btn_close '{}' 超出 96px @{}dpi {:?}: {} > {}",
                    lang.btn_close(),
                    dpi,
                    lang,
                    upd_close_w,
                    upd_close_box
                );

                // 9) 新增貨幣對與換匯對話框：基準/目標標籤 (w=48)、取消 (w=84)、新增 (w=82)、互換 (w=96) 與錯誤提示 (316x20)
                for fx_lbl in [lang.fx_base_label(), lang.fx_quote_label()] {
                    let (lw, _) = measure(lang, dpi, 13, sc(dpi, 48), fx_lbl);
                    check!(
                        lw <= sc(dpi, 48),
                        "FX 標籤 '{}' 超出 48px @{}dpi {:?}: {} > {}",
                        fx_lbl,
                        dpi,
                        lang,
                        lw,
                        sc(dpi, 48)
                    );
                }
                let (cancel_w, _) = measure(lang, dpi, 13, sc(dpi, 84 - 6), lang.btn_cancel());
                check!(
                    cancel_w <= sc(dpi, 84 - 6),
                    "FX 取消鈕超出 84px @{}dpi {:?}: {} > {}",
                    dpi,
                    lang,
                    cancel_w,
                    sc(dpi, 84 - 6)
                );
                let fx_add_box = sc(dpi, 82 - 6);
                let (fx_add_w, _) = measure(lang, dpi, 13, fx_add_box, lang.fx_btn_add());
                check!(
                    fx_add_w <= fx_add_box,
                    "fx_btn_add '{}' 超出 82px @{}dpi {:?}: {} > {}",
                    lang.fx_btn_add(),
                    dpi,
                    lang,
                    fx_add_w,
                    fx_add_box
                );
                let fx_swap_box = sc(dpi, 96 - 6);
                let (fx_swap_w, _) = measure(lang, dpi, 12, fx_swap_box, lang.fx_swap_btn());
                check!(
                    fx_swap_w <= fx_swap_box,
                    "fx_swap_btn '{}' 超出 96px @{}dpi {:?}: {} > {}",
                    lang.fx_swap_btn(),
                    dpi,
                    lang,
                    fx_swap_w,
                    fx_swap_box
                );
                let fx_hint_w = sc(dpi, 316);
                let fx_hint_h = sc(dpi, 20);
                for (hname, hmsg) in [
                    ("fx_err_same_currency", lang.fx_err_same_currency()),
                    ("fx_err_duplicate", lang.fx_err_duplicate()),
                ] {
                    let (hw, hh) = measure(lang, dpi, 12, fx_hint_w, hmsg);
                    check!(
                        hw <= fx_hint_w && hh <= fx_hint_h,
                        "FX 錯誤提示 {} '{}' 超出 316x20 @{}dpi {:?}: {}x{} > {}x{}",
                        hname,
                        hmsg,
                        dpi,
                        lang,
                        hw,
                        hh,
                        fx_hint_w,
                        fx_hint_h
                    );
                }
                // AddFx 常用快速新增標題 (200x20, 12px) 與快捷按鈕 "{b}/{q}" (98x28, 12px)
                let (fp_w, fp_h) = measure(lang, dpi, 12, sc(dpi, 200), lang.fx_popular_pairs());
                check!(
                    fp_w <= sc(dpi, 200) && fp_h <= sc(dpi, 20),
                    "fx_popular_pairs '{}' 超出 200x20 @{}dpi {:?}: {}x{}",
                    lang.fx_popular_pairs(),
                    dpi,
                    lang,
                    fp_w,
                    fp_h
                );
                let fx_quick_box = sc(dpi, 98 - 6);
                for (b, q) in [
                    ("USD", "TWD"),
                    ("JPY", "TWD"),
                    ("CNY", "TWD"),
                    ("EUR", "TWD"),
                    ("KRW", "TWD"),
                    ("USD", "JPY"),
                ] {
                    let lbl = format!("{b}/{q}");
                    let (qw, _) = measure(lang, dpi, 12, fx_quick_box, &lbl);
                    check!(
                        qw <= fx_quick_box,
                        "FX 快捷鈕 '{}' 超出 98px @{}dpi {:?}: {} > {}",
                        lbl,
                        dpi,
                        lang,
                        qw,
                        fx_quick_box
                    );
                }
                // FxConverter 台銀牌告按鈕 (316x28, 12px) 與 ID_FXC_INFO 資訊列 (318x22, 12px)
                let bot_btn_box = sc(dpi, 316 - 6);
                let (bot_w, _) = measure(lang, dpi, 12, bot_btn_box, lang.ctx_fx_open_bot_web());
                check!(
                    bot_w <= bot_btn_box,
                    "ctx_fx_open_bot_web '{}' 超出 316px @{}dpi {:?}: {} > {}",
                    lang.ctx_fx_open_bot_web(),
                    dpi,
                    lang,
                    bot_w,
                    bot_btn_box
                );
                let fxc_info_w = sc(dpi, 318);
                let fxc_info_h = sc(dpi, 22);
                let spot_sample = format!("{} 1 USD = 32.5000 TWD", lang.fx_spot_short());
                for (iname, imsg) in [
                    ("fx_rate_unavailable", lang.fx_rate_unavailable()),
                    ("fx_invalid_amount", lang.fx_invalid_amount()),
                    ("fx_spot_short", spot_sample.as_str()),
                ] {
                    let (iw, ih) = measure(lang, dpi, 12, fxc_info_w, imsg);
                    check!(
                        iw <= fxc_info_w && ih <= fxc_info_h,
                        "ID_FXC_INFO {} '{}' 超出 318x22 @{}dpi {:?}: {}x{} > {}x{}",
                        iname,
                        imsg,
                        dpi,
                        lang,
                        iw,
                        ih,
                        fxc_info_w,
                        fxc_info_h
                    );
                }

                // 9.5) 編輯持股對話框：左側標籤 (92x22) 與底部三按鈕 (w=82)
                let ep_lbl_w = sc(dpi, 92);
                let ep_lbl_h = sc(dpi, 22);
                for (lname, llbl) in [
                    ("label_shares", lang.label_shares()),
                    ("label_avg_cost", lang.label_avg_cost()),
                ] {
                    let (lw, lh) = measure(lang, dpi, 13, ep_lbl_w, llbl);
                    check!(
                        lw <= ep_lbl_w && lh <= ep_lbl_h,
                        "編輯持股標籤 {} '{}' 超出 92x22 @{}dpi {:?}: {}x{} > {}x{}",
                        lname,
                        llbl,
                        dpi,
                        lang,
                        lw,
                        lh,
                        ep_lbl_w,
                        ep_lbl_h
                    );
                }
                let ep_btn_box = sc(dpi, 82 - 6);
                for (bname, blbl) in [
                    ("btn_save", lang.btn_save()),
                    ("btn_clear_pos", lang.btn_clear_pos()),
                    ("btn_cancel", lang.btn_cancel()),
                ] {
                    let (bw, _) = measure(lang, dpi, 13, ep_btn_box, blbl);
                    check!(
                        bw <= ep_btn_box,
                        "編輯持股按鈕 {} '{}' 超出 82px @{}dpi {:?}: {} > {}",
                        bname,
                        blbl,
                        dpi,
                        lang,
                        bw,
                        ep_btn_box
                    );
                }

                // 9.6) 主題訊息框按鈕：確定 / 是 / 否 (w=64, semibold 12px)
                let msg_btn_box = sc(dpi, 64 - 6);
                for (mname, mlbl) in [
                    ("btn_ok", lang.btn_ok()),
                    ("btn_yes", lang.btn_yes()),
                    ("btn_no", lang.btn_no()),
                ] {
                    let (mw, _) = measure_w(lang, dpi, 12, 600, msg_btn_box, mlbl);
                    check!(
                        mw <= msg_btn_box,
                        "主題訊息框按鈕 {} '{}' 超出 64px @{}dpi {:?}: {} > {}",
                        mname,
                        mlbl,
                        dpi,
                        lang,
                        mw,
                        msg_btn_box
                    );
                }

                // 9.7) 大盤指數列與分頁列右側低調迷你開關（浮動 320px 與標準 480px 皆不重疊溢框）
                let toggle_lbl_max = sc(dpi, 48);
                let (tw, _) = measure(lang, dpi, 10, toggle_lbl_max, lang.toggle_market_indices());
                check!(
                    tw <= toggle_lbl_max,
                    "toggle_market_indices '{}' 超出 48px @{}dpi {:?}: {} > {}",
                    lang.toggle_market_indices(),
                    dpi,
                    lang,
                    tw,
                    toggle_lbl_max
                );
                for id in ["^TWII", "^TWOII", "^GSPC", "^IXIC", "^DJI", "^SOX"] {
                    let full_max = sc(dpi, 96);
                    let (fw, _) = measure(lang, dpi, 11, full_max, lang.index_name_full(id));
                    check!(
                        fw <= full_max,
                        "index_name_full({}) '{}' 超出 96px @{}dpi {:?}: {} > {}",
                        id,
                        lang.index_name_full(id),
                        dpi,
                        lang,
                        fw,
                        full_max
                    );
                    let short_max = sc(dpi, 46);
                    let (sw, _) = measure(lang, dpi, 10, short_max, lang.index_name_short(id));
                    check!(
                        sw <= short_max,
                        "index_name_short({}) '{}' 超出 46px @{}dpi {:?}: {} > {}",
                        id,
                        lang.index_name_short(id),
                        dpi,
                        lang,
                        sw,
                        short_max
                    );
                }

                // 10) 個股詳情視窗：窄視窗下無持股提示折行高度 <= 90，精簡持倉金額可放入最小欄值寬
                let (_, nph) = measure(lang, dpi, 11, sc(dpi, 225), lang.no_position_hint());
                check!(
                    nph <= sc(dpi, 90),
                    "detail no_position_hint 折行溢高 @{}dpi {:?}",
                    dpi,
                    lang
                );
                let compact_sample = format!(
                    "+{}",
                    crate::win32_util::format_compact_amount(138_250_000.0, lang)
                );
                let (cw, _) = measure_w(lang, dpi, 10, 700, sc(dpi, 80), &compact_sample);
                check!(
                    cw <= sc(dpi, 68),
                    "detail 精簡大額損益 '{}' 過寬 @{}dpi {:?}: {}",
                    compact_sample,
                    dpi,
                    lang,
                    cw
                );

                // 10b) 設定 → 關於「作者的話」動態高度須完整容納文字 + 上下內距（無卷軸）
                let author_h_l = super::settings::measure_about_author_height_l(lang, dpi);
                let author_text_w = sc(dpi, 408) - sc(dpi, 16) - 4;
                let (_, author_text_h) =
                    measure(lang, dpi, 12, author_text_w, lang.about_author_body());
                let author_inner_h = sc(dpi, author_h_l) - sc(dpi, 10) - 2;
                check!(
                    author_text_h <= author_inner_h,
                    "about_author_body 溢高 @{}dpi {:?}: text={} > inner={} (h_l={})",
                    dpi,
                    lang,
                    author_text_h,
                    author_inner_h,
                    author_h_l
                );
            }
        }
        assert!(errs.is_empty(), "LAYOUT FAILURES:\n{}", errs.join("\n"));

        // 11) 鍵盤提示：標準預設左側可用寬約 368 邏輯，驗證各語系/解析度可容納
        for &dpi in &dpis {
            let left_avail = sc(dpi, 368);
            for &lang in &langs {
                let (w, _) = measure(lang, dpi, 12, left_avail, lang.hint_keyboard());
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
                let (w1, _) = measure(lang, dpi, 13, preview_w, &line1);
                let (w2, _) = measure(lang, dpi, 13, preview_w, &line2);
                let (_, h) = measure(lang, dpi, 13, preview_w, &two_line);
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
            ("UpdatePrompt", 370, 122, 352, 106),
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
        let long_save_err = "A long filesystem permission / sharing violation error from Windows CreateFileW / ReplaceFileW\r\nLine 2: Access is denied (os error 5) while writing encrypted config.dat.tmp";
        let mut cases: Vec<(Lang, String)> = Vec::new();
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            cases.push((lang, lang.save_failed_msg("disk full")));
            cases.push((lang, lang.save_failed_msg(long_save_err)));
            cases.push((lang, lang.config_read_failed_msg().to_string()));
            cases.push((
                lang,
                lang.config_corrupted_backed_up_msg("config.dat.corrupt.20261226-120000"),
            ));
            cases.push((lang, lang.config_corrupted_unbacked_msg().to_string()));
        }
        for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
            let scale = dpi as f32 / 96.0;
            // text_avail = 380 - 16*2 - 40 - 12（邏輯）→ 實體
            let avail = ((380.0 - 32.0 - 40.0 - 12.0) * scale).round() as i32;
            for (lang, body) in &cases {
                let h = wrap_height(*lang, dpi, 13, avail, body);
                let logical = h as f32 / scale;
                assert!(
                    logical >= 13.0,
                    "msgbox body 過矮 @{}dpi {:?}: 邏輯高 {} < 13",
                    dpi,
                    lang,
                    logical
                );
                assert!(
                    logical <= 240.0,
                    "msgbox body 過高 @{}dpi {:?}: 邏輯高 {} > 240（對話框會超出螢幕）",
                    dpi,
                    lang,
                    logical
                );
            }
        }
    }

    /// 超長錯誤訊息（如 OS 長路徑／權限錯誤）於矮工作區須被夾限並改為可捲動，
    /// 確保對話框不超出工作區且底部按鈕仍可見；一般短訊息維持原本靜態版面。
    #[test]
    fn themed_msgbox_layout_clamps_long_body_to_work_area() {
        for &dpi in &[96u32, 120, 168, 192, 240, 288] {
            let work_area_h = 700;
            let layout = compute_themed_message_layout(dpi, work_area_h, 1200);
            assert!(layout.body_scrollable, "極長訊息應改為可捲動 @{}dpi", dpi);
            assert_eq!(layout.body_h_l, layout.body_area_h_l);
            assert!(layout.body_area_h_l >= MSG_ICON_W_L);
            assert!(
                layout.outer_h <= work_area_h - sc(dpi, 16),
                "對話框外框應夾限於工作區 @{}dpi: {} > {}",
                dpi,
                layout.outer_h,
                work_area_h - sc(dpi, 16)
            );
            let btn_bottom_px = sc(dpi, layout.buttons_y_l + MSG_BTN_H_L);
            let client_h_px = sc(dpi, layout.client_h_l);
            assert!(
                btn_bottom_px <= client_h_px,
                "按鈕底部超出客戶區 @{}dpi: {} > {}",
                dpi,
                btn_bottom_px,
                client_h_px
            );
        }

        let normal = compute_themed_message_layout(96, 1080, MSG_MIN_BODY_H_L);
        assert!(!normal.body_scrollable);
        assert_eq!(normal.body_h_l, MSG_MIN_BODY_H_L);
        assert_eq!(normal.body_area_h_l, MSG_ICON_W_L);
    }

    #[test]
    fn themed_msgbox_command_ignores_edit_notifications_and_normalizes_newlines() {
        // 可捲動唯讀 EDIT 控制項（id = 0 或非 0 通知碼如 EN_SETFOCUS = 0x0100）不得關閉訊息框
        assert_eq!(resolve_msgbox_command(MsgKind::Warn, 0, 0x0100), None);
        assert_eq!(resolve_msgbox_command(MsgKind::Confirm, 0, 0x0200), None);
        assert_eq!(resolve_msgbox_command(MsgKind::Warn, 0, 0), None);
        assert_eq!(
            resolve_msgbox_command(MsgKind::Warn, ID_MSG_OK, 0x0100),
            None
        );

        // 按鈕點擊與 Esc 快捷鍵（notify == 0）應回傳正確結果
        assert_eq!(
            resolve_msgbox_command(MsgKind::Warn, ID_MSG_OK, 0),
            Some(MsgResult::Ok)
        );
        assert_eq!(
            resolve_msgbox_command(MsgKind::Warn, IDCANCEL, 0),
            Some(MsgResult::Ok)
        );
        assert_eq!(
            resolve_msgbox_command(MsgKind::Confirm, ID_MSG_YES, 0),
            Some(MsgResult::Yes)
        );
        assert_eq!(
            resolve_msgbox_command(MsgKind::Confirm, ID_MSG_NO, 0),
            Some(MsgResult::No)
        );
        assert_eq!(
            resolve_msgbox_command(MsgKind::Confirm, IDCANCEL, 0),
            Some(MsgResult::No)
        );

        assert_eq!(normalize_edit_newlines("a\nb\r\nc"), "a\r\nb\r\nc");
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
            let body_h_phys = wrap_height(
                Lang::ZhTw,
                dpi,
                13,
                s(text_avail_l),
                "此股票已在自選股清單中",
            );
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

    #[test]
    fn error_detail_layout_fits_compact_and_high_dpi_work_areas() {
        for &(dpi, wa_h) in &[
            (96, 720),
            (144, 720),
            (192, 720),
            (192, 984),
            (240, 984),
            (288, 984),
            (288, 1340),
        ] {
            let l = compute_error_detail_layout(dpi, wa_h);
            assert!(
                l.outer_h <= wa_h - sc(dpi, 16),
                "dpi={dpi} wa_h={wa_h}: outer_h ({}) > safe ({})",
                l.outer_h,
                wa_h - sc(dpi, 16)
            );
            assert!(l.scroll_h_l >= ED_MIN_EDIT_H);
            assert!(ED_EDIT_Y + l.scroll_h_l < l.btn_y_l);
            assert!(l.btn_y_l + ED_BTN_H < l.client_h_l);
        }
    }
}
