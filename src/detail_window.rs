//! 個股詳情與當日分時走勢圖視窗（純原生 Win32 GDI 雙緩衝繪製）
//! - 支援台股與美股當日 1 分鐘分時走勢折線圖（以昨收為分界上下雙色分段）與成交量副圖
//! - 支援十字準線即時查價、開/休市狀態標記、30s / 5m / 10m 自動刷新與手動刷新
//! - 使用快取雙緩衝記憶體 DC，滑鼠移動零額外點陣圖配置，關閉即釋放所有資源

use crate::config::{AppConfig, Market, StockItem};
use crate::dialogs::open_edit_position_dialog_with_save;
use crate::gdi_util::BackBuffer;
use crate::i18n::{Lang, QuoteError, resolve_lang};
use crate::market_hours::{
    TradingPeriod, UsPhase, current_market_status, current_market_status_at, us_eastern_offset,
};
use crate::quote::{
    IntradayChartData, QuoteData, build_agent, fetch_intraday_chart, sanitize_symbol,
};
use crate::win32_util::{
    apply_dark_title_bar, draw_text_fit, font_bold_for_lang, font_regular_for_lang,
    font_semibold_for_lang, format_compact_amount, format_compact_volume, format_number,
    format_shares, load_app_icon, measure_text_width_gdi, monitor_work_area, open_url_in_browser,
    rgb, to_wide,
};
use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use std::cell::RefCell;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, Once, OnceLock};
use std::thread;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreatePen, CreateSolidBrush, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject,
    DrawTextW, Ellipse, EndPaint, FillRect, HDC, HFONT, IntersectClipRect, InvalidateRect, LineTo,
    MoveToEx, PAINTSTRUCT, PS_DOT, PS_SOLID, Polygon, Polyline, RestoreDC, RoundRect, SRCCOPY,
    SaveDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    IsWindowEnabled, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetLastActivePopup, GetWindowLongPtrW, IDC_ARROW, IDC_HAND, IsIconic, IsWindow,
    IsWindowVisible, KillTimer, LoadCursorW, MINMAXINFO, PostMessageW, RegisterClassW,
    SIZE_MINIMIZED, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR, WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};

mod chart_axis;
mod paint;

use self::chart_axis::*;

/// 通知主視窗：在詳情視窗內編輯了持股資訊（舊非同步介面，保留供相容使用）
#[allow(dead_code)]
pub const WM_APP_DETAIL_POS_SAVED: u32 = WM_APP + 3;

/// 通知主視窗：在詳情視窗內同步交易式儲存持股資訊（lParam 為 `*mut DetailPosSaveSyncReq`）
pub const WM_APP_DETAIL_POS_SAVE_SYNC: u32 = WM_APP + 21;

/// 詳情視窗同步請求主視窗完成持股交易式寫檔的結構體
#[allow(dead_code)]
pub struct DetailPosSaveSyncReq {
    pub key: String,
    pub shares: f64,
    pub avg_cost: f64,
    pub result: Result<(), (Lang, String)>,
}

const WM_APP_DETAIL_DATA: u32 = WM_APP + 20;
const WM_APP_DETAIL_SYNC: u32 = WM_APP + 43;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_DPICHANGED: u32 = 0x02E0;
const VK_ESCAPE: usize = 0x1B;
const VK_E: usize = 0x45;
const VK_F5: usize = 0x74;
const TIMER_REFRESH_ID: usize = 1;
const ICON_SMALL: WPARAM = 0;
const ICON_BIG: WPARAM = 1;
/// 同時開啟個股詳情子視窗上限（避免多視窗雙緩衝 GDI 點陣圖與輪詢消耗過多記憶體）
const MAX_OPEN_DETAIL_WINDOWS: usize = 6;

static REGISTER_DETAIL_CLASS: Once = Once::new();
/// 已開啟之個股詳情子視窗清單（依開啟／喚醒順序排列，`(stock_key, hwnd_usize)`）
static OPEN_DETAIL_WINDOWS: OnceLock<Mutex<Vec<(String, usize)>>> = OnceLock::new();
/// 待主視窗套用之詳情視窗持股更新佇列 `(stock_key, shares, avg_cost)`
#[allow(dead_code)]
static PENDING_POS_SAVES: OnceLock<Mutex<Vec<(String, f64, f64)>>> = OnceLock::new();
/// 所有詳情子視窗共用之 HTTP/TLS 連線池，避免每次 30s 刷新重建 TLS Connector
static DETAIL_HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
/// 主視窗最近一次同步給所有詳情子視窗的設定快照
static LATEST_SYNCED_CONFIG: OnceLock<Mutex<Option<AppConfig>>> = OnceLock::new();

fn open_windows_registry() -> &'static Mutex<Vec<(String, usize)>> {
    OPEN_DETAIL_WINDOWS.get_or_init(|| Mutex::new(Vec::new()))
}

fn latest_synced_config() -> &'static Mutex<Option<AppConfig>> {
    LATEST_SYNCED_CONFIG.get_or_init(|| Mutex::new(None))
}

#[allow(dead_code)]
fn pending_pos_saves_queue() -> &'static Mutex<Vec<(String, f64, f64)>> {
    PENDING_POS_SAVES.get_or_init(|| Mutex::new(Vec::new()))
}

#[allow(dead_code)]
fn enqueue_pos_save(key: String, shares: f64, avg_cost: f64) {
    let mut guard = pending_pos_saves_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard.push((key, shares, avg_cost));
}

/// 取出並清空所有來自詳情子視窗的待套用持股更新（舊非同步介面，保留供相容使用）
#[allow(dead_code)]
pub fn take_pending_pos_saves() -> Vec<(String, f64, f64)> {
    let mut guard = pending_pos_saves_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    std::mem::take(&mut *guard)
}

/// 通知所有已開啟之個股詳情子視窗：主視窗設定或自選股清單已變更
pub fn notify_detail_windows_config_changed(cfg: &AppConfig) {
    {
        let mut guard = latest_synced_config()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(cfg.clone());
    }
    let hwnds: Vec<usize> = {
        let mut guard = open_windows_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.retain(|(_, h)| *h != 0 && unsafe { IsWindow(*h as HWND) != 0 });
        guard.iter().map(|(_, h)| *h).collect()
    };
    for h in hwnds {
        unsafe {
            if IsWindow(h as HWND) != 0 {
                PostMessageW(h as HWND, WM_APP_DETAIL_SYNC, 0, 0);
            }
        }
    }
}

fn shared_detail_agent() -> ureq::Agent {
    DETAIL_HTTP_AGENT.get_or_init(build_agent).clone()
}

/// 關閉所有已開啟之個股詳情子視窗（主視窗關閉時呼叫，釋放所有計時器與 GDI 資源）
pub fn close_all_detail_windows() {
    let hwnds: Vec<usize> = {
        let mut guard = open_windows_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.drain(..).map(|(_, h)| h).collect()
    };
    for h in hwnds {
        if h != 0 {
            unsafe {
                if IsWindow(h as HWND) != 0 {
                    DestroyWindow(h as HWND);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshChoice {
    Sec30,
    Min5,
    Min10,
}

impl RefreshChoice {
    fn secs(self) -> u64 {
        match self {
            RefreshChoice::Sec30 => 30,
            RefreshChoice::Min5 => 300,
            RefreshChoice::Min10 => 600,
        }
    }

    fn label(self) -> &'static str {
        match self {
            RefreshChoice::Sec30 => "30s",
            RefreshChoice::Min5 => "5m",
            RefreshChoice::Min10 => "10m",
        }
    }

    fn all() -> [RefreshChoice; 3] {
        [
            RefreshChoice::Sec30,
            RefreshChoice::Min5,
            RefreshChoice::Min10,
        ]
    }
}

#[derive(Clone, Copy)]
enum DetailHitTarget {
    RefreshChoice(RefreshChoice),
    RefreshNow,
    OpenWeb,
    EditPosition,
}

struct DetailHitRect {
    rect: RECT,
    target: DetailHitTarget,
}

struct KvTooltipRect {
    rect: RECT,
    text: String,
}

struct DetailFonts {
    title: HFONT,
    price: HFONT,
    change: HFONT,
    card_title: HFONT,
    body: HFONT,
    body_bold: HFONT,
    small: HFONT,
    small_bold: HFONT,
    badge: HFONT,
    dpi: u32,
    lang: Lang,
}

impl DetailFonts {
    fn new(dpi: u32, lang: Lang) -> Self {
        let s = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        Self {
            title: font_bold_for_lang(lang, s(17)),
            price: font_bold_for_lang(lang, s(20)),
            change: font_semibold_for_lang(lang, s(13)),
            card_title: font_bold_for_lang(lang, s(13)),
            body: font_regular_for_lang(lang, s(12)),
            body_bold: font_semibold_for_lang(lang, s(12)),
            small: font_regular_for_lang(lang, s(11)),
            small_bold: font_bold_for_lang(lang, s(11)),
            badge: font_bold_for_lang(lang, s(10)),
            dpi,
            lang,
        }
    }

    fn destroy(&mut self) {
        unsafe {
            for h in [
                &mut self.title,
                &mut self.price,
                &mut self.change,
                &mut self.card_title,
                &mut self.body,
                &mut self.body_bold,
                &mut self.small,
                &mut self.small_bold,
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

impl Drop for DetailFonts {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// 詳情視窗一次性建立的配色集合（深／淺色主題），避免在子繪製函式間傳遞十餘個色彩參數
#[derive(Clone, Copy)]
struct ChartPalette {
    bg_col: u32,
    card_bg: u32,
    card_border: u32,
    text_primary: u32,
    text_muted: u32,
    text_dim: u32,
    div_col: u32,
    grid_col: u32,
    up_col: u32,
    down_col: u32,
    up_fill: u32,
    down_fill: u32,
    amber_col: u32,
    cyan_col: u32,
    blue_col: u32,
}

/// 走勢圖繪圖區版面座標，集中傳遞避免 `paint_chart_data` 參數過多
#[derive(Clone, Copy)]
struct PlotGeom {
    plot_l: i32,
    plot_r: i32,
    plot_t: i32,
    line_b: i32,
    vol_t: i32,
    vol_b: i32,
    axis_w: i32,
}

/// `paint_chart_data` 拆分為多個輔助繪製函式後共用的繪圖狀態（版面、配色與已計算的價格／成交量範圍）
struct ChartPaintCtx<'a> {
    chart: &'a IntradayChartData,
    geom: PlotGeom,
    pal: ChartPalette,
    dark: bool,
    axis: &'a ChartTimeAxis,
    line_h: i32,
    plot_w: i32,
    max_p: f64,
    range: f64,
    has_prev_close: bool,
    ref_close: Option<f64>,
    max_vol: u64,
}

impl ChartPaintCtx<'_> {
    /// 價格轉繪圖區 Y 座標（依價格區間線性映射）
    fn price_to_y(&self, p: f64) -> i32 {
        let ratio = ((self.max_p - p) / self.range).clamp(0.0, 1.0);
        self.geom.plot_t + (ratio * self.line_h as f64).round() as i32
    }

    /// 相對昨收（或開盤參考價）判斷是否屬於上漲（紅／綠依使用者設定於呼叫端處理）
    fn is_price_up(&self, p: f64) -> bool {
        self.ref_close.is_none_or(|r| p >= r)
    }
}

struct DetailState {
    hwnd: HWND,
    owner_hwnd: HWND,
    #[allow(dead_code)]
    item_idx: usize,
    item: StockItem,
    config: AppConfig,
    initial_quote: Option<QuoteData>,
    chart: Option<IntradayChartData>,
    loading: bool,
    last_error: Option<QuoteError>,
    refresh_choice: RefreshChoice,
    fetch_rx: Option<Receiver<(u64, Result<IntradayChartData, QuoteError>)>>,
    fetch_gen: u64,
    alive: std::sync::Arc<AtomicBool>,
    last_market_open: bool,
    fonts: DetailFonts,
    backbuf: BackBuffer,
    hits: Vec<DetailHitRect>,
    hover_target: Option<DetailHitTarget>,
    kv_tooltips: Vec<KvTooltipRect>,
    hover_kv_tooltip: Option<(RECT, String)>,
    plot_rect: RECT,
    hover_point_idx: Option<usize>,
    tracking_mouse: bool,
    minimized: bool,
}

impl DetailState {
    fn lang(&self) -> Lang {
        resolve_lang(self.config.language)
    }

    fn dpi(&self) -> u32 {
        self.fonts.dpi
    }

    fn sc(&self, px: i32) -> i32 {
        ((px as f32) * (self.dpi() as f32) / 96.0).round() as i32
    }

    fn is_red_up(&self) -> bool {
        self.config.color_scheme.is_red_up(self.item.market)
    }

    fn price_decimals(&self) -> usize {
        match self.item.market {
            Market::Tw => 2,
            Market::Us => 2,
        }
    }

    fn market_status_badge(&self) -> (&'static str, u32, u32) {
        let lang = self.lang();
        let dark = self.config.dark_mode;
        let now_ts = Utc::now().timestamp();
        let period =
            active_trading_period(self.chart.as_ref(), self.initial_quote.as_ref(), now_ts);
        let fallback = current_market_status(self.config.include_us_extended);

        let is_open_or_ext = match self.item.market {
            Market::Tw => {
                let open = period.map_or(fallback.tw_open, |tp| tp.is_tw_open(now_ts));
                if open { 1 } else { 0 }
            }
            Market::Us => {
                let fallback_phase = if fallback.us_open {
                    UsPhase::Regular
                } else {
                    UsPhase::Closed
                };
                let phase = period.map_or(fallback_phase, |tp| {
                    tp.us_phase(now_ts, self.config.include_us_extended)
                });
                match phase {
                    UsPhase::Regular => 1,
                    UsPhase::Extended => 2,
                    UsPhase::Closed => 0,
                }
            }
        };

        match is_open_or_ext {
            1 => (
                lang.market_open_badge(),
                if dark {
                    rgb(18, 56, 38)
                } else {
                    rgb(220, 252, 231)
                },
                if dark {
                    rgb(52, 211, 130)
                } else {
                    rgb(22, 163, 74)
                },
            ),
            2 => (
                lang.market_extended_badge(),
                if dark {
                    rgb(66, 52, 16)
                } else {
                    rgb(254, 249, 195)
                },
                if dark {
                    rgb(250, 204, 21)
                } else {
                    rgb(202, 138, 4)
                },
            ),
            _ => (
                lang.market_closed_badge(),
                if dark {
                    rgb(39, 46, 61)
                } else {
                    rgb(226, 232, 240)
                },
                rgb(115, 122, 135),
            ),
        }
    }

    fn preferred_display_name(&self) -> &str {
        self.item.resolve_display_name(
            self.initial_quote.as_ref().map(|q| q.display_name.as_str()),
            self.chart.as_ref().map(|c| c.display_name.as_str()),
        )
    }

    fn build_window_title(&self) -> String {
        let lang = self.lang();
        let sym = self.item.symbol.to_uppercase();
        let disp_name = self.preferred_display_name();
        if self.is_market_open_for_timer() {
            lang.detail_window_title(&sym, disp_name)
        } else {
            lang.detail_window_title_closed(&sym, disp_name)
        }
    }

    fn is_market_open_for_timer(&self) -> bool {
        resolve_market_open_at(
            self.item.market,
            self.chart.as_ref(),
            self.initial_quote.as_ref(),
            self.config.include_us_extended,
            Utc::now(),
        )
    }

    fn closed_trading_day_tag(&self) -> Option<String> {
        resolve_closed_trading_day_tag(
            self.lang(),
            self.item.market,
            self.chart.as_ref(),
            self.initial_quote.as_ref(),
        )
    }

    fn start_fetch(&mut self) {
        self.start_fetch_with_force(false);
    }

    fn start_fetch_with_force(&mut self, force: bool) {
        if !force {
            let _ = self.poll_fetch_rx();
            if self.loading && self.fetch_rx.is_some() {
                return;
            }
        }
        self.fetch_gen = self.fetch_gen.wrapping_add(1);
        let req_gen = self.fetch_gen;
        self.loading = true;
        self.last_error = None;
        let (tx, rx) = mpsc::channel();
        self.fetch_rx = Some(rx);

        let item = self.item.clone();
        let include_ext = self.config.include_us_extended;
        let hwnd_num = self.hwnd as usize;
        let alive = self.alive.clone();
        let agent = shared_detail_agent();

        thread::spawn(move || {
            let res = fetch_intraday_chart(&agent, &item, include_ext);
            if alive.load(Ordering::Acquire) {
                let _ = tx.send((req_gen, res));
                unsafe {
                    PostMessageW(hwnd_num as HWND, WM_APP_DETAIL_DATA, 0, 0);
                }
            }
        });
        self.repaint();
    }

    /// 輪詢並處理背景抓取通道中已送達或已中斷的結果；回傳 `(should_repaint, title_needs_sync)`。
    fn poll_fetch_rx(&mut self) -> (bool, bool) {
        let mut should_repaint = false;
        let mut title_needs_sync = false;
        let mut clear_rx = false;

        if let Some(rx) = &self.fetch_rx {
            loop {
                match rx.try_recv() {
                    Ok((req_gen, res)) => {
                        if req_gen != self.fetch_gen {
                            continue;
                        }
                        self.loading = false;
                        clear_rx = true;
                        should_repaint = true;
                        match res {
                            Ok(data) => {
                                self.chart = Some(data);
                                self.last_error = None;
                                self.last_market_open = self.is_market_open_for_timer();
                                title_needs_sync = true;
                            }
                            Err(e) => {
                                self.last_error = Some(e);
                            }
                        }
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if self.loading {
                            should_repaint = true;
                        }
                        self.loading = false;
                        clear_rx = true;
                        break;
                    }
                }
            }
        }

        if clear_rx {
            self.fetch_rx = None;
        }
        (should_repaint, title_needs_sync)
    }

    fn reset_timer(&self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_REFRESH_ID);
            SetTimer(
                self.hwnd,
                TIMER_REFRESH_ID,
                (self.refresh_choice.secs() * 1000) as u32,
                None,
            );
        }
    }

    fn repaint(&self) {
        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 0);
        }
    }

    fn format_ts_hm(&self, ts: i64) -> String {
        let Some(utc) = DateTime::from_timestamp(ts, 0) else {
            return "--:--".to_string();
        };
        let offset = match self.item.market {
            Market::Tw => FixedOffset::east_opt(8 * 3600).unwrap(),
            Market::Us => us_eastern_offset(utc),
        };
        utc.with_timezone(&offset).format("%H:%M").to_string()
    }

    fn chart_timezone_label(&self, chart: &IntradayChartData) -> &'static str {
        chart_timezone_label_for(self.item.market, chart.points.last().map(|p| p.ts))
    }

    fn hit_test_ctrl(&self, x: i32, y: i32) -> Option<DetailHitTarget> {
        let pt = POINT { x, y };
        for h in self.hits.iter().rev() {
            if pt.x >= h.rect.left
                && pt.x <= h.rect.right
                && pt.y >= h.rect.top
                && pt.y <= h.rect.bottom
            {
                return Some(h.target);
            }
        }
        None
    }

    fn hit_test_kv_tooltip(&self, x: i32, y: i32) -> Option<(RECT, String)> {
        for t in self.kv_tooltips.iter().rev() {
            if x >= t.rect.left && x <= t.rect.right && y >= t.rect.top && y <= t.rect.bottom {
                return Some((t.rect, t.text.clone()));
            }
        }
        None
    }

    fn map_mouse_to_point(&self, x: i32, y: i32) -> Option<usize> {
        let chart = self.chart.as_ref()?;
        let n = chart.points.len();
        if n == 0 {
            return None;
        }
        let pr = &self.plot_rect;
        if x < pr.left || x > pr.right || y < pr.top || y > pr.bottom {
            return None;
        }
        let plot_w = (pr.right - pr.left).max(1);
        let axis =
            resolve_chart_time_axis(self.item.market, chart, self.config.include_us_extended);
        map_x_to_point_index(
            x,
            pr.left,
            plot_w,
            &chart.points,
            axis.start_ts,
            axis.end_ts,
            self.sc(12),
        )
        .filter(|&idx| chart.points.get(idx).is_some_and(|pt| pt.price.is_finite()))
    }
}

struct KvCell<'a> {
    label: &'a str,
    value: String,
    compact_value: Option<String>,
    color: u32,
    tooltip: Option<String>,
}

impl<'a> KvCell<'a> {
    fn new(label: &'a str, value: String, color: u32) -> Self {
        Self {
            label,
            value,
            compact_value: None,
            color,
            tooltip: None,
        }
    }

    fn with_compact(mut self, compact: Option<String>) -> Self {
        self.compact_value = compact;
        self
    }
}

fn format_kv_tooltip(label: &str, full_val: &str) -> String {
    let trimmed = label.trim_end();
    if trimmed.ends_with(':') || trimmed.ends_with('：') {
        format!("{label}{full_val}")
    } else {
        format!("{trimmed}: {full_val}")
    }
}

fn format_pct_value(val: f64, show_plus: bool) -> String {
    if !val.is_finite() {
        return "--".to_string();
    }
    let norm = if val.abs() < 0.005 { 0.0 } else { val };
    if show_plus && norm >= 0.0 {
        format!("+{norm:.2}%")
    } else {
        format!("{norm:.2}%")
    }
}

fn draw_wrapped_centered_text(dc: HDC, text: &str, rc: &RECT, color: u32, font: HFONT) {
    let wide = to_wide(text);
    let mut calc_rc = RECT {
        left: 0,
        top: 0,
        right: (rc.right - rc.left).max(1),
        bottom: 0,
    };
    let th = unsafe {
        let old_f = SelectObject(dc, font as _);
        DrawTextW(
            dc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut calc_rc,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        SelectObject(dc, old_f);
        (calc_rc.bottom - calc_rc.top).max(0)
    };
    let top = (rc.top + (rc.bottom - rc.top - th) / 2).max(rc.top);
    let draw_rc = RECT {
        left: rc.left,
        top,
        right: rc.right,
        bottom: rc.bottom,
    };
    draw_text_rect(
        dc,
        text,
        &draw_rc,
        color,
        font,
        DT_WORDBREAK | DT_CENTER | DT_VCENTER,
    );
}

fn chart_price_bounds(chart: &IntradayChartData, prev_close: f64) -> (f64, f64, bool) {
    let has_prev_close = prev_close.is_finite() && prev_close > 0.0;
    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    if has_prev_close {
        min_p = prev_close;
        max_p = prev_close;
    }
    for pt in &chart.points {
        if pt.price.is_finite() {
            if pt.price < min_p {
                min_p = pt.price;
            }
            if pt.price > max_p {
                max_p = pt.price;
            }
        }
    }
    if !min_p.is_finite() || !max_p.is_finite() {
        min_p = 0.0;
        max_p = 1.0;
    }
    let ref_price = if has_prev_close {
        prev_close
    } else {
        (min_p + max_p) * 0.5
    };
    let span = (max_p - min_p).max(ref_price * 0.005).max(0.01);
    let pad_p = span * 0.12;
    let lo = if min_p >= 0.0 {
        (min_p - pad_p).max(0.0)
    } else {
        min_p - pad_p
    };
    (lo, max_p + pad_p, has_prev_close)
}

#[derive(Debug, Clone, Copy)]
struct DetailVerticalLayout {
    chart_top: i32,
    chart_bottom: i32,
    plot_t: i32,
    total_plot_h: i32,
    line_b: i32,
    vol_t: i32,
    vol_b: i32,
    cards_top: i32,
    cards_bot: i32,
    #[cfg_attr(not(test), allow(dead_code))]
    min_cards_h: i32,
    foot_top: i32,
    foot_bot: i32,
}

fn compute_detail_vertical_layout(h: i32, dpi: u32) -> DetailVerticalLayout {
    let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
    let pad = sc(14);
    let top_y = sc(12);
    let row2_y = top_y + sc(30);
    let chart_top = row2_y + sc(32);
    let footer_h = sc(24);
    let cards_gap = sc(10);
    let ideal_cards_h = sc(146);
    let min_row_h = sc(22);
    // 卡片最小高度 = 標題與分隔線 (34) + 內容上距 (10) + 3 列最低高度 + 下內距 (8)
    let min_cards_h = sc(34) + sc(10) + min_row_h * 3 + sc(8);
    let cards_bot = h - pad - footer_h;
    let max_chart_bottom = (cards_bot - cards_gap - min_cards_h).max(chart_top);
    let chart_bottom = (cards_bot - cards_gap - ideal_cards_h)
        .max(chart_top + sc(150))
        .min(max_chart_bottom);

    let plot_t = chart_top + sc(36);
    let total_plot_h = (chart_bottom - sc(24) - plot_t).max(sc(24));
    let line_h = ((total_plot_h as f32) * 0.72)
        .round()
        .max(1.0)
        .min((total_plot_h - sc(12)).max(1) as f32) as i32;
    let line_b = plot_t + line_h;
    let vol_b = (chart_bottom - sc(22)).max(line_b + sc(12));
    let vol_t = (line_b + sc(10)).min(vol_b);

    let cards_top = chart_bottom + cards_gap;
    let foot_top = h - pad - footer_h + sc(4);
    let foot_bot = h - sc(4);
    DetailVerticalLayout {
        chart_top,
        chart_bottom,
        plot_t,
        total_plot_h,
        line_b,
        vol_t,
        vol_b,
        cards_top,
        cards_bot,
        min_cards_h,
        foot_top,
        foot_bot,
    }
}

/// 計算雙欄卡片儲存格的寬度配置 `(actual_lbl_w, lbl_draw_w, val_avail_w)`：
/// 優先保留右側數值空間（依標準／最小可讀字型量測並保障窄寬下不被長標籤壓縮），左側標籤超出時才縮略並保留間距。
fn allocate_kv_cell_widths(
    cell_w: i32,
    raw_lbl_w: i32,
    val_std_w: i32,
    val_min_w: i32,
    min_lbl_floor: i32,
    lbl_gap: i32,
) -> (i32, i32, i32) {
    let min_lbl = min_lbl_floor.min((cell_w * 45) / 100).min(raw_lbl_w).max(0);
    let max_val_w = (cell_w - min_lbl).max(0);
    let target_val_w = val_std_w.max(val_min_w).min(max_val_w);
    let actual_lbl_w = raw_lbl_w.min((cell_w - target_val_w).max(0));
    let lbl_draw_w = (actual_lbl_w - lbl_gap).max(0);
    let val_avail_w = (cell_w - actual_lbl_w).max(0);
    (actual_lbl_w, lbl_draw_w, val_avail_w)
}

fn draw_kv_rows(
    dc: HDC,
    card: &RECT,
    start_y: i32,
    rows: &[(KvCell<'_>, KvCell<'_>); 3],
    fonts: &DetailFonts,
    label_col: u32,
    tooltips: &mut Vec<KvTooltipRect>,
) {
    let sc = |px: i32| ((px as f32) * (fonts.dpi as f32) / 96.0).round() as i32;
    let x_start = card.left + sc(14);
    let x_end = card.right - sc(14);
    let col_gap = sc(8);
    let avail_total = (x_end - x_start - col_gap).max(sc(80));
    let half = avail_total / 2;
    let min_col = sc(52).min(avail_total / 3).max(sc(30));
    let lbl_gap = sc(6);
    let row_h = ((card.bottom - sc(8) - start_y) / 3).max(sc(22));
    let val_fonts = [fonts.body_bold, fonts.small_bold, fonts.badge];

    for (i, (c1, c2)) in rows.iter().enumerate() {
        let ry = start_y + (i as i32) * row_h;

        let l1_w = measure_text_width_gdi(dc, c1.label, fonts.small) + lbl_gap;
        let l2_w = measure_text_width_gdi(dc, c2.label, fonts.small) + lbl_gap;
        let v1_w = measure_text_width_gdi(dc, &c1.value, fonts.body_bold);
        let v2_w = measure_text_width_gdi(dc, &c2.value, fonts.body_bold);

        let left_needed = l1_w + v1_w;
        let right_needed = l2_w + v2_w;

        let raw_col1_w = if left_needed > half && right_needed < half {
            let spare_right = half - right_needed;
            (half + (left_needed - half).min(spare_right))
                .min(avail_total - right_needed.max(min_col))
        } else if right_needed > half && left_needed < half {
            let spare_left = half - left_needed;
            (half - (right_needed - half).min(spare_left)).max(left_needed.max(min_col))
        } else if left_needed > half && right_needed > half {
            let min_v1_w = measure_text_width_gdi(dc, &c1.value, fonts.badge);
            let min_v2_w = measure_text_width_gdi(dc, &c2.value, fonts.badge);
            let w1 = (l1_w + min_v1_w).max(1) as i64;
            let w2 = (l2_w + min_v2_w).max(1) as i64;
            ((avail_total as i64 * w1) / (w1 + w2)) as i32
        } else {
            half
        };
        let col1_w = raw_col1_w.clamp(min_col, (avail_total - min_col).max(min_col));
        let col2_w = avail_total - col1_w;

        let x2 = x_start + col1_w + col_gap;
        for (cell_x, cell_w, raw_lbl_w, cell) in
            [(x_start, col1_w, l1_w, c1), (x2, col2_w, l2_w, c2)]
        {
            let v_std_w = measure_text_width_gdi(dc, &cell.value, fonts.body_bold);
            let v_min_w = measure_text_width_gdi(dc, &cell.value, fonts.badge);
            let (actual_lbl_w, lbl_draw_w, val_avail_w) =
                allocate_kv_cell_widths(cell_w, raw_lbl_w, v_std_w, v_min_w, sc(38), lbl_gap);
            let r_lbl = RECT {
                left: cell_x,
                top: ry,
                right: cell_x + lbl_draw_w,
                bottom: ry + row_h,
            };
            let r_val = RECT {
                left: cell_x + actual_lbl_w,
                top: ry,
                right: cell_x + cell_w,
                bottom: ry + row_h,
            };
            draw_text_rect(
                dc,
                cell.label,
                &r_lbl,
                label_col,
                fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            let use_compact = cell.compact_value.is_some()
                && measure_text_width_gdi(dc, &cell.value, fonts.badge) > val_avail_w;
            let disp_val = if use_compact {
                cell.compact_value.as_deref().unwrap_or(&cell.value)
            } else {
                &cell.value
            };
            let truncated = draw_text_fit(
                dc,
                disp_val,
                &r_val,
                cell.color,
                &val_fonts,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let label_truncated = actual_lbl_w < raw_lbl_w;
            let tip_opt = cell.tooltip.clone().or_else(|| {
                if use_compact || truncated || label_truncated {
                    Some(format_kv_tooltip(cell.label, &cell.value))
                } else {
                    None
                }
            });
            if let Some(tip) = tip_opt {
                tooltips.push(KvTooltipRect {
                    rect: RECT {
                        left: cell_x,
                        top: ry,
                        right: cell_x + cell_w,
                        bottom: ry + row_h,
                    },
                    text: tip,
                });
            }
        }
    }
}

fn draw_round_card(dc: HDC, rc: &RECT, radius: i32, fill: u32, border: u32) {
    unsafe {
        let br = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let obr = SelectObject(dc, br as _);
        let opn = SelectObject(dc, pen as _);
        RoundRect(
            dc,
            rc.left,
            rc.top,
            rc.right,
            rc.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(dc, obr);
        SelectObject(dc, opn);
        DeleteObject(br as _);
        DeleteObject(pen as _);
    }
}

/// 依文字 GDI 寬度加上左右留白與最小下限計算膠囊按鈕／標籤寬度
fn pill_width_for_text(dc: HDC, text: &str, font: HFONT, pad_x: i32, min_w: i32) -> i32 {
    (measure_text_width_gdi(dc, text, font) + pad_x).max(min_w)
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    dc: HDC,
    rc: &RECT,
    radius: i32,
    fill: u32,
    border: u32,
    text: &str,
    fg: u32,
    font: HFONT,
) {
    draw_round_card(dc, rc, radius, fill, border);
    draw_text_rect(
        dc,
        text,
        rc,
        fg,
        font,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}

fn draw_text_rect(dc: HDC, text: &str, rc: &RECT, color: u32, font: HFONT, flags: u32) {
    let w = to_wide(text);
    let mut r = *rc;
    unsafe {
        let old_f = SelectObject(dc, font as _);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            w.as_ptr(),
            (w.len().saturating_sub(1)) as i32,
            &mut r,
            flags | DT_NOPREFIX,
        );
        SelectObject(dc, old_f);
    }
}

fn sync_window_title(state_rc: &Rc<RefCell<DetailState>>) {
    let (hwnd, title) = {
        let st = state_rc.borrow();
        if st.hwnd.is_null() {
            return;
        }
        (st.hwnd, st.build_window_title())
    };
    let title_w = to_wide(&title);
    unsafe {
        let _ = SetWindowTextW(hwnd, title_w.as_ptr());
    }
}

/// 關閉詳情視窗前先喚回可視且未最小化的母視窗，避免經子對話框（如編輯持股）切換焦點後母視窗被退至背景視窗後方
fn close_detail_window(hwnd: HWND, state_rc: &Rc<RefCell<DetailState>>) {
    let owner_hwnd = state_rc.borrow().owner_hwnd;
    unsafe {
        if !owner_hwnd.is_null()
            && IsWindow(owner_hwnd) != 0
            && IsWindowVisible(owner_hwnd) != 0
            && IsIconic(owner_hwnd) == 0
        {
            SetForegroundWindow(owner_hwnd);
        }
        DestroyWindow(hwnd);
    }
}

fn trigger_edit_position(hwnd: HWND, state_rc: &Rc<RefCell<DetailState>>) {
    let (item, cur_p, config, alive, owner_hwnd) = {
        let st = state_rc.borrow();
        let cur_p = st
            .chart
            .as_ref()
            .map(|c| c.price)
            .or_else(|| st.initial_quote.as_ref().map(|q| q.price));
        (
            st.item.clone(),
            cur_p,
            st.config.clone(),
            st.alive.clone(),
            st.owner_hwnd,
        )
    };
    let key = item.key();
    let lang = resolve_lang(config.language);
    let saved =
        open_edit_position_dialog_with_save(hwnd, &item, cur_p, &config, |shares, avg_cost| {
            if !alive.load(Ordering::Acquire) || unsafe { IsWindow(owner_hwnd) == 0 } {
                return Err((
                    lang,
                    crate::i18n::SaveError::WriteTempFailed("Owner window unavailable".to_string())
                        .describe(lang),
                ));
            }
            let mut req = DetailPosSaveSyncReq {
                key: key.clone(),
                shares,
                avg_cost,
                result: Ok(()),
            };
            unsafe {
                SendMessageW(
                    owner_hwnd,
                    WM_APP_DETAIL_POS_SAVE_SYNC,
                    0,
                    &mut req as *mut DetailPosSaveSyncReq as LPARAM,
                );
            }
            req.result
        });
    if let Some((shares, avg_cost)) = saved
        && alive.load(Ordering::Acquire)
        && unsafe { IsWindow(hwnd) != 0 }
    {
        let mut st = state_rc.borrow_mut();
        st.item.shares = shares;
        st.item.avg_cost = avg_cost;
        if let Some(w) = st.config.watchlist.iter_mut().find(|w| w.key() == key) {
            w.shares = shares;
            w.avg_cost = avg_cost;
        }
        st.repaint();
    }
}

unsafe extern "system" fn detail_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr_val = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr_val == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // WM_NCDESTROY 是視窗銷毀前最後一條訊息：取回並釋放 GWLP_USERDATA 中持有的 Rc。
    // 必須在遞增引用計數前處理，否則會多留下一份永遠不會被釋放的引用。
    if msg == WM_NCDESTROY {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr_val as *const RefCell<DetailState>));
        }
        return 0;
    }

    let raw = ptr_val as *const RefCell<DetailState>;
    // 遞增 Rc 引用計數，確保整個訊息派送期間 DetailState 不被提早釋放
    let state_rc: Rc<RefCell<DetailState>> = unsafe {
        Rc::increment_strong_count(raw);
        Rc::from_raw(raw)
    };

    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            if lparam == 0 {
                return 0;
            }
            let (_, _, wa_w, wa_h) = monitor_work_area(hwnd);
            let (min_x, min_y) = {
                let st = state_rc.borrow();
                (st.sc(560).min(wa_w), st.sc(460).min(wa_h))
            };
            let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            mmi.ptMinTrackSize.x = min_x;
            mmi.ptMinTrackSize.y = min_y;
            0
        }
        WM_SIZE => {
            let is_min = wparam == SIZE_MINIMIZED as usize;
            {
                let mut st = state_rc.borrow_mut();
                st.minimized = is_min;
                if is_min {
                    // 最小化時立即釋放雙緩衝點陣圖記憶體，降低多視窗同時開啟時的記憶體佔用
                    st.backbuf.destroy();
                } else {
                    st.repaint();
                }
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam & 0xFFFF) as u32).max(96);
            {
                let mut st = state_rc.borrow_mut();
                if new_dpi != st.fonts.dpi {
                    let lang = st.fonts.lang;
                    st.fonts.destroy();
                    st.fonts = DetailFonts::new(new_dpi, lang);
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
            state_rc.borrow().repaint();
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null() {
                let mut rc: RECT = unsafe { std::mem::zeroed() };
                unsafe { GetClientRect(hwnd, &mut rc) };
                {
                    let mut st = state_rc.borrow_mut();
                    st.paint(hdc, rc.right - rc.left, rc.bottom - rc.top);
                }
                unsafe { EndPaint(hwnd, &ps) };
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_REFRESH_ID {
                let (rx_repaint, rx_title, changed, started_fetch) = {
                    let mut st = state_rc.borrow_mut();
                    let (rx_repaint, rx_title) = st.poll_fetch_rx();
                    let is_open = st.is_market_open_for_timer();
                    let changed = is_open != st.last_market_open;
                    if changed {
                        st.last_market_open = is_open;
                    }
                    let should_fetch = !st.minimized && is_open;
                    // 前次抓取仍在進行時 start_fetch 會直接返回，不算「已啟動新抓取」，須照常重繪
                    let was_busy = st.loading && st.fetch_rx.is_some();
                    if should_fetch {
                        st.start_fetch();
                    }
                    (rx_repaint, rx_title, changed, should_fetch && !was_busy)
                };
                if changed || rx_title {
                    sync_window_title(&state_rc);
                }
                if (changed || rx_repaint) && !started_fetch {
                    state_rc.borrow().repaint();
                }
            }
            0
        }
        WM_APP_DETAIL_DATA => {
            let (should_repaint, title_needs_sync) = state_rc.borrow_mut().poll_fetch_rx();
            if title_needs_sync {
                sync_window_title(&state_rc);
            }
            if should_repaint {
                state_rc.borrow().repaint();
            }
            0
        }
        WM_APP_DETAIL_SYNC => {
            let maybe_cfg = {
                let guard = latest_synced_config()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                guard.clone()
            };
            if let Some(new_cfg) = maybe_cfg {
                let sync_action = {
                    let mut st = state_rc.borrow_mut();
                    let key = st.item.key();
                    if let Some(updated_item) = new_cfg.watchlist.iter().find(|w| w.key() == key) {
                        let dark_changed = st.config.dark_mode != new_cfg.dark_mode;
                        let new_dark = new_cfg.dark_mode;
                        let ext_changed = st.item.market == Market::Us
                            && st.config.include_us_extended != new_cfg.include_us_extended;
                        let new_lang = resolve_lang(new_cfg.language);
                        if new_lang != st.fonts.lang {
                            let dpi = st.fonts.dpi;
                            st.fonts.destroy();
                            st.fonts = DetailFonts::new(dpi, new_lang);
                        }
                        st.item = updated_item.clone();
                        st.config = new_cfg;
                        Some((dark_changed, new_dark, ext_changed))
                    } else {
                        None
                    }
                };
                match sync_action {
                    None => {
                        unsafe { DestroyWindow(hwnd) };
                        return 0;
                    }
                    Some((dark_changed, new_dark, ext_changed)) => {
                        if dark_changed {
                            apply_dark_title_bar(hwnd, new_dark);
                        }
                        sync_window_title(&state_rc);
                        {
                            let mut st = state_rc.borrow_mut();
                            st.reset_timer();
                            if ext_changed {
                                st.start_fetch_with_force(true);
                            }
                            st.repaint();
                        }
                    }
                }
            }
            0
        }
        WM_SETCURSOR => {
            let ht = (lparam & 0xFFFF) as u32;
            let has_hover = state_rc.borrow().hover_target.is_some();
            if ht == 1 && has_hover {
                unsafe { SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND)) };
                return 1;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let need_track = {
                let mut st = state_rc.borrow_mut();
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
                unsafe { TrackMouseEvent(&mut tme) };
            }
            {
                let mut st = state_rc.borrow_mut();
                let new_ctrl = st.hit_test_ctrl(x, y);
                let new_pt = if new_ctrl.is_none() {
                    st.map_mouse_to_point(x, y)
                } else {
                    None
                };
                let new_kv = if new_ctrl.is_none() {
                    st.hit_test_kv_tooltip(x, y)
                } else {
                    None
                };
                let ctrl_changed = core::mem::discriminant(&new_ctrl)
                    != core::mem::discriminant(&st.hover_target)
                    || match (new_ctrl, st.hover_target) {
                        (
                            Some(DetailHitTarget::RefreshChoice(a)),
                            Some(DetailHitTarget::RefreshChoice(b)),
                        ) => a != b,
                        _ => false,
                    };
                let kv_changed = match (&new_kv, &st.hover_kv_tooltip) {
                    (None, None) => false,
                    (Some((r1, s1)), Some((r2, s2))) => {
                        r1.left != r2.left
                            || r1.top != r2.top
                            || r1.right != r2.right
                            || r1.bottom != r2.bottom
                            || s1 != s2
                    }
                    _ => true,
                };
                if ctrl_changed || new_pt != st.hover_point_idx || kv_changed {
                    st.hover_target = new_ctrl;
                    st.hover_point_idx = new_pt;
                    st.hover_kv_tooltip = new_kv;
                    st.repaint();
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut st = state_rc.borrow_mut();
            st.tracking_mouse = false;
            if st.hover_target.is_some()
                || st.hover_point_idx.is_some()
                || st.hover_kv_tooltip.is_some()
            {
                st.hover_target = None;
                st.hover_point_idx = None;
                st.hover_kv_tooltip = None;
                st.repaint();
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let target = state_rc.borrow().hit_test_ctrl(x, y);
            match target {
                Some(DetailHitTarget::RefreshChoice(choice)) => {
                    let mut st = state_rc.borrow_mut();
                    if st.refresh_choice != choice {
                        st.refresh_choice = choice;
                        st.reset_timer();
                        st.repaint();
                    }
                }
                Some(DetailHitTarget::RefreshNow) => {
                    state_rc.borrow_mut().start_fetch_with_force(true);
                }
                Some(DetailHitTarget::OpenWeb) => {
                    let url_opt = {
                        let st = state_rc.borrow();
                        let sym = sanitize_symbol(&st.item.symbol);
                        if sym.is_empty() {
                            None
                        } else {
                            let encoded = crate::quote::url_encode_component(&sym);
                            Some(match st.item.market {
                                Market::Tw => format!("https://www.cnyes.com/twstock/{encoded}"),
                                Market::Us => {
                                    format!("https://invest.cnyes.com/usstock/detail/{encoded}")
                                }
                            })
                        }
                    };
                    if let Some(url) = url_opt {
                        open_url_in_browser(&url);
                    }
                }
                Some(DetailHitTarget::EditPosition) => {
                    trigger_edit_position(hwnd, &state_rc);
                }
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            match wparam {
                VK_ESCAPE => {
                    close_detail_window(hwnd, &state_rc);
                    return 0;
                }
                VK_F5 => {
                    state_rc.borrow_mut().start_fetch_with_force(true);
                    return 0;
                }
                VK_E => {
                    trigger_edit_position(hwnd, &state_rc);
                    return 0;
                }
                _ => {}
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            close_detail_window(hwnd, &state_rc);
            0
        }
        WM_DESTROY => {
            {
                let mut st = state_rc.borrow_mut();
                st.alive.store(false, Ordering::Release);
                unsafe {
                    KillTimer(hwnd, TIMER_REFRESH_ID);
                }
                {
                    let mut guard = open_windows_registry()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    guard.retain(|(_, h)| *h != hwnd as usize);
                }
                st.backbuf.destroy();
                st.fonts.destroy();
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn is_detail_window_evictable(h: HWND) -> bool {
    unsafe { IsWindow(h) != 0 && IsWindowEnabled(h) != 0 && GetLastActivePopup(h) == h }
}

/// 開啟（或喚醒既有）個股詳情與當日走勢圖子視窗，支援多檔同時開啟（上限 6 窗、同檔自動喚醒）
pub fn open_stock_detail_window(
    owner: HWND,
    item_idx: usize,
    item: StockItem,
    initial_quote: Option<QuoteData>,
    config: AppConfig,
) {
    let stock_key = item.key();

    // 1. 清理失效控制代碼；若同檔已開啟則直接喚醒至最前景（不重複開啟）
    let mut existing_hwnd: Option<HWND> = None;
    let mut evict_hwnd: Option<HWND> = None;
    let mut blocked_focus_hwnd: Option<HWND> = None;
    let open_count: usize;
    {
        let mut guard = open_windows_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.retain(|(_, h)| *h != 0 && unsafe { IsWindow(*h as HWND) != 0 });
        if let Some(pos) = guard.iter().position(|(k, _)| k == &stock_key) {
            let entry = guard.remove(pos);
            existing_hwnd = Some(entry.1 as HWND);
            guard.push(entry);
            open_count = guard.len();
        } else {
            if guard.len() >= MAX_OPEN_DETAIL_WINDOWS {
                // 僅淘汰沒有進行中模態子對話框的最早視窗；若全數都在編輯中，禁止強關未儲存對話框
                if let Some(evict_pos) = guard
                    .iter()
                    .position(|(_, h)| is_detail_window_evictable(*h as HWND))
                {
                    let oldest = guard.remove(evict_pos);
                    evict_hwnd = Some(oldest.1 as HWND);
                } else {
                    blocked_focus_hwnd = guard.last().map(|(_, h)| *h as HWND);
                }
            }
            open_count = guard.len();
        }
    }

    if let Some(h) = existing_hwnd {
        notify_detail_windows_config_changed(&config);
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
        return;
    }

    if let Some(last_h) = blocked_focus_hwnd {
        unsafe {
            if IsWindow(last_h) != 0 {
                if IsIconic(last_h) != 0 {
                    ShowWindow(last_h, SW_RESTORE);
                }
                let popup = GetLastActivePopup(last_h);
                let fg = if !popup.is_null() && IsWindow(popup) != 0 {
                    popup
                } else {
                    last_h
                };
                SetForegroundWindow(fg);
            }
        }
        return;
    }

    // 釋放鎖後再銷毀最舊視窗，避免與 WM_DESTROY 產生互鎖
    if let Some(old_h) = evict_hwnd {
        unsafe {
            if IsWindow(old_h) != 0 {
                DestroyWindow(old_h);
            }
        }
    }

    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let cls_name = to_wide("StockTW_DetailWindow_v1");
        let app_icon = load_app_icon();

        REGISTER_DETAIL_CLASS.call_once(|| {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(detail_wndproc),
                hInstance: hinst,
                hIcon: app_icon as _,
                hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                lpszClassName: cls_name.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
        });

        let owner_dpi = GetDpiForWindow(owner).max(96);
        let sc = |px: i32| ((px as f32) * (owner_dpi as f32) / 96.0).round() as i32;
        let (wa_x, wa_y, wa_w, wa_h) = monitor_work_area(owner);
        // 依所在螢幕可用工作區（扣除工作列）自動限制初始尺寸，避免低解析度螢幕被工作列遮蔽
        let w = sc(700).min((wa_w - sc(24)).max(sc(480)));
        let h = sc(580).min((wa_h - sc(24)).max(sc(380)));
        // 多視窗採階梯式錯開排列並限制於所在螢幕工作區範圍內，避免完全重疊
        let cascade = ((open_count % MAX_OPEN_DETAIL_WINDOWS) as i32) * sc(28);
        let base_x = wa_x + ((wa_w - w) / 2).max(0) - sc(40);
        let base_y = wa_y + ((wa_h - h) / 2).max(0) - sc(40);
        let max_x = (wa_x + wa_w - w).max(wa_x);
        let max_y = (wa_y + wa_h - h).max(wa_y);
        let x = (base_x + cascade).clamp(wa_x, max_x);
        let y = (base_y + cascade).clamp(wa_y, max_y);

        let lang = resolve_lang(config.language);
        let disp_name = initial_quote
            .as_ref()
            .map(|q| q.display_name.as_str())
            .unwrap_or(&item.name);
        let title_w = to_wide(&lang.detail_window_title(&item.symbol.to_uppercase(), disp_name));

        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title_w.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            w,
            h,
            owner,
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        if app_icon != 0 {
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd,
                WM_SETICON,
                ICON_SMALL,
                app_icon as LPARAM,
            );
            windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd,
                WM_SETICON,
                ICON_BIG,
                app_icon as LPARAM,
            );
        }
        apply_dark_title_bar(hwnd, config.dark_mode);

        let cached_chart = initial_quote.as_ref().and_then(|q| {
            if q.intraday_points.is_empty() {
                None
            } else {
                Some(IntradayChartData {
                    symbol: q.symbol.clone(),
                    display_name: q.display_name.clone(),
                    market: q.market,
                    price: q.price,
                    prev_close: q.prev_close,
                    change: q.change,
                    change_percent: q.change_percent,
                    open: q.open,
                    high: q.high,
                    low: q.low,
                    volume: q.volume,
                    trading_period: q.trading_period,
                    points: q.intraday_points.clone(),
                    updated_at: q.updated_at.clone(),
                    source: q.source,
                })
            }
        });
        let need_initial_fetch = cached_chart.is_none();

        let actual_dpi = GetDpiForWindow(hwnd).max(96);
        let initial_lang = resolve_lang(config.language);
        let mut detail_state = DetailState {
            hwnd,
            owner_hwnd: owner,
            item_idx,
            item,
            config,
            initial_quote,
            chart: cached_chart,
            loading: need_initial_fetch,
            last_error: None,
            refresh_choice: RefreshChoice::Sec30,
            fetch_rx: None,
            fetch_gen: 0,
            alive: std::sync::Arc::new(AtomicBool::new(true)),
            last_market_open: false,
            fonts: DetailFonts::new(actual_dpi, initial_lang),
            backbuf: BackBuffer::empty(),
            hits: Vec::new(),
            hover_target: None,
            kv_tooltips: Vec::new(),
            hover_kv_tooltip: None,
            plot_rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            hover_point_idx: None,
            tracking_mouse: false,
            minimized: false,
        };
        detail_state.last_market_open = detail_state.is_market_open_for_timer();
        let state_rc = Rc::new(RefCell::new(detail_state));
        let raw_ptr = Rc::into_raw(state_rc.clone());
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        {
            let mut guard = open_windows_registry()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard.push((stock_key, hwnd as usize));
        }

        sync_window_title(&state_rc);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);

        {
            let mut st_ref = state_rc.borrow_mut();
            st_ref.reset_timer();
            if need_initial_fetch {
                st_ref.start_fetch();
            }
        }
    }
}

#[cfg(test)]
mod tests;
