//! 純 Windows 原生 Win32 GDI 精修即時看盤主視窗
//! 特點：
//! - 零 OpenGL 驅動與零內嵌字型緩衝，專用記憶體僅約 6–12 MB（降幅 >90%）
//! - 雙緩衝（Double Buffering）GDI 繪製，視覺配色、卡片層次與圓角對齊原 egui 設計
//! - 完整支援懸停回饋、手型游標、細緻捲軸、標準／浮動雙視窗模式、拖曳排序、持股收益與螢幕邊界保護

use crate::config::{
    AppConfig, ConfigLoadIssue, FxPair, Market, MarketFilter, StockItem, ViewMode, WindowRect,
};
use crate::detail_window::{
    DetailPosSaveSyncReq, WM_APP_DETAIL_POS_SAVE_SYNC, WM_APP_DETAIL_POS_SAVED,
    close_all_detail_windows, notify_detail_windows_config_changed, open_stock_detail_window,
    take_pending_pos_saves,
};
use crate::dialogs::{
    open_add_fx_dialog, open_add_stock_dialog, open_edit_position_dialog_with_save,
    open_error_detail_dialog, open_fx_converter_dialog, open_settings_dialog,
    open_update_prompt_dialog, show_save_failed_alert,
};
use crate::gdi_util::{BackBuffer, scale_px};
use crate::i18n::{Lang, QuoteError, UpdateError, resolve_lang};
use crate::market_hours::{TradingPeriod, UsPhase, resolve_tw_open, resolve_us_phase};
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
use std::collections::HashMap;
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
    IDC_SIZENWSE, IDC_SIZEWE, IsWindow, IsZoomed, LWA_ALPHA, LoadCursorW, MF_SEPARATOR, MF_STRING,
    MINMAXINFO, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SIZE_MINIMIZED, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
    SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowLongW,
    SetWindowPos, ShowWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WM_ENABLE, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_MOVE, WM_NCDESTROY, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETICON,
    WM_SIZE, WNDCLASSW, WS_EX_LAYERED, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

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

/// 將已儲存的視窗座標套用虛擬螢幕邊界保護（容許 Windows DWM 隱形邊框負座標）
fn resolve_window_pos(saved: &WindowRect) -> (i32, i32) {
    let (vx, vy, vw, vh) = virtual_screen_bounds();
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

// 右鍵選單指令 ID
const CMD_CTX_EDIT: u32 = 1001;
const CMD_CTX_DELETE: u32 = 1005;

// ── 鍵盤無障礙純邏輯 helper（抽離以便單元測試，避免在 WNDPROC 內難以驗證）──

fn norm_zero_pct(pct: f64) -> f64 {
    if pct.abs() < 0.005 { 0.0 } else { pct }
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
    fx_quotes: HashMap<String, FxQuoteData>,
    worker: Option<QuoteWorker>,
    worker_status: WorkerStatus,
    last_error: Option<QuoteError>,
    last_updated_hms: Option<String>,
    tw_period: Option<TradingPeriod>,
    us_period: Option<TradingPeriod>,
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

    fn save_and_sync(&self) {
        self.config.save();
        if let Some(w) = &self.worker {
            let _ = w.tx.send(WorkerCommand::UpdateConfig(self.config.clone()));
        }
    }

    /// 交易式寫入設定檔：成功則同步給背景 Worker 與詳情子視窗，失敗則立即回滾為 `prev_cfg` 並回傳錯誤訊息
    fn try_save_and_sync_or_rollback(&mut self, prev_cfg: AppConfig) -> Result<(), (Lang, String)> {
        match self.config.try_save() {
            Ok(()) => {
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

    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    /// 結束拖曳排序狀態；若拖曳期間有實際調整順序，於此時一次性交易式存檔並同步（失敗則回滾）
    fn end_drag(&mut self) -> Option<(Lang, String)> {
        let was_dragging = self.dragging_idx.is_some() || self.dragging_fx_idx.is_some();
        let prev_cfg = self.drag_prev_cfg.take();
        self.dragging_idx = None;
        self.dragging_fx_idx = None;
        let err = if self.drag_dirty {
            self.drag_dirty = false;
            self.try_save_and_sync_or_rollback(prev_cfg.unwrap_or_else(|| self.config.clone()))
                .err()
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
            self.config.view_mode == ViewMode::Standard && self.is_focused && !self.last_minimized;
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
                    for (k, q) in map {
                        if let Some(item) = self.config.watchlist.iter_mut().find(|i| i.key() == k)
                            && item.should_sync_quote_name(&q.display_name)
                        {
                            item.name = q.display_name.trim().to_string();
                            name_updated = true;
                        }
                        self.quotes.insert(k, q);
                    }
                    if name_updated {
                        self.config.save();
                    }
                    self.last_error = None;
                }
                WorkerEvent::FxUpdated(quotes) => {
                    if !quotes.is_empty() {
                        self.last_updated_hms = Some(Local::now().format("%H:%M:%S").to_string());
                    }
                    for (k, q) in quotes {
                        self.fx_quotes.insert(k, q);
                    }
                    self.last_error = None;
                }
                WorkerEvent::MarketPeriods { tw, us } => {
                    self.tw_period = tw;
                    self.us_period = us;
                }
                WorkerEvent::Status(s) => {
                    self.worker_status = s;
                    if matches!(s, WorkerStatus::Updated | WorkerStatus::IdleClosed) {
                        self.last_error = None;
                    }
                }
                WorkerEvent::Error(e) => {
                    self.last_error = Some(e);
                    if matches!(
                        self.worker_status,
                        WorkerStatus::Updating | WorkerStatus::Initializing
                    ) {
                        self.worker_status = WorkerStatus::Updated;
                    }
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

    fn price_color(&self, market: Market, change: f64) -> u32 {
        if change.abs() < 1e-6 {
            return if self.config.dark_mode {
                rgb(190, 195, 205)
            } else {
                rgb(80, 85, 95)
            };
        }
        let red_up = self.config.color_scheme.is_red_up(market);
        let is_up = change > 0.0;
        let use_red = (is_up && red_up) || (!is_up && !red_up);
        if use_red {
            if self.config.dark_mode {
                rgb(248, 92, 92)
            } else {
                rgb(205, 38, 38)
            }
        } else if self.config.dark_mode {
            rgb(52, 211, 130)
        } else {
            rgb(16, 128, 68)
        }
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
        for hit in &mut self.hits {
            hit.target = match hit.target {
                HitTarget::StockCard(i) => {
                    HitTarget::StockCard(remap_visible_slot_index(i, old_visible, new_visible))
                }
                HitTarget::DragHandle(i) => {
                    HitTarget::DragHandle(remap_visible_slot_index(i, old_visible, new_visible))
                }
                HitTarget::OpenQuote(i) => {
                    HitTarget::OpenQuote(remap_visible_slot_index(i, old_visible, new_visible))
                }
                HitTarget::EditPos(i) => {
                    HitTarget::EditPos(remap_visible_slot_index(i, old_visible, new_visible))
                }
                other => other,
            };
        }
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

    /// 雙緩衝 GDI 畫面主繪製函式（配色與間距精準對齊原 egui 介面）
    fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            if hdc.is_null() {
                return;
            }

            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            let width = (rc.right - rc.left).max(1);
            let height = (rc.bottom - rc.top).max(1);

            self.backbuf.ensure(hdc, width, height);
            let mem_dc = self.backbuf.dc();
            if mem_dc.is_null() {
                EndPaint(self.hwnd, &ps);
                return;
            }
            SetBkMode(mem_dc, TRANSPARENT as i32);

            // 沿用既有命中清單容量，於繪製結束後一次寫回
            let mut hits = std::mem::take(&mut self.hits);
            hits.clear();

            // 視覺調色盤（精準對齊原 egui 深/淺色風格）
            let dark = self.config.dark_mode;
            let bg_col = if dark {
                rgb(18, 22, 30)
            } else {
                rgb(246, 248, 252)
            };
            let card_col = if dark {
                rgb(28, 33, 44)
            } else {
                rgb(255, 255, 255)
            };
            let card_hover = if dark {
                rgb(34, 41, 55)
            } else {
                rgb(249, 251, 255)
            };
            let card_border = if dark {
                rgb(42, 50, 66)
            } else {
                rgb(222, 228, 238)
            };
            let divider_col = if dark {
                rgb(36, 43, 56)
            } else {
                rgb(226, 232, 240)
            };
            let text_primary = if dark {
                rgb(236, 241, 249)
            } else {
                rgb(24, 28, 36)
            };
            let text_muted = if dark {
                rgb(140, 150, 168)
            } else {
                rgb(105, 114, 128)
            };
            let pill_active = if dark {
                rgb(43, 76, 126)
            } else {
                rgb(214, 232, 255)
            };
            let pill_hover = if dark {
                rgb(42, 51, 68)
            } else {
                rgb(228, 236, 248)
            };
            let pill_idle = if dark {
                rgb(28, 34, 46)
            } else {
                rgb(236, 240, 247)
            };
            let tw_badge_bg = if dark {
                rgb(26, 49, 82)
            } else {
                rgb(219, 234, 254)
            };
            let tw_badge_fg = if dark {
                rgb(96, 165, 250)
            } else {
                rgb(37, 99, 235)
            };
            let us_badge_bg = if dark {
                rgb(49, 36, 86)
            } else {
                rgb(237, 233, 254)
            };
            let us_badge_fg = if dark {
                rgb(192, 132, 252)
            } else {
                rgb(124, 58, 237)
            };
            let accent_blue = rgb(90, 160, 255);

            let ctx = PaintCtx {
                mem_dc,
                width,
                height,
                dark,
                bg_col,
                card_col,
                card_hover,
                card_border,
                divider_col,
                text_primary,
                text_muted,
                pill_active,
                pill_hover,
                pill_idle,
                tw_badge_bg,
                tw_badge_fg,
                us_badge_bg,
                us_badge_fg,
                accent_blue,
                pad: self.sc(10),
                mode: self.config.view_mode,
                is_compact: self.config.view_mode != ViewMode::Standard,
                lang: self.lang(),
                hover_target: self.hover_target,
            };

            let bg_brush = CreateSolidBrush(bg_col);
            FillRect(mem_dc, &rc, bg_brush);
            DeleteObject(bg_brush as _);

            let mut y = self.sc(8);

            let now_utc = Utc::now();
            let tw_is_open = resolve_tw_open(self.tw_period, now_utc);
            let us_phase =
                resolve_us_phase(self.us_period, now_utc, self.config.include_us_extended);

            // 1. 頂部工具列
            y = self.paint_toolbar(&ctx, y, tw_is_open, us_phase, &mut hits);

            // 2. 分頁篩選（含匯率換算入口列／總收益摘要列）
            y = self.paint_filter_tabs(&ctx, y, tw_is_open, us_phase, &mut hits);

            // 3. 自選股／匯率捲動清單卡片（帶裁切區域與細緻捲軸）
            let bottom_bar_h = if ctx.mode == ViewMode::FloatingWidget
                && self.last_error.is_none()
                && !self.config.skip_save_on_unbacked
            {
                0
            } else {
                self.sc(24)
            };
            self.paint_list_area(&ctx, y, bottom_bar_h, &mut hits);

            // 5. 底部狀態列
            self.paint_status_bar(&ctx, bottom_bar_h, &mut hits);

            self.hits = hits;

            BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
            EndPaint(self.hwnd, &ps);
        }
    }

    // ----------------------------------------------------------------
    // 1. 頂部工具列（響應式防重疊排版 + 懸停高亮）
    // ----------------------------------------------------------------
    /// 繪製頂部工具列、標題與 TW / US 盤中指示燈，回傳更新後的 y 游標
    fn paint_toolbar(
        &self,
        ctx: &PaintCtx,
        y: i32,
        tw_is_open: bool,
        us_phase: UsPhase,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let mode = ctx.mode;
            let is_compact = ctx.is_compact;
            let lang = ctx.lang;
            let hover_target = ctx.hover_target;
            let card_border = ctx.card_border;
            let divider_col = ctx.divider_col;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let pill_active = ctx.pill_active;
            let pill_hover = ctx.pill_hover;
            let pill_idle = ctx.pill_idle;

            let top_h = self.sc(24);
            let mut rx = width - pad;
            let rad5 = self.sc(5);
            let gap4 = self.sc(4);
            let small_font = self.fonts.small;

            let push_btn = |rx: &mut i32,
                            text: &str,
                            btn_w: i32,
                            active: bool,
                            fg: u32,
                            target: HitTarget,
                            hits: &mut Vec<HitRect>| {
                let bx = *rx - btn_w;
                let r = RECT {
                    left: bx,
                    top: y,
                    right: *rx,
                    bottom: y + top_h,
                };
                let is_hov = hover_target == Some(target);
                let fill = if active {
                    pill_active
                } else if is_hov {
                    pill_hover
                } else {
                    pill_idle
                };
                draw_round_box(
                    mem_dc,
                    &r,
                    fill,
                    if active || is_hov { card_border } else { fill },
                    rad5,
                );
                draw_text(
                    mem_dc,
                    text,
                    &r,
                    small_font,
                    if active || is_hov { text_primary } else { fg },
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect { rect: r, target });
                *rx = bx - gap4;
            };

            let push_btn_styled = |rx: &mut i32,
                                   text: &str,
                                   btn_w: i32,
                                   fill_idle: u32,
                                   fill_hov: u32,
                                   border: u32,
                                   fg: u32,
                                   target: HitTarget,
                                   hits: &mut Vec<HitRect>| {
                let bx = *rx - btn_w;
                let r = RECT {
                    left: bx,
                    top: y,
                    right: *rx,
                    bottom: y + top_h,
                };
                let is_hov = hover_target == Some(target);
                let fill = if is_hov { fill_hov } else { fill_idle };
                draw_round_box(mem_dc, &r, fill, border, rad5);
                draw_text(
                    mem_dc,
                    text,
                    &r,
                    small_font,
                    fg,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect { rect: r, target });
                *rx = bx - gap4;
            };

            let w22 = self.sc(22);
            let w28 = self.sc(28);
            let w34 = self.sc(34);
            let w36 = self.sc(36);

            // 先加入標題區（浮動模式拖曳區）於底層，確保右側按鈕永遠優先命中不被遮擋
            let title_r = RECT {
                left: pad,
                top: y,
                right: width - pad,
                bottom: y + top_h,
            };
            hits.push(HitRect {
                rect: title_r,
                target: HitTarget::DragTitle,
            });

            if mode == ViewMode::FloatingWidget {
                push_btn(
                    &mut rx,
                    "✕",
                    w22,
                    false,
                    text_muted,
                    HitTarget::CloseApp,
                    hits,
                );
            }
            push_btn(
                &mut rx,
                lang.btn_top_settings(),
                self.sc(32),
                false,
                text_muted,
                HitTarget::Settings,
                hits,
            );
            push_btn(
                &mut rx,
                "＋",
                w22,
                false,
                text_primary,
                HitTarget::AddStock,
                hits,
            );
            // 「刷」按鈕：獨立青藍色系（Teal/Cyan）方便辨識（標準與浮動模式皆顯示）
            let (ref_bg, ref_hov, ref_bd, ref_fg) = if dark {
                (
                    rgb(20, 62, 74),
                    rgb(28, 84, 98),
                    rgb(44, 124, 144),
                    rgb(104, 226, 242),
                )
            } else {
                (
                    rgb(212, 244, 248),
                    rgb(186, 236, 244),
                    rgb(110, 198, 212),
                    rgb(12, 112, 138),
                )
            };
            push_btn_styled(
                &mut rx,
                lang.btn_top_refresh(),
                w22,
                ref_bg,
                ref_hov,
                ref_bd,
                ref_fg,
                HitTarget::Refresh,
                hits,
            );
            if !is_compact {
                // 「頂」按鈕：獨立琥珀金黃色系（Amber/Gold），開啟置頂時更加醒目
                let (pin_bg, pin_hov, pin_bd, pin_fg) = match (dark, self.config.always_on_top) {
                    (true, true) => (
                        rgb(132, 88, 18),
                        rgb(156, 106, 24),
                        rgb(235, 178, 52),
                        rgb(255, 240, 180),
                    ),
                    (true, false) => (
                        rgb(58, 44, 22),
                        rgb(78, 58, 26),
                        rgb(122, 92, 38),
                        rgb(235, 188, 88),
                    ),
                    (false, true) => (
                        rgb(254, 226, 146),
                        rgb(252, 214, 118),
                        rgb(217, 152, 24),
                        rgb(138, 78, 8),
                    ),
                    (false, false) => (
                        rgb(254, 245, 220),
                        rgb(252, 236, 194),
                        rgb(224, 190, 110),
                        rgb(162, 104, 18),
                    ),
                };
                push_btn_styled(
                    &mut rx,
                    lang.btn_top_pin(),
                    w28,
                    pin_bg,
                    pin_hov,
                    pin_bd,
                    pin_fg,
                    HitTarget::TogglePin,
                    hits,
                );
            }

            // 模式切換膠囊（標準 / 浮動）
            for m in [ViewMode::FloatingWidget, ViewMode::Standard] {
                let (lbl, btn_w) = match m {
                    ViewMode::Standard => (lang.mode_standard(), w34),
                    ViewMode::FloatingWidget => (lang.mode_floating(), w36),
                };
                push_btn(
                    &mut rx,
                    lbl,
                    btn_w,
                    mode == m,
                    if mode == m { text_primary } else { text_muted },
                    HitTarget::Mode(m),
                    hits,
                );
            }

            // 繪製左側標題文字（所有模式皆完整顯示 Stock TW，自動限制寬度不與右側按鈕重疊）
            let title_right = (rx - self.sc(4)).max(pad);
            let title_draw_r = RECT {
                left: pad,
                top: y,
                right: title_right,
                bottom: y + top_h,
            };
            draw_text(
                mem_dc,
                "Stock TW",
                &title_draw_r,
                self.fonts.title,
                text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );

            let ext_dot_col = if dark {
                rgb(250, 204, 21)
            } else {
                rgb(202, 138, 4)
            };

            // 空間足夠時顯示 TW / US 盤中指示燈
            if mode == ViewMode::Standard && title_right > pad + self.sc(142) {
                let dot_y = y + top_h / 2;
                let mut dx = pad + self.sc(78);
                let dot_r = self.sc(3).max(3);
                let tw_c = if tw_is_open {
                    rgb(52, 211, 130)
                } else {
                    rgb(115, 122, 135)
                };
                draw_dot(mem_dc, dx, dot_y, dot_r, tw_c);
                let tr = RECT {
                    left: dx + self.sc(6),
                    top: y,
                    right: dx + self.sc(30),
                    bottom: y + top_h,
                };
                draw_text(
                    mem_dc,
                    "TW",
                    &tr,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );

                dx += self.sc(32);
                let us_c = match us_phase {
                    UsPhase::Regular => rgb(52, 211, 130),
                    UsPhase::Extended => ext_dot_col,
                    UsPhase::Closed => rgb(115, 122, 135),
                };
                draw_dot(mem_dc, dx, dot_y, dot_r, us_c);
                let ur = RECT {
                    left: dx + self.sc(6),
                    top: y,
                    right: dx + self.sc(30),
                    bottom: y + top_h,
                };
                draw_text(
                    mem_dc,
                    "US",
                    &ur,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
            }

            let mut y = y;
            y += top_h + self.sc(6);
            draw_hline(mem_dc, pad, width - pad, y, divider_col);
            y += self.sc(6);
            y
        }
    }

    // ----------------------------------------------------------------
    // 2. 分頁篩選（所有模式皆可切換台股/美股/匯率，樣式照舊）
    // ----------------------------------------------------------------
    /// 繪製台股／美股／匯率篩選分頁，並依目前分頁繪製匯率換算入口列或總收益摘要列，回傳更新後的 y 游標
    fn paint_filter_tabs(
        &self,
        ctx: &PaintCtx,
        y: i32,
        tw_is_open: bool,
        us_phase: UsPhase,
        hits: &mut Vec<HitRect>,
    ) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let dark = ctx.dark;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let hover_target = ctx.hover_target;
            let is_compact = ctx.is_compact;
            let bg_col = ctx.bg_col;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let pill_active = ctx.pill_active;
            let pill_hover = ctx.pill_hover;
            let open_dot_col = if dark {
                rgb(52, 211, 130)
            } else {
                rgb(22, 163, 74)
            };
            let ext_dot_col = if dark {
                rgb(250, 204, 21)
            } else {
                rgb(202, 138, 4)
            };

            let bar_h = self.sc(22);
            let mut fx = pad;
            let base_tab_w = self.sc(if is_compact { 42 } else { 48 });
            for (f, lbl) in [
                (MarketFilter::TwOnly, lang.filter_tw()),
                (MarketFilter::UsOnly, lang.filter_us()),
                (MarketFilter::FxOnly, lang.filter_fx()),
            ] {
                let dot_col = match f {
                    MarketFilter::TwOnly if tw_is_open => Some(open_dot_col),
                    MarketFilter::UsOnly if us_phase == UsPhase::Regular => Some(open_dot_col),
                    MarketFilter::UsOnly if us_phase == UsPhase::Extended => Some(ext_dot_col),
                    _ => None,
                };
                let is_open = dot_col.is_some();
                let tab_w = if is_open {
                    base_tab_w + self.sc(8)
                } else {
                    base_tab_w
                };
                let fr = RECT {
                    left: fx,
                    top: y,
                    right: fx + tab_w,
                    bottom: y + bar_h,
                };
                let active = self.config.market_filter == f;
                let hov = hover_target == Some(HitTarget::Filter(f));
                let fill = if active {
                    pill_active
                } else if hov {
                    pill_hover
                } else {
                    bg_col
                };
                draw_round_box(
                    mem_dc,
                    &fr,
                    fill,
                    if active { card_border } else { fill },
                    self.sc(5),
                );
                let txt_r = if let Some(c) = dot_col {
                    let dot_r = self.sc(3).max(2);
                    draw_dot(mem_dc, fr.left + self.sc(9), fr.top + bar_h / 2, dot_r, c);
                    RECT {
                        left: fr.left + self.sc(10),
                        top: fr.top,
                        right: fr.right,
                        bottom: fr.bottom,
                    }
                } else {
                    fr
                };
                draw_text(
                    mem_dc,
                    lbl,
                    &txt_r,
                    self.fonts.small,
                    if active || hov {
                        text_primary
                    } else {
                        text_muted
                    },
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                hits.push(HitRect {
                    rect: fr,
                    target: HitTarget::Filter(f),
                });
                fx += tab_w + self.sc(4);
            }

            let mut y = y;
            y += bar_h + self.sc(6);

            if self.config.market_filter == MarketFilter::FxOnly {
                // 快速換匯計算機入口列（標準模式顯示）
                if !is_compact {
                    y = self.paint_fx_converter_bar(ctx, y, hits);
                }
            } else {
                // 總收益摘要列（依目前分頁獨立顯示 TWD 或 USD）
                y = self.paint_summary_bar(ctx, y);
            }
            y
        }
    }

    /// 繪製快速換匯計算機入口列（標準模式顯示），回傳更新後的 y 游標
    fn paint_fx_converter_bar(&self, ctx: &PaintCtx, y: i32, hits: &mut Vec<HitRect>) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let hover_target = ctx.hover_target;
            let card_col = ctx.card_col;
            let card_hover = ctx.card_hover;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let accent_blue = ctx.accent_blue;

            let bar2_h = self.sc(26);
            let conv_r = RECT {
                left: pad,
                top: y,
                right: width - pad,
                bottom: y + bar2_h,
            };
            let conv_hov = hover_target == Some(HitTarget::FxConverterBar);
            let conv_fill = if conv_hov { card_hover } else { card_col };
            let conv_bd = if conv_hov { accent_blue } else { card_border };
            draw_round_box(mem_dc, &conv_r, conv_fill, conv_bd, self.sc(6));

            let sample_txt = self
                .config
                .fx_watchlist
                .first()
                .and_then(|p| {
                    self.fx_quotes.get(&p.key()).map(|q| {
                        format!(
                            "⇄ {}   1 {} ≈ {} {}",
                            lang.fx_converter_title(),
                            p.base,
                            format_fx_rate(q.rate),
                            p.quote
                        )
                    })
                })
                .unwrap_or_else(|| format!("⇄ {}", lang.fx_converter_title()));

            let txt_r = RECT {
                left: conv_r.left + self.sc(8),
                top: conv_r.top,
                right: conv_r.right - self.sc(20),
                bottom: conv_r.bottom,
            };
            draw_text(
                mem_dc,
                &sample_txt,
                &txt_r,
                self.fonts.small,
                if conv_hov { text_primary } else { text_muted },
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            let chev_r = RECT {
                left: conv_r.right - self.sc(18),
                top: conv_r.top,
                right: conv_r.right - self.sc(6),
                bottom: conv_r.bottom,
            };
            draw_text(
                mem_dc,
                "›",
                &chev_r,
                self.fonts.body,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );
            hits.push(HitRect {
                rect: conv_r,
                target: HitTarget::FxConverterBar,
            });
            y + bar2_h + self.sc(6)
        }
    }

    /// 繪製總收益摘要列（依目前分頁獨立顯示 TWD 或 USD），回傳更新後的 y 游標
    fn paint_summary_bar(&self, ctx: &PaintCtx, y: i32) -> i32 {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let card_col = ctx.card_col;
            let card_border = ctx.card_border;
            let text_muted = ctx.text_muted;

            let mut y = y;
            let active_market = match self.config.market_filter {
                MarketFilter::TwOnly => Market::Tw,
                MarketFilter::UsOnly => Market::Us,
                MarketFilter::FxOnly => unreachable!(),
            };
            if let Some((p, pct)) =
                compute_market_total_pnl(&self.config.watchlist, &self.quotes, active_market)
            {
                let sum_h = self.sc(26);
                let sum_r = RECT {
                    left: pad,
                    top: y,
                    right: width - pad,
                    bottom: y + sum_h,
                };
                draw_round_box(mem_dc, &sum_r, card_col, card_border, self.sc(6));
                let sum_col = if dark {
                    rgb(250, 204, 72)
                } else {
                    rgb(146, 92, 6)
                };
                let (cur_code, dec) = match active_market {
                    Market::Tw => ("TWD", 0),
                    Market::Us => ("USD", 2),
                };
                let pct = norm_zero_pct(pct);
                let sign = if p > 0.0 { "+" } else { "" };
                let summary_txt = format!(
                    "{}  |  {cur_code} {sign}{} ({sign}{pct:.2}%)",
                    lang.label_total_pnl(),
                    format_number(p, dec)
                );
                let txt_r = RECT {
                    left: sum_r.left + self.sc(8),
                    top: sum_r.top,
                    right: sum_r.right - self.sc(8),
                    bottom: sum_r.bottom,
                };
                let avail_w = (txt_r.right - txt_r.left).max(0);
                let fits_normal = measure_text_width_gdi(mem_dc, &summary_txt, self.fonts.small)
                    <= avail_w
                    || measure_text_width_gdi(mem_dc, &summary_txt, self.fonts.xs) <= avail_w;
                let draw_txt = if fits_normal {
                    summary_txt
                } else {
                    format!(
                        "{}  |  {cur_code} {sign}{} ({sign}{pct:.2}%)",
                        lang.label_total_pnl(),
                        format_compact_amount(p, lang)
                    )
                };
                draw_text_fit(
                    mem_dc,
                    &draw_txt,
                    &txt_r,
                    sum_col,
                    &[self.fonts.small, self.fonts.xs],
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
                y += sum_h + self.sc(6);
            } else if self
                .config
                .watchlist
                .iter()
                .any(|it| it.market == active_market)
            {
                // 無有效持倉報價時，仍畫一條同高提示列，避免版面高度跳動；
                // 並區分「已設定持股但尚無報價」與「尚未設定持股」兩種情境
                let has_position = self
                    .config
                    .watchlist
                    .iter()
                    .any(|it| it.market == active_market && it.has_position());
                let hint_txt = summary_hint(has_position, lang);
                let sum_h = self.sc(26);
                let sum_r = RECT {
                    left: pad,
                    top: y,
                    right: width - pad,
                    bottom: y + sum_h,
                };
                draw_round_box(mem_dc, &sum_r, card_col, card_border, self.sc(6));
                let txt_r = RECT {
                    left: sum_r.left + self.sc(8),
                    top: sum_r.top,
                    right: sum_r.right - self.sc(8),
                    bottom: sum_r.bottom,
                };
                draw_text_fit(
                    mem_dc,
                    hint_txt,
                    &txt_r,
                    text_muted,
                    &[self.fonts.small, self.fonts.xs],
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                );
                y += sum_h + self.sc(6);
            }
            y
        }
    }

    // ----------------------------------------------------------------
    // 3. 自選股／匯率捲動清單卡片（帶裁切區域與細緻捲軸）
    // ----------------------------------------------------------------
    /// 依目前篩選分頁分派至匯率清單或自選股清單繪製
    fn paint_list_area(
        &mut self,
        ctx: &PaintCtx,
        y: i32,
        bottom_bar_h: i32,
        hits: &mut Vec<HitRect>,
    ) {
        let list_top = y;
        // 浮動模式底部 8px 為縮放熱區，清單需保留同樣邊距，避免卡片下緣被縮放判定覆蓋。
        let bottom_gap = if ctx.mode == ViewMode::FloatingWidget {
            self.sc(8)
        } else {
            self.sc(4)
        };
        let list_bottom = (ctx.height - bottom_bar_h - bottom_gap).max(list_top + self.sc(40));

        if self.config.market_filter == MarketFilter::FxOnly {
            self.paint_fx_list(ctx, list_top, list_bottom, hits);
        } else {
            self.paint_stock_list(ctx, list_top, list_bottom, hits);
        }
    }

    /// 繪製匯率自選清單（含空清單提示、卡片與細緻捲軸）
    fn paint_fx_list(
        &mut self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let is_compact = ctx.is_compact;
            let text_muted = ctx.text_muted;

            let gap = self.sc(if is_compact { 6 } else { 7 });
            let card_h = self.sc(if is_compact { 48 } else { 54 });
            let total_h = (self.config.fx_watchlist.len() as i32) * (card_h + gap);
            let view_h = (list_bottom - list_top).max(1);
            self.max_scroll = (total_h - view_h).max(0);
            self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

            let sb_reserve = if self.max_scroll > 0 { self.sc(8) } else { 0 };
            let card_right_edge = width - pad - sb_reserve;

            let saved_dc = SaveDC(mem_dc);
            IntersectClipRect(mem_dc, 0, list_top, width, list_bottom);

            if self.config.fx_watchlist.is_empty() {
                let empty_r = RECT {
                    left: pad,
                    top: list_top,
                    right: width - pad,
                    bottom: list_bottom,
                };
                draw_empty_centered(
                    mem_dc,
                    lang.empty_fx_watchlist(),
                    &empty_r,
                    self.fonts.body,
                    text_muted,
                    self.sc(8),
                );
            } else {
                let mut cy = list_top - self.scroll_y;
                for (idx, pair) in self.config.fx_watchlist.iter().enumerate() {
                    if cy + card_h >= list_top && cy <= list_bottom {
                        let card_r = RECT {
                            left: pad,
                            top: cy,
                            right: card_right_edge,
                            bottom: cy + card_h,
                        };
                        self.paint_fx_card(ctx, pair, idx, card_r, list_top, list_bottom, hits);
                    }

                    cy += card_h + gap;
                }
            }

            // 細緻捲軸（僅在 FX 內容超出高度時顯示）
            if self.max_scroll > 0 {
                self.paint_scrollbar(ctx, list_top, view_h, total_h, true);
            }

            RestoreDC(mem_dc, saved_dc);
        }
    }

    /// 繪製單張匯率卡片（拖曳把手、FX 膠囊、匯率、漲跌幅與貨幣對名稱）
    #[allow(clippy::too_many_arguments)]
    fn paint_fx_card(
        &self,
        ctx: &PaintCtx,
        pair: &FxPair,
        idx: usize,
        card_r: RECT,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let is_compact = ctx.is_compact;
            let card_col = ctx.card_col;
            let card_hover = ctx.card_hover;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let accent_blue = ctx.accent_blue;

            let fx_badge_bg = if dark {
                rgb(18, 72, 64)
            } else {
                rgb(209, 250, 229)
            };
            let fx_badge_fg = if dark {
                rgb(52, 211, 153)
            } else {
                rgb(6, 110, 78)
            };
            let key = pair.key();
            let quote = self.fx_quotes.get(&key);

            let is_hovered = self.hover_card == Some(idx);
            let fill_c = if is_hovered { card_hover } else { card_col };
            let border_c = if self.dragging_fx_idx == Some(idx) {
                accent_blue
            } else if is_hovered {
                if dark {
                    rgb(66, 80, 108)
                } else {
                    rgb(180, 198, 224)
                }
            } else {
                card_border
            };
            draw_round_box(mem_dc, &card_r, fill_c, border_c, self.sc(8));
            push_clipped_hit(hits, card_r, list_top, list_bottom, HitTarget::FxCard(idx));

            let mut lx = card_r.left + self.sc(10);
            if !is_compact {
                let drag_r = RECT {
                    left: lx - self.sc(2),
                    top: card_r.top + self.sc(10),
                    right: lx + self.sc(16),
                    bottom: card_r.top + self.sc(38),
                };
                draw_text(
                    mem_dc,
                    "☰",
                    &drag_r,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                push_clipped_hit(
                    hits,
                    drag_r,
                    list_top,
                    list_bottom,
                    HitTarget::FxDragHandle(idx),
                );
                lx += self.sc(22);
            }

            let row1_top = card_r.top + self.sc(6);
            let row1_h = self.sc(20);
            let mut sx = lx;
            if !is_compact {
                let badge_r = RECT {
                    left: sx,
                    top: row1_top + self.sc(2),
                    right: sx + self.sc(24),
                    bottom: row1_top + row1_h - self.sc(2),
                };
                draw_round_box(mem_dc, &badge_r, fx_badge_bg, fx_badge_bg, self.sc(4));
                draw_text(
                    mem_dc,
                    "FX",
                    &badge_r,
                    self.fonts.badge,
                    fx_badge_fg,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                sx += self.sc(30);
            }

            let right_pad = card_r.right - self.sc(10);
            let rate_min_left = (sx + self.sc(58)).min(right_pad);
            let max_rate_w = (right_pad - rate_min_left).max(0);
            let rate_fonts = [self.fonts.price, self.fonts.name, self.fonts.small_bold];
            let (rate_str, rate_col) = if let Some(q) = quote {
                (
                    format_fx_rate(q.rate),
                    self.price_color(Market::Tw, q.change),
                )
            } else {
                ("--".to_string(), text_muted)
            };
            let rate_w = fit_text_width(mem_dc, &rate_str, &rate_fonts, max_rate_w);
            let rate_r = RECT {
                left: (right_pad - rate_w).max(rate_min_left),
                top: row1_top,
                right: right_pad,
                bottom: row1_top + row1_h,
            };
            draw_text_fit(
                mem_dc,
                &rate_str,
                &rate_r,
                rate_col,
                &rate_fonts,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
            );

            let code_r = RECT {
                left: sx,
                top: row1_top,
                right: (rate_r.left - self.sc(8)).max(sx),
                bottom: row1_top + row1_h,
            };
            draw_text(
                mem_dc,
                &key,
                &code_r,
                self.fonts.name,
                text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );

            let row2_top = row1_top + row1_h + self.sc(1);
            let row2_bot = row1_top + row1_h + self.sc(18);
            let name_right = if let Some(q) = quote {
                let pcol = self.price_color(Market::Tw, q.change);
                let sign = if q.change_percent > 0.0 { "+" } else { "" };
                let chg_pct = norm_zero_pct(q.change_percent);
                let chg_str = if is_compact {
                    format!("{sign}{chg_pct:.2}%")
                } else {
                    format!(
                        "{} ({sign}{chg_pct:.2}%)",
                        format_fx_change(q.change, q.rate),
                    )
                };
                let max_chg_w = ((card_r.right - card_r.left) * 55 / 100).max(self.sc(48));
                let chg_fonts = [self.fonts.small, self.fonts.xs];
                let chg_w = fit_text_width(mem_dc, &chg_str, &chg_fonts, max_chg_w);
                let chg_r = RECT {
                    left: right_pad - chg_w,
                    top: row2_top,
                    right: right_pad,
                    bottom: row2_bot,
                };
                draw_text_fit(
                    mem_dc,
                    &chg_str,
                    &chg_r,
                    pcol,
                    &chg_fonts,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                (chg_r.left - self.sc(8)).max(lx + self.sc(30))
            } else {
                right_pad
            };

            let pair_name = lang.fx_pair_name(&pair.base, &pair.quote);
            let name_r = RECT {
                left: lx,
                top: row2_top,
                right: name_right,
                bottom: row2_bot,
            };
            draw_text(
                mem_dc,
                &pair_name,
                &name_r,
                self.fonts.small,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
        }
    }

    /// 繪製自選股清單（含空清單提示、卡片、鍵盤焦點快取、捲軸與懸停詳細資訊浮動卡）
    fn paint_stock_list(
        &mut self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let is_compact = ctx.is_compact;
            let lang = ctx.lang;

            let indices = self.visible_indices();
            // 快取鍵盤焦點定位資訊（清單可視範圍與各卡矩形）
            self.kbd_cards.clear();
            self.kbd_view = (list_top, list_bottom);

            let allow_drag = !is_compact;

            let gap = self.sc(if is_compact { 6 } else { 7 });
            let mut total_h = 0;
            for &idx in &indices {
                let item = &self.config.watchlist[idx];
                let has_pnl = self
                    .quotes
                    .get(&item.key())
                    .and_then(|q| item.pnl(q.price))
                    .is_some();
                let card_h = self.card_height(is_compact, has_pnl);
                total_h += card_h + gap;
            }
            let view_h = (list_bottom - list_top).max(1);
            self.max_scroll = (total_h - view_h).max(0);
            self.scroll_y = self.scroll_y.clamp(0, self.max_scroll);

            let sb_reserve = if self.max_scroll > 0 { self.sc(8) } else { 0 };
            let card_right_edge = width - pad - sb_reserve;

            let saved_dc = SaveDC(mem_dc);
            IntersectClipRect(mem_dc, 0, list_top, width, list_bottom);

            let mut hovered_card_rect: Option<RECT> = None;

            if indices.is_empty() {
                let empty_r = RECT {
                    left: pad,
                    top: list_top,
                    right: width - pad,
                    bottom: list_bottom,
                };
                draw_empty_centered(
                    mem_dc,
                    lang.empty_watchlist(),
                    &empty_r,
                    self.fonts.body,
                    ctx.text_muted,
                    self.sc(8),
                );
            } else {
                let mut cy = list_top - self.scroll_y;
                for (nth, &idx) in indices.iter().enumerate() {
                    let item = &self.config.watchlist[idx];
                    let quote = self.quotes.get(&item.key());
                    let has_pnl = quote.and_then(|q| item.pnl(q.price)).is_some();
                    let card_h = self.card_height(is_compact, has_pnl);
                    // 快取此可見卡的矩形（供鍵盤焦點捲動定位，不受是否繪製影響）
                    self.kbd_cards.push(RECT {
                        left: pad,
                        top: cy,
                        right: card_right_edge,
                        bottom: cy + card_h,
                    });

                    if cy + card_h >= list_top && cy <= list_bottom {
                        let card_r = RECT {
                            left: pad,
                            top: cy,
                            right: card_right_edge,
                            bottom: cy + card_h,
                        };
                        let is_hovered = self.hover_card == Some(idx);
                        if is_hovered {
                            hovered_card_rect = Some(card_r);
                        }
                        self.paint_stock_card(
                            ctx,
                            item,
                            quote,
                            idx,
                            nth,
                            card_r,
                            allow_drag,
                            list_top,
                            list_bottom,
                            hits,
                        );
                    }

                    cy += card_h + gap;
                }
            }

            // 細緻現代捲軸（僅在內容超出時顯示）
            if self.max_scroll > 0 && total_h > 0 {
                self.paint_scrollbar(ctx, list_top, view_h, total_h, false);
            }

            RestoreDC(mem_dc, saved_dc);

            // ----------------------------------------------------------------
            // 4. 懸停詳細資訊浮動卡（自動避開目前懸停的卡片）
            // ----------------------------------------------------------------
            self.paint_hover_tooltip(ctx, list_top, list_bottom, hovered_card_rect);
        }
    }

    /// 繪製單張自選股卡片（拖曳把手、市場膠囊、代碼、現價、漲跌幅、持股與即時收益）
    #[allow(clippy::too_many_arguments)]
    fn paint_stock_card(
        &self,
        ctx: &PaintCtx,
        item: &StockItem,
        quote: Option<&QuoteData>,
        idx: usize,
        nth: usize,
        card_r: RECT,
        allow_drag: bool,
        list_top: i32,
        list_bottom: i32,
        hits: &mut Vec<HitRect>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let is_compact = ctx.is_compact;
            let card_col = ctx.card_col;
            let card_hover = ctx.card_hover;
            let card_border = ctx.card_border;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let pill_active = ctx.pill_active;
            let pill_hover = ctx.pill_hover;
            let pill_idle = ctx.pill_idle;
            let tw_badge_bg = ctx.tw_badge_bg;
            let tw_badge_fg = ctx.tw_badge_fg;
            let us_badge_bg = ctx.us_badge_bg;
            let us_badge_fg = ctx.us_badge_fg;
            let accent_blue = ctx.accent_blue;
            let hover_target = ctx.hover_target;

            let is_hovered = self.hover_card == Some(idx);
            let fill_c = if is_hovered { card_hover } else { card_col };
            let border_c = if self.dragging_idx == Some(idx) {
                accent_blue
            } else if is_hovered {
                if dark {
                    rgb(66, 80, 108)
                } else {
                    rgb(180, 198, 224)
                }
            } else {
                card_border
            };
            draw_round_box(mem_dc, &card_r, fill_c, border_c, self.sc(8));

            // 鍵盤焦點環（藍色外框，深淺色皆適用）
            if self.kbd_focus == Some(nth) {
                draw_focus_ring(mem_dc, &card_r, accent_blue, self.sc(8), self.sc(2));
            }

            push_clipped_hit(
                hits,
                card_r,
                list_top,
                list_bottom,
                HitTarget::StockCard(idx),
            );

            let mut lx = card_r.left + self.sc(10);
            if allow_drag {
                let drag_r = RECT {
                    left: lx - self.sc(2),
                    top: card_r.top + self.sc(10),
                    right: lx + self.sc(16),
                    bottom: card_r.top + self.sc(38),
                };
                draw_text(
                    mem_dc,
                    "☰",
                    &drag_r,
                    self.fonts.small,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                push_clipped_hit(
                    hits,
                    drag_r,
                    list_top,
                    list_bottom,
                    HitTarget::DragHandle(idx),
                );
                lx += self.sc(22);
            }

            // 第一列：市場膠囊 + 股票代碼 + 「持股」按鈕
            let row1_top = card_r.top + self.sc(6);
            let row1_h = self.sc(20);
            let mut sx = lx;
            let badge_r = RECT {
                left: sx,
                top: row1_top + self.sc(2),
                right: sx + self.sc(24),
                bottom: row1_top + row1_h - self.sc(2),
            };
            let (bbg, bfg) = match item.market {
                Market::Tw => (tw_badge_bg, tw_badge_fg),
                Market::Us => (us_badge_bg, us_badge_fg),
            };
            draw_round_box(mem_dc, &badge_r, bbg, bbg, self.sc(4));
            draw_text(
                mem_dc,
                item.market.badge(),
                &badge_r,
                self.fonts.badge,
                bfg,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER,
            );
            sx += self.sc(30);

            let sym_w = self.sc(if is_compact { 72 } else { 64 });
            let sym_r = RECT {
                left: sx,
                top: row1_top,
                right: sx + sym_w,
                bottom: row1_top + row1_h,
            };
            let sym_col = if dark {
                rgb(156, 168, 188)
            } else {
                rgb(90, 100, 118)
            };
            draw_text(
                mem_dc,
                &item.symbol,
                &sym_r,
                self.fonts.symbol,
                sym_col,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            push_clipped_hit(
                hits,
                sym_r,
                list_top,
                list_bottom,
                HitTarget::OpenQuote(idx),
            );

            let row1_left_end = if !is_compact {
                let pos_btn_r = RECT {
                    left: sx + sym_w + self.sc(2),
                    top: row1_top + self.sc(1),
                    right: sx + sym_w + self.sc(38),
                    bottom: row1_top + row1_h - self.sc(1),
                };
                let pos_hov = hover_target == Some(HitTarget::EditPos(idx));
                let pos_bg = if item.has_position() {
                    pill_active
                } else if pos_hov {
                    pill_hover
                } else {
                    pill_idle
                };
                draw_round_box(mem_dc, &pos_btn_r, pos_bg, card_border, self.sc(4));
                draw_text(
                    mem_dc,
                    lang.btn_edit_pos_short(),
                    &pos_btn_r,
                    self.fonts.badge,
                    if item.has_position() || pos_hov {
                        tw_badge_fg
                    } else {
                        text_muted
                    },
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                );
                push_clipped_hit(
                    hits,
                    pos_btn_r,
                    list_top,
                    list_bottom,
                    HitTarget::EditPos(idx),
                );
                pos_btn_r.right
            } else {
                sym_r.right
            };

            // 右側：現價與漲跌幅（優先計算右側寬度，動態保留左側股名最大空間）
            let right_pad = card_r.right - self.sc(10);
            let price_min_left = (row1_left_end + self.sc(6)).min(right_pad);
            let row2_top = row1_top + row1_h + self.sc(1);
            let row2_bot = row1_top + row1_h + self.sc(18);
            let name_right = if let Some(q) = quote {
                let pcol = self.price_color(item.market, q.change);
                let price_str = format_number(q.price, 2);
                let price_r = RECT {
                    left: price_min_left,
                    top: row1_top,
                    right: right_pad,
                    bottom: row1_top + row1_h,
                };
                draw_text_fit(
                    mem_dc,
                    &price_str,
                    &price_r,
                    pcol,
                    &[self.fonts.price, self.fonts.name, self.fonts.small_bold],
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );

                let c_sign = if q.change > 0.0 { "+" } else { "" };
                let pct_sign = if q.change_percent > 0.0 { "+" } else { "" };
                let chg_pct = norm_zero_pct(q.change_percent);
                let chg_str = format!(
                    "{c_sign}{} ({pct_sign}{chg_pct:.2}%)",
                    format_number(q.change, 2),
                );
                let max_chg_w = ((card_r.right - card_r.left) * 58 / 100).max(self.sc(72));
                let chg_fonts = [self.fonts.small, self.fonts.xs];
                let chg_w = fit_text_width(mem_dc, &chg_str, &chg_fonts, max_chg_w);
                let chg_r = RECT {
                    left: (right_pad - chg_w).max(lx + self.sc(40)),
                    top: row2_top,
                    right: right_pad,
                    bottom: row2_bot,
                };
                draw_text_fit(
                    mem_dc,
                    &chg_str,
                    &chg_r,
                    pcol,
                    &chg_fonts,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );

                // 第三列：持股與即時收益（嚴格位於第二列下方，絕不重疊）
                if let Some((profit, pct)) = item.pnl(q.price) {
                    let mid_x = card_r.left + (card_r.right - card_r.left) / 2 + self.sc(8);
                    let right_left = mid_x - self.sc(18);
                    let dec = if item.market == Market::Tw { 0 } else { 2 };
                    let p_sign = if profit > 0.0 { "+" } else { "" };
                    let pnl_col = self.price_color(item.market, profit);
                    let div_y = row1_top + row1_h + self.sc(21);
                    let pnl_div_col = if dark {
                        rgb(64, 76, 102)
                    } else {
                        rgb(194, 204, 218)
                    };
                    let div_r = RECT {
                        left: lx,
                        top: div_y,
                        right: right_pad,
                        bottom: div_y + self.sc(1).max(1),
                    };
                    let br = CreateSolidBrush(pnl_div_col);
                    FillRect(mem_dc, &div_r, br);
                    DeleteObject(br as _);

                    let row3_top = div_y + self.sc(3);
                    let row3_bot = card_r.bottom - self.sc(4);
                    let is_loss_alert =
                        self.config.loss_alert_pct > 0.0 && pct <= -self.config.loss_alert_pct;
                    let disp_pct = norm_zero_pct(pct);
                    let format_pnl = |amt: String| {
                        if is_loss_alert {
                            format!(
                                "⚠ {} {p_sign}{amt} ({p_sign}{disp_pct:.2}%)",
                                lang.label_pnl(),
                            )
                        } else {
                            format!(
                                "{} {p_sign}{amt} ({p_sign}{disp_pct:.2}%)",
                                lang.label_pnl(),
                            )
                        }
                    };
                    let full_pnl_txt = format_pnl(format_number(profit, dec));
                    let gap = self.sc(6);
                    let row3_w = (right_pad - lx).max(0);
                    // 極窄視窗下為左側持股區保留合理最小寬度（避免被壓至 <= 48px），同時優先保留右側損益數字空間
                    let min_hold_w = self.sc(64).min((row3_w - gap).max(0) * 35 / 100);
                    let pnl_max_left = (right_left - self.sc(42))
                        .max(lx + min_hold_w + gap)
                        .min(right_pad);
                    let pnl_avail_w = (right_pad - pnl_max_left).max(0);
                    let pill_pad = if is_loss_alert { self.sc(12) } else { 0 };
                    let pnl_text_avail = (pnl_avail_w - pill_pad).max(0);
                    let fits_full =
                        measure_text_width_gdi(mem_dc, &full_pnl_txt, self.fonts.small_bold)
                            <= pnl_text_avail
                            || measure_text_width_gdi(mem_dc, &full_pnl_txt, self.fonts.xs_bold)
                                <= pnl_text_avail;
                    let pnl_txt = if fits_full {
                        full_pnl_txt
                    } else {
                        format_pnl(format_compact_amount(profit, lang))
                    };
                    let pnl_font =
                        if measure_text_width_gdi(mem_dc, &pnl_txt, self.fonts.small_bold)
                            <= pnl_text_avail
                        {
                            self.fonts.small_bold
                        } else {
                            self.fonts.xs_bold
                        };
                    let pnl_tw = measure_text_width_gdi(mem_dc, &pnl_txt, pnl_font);
                    let alert_pill_r = if is_loss_alert {
                        let pill_left = (right_pad - pnl_tw - self.sc(12)).max(pnl_max_left);
                        Some(RECT {
                            left: pill_left,
                            top: row3_top + self.sc(1),
                            right: right_pad,
                            bottom: row3_bot - self.sc(1),
                        })
                    } else {
                        None
                    };
                    let pnl_actual_left = (right_pad - pnl_tw).max(pnl_max_left);
                    let hold_right = alert_pill_r
                        .map(|pr| (pr.left - gap).max(lx))
                        .unwrap_or_else(|| (pnl_actual_left - gap).max(lx));
                    let hold_r = RECT {
                        left: lx,
                        top: row3_top,
                        right: hold_right,
                        bottom: row3_bot,
                    };
                    let hold_txt = format!(
                        "{} {} @ {}",
                        lang.label_holding_short(),
                        format_shares(item.shares),
                        format_number(item.avg_cost, 2)
                    );
                    draw_text_fit(
                        mem_dc,
                        &hold_txt,
                        &hold_r,
                        text_muted,
                        &[self.fonts.small_bold, self.fonts.xs_bold],
                        DT_SINGLELINE | DT_VCENTER | DT_LEFT,
                    );
                    let pnl_fonts = [self.fonts.small_bold, self.fonts.xs_bold];
                    if let Some(pill_r) = alert_pill_r {
                        let loss_is_green = self.config.color_scheme.is_red_up(item.market);
                        let (alert_bg, alert_bd, alert_fg) = match (dark, loss_is_green) {
                            (true, true) => {
                                (rgb(18, 86, 54), rgb(52, 211, 130), rgb(220, 255, 236))
                            }
                            (true, false) => {
                                (rgb(132, 34, 34), rgb(240, 82, 82), rgb(255, 234, 226))
                            }
                            (false, true) => {
                                (rgb(220, 252, 231), rgb(22, 163, 74), rgb(15, 110, 50))
                            }
                            (false, false) => {
                                (rgb(254, 226, 222), rgb(220, 68, 55), rgb(185, 28, 28))
                            }
                        };
                        draw_round_box(mem_dc, &pill_r, alert_bg, alert_bd, self.sc(4));
                        let pill_pad_x = self.sc(6).min((pill_r.right - pill_r.left) / 2);
                        let inner_pill_r = RECT {
                            left: pill_r.left + pill_pad_x,
                            top: pill_r.top,
                            right: pill_r.right - pill_pad_x,
                            bottom: pill_r.bottom,
                        };
                        draw_text_fit(
                            mem_dc,
                            &pnl_txt,
                            &inner_pill_r,
                            alert_fg,
                            &pnl_fonts,
                            DT_SINGLELINE | DT_VCENTER | DT_CENTER,
                        );
                    } else {
                        let pnl_r = RECT {
                            left: pnl_max_left,
                            top: row3_top,
                            right: right_pad,
                            bottom: row3_bot,
                        };
                        draw_text_fit(
                            mem_dc,
                            &pnl_txt,
                            &pnl_r,
                            pnl_col,
                            &pnl_fonts,
                            DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                        );
                    }
                }
                (chg_r.left - self.sc(8)).max(lx + self.sc(32))
            } else {
                let wait_r = RECT {
                    left: price_min_left,
                    top: row1_top,
                    right: right_pad,
                    bottom: row1_top + row1_h,
                };
                draw_text(
                    mem_dc,
                    "--",
                    &wait_r,
                    self.fonts.price,
                    text_muted,
                    DT_SINGLELINE | DT_VCENTER | DT_RIGHT,
                );
                right_pad
            };

            // 第二列左：股票名稱
            let name_str = quote
                .map(|q| q.display_name.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&item.name);
            let name_r = RECT {
                left: lx,
                top: row2_top,
                right: name_right,
                bottom: row2_bot,
            };
            draw_text(
                mem_dc,
                name_str,
                &name_r,
                self.fonts.name,
                text_primary,
                DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
            );
            push_clipped_hit(
                hits,
                name_r,
                list_top,
                list_bottom,
                HitTarget::OpenQuote(idx),
            );
        }
    }

    /// 繪製清單右側細緻捲軸（`fx` 為真時採匯率清單樣式，否則採自選股清單樣式）
    fn paint_scrollbar(&self, ctx: &PaintCtx, list_top: i32, view_h: i32, total_h: i32, fx: bool) {
        unsafe {
            let enabled = if fx {
                self.max_scroll > 0
            } else {
                self.max_scroll > 0 && total_h > 0
            };
            if !enabled {
                return;
            }

            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;

            if fx {
                // 細緻捲軸（僅在 FX 內容超出高度時顯示）
                let sb_w = self.sc(4).max(3);
                let sb_x = width - pad - sb_w;
                let thumb_h = ((view_h as f32 * view_h as f32) / total_h.max(1) as f32)
                    .round()
                    .clamp(self.sc(24) as f32, view_h as f32) as i32;
                let track_span = (view_h - thumb_h).max(1);
                let thumb_y = list_top
                    + ((self.scroll_y as f32 / self.max_scroll as f32) * track_span as f32).round()
                        as i32;
                let thumb_r = RECT {
                    left: sb_x,
                    top: thumb_y,
                    right: sb_x + sb_w,
                    bottom: thumb_y + thumb_h,
                };
                let sb_col = if dark {
                    rgb(66, 78, 100)
                } else {
                    rgb(184, 194, 210)
                };
                draw_round_box(mem_dc, &thumb_r, sb_col, sb_col, sb_w);
            } else {
                // 細緻現代捲軸（僅在內容超出時顯示）
                let thumb_h = ((view_h as f32 * view_h as f32 / total_h as f32) as i32)
                    .clamp(self.sc(24), view_h);
                let ratio = self.scroll_y as f32 / self.max_scroll as f32;
                let thumb_y = list_top + ((view_h - thumb_h) as f32 * ratio).round() as i32;
                let sb_r = RECT {
                    left: width - pad - self.sc(4),
                    top: thumb_y,
                    right: width - pad,
                    bottom: thumb_y + thumb_h,
                };
                let sb_col = if dark {
                    rgb(68, 78, 98)
                } else {
                    rgb(185, 195, 210)
                };
                draw_round_box(mem_dc, &sb_r, sb_col, sb_col, self.sc(3));
            }
        }
    }

    // ----------------------------------------------------------------
    // 4. 懸停詳細資訊浮動卡（自動避開目前懸停的卡片）
    // ----------------------------------------------------------------
    /// 繪製懸停於自選股卡片時的詳細資訊浮動卡（開高低、成本基礎、市值與更新時間）
    fn paint_hover_tooltip(
        &self,
        ctx: &PaintCtx,
        list_top: i32,
        list_bottom: i32,
        hovered_card_rect: Option<RECT>,
    ) {
        unsafe {
            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let pad = ctx.pad;
            let dark = ctx.dark;
            let lang = ctx.lang;
            let text_primary = ctx.text_primary;
            let text_muted = ctx.text_muted;
            let accent_blue = ctx.accent_blue;

            if let (Some(hidx), Some(card_r)) = (self.hover_card, hovered_card_rect)
                && self.dragging_idx.is_none()
                && let Some(item) = self.config.watchlist.get(hidx)
                && let Some(q) = self.quotes.get(&item.key())
            {
                let mut lines = vec![format!(
                    "{} ({})  {}{:.2}",
                    q.display_name,
                    q.symbol,
                    lang.prev_close(),
                    q.prev_close
                )];
                let mut ohl = Vec::new();
                if let Some(o) = q.open {
                    ohl.push(format!("{}{o:.2}", lang.open_price()));
                }
                if let (Some(h), Some(l)) = (q.high, q.low) {
                    ohl.push(format!("{}{h:.2}/{l:.2}", lang.high_low()));
                }
                if !ohl.is_empty() {
                    lines.push(ohl.join("  "));
                }
                if item.pnl(q.price).is_some() {
                    let cost_basis = item.shares * item.avg_cost;
                    let market_val = item.shares * q.price;
                    if cost_basis.is_finite() && market_val.is_finite() {
                        let dec = if item.market == Market::Tw { 0 } else { 2 };
                        let combined = format!(
                            "{}{}  {}{}",
                            lang.label_cost_basis(),
                            format_number(cost_basis, dec),
                            lang.label_market_value(),
                            format_number(market_val, dec)
                        );
                        let tip_inner_w = (width - pad * 2 - self.sc(28)).max(0);
                        if measure_text_width_gdi(mem_dc, &combined, self.fonts.small)
                            <= tip_inner_w
                        {
                            lines.push(combined);
                        } else {
                            lines.push(format!(
                                "{}{}",
                                lang.label_cost_basis(),
                                format_number(cost_basis, dec)
                            ));
                            lines.push(format!(
                                "{}{}",
                                lang.label_market_value(),
                                format_number(market_val, dec)
                            ));
                        }
                    }
                }
                lines.push(lang.source_updated(q.source, &q.updated_at));

                let line_h = self.sc(17);
                let tip_h = lines.len() as i32 * line_h + self.sc(12);
                // 若下方有空間則顯示在卡片下方，否則顯示在卡片上方
                let tip_top = if card_r.bottom + self.sc(4) + tip_h <= list_bottom {
                    card_r.bottom + self.sc(4)
                } else {
                    (card_r.top - tip_h - self.sc(4)).max(list_top)
                };
                let tip_r = RECT {
                    left: pad + self.sc(4),
                    top: tip_top,
                    right: width - pad - self.sc(4),
                    bottom: (tip_top + tip_h).min(list_bottom),
                };
                let tip_bg = if dark {
                    rgb(20, 26, 38)
                } else {
                    rgb(252, 253, 255)
                };
                draw_round_box(mem_dc, &tip_r, tip_bg, accent_blue, self.sc(7));
                for (i, ln) in lines.iter().enumerate() {
                    let lr = RECT {
                        left: tip_r.left + self.sc(10),
                        top: tip_r.top + self.sc(6) + (i as i32) * line_h,
                        right: tip_r.right - self.sc(10),
                        bottom: tip_r.top + self.sc(6) + ((i as i32) + 1) * line_h,
                    };
                    draw_text(
                        mem_dc,
                        ln,
                        &lr,
                        self.fonts.small,
                        if i == 0 { text_primary } else { text_muted },
                        DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
                    );
                }
            }
        }
    }

    // ----------------------------------------------------------------
    // 5. 底部狀態列
    // ----------------------------------------------------------------
    /// 繪製底部狀態列（狀態／錯誤訊息、鍵盤操作提示與刷新頻率標籤）
    fn paint_status_bar(&self, ctx: &PaintCtx, bottom_bar_h: i32, hits: &mut Vec<HitRect>) {
        unsafe {
            if bottom_bar_h <= 0 {
                return;
            }

            let mem_dc = ctx.mem_dc;
            let width = ctx.width;
            let height = ctx.height;
            let dark = ctx.dark;
            let pad = ctx.pad;
            let lang = ctx.lang;
            let divider_col = ctx.divider_col;
            let text_muted = ctx.text_muted;

            draw_hline(mem_dc, pad, width - pad, height - bottom_bar_h, divider_col);
            let bar_r = RECT {
                left: 0,
                top: height - bottom_bar_h + 1,
                right: width,
                bottom: height,
            };
            let config_readonly = self.config.skip_save_on_unbacked;
            let status_owned;
            let status_str = if config_readonly {
                lang.status_config_readonly()
            } else if let Some(err) = &self.last_error {
                // 錯誤時將「點擊查看詳情」前置，確保過長錯誤訊息省略時仍可辨識操作入口
                status_owned = format!("⚠ [{}] {}", lang.hint_view_error(), err.summary(lang));
                status_owned.as_str()
            } else {
                match self.worker_status {
                    WorkerStatus::Initializing => lang.status_init(),
                    WorkerStatus::Updating => lang.status_updating(),
                    WorkerStatus::Updated => {
                        if let Some(hms) = &self.last_updated_hms {
                            status_owned = format!("{} {hms}", lang.status_updated());
                            status_owned.as_str()
                        } else {
                            lang.status_updated()
                        }
                    }
                    WorkerStatus::IdleClosed => lang.status_idle_closed(),
                }
            };
            let status_col = if config_readonly {
                if dark {
                    rgb(245, 158, 11)
                } else {
                    rgb(180, 83, 9)
                }
            } else if self.last_error.is_some() {
                if dark {
                    rgb(245, 130, 100)
                } else {
                    rgb(185, 45, 20)
                }
            } else {
                text_muted
            };
            let refresh_txt = lang.refresh_label(self.config.refresh_mode);
            let rw =
                measure_text_width_gdi(mem_dc, refresh_txt, self.fonts.small).min(self.sc(120));
            let right_r = RECT {
                left: (width - pad - rw - self.sc(2)).max(pad),
                top: bar_r.top,
                right: width - pad,
                bottom: bar_r.bottom,
            };
            let left_r = RECT {
                left: pad,
                top: bar_r.top,
                right: (right_r.left - self.sc(8)).max(pad),
                bottom: bar_r.bottom,
            };
            // 有鍵盤焦點（且無錯誤、非唯讀）時，左側改顯示鍵盤操作提示（左列較寬，避免截斷）
            let show_kbd_hint = should_show_kbd_hint(
                config_readonly,
                self.last_error.is_some(),
                self.kbd_focus.is_some(),
            );
            let left_text = if show_kbd_hint {
                lang.hint_keyboard()
            } else {
                status_str
            };
            // 有錯誤時維持固定字型與結尾省略（保留前置操作入口），一般提示則嘗試 small/xs 降階防截斷
            if !config_readonly && self.last_error.is_some() {
                draw_text(
                    mem_dc,
                    left_text,
                    &left_r,
                    self.fonts.small,
                    status_col,
                    DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS,
                );
                hits.push(HitRect {
                    rect: left_r,
                    target: HitTarget::ErrorDetail,
                });
            } else {
                draw_text_fit(
                    mem_dc,
                    left_text,
                    &left_r,
                    status_col,
                    &[self.fonts.small, self.fonts.xs],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            // 右側固定顯示刷新頻率標籤
            draw_text(
                mem_dc,
                refresh_txt,
                &right_r,
                self.fonts.small,
                text_muted,
                DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS,
            );
        }
    }
}

unsafe fn draw_hline(hdc: HDC, x1: i32, x2: i32, y: i32, color: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, color);
        let old = SelectObject(hdc, pen as _);
        MoveToEx(hdc, x1, y, ptr::null_mut());
        LineTo(hdc, x2, y);
        SelectObject(hdc, old);
        DeleteObject(pen as _);
    }
}

unsafe fn draw_round_box(hdc: HDC, r: &RECT, fill: u32, border: u32, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, brush as _);
        let old_p = SelectObject(hdc, pen as _);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush as _);
        DeleteObject(pen as _);
    }
}

unsafe fn draw_dot(hdc: HDC, cx: i32, cy: i32, r: i32, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let pen = CreatePen(PS_SOLID, 1, color);
        let old_b = SelectObject(hdc, brush as _);
        let old_p = SelectObject(hdc, pen as _);
        Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush as _);
        DeleteObject(pen as _);
    }
}

/// 以指定粗細的描邊繪製圓角焦點框（不填色，用於鍵盤焦點環）
unsafe fn draw_focus_ring(hdc: HDC, r: &RECT, color: u32, radius: i32, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old_p = SelectObject(hdc, pen as _);
        let old_b = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(pen as _);
    }
}

unsafe fn draw_text(hdc: HDC, text: &str, rect: &RECT, font: HFONT, color: u32, flags: u32) {
    unsafe {
        let old_f = SelectObject(hdc, font as _);
        SetTextColor(hdc, color);
        let mut r = *rect;
        let w = to_wide(text);
        DrawTextW(
            hdc,
            w.as_ptr(),
            (w.len() - 1) as i32,
            &mut r,
            flags | DT_NOPREFIX,
        );
        SelectObject(hdc, old_f);
    }
}

/// 計算文字在字型清單中第一個不超過 `max_w` 的寬度；若全數超過則回傳最後字型寬度並夾在 `max_w` 內
fn fit_text_width(dc: HDC, text: &str, fonts: &[HFONT], max_w: i32) -> i32 {
    for &f in fonts {
        let w = measure_text_width_gdi(dc, text, f);
        if w <= max_w {
            return w;
        }
    }
    fonts
        .last()
        .map(|&f| measure_text_width_gdi(dc, text, f).min(max_w))
        .unwrap_or(0)
}

/// 繪製可自動換行且水平、垂直雙向置中的空清單提示文字
unsafe fn draw_empty_centered(
    dc: HDC,
    text: &str,
    area: &RECT,
    font: HFONT,
    color: u32,
    h_pad: i32,
) {
    if text.is_empty() {
        return;
    }
    let inner_l = area.left + h_pad;
    let inner_r = (area.right - h_pad).max(inner_l + 20);
    unsafe {
        let old_f = SelectObject(dc, font as _);
        SetTextColor(dc, color);
        let w = to_wide(text);
        let len = (w.len() - 1) as i32;
        let mut calc_r = RECT {
            left: inner_l,
            top: area.top,
            right: inner_r,
            bottom: area.bottom,
        };
        DrawTextW(
            dc,
            w.as_ptr(),
            len,
            &mut calc_r,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        let th = (calc_r.bottom - calc_r.top).max(1);
        let top = (area.top + ((area.bottom - area.top - th) / 2)).max(area.top);
        let mut draw_r = RECT {
            left: inner_l,
            top,
            right: inner_r,
            bottom: area.bottom,
        };
        DrawTextW(
            dc,
            w.as_ptr(),
            len,
            &mut draw_r,
            DT_WORDBREAK | DT_CENTER | DT_NOPREFIX,
        );
        SelectObject(dc, old_f);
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
            Ok(())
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
    st.last_error = None;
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
    st.last_error = None;
    st.worker_status = WorkerStatus::Updating;
    st.repaint();
}

/// 刪除自選股前跳出主題確認框（含標的代碼／名稱與持股提醒）；回傳 `true` 表示確認刪除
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

unsafe extern "system" fn main_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppState> };
    if ptr.is_null() {
        if msg == WM_GETMINMAXINFO {
            if lparam == 0 {
                return 0;
            }
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) };
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            mmi.ptMinTrackSize.x = sc(260);
            mmi.ptMinTrackSize.y = sc(200);
            return 0;
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state_rc = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    let cell: &RefCell<AppState> = &state_rc;

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            cell.borrow_mut().paint();
            0
        }
        WM_APP_WORKER_EVENT => {
            cell.borrow_mut().drain_worker_events();
            0
        }
        WM_APP_AUTO_UPDATE => {
            let prompt_info = {
                let mut st = cell.borrow_mut();
                if let Some((latest_version, download_url)) = st.pending_auto_update.take() {
                    Some((latest_version, download_url, st.config.clone()))
                } else {
                    st.update_rx.take().and_then(|rx| {
                        if let Ok(Ok(info)) = rx.try_recv() {
                            st.config.last_update_check = Utc::now().timestamp();
                            st.config.save();
                            if info.has_update {
                                Some((info.latest_version, info.download_url, st.config.clone()))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    })
                }
            };
            if let Some((latest_version, download_url, cfg_copy)) = prompt_info {
                if unsafe { IsWindowEnabled(hwnd) } == 0 {
                    cell.borrow_mut().pending_auto_update = Some((latest_version, download_url));
                    return 0;
                }
                if open_update_prompt_dialog(hwnd, &cfg_copy, &latest_version) {
                    open_url_in_browser(&download_url);
                }
            }
            0
        }
        WM_ENABLE => {
            if wparam != 0
                && cell
                    .try_borrow()
                    .is_ok_and(|st| st.pending_auto_update.is_some())
            {
                unsafe {
                    PostMessageW(hwnd, WM_APP_AUTO_UPDATE, 0, 0);
                }
            }
            0
        }
        WM_APP_DETAIL_POS_SAVED => {
            let saves = take_pending_pos_saves();
            if !saves.is_empty() {
                let dark = cell.borrow().config.dark_mode;
                let save_err = {
                    let mut st = cell.borrow_mut();
                    let prev_cfg = st.config.clone();
                    let mut changed = false;
                    for (key, shares, avg_cost) in saves {
                        if let Some(target) =
                            st.config.watchlist.iter_mut().find(|i| i.key() == key)
                        {
                            target.shares = shares;
                            target.avg_cost = avg_cost;
                            changed = true;
                        }
                    }
                    if changed {
                        let res = st.try_save_and_sync_or_rollback(prev_cfg);
                        st.repaint();
                        res.err()
                    } else {
                        None
                    }
                };
                if let Some((lang, err)) = save_err {
                    show_save_failed_alert(hwnd, dark, lang, &err);
                }
            }
            0
        }
        WM_APP_DETAIL_POS_SAVE_SYNC => {
            if lparam != 0 {
                let req = unsafe { &mut *(lparam as *mut DetailPosSaveSyncReq) };
                let mut st = cell.borrow_mut();
                if let Some(idx) = st.config.watchlist.iter().position(|i| i.key() == req.key) {
                    let prev_cfg = st.config.clone();
                    st.config.watchlist[idx].shares = req.shares;
                    st.config.watchlist[idx].avg_cost = req.avg_cost;
                    req.result = st.try_save_and_sync_or_rollback(prev_cfg);
                    st.repaint();
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let (len, cur) = {
                let st = cell.borrow();
                (st.visible_indices().len(), st.kbd_focus)
            };
            match vk {
                VK_UP | VK_DOWN => {
                    if len > 0 {
                        let next = next_kbd_focus(cur, len, vk == VK_UP).unwrap_or(0);
                        let mut st = cell.borrow_mut();
                        st.kbd_focus = Some(next);
                        // 確保焦點卡完整顯示於可視範圍
                        st.ensure_kbd_visible(next);
                        st.repaint();
                    }
                    0
                }
                VK_LEFT | VK_RIGHT => {
                    // 在 [台股, 美股, 匯率] 間循環切換分頁
                    let order = [
                        MarketFilter::TwOnly,
                        MarketFilter::UsOnly,
                        MarketFilter::FxOnly,
                    ];
                    let cur_filter = cell.borrow().config.market_filter;
                    let cur_pos = order.iter().position(|f| *f == cur_filter).unwrap_or(0);
                    let next_pos = cycled_index(cur_pos, order.len(), vk == VK_LEFT);
                    switch_market_filter(cell, order[next_pos]);
                    0
                }
                VK_RETURN => {
                    if let Some(nth) = cur {
                        let idx_opt = cell.borrow().visible_indices().get(nth).copied();
                        if let Some(idx) = idx_opt {
                            let detail_args = {
                                let st = cell.borrow();
                                st.config.watchlist.get(idx).cloned().map(|item| {
                                    let initial_quote = st.quotes.get(&item.key()).cloned();
                                    (item, initial_quote, st.config.clone())
                                })
                            };
                            if let Some((item, initial_quote, cfg_copy)) = detail_args {
                                open_stock_detail_window(hwnd, idx, item, initial_quote, cfg_copy);
                            }
                        }
                    }
                    0
                }
                VK_E => {
                    if let Some(nth) = cur {
                        let idx_opt = cell.borrow().visible_indices().get(nth).copied();
                        if let Some(idx) = idx_opt {
                            open_edit_position(cell, idx);
                        }
                    }
                    0
                }
                VK_DELETE | VK_BACK => {
                    if let Some(nth) = cur {
                        // 先取股票資訊（單次借用），離開借用後才彈確認框（避免跨 RefCell 借用重入）
                        let info_opt = {
                            let st = cell.borrow();
                            st.visible_indices().get(nth).copied().and_then(|idx| {
                                st.stock_delete_info(idx).map(|(key, sym, name, has_pos)| {
                                    (
                                        st.hwnd,
                                        st.config.dark_mode,
                                        st.lang(),
                                        key,
                                        sym,
                                        name,
                                        has_pos,
                                    )
                                })
                            })
                        };
                        if let Some((hwnd2, dark, lang, key, sym, name, has_pos)) = info_opt
                            && confirm_delete_stock(hwnd2, dark, lang, &sym, &name, has_pos)
                            && unsafe { IsWindow(hwnd2) } != 0
                        {
                            delete_watch_item(cell, &key);
                        }
                    }
                    0
                }
                VK_ESCAPE => {
                    let cancelled = cell.borrow_mut().cancel_drag();
                    if cancelled {
                        unsafe {
                            ReleaseCapture();
                        }
                        return 0;
                    }
                    unsafe {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    0
                }
                _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
            }
        }
        WM_NCHITTEST => {
            let is_floating = cell.borrow().config.view_mode == ViewMode::FloatingWidget;
            if is_floating {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let border = cell.borrow().sc(8);
                return unsafe { floating_resize_code(hwnd, x, y, border) } as LRESULT;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam & 0xFFFF) as u32;
            let resize_cursor = match hit {
                HTLEFT | HTRIGHT => Some(IDC_SIZEWE),
                HTTOP | HTBOTTOM => Some(IDC_SIZENS),
                HTTOPLEFT | HTBOTTOMRIGHT => Some(IDC_SIZENWSE),
                HTTOPRIGHT | HTBOTTOMLEFT => Some(IDC_SIZENESW),
                _ => None,
            };
            if let Some(c) = resize_cursor {
                unsafe {
                    SetCursor(LoadCursorW(ptr::null_mut(), c));
                }
                return 1;
            }
            if hit == HTCLIENT {
                let is_btn = cell.borrow().hover_target.is_some_and(|t| t.is_button());
                if is_btn {
                    unsafe {
                        SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND));
                    }
                    return 1;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_GETMINMAXINFO => {
            if lparam == 0 {
                return 0;
            }
            let (min_x, min_y) = {
                let st = cell.borrow();
                match st.config.view_mode {
                    ViewMode::Standard => {
                        st.outer_size_for_client(300.0, 220.0, WS_OVERLAPPEDWINDOW)
                    }
                    ViewMode::FloatingWidget => (st.sc(260), st.sc(200)),
                }
            };
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            mmi.ptMinTrackSize.x = min_x;
            mmi.ptMinTrackSize.y = min_y;
            0
        }
        WM_ACTIVATE => {
            {
                let mut st = cell.borrow_mut();
                st.is_focused = (wparam & 0xFFFF) != 0;
                st.sync_keep_awake();
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETFOCUS => {
            let mut st = cell.borrow_mut();
            st.is_focused = true;
            st.sync_keep_awake();
            0
        }
        WM_KILLFOCUS => {
            let cancelled = {
                let mut st = cell.borrow_mut();
                st.is_focused = false;
                let c = st.cancel_drag();
                st.sync_keep_awake();
                c
            };
            if cancelled {
                unsafe {
                    ReleaseCapture();
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut st) = cell.try_borrow_mut() {
                st.cancel_drag();
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as u32).max(96);
            {
                let mut st = cell.borrow_mut();
                if new_dpi != st.fonts.dpi {
                    let lang = st.fonts.lang;
                    st.fonts.destroy();
                    st.fonts = FontSet::new(new_dpi, lang);
                    st.backbuf.destroy();
                }
            }
            if lparam != 0 {
                let suggested = unsafe { *(lparam as *const RECT) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            update_floating_region(cell);
            cell.borrow().repaint();
            0
        }
        WM_SIZE => {
            let is_min = wparam == SIZE_MINIMIZED as usize;
            {
                let mut st = cell.borrow_mut();
                if is_min != st.last_minimized {
                    st.last_minimized = is_min;
                    st.sync_keep_awake();
                    if let Some(w) = &st.worker {
                        let _ = w.tx.send(WorkerCommand::SetMinimized(is_min));
                    }
                }
                if is_min {
                    st.backbuf.destroy();
                } else {
                    st.capture_geometry();
                }
            }
            if !is_min {
                update_floating_region(cell);
                cell.borrow().repaint();
            }
            0
        }
        WM_MOVE => {
            cell.borrow_mut().capture_geometry();
            0
        }
        WM_EXITSIZEMOVE => {
            let mut st = cell.borrow_mut();
            st.capture_geometry();
            st.config.save();
            0
        }
        WM_MOUSEWHEEL => {
            let mut st = cell.borrow_mut();
            let delta = ((wparam >> 16) as i16) as i32;
            let step = st.sc(delta / 3);
            st.scroll_y = (st.scroll_y - step).clamp(0, st.max_scroll);
            st.repaint();
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

            let need_track = {
                let mut st = cell.borrow_mut();
                let was = st.tracking_mouse;
                if !was {
                    st.tracking_mouse = true;
                }
                !was
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    TrackMouseEvent(&mut tme);
                }
            }

            let swapped = {
                let mut st = cell.borrow_mut();
                if let Some(from_idx) = st.dragging_fx_idx {
                    if let Some(HitTarget::FxCard(to_idx) | HitTarget::FxDragHandle(to_idx)) =
                        st.hit_test(x, y)
                        && from_idx != to_idx
                        && from_idx < st.config.fx_watchlist.len()
                        && to_idx < st.config.fx_watchlist.len()
                    {
                        let item = st.config.fx_watchlist.remove(from_idx);
                        st.config.fx_watchlist.insert(to_idx, item);
                        st.dragging_fx_idx = Some(to_idx);
                        st.drag_dirty = true;
                        st.repaint();
                        true
                    } else {
                        false
                    }
                } else if let Some(from_idx) = st.dragging_idx {
                    if let Some(
                        HitTarget::StockCard(to_idx)
                        | HitTarget::DragHandle(to_idx)
                        | HitTarget::OpenQuote(to_idx)
                        | HitTarget::EditPos(to_idx),
                    ) = st.hit_test(x, y)
                        && from_idx != to_idx
                        && from_idx < st.config.watchlist.len()
                        && to_idx < st.config.watchlist.len()
                    {
                        let old_visible = st.visible_indices();
                        let item = st.config.watchlist.remove(from_idx);
                        st.config.watchlist.insert(to_idx, item);
                        let new_visible = st.visible_indices();
                        st.remap_stock_hit_indices(&old_visible, &new_visible);
                        st.dragging_idx = Some(to_idx);
                        st.drag_dirty = true;
                        st.repaint();
                        true
                    } else {
                        false
                    }
                } else {
                    let hit = st.hit_test(x, y);
                    let new_hover_card = match hit {
                        Some(
                            HitTarget::StockCard(i)
                            | HitTarget::EditPos(i)
                            | HitTarget::OpenQuote(i)
                            | HitTarget::DragHandle(i)
                            | HitTarget::FxCard(i)
                            | HitTarget::FxDragHandle(i),
                        ) => Some(i),
                        _ => None,
                    };
                    // 滑鼠操作時清除鍵盤焦點（鍵盤操作時才設為 Some）
                    let mut changed = hit != st.hover_target || new_hover_card != st.hover_card;
                    if st.kbd_focus.is_some() {
                        st.kbd_focus = None;
                        changed = true;
                    }
                    if changed {
                        st.hover_target = hit;
                        st.hover_card = new_hover_card;
                        st.repaint();
                    }
                    false
                }
            };
            if swapped {
                unsafe {
                    UpdateWindow(hwnd);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut st = cell.borrow_mut();
            st.tracking_mouse = false;
            if st.hover_target.is_some() || st.hover_card.is_some() {
                st.hover_target = None;
                st.hover_card = None;
                st.repaint();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (hit, is_floating) = {
                let st = cell.borrow();
                (
                    st.hit_test(x, y),
                    st.config.view_mode == ViewMode::FloatingWidget,
                )
            };
            match hit {
                Some(HitTarget::DragTitle) if is_floating => unsafe {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                },
                Some(HitTarget::Mode(new_mode)) => {
                    let action = {
                        let mut st = cell.borrow_mut();
                        if st.config.view_mode != new_mode {
                            let prev_cfg = st.config.clone();
                            let dark = st.config.dark_mode;
                            st.capture_geometry();
                            st.config.view_mode = new_mode;
                            if new_mode == ViewMode::FloatingWidget {
                                st.config.always_on_top = true;
                            }
                            Some((st.try_save_and_sync_or_rollback(prev_cfg), dark))
                        } else {
                            None
                        }
                    };
                    if let Some((save_res, dark)) = action {
                        match save_res {
                            Ok(()) => {
                                apply_window_style(cell, true);
                                let mut st = cell.borrow_mut();
                                st.sync_keep_awake();
                                st.repaint();
                            }
                            Err((lang, err)) => {
                                cell.borrow().repaint();
                                show_save_failed_alert(hwnd, dark, lang, &err);
                            }
                        }
                    }
                }
                Some(HitTarget::TogglePin) => {
                    let (save_res, dark) = {
                        let mut st = cell.borrow_mut();
                        let prev_cfg = st.config.clone();
                        let dark = st.config.dark_mode;
                        st.config.always_on_top = !st.config.always_on_top;
                        (st.try_save_and_sync_or_rollback(prev_cfg), dark)
                    };
                    match save_res {
                        Ok(()) => {
                            apply_window_style(cell, false);
                            cell.borrow().repaint();
                        }
                        Err((lang, err)) => {
                            cell.borrow().repaint();
                            show_save_failed_alert(hwnd, dark, lang, &err);
                        }
                    }
                }
                Some(HitTarget::Refresh) => {
                    trigger_force_refresh(cell);
                }
                Some(HitTarget::AddStock) => {
                    let (is_fx, cfg_copy) = {
                        let st = cell.borrow();
                        (
                            st.config.market_filter == MarketFilter::FxOnly,
                            st.config.clone(),
                        )
                    };
                    if is_fx {
                        open_add_fx_dialog(hwnd, &cfg_copy, |pair| {
                            let k = pair.key();
                            let mut st = cell.borrow_mut();
                            if st.config.fx_watchlist.iter().any(|x| x.key() == k) {
                                return Ok(());
                            }
                            let prev_cfg = st.config.clone();
                            st.config.fx_watchlist.push(pair.clone());
                            let res = st.try_save_and_sync_or_rollback(prev_cfg);
                            st.repaint();
                            res
                        });
                    } else {
                        open_add_stock_dialog(hwnd, &cfg_copy, |item| {
                            let k = item.key();
                            let mut st = cell.borrow_mut();
                            if st.config.watchlist.iter().any(|x| x.key() == k) {
                                return Ok(());
                            }
                            let prev_cfg = st.config.clone();
                            st.config.watchlist.push(item.clone());
                            let res = st.try_save_and_sync_or_rollback(prev_cfg);
                            st.repaint();
                            res
                        });
                    }
                }
                Some(HitTarget::Settings) => {
                    let mut cfg_copy = cell.borrow().config.clone();
                    let prev_check = cfg_copy.last_update_check;
                    let saved_cfg = open_settings_dialog(hwnd, &mut cfg_copy, |new_cfg| {
                        let mut st = cell.borrow_mut();
                        let prev_cfg = st.config.clone();
                        // 僅合併設定對話框可編輯欄位，保留自選清單與視窗位置記憶
                        st.config.dark_mode = new_cfg.dark_mode;
                        st.config.opacity = new_cfg.opacity;
                        st.config.color_scheme = new_cfg.color_scheme;
                        st.config.language = new_cfg.language;
                        st.config.refresh_mode = new_cfg.refresh_mode;
                        st.config.smart_market_hours = new_cfg.smart_market_hours;
                        st.config.pause_when_minimized = new_cfg.pause_when_minimized;
                        st.config.include_us_extended = new_cfg.include_us_extended;
                        st.config.loss_alert_pct = new_cfg.loss_alert_pct;
                        st.config.always_on_top = new_cfg.always_on_top;
                        st.config.last_update_check = new_cfg.last_update_check;
                        let res = st.try_save_and_sync_or_rollback(prev_cfg);
                        let new_lang = st.lang();
                        if new_lang != st.fonts.lang {
                            st.fonts.destroy();
                            st.fonts = FontSet::new(st.fonts.dpi, new_lang);
                        }
                        st.repaint();
                        res
                    });
                    if saved_cfg.is_some() {
                        if unsafe { IsWindow(hwnd) } != 0 {
                            apply_window_style(cell, false);
                            cell.borrow().repaint();
                        }
                    } else if cfg_copy.last_update_check != prev_check
                        && unsafe { IsWindow(hwnd) } != 0
                    {
                        let mut st = cell.borrow_mut();
                        st.config.last_update_check = cfg_copy.last_update_check;
                        st.config.save();
                    }
                }
                Some(HitTarget::CloseApp) => unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                },
                Some(HitTarget::Filter(f)) => {
                    switch_market_filter(cell, f);
                }
                Some(HitTarget::EditPos(idx)) => {
                    open_edit_position(cell, idx);
                }
                Some(HitTarget::OpenQuote(idx)) => {
                    let detail_args = {
                        let st = cell.borrow();
                        st.config.watchlist.get(idx).cloned().map(|item| {
                            let initial_quote = st.quotes.get(&item.key()).cloned();
                            (item, initial_quote, st.config.clone())
                        })
                    };
                    if let Some((item, initial_quote, cfg_copy)) = detail_args {
                        open_stock_detail_window(hwnd, idx, item, initial_quote, cfg_copy);
                    }
                }
                Some(HitTarget::DragHandle(idx)) => {
                    {
                        let mut st = cell.borrow_mut();
                        st.drag_prev_cfg = Some(st.config.clone());
                        st.dragging_idx = Some(idx);
                    }
                    unsafe {
                        SetCapture(hwnd);
                    }
                    cell.borrow().repaint();
                }
                Some(HitTarget::FxConverterBar) => {
                    open_fx_converter_for(cell, None);
                }
                Some(HitTarget::FxDragHandle(idx)) => {
                    {
                        let mut st = cell.borrow_mut();
                        st.drag_prev_cfg = Some(st.config.clone());
                        st.dragging_fx_idx = Some(idx);
                    }
                    unsafe {
                        SetCapture(hwnd);
                    }
                    cell.borrow().repaint();
                }
                Some(HitTarget::ErrorDetail) => {
                    // 狀態列錯誤：開啟完整錯誤詳情；按下重新整理則強制刷新
                    let (diag_opt, cfg_copy) = {
                        let st = cell.borrow();
                        let lang = st.lang();
                        (
                            st.last_error.as_ref().map(|e| e.diagnostic(lang)),
                            st.config.clone(),
                        )
                    };
                    if let Some(diag) = diag_opt
                        && open_error_detail_dialog(hwnd, &diag, &cfg_copy)
                    {
                        trigger_force_refresh(cell);
                    }
                }
                _ => {}
            }
            0
        }
        WM_LBUTTONUP => {
            let is_dragging = {
                let st = cell.borrow();
                st.dragging_idx.is_some() || st.dragging_fx_idx.is_some()
            };
            if is_dragging {
                let (save_err, dark) = {
                    let mut st = cell.borrow_mut();
                    (st.end_drag(), st.config.dark_mode)
                };
                unsafe {
                    ReleaseCapture();
                }
                if let Some((lang, err)) = save_err {
                    show_save_failed_alert(hwnd, dark, lang, &err);
                }
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let hit = cell.borrow().hit_test(x, y);
            if let Some(HitTarget::StockCard(idx) | HitTarget::EditPos(idx)) = hit {
                open_edit_position(cell, idx);
            }
            0
        }
        WM_RBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let hit = cell.borrow().hit_test(x, y);
            match hit {
                Some(
                    HitTarget::StockCard(idx)
                    | HitTarget::EditPos(idx)
                    | HitTarget::OpenQuote(idx)
                    | HitTarget::DragHandle(idx),
                ) => {
                    show_context_menu(cell, idx);
                }
                Some(HitTarget::FxCard(idx) | HitTarget::FxDragHandle(idx)) => {
                    show_fx_context_menu(cell, idx);
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            {
                let mut st = cell.borrow_mut();
                st.capture_geometry();
                st.config.save();
            }
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_DESTROY => {
            close_all_detail_windows();
            {
                let mut st = cell.borrow_mut();
                if st.preventing_sleep {
                    st.preventing_sleep = false;
                    set_prevent_sleep(false);
                }
                if let Some(w) = &st.worker {
                    let _ = w.tx.send(WorkerCommand::Shutdown);
                }
                st.fonts.destroy();
                st.backbuf.destroy();
            }
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(ptr));
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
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
            fx_quotes: HashMap::new(),
            worker: None,
            worker_status: WorkerStatus::Initializing,
            last_error: None,
            last_updated_hms: None,
            tw_period: None,
            us_period: None,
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
mod tests {
    use super::*;
    use crate::config::StockItem;

    fn mk_quote(sym: &str, market: Market, price: f64) -> QuoteData {
        QuoteData {
            symbol: sym.into(),
            display_name: sym.into(),
            market,
            price,
            prev_close: price,
            change: 0.0,
            change_percent: 0.0,
            open: None,
            high: None,
            low: None,
            volume: None,
            updated_at: "12:00:00".into(),
            source: "Test",
            trading_period: None,
            intraday_points: Vec::new(),
        }
    }

    #[test]
    fn test_market_total_pnl_separation_and_edge_cases() {
        let watchlist = vec![
            StockItem {
                symbol: "2330".into(),
                name: "TSMC".into(),
                market: Market::Tw,
                shares: 1000.0,
                avg_cost: 900.0,
            },
            // 零價與 NaN 報價應被安全忽略，不造成 -100% 或 NaN
            StockItem {
                symbol: "2317".into(),
                name: "HH".into(),
                market: Market::Tw,
                shares: 1000.0,
                avg_cost: 150.0,
            },
            StockItem {
                symbol: "0050".into(),
                name: "0050".into(),
                market: Market::Tw,
                shares: f64::NAN,
                avg_cost: 100.0,
            },
            StockItem {
                symbol: "NVDA".into(),
                name: "NVDA".into(),
                market: Market::Us,
                shares: 10.0,
                avg_cost: 100.0,
            },
            // 尚無報價之持股應被忽略
            StockItem {
                symbol: "AAPL".into(),
                name: "AAPL".into(),
                market: Market::Us,
                shares: 5.0,
                avg_cost: 200.0,
            },
            // 無限大溢位應被忽略
            StockItem {
                symbol: "OVF".into(),
                name: "OVF".into(),
                market: Market::Us,
                shares: 1e308,
                avg_cost: 1e10,
            },
        ];
        let mut quotes = HashMap::new();
        quotes.insert("Tw:2330".into(), mk_quote("2330", Market::Tw, 1000.0));
        quotes.insert("Tw:2317".into(), mk_quote("2317", Market::Tw, 0.0));
        quotes.insert("Tw:0050".into(), mk_quote("0050", Market::Tw, f64::NAN));
        quotes.insert("Us:NVDA".into(), mk_quote("NVDA", Market::Us, 120.0));
        quotes.insert("Us:OVF".into(), mk_quote("OVF", Market::Us, 10.0));

        // 台股獨立計算：僅計入 2330（+100,000, +11.11%）
        let (tw_p, tw_pct) = compute_market_total_pnl(&watchlist, &quotes, Market::Tw).unwrap();
        assert!((tw_p - 100_000.0).abs() < 1e-6);
        assert!((tw_pct - (100_000.0 / 900_000.0) * 100.0).abs() < 1e-6);

        // 美股獨立計算：僅計入 NVDA（+200, +20.00%）
        let (us_p, us_pct) = compute_market_total_pnl(&watchlist, &quotes, Market::Us).unwrap();
        assert!((us_p - 200.0).abs() < 1e-6);
        assert!((us_pct - 20.0).abs() < 1e-6);

        // -0.0 正規化檢查
        let eq_list = vec![StockItem {
            symbol: "2330".into(),
            name: "TSMC".into(),
            market: Market::Tw,
            shares: 10.0,
            avg_cost: 100.0,
        }];
        let mut eq_q = HashMap::new();
        eq_q.insert(
            "Tw:2330".into(),
            mk_quote("2330", Market::Tw, 100.0 - 1e-13),
        );
        let (p0, pct0) = compute_market_total_pnl(&eq_list, &eq_q, Market::Tw).unwrap();
        assert_eq!(p0, 0.0);
        assert!(!p0.is_sign_negative());
        assert_eq!(pct0, 0.0);
        assert!(!pct0.is_sign_negative());

        // 無有效持股或無報價回傳 None
        assert_eq!(compute_market_total_pnl(&[], &quotes, Market::Tw), None);
        assert_eq!(
            compute_market_total_pnl(&watchlist, &HashMap::new(), Market::Us),
            None
        );
    }

    #[test]
    fn kbd_focus_navigation_edges() {
        // 空清單：任何方向皆 None
        assert_eq!(next_kbd_focus(None, 0, true), None);
        assert_eq!(next_kbd_focus(None, 0, false), None);
        assert_eq!(next_kbd_focus(Some(0), 0, false), None);
        // 首次按鍵：↑ 取最後、↓ 取第一
        assert_eq!(next_kbd_focus(None, 3, true), Some(2));
        assert_eq!(next_kbd_focus(None, 3, false), Some(0));
        // 單一項目：上下皆停留 0
        assert_eq!(next_kbd_focus(None, 1, true), Some(0));
        assert_eq!(next_kbd_focus(Some(0), 1, false), Some(0));
        // 中間移動與邊界夾住（不環繞、不溢位）
        assert_eq!(next_kbd_focus(Some(1), 3, true), Some(0));
        assert_eq!(next_kbd_focus(Some(0), 3, true), Some(0)); // 頂端再上 -> 停在 0
        assert_eq!(next_kbd_focus(Some(2), 3, false), Some(2)); // 底端再下 -> 停在最後
        assert_eq!(next_kbd_focus(Some(1), 3, false), Some(2));
        // 超出目前長度之索引先夾住再減 1
        assert_eq!(next_kbd_focus(Some(5), 3, true), Some(1));
        assert_eq!(norm_zero_pct(-0.004), 0.0);
        assert!(!norm_zero_pct(-0.004).is_sign_negative());
        assert_eq!(norm_zero_pct(-0.01), -0.01);
    }

    #[test]
    fn filter_cycle_edges() {
        // 3 個分頁循環
        assert_eq!(cycled_index(0, 3, false), 1);
        assert_eq!(cycled_index(2, 3, false), 0); // 向後到底 -> 回第一
        assert_eq!(cycled_index(0, 3, true), 2); // 向前到頂 -> 回最後
        assert_eq!(cycled_index(1, 3, true), 0);
        // 防呆：len==0 回 0、cur 超出範圍先取模
        assert_eq!(cycled_index(0, 0, false), 0);
        assert_eq!(cycled_index(5, 3, false), 0); // 5%3=2 -> +1 -> 0
    }

    #[test]
    fn kbd_hint_visibility_truth_table() {
        // 只有「非唯讀、無錯誤、有焦點」才顯示鍵盤提示
        assert!(should_show_kbd_hint(false, false, true));
        assert!(!should_show_kbd_hint(true, false, true)); // 唯讀
        assert!(!should_show_kbd_hint(false, true, true)); // 有錯誤
        assert!(!should_show_kbd_hint(false, false, false)); // 無焦點
        assert!(!should_show_kbd_hint(true, true, false));
    }

    #[test]
    fn summary_hint_selects_by_position() {
        // 有持股但無報價 -> 尚無報價提示；無持股 -> 未設定提示（兩者文案不同）
        let has = summary_hint(true, Lang::ZhTw);
        let none = summary_hint(false, Lang::ZhTw);
        assert_eq!(has, Lang::ZhTw.hint_no_quote_yet());
        assert_eq!(none, Lang::ZhTw.hint_no_position_summary());
        assert_ne!(has, none);
        // 四語系皆能取得不為空的字串
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            assert!(!summary_hint(true, lang).is_empty());
            assert!(!summary_hint(false, lang).is_empty());
        }
    }

    #[test]
    fn remap_visible_slot_index_preserves_slots() {
        // 含非當前市場項目（idx=1）的拖曳：0 -> 3 後，old=[0,2,3] 應對齊 new=[1,2,3]
        let old_visible = [0, 2, 3];
        let new_visible = [1, 2, 3];
        assert_eq!(remap_visible_slot_index(0, &old_visible, &new_visible), 1);
        assert_eq!(remap_visible_slot_index(2, &old_visible, &new_visible), 2);
        assert_eq!(remap_visible_slot_index(3, &old_visible, &new_visible), 3);
        // 未出現於 old_visible 的索引維持原值
        assert_eq!(remap_visible_slot_index(9, &old_visible, &new_visible), 9);
    }
}
