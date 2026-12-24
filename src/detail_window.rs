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

    fn paint(&mut self, hdc: HDC, w: i32, h: i32) {
        self.backbuf.ensure(hdc, w, h);
        let dc = if !self.backbuf.dc().is_null() {
            self.backbuf.dc()
        } else {
            hdc
        };

        self.hits.clear();
        self.kv_tooltips.clear();
        let dark = self.config.dark_mode;
        let lang = self.lang();
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;

        // Palette（集中建立後解構回本地名稱，供下方既有繪製程式碼沿用）
        let pal = ChartPalette {
            bg_col: if dark {
                rgb(18, 21, 28)
            } else {
                rgb(243, 246, 251)
            },
            card_bg: if dark {
                rgb(24, 28, 36)
            } else {
                rgb(255, 255, 255)
            },
            card_border: if dark {
                rgb(40, 48, 64)
            } else {
                rgb(214, 222, 234)
            },
            text_primary: if dark {
                rgb(241, 245, 249)
            } else {
                rgb(15, 23, 42)
            },
            text_muted: if dark {
                rgb(148, 163, 184)
            } else {
                rgb(100, 116, 139)
            },
            text_dim: if dark {
                rgb(100, 116, 139)
            } else {
                rgb(148, 163, 184)
            },
            div_col: if dark {
                rgb(38, 45, 61)
            } else {
                rgb(226, 232, 240)
            },
            grid_col: if dark {
                rgb(35, 41, 54)
            } else {
                rgb(236, 240, 247)
            },
            up_col: if self.is_red_up() {
                if dark {
                    rgb(239, 68, 68)
                } else {
                    rgb(220, 38, 38)
                }
            } else if dark {
                rgb(34, 197, 94)
            } else {
                rgb(22, 163, 74)
            },
            down_col: if self.is_red_up() {
                if dark {
                    rgb(34, 197, 94)
                } else {
                    rgb(22, 163, 74)
                }
            } else if dark {
                rgb(239, 68, 68)
            } else {
                rgb(220, 38, 38)
            },
            up_fill: if self.is_red_up() {
                if dark {
                    rgb(58, 26, 32)
                } else {
                    rgb(254, 226, 226)
                }
            } else if dark {
                rgb(22, 54, 38)
            } else {
                rgb(220, 252, 231)
            },
            down_fill: if self.is_red_up() {
                if dark {
                    rgb(22, 54, 38)
                } else {
                    rgb(220, 252, 231)
                }
            } else if dark {
                rgb(58, 26, 32)
            } else {
                rgb(254, 226, 226)
            },
            amber_col: if dark {
                rgb(245, 158, 11)
            } else {
                rgb(217, 119, 6)
            },
            cyan_col: if dark {
                rgb(56, 189, 248)
            } else {
                rgb(2, 132, 199)
            },
            blue_col: if dark {
                rgb(96, 165, 250)
            } else {
                rgb(37, 99, 235)
            },
        };
        let ChartPalette {
            bg_col,
            card_bg,
            card_border,
            text_primary,
            text_muted,
            text_dim,
            up_col,
            down_col,
            cyan_col,
            blue_col,
            ..
        } = pal;

        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            let bg_br = CreateSolidBrush(bg_col);
            let full_rc = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            FillRect(dc, &full_rc, bg_br);
            DeleteObject(bg_br as _);
        }

        let pad = sc(14);
        let top_y = sc(12);

        // ─── 1. 頂部摘要列 ───
        // 右側按鈕（從右往左排版）
        let btn_h = sc(26);
        let mut rx = w - pad;

        // 網頁 ↗ 按鈕
        let web_w = pill_width_for_text(
            dc,
            lang.btn_web_link(),
            self.fonts.small_bold,
            sc(18),
            sc(58),
        );
        let web_rc = RECT {
            left: rx - web_w,
            top: top_y,
            right: rx,
            bottom: top_y + btn_h,
        };
        let web_hover = matches!(self.hover_target, Some(DetailHitTarget::OpenWeb));
        draw_pill(
            dc,
            &web_rc,
            sc(6),
            if web_hover {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 36, 48)
                } else {
                    rgb(241, 245, 249)
                }
            },
            card_border,
            lang.btn_web_link(),
            text_primary,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: web_rc,
            target: DetailHitTarget::OpenWeb,
        });
        rx -= web_w + sc(6);

        // 手動刷新按鈕（青藍色）
        let ref_w = sc(30);
        let ref_rc = RECT {
            left: rx - ref_w,
            top: top_y,
            right: rx,
            bottom: top_y + btn_h,
        };
        let ref_hover = matches!(self.hover_target, Some(DetailHitTarget::RefreshNow));
        draw_pill(
            dc,
            &ref_rc,
            sc(6),
            if ref_hover {
                if dark {
                    rgb(18, 72, 96)
                } else {
                    rgb(186, 230, 253)
                }
            } else {
                if dark {
                    rgb(14, 58, 77)
                } else {
                    rgb(224, 242, 254)
                }
            },
            if dark {
                rgb(2, 132, 199)
            } else {
                rgb(56, 189, 248)
            },
            lang.btn_refresh_icon(),
            cyan_col,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: ref_rc,
            target: DetailHitTarget::RefreshNow,
        });
        rx -= ref_w + sc(8);

        // 30s / 5m / 10m 刷新選項
        for choice in RefreshChoice::all().iter().rev() {
            let cw = sc(36);
            let crc = RECT {
                left: rx - cw,
                top: top_y,
                right: rx,
                bottom: top_y + btn_h,
            };
            let active = self.refresh_choice == *choice;
            let hov = matches!(self.hover_target, Some(DetailHitTarget::RefreshChoice(c)) if c == *choice);
            let fill = if active {
                rgb(37, 99, 235)
            } else if hov {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 36, 48)
                } else {
                    rgb(241, 245, 249)
                }
            };
            let border = if active {
                rgb(59, 130, 246)
            } else {
                card_border
            };
            let fg = if active {
                rgb(255, 255, 255)
            } else {
                text_muted
            };
            draw_pill(
                dc,
                &crc,
                sc(6),
                fill,
                border,
                choice.label(),
                fg,
                self.fonts.small_bold,
            );
            self.hits.push(DetailHitRect {
                rect: crc,
                target: DetailHitTarget::RefreshChoice(*choice),
            });
            rx -= cw + sc(4);
        }

        // 左側：市場徽章 + 代碼名稱 + 開/休市標記 + 現價與漲跌
        let mut lx = pad;
        let mkt_w = sc(30);
        let mkt_rc = RECT {
            left: lx,
            top: top_y + sc(3),
            right: lx + mkt_w,
            bottom: top_y + sc(23),
        };
        let (mkt_bg, mkt_bd, mkt_fg) = match self.item.market {
            Market::Tw => (
                if dark {
                    rgb(30, 58, 95)
                } else {
                    rgb(219, 234, 254)
                },
                rgb(37, 99, 235),
                blue_col,
            ),
            Market::Us => (
                if dark {
                    rgb(49, 46, 129)
                } else {
                    rgb(224, 231, 255)
                },
                rgb(99, 102, 241),
                if dark {
                    rgb(165, 180, 252)
                } else {
                    rgb(79, 70, 229)
                },
            ),
        };
        draw_pill(
            dc,
            &mkt_rc,
            sc(5),
            mkt_bg,
            mkt_bd,
            self.item.market.badge(),
            mkt_fg,
            self.fonts.badge,
        );
        lx += mkt_w + sc(8);

        let disp_name = self.preferred_display_name();
        let title_str = if disp_name.is_empty() || disp_name.eq_ignore_ascii_case(&self.item.symbol)
        {
            self.item.symbol.to_uppercase()
        } else {
            format!("{} {}", self.item.symbol.to_uppercase(), disp_name)
        };

        let title_max_r = (rx - sc(10)).max(lx + sc(80));
        let title_rc = RECT {
            left: lx,
            top: top_y,
            right: title_max_r,
            bottom: top_y + sc(26),
        };
        draw_text_rect(
            dc,
            &title_str,
            &title_rc,
            text_primary,
            self.fonts.title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        // 第二行：現價 + 漲跌 + 開休市徽章
        let row2_y = top_y + sc(30);
        let (cur_price, prev_close, chg, pct) = if let Some(c) = &self.chart {
            (
                Some(c.price),
                Some(c.prev_close),
                c.change,
                c.change_percent,
            )
        } else if let Some(q) = &self.initial_quote {
            (
                Some(q.price),
                Some(q.prev_close),
                q.change,
                q.change_percent,
            )
        } else {
            (None, None, 0.0, 0.0)
        };
        let dec = self.price_decimals();
        let valid_cur = cur_price.filter(|p| p.is_finite());
        let price_str = valid_cur.map_or("--".to_string(), |p| format_number(p, dec));
        let p_col = if valid_cur.is_none() {
            text_muted
        } else if !chg.is_finite() || chg >= 0.0 {
            up_col
        } else {
            down_col
        };

        let chg_str = if valid_cur.is_some() && chg.is_finite() {
            let sign = if chg >= 0.0 { "+" } else { "" };
            let pct_str = format_pct_value(pct, chg >= 0.0);
            format!("{sign}{} ({pct_str})", format_number(chg, dec))
        } else {
            "--".to_string()
        };

        let (st_label, st_bg, st_fg) = self.market_status_badge();
        let st_w = pill_width_for_text(dc, st_label, self.fonts.badge, sc(18), sc(68));
        let st_rc = RECT {
            left: w - pad - st_w,
            top: row2_y + sc(3),
            right: w - pad,
            bottom: row2_y + sc(23),
        };
        draw_pill(
            dc,
            &st_rc,
            sc(10),
            st_bg,
            st_bg,
            st_label,
            st_fg,
            self.fonts.badge,
        );

        let avail_right = (st_rc.left - sc(10)).max(pad + sc(40));
        let avail_w = (avail_right - pad).max(sc(40));
        let gap_pc = sc(10);
        let price_w_lg = measure_text_width_gdi(dc, &price_str, self.fonts.price);
        let chg_w_lg = measure_text_width_gdi(dc, &chg_str, self.fonts.change);
        let (p_font, c_font, raw_p_w) = if price_w_lg + gap_pc + chg_w_lg <= avail_w {
            (self.fonts.price, self.fonts.change, price_w_lg)
        } else {
            (
                self.fonts.title,
                self.fonts.small_bold,
                measure_text_width_gdi(dc, &price_str, self.fonts.title),
            )
        };
        let actual_price_w = raw_p_w.min((avail_w - sc(40)).max(sc(30))).min(avail_w);
        let price_rc = RECT {
            left: pad,
            top: row2_y,
            right: pad + actual_price_w,
            bottom: row2_y + sc(26),
        };
        draw_text_fit(
            dc,
            &price_str,
            &price_rc,
            p_col,
            &[p_font, self.fonts.title, self.fonts.body_bold],
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let chg_left = (price_rc.right + gap_pc).min(avail_right);
        let chg_rc = RECT {
            left: chg_left,
            top: row2_y + sc(2),
            right: avail_right,
            bottom: row2_y + sc(24),
        };
        if chg_rc.right > chg_rc.left {
            draw_text_fit(
                dc,
                &chg_str,
                &chg_rc,
                p_col,
                &[c_font, self.fonts.small_bold, self.fonts.badge],
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // ─── 2. 中央當日走勢折線圖 + 成交量副圖 ───
        let vlayout = compute_detail_vertical_layout(h, self.dpi());
        let chart_bottom = vlayout.chart_bottom;
        let chart_rc = RECT {
            left: pad,
            top: vlayout.chart_top,
            right: w - pad,
            bottom: chart_bottom,
        };
        draw_round_card(dc, &chart_rc, sc(10), card_bg, card_border);

        // 十字查價列
        let readout_rc = RECT {
            left: chart_rc.left + sc(12),
            top: chart_rc.top + sc(8),
            right: chart_rc.right - sc(12),
            bottom: chart_rc.top + sc(26),
        };
        if let (Some(c), Some(idx)) = (&self.chart, self.hover_point_idx)
            && let Some(pt) = c.points.get(idx)
            && pt.price.is_finite()
        {
            let has_pc = c.prev_close.is_finite() && c.prev_close > 0.0;
            let valid_open = c.open.filter(|o| o.is_finite() && *o > 0.0);
            let (chg_disp, pct_disp, col) = if has_pc {
                let d_chg = pt.price - c.prev_close;
                let d_pct = (d_chg / c.prev_close) * 100.0;
                let sgn = if d_chg >= 0.0 { "+" } else { "" };
                let col = if d_chg >= 0.0 { up_col } else { down_col };
                (
                    format!("{sgn}{}", format_number(d_chg, dec)),
                    format_pct_value(d_pct, d_chg >= 0.0),
                    col,
                )
            } else {
                let col =
                    valid_open.map_or(up_col, |op| if pt.price >= op { up_col } else { down_col });
                ("--".to_string(), "--".to_string(), col)
            };
            let msg = format!(
                "{}   {} {}   {} {} ({})   {} {}",
                self.format_ts_hm(pt.ts),
                lang.crosshair_price(),
                format_number(pt.price, dec),
                lang.crosshair_change(),
                chg_disp,
                pct_disp,
                lang.crosshair_vol(),
                format_compact_volume(pt.volume, lang)
            );
            draw_text_fit(
                dc,
                &msg,
                &readout_rc,
                col,
                &[self.fonts.small_bold, self.fonts.badge],
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else if let Some(err) = &self.last_error {
            let err_col = if dark {
                rgb(248, 113, 113)
            } else {
                rgb(220, 38, 38)
            };
            let summary = err.summary(lang);
            draw_text_rect(
                dc,
                &summary,
                &readout_rc,
                err_col,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else if self.loading {
            draw_text_rect(
                dc,
                lang.chart_loading(),
                &readout_rc,
                text_muted,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // 繪圖區域計算（依 Y 軸數值實際寬度動態預留）
        let mut axis_w = sc(64);
        if let Some(c) = &self.chart
            && !c.points.is_empty()
        {
            let (min_p, max_p, _) = chart_price_bounds(c, prev_close.unwrap_or(c.prev_close));
            let w_max =
                measure_text_width_gdi(dc, &format_number(max_p, dec), self.fonts.small_bold);
            let w_min =
                measure_text_width_gdi(dc, &format_number(min_p, dec), self.fonts.small_bold);
            let w_vol = measure_text_width_gdi(dc, lang.chart_volume(), self.fonts.small);
            let w_tz =
                measure_text_width_gdi(dc, self.chart_timezone_label(c), self.fonts.small_bold);
            let max_lbl_w = w_max.max(w_min).max(w_vol).max(w_tz);
            let max_axis_cap = ((chart_rc.right - chart_rc.left) / 3).max(sc(64));
            axis_w = (max_lbl_w + sc(12)).clamp(sc(52), max_axis_cap);
        }
        let plot_l = chart_rc.left + sc(12);
        let plot_r = (chart_rc.right - axis_w - sc(8)).max(plot_l + sc(100));
        let plot_t = vlayout.plot_t;
        let _total_plot_h = vlayout.total_plot_h;
        let line_b = vlayout.line_b;
        let vol_t = vlayout.vol_t;
        let vol_b = vlayout.vol_b;
        let geom = PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            vol_t,
            vol_b,
            axis_w,
        };

        self.plot_rect = RECT {
            left: plot_l,
            top: plot_t,
            right: plot_r,
            bottom: vol_b,
        };

        if let Some(c) = &self.chart {
            if c.points.is_empty() {
                draw_text_rect(
                    dc,
                    lang.chart_no_data(),
                    &self.plot_rect,
                    text_muted,
                    self.fonts.body,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            } else {
                self.paint_chart_data(dc, c, prev_close.unwrap_or(c.prev_close), &geom, &pal, dark);
            }
        } else if self.loading {
            draw_text_rect(
                dc,
                lang.chart_loading(),
                &self.plot_rect,
                text_muted,
                self.fonts.body,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        } else if let Some(err) = &self.last_error {
            let err_col = if dark {
                rgb(248, 113, 113)
            } else {
                rgb(220, 38, 38)
            };
            let summary = err.summary(lang);
            draw_wrapped_centered_text(dc, &summary, &self.plot_rect, err_col, self.fonts.body);
        }

        // ─── 3. 底部雙欄詳情卡片 ───
        let cards_top = vlayout.cards_top;
        let cards_bot = vlayout.cards_bot;
        let gap = sc(10);
        let half_w = (w - pad * 2 - gap) / 2;

        // 左卡：當日行情
        let left_card = RECT {
            left: pad,
            top: cards_top,
            right: pad + half_w,
            bottom: cards_bot,
        };
        draw_round_card(dc, &left_card, sc(10), card_bg, card_border);
        self.paint_market_card(dc, &left_card, cur_price, prev_close, &pal);

        // 右卡：持股與損益
        let right_card = RECT {
            left: left_card.right + gap,
            top: cards_top,
            right: w - pad,
            bottom: cards_bot,
        };
        draw_round_card(dc, &right_card, sc(10), card_bg, card_border);
        self.paint_position_card(dc, &right_card, cur_price, &pal, dark);

        // ─── 4. 底部狀態列 ───
        let foot_top = vlayout.foot_top;
        let foot_bot = vlayout.foot_bot;
        let src_text = if let Some(c) = &self.chart {
            lang.detail_footer_source(c.source, &c.updated_at)
        } else if let Some(q) = &self.initial_quote {
            lang.detail_footer_source(q.source, &q.updated_at)
        } else {
            lang.detail_footer_source("Yahoo", "--:--:--")
        };
        let esc_txt = lang.esc_to_close();
        let esc_w = pill_width_for_text(dc, esc_txt, self.fonts.small, sc(10), sc(120));
        let foot_l_rc = RECT {
            left: pad + sc(2),
            top: foot_top,
            right: (w - pad - esc_w).max(pad + sc(42)),
            bottom: foot_bot,
        };
        draw_text_rect(
            dc,
            &src_text,
            &foot_l_rc,
            text_dim,
            self.fonts.small,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let foot_r_rc = RECT {
            left: w - pad - esc_w,
            top: foot_top,
            right: w - pad - sc(2),
            bottom: foot_bot,
        };
        draw_text_rect(
            dc,
            esc_txt,
            &foot_r_rc,
            text_dim,
            self.fonts.small,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );

        // ─── 5. 滑鼠懸停完整數值 Tooltip（繪於所有卡片與圖表之上） ───
        if let Some((ref anchor, ref tip_text)) = self.hover_kv_tooltip {
            let tip_pad_x = sc(10);
            let raw_tip_w = measure_text_width_gdi(dc, tip_text, self.fonts.small) + tip_pad_x * 2;
            let max_tip_w = (w - pad * 2).max(sc(60));
            let box_w = raw_tip_w.min(max_tip_w).max(sc(40));
            let box_h = sc(24);
            let anchor_cx = (anchor.left + anchor.right) / 2;
            let box_x = (anchor_cx - box_w / 2).clamp(pad, (w - pad - box_w).max(pad));
            let gap_tip = sc(4);
            let box_y = if anchor.top - gap_tip - box_h >= pad {
                anchor.top - gap_tip - box_h
            } else {
                (anchor.bottom + gap_tip).min((h - pad - box_h).max(pad))
            };
            let tip_rc = RECT {
                left: box_x,
                top: box_y,
                right: box_x + box_w,
                bottom: box_y + box_h,
            };
            let tip_bg = if dark {
                rgb(30, 37, 50)
            } else {
                rgb(252, 253, 255)
            };
            let tip_bd = if dark {
                rgb(71, 85, 105)
            } else {
                rgb(148, 163, 184)
            };
            draw_round_card(dc, &tip_rc, sc(6), tip_bg, tip_bd);
            let tip_text_rc = RECT {
                left: tip_rc.left + tip_pad_x,
                top: tip_rc.top,
                right: tip_rc.right - tip_pad_x,
                bottom: tip_rc.bottom,
            };
            draw_text_rect(
                dc,
                tip_text,
                &tip_text_rc,
                text_primary,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        // 輸出雙緩衝至視窗
        if !self.backbuf.dc().is_null() {
            unsafe {
                BitBlt(hdc, 0, 0, w, h, self.backbuf.dc(), 0, 0, SRCCOPY);
            }
        }
    }

    fn paint_chart_data(
        &self,
        dc: HDC,
        chart: &IntradayChartData,
        prev_close: f64,
        geom: &PlotGeom,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let (min_p, max_p, has_prev_close) = chart_price_bounds(chart, prev_close);
        let ref_close = if has_prev_close {
            Some(prev_close)
        } else {
            chart
                .open
                .filter(|o| o.is_finite() && *o > 0.0)
                .or_else(|| {
                    self.initial_quote
                        .as_ref()
                        .and_then(|q| q.open)
                        .filter(|o| o.is_finite() && *o > 0.0)
                })
        };
        let max_vol = chart
            .points
            .iter()
            .filter(|pt| pt.price.is_finite())
            .map(|pt| pt.volume)
            .max()
            .unwrap_or(1)
            .max(1);
        let axis =
            resolve_chart_time_axis(self.item.market, chart, self.config.include_us_extended);
        let ctx = ChartPaintCtx {
            chart,
            geom: *geom,
            pal: *pal,
            dark,
            axis: &axis,
            line_h: (geom.line_b - geom.plot_t).max(1),
            plot_w: (geom.plot_r - geom.plot_l).max(1),
            max_p,
            range: (max_p - min_p).max(0.0001),
            has_prev_close,
            ref_close,
            max_vol,
        };

        // 建立折線點座標與填色多邊形（依完整開市時間軸映射，盤中自然向右增長，先過濾非有限數點位）
        let valid_pts: Vec<(usize, POINT, &crate::quote::IntradayPoint)> = chart
            .points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.price.is_finite())
            .map(|(orig_idx, p)| {
                let x = ts_to_plot_x(p.ts, axis.start_ts, axis.end_ts, geom.plot_l, ctx.plot_w);
                (
                    orig_idx,
                    POINT {
                        x,
                        y: ctx.price_to_y(p.price),
                    },
                    p,
                )
            })
            .collect();
        let prev_y = if has_prev_close {
            ctx.price_to_y(prev_close)
        } else {
            geom.line_b
        };

        // 水平網格、右側價格軸、正規開收盤標記與底部時間軸刻度
        self.draw_grid_and_axes(dc, &ctx);
        // 走勢折線與昨收上下分界填色（含昨收虛線標籤與盤中最新端點圓點）
        self.draw_price_polyline_and_fill(dc, &ctx, prev_close, &valid_pts, prev_y);
        // 成交量副圖柱狀
        self.draw_volume_bars(dc, &ctx, &valid_pts);
        // 十字準線與右側價格膠囊
        self.draw_crosshair_readout(dc, &ctx, &valid_pts);
    }

    /// 繪製水平網格、右側價格軸、成交量分隔線與底部時間軸刻度（含右下角時區標示）
    fn draw_grid_and_axes(&self, dc: HDC, ctx: &ChartPaintCtx) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            vol_t,
            vol_b,
            axis_w,
        } = ctx.geom;
        let ChartPalette {
            grid_col,
            div_col,
            text_muted,
            text_dim,
            ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();
        let line_h = ctx.line_h;
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let max_p = ctx.max_p;
        let range = ctx.range;

        unsafe {
            // 水平網格與右側價格軸
            let gpen = CreatePen(PS_SOLID, 1, grid_col);
            let old_pen = SelectObject(dc, gpen as _);
            for i in 0..=4 {
                let gy = plot_t + (line_h * i) / 4;
                MoveToEx(dc, plot_l, gy, ptr::null_mut());
                LineTo(dc, plot_r, gy);
                let val = max_p - range * (i as f64 / 4.0);
                let ax_rc = RECT {
                    left: plot_r + sc(6),
                    top: gy - sc(8),
                    right: plot_r + axis_w,
                    bottom: gy + sc(8),
                };
                draw_text_fit(
                    dc,
                    &format_number(val, dec),
                    &ax_rc,
                    text_muted,
                    &[self.fonts.small, self.fonts.badge],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            SelectObject(dc, old_pen);
            DeleteObject(gpen as _);
        }

        // 美股開啟盤前盤後時，以細淡垂直虛線與小標區隔正規開盤（09:30）與正規收盤（16:00）
        self.draw_regular_session_markers(dc, ctx);

        unsafe {
            // K/折線與成交量分隔線
            let dpen = CreatePen(PS_SOLID, 1, div_col);
            let old_pen = SelectObject(dc, dpen as _);
            MoveToEx(dc, plot_l, line_b + sc(4), ptr::null_mut());
            LineTo(dc, plot_r, line_b + sc(4));
            let vol_lbl_rc = RECT {
                left: plot_r + sc(6),
                top: vol_t,
                right: plot_r + axis_w,
                bottom: vol_t + sc(16),
            };
            draw_text_rect(
                dc,
                lang.chart_volume(),
                &vol_lbl_rc,
                text_dim,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            SelectObject(dc, old_pen);
            DeleteObject(dpen as _);
        }

        // 底部完整開市時間軸刻度（依語意時間點定位，附窄視窗防重疊保護）
        let time_y = vol_b + sc(3);
        let tick_count = axis.ticks.len();
        if tick_count >= 2 {
            let min_gap = sc(6);
            let last_lbl = &axis.ticks[tick_count - 1].1;
            let last_w = measure_text_width_gdi(dc, last_lbl, self.fonts.small).max(sc(34));
            let last_left_bound = (plot_r - last_w - min_gap).max(plot_l);
            let mut prev_right_edge = plot_l - min_gap;

            for (t, (ts, lbl)) in axis.ticks.iter().enumerate() {
                let lbl_w = measure_text_width_gdi(dc, lbl, self.fonts.small).max(sc(34));
                let tw = lbl_w + sc(4);
                let (trc, align) = if t == 0 {
                    let r = (plot_l + tw).min(plot_r);
                    prev_right_edge = r;
                    (
                        RECT {
                            left: plot_l,
                            top: time_y,
                            right: r,
                            bottom: time_y + sc(16),
                        },
                        DT_LEFT,
                    )
                } else if t == tick_count - 1 {
                    (
                        RECT {
                            left: (plot_r - tw).max(plot_l),
                            top: time_y,
                            right: plot_r,
                            bottom: time_y + sc(16),
                        },
                        DT_RIGHT,
                    )
                } else {
                    let tx = ts_to_plot_x(*ts, axis.start_ts, axis.end_ts, plot_l, plot_w);
                    let l = (tx - tw / 2).max(plot_l);
                    let r = (l + tw).min(plot_r);
                    if l < prev_right_edge + min_gap || r > last_left_bound {
                        continue;
                    }
                    prev_right_edge = r;
                    (
                        RECT {
                            left: l,
                            top: time_y,
                            right: r,
                            bottom: time_y + sc(16),
                        },
                        DT_CENTER,
                    )
                };
                draw_text_rect(
                    dc,
                    lbl,
                    &trc,
                    text_muted,
                    self.fonts.small,
                    align | DT_VCENTER | DT_SINGLELINE,
                );
            }
        } else if let Some((_, lbl)) = axis.ticks.first() {
            let trc = RECT {
                left: plot_l,
                top: time_y,
                right: (plot_l + sc(48)).min(plot_r),
                bottom: time_y + sc(16),
            };
            draw_text_rect(
                dc,
                lbl,
                &trc,
                text_muted,
                self.fonts.small,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // 右下角時區標示（粗體，對齊右側價格／成交量欄，與時間刻度保留安全間距不重疊）
        let tz_lbl = self.chart_timezone_label(ctx.chart);
        let tz_rc = RECT {
            left: plot_r + sc(6),
            top: time_y,
            right: plot_r + axis_w,
            bottom: time_y + sc(16),
        };
        draw_text_fit(
            dc,
            tz_lbl,
            &tz_rc,
            text_muted,
            &[self.fonts.small_bold, self.fonts.badge],
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    /// 美股開啟盤前盤後時，以細淡垂直虛線與小標區隔正規開盤（09:30）與正規收盤（16:00）
    fn draw_regular_session_markers(&self, dc: HDC, ctx: &ChartPaintCtx) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            vol_b,
            ..
        } = ctx.geom;
        let ChartPalette { text_dim, .. } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let dark = ctx.dark;

        let Some((reg_s, reg_e)) = axis.us_regular_bounds else {
            return;
        };
        let sep_col = if dark {
            rgb(62, 74, 96)
        } else {
            rgb(203, 213, 225)
        };
        let rx_open = ts_to_plot_x(reg_s, axis.start_ts, axis.end_ts, plot_l, plot_w);
        let rx_close = ts_to_plot_x(reg_e, axis.start_ts, axis.end_ts, plot_l, plot_w);
        unsafe {
            let spen = CreatePen(PS_DOT, 1, sep_col);
            let old_pen = SelectObject(dc, spen as _);
            for sx in [rx_open, rx_close] {
                if sx > plot_l + sc(4) && sx < plot_r - sc(4) {
                    MoveToEx(dc, sx, plot_t, ptr::null_mut());
                    LineTo(dc, sx, vol_b);
                }
            }
            SelectObject(dc, old_pen);
            DeleteObject(spen as _);
        }

        let open_lbl = lang.chart_regular_open();
        let close_lbl = lang.chart_regular_close();
        let open_w = measure_text_width_gdi(dc, open_lbl, self.fonts.badge);
        let close_w = measure_text_width_gdi(dc, close_lbl, self.fonts.badge);
        let lbl_pad = sc(4);
        let lbl_top = plot_t + sc(2);
        let lbl_bot = lbl_top + sc(14);
        // 優先靠虛線右側顯示；若與下條虛線或右邊界衝突則略過或改置左側
        if rx_open + lbl_pad + open_w <= (rx_close - lbl_pad).min(plot_r) {
            let rc = RECT {
                left: rx_open + lbl_pad,
                top: lbl_top,
                right: (rx_open + lbl_pad + open_w + sc(2)).min(plot_r),
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                open_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
        if rx_close + lbl_pad + close_w <= plot_r {
            let rc = RECT {
                left: rx_close + lbl_pad,
                top: lbl_top,
                right: (rx_close + lbl_pad + close_w + sc(2)).min(plot_r),
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                close_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else if rx_close - lbl_pad - close_w >= rx_open + lbl_pad + open_w + sc(6) {
            let rc = RECT {
                left: rx_close - lbl_pad - close_w - sc(2),
                top: lbl_top,
                right: rx_close - lbl_pad,
                bottom: lbl_bot,
            };
            draw_text_rect(
                dc,
                close_lbl,
                &rc,
                text_dim,
                self.fonts.badge,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    /// 繪製走勢折線與昨收上下分界填色（含昨收虛線標籤與盤中最新端點圓點）
    fn draw_price_polyline_and_fill(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        prev_close: f64,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
        prev_y: i32,
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            line_b,
            ..
        } = ctx.geom;
        let ChartPalette {
            amber_col,
            up_col,
            down_col,
            up_fill,
            down_fill,
            ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();
        let dark = ctx.dark;
        let has_prev_close = ctx.has_prev_close;

        let n = valid_pts.len();
        let mut poly_pts: Vec<POINT> = Vec::with_capacity(n + 2);
        poly_pts.extend(valid_pts.iter().map(|(_, pt, _)| *pt));
        if let (Some(&first), Some(&last)) = (poly_pts.first(), poly_pts.last()) {
            poly_pts.push(POINT {
                x: last.x,
                y: prev_y,
            });
            poly_pts.push(POINT {
                x: first.x,
                y: prev_y,
            });
        }
        let pts = &poly_pts[..n];

        let stroke_w = sc(2).max(2);
        unsafe {
            // 1) 昨收以上（漲）
            let saved_above = SaveDC(dc);
            IntersectClipRect(
                dc,
                plot_l,
                plot_t - stroke_w,
                plot_r + 1,
                prev_y.max(plot_t),
            );
            if poly_pts.len() >= 3 {
                let br = CreateSolidBrush(up_fill);
                let np = CreatePen(PS_SOLID, 0, up_fill);
                let obr = SelectObject(dc, br as _);
                let opn = SelectObject(dc, np as _);
                Polygon(dc, poly_pts.as_ptr(), poly_pts.len() as i32);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(br as _);
                DeleteObject(np as _);
            }
            if pts.len() >= 2 {
                let pen = CreatePen(PS_SOLID, stroke_w, up_col);
                let opn = SelectObject(dc, pen as _);
                Polyline(dc, pts.as_ptr(), pts.len() as i32);
                SelectObject(dc, opn);
                DeleteObject(pen as _);
            }
            RestoreDC(dc, saved_above);

            // 2) 昨收以下（跌）
            let saved_below = SaveDC(dc);
            IntersectClipRect(
                dc,
                plot_l,
                prev_y.min(line_b),
                plot_r + 1,
                line_b + stroke_w,
            );
            if poly_pts.len() >= 3 {
                let br = CreateSolidBrush(down_fill);
                let np = CreatePen(PS_SOLID, 0, down_fill);
                let obr = SelectObject(dc, br as _);
                let opn = SelectObject(dc, np as _);
                Polygon(dc, poly_pts.as_ptr(), poly_pts.len() as i32);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(br as _);
                DeleteObject(np as _);
            }
            if pts.len() >= 2 {
                let pen = CreatePen(PS_SOLID, stroke_w, down_col);
                let opn = SelectObject(dc, pen as _);
                Polyline(dc, pts.as_ptr(), pts.len() as i32);
                SelectObject(dc, opn);
                DeleteObject(pen as _);
            }
            RestoreDC(dc, saved_below);

            // 昨收虛線與標籤繪製於走勢填色與折線之上，避免被上層圖層遮擋
            if has_prev_close {
                let ppen = CreatePen(PS_DOT, 1, amber_col);
                let opn = SelectObject(dc, ppen as _);
                MoveToEx(dc, plot_l, prev_y, ptr::null_mut());
                LineTo(dc, plot_r, prev_y);
                SelectObject(dc, opn);
                DeleteObject(ppen as _);

                let prev_lbl = format!(
                    "{} {}",
                    lang.chart_prev_close(),
                    format_number(prev_close, dec)
                );
                let prev_lbl_y = if prev_y - sc(18) >= plot_t {
                    prev_y - sc(18)
                } else {
                    prev_y + sc(2)
                };
                let pad_x = sc(3);
                let text_w = measure_text_width_gdi(dc, &prev_lbl, self.fonts.small);
                let bg_w = (text_w + pad_x * 2).min((plot_r - plot_l - sc(8)).max(sc(40)));
                let bg_rc = RECT {
                    left: plot_l + sc(4),
                    top: prev_lbl_y,
                    right: plot_l + sc(4) + bg_w,
                    bottom: prev_lbl_y + sc(16),
                };
                let prev_bg = if dark {
                    rgb(16, 20, 27)
                } else {
                    rgb(255, 255, 255)
                };
                let bg_br = CreateSolidBrush(prev_bg);
                let bg_pen = CreatePen(PS_SOLID, 1, prev_bg);
                let obr = SelectObject(dc, bg_br as _);
                let opn = SelectObject(dc, bg_pen as _);
                let r = sc(3) * 2;
                RoundRect(dc, bg_rc.left, bg_rc.top, bg_rc.right, bg_rc.bottom, r, r);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(bg_br as _);
                DeleteObject(bg_pen as _);

                let text_rc = RECT {
                    left: bg_rc.left + pad_x,
                    top: bg_rc.top,
                    right: (bg_rc.right - pad_x).max(bg_rc.left + pad_x),
                    bottom: bg_rc.bottom,
                };
                draw_text_rect(
                    dc,
                    &prev_lbl,
                    &text_rc,
                    amber_col,
                    self.fonts.small,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            // 盤中即時最新端點圓點（含淡光暈，強化向右推進感；開盤單點時也確保可見）
            if (self.is_market_open_for_timer() || n == 1)
                && let Some((_, lp, lpt)) = valid_pts.last()
            {
                let is_up = ctx.is_price_up(lpt.price);
                let dot_col = if is_up { up_col } else { down_col };
                let halo_col = blend_rgb(dot_col, ctx.pal.card_bg, 0.28);
                let r_halo = sc(6);
                let r_dot = sc(3);
                let hbr = CreateSolidBrush(halo_col);
                let hpen = CreatePen(PS_SOLID, 1, halo_col);
                let dbr = CreateSolidBrush(dot_col);
                let dpen = CreatePen(PS_SOLID, 1, dot_col);
                let obr = SelectObject(dc, hbr as _);
                let opn = SelectObject(dc, hpen as _);
                Ellipse(
                    dc,
                    lp.x - r_halo,
                    lp.y - r_halo,
                    lp.x + r_halo,
                    lp.y + r_halo,
                );
                SelectObject(dc, dbr as _);
                SelectObject(dc, dpen as _);
                Ellipse(dc, lp.x - r_dot, lp.y - r_dot, lp.x + r_dot, lp.y + r_dot);
                SelectObject(dc, obr);
                SelectObject(dc, opn);
                DeleteObject(hbr as _);
                DeleteObject(hpen as _);
                DeleteObject(dbr as _);
                DeleteObject(dpen as _);
            }
        }
    }

    /// 繪製成交量柱狀圖（依完整開市分鐘數計算固定柱寬，開盤初期不會過寬重疊）
    fn draw_volume_bars(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            vol_t,
            vol_b,
            ..
        } = ctx.geom;
        let ChartPalette {
            up_col, down_col, ..
        } = ctx.pal;
        let plot_w = ctx.plot_w;
        let axis = ctx.axis;
        let max_vol = ctx.max_vol;

        // 成交量柱狀圖（依完整開市分鐘數計算固定柱寬，開盤初期不會過寬重疊）
        let vol_h = (vol_b - vol_t).max(4);
        let expected_bars = ((axis.end_ts - axis.start_ts) / 60).max(1) as f32;
        let bar_w = ((plot_w as f32 / expected_bars) * 0.72).round().max(1.0) as i32;
        unsafe {
            let up_br = CreateSolidBrush(up_col);
            let down_br = CreateSolidBrush(down_col);
            for (_, pt, p) in valid_pts {
                if p.volume == 0 {
                    continue;
                }
                let vh = ((p.volume as f64 / max_vol as f64) * vol_h as f64)
                    .round()
                    .max(1.0) as i32;
                let cx = pt.x;
                let left = (cx - bar_w / 2).max(plot_l);
                let right = (cx + (bar_w - bar_w / 2).max(1)).min(plot_r).max(left + 1);
                let rc = RECT {
                    left,
                    top: vol_b - vh,
                    right,
                    bottom: vol_b,
                };
                FillRect(
                    dc,
                    &rc,
                    if ctx.is_price_up(p.price) {
                        up_br
                    } else {
                        down_br
                    },
                );
            }
            DeleteObject(up_br as _);
            DeleteObject(down_br as _);
        }
    }

    /// 繪製十字準線、圓點標記與右側價格膠囊
    fn draw_crosshair_readout(
        &self,
        dc: HDC,
        ctx: &ChartPaintCtx,
        valid_pts: &[(usize, POINT, &crate::quote::IntradayPoint)],
    ) {
        let PlotGeom {
            plot_l,
            plot_r,
            plot_t,
            vol_b,
            axis_w,
            ..
        } = ctx.geom;
        let ChartPalette {
            up_col, down_col, ..
        } = ctx.pal;
        let sc = |px: i32| self.sc(px);
        let dec = self.price_decimals();
        let dark = ctx.dark;

        // 十字準線繪製
        if let Some(hidx) = self.hover_point_idx
            && let Some((_, hp, pt)) = valid_pts.iter().find(|(orig_idx, _, _)| *orig_idx == hidx)
        {
            let is_up = ctx.is_price_up(pt.price);
            let dot_col = if is_up { up_col } else { down_col };
            let cross_col = if dark {
                rgb(148, 163, 184)
            } else {
                rgb(100, 116, 139)
            };
            unsafe {
                let cpen = CreatePen(PS_DOT, 1, cross_col);
                let opn = SelectObject(dc, cpen as _);
                MoveToEx(dc, hp.x, plot_t, ptr::null_mut());
                LineTo(dc, hp.x, vol_b);
                MoveToEx(dc, plot_l, hp.y, ptr::null_mut());
                LineTo(dc, plot_r, hp.y);
                SelectObject(dc, opn);
                DeleteObject(cpen as _);

                // 圓點標記
                let r_outer = sc(5);
                let r_inner = sc(3);
                let wbr = CreateSolidBrush(rgb(255, 255, 255));
                let dbr = CreateSolidBrush(dot_col);
                let np = CreatePen(PS_SOLID, 1, dot_col);
                let obr = SelectObject(dc, wbr as _);
                let opn2 = SelectObject(dc, np as _);
                Ellipse(
                    dc,
                    hp.x - r_outer,
                    hp.y - r_outer,
                    hp.x + r_outer,
                    hp.y + r_outer,
                );
                SelectObject(dc, dbr as _);
                Ellipse(
                    dc,
                    hp.x - r_inner,
                    hp.y - r_inner,
                    hp.x + r_inner,
                    hp.y + r_inner,
                );
                SelectObject(dc, obr);
                SelectObject(dc, opn2);
                DeleteObject(wbr as _);
                DeleteObject(dbr as _);
                DeleteObject(np as _);
            }

            // 右側價格膠囊
            let pill_bg = if is_up == self.is_red_up() {
                if dark {
                    rgb(127, 29, 29)
                } else {
                    rgb(220, 38, 38)
                }
            } else {
                if dark {
                    rgb(20, 83, 45)
                } else {
                    rgb(22, 163, 74)
                }
            };
            let prc = RECT {
                left: plot_r + sc(4),
                top: hp.y - sc(10),
                right: plot_r + axis_w + sc(4),
                bottom: hp.y + sc(10),
            };
            draw_pill(
                dc,
                &prc,
                sc(4),
                pill_bg,
                dot_col,
                &format_number(pt.price, dec),
                rgb(255, 255, 255),
                self.fonts.small_bold,
            );
        }
    }

    fn paint_market_card(
        &mut self,
        dc: HDC,
        card: &RECT,
        cur_price: Option<f64>,
        prev_close: Option<f64>,
        pal: &ChartPalette,
    ) {
        let ChartPalette {
            text_primary,
            text_muted,
            div_col,
            up_col,
            down_col,
            ..
        } = *pal;
        let sc = |px: i32| self.sc(px);
        let lang = self.lang();
        let dec = self.price_decimals();

        let title_rc = RECT {
            left: card.left + sc(14),
            top: card.top + sc(10),
            right: card.right - sc(14),
            bottom: card.top + sc(30),
        };
        let is_open = self.is_market_open_for_timer();
        let card_title = if is_open {
            lang.detail_market_card()
        } else {
            lang.detail_market_card_closed()
        };
        draw_text_rect(
            dc,
            card_title,
            &title_rc,
            text_primary,
            self.fonts.card_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if !is_open && let Some(tag_text) = self.closed_trading_day_tag() {
            let title_w = measure_text_width_gdi(dc, card_title, self.fonts.card_title);
            let tag_x = title_rc.left + title_w + sc(8);
            if tag_x < title_rc.right {
                let tag_rc = RECT {
                    left: tag_x,
                    top: title_rc.top,
                    right: title_rc.right,
                    bottom: title_rc.bottom,
                };
                let note_col = if self.config.dark_mode {
                    rgb(251, 191, 36)
                } else {
                    rgb(180, 110, 10)
                };
                draw_text_fit(
                    dc,
                    &tag_text,
                    &tag_rc,
                    note_col,
                    &[self.fonts.small, self.fonts.badge],
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        let div_y = card.top + sc(34);
        unsafe {
            let p = CreatePen(PS_SOLID, 1, div_col);
            let op = SelectObject(dc, p as _);
            MoveToEx(dc, card.left + sc(14), div_y, ptr::null_mut());
            LineTo(dc, card.right - sc(14), div_y);
            SelectObject(dc, op);
            DeleteObject(p as _);
        }

        let (open_v, high_v, low_v, vol_v) = if let Some(c) = &self.chart {
            (c.open, c.high, c.low, c.volume)
        } else if let Some(q) = &self.initial_quote {
            (q.open, q.high, q.low, q.volume)
        } else {
            (None, None, None, None)
        };

        let valid_pc = prev_close.filter(|pc| pc.is_finite() && *pc > 0.0);
        let amp_str = match (high_v, low_v, valid_pc) {
            (Some(hi), Some(lo), Some(pc)) if hi.is_finite() && lo.is_finite() => {
                format_pct_value(((hi - lo) / pc) * 100.0, false)
            }
            _ => "--".to_string(),
        };
        let open_col = match (open_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(o), Some(pc)) if o > pc => up_col,
            (Some(o), Some(pc)) if o < pc => down_col,
            _ => text_primary,
        };
        let hi_col = match (high_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(hi), Some(pc)) if hi > pc => up_col,
            (Some(hi), Some(pc)) if hi < pc => down_col,
            _ => text_primary,
        };
        let lo_col = match (low_v.filter(|v| v.is_finite()), valid_pc) {
            (Some(lo), Some(pc)) if lo > pc => up_col,
            (Some(lo), Some(pc)) if lo < pc => down_col,
            _ => text_primary,
        };
        let _ = cur_price;

        let vol_disp = vol_v.map_or("--".to_string(), |v| format_compact_volume(v, lang));
        let vol_tip = vol_v
            .filter(|&v| v >= 10_000)
            .map(|v| format_kv_tooltip(lang.volume(), &format_number(v as f64, 0)));

        let rows = [
            (
                KvCell::new(
                    lang.lbl_open_price(),
                    open_v.map_or("--".to_string(), |v| format_number(v, dec)),
                    open_col,
                ),
                KvCell::new(
                    lang.lbl_prev_close_price(),
                    prev_close.map_or("--".to_string(), |v| format_number(v, dec)),
                    text_primary,
                ),
            ),
            (
                KvCell::new(
                    lang.lbl_high_price(),
                    high_v.map_or("--".to_string(), |v| format_number(v, dec)),
                    hi_col,
                ),
                KvCell::new(
                    lang.lbl_low_price(),
                    low_v.map_or("--".to_string(), |v| format_number(v, dec)),
                    lo_col,
                ),
            ),
            (
                KvCell {
                    label: lang.volume(),
                    value: vol_disp,
                    compact_value: None,
                    color: text_primary,
                    tooltip: vol_tip,
                },
                KvCell::new(lang.lbl_amplitude(), amp_str, text_primary),
            ),
        ];

        draw_kv_rows(
            dc,
            card,
            div_y + sc(10),
            &rows,
            &self.fonts,
            text_muted,
            &mut self.kv_tooltips,
        );
    }

    fn paint_position_card(
        &mut self,
        dc: HDC,
        card: &RECT,
        cur_price: Option<f64>,
        pal: &ChartPalette,
        dark: bool,
    ) {
        let ChartPalette {
            text_primary,
            text_muted,
            div_col,
            up_col,
            down_col,
            blue_col,
            card_border,
            ..
        } = *pal;
        let dpi = self.dpi();
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        let lang = self.lang();
        let dec = self.price_decimals();

        let btn_w = pill_width_for_text(
            dc,
            lang.btn_edit_position(),
            self.fonts.small_bold,
            sc(18),
            sc(74),
        );
        let btn_rc = RECT {
            left: card.right - sc(14) - btn_w,
            top: card.top + sc(8),
            right: card.right - sc(14),
            bottom: card.top + sc(30),
        };
        let hov = matches!(self.hover_target, Some(DetailHitTarget::EditPosition));
        draw_pill(
            dc,
            &btn_rc,
            sc(6),
            if hov {
                if dark {
                    rgb(45, 55, 72)
                } else {
                    rgb(226, 232, 240)
                }
            } else {
                if dark {
                    rgb(30, 41, 59)
                } else {
                    rgb(241, 245, 249)
                }
            },
            card_border,
            lang.btn_edit_position(),
            blue_col,
            self.fonts.small_bold,
        );
        self.hits.push(DetailHitRect {
            rect: btn_rc,
            target: DetailHitTarget::EditPosition,
        });

        let title_rc = RECT {
            left: card.left + sc(14),
            top: card.top + sc(10),
            right: btn_rc.left - sc(8),
            bottom: card.top + sc(30),
        };
        draw_text_rect(
            dc,
            lang.detail_position_card(),
            &title_rc,
            text_primary,
            self.fonts.card_title,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let div_y = card.top + sc(34);
        unsafe {
            let p = CreatePen(PS_SOLID, 1, div_col);
            let op = SelectObject(dc, p as _);
            MoveToEx(dc, card.left + sc(14), div_y, ptr::null_mut());
            LineTo(dc, card.right - sc(14), div_y);
            SelectObject(dc, op);
            DeleteObject(p as _);
        }

        if !self.item.has_position() {
            let hint_rc = RECT {
                left: card.left + sc(14),
                top: div_y + sc(10),
                right: card.right - sc(14),
                bottom: card.bottom - sc(12),
            };
            let hint_txt = lang.no_position_hint();
            let wide = to_wide(hint_txt);
            let mut calc_rc = RECT {
                left: 0,
                top: 0,
                right: (hint_rc.right - hint_rc.left).max(1),
                bottom: 0,
            };
            let th = unsafe {
                let old_f = SelectObject(dc, self.fonts.small as _);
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
            let top = (hint_rc.top + (hint_rc.bottom - hint_rc.top - th) / 2).max(hint_rc.top);
            let draw_rc = RECT {
                left: hint_rc.left,
                top,
                right: hint_rc.right,
                bottom: hint_rc.bottom,
            };
            draw_text_rect(
                dc,
                hint_txt,
                &draw_rc,
                text_muted,
                self.fonts.small,
                DT_WORDBREAK | DT_CENTER,
            );
            return;
        }

        let cost_basis = self.item.shares * self.item.avg_cost;
        let cost_compact = (cost_basis.is_finite() && cost_basis.abs() >= 10_000.0)
            .then(|| format_compact_amount(cost_basis, lang));
        let (mkt_val_str, mkt_compact, pnl_str, pnl_compact, pct_str, pnl_col) =
            match cur_price.and_then(|p| self.item.pnl(p).map(|res| (p, res))) {
                Some((p, (pnl, pct))) => {
                    let sgn = if pnl >= 0.0 { "+" } else { "" };
                    let col = if pnl >= 0.0 { up_col } else { down_col };
                    let mkt_val = self.item.shares * p;
                    let mkt_c = (mkt_val.is_finite() && mkt_val.abs() >= 10_000.0)
                        .then(|| format_compact_amount(mkt_val, lang));
                    let pnl_c = (pnl.is_finite() && pnl.abs() >= 10_000.0)
                        .then(|| format!("{sgn}{}", format_compact_amount(pnl, lang)));
                    (
                        format_number(mkt_val, dec),
                        mkt_c,
                        format!("{sgn}{}", format_number(pnl, dec)),
                        pnl_c,
                        format_pct_value(pct, pnl >= 0.0),
                        col,
                    )
                }
                None => (
                    "--".to_string(),
                    None,
                    "--".to_string(),
                    None,
                    "--".to_string(),
                    text_muted,
                ),
            };

        let rows = [
            (
                KvCell::new(
                    lang.lbl_shares(),
                    format_shares(self.item.shares),
                    text_primary,
                ),
                KvCell::new(
                    lang.lbl_avg_cost(),
                    format_number(self.item.avg_cost, dec),
                    text_primary,
                ),
            ),
            (
                KvCell::new(
                    lang.lbl_total_cost(),
                    format_number(cost_basis, dec),
                    text_primary,
                )
                .with_compact(cost_compact),
                KvCell::new(lang.lbl_market_value(), mkt_val_str, text_primary)
                    .with_compact(mkt_compact),
            ),
            (
                KvCell::new(lang.lbl_unrealized_pnl(), pnl_str, pnl_col).with_compact(pnl_compact),
                KvCell::new(lang.lbl_return_pct(), pct_str, pnl_col),
            ),
        ];

        draw_kv_rows(
            dc,
            card,
            div_y + sc(10),
            &rows,
            &self.fonts,
            text_muted,
            &mut self.kv_tooltips,
        );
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

#[derive(Debug, Clone)]
struct ChartTimeAxis {
    start_ts: i64,
    end_ts: i64,
    ticks: Vec<(i64, String)>,
    us_regular_bounds: Option<(i64, i64)>,
}

fn market_tz_offset(market: Market, ts: i64) -> FixedOffset {
    match market {
        Market::Tw => FixedOffset::east_opt(8 * 3600).unwrap(),
        Market::Us => {
            let utc = DateTime::from_timestamp(ts, 0).unwrap_or_else(Utc::now);
            us_eastern_offset(utc)
        }
    }
}

fn format_ts_hm_for_market(market: Market, ts: i64) -> String {
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return "--:--".to_string();
    };
    let offset = market_tz_offset(market, ts);
    utc.with_timezone(&offset).format("%H:%M").to_string()
}

fn active_trading_period(
    chart: Option<&IntradayChartData>,
    initial_quote: Option<&QuoteData>,
    now_ts: i64,
) -> Option<TradingPeriod> {
    chart
        .and_then(|c| c.trading_period)
        .filter(|tp| !tp.is_stale(now_ts))
        .or_else(|| {
            initial_quote
                .and_then(|q| q.trading_period)
                .filter(|tp| !tp.is_stale(now_ts))
        })
}

fn resolve_market_open_at(
    market: Market,
    chart: Option<&IntradayChartData>,
    initial_quote: Option<&QuoteData>,
    include_us_extended: bool,
    now_utc: DateTime<Utc>,
) -> bool {
    let now_ts = now_utc.timestamp();
    let period = active_trading_period(chart, initial_quote, now_ts);
    let fallback = current_market_status_at(now_utc, include_us_extended);
    match market {
        Market::Tw => period.map_or(fallback.tw_open, |tp| tp.is_tw_open(now_ts)),
        Market::Us => period.map_or(fallback.us_open, |tp| {
            tp.is_us_open(now_ts, include_us_extended)
        }),
    }
}

fn resolve_closed_trading_day_tag(
    lang: Lang,
    market: Market,
    chart: Option<&IntradayChartData>,
    initial_quote: Option<&QuoteData>,
) -> Option<String> {
    let ts = chart
        .and_then(|c| {
            c.points
                .last()
                .map(|p| p.ts)
                .filter(|&t| t > 0)
                .or_else(|| c.trading_period.map(|tp| tp.reg_start).filter(|&t| t > 0))
        })
        .or_else(|| {
            initial_quote
                .and_then(|q| q.trading_period)
                .map(|tp| tp.reg_start)
                .filter(|&t| t > 0)
        })?;
    format_trading_day_tag(lang, market, ts)
}

fn format_trading_day_tag(lang: Lang, market: Market, ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    let utc = DateTime::from_timestamp(ts, 0)?;
    let offset = market_tz_offset(market, ts);
    let mm_dd = utc.with_timezone(&offset).format("%m/%d").to_string();
    Some(lang.detail_trading_day_tag(&mm_dd))
}

fn local_day_hm_ts(ref_ts: i64, offset: FixedOffset, hour: u32, min: u32) -> i64 {
    let utc = DateTime::from_timestamp(ref_ts, 0).unwrap_or_else(Utc::now);
    let local_date = utc.with_timezone(&offset).date_naive();
    local_date
        .and_hms_opt(hour, min, 0)
        .and_then(|ndt| offset.from_local_datetime(&ndt).single())
        .map_or(ref_ts, |dt| dt.timestamp())
}

fn ts_to_plot_x(ts: i64, start_ts: i64, end_ts: i64, plot_l: i32, plot_w: i32) -> i32 {
    let span = (end_ts - start_ts).max(1) as f64;
    let ratio = ((ts - start_ts) as f64 / span).clamp(0.0, 1.0);
    plot_l + (ratio * plot_w as f64).round() as i32
}

fn blend_rgb(fg: u32, bg: u32, alpha: f32) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let fr = (fg & 0xFF) as f32;
    let fg_c = ((fg >> 8) & 0xFF) as f32;
    let fb = ((fg >> 16) & 0xFF) as f32;
    let br = (bg & 0xFF) as f32;
    let bg_c = ((bg >> 8) & 0xFF) as f32;
    let bb = ((bg >> 16) & 0xFF) as f32;
    rgb(
        (fr * a + br * inv).round() as u8,
        (fg_c * a + bg_c * inv).round() as u8,
        (fb * a + bb * inv).round() as u8,
    )
}

fn map_x_to_point_index(
    x: i32,
    plot_l: i32,
    plot_w: i32,
    points: &[crate::quote::IntradayPoint],
    start_ts: i64,
    end_ts: i64,
    tolerance_px: i32,
) -> Option<usize> {
    let n = points.len();
    if n == 0 || plot_w <= 0 {
        return None;
    }
    let first_x = ts_to_plot_x(points[0].ts, start_ts, end_ts, plot_l, plot_w);
    let last_x = ts_to_plot_x(points[n - 1].ts, start_ts, end_ts, plot_l, plot_w);
    if x < first_x - tolerance_px || x > last_x + tolerance_px {
        return None;
    }
    if n == 1 {
        return Some(0);
    }
    let span = (end_ts - start_ts).max(1) as f64;
    let ratio = ((x - plot_l) as f64 / plot_w as f64).clamp(0.0, 1.0);
    let target_ts = start_ts + (ratio * span).round() as i64;
    let pos = points.partition_point(|p| p.ts < target_ts);
    let best_idx = if pos == 0 {
        0
    } else if pos >= n {
        n - 1
    } else {
        let d_prev = (target_ts - points[pos - 1].ts).abs();
        let d_curr = (points[pos].ts - target_ts).abs();
        if d_prev <= d_curr { pos - 1 } else { pos }
    };
    Some(best_idx)
}

fn resolve_chart_time_axis(
    market: Market,
    chart: &IntradayChartData,
    include_us_extended: bool,
) -> ChartTimeAxis {
    let ref_ts = chart
        .points
        .last()
        .or_else(|| chart.points.first())
        .map_or_else(|| Utc::now().timestamp(), |p| p.ts);
    let offset = market_tz_offset(market, ref_ts);

    let (fallback_start, fallback_end) = match market {
        Market::Tw => (
            local_day_hm_ts(ref_ts, offset, 9, 0),
            local_day_hm_ts(ref_ts, offset, 13, 30),
        ),
        Market::Us if include_us_extended => (
            local_day_hm_ts(ref_ts, offset, 4, 0),
            local_day_hm_ts(ref_ts, offset, 20, 0),
        ),
        Market::Us => (
            local_day_hm_ts(ref_ts, offset, 9, 30),
            local_day_hm_ts(ref_ts, offset, 16, 0),
        ),
    };

    let points_overlap = |s: i64, e: i64| -> bool {
        if s <= 0 || e <= s {
            return false;
        }
        if chart.points.is_empty() {
            return true;
        }
        // 允許 30 分鐘邊界緩衝，並確保至少有實際資料點落在該交易日範圍內
        chart
            .points
            .iter()
            .any(|p| p.ts >= s - 1800 && p.ts <= e + 1800)
    };

    let (start_ts, end_ts, us_regular_bounds) = match (market, chart.trading_period) {
        (Market::Tw, Some(tp)) if points_overlap(tp.reg_start, tp.reg_end) => {
            (tp.reg_start, tp.reg_end, None)
        }
        (Market::Us, Some(tp))
            if !include_us_extended && points_overlap(tp.reg_start, tp.reg_end) =>
        {
            (tp.reg_start, tp.reg_end, None)
        }
        (Market::Us, Some(tp)) if include_us_extended => {
            let (s, e) = if points_overlap(tp.pre_start, tp.post_end) {
                (tp.pre_start, tp.post_end)
            } else {
                (fallback_start, fallback_end)
            };
            let reg_s = if tp.reg_start > s && tp.reg_start < e {
                tp.reg_start
            } else {
                local_day_hm_ts(ref_ts, offset, 9, 30)
            };
            let reg_e = if tp.reg_end > reg_s && tp.reg_end < e {
                tp.reg_end
            } else {
                local_day_hm_ts(ref_ts, offset, 16, 0)
            };
            let bounds = (reg_s > s && reg_e < e && reg_e > reg_s).then_some((reg_s, reg_e));
            (s, e, bounds)
        }
        (Market::Us, None) if include_us_extended => {
            let reg_s = local_day_hm_ts(ref_ts, offset, 9, 30);
            let reg_e = local_day_hm_ts(ref_ts, offset, 16, 0);
            let bounds = (reg_s > fallback_start && reg_e < fallback_end && reg_e > reg_s)
                .then_some((reg_s, reg_e));
            (fallback_start, fallback_end, bounds)
        }
        _ => (fallback_start, fallback_end, None),
    };

    let span_mins = (end_ts - start_ts) / 60;
    let tick_timestamps: Vec<i64> = match market {
        Market::Tw => {
            if span_mins == 270 {
                // 09:00 / 10:30 / 12:00 / 13:30（等距 90 分鐘）
                vec![start_ts, start_ts + 90 * 60, start_ts + 180 * 60, end_ts]
            } else {
                let step = (end_ts - start_ts) / 3;
                vec![start_ts, start_ts + step, start_ts + step * 2, end_ts]
            }
        }
        Market::Us if include_us_extended => {
            if let Some((reg_s, reg_e)) = us_regular_bounds {
                let mid_1300 = local_day_hm_ts(ref_ts, offset, 13, 0);
                if mid_1300 > reg_s + 60 * 60 && mid_1300 < reg_e - 60 * 60 {
                    vec![start_ts, reg_s, mid_1300, reg_e, end_ts]
                } else {
                    vec![start_ts, reg_s, reg_e, end_ts]
                }
            } else {
                let step = (end_ts - start_ts) / 4;
                vec![
                    start_ts,
                    start_ts + step,
                    start_ts + step * 2,
                    start_ts + step * 3,
                    end_ts,
                ]
            }
        }
        Market::Us => {
            if span_mins == 390 {
                // 09:30 / 11:00 / 12:30 / 14:00 / 16:00
                vec![
                    start_ts,
                    start_ts + 90 * 60,
                    start_ts + 180 * 60,
                    start_ts + 270 * 60,
                    end_ts,
                ]
            } else if span_mins == 210 {
                // 美股半日市 09:30 / 10:30 / 11:30 / 13:00
                vec![start_ts, start_ts + 60 * 60, start_ts + 120 * 60, end_ts]
            } else {
                let step = (end_ts - start_ts) / 3;
                vec![start_ts, start_ts + step, start_ts + step * 2, end_ts]
            }
        }
    };

    let ticks = tick_timestamps
        .into_iter()
        .map(|ts| (ts, format_ts_hm_for_market(market, ts)))
        .collect();

    ChartTimeAxis {
        start_ts,
        end_ts,
        ticks,
        us_regular_bounds,
    }
}

fn chart_timezone_label_for(market: Market, last_ts: Option<i64>) -> &'static str {
    match market {
        Market::Tw => "GMT+8",
        Market::Us => {
            let utc = last_ts
                .and_then(|ts| DateTime::from_timestamp(ts, 0))
                .unwrap_or_else(Utc::now);
            let hours = us_eastern_offset(utc).local_minus_utc() / 3600;
            if hours == -4 { "GMT-4" } else { "GMT-5" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetDC, ReleaseDC};

    #[test]
    fn chart_timezone_label_matches_market_and_us_dst() {
        // 2026-12-09 (冬令 EST = GMT-5)
        let winter_ts = DateTime::parse_from_rfc3339("2026-12-09T15:00:00Z")
            .unwrap()
            .timestamp();
        // 2026-07-15 (夏令 EDT = GMT-4)
        let summer_ts = DateTime::parse_from_rfc3339("2026-07-15T15:00:00Z")
            .unwrap()
            .timestamp();

        assert_eq!(
            chart_timezone_label_for(Market::Tw, Some(winter_ts)),
            "GMT+8"
        );
        assert_eq!(
            chart_timezone_label_for(Market::Tw, Some(summer_ts)),
            "GMT+8"
        );
        assert_eq!(
            chart_timezone_label_for(Market::Us, Some(winter_ts)),
            "GMT-5"
        );
        assert_eq!(
            chart_timezone_label_for(Market::Us, Some(summer_ts)),
            "GMT-4"
        );
    }

    #[test]
    fn timezone_label_fits_axis_without_overlapping_time_ticks_all_dpi() {
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen_dc);
            for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
                let sc = |px: i32| ((px as f64 * dpi as f64) / 96.0).round() as i32;
                let fonts = DetailFonts::new(dpi, Lang::ZhTw);
                let chart_w = sc(560);
                for tz in ["GMT+8", "GMT-5", "GMT-4"] {
                    let w_tz = measure_text_width_gdi(dc, tz, fonts.small_bold);
                    let max_axis_cap = (chart_w / 3).max(sc(64));
                    let axis_w = (w_tz + sc(12)).clamp(sc(52), max_axis_cap);
                    let plot_r = chart_w - axis_w - sc(8);
                    let tz_left = plot_r + sc(6);
                    let tz_right = plot_r + axis_w;
                    assert!(
                        tz_left > plot_r,
                        "dpi={dpi} tz={tz}: timezone rect must stay strictly right of last time tick"
                    );
                    assert!(
                        tz_right - tz_left >= w_tz,
                        "dpi={dpi} tz={tz}: tz_w={} < measured={}",
                        tz_right - tz_left,
                        w_tz
                    );
                }
            }
            DeleteDC(dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }

    fn dummy_chart(
        market: Market,
        points: Vec<crate::quote::IntradayPoint>,
        trading_period: Option<crate::market_hours::TradingPeriod>,
    ) -> IntradayChartData {
        IntradayChartData {
            symbol: "TEST".to_string(),
            display_name: "TEST".to_string(),
            market,
            price: points.last().map_or(100.0, |p| p.price),
            prev_close: 100.0,
            change: 0.0,
            change_percent: 0.0,
            open: Some(100.0),
            high: Some(101.0),
            low: Some(99.0),
            volume: Some(1000),
            trading_period,
            points,
            updated_at: "10:00:00".to_string(),
            source: "Test",
        }
    }

    #[test]
    fn tw_intraday_axis_full_session_and_stale_period_fallback() {
        // 2026-06-15 09:00 ~ 09:45 GMT+8 (45 分鐘 = 全場 270 分鐘的 1/6)
        let t_0900 = DateTime::parse_from_rfc3339("2026-06-15T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let t_0945 = DateTime::parse_from_rfc3339("2026-06-15T09:45:00+08:00")
            .unwrap()
            .timestamp();
        let t_1330 = DateTime::parse_from_rfc3339("2026-06-15T13:30:00+08:00")
            .unwrap()
            .timestamp();
        let pts = vec![
            crate::quote::IntradayPoint {
                ts: t_0900,
                price: 100.0,
                volume: 100,
            },
            crate::quote::IntradayPoint {
                ts: t_0945,
                price: 102.0,
                volume: 200,
            },
        ];
        let tp = crate::market_hours::TradingPeriod {
            reg_start: t_0900,
            reg_end: t_1330,
            ..Default::default()
        };
        let chart = dummy_chart(Market::Tw, pts.clone(), Some(tp));
        let axis = resolve_chart_time_axis(Market::Tw, &chart, false);
        assert_eq!(axis.start_ts, t_0900);
        assert_eq!(axis.end_ts, t_1330);
        assert!(axis.us_regular_bounds.is_none());
        let labels: Vec<&str> = axis.ticks.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(labels, vec!["09:00", "10:30", "12:00", "13:30"]);

        // 09:45 應位於 plot_l + 600 / 6 = 100（向右增長，不應被拉滿到 600）
        let x_0945 = ts_to_plot_x(t_0945, axis.start_ts, axis.end_ts, 0, 600);
        assert_eq!(x_0945, 100);

        // 若 trading_period 已切到隔天，應自動退回 points 所屬交易日的 09:00 ~ 13:30
        let next_day_tp = crate::market_hours::TradingPeriod {
            reg_start: t_0900 + 86_400,
            reg_end: t_1330 + 86_400,
            ..Default::default()
        };
        let chart_stale = dummy_chart(Market::Tw, pts, Some(next_day_tp));
        let axis_stale = resolve_chart_time_axis(Market::Tw, &chart_stale, false);
        assert_eq!(axis_stale.start_ts, t_0900);
        assert_eq!(axis_stale.end_ts, t_1330);
    }

    #[test]
    fn us_intraday_axis_regular_halfday_and_extended() {
        // 2026-07-15 (EDT = GMT-4)
        let t_0400 = DateTime::parse_from_rfc3339("2026-07-15T04:00:00-04:00")
            .unwrap()
            .timestamp();
        let t_0930 = DateTime::parse_from_rfc3339("2026-07-15T09:30:00-04:00")
            .unwrap()
            .timestamp();
        let t_1100 = DateTime::parse_from_rfc3339("2026-07-15T11:00:00-04:00")
            .unwrap()
            .timestamp();
        let t_1300 = DateTime::parse_from_rfc3339("2026-07-15T13:00:00-04:00")
            .unwrap()
            .timestamp();
        let t_1600 = DateTime::parse_from_rfc3339("2026-07-15T16:00:00-04:00")
            .unwrap()
            .timestamp();
        let t_2000 = DateTime::parse_from_rfc3339("2026-07-15T20:00:00-04:00")
            .unwrap()
            .timestamp();

        let tp = crate::market_hours::TradingPeriod {
            pre_start: t_0400,
            pre_end: t_0930,
            reg_start: t_0930,
            reg_end: t_1600,
            post_start: t_1600,
            post_end: t_2000,
        };
        let pts = vec![
            crate::quote::IntradayPoint {
                ts: t_0930,
                price: 138.0,
                volume: 100,
            },
            crate::quote::IntradayPoint {
                ts: t_1100,
                price: 141.0,
                volume: 200,
            },
        ];
        let chart = dummy_chart(Market::Us, pts.clone(), Some(tp));

        // 1) 未開啟盤前盤後 -> 09:30 ~ 16:00
        let axis_reg = resolve_chart_time_axis(Market::Us, &chart, false);
        assert_eq!(axis_reg.start_ts, t_0930);
        assert_eq!(axis_reg.end_ts, t_1600);
        assert!(axis_reg.us_regular_bounds.is_none());
        let reg_lbls: Vec<&str> = axis_reg.ticks.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(reg_lbls, vec!["09:30", "11:00", "12:30", "14:00", "16:00"]);

        // 2) 開啟盤前盤後 -> 04:00 ~ 20:00 + 正規盤分界 09:30/16:00
        let axis_ext = resolve_chart_time_axis(Market::Us, &chart, true);
        assert_eq!(axis_ext.start_ts, t_0400);
        assert_eq!(axis_ext.end_ts, t_2000);
        assert_eq!(axis_ext.us_regular_bounds, Some((t_0930, t_1600)));
        let ext_lbls: Vec<&str> = axis_ext.ticks.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(ext_lbls, vec!["04:00", "09:30", "13:00", "16:00", "20:00"]);

        // 3) 美股半日市（09:30 ~ 13:00）
        let half_tp = crate::market_hours::TradingPeriod {
            reg_start: t_0930,
            reg_end: t_1300,
            ..Default::default()
        };
        let chart_half = dummy_chart(Market::Us, pts, Some(half_tp));
        let axis_half = resolve_chart_time_axis(Market::Us, &chart_half, false);
        let half_lbls: Vec<&str> = axis_half.ticks.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(half_lbls, vec!["09:30", "10:30", "11:30", "13:00"]);
    }

    #[test]
    fn hover_mapping_ignores_empty_future_region() {
        let start = 1_000_000i64;
        let end = start + 270 * 60;
        let pts = vec![
            crate::quote::IntradayPoint {
                ts: start,
                price: 100.0,
                volume: 10,
            },
            crate::quote::IntradayPoint {
                ts: start + 30 * 60,
                price: 101.0,
                volume: 10,
            },
            crate::quote::IntradayPoint {
                ts: start + 60 * 60,
                price: 102.0,
                volume: 10,
            },
        ];
        // plot_w = 540 -> 每 30 分鐘 = 60px，最後一點位於 x = 120
        assert_eq!(
            map_x_to_point_index(0, 0, 540, &pts, start, end, 12),
            Some(0)
        );
        assert_eq!(
            map_x_to_point_index(60, 0, 540, &pts, start, end, 12),
            Some(1)
        );
        assert_eq!(
            map_x_to_point_index(120, 0, 540, &pts, start, end, 12),
            Some(2)
        );
        // 容許距離內（120 + 10 = 130）仍可查最後一點
        assert_eq!(
            map_x_to_point_index(130, 0, 540, &pts, start, end, 12),
            Some(2)
        );
        // 未來空白區（x = 300）不應顯示十字準線
        assert_eq!(
            map_x_to_point_index(300, 0, 540, &pts, start, end, 12),
            None
        );
    }

    #[test]
    fn us_extended_session_labels_fit_across_dpi_and_langs() {
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen_dc);
            let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
            for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
                let sc = |px: i32| ((px as f64 * dpi as f64) / 96.0).round() as i32;
                // 對應最小視窗寬度 560 下的繪圖區寬度（約 460）
                let plot_w = sc(460);
                let reg_span_w = (plot_w as f64 * (390.0 / 960.0)).round() as i32;
                let post_span_w = (plot_w as f64 * (240.0 / 960.0)).round() as i32;
                for &lang in &langs {
                    let fonts = DetailFonts::new(dpi, lang);
                    let open_w = measure_text_width_gdi(dc, lang.chart_regular_open(), fonts.badge);
                    let close_w =
                        measure_text_width_gdi(dc, lang.chart_regular_close(), fonts.badge);
                    assert!(
                        open_w + sc(8) <= reg_span_w,
                        "dpi={dpi} lang={lang:?}: regular open label ({open_w}) overflows regular span ({reg_span_w})"
                    );
                    assert!(
                        close_w + sc(8) <= post_span_w,
                        "dpi={dpi} lang={lang:?}: regular close label ({close_w}) overflows post span ({post_span_w})"
                    );
                }
            }
            DeleteDC(dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }

    #[test]
    fn closed_trading_day_tag_formats_market_date_and_langs() {
        // 台股 2026-12-14 09:00 UTC+8 = 2026-12-14T01:00:00Z
        let tw_ts = DateTime::parse_from_rfc3339("2026-12-14T01:00:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(
            format_trading_day_tag(Lang::ZhTw, Market::Tw, tw_ts).as_deref(),
            Some("（12/14）")
        );
        assert_eq!(
            format_trading_day_tag(Lang::ZhCn, Market::Tw, tw_ts).as_deref(),
            Some("（12/14）")
        );
        assert_eq!(
            format_trading_day_tag(Lang::Ja, Market::Tw, tw_ts).as_deref(),
            Some("（12/14）")
        );
        assert_eq!(
            format_trading_day_tag(Lang::En, Market::Tw, tw_ts).as_deref(),
            Some("(12/14)")
        );

        // 美股冬令 2026-12-11 16:00 EST = 2026-12-11T21:00:00Z
        // 若以 UTC+8 看是 12/12 05:00，但以美東時間應為 12/11
        let us_ts = DateTime::parse_from_rfc3339("2026-12-11T21:00:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(
            format_trading_day_tag(Lang::ZhTw, Market::Us, us_ts).as_deref(),
            Some("（12/11）")
        );
        assert_eq!(
            format_trading_day_tag(Lang::En, Market::Us, us_ts).as_deref(),
            Some("(12/11)")
        );

        // 無效時間戳應回傳 None
        assert_eq!(format_trading_day_tag(Lang::ZhTw, Market::Tw, 0), None);
        assert_eq!(format_trading_day_tag(Lang::ZhTw, Market::Tw, -1), None);
    }

    #[test]
    fn closed_trading_day_tag_prefers_last_point_over_next_trading_period() {
        // 美股前一交易日 2026-12-11 16:00 EST (21:00Z)，但開盤前 trading_period 已推進至 2026-12-14
        let prev_pt = DateTime::parse_from_rfc3339("2026-12-11T16:00:00-05:00")
            .unwrap()
            .timestamp();
        let next_reg_start = DateTime::parse_from_rfc3339("2026-12-14T09:30:00-05:00")
            .unwrap()
            .timestamp();
        let next_reg_end = DateTime::parse_from_rfc3339("2026-12-14T16:00:00-05:00")
            .unwrap()
            .timestamp();
        let us_tp = TradingPeriod {
            reg_start: next_reg_start,
            reg_end: next_reg_end,
            ..Default::default()
        };
        let us_chart = dummy_chart(
            Market::Us,
            vec![crate::quote::IntradayPoint {
                ts: prev_pt,
                price: 150.0,
                volume: 500,
            }],
            Some(us_tp),
        );
        assert_eq!(
            resolve_closed_trading_day_tag(Lang::ZhTw, Market::Us, Some(&us_chart), None)
                .as_deref(),
            Some("（12/11）")
        );
        assert_eq!(
            resolve_closed_trading_day_tag(Lang::En, Market::Us, Some(&us_chart), None).as_deref(),
            Some("(12/11)")
        );

        // 台股亦同：points 屬於 12/11，而 trading_period 已推進至 12/14
        let tw_prev_pt = DateTime::parse_from_rfc3339("2026-12-11T13:30:00+08:00")
            .unwrap()
            .timestamp();
        let tw_next_start = DateTime::parse_from_rfc3339("2026-12-14T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let tw_chart = dummy_chart(
            Market::Tw,
            vec![crate::quote::IntradayPoint {
                ts: tw_prev_pt,
                price: 1000.0,
                volume: 100,
            }],
            Some(TradingPeriod {
                reg_start: tw_next_start,
                reg_end: tw_next_start + 270 * 60,
                ..Default::default()
            }),
        );
        assert_eq!(
            resolve_closed_trading_day_tag(Lang::ZhTw, Market::Tw, Some(&tw_chart), None)
                .as_deref(),
            Some("（12/11）")
        );

        // 若 points 為空，才退回 trading_period.reg_start
        let tw_empty = dummy_chart(
            Market::Tw,
            Vec::new(),
            Some(TradingPeriod {
                reg_start: tw_next_start,
                reg_end: tw_next_start + 270 * 60,
                ..Default::default()
            }),
        );
        assert_eq!(
            resolve_closed_trading_day_tag(Lang::ZhTw, Market::Tw, Some(&tw_empty), None)
                .as_deref(),
            Some("（12/14）")
        );
    }

    #[test]
    fn stale_trading_period_does_not_lock_market_closed_during_open_hours() {
        // 台股週五 2026-12-11 交易時段，於週一 2026-12-14 10:00+08:00 盤中時已過期
        let tw_fri_start = DateTime::parse_from_rfc3339("2026-12-11T09:00:00+08:00")
            .unwrap()
            .timestamp();
        let tw_fri_end = DateTime::parse_from_rfc3339("2026-12-11T13:30:00+08:00")
            .unwrap()
            .timestamp();
        let tw_stale_tp = TradingPeriod {
            reg_start: tw_fri_start,
            reg_end: tw_fri_end,
            ..Default::default()
        };
        let tw_now_open = DateTime::parse_from_rfc3339("2026-12-14T10:00:00+08:00")
            .unwrap()
            .with_timezone(&Utc);
        assert!(tw_stale_tp.is_stale(tw_now_open.timestamp()));
        assert!(!tw_stale_tp.is_tw_open(tw_now_open.timestamp()));
        let tw_chart = dummy_chart(Market::Tw, Vec::new(), Some(tw_stale_tp));
        assert!(resolve_market_open_at(
            Market::Tw,
            Some(&tw_chart),
            None,
            false,
            tw_now_open
        ));

        // 美股週五 2026-12-11 交易時段，於週一 2026-12-14 10:30 EST 盤中時已過期
        let us_fri_start = DateTime::parse_from_rfc3339("2026-12-11T09:30:00-05:00")
            .unwrap()
            .timestamp();
        let us_fri_end = DateTime::parse_from_rfc3339("2026-12-11T16:00:00-05:00")
            .unwrap()
            .timestamp();
        let us_stale_tp = TradingPeriod {
            reg_start: us_fri_start,
            reg_end: us_fri_end,
            ..Default::default()
        };
        let us_now_open = DateTime::parse_from_rfc3339("2026-12-14T10:30:00-05:00")
            .unwrap()
            .with_timezone(&Utc);
        assert!(us_stale_tp.is_stale(us_now_open.timestamp()));
        assert!(!us_stale_tp.is_us_open(us_now_open.timestamp(), false));
        let us_chart = dummy_chart(Market::Us, Vec::new(), Some(us_stale_tp));
        assert!(resolve_market_open_at(
            Market::Us,
            Some(&us_chart),
            None,
            false,
            us_now_open
        ));
    }

    #[test]
    fn format_pct_value_guards_non_finite_and_tiny_negatives() {
        assert_eq!(format_pct_value(f64::NAN, true), "--");
        assert_eq!(format_pct_value(f64::INFINITY, false), "--");
        assert_eq!(format_pct_value(f64::NEG_INFINITY, true), "--");
        assert_eq!(format_pct_value(-0.001, false), "0.00%");
        assert_eq!(format_pct_value(-0.0049, false), "0.00%");
        assert_eq!(format_pct_value(-0.001, true), "+0.00%");
        assert_eq!(format_pct_value(0.0, true), "+0.00%");
        assert_eq!(format_pct_value(1.234, false), "1.23%");
        assert_eq!(format_pct_value(1.234, true), "+1.23%");
        assert_eq!(format_pct_value(-1.234, true), "-1.23%");
    }

    #[test]
    fn chart_price_bounds_clamps_non_negative_and_handles_invalid_inputs() {
        let pts = vec![
            crate::quote::IntradayPoint {
                ts: 100,
                price: 0.01,
                volume: 10,
            },
            crate::quote::IntradayPoint {
                ts: 200,
                price: f64::NAN,
                volume: 10,
            },
            crate::quote::IntradayPoint {
                ts: 300,
                price: 0.50,
                volume: 10,
            },
        ];
        let chart = dummy_chart(Market::Us, pts, None);
        let (lo, hi, has_pc) = chart_price_bounds(&chart, 0.02);
        assert!(has_pc);
        assert!(lo >= 0.0, "expected non-negative lower bound, got {lo}");
        assert!(hi > 0.50);

        let (lo_bad_pc, _, has_bad_pc) = chart_price_bounds(&chart, f64::NAN);
        assert!(!has_bad_pc);
        assert!(lo_bad_pc >= 0.0);
    }

    #[test]
    fn short_window_vertical_layout_prevents_card_footer_overlap_and_negative_plot_all_dpi() {
        for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            for &logical_h in &[360i32, 380, 400, 460, 580] {
                let h = sc(logical_h);
                let l = compute_detail_vertical_layout(h, dpi);
                let cards_h = l.cards_bot - l.cards_top;
                assert!(
                    cards_h >= l.min_cards_h,
                    "dpi={dpi} logical_h={logical_h}: cards_h ({cards_h}) < min_cards_h ({})",
                    l.min_cards_h
                );
                let start_y = l.cards_top + sc(34) + sc(10);
                let row_h = ((l.cards_bot - sc(8) - start_y) / 3).max(sc(22));
                let third_row_bot = start_y + row_h * 3;
                assert!(
                    third_row_bot <= l.cards_bot - sc(8),
                    "dpi={dpi} logical_h={logical_h}: third_row_bot ({third_row_bot}) overflows card bottom ({})",
                    l.cards_bot - sc(8)
                );
                assert!(
                    l.cards_bot < l.foot_top,
                    "dpi={dpi} logical_h={logical_h}: cards_bot ({}) overlaps foot_top ({})",
                    l.cards_bot,
                    l.foot_top
                );
                assert!(
                    l.chart_bottom < l.cards_top,
                    "dpi={dpi} logical_h={logical_h}: chart_bottom ({}) >= cards_top ({})",
                    l.chart_bottom,
                    l.cards_top
                );
                assert!(l.total_plot_h > 0, "total_plot_h must stay positive");
                assert!(l.line_b > l.plot_t, "line_b must be below plot_t");
                assert!(l.vol_b > l.vol_t, "vol_b must be below vol_t");
                assert!(l.vol_t > l.line_b, "vol_t must be below line_b");
            }
            // 極端矮視窗保護：不產生負高度或反轉座標
            let tiny = compute_detail_vertical_layout(sc(200), dpi);
            assert!(tiny.total_plot_h > 0);
            assert!(tiny.line_b > tiny.plot_t);
            assert!(tiny.vol_b >= tiny.vol_t);
        }
    }

    #[test]
    fn narrow_kv_cell_protects_value_width_and_records_ellipsis_tooltip() {
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen_dc);
            for &dpi in &[96u32, 144, 192, 240] {
                let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
                let fonts = DetailFonts::new(dpi, Lang::En);
                let cell_w = sc(112);
                let lbl_gap = sc(6);

                // 模擬英文窄寬度：長標籤 "Unrealized P&L" + 金額 "+12,345.67"
                let lbl = Lang::En.lbl_unrealized_pnl();
                let val = "+12,345.67".to_string();
                let raw_lbl_w = measure_text_width_gdi(dc, lbl, fonts.small) + lbl_gap;
                let v_std_w = measure_text_width_gdi(dc, &val, fonts.body_bold);
                let v_min_w = measure_text_width_gdi(dc, &val, fonts.badge);
                let (actual_lbl_w, lbl_draw_w, val_avail_w) =
                    allocate_kv_cell_widths(cell_w, raw_lbl_w, v_std_w, v_min_w, sc(38), lbl_gap);
                assert!(
                    val_avail_w >= ((cell_w * 55) / 100).min(v_std_w),
                    "dpi={dpi}: val_avail_w={val_avail_w} compressed below protected floor (cell_w={cell_w}, v_std_w={v_std_w})"
                );
                assert!(
                    val_avail_w >= v_min_w.min(cell_w - sc(38).min((cell_w * 45) / 100)),
                    "dpi={dpi}: val_avail_w={val_avail_w} < v_min_w={v_min_w}"
                );
                assert!(actual_lbl_w >= lbl_draw_w);

                // 透過 draw_kv_rows 實際繪製窄卡片，確認標籤縮略時仍會記錄完整 tooltip
                let card = RECT {
                    left: 0,
                    top: 0,
                    right: sc(261),
                    bottom: sc(118),
                };
                let rows = [
                    (
                        KvCell::new(Lang::En.lbl_shares(), "1,000".to_string(), 0),
                        KvCell::new(Lang::En.lbl_avg_cost(), "123.45".to_string(), 0),
                    ),
                    (
                        KvCell::new(Lang::En.lbl_total_cost(), "123,450.00".to_string(), 0),
                        KvCell::new(Lang::En.lbl_market_value(), "135,795.67".to_string(), 0),
                    ),
                    (
                        KvCell::new(lbl, val.clone(), 0),
                        KvCell::new(Lang::En.lbl_return_pct(), "+10.00%".to_string(), 0),
                    ),
                ];
                let mut tooltips = Vec::new();
                draw_kv_rows(dc, &card, sc(44), &rows, &fonts, 0, &mut tooltips);
                assert!(
                    tooltips
                        .iter()
                        .any(|t| t.text.contains(lbl) && t.text.contains(&val)),
                    "dpi={dpi}: expected tooltip containing full label and value, got {:?}",
                    tooltips.iter().map(|t| &t.text).collect::<Vec<_>>()
                );
            }
            DeleteDC(dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }

    #[test]
    fn detail_labels_and_buttons_fit_across_dpi_and_langs() {
        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen_dc);
            let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
            let dpis = [96u32, 120, 144, 168, 192, 240, 288];
            for &dpi in &dpis {
                let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
                let min_win_w = sc(560);
                let pad = sc(14);
                let gap = sc(10);
                let half_w = (min_win_w - pad * 2 - gap) / 2;

                for &lang in &langs {
                    let fonts = DetailFonts::new(dpi, lang);

                    // 1. 頂部「網頁 ↗」按鈕與「Esc 關閉視窗」提示
                    let web_txt = lang.btn_web_link();
                    let web_w = pill_width_for_text(dc, web_txt, fonts.small_bold, sc(18), sc(58));
                    let web_meas = measure_text_width_gdi(dc, web_txt, fonts.small_bold);
                    assert!(
                        web_w >= web_meas + sc(8),
                        "dpi={dpi} lang={lang:?}: web_w={web_w} < measured={web_meas}"
                    );

                    let esc_txt = lang.esc_to_close();
                    let esc_w = pill_width_for_text(dc, esc_txt, fonts.small, sc(10), sc(120));
                    let esc_meas = measure_text_width_gdi(dc, esc_txt, fonts.small);
                    assert!(
                        esc_w - sc(2) >= esc_meas,
                        "dpi={dpi} lang={lang:?}: esc_inner={} < measured={esc_meas}",
                        esc_w - sc(2)
                    );
                    assert!(
                        min_win_w - pad * 2 - esc_w >= sc(120),
                        "dpi={dpi} lang={lang:?}: footer source left width too narrow (esc_w={esc_w})"
                    );

                    // 2. 市場狀態徽章（開市中 / 已休市 / 盤前/盤後）
                    for badge in [
                        lang.market_open_badge(),
                        lang.market_closed_badge(),
                        lang.market_extended_badge(),
                    ] {
                        let badge_w = pill_width_for_text(dc, badge, fonts.badge, sc(18), sc(68));
                        let badge_meas = measure_text_width_gdi(dc, badge, fonts.badge);
                        assert!(
                            badge_w >= badge_meas + sc(8),
                            "dpi={dpi} lang={lang:?} badge={badge}: badge_w={badge_w} < measured={badge_meas}"
                        );
                    }

                    // 3. 左卡標題（開市 / 收盤 + 日期標籤）
                    let mkt_title_avail = half_w - sc(28);
                    for title in [lang.detail_market_card(), lang.detail_market_card_closed()] {
                        let title_w = measure_text_width_gdi(dc, title, fonts.card_title);
                        assert!(
                            title_w <= mkt_title_avail,
                            "dpi={dpi} lang={lang:?} title={title}: title_w={title_w} > avail={mkt_title_avail}"
                        );
                    }

                    // 4. 右卡「編輯持股」按鈕與「持股與損益」標題不重疊、不溢出
                    let edit_txt = lang.btn_edit_position();
                    let edit_w =
                        pill_width_for_text(dc, edit_txt, fonts.small_bold, sc(18), sc(74));
                    let edit_meas = measure_text_width_gdi(dc, edit_txt, fonts.small_bold);
                    assert!(
                        edit_w >= edit_meas + sc(8),
                        "dpi={dpi} lang={lang:?}: edit_w={edit_w} < measured={edit_meas}"
                    );
                    let pos_title = lang.detail_position_card();
                    let pos_title_avail = half_w - sc(14) - sc(14) - sc(8) - edit_w;
                    let pos_title_w = measure_text_width_gdi(dc, pos_title, fonts.card_title);
                    assert!(
                        pos_title_w <= pos_title_avail,
                        "dpi={dpi} lang={lang:?}: pos_title={pos_title} ({pos_title_w}) > avail={pos_title_avail} (edit_w={edit_w})"
                    );
                }
            }
            DeleteDC(dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }
}
