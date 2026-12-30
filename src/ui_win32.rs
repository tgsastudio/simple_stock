//! 純 Windows 原生 Win32 GDI 精修即時看盤主視窗
//! 特點：
//! - 零 OpenGL 驅動與零內嵌字型緩衝，專用記憶體僅約 6–12 MB（降幅 >90%）
//! - 雙緩衝（Double Buffering）GDI 繪製，視覺配色、卡片層次與圓角對齊原 egui 設計
//! - 完整支援懸停回饋、手型游標、細緻捲軸、標準／浮動雙視窗模式、拖曳排序、持股收益與螢幕邊界保護

use crate::config::{
    AppConfig, ConfigLoadIssue, FxPair, Market, MarketFilter, StockItem, ViewMode, WindowRect,
    market_indices,
};
use crate::detail_window::{
    DetailPosSaveSyncReq, WM_APP_DETAIL_POS_SAVE_SYNC, close_all_detail_windows,
    focus_active_edit_or_detail_modal_for_key, notify_detail_windows_config_changed,
    notify_detail_windows_periods_changed, open_index_detail_window, open_stock_detail_window,
    try_acquire_pos_edit, update_detail_windows_config_snapshot,
};
use crate::dialogs::{
    open_add_fx_dialog, open_add_stock_dialog, open_edit_position_dialog_with_save,
    open_error_detail_dialog, open_fx_converter_dialog, open_settings_dialog,
    open_update_prompt_dialog, show_save_failed_alert,
};
use crate::gdi_util::{BackBuffer, scale_px};
use crate::i18n::{Lang, QuoteError, SaveError, UpdateError, resolve_lang};
use crate::market_hours::{MarketPeriodSnapshot, MarketPhase};
use crate::quote::{FxQuoteData, QuoteData, format_fx_change, format_fx_rate};
use crate::updater::{
    UpdateCheckResult, check_for_updates, is_microsoft_store_package, should_auto_check_update,
};
use crate::win32_util::{
    apply_dark_title_bar, draw_text_fit, font_bold_for_lang, font_regular_for_lang,
    font_semibold_for_lang, format_compact_amount, format_number, format_shares, load_app_icon,
    measure_text_width_gdi, monitor_work_area, open_url_in_browser, rgb, set_prevent_sleep,
    to_wide, virtual_screen_bounds,
};
use crate::worker::{QuoteWorker, WM_APP_WORKER_EVENT, WorkerCommand, WorkerEvent, WorkerStatus};
use chrono::{Local, Utc};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DT_CALCRECT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK,
    DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect, GetStockObject, HDC, HFONT,
    IntersectClipRect, InvalidateRect, LineTo, MoveToEx, NULL_BRUSH, PAINTSTRUCT, PS_SOLID,
    RestoreDC, RoundRect, SRCCOPY, SaveDC, SelectObject, SetBkMode, SetTextColor, SetWindowRgn,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    IsWindowEnabled, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_BACK, VK_DELETE, VK_DOWN, VK_E, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GWL_STYLE, GWLP_USERDATA,
    GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowLongW, GetWindowRect,
    HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, IsWindow, IsZoomed, KillTimer, LWA_ALPHA, LoadCursorW, MF_SEPARATOR,
    MF_STRING, MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SIZE_MINIMIZED,
    SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
    SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    SetWindowLongW, SetWindowPos, ShowWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_ENABLE, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCDESTROY, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

mod draw;
mod paint;
mod wndproc;

use self::draw::*;
use self::wndproc::main_wndproc;

const WM_APP_AUTO_UPDATE: u32 = WM_APP + 2;
const WM_ACTIVATE: u32 = 0x0006;
const WM_SETFOCUS: u32 = 0x0007;
const WM_KILLFOCUS: u32 = 0x0008;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_NCHITTEST: u32 = 0x0084;

// Win32 非客戶區命中碼（供浮動模式自訂縮放邊緣使用）
const HTCLIENT: u32 = 1;
const HTLEFT: u32 = 10;
const HTRIGHT: u32 = 11;
const HTTOP: u32 = 12;
const HTTOPLEFT: u32 = 13;
const HTTOPRIGHT: u32 = 14;
const HTBOTTOM: u32 = 15;
const HTBOTTOMLEFT: u32 = 16;
const HTBOTTOMRIGHT: u32 = 17;

/// 浮動（無邊框 WS_POPUP）模式下，依游標是否落在視窗邊緣回傳對應的命中碼，
/// 讓系統接管縮放；不在邊緣則回傳 `HTCLIENT` 維持一般客戶區操作。
unsafe fn floating_resize_code(hwnd: HWND, x: i32, y: i32, border: i32) -> u32 {
    let mut wr: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut wr) } == 0 {
        return HTCLIENT;
    }
    let l = x <= wr.left + border;
    let r = x >= wr.right - border;
    let t = y <= wr.top + border;
    let b = y >= wr.bottom - border;
    match (l, r, t, b) {
        (true, false, true, false) => HTTOPLEFT,
        (true, false, false, true) => HTBOTTOMLEFT,
        (false, true, true, false) => HTTOPRIGHT,
        (false, true, false, true) => HTBOTTOMRIGHT,
        (true, false, false, false) => HTLEFT,
        (false, true, false, false) => HTRIGHT,
        (false, false, true, false) => HTTOP,
        (false, false, false, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

/// 計算指定市場（台股或美股）的總未實現損益與報酬率，完整防範 NaN / Inf / 0 價 / -0.0 等例外
fn compute_market_total_pnl(
    watchlist: &[crate::config::StockItem],
    quotes: &HashMap<String, QuoteData>,
    market: Market,
) -> Option<(f64, f64)> {
    let mut total_cost = 0.0f64;
    let mut total_val = 0.0f64;
    for item in watchlist {
        if item.market != market || !item.has_position() {
            continue;
        }
        if !item.shares.is_finite() || !item.avg_cost.is_finite() {
            continue;
        }
        let Some(q) = quotes.get(&item.key()) else {
            continue;
        };
        if !q.price.is_finite() || q.price <= 0.0 {
            continue;
        }
        let cost = item.shares * item.avg_cost;
        let val = item.shares * q.price;
        if !cost.is_finite() || cost <= 0.0 || !val.is_finite() || val <= 0.0 {
            continue;
        }
        let next_cost = total_cost + cost;
        let next_val = total_val + val;
        if next_cost.is_finite() && next_val.is_finite() {
            total_cost = next_cost;
            total_val = next_val;
        }
    }
    if !total_cost.is_finite() || total_cost <= 0.0 || !total_val.is_finite() {
        return None;
    }
    let raw_profit = total_val - total_cost;
    let raw_pct = (raw_profit / total_cost) * 100.0;
    if !raw_profit.is_finite() || !raw_pct.is_finite() {
        return None;
    }
    let profit = if raw_profit.abs() < 1e-9 {
        0.0
    } else {
        raw_profit
    };
    let pct = if raw_pct.abs() < 1e-6 { 0.0 } else { raw_pct };
    Some((profit, pct))
}

/// 將已儲存的視窗座標套用指定虛擬螢幕邊界保護（容許 Windows DWM 隱形邊框負座標）
fn resolve_window_pos_in_bounds(
    saved: &WindowRect,
    (vx, vy, vw, vh): (i32, i32, i32, i32),
) -> (i32, i32) {
    let px = saved.x.round() as i32;
    let py = saved.y.round() as i32;
    let in_bounds = px >= vx - 60 && px <= vx + vw - 80 && py >= vy - 40 && py <= vy + vh - 60;
    if in_bounds {
        (px, py)
    } else {
        let max_x = (vx + vw - 160).max(vx);
        let max_y = (vy + vh - 120).max(vy);
        (px.clamp(vx, max_x), py.clamp(vy, max_y))
    }
}

/// 將已儲存的視窗座標套用虛擬螢幕邊界保護（容許 Windows DWM 隱形邊框負座標）
fn resolve_window_pos(saved: &WindowRect) -> (i32, i32) {
    resolve_window_pos_in_bounds(saved, virtual_screen_bounds())
}

// 右鍵選單指令 ID
const CMD_CTX_EDIT: u32 = 1001;
const CMD_CTX_DELETE: u32 = 1005;

// ── 鍵盤無障礙純邏輯 helper（抽離以便單元測試，避免在 WNDPROC 內難以驗證）──

fn norm_zero_pct(pct: f64) -> f64 {
    crate::win32_util::norm_zero_pct(pct)
}

/// 計算 ↑/↓ 後的鍵盤焦點索引（以 visible_indices() 的 nth 表示）。
/// len==0（空清單）→ None；首次按鍵（cur=None）→ ↑ 取最後、↓ 取第一。
fn next_kbd_focus(cur: Option<usize>, len: usize, up: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match cur {
        None => {
            if up {
                len - 1
            } else {
                0
            }
        }
        Some(i) => {
            if up {
                i.min(len - 1).saturating_sub(1)
            } else {
                (i + 1).min(len - 1)
            }
        }
    })
}

/// 在長度 len 的清單中，向後/向前循環後的索引（←→ 切換分頁用）。
fn cycled_index(cur: usize, len: usize, backward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let cur = cur % len;
    if backward {
        (cur + len - 1) % len
    } else {
        (cur + 1) % len
    }
}

/// 是否於狀態列左側顯示鍵盤提示（唯讀、有錯誤、無焦點時不顯示）。
fn should_show_kbd_hint(config_readonly: bool, has_error: bool, has_focus: bool) -> bool {
    !config_readonly && !has_error && has_focus
}

/// 無有效持倉報價時的提示文案：區分「已設定持股但無報價」與「尚未設定持股」。
fn summary_hint(has_position: bool, lang: Lang) -> &'static str {
    if has_position {
        lang.hint_no_quote_yet()
    } else {
        lang.hint_no_position_summary()
    }
}

/// 依交換前後的可見索引陣列將舊 `watchlist` 索引映射至新槽位對應的索引。
fn remap_visible_slot_index(idx: usize, old_visible: &[usize], new_visible: &[usize]) -> usize {
    old_visible
        .iter()
        .position(|&v| v == idx)
        .and_then(|slot| new_visible.get(slot).copied())
        .unwrap_or(idx)
}

#[derive(Clone, Copy)]
enum HitRemapKind {
    Stock,
    Fx,
}

fn remap_hit_rects_for_kind(
    hits: &mut [HitRect],
    old_visible: &[usize],
    new_visible: &[usize],
    kind: HitRemapKind,
) {
    for hit in hits {
        hit.target = match (kind, hit.target) {
            (HitRemapKind::Stock, HitTarget::StockCard(i)) => {
                HitTarget::StockCard(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (HitRemapKind::Stock, HitTarget::DragHandle(i)) => {
                HitTarget::DragHandle(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (HitRemapKind::Stock, HitTarget::OpenQuote(i)) => {
                HitTarget::OpenQuote(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (HitRemapKind::Stock, HitTarget::EditPos(i)) => {
                HitTarget::EditPos(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (HitRemapKind::Fx, HitTarget::FxCard(i)) => {
                HitTarget::FxCard(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (HitRemapKind::Fx, HitTarget::FxDragHandle(i)) => {
                HitTarget::FxDragHandle(remap_visible_slot_index(i, old_visible, new_visible))
            }
            (_, other) => other,
        };
    }
}

/// 依新舊可見索引槽位映射更新命中區切片中所有股票相關目標（卡片、拖曳把手、查價、編輯持股）
fn remap_hit_rects_indices(hits: &mut [HitRect], old_visible: &[usize], new_visible: &[usize]) {
    remap_hit_rects_for_kind(hits, old_visible, new_visible, HitRemapKind::Stock);
}

/// 依新舊可見索引槽位映射更新命中區切片中所有匯率相關目標（卡片、拖曳把手）
fn remap_fx_hit_rects_indices(hits: &mut [HitRect], old_visible: &[usize], new_visible: &[usize]) {
    remap_hit_rects_for_kind(hits, old_visible, new_visible, HitRemapKind::Fx);
}

/// 計算清單區下緣座標，確保不低於 `list_top` 且不覆蓋底部狀態列與預留邊距
fn compute_list_bottom(height: i32, bottom_bar_h: i32, bottom_gap: i32, list_top: i32) -> i32 {
    (height - bottom_bar_h - bottom_gap).max(list_top)
}

/// 判斷目前是否應防止系統與螢幕進入休眠（僅標準模式、已聚焦且未最小化時啟用）
fn should_prevent_sleep(view_mode: ViewMode, is_focused: bool, minimized: bool) -> bool {
    view_mode == ViewMode::Standard && is_focused && !minimized
}

/// 判斷底部狀態列是否應顯示（標準模式一律顯示；浮動模式僅於有錯誤或唯讀防護時顯示）
fn should_show_bottom_bar(mode: ViewMode, has_error: bool, skip_save_on_unbacked: bool) -> bool {
    mode != ViewMode::FloatingWidget || has_error || skip_save_on_unbacked
}

/// 主視窗底部狀態列可顯示的錯誤類型（報價網路／解析錯誤或設定檔寫入錯誤）
#[derive(Debug, Clone)]
enum AppError {
    Quote(QuoteError),
    Save(SaveError),
}

impl AppError {
    fn summary(&self, lang: Lang) -> String {
        match self {
            Self::Quote(err) => err.summary(lang),
            Self::Save(err) => err.describe(lang),
        }
    }

    fn diagnostic(&self, lang: Lang) -> String {
        match self {
            Self::Quote(err) => err.diagnostic(lang),
            Self::Save(err) => err.describe(lang),
        }
    }

    #[cfg(test)]
    fn quote_kind(&self) -> Option<crate::i18n::QuoteErrorKind> {
        match self {
            Self::Quote(err) => Some(err.kind),
            Self::Save(_) => None,
        }
    }
}

/// 視窗關閉時執行一次寫檔重試（失敗後短暫等待 50ms 再試一次），失敗亦不阻擋關閉流程
fn try_save_once_with_retry<F>(mut save_fn: F) -> Result<(), SaveError>
where
    F: FnMut() -> Result<(), SaveError>,
{
    match save_fn() {
        Ok(()) => Ok(()),
        Err(_) => {
            thread::sleep(std::time::Duration::from_millis(50));
            save_fn()
        }
    }
}

/// 執行非關鍵設定的 best-effort 寫檔並更新 `last_error`；回傳是否變更了錯誤顯示狀態
fn try_save_best_effort_into(config: &AppConfig, last_error: &mut Option<AppError>) -> bool {
    match config.try_save() {
        Ok(()) => {
            if matches!(last_error, Some(AppError::Save(_))) {
                *last_error = None;
                true
            } else {
                false
            }
        }
        Err(err) => {
            *last_error = Some(AppError::Save(err));
            true
        }
    }
}

/// 僅清除報價錯誤，保留未解決的設定存檔錯誤
fn clear_quote_error_on_refresh(last_error: &mut Option<AppError>) {
    if matches!(last_error, Some(AppError::Quote(_))) {
        *last_error = None;
    }
}

/// 套用背景 Worker 狀態更新；於成功更新或休市待機時清除最近報價錯誤（保留未解決的設定存檔錯誤）
fn apply_worker_status_event(
    worker_status: &mut WorkerStatus,
    last_error: &mut Option<AppError>,
    status: WorkerStatus,
) {
    *worker_status = status;
    if matches!(status, WorkerStatus::Updated | WorkerStatus::IdleClosed) {
        clear_quote_error_on_refresh(last_error);
    }
}

/// 套用背景 Worker 錯誤事件；若處於初始化或更新中則轉為 `Updated` 並記錄錯誤（不覆蓋未解決的設定存檔錯誤）
fn apply_worker_error_event(
    worker_status: &mut WorkerStatus,
    last_error: &mut Option<AppError>,
    err: QuoteError,
) {
    if !matches!(*last_error, Some(AppError::Save(_))) {
        *last_error = Some(AppError::Quote(err));
    }
    if matches!(
        *worker_status,
        WorkerStatus::Updating | WorkerStatus::Initializing
    ) {
        *worker_status = WorkerStatus::Updated;
    }
}

// 匯率卡片右鍵選單指令 ID
const CMD_FX_CTX_WEB: u32 = 1102;
const CMD_FX_CTX_DELETE: u32 = 1106;

/// 畫面上可互動元件的命中目標
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitTarget {
    DragTitle,
    Mode(ViewMode),
    TogglePin,
    Refresh,
    AddStock,
    Settings,
    CloseApp,
    Filter(MarketFilter),
    ToggleMarketIndices,
    MarketIndex(usize),
    DragHandle(usize),
    EditPos(usize),
    OpenQuote(usize),
    StockCard(usize),
    FxConverterBar,
    FxDragHandle(usize),
    FxCard(usize),
    /// 底部狀態列錯誤訊息（點擊開啟錯誤詳情）
    ErrorDetail,
}

impl HitTarget {
    fn is_button(self) -> bool {
        !matches!(
            self,
            HitTarget::DragTitle | HitTarget::StockCard(_) | HitTarget::FxCard(_)
        )
    }
}

struct HitRect {
    rect: RECT,
    target: HitTarget,
}

/// 依視窗 DPI 與語系快取的 GDI ClearType 字型組合
struct FontSet {
    title: HFONT,
    symbol: HFONT,
    name: HFONT,
    price: HFONT,
    body: HFONT,
    small: HFONT,
    small_bold: HFONT,
    xs: HFONT,
    xs_bold: HFONT,
    badge: HFONT,
    dpi: u32,
    lang: Lang,
}

impl FontSet {
    fn new(dpi: u32, lang: Lang) -> Self {
        let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        Self {
            title: font_bold_for_lang(lang, s(15)),
            symbol: font_semibold_for_lang(lang, s(12)),
            name: font_bold_for_lang(lang, s(13)),
            price: font_bold_for_lang(lang, s(16)),
            body: font_regular_for_lang(lang, s(13)),
            small: font_regular_for_lang(lang, s(12)),
            small_bold: font_bold_for_lang(lang, s(12)),
            xs: font_regular_for_lang(lang, s(10)),
            xs_bold: font_bold_for_lang(lang, s(10)),
            badge: font_bold_for_lang(lang, s(10)),
            dpi,
            lang,
        }
    }

    fn destroy(&mut self) {
        unsafe {
            for h in [
                &mut self.title,
                &mut self.symbol,
                &mut self.name,
                &mut self.price,
                &mut self.body,
                &mut self.small,
                &mut self.small_bold,
                &mut self.xs,
                &mut self.xs_bold,
                &mut self.badge,
            ] {
                if !(*h).is_null() {
                    DeleteObject(*h as _);
                    *h = ptr::null_mut();
                }
            }
        }
    }
}

impl Drop for FontSet {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// 主視窗狀態與渲染控制器
struct AppState {
    hwnd: HWND,
    config: AppConfig,
    quotes: HashMap<String, QuoteData>,
    indices: HashMap<String, QuoteData>,
    fx_quotes: HashMap<String, FxQuoteData>,
    worker: Option<QuoteWorker>,
    worker_status: WorkerStatus,
    last_error: Option<AppError>,
    last_updated_hms: Option<String>,
    market_periods: MarketPeriodSnapshot,
    update_rx: Option<Receiver<Result<UpdateCheckResult, UpdateError>>>,
    pending_auto_update: Option<(String, String)>,
    fonts: FontSet,
    backbuf: BackBuffer,

    // 捲動、懸停與拖曳排序狀態
    scroll_y: i32,
    max_scroll: i32,
    hits: Vec<HitRect>,
    hover_target: Option<HitTarget>,
    hover_card: Option<usize>,
    dragging_idx: Option<usize>,
    dragging_fx_idx: Option<usize>,
    drag_dirty: bool,
    drag_prev_cfg: Option<AppConfig>,
    tracking_mouse: bool,
    last_minimized: bool,
    is_focused: bool,
    preventing_sleep: bool,
    suppress_geometry_until: Option<std::time::Instant>,

    // 鍵盤無障礙焦點（以 visible_indices() 的 nth 表示，滑鼠操作時設為 None）
    kbd_focus: Option<usize>,
    /// 由 paint() 快取目前可見股票卡矩形（依 visible 索引順序），供鍵盤捲動定位
    kbd_cards: Vec<RECT>,
    /// 由 paint() 快取清單可視範圍 (list_top, list_bottom)
    kbd_view: (i32, i32),
}

/// `paint()` 繪製主畫面時共用的環境（雙緩衝 DC、視窗尺寸、調色盤與版面狀態）
struct PaintCtx {
    mem_dc: HDC,
    width: i32,
    height: i32,
    dark: bool,
    bg_col: u32,
    card_col: u32,
    card_hover: u32,
    card_border: u32,
    divider_col: u32,
    text_primary: u32,
    text_muted: u32,
    pill_active: u32,
    pill_hover: u32,
    pill_idle: u32,
    tw_badge_bg: u32,
    tw_badge_fg: u32,
    us_badge_bg: u32,
    us_badge_fg: u32,
    accent_blue: u32,
    pad: i32,
    mode: ViewMode,
    is_compact: bool,
    lang: Lang,
    hover_target: Option<HitTarget>,
}

/// 將卡片內命中矩形裁剪至清單可視範圍後加入命中清單
fn push_clipped_hit(
    hits: &mut Vec<HitRect>,
    r: RECT,
    clip_top: i32,
    clip_bottom: i32,
    target: HitTarget,
) {
    let top = r.top.max(clip_top);
    let bottom = r.bottom.min(clip_bottom);
    if bottom > top && r.right > r.left {
        hits.push(HitRect {
            rect: RECT {
                left: r.left,
                top,
                right: r.right,
                bottom,
            },
            target,
        });
    }
}

impl AppState {
    fn lang(&self) -> Lang {
        resolve_lang(self.config.language)
    }

    /// 邏輯像素換算為實體 DPI 像素
    fn sc(&self, px: i32) -> i32 {
        scale_px(self.fonts.dpi, px)
    }

    fn card_height(&self, is_compact: bool, has_pnl: bool) -> i32 {
        self.sc(if is_compact {
            if has_pnl { 72 } else { 48 }
        } else if has_pnl {
            78
        } else {
            54
        })
    }

    /// 非關鍵 UI 狀態（視窗幾何、分頁、檢查更新時間戳、股票名稱同步）的 best-effort 存檔；
    /// 失敗時寫入 `last_error` 並回傳 `true` 以提示重繪，成功時清除先前殘留的存檔錯誤
    fn try_save_best_effort(&mut self) -> bool {
        try_save_best_effort_into(&self.config, &mut self.last_error)
    }

    fn save_and_sync(&mut self) {
        let _ = self.try_save_best_effort();
        if let Some(w) = &self.worker {
            let _ = w.tx.send(WorkerCommand::UpdateConfig(self.config.clone()));
        }
        update_detail_windows_config_snapshot(&self.config);
    }

    /// 交易式寫入設定檔：成功則同步給背景 Worker 與詳情子視窗，失敗則立即回滾為 `prev_cfg` 並回傳錯誤訊息
    fn try_save_and_sync_or_rollback(&mut self, prev_cfg: AppConfig) -> Result<(), (Lang, String)> {
        match self.config.try_save() {
            Ok(()) => {
                if matches!(self.last_error, Some(AppError::Save(_))) {
                    self.last_error = None;
                }
                if let Some(w) = &self.worker {
                    let _ = w.tx.send(WorkerCommand::UpdateConfig(self.config.clone()));
                }
                notify_detail_windows_config_changed(&self.config);
                Ok(())
            }
            Err(save_err) => {
                self.config = prev_cfg;
                let lang = self.lang();
                Err((lang, save_err.describe(lang)))
            }
        }
    }

    fn prune_stale_caches(&mut self) {
        let valid_stocks: HashSet<String> = self.config.watchlist.iter().map(|i| i.key()).collect();
        self.quotes.retain(|k, _| valid_stocks.contains(k));
        self.quotes.shrink_to_fit();

        let valid_fx: HashSet<String> = self.config.fx_watchlist.iter().map(|p| p.key()).collect();
        self.fx_quotes.retain(|k, _| valid_fx.contains(k));
        self.fx_quotes.shrink_to_fit();
    }

    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    fn clear_hits_and_hover(&mut self) {
        self.hits.clear();
        self.hover_card = None;
        self.hover_target = None;
    }

    /// 結束拖曳排序狀態；若拖曳期間有實際調整順序，於此時一次性交易式存檔並同步（失敗則回滾）
    fn end_drag(&mut self) -> Option<(Lang, String)> {
        let was_dragging = self.dragging_idx.is_some() || self.dragging_fx_idx.is_some();
        let prev_cfg = self.drag_prev_cfg.take();
        self.dragging_idx = None;
        self.dragging_fx_idx = None;
        let err = if self.drag_dirty {
            self.drag_dirty = false;
            let res =
                self.try_save_and_sync_or_rollback(prev_cfg.unwrap_or_else(|| self.config.clone()));
            if res.is_err() {
                self.clear_hits_and_hover();
            }
            res.err()
        } else {
            None
        };
        if was_dragging {
            self.repaint();
        }
        err
    }

    /// 取消進行中的拖曳排序並還原拖曳前順序；若有取消回傳 `true`（呼叫端須於釋放 `RefCell` 借用後再呼叫 `ReleaseCapture`）
    fn cancel_drag(&mut self) -> bool {
        if self.dragging_idx.is_none() && self.dragging_fx_idx.is_none() {
            return false;
        }
        self.dragging_idx = None;
        self.dragging_fx_idx = None;
        self.drag_dirty = false;
        if let Some(prev) = self.drag_prev_cfg.take() {
            self.config = prev;
            self.clear_hits_and_hover();
        }
        self.repaint();
        true
    }

    fn stock_delete_info(&self, idx: usize) -> Option<(String, String, String, bool)> {
        let item = self.config.watchlist.get(idx)?;
        let key = item.key();
        let name = self
            .quotes
            .get(&key)
            .map(|q| q.display_name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&item.name)
            .to_string();
        Some((key, item.symbol.clone(), name, item.has_position()))
    }

    /// 僅在「標準模式且視窗為聚焦（未最小化）狀態」下防止電腦與螢幕進入休眠
    fn sync_keep_awake(&mut self) {
        let should_prevent =
            should_prevent_sleep(self.config.view_mode, self.is_focused, self.last_minimized);
        if should_prevent != self.preventing_sleep {
            self.preventing_sleep = should_prevent;
            set_prevent_sleep(should_prevent);
        }
    }

    /// 計算指定邏輯客戶區尺寸對應的實際外框大小（含標題列與邊框）
    fn outer_size_for_client(&self, logical_w: f32, logical_h: f32, style: u32) -> (i32, i32) {
        let mut r = RECT {
            left: 0,
            top: 0,
            right: self.sc(logical_w.round() as i32),
            bottom: self.sc(logical_h.round() as i32),
        };
        unsafe {
            AdjustWindowRectExForDpi(&mut r, style, 0, WS_EX_LAYERED, self.fonts.dpi);
        }
        (r.right - r.left, r.bottom - r.top)
    }

    /// 記錄目前可視螢幕內的視窗幾何位置與邏輯尺寸
    fn capture_geometry(&mut self) {
        if self
            .suppress_geometry_until
            .is_some_and(|until| std::time::Instant::now() < until)
        {
            return;
        }
        if self.last_minimized || unsafe { IsZoomed(self.hwnd) != 0 } {
            return;
        }
        unsafe {
            let mut out_r: RECT = std::mem::zeroed();
            let mut in_r: RECT = std::mem::zeroed();
            if GetWindowRect(self.hwnd, &mut out_r) != 0 && GetClientRect(self.hwnd, &mut in_r) != 0
            {
                let (vx, vy, vw, vh) = virtual_screen_bounds();
                let scale = self.fonts.dpi as f32 / 96.0;
                let w = (in_r.right - in_r.left) as f32 / scale;
                let h = (in_r.bottom - in_r.top) as f32 / scale;
                let x = out_r.left;
                let y = out_r.top;
                let min_w = match self.config.view_mode {
                    ViewMode::Standard => 300.0,
                    ViewMode::FloatingWidget => 260.0,
                };
                if w >= min_w
                    && h >= 180.0
                    && x >= vx - 60
                    && x <= vx + vw - 80
                    && y >= vy - 40
                    && y <= vy + vh - 60
                {
                    self.config.set_window_rect_for(
                        self.config.view_mode,
                        WindowRect {
                            x: x as f32,
                            y: y as f32,
                            width: w,
                            height: h,
                        },
                    );
                }
            }
        }
    }

    fn drain_worker_events(&mut self) {
        let Some(w) = &self.worker else {
            return;
        };
        let mut dirty = false;
        while let Ok(evt) = w.rx.try_recv() {
            dirty = true;
            match evt {
                WorkerEvent::QuotesUpdated(map) => {
                    if !map.is_empty() {
                        self.last_updated_hms = Some(Local::now().format("%H:%M:%S").to_string());
                    }
                    let mut name_updated = false;
                    for (k, mut q) in map {
                        if let Some(item) = self.config.watchlist.iter_mut().find(|i| i.key() == k)
                        {
                            if item.should_sync_quote_name(&q.display_name) {
                                item.name = q.display_name.trim().to_string();
                                name_updated = true;
                            }
                            strip_main_window_intraday_points(&mut q);
                            self.quotes.insert(k, q);
                        }
                    }
                    if matches!(self.last_error, Some(AppError::Quote(_))) {
                        self.last_error = None;
                    }
                    if name_updated {
                        let _ = try_save_best_effort_into(&self.config, &mut self.last_error);
                    }
                }
                WorkerEvent::FxUpdated(quotes) => {
                    if !quotes.is_empty() {
                        self.last_updated_hms = Some(Local::now().format("%H:%M:%S").to_string());
                    }
                    for (k, q) in quotes {
                        if self.config.fx_watchlist.iter().any(|p| p.key() == k) {
                            self.fx_quotes.insert(k, q);
                        }
                    }
                    if matches!(self.last_error, Some(AppError::Quote(_))) {
                        self.last_error = None;
                    }
                }
                WorkerEvent::IndicesUpdated(map) => {
                    self.indices.extend(map);
                    dirty = true;
                }
                WorkerEvent::MarketPeriods(snap) => {
                    self.market_periods = snap;
                    notify_detail_windows_periods_changed(snap);
                }
                WorkerEvent::Status(s) => {
                    apply_worker_status_event(&mut self.worker_status, &mut self.last_error, s);
                }
                WorkerEvent::Error(e) => {
                    apply_worker_error_event(&mut self.worker_status, &mut self.last_error, e);
                }
            }
        }
        if dirty {
            self.repaint();
        }
    }

    fn visible_indices(&self) -> Vec<usize> {
        self.config
            .watchlist
            .iter()
            .enumerate()
            .filter(|(_, item)| match self.config.market_filter {
                MarketFilter::TwOnly => item.market == Market::Tw,
                MarketFilter::UsOnly => item.market == Market::Us,
                MarketFilter::FxOnly => false,
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn visible_fx_indices(&self) -> Vec<usize> {
        (0..self.config.fx_watchlist.len()).collect()
    }

    fn price_color(&self, market: Market, change: f64) -> u32 {
        crate::win32_util::price_fg_color(
            self.config.dark_mode,
            self.config.color_scheme.is_red_up(market),
            change,
        )
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for h in self.hits.iter().rev() {
            if x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom {
                return Some(h.target);
            }
        }
        None
    }

    /// 拖曳重排自選股後，依新舊可見索引槽位映射更新 `self.hits` 中的卡片與子按鈕索引
    fn remap_stock_hit_indices(&mut self, old_visible: &[usize], new_visible: &[usize]) {
        remap_hit_rects_indices(&mut self.hits, old_visible, new_visible);
    }

    /// 拖曳重排匯率後，依新舊可見索引槽位映射更新 `self.hits` 中的卡片與拖曳把手索引
    fn remap_fx_hit_indices(&mut self, old_visible: &[usize], new_visible: &[usize]) {
        remap_fx_hit_rects_indices(&mut self.hits, old_visible, new_visible);
    }

    /// 調整 scroll_y 使鍵盤焦點卡（nth）完整落入可視範圍
    fn ensure_kbd_visible(&mut self, nth: usize) {
        let (vt, vb) = self.kbd_view;
        if let Some(cr) = self.kbd_cards.get(nth) {
            let delta = if cr.top < vt {
                cr.top - vt
            } else if cr.bottom > vb {
                cr.bottom - vb
            } else {
                0
            };
            if delta != 0 {
                self.scroll_y = (self.scroll_y + delta).clamp(0, self.max_scroll);
            }
        }
    }
}

fn update_floating_region(cell: &RefCell<AppState>) {
    let (hwnd, is_floating, rad) = {
        let st = cell.borrow();
        (
            st.hwnd,
            st.config.view_mode == ViewMode::FloatingWidget,
            st.sc(16),
        )
    };
    unsafe {
        if is_floating {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            let rgn = CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, rad, rad);
            if !rgn.is_null() && SetWindowRgn(hwnd, rgn, 1) == 0 {
                DeleteObject(rgn as _);
            }
        } else {
            SetWindowRgn(hwnd, ptr::null_mut(), 1);
        }
    }
}

/// 套用視窗模式邊框、置頂、透明度、深色標題列與安全螢幕範圍內的尺寸位置（不持有 RefCell 借用跨越 Win32 重入呼叫）
fn apply_window_style(cell: &RefCell<AppState>, resize_to_mode: bool) {
    let (hwnd, mode, always_on_top, opacity, dark_mode, size_args) = {
        let st = cell.borrow();
        let mode = st.config.view_mode;
        let style = if mode == ViewMode::FloatingWidget {
            WS_POPUP
        } else {
            WS_OVERLAPPEDWINDOW
        };
        let size_args = if resize_to_mode {
            let min_w = match mode {
                ViewMode::Standard => 300.0,
                ViewMode::FloatingWidget => 260.0,
            };
            let (lw, lh, pos) = if let Some(saved) = st.config.window_rect_for(mode) {
                let safe_p = Some(resolve_window_pos(&saved));
                (
                    saved.width.clamp(min_w, 1400.0),
                    saved.height.clamp(200.0, 1200.0),
                    safe_p,
                )
            } else {
                let [dw, dh] = mode.default_size();
                (dw, dh, None)
            };
            let (raw_ow, raw_oh) = st.outer_size_for_client(lw, lh, style);
            let (_, _, wa_w, wa_h) = monitor_work_area(st.hwnd);
            let ow = raw_ow.min((wa_w - 16).max(st.sc(230)));
            let oh = raw_oh.min((wa_h - 16).max(st.sc(200)));
            Some((ow, oh, pos))
        } else {
            None
        };
        (
            st.hwnd,
            mode,
            st.config.always_on_top,
            st.config.opacity,
            st.config.dark_mode,
            size_args,
        )
    };

    unsafe {
        let style = if mode == ViewMode::FloatingWidget {
            WS_POPUP
        } else {
            WS_OVERLAPPEDWINDOW
        };
        let cur_style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let visible_flag = cur_style & 0x1000_0000;
        SetWindowLongW(hwnd, GWL_STYLE, (style | visible_flag) as i32);

        let z_after = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };

        if let Some((ow, oh, pos)) = size_args {
            if let Some((px, py)) = pos {
                SetWindowPos(
                    hwnd,
                    z_after,
                    px,
                    py,
                    ow,
                    oh,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
            } else {
                SetWindowPos(
                    hwnd,
                    z_after,
                    0,
                    0,
                    ow,
                    oh,
                    SWP_NOMOVE | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
            }
        } else {
            SetWindowPos(
                hwnd,
                z_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOACTIVATE,
            );
        }

        // 僅在浮動模式套用視窗透明度；標準模式維持 100% 完全不透明
        let alpha = if mode == ViewMode::FloatingWidget {
            (opacity.clamp(0.25, 1.0) * 255.0).round() as u8
        } else {
            255
        };
        SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
        apply_dark_title_bar(hwnd, dark_mode);
    }
    update_floating_region(cell);
}

fn open_edit_position(cell: &RefCell<AppState>, idx: usize) {
    let params = {
        let st = cell.borrow();
        st.config.watchlist.get(idx).cloned().map(|item| {
            let cur_price = st.quotes.get(&item.key()).map(|q| q.price);
            (st.hwnd, item, cur_price, st.config.clone())
        })
    };
    let Some((hwnd, item, cur_price, cfg)) = params else {
        return;
    };
    let target_key = item.key();
    let Ok(_edit_guard) = try_acquire_pos_edit(&target_key, hwnd) else {
        return;
    };
    open_edit_position_dialog_with_save(hwnd, &item, cur_price, &cfg, |shares, cost| {
        let mut st = cell.borrow_mut();
        let prev_cfg = st.config.clone();
        if let Some(target) = st
            .config
            .watchlist
            .iter_mut()
            .find(|i| i.key() == target_key)
        {
            target.shares = shares;
            target.avg_cost = cost;
            let res = st.try_save_and_sync_or_rollback(prev_cfg);
            st.repaint();
            res
        } else {
            let lang = st.lang();
            Err((lang, crate::i18n::SaveError::TargetNotFound.describe(lang)))
        }
    });
}

fn show_context_menu(cell: &RefCell<AppState>, idx: usize) {
    let menu_info = {
        let st = cell.borrow();
        let Some(item) = st.config.watchlist.get(idx) else {
            return;
        };
        (st.hwnd, item.key(), st.lang(), st.config.dark_mode)
    };
    let (hwnd, target_key, lang, dark) = menu_info;

    let cmd = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let add_item = |id: u32, text: &str| {
            let w = to_wide(text);
            AppendMenuW(menu, MF_STRING, id as usize, w.as_ptr());
        };
        add_item(CMD_CTX_EDIT, lang.ctx_edit_position());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        add_item(CMD_CTX_DELETE, lang.ctx_delete());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        ) as u32;
        DestroyMenu(menu);
        cmd
    };

    if cmd == 0 || unsafe { IsWindow(hwnd) } == 0 {
        return;
    }

    if cmd == CMD_CTX_EDIT {
        let cur_idx = {
            let st = cell.borrow();
            st.config
                .watchlist
                .iter()
                .position(|i| i.key() == target_key)
        };
        if let Some(i) = cur_idx {
            open_edit_position(cell, i);
        }
        return;
    }

    if cmd == CMD_CTX_DELETE {
        if focus_active_edit_or_detail_modal_for_key(&target_key) {
            return;
        }
        let info_opt = {
            let st = cell.borrow();
            st.config
                .watchlist
                .iter()
                .position(|i| i.key() == target_key)
                .and_then(|cur_idx| st.stock_delete_info(cur_idx))
        };
        if let Some((key, sym, name, has_pos)) = info_opt
            && confirm_delete_stock(hwnd, dark, lang, &sym, &name, has_pos)
            && unsafe { IsWindow(hwnd) } != 0
        {
            delete_watch_item(cell, &key);
        }
    }
}

fn open_fx_converter_for(cell: &RefCell<AppState>, idx: Option<usize>) {
    let (hwnd, pair, fx_quotes, cfg) = {
        let st = cell.borrow();
        let pair = idx
            .and_then(|i| st.config.fx_watchlist.get(i))
            .or_else(|| st.config.fx_watchlist.first())
            .cloned()
            .unwrap_or_else(|| FxPair::new("USD", "TWD"));
        (st.hwnd, pair, st.fx_quotes.clone(), st.config.clone())
    };
    open_fx_converter_dialog(hwnd, &pair, &fx_quotes, &cfg);
}

fn show_fx_context_menu(cell: &RefCell<AppState>, idx: usize) {
    let menu_info = {
        let st = cell.borrow();
        let Some(pair) = st.config.fx_watchlist.get(idx) else {
            return;
        };
        (st.hwnd, pair.key(), st.lang(), st.config.dark_mode)
    };
    let (hwnd, target_key, lang, dark) = menu_info;

    let cmd = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let add_item = |id: u32, text: &str| {
            let w = to_wide(text);
            AppendMenuW(menu, MF_STRING, id as usize, w.as_ptr());
        };
        add_item(CMD_FX_CTX_WEB, lang.ctx_fx_open_web());
        AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
        add_item(CMD_FX_CTX_DELETE, lang.ctx_fx_delete());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        ) as u32;
        DestroyMenu(menu);
        cmd
    };

    if cmd == 0 || unsafe { IsWindow(hwnd) } == 0 {
        return;
    }

    if cmd == CMD_FX_CTX_WEB {
        let url_opt = {
            let st = cell.borrow();
            st.config
                .fx_watchlist
                .iter()
                .find(|p| p.key() == target_key)
                .map(|p| format!("https://finance.yahoo.com/quote/{}", p.yahoo_symbol()))
        };
        if let Some(url) = url_opt {
            open_url_in_browser(&url);
        }
        return;
    }

    if cmd == CMD_FX_CTX_DELETE {
        if !confirm_delete_fx(hwnd, dark, lang, &target_key) || unsafe { IsWindow(hwnd) } == 0 {
            return;
        }
        let save_err = {
            let mut st = cell.borrow_mut();
            let Some(cur_idx) = st
                .config
                .fx_watchlist
                .iter()
                .position(|p| p.key() == target_key)
            else {
                return;
            };
            let prev_cfg = st.config.clone();
            st.config.fx_watchlist.remove(cur_idx);
            let res = st.try_save_and_sync_or_rollback(prev_cfg);
            if res.is_ok() {
                st.prune_stale_caches();
                st.hover_card = None;
                st.hover_target = None;
                st.hits.clear();
            }
            st.repaint();
            res.err()
        };
        if let Some((lang, err)) = save_err {
            show_save_failed_alert(hwnd, dark, lang, &err);
        }
    }
}

/// 切換市場分頁（台股 / 美股 / 匯率），沿用滑鼠點擊分頁的 needs_initial / save_and_sync / 重設捲動邏輯
fn switch_market_filter(cell: &RefCell<AppState>, f: MarketFilter) {
    let mut st = cell.borrow_mut();
    if st.config.market_filter == f {
        return;
    }
    st.config.market_filter = f;
    st.scroll_y = 0;
    st.hover_card = None;
    st.hover_target = None;
    st.hits.clear();
    clear_quote_error_on_refresh(&mut st.last_error);
    // 分頁切換後可見清單不同，清除鍵盤焦點
    st.kbd_focus = None;
    let needs_initial = match f {
        MarketFilter::TwOnly => st
            .config
            .watchlist
            .iter()
            .any(|s| s.market == Market::Tw && !st.quotes.contains_key(&s.key())),
        MarketFilter::UsOnly => st
            .config
            .watchlist
            .iter()
            .any(|s| s.market == Market::Us && !st.quotes.contains_key(&s.key())),
        MarketFilter::FxOnly => st.fx_quotes.is_empty() && !st.config.fx_watchlist.is_empty(),
    };
    if needs_initial {
        st.worker_status = WorkerStatus::Updating;
    }
    st.save_and_sync();
    st.repaint();
}

/// 觸發手動強制刷新（沿用「刷」按鈕邏輯）
fn trigger_force_refresh(cell: &RefCell<AppState>) {
    let mut st = cell.borrow_mut();
    if let Some(w) = &st.worker {
        let _ = w.tx.send(WorkerCommand::ForceRefresh);
    }
    clear_quote_error_on_refresh(&mut st.last_error);
    st.worker_status = WorkerStatus::Updating;
    st.repaint();
}

/// 刪除自選股前跳出主題確認框（含標的代碼／名稱與持股提醒）；回傳 `true` 表示確認刪除
fn strip_main_window_intraday_points(q: &mut QuoteData) {
    if !q.intraday_points.is_empty() || q.intraday_points.capacity() > 0 {
        q.intraday_points.clear();
        q.intraday_points.shrink_to_fit();
    }
}

fn confirm_delete_stock(
    hwnd: HWND,
    dark: bool,
    lang: Lang,
    sym: &str,
    name: &str,
    has_pos: bool,
) -> bool {
    crate::dialogs::show_themed_message(
        hwnd,
        lang.ctx_delete(),
        &lang.confirm_delete_stock_msg(sym, name, has_pos),
        crate::dialogs::MsgKind::Confirm,
        dark,
        lang,
    ) == crate::dialogs::MsgResult::Yes
}

/// 刪除匯率貨幣對前跳出主題確認框；回傳 `true` 表示確認刪除
fn confirm_delete_fx(hwnd: HWND, dark: bool, lang: Lang, pair_key: &str) -> bool {
    crate::dialogs::show_themed_message(
        hwnd,
        lang.ctx_fx_delete(),
        &lang.confirm_delete_fx_msg(pair_key),
        crate::dialogs::MsgKind::Confirm,
        dark,
        lang,
    ) == crate::dialogs::MsgResult::Yes
}

/// 以 key 交易式刪除自選股（與右鍵選單 CMD_CTX_DELETE 相同：失敗回滾並彈窗）
fn delete_watch_item(cell: &RefCell<AppState>, key: &str) {
    if focus_active_edit_or_detail_modal_for_key(key) {
        return;
    }
    let (hwnd, dark) = {
        let st = cell.borrow();
        (st.hwnd, st.config.dark_mode)
    };
    let save_err = {
        let mut st = cell.borrow_mut();
        let Some(cur_idx) = st.config.watchlist.iter().position(|i| i.key() == key) else {
            return;
        };
        let prev_cfg = st.config.clone();
        st.config.watchlist.remove(cur_idx);
        let res = st.try_save_and_sync_or_rollback(prev_cfg);
        if res.is_ok() {
            st.prune_stale_caches();
            st.hover_card = None;
            st.hover_target = None;
            st.kbd_focus = None;
            st.hits.clear();
        }
        st.repaint();
        res.err()
    };
    if let Some((lang, err)) = save_err {
        show_save_failed_alert(hwnd, dark, lang, &err);
    }
}

/// 啟動純 Win32 原生看盤主視窗
pub fn run_win32_app() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let hinst = GetModuleHandleW(ptr::null());
        let cls_name = to_wide("StockTW_MainWindow_v2");
        let app_icon = load_app_icon();

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(main_wndproc),
            hInstance: hinst,
            hIcon: app_icon as _,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let initial_cfg = AppConfig::load();
        let style = if initial_cfg.view_mode == ViewMode::FloatingWidget {
            WS_POPUP
        } else {
            WS_OVERLAPPEDWINDOW
        };

        let (vx, vy, _, _) = virtual_screen_bounds();
        let (x, y) = if let Some(saved) = initial_cfg.window_rect_for(initial_cfg.view_mode) {
            resolve_window_pos(&saved)
        } else {
            (vx + 120, vy + 120)
        };

        let title = to_wide("Stock TW");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED,
            cls_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            480,
            560,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }

        // 明確指派小圖示（標題列左上角）與大圖示（工作列／Alt+Tab）。
        // 僅設定 WNDCLASSW.hIcon 在部分 Windows 11 版本不會繪製標題列圖示，需以 WM_SETICON 補上。
        if app_icon != 0 {
            SendMessageW(hwnd, WM_SETICON, 0, app_icon);
            SendMessageW(hwnd, WM_SETICON, 1, app_icon);
        }

        let dpi = GetDpiForWindow(hwnd).max(96);
        let fonts = FontSet::new(dpi, resolve_lang(initial_cfg.language));

        let mut state = AppState {
            hwnd,
            config: initial_cfg.clone(),
            quotes: HashMap::new(),
            indices: HashMap::new(),
            fx_quotes: HashMap::new(),
            worker: None,
            worker_status: WorkerStatus::Initializing,
            last_error: None,
            last_updated_hms: None,
            market_periods: MarketPeriodSnapshot::default(),
            update_rx: None,
            pending_auto_update: None,
            fonts,
            backbuf: BackBuffer::empty(),
            scroll_y: 0,
            max_scroll: 0,
            hits: Vec::new(),
            hover_target: None,
            hover_card: None,
            dragging_idx: None,
            dragging_fx_idx: None,
            drag_dirty: false,
            drag_prev_cfg: None,
            tracking_mouse: false,
            last_minimized: false,
            is_focused: false,
            preventing_sleep: false,
            suppress_geometry_until: None,
            kbd_focus: None,
            kbd_cards: Vec::new(),
            kbd_view: (0, 0),
        };

        state.worker = Some(QuoteWorker::spawn(initial_cfg, hwnd as usize));

        // 啟動時若非 Microsoft Store 版且已超過 1 個月未曾檢查更新，於背景主動檢查
        let now_ts = Utc::now().timestamp();
        if !is_microsoft_store_package()
            && should_auto_check_update(state.config.last_update_check, now_ts)
        {
            let (tx, rx) = mpsc::channel();
            state.update_rx = Some(rx);
            let hwnd_num = hwnd as usize;
            thread::spawn(move || {
                let res = check_for_updates(env!("CARGO_PKG_VERSION"));
                let _ = tx.send(res);
                PostMessageW(hwnd_num as HWND, WM_APP_AUTO_UPDATE, 0, 0);
            });
        }

        let state_rc = Rc::new(RefCell::new(state));
        let state_ptr = Rc::into_raw(Rc::clone(&state_rc));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        {
            apply_window_style(&state_rc, true);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            if IsWindow(hwnd) != 0 {
                state_rc.borrow().repaint();
            }
        }
        let startup_issue = {
            let mut st = state_rc.borrow_mut();
            st.config
                .load_issue
                .take()
                .map(|issue| (st.lang(), st.config.dark_mode, issue))
        };
        if let Some((lang, dark, issue)) = startup_issue {
            let msg_str = match issue {
                ConfigLoadIssue::ReadFailed => lang.config_read_failed_msg().to_string(),
                ConfigLoadIssue::CorruptedBackedUp(bak) => {
                    lang.config_corrupted_backed_up_msg(&bak)
                }
                ConfigLoadIssue::CorruptedUnbacked => {
                    lang.config_corrupted_unbacked_msg().to_string()
                }
            };
            crate::dialogs::show_themed_message(
                hwnd,
                "Stock TW",
                &msg_str,
                crate::dialogs::MsgKind::Warn,
                dark,
                lang,
            );
        }
        drop(state_rc);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests;
