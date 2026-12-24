//! 背景報價輪詢執行緒
//! 負責依照使用者設定的刷新頻率、雙市場開盤時段感知與視窗最小化狀態，
//! 在背景批次抓取台股與美股報價，並在有新資料時透過 Win32 `PostMessageW` 喚醒主視窗重繪。

use crate::config::{AppConfig, FxPair, Market, MarketFilter, StockItem};
use crate::i18n::QuoteError;
use crate::market_hours::{
    TradingPeriod, UsPhase, current_market_status, is_fx_market_open,
    resolve_tw_open_with_freshness, resolve_us_phase_with_freshness,
};
use crate::quote::{
    FxQuoteData, QuoteData, build_agent, fetch_fx_quotes_with_cancel, fetch_market_trading_period,
    fetch_tw_batch_with_cancel, fetch_us_quotes_with_cancel,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// 自訂 Win32 視窗訊息：背景執行緒有新報價或狀態更新時通知主視窗重繪
pub const WM_APP_WORKER_EVENT: u32 = WM_APP + 1;

pub enum WorkerCommand {
    UpdateConfig(AppConfig),
    ForceRefresh,
    SetMinimized(bool),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerStatus {
    Initializing,
    Updating,
    Updated,
    IdleClosed,
}

pub enum WorkerEvent {
    QuotesUpdated(HashMap<String, QuoteData>),
    FxUpdated(HashMap<String, FxQuoteData>),
    MarketPeriods {
        tw: Option<TradingPeriod>,
        us: Option<TradingPeriod>,
    },
    Status(WorkerStatus),
    Error(QuoteError),
}

/// 判斷距上次時間點是否已達到指定間隔；`None` 代表尚未執行過或已要求立即刷新（完全避免 Windows 開機未滿 1 小時 `Instant` 減法溢位）
fn is_elapsed(last: Option<Instant>, required: Duration) -> bool {
    last.is_none_or(|t| t.elapsed() >= required)
}

/// 取得指定市場的股票代碼集合（不因排序、股數、成本或名稱補齊而觸發重抓）
fn market_key_set(list: &[StockItem], market: Market) -> HashSet<String> {
    list.iter()
        .filter(|s| s.market == market)
        .map(|s| s.key())
        .collect()
}

/// 取得外匯貨幣對代碼集合（不因拖曳排序而觸發重抓）
fn fx_key_set(list: &[FxPair]) -> HashSet<String> {
    list.iter().map(|p| p.key()).collect()
}

/// 計算距離下次排程仍需等待的時間
fn remaining_wait(last: Option<Instant>, required: Duration) -> Duration {
    match last {
        None => Duration::from_millis(200),
        Some(t) => required
            .checked_sub(t.elapsed())
            .unwrap_or(Duration::from_millis(200)),
    }
}

/// 最大退避後的輪詢間隔上限（秒），確保網路恢復後最慢兩分鐘內就會重試
const MAX_BACKOFF_SECS: u64 = 120;

/// 依連續失敗次數計算實際輪詢間隔：base × 2^n（n 最多 3），且不超過 `MAX_BACKOFF_SECS`
/// （基礎間隔本身若已更長則維持基礎間隔）。
fn effective_interval(base_secs: u64, consecutive_errors: u32) -> Duration {
    let backoff = 1u64 << consecutive_errors.min(3);
    let secs = base_secs
        .saturating_mul(backoff)
        .min(MAX_BACKOFF_SECS.max(base_secs));
    Duration::from_secs(secs)
}

struct WorkerState {
    config: AppConfig,
    minimized: bool,
    tw_initial_done: bool,
    us_initial_done: bool,
    fx_initial_done: bool,
    tw_consecutive_errors: u32,
    us_consecutive_errors: u32,
    fx_consecutive_errors: u32,
    last_tw_fetch: Option<Instant>,
    last_us_fetch: Option<Instant>,
    last_fx_fetch: Option<Instant>,
    tw_period: Option<TradingPeriod>,
    us_period: Option<TradingPeriod>,
    last_tw_probe: Option<Instant>,
    last_us_probe: Option<Instant>,
    last_tw_probe_utc: Option<i64>,
    last_us_probe_utc: Option<i64>,
    config_gen: u64,
    last_emitted_status: Option<WorkerStatus>,
}

impl WorkerState {
    fn new(initial_config: AppConfig) -> Self {
        Self {
            config: initial_config,
            minimized: false,
            tw_initial_done: false,
            us_initial_done: false,
            fx_initial_done: false,
            tw_consecutive_errors: 0,
            us_consecutive_errors: 0,
            fx_consecutive_errors: 0,
            last_tw_fetch: None,
            last_us_fetch: None,
            last_fx_fetch: None,
            tw_period: None,
            us_period: None,
            last_tw_probe: None,
            last_us_probe: None,
            last_tw_probe_utc: None,
            last_us_probe_utc: None,
            config_gen: 0,
            last_emitted_status: None,
        }
    }

    fn apply_command(&mut self, cmd: WorkerCommand) -> bool {
        match cmd {
            WorkerCommand::UpdateConfig(new_cfg) => {
                let tw_changed = market_key_set(&new_cfg.watchlist, Market::Tw)
                    != market_key_set(&self.config.watchlist, Market::Tw);
                let us_changed = market_key_set(&new_cfg.watchlist, Market::Us)
                    != market_key_set(&self.config.watchlist, Market::Us);
                let fx_changed =
                    fx_key_set(&new_cfg.fx_watchlist) != fx_key_set(&self.config.fx_watchlist);
                let tab_changed = new_cfg.market_filter != self.config.market_filter;
                let schedule_changed = new_cfg.refresh_mode != self.config.refresh_mode
                    || new_cfg.smart_market_hours != self.config.smart_market_hours
                    || new_cfg.include_us_extended != self.config.include_us_extended;
                self.config = new_cfg;

                if tw_changed {
                    self.tw_initial_done = false;
                    self.tw_consecutive_errors = 0;
                }
                if us_changed {
                    self.us_initial_done = false;
                    self.us_consecutive_errors = 0;
                }
                if fx_changed {
                    self.fx_initial_done = false;
                    self.fx_consecutive_errors = 0;
                }
                if tab_changed {
                    self.last_emitted_status = None;
                    // 切換分頁時，若目標分頁尚未抓過或距上次超過 10 秒，立即刷新該分頁
                    match self.config.market_filter {
                        MarketFilter::TwOnly
                            if !self.tw_initial_done
                                || is_elapsed(self.last_tw_fetch, Duration::from_secs(10)) =>
                        {
                            self.last_tw_fetch = None;
                            self.tw_consecutive_errors = 0;
                        }
                        MarketFilter::UsOnly
                            if !self.us_initial_done
                                || is_elapsed(self.last_us_fetch, Duration::from_secs(10)) =>
                        {
                            self.last_us_fetch = None;
                            self.us_consecutive_errors = 0;
                        }
                        MarketFilter::FxOnly
                            if !self.fx_initial_done
                                || is_elapsed(self.last_fx_fetch, Duration::from_secs(10)) =>
                        {
                            self.last_fx_fetch = None;
                            self.fx_consecutive_errors = 0;
                        }
                        _ => {}
                    }
                }
                if schedule_changed {
                    self.last_emitted_status = None;
                    // 刷新設定變更後立即輪詢目前分頁並重設退避（含 Manual 模式）
                    self.last_tw_fetch = None;
                    self.last_us_fetch = None;
                    self.last_fx_fetch = None;
                    self.tw_consecutive_errors = 0;
                    self.us_consecutive_errors = 0;
                    self.fx_consecutive_errors = 0;
                    match self.config.market_filter {
                        MarketFilter::TwOnly => self.tw_initial_done = false,
                        MarketFilter::UsOnly => self.us_initial_done = false,
                        MarketFilter::FxOnly => self.fx_initial_done = false,
                    }
                }
                if tw_changed || us_changed || fx_changed || tab_changed || schedule_changed {
                    self.config_gen = self.config_gen.wrapping_add(1);
                }
                true
            }
            WorkerCommand::ForceRefresh => {
                self.config_gen = self.config_gen.wrapping_add(1);
                self.last_emitted_status = None;
                match self.config.market_filter {
                    MarketFilter::TwOnly => {
                        self.tw_initial_done = false;
                        self.tw_consecutive_errors = 0;
                    }
                    MarketFilter::UsOnly => {
                        self.us_initial_done = false;
                        self.us_consecutive_errors = 0;
                    }
                    MarketFilter::FxOnly => {
                        self.fx_initial_done = false;
                        self.fx_consecutive_errors = 0;
                    }
                }
                true
            }
            WorkerCommand::SetMinimized(is_min) => {
                self.minimized = is_min;
                true
            }
            WorkerCommand::Shutdown => false,
        }
    }

    fn drain_pending(
        &mut self,
        cmd_rx: &Receiver<WorkerCommand>,
        shutdown_worker: &AtomicBool,
    ) -> bool {
        loop {
            match cmd_rx.try_recv() {
                Ok(cmd) => {
                    if !self.apply_command(cmd) {
                        shutdown_worker.store(true, Ordering::Release);
                        return false;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    shutdown_worker.store(true, Ordering::Release);
                    return false;
                }
            }
        }
    }

    fn should_poll(&self, init_done: bool, last_t: Option<Instant>, errs: u32) -> bool {
        if !init_done {
            true
        } else if self.minimized && self.config.pause_when_minimized {
            false
        } else if let Some(base_secs) = self.config.refresh_mode.interval_secs() {
            is_elapsed(last_t, effective_interval(base_secs, errs))
        } else {
            false
        }
    }

    fn emit_idle_closed(&mut self, evt_tx: &Sender<WorkerEvent>, wake_ui: &impl Fn()) {
        if self.last_emitted_status != Some(WorkerStatus::IdleClosed) {
            self.last_emitted_status = Some(WorkerStatus::IdleClosed);
            let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::IdleClosed));
            wake_ui();
        }
    }

    fn emit_updating(&mut self, evt_tx: &Sender<WorkerEvent>, wake_ui: &impl Fn()) {
        self.last_emitted_status = Some(WorkerStatus::Updating);
        let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updating));
        wake_ui();
    }

    fn emit_updated_if_changed(&mut self, evt_tx: &Sender<WorkerEvent>, wake_ui: &impl Fn()) {
        if self.last_emitted_status != Some(WorkerStatus::Updated) {
            self.last_emitted_status = Some(WorkerStatus::Updated);
            let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
            wake_ui();
        }
    }
}

/// 判斷休市探針重試間隔：若剛探測到休市時段則降頻為 15 分鐘，否則維持 60 秒
fn probe_interval_for(is_closed_period: bool, probe_utc: Option<i64>, now_ts: i64) -> Duration {
    if is_closed_period && probe_utc.is_some_and(|t| now_ts.saturating_sub(t) <= 1800) {
        Duration::from_secs(900)
    } else {
        Duration::from_secs(60)
    }
}

/// 由已抓取的美股報價中依確定性鍵順序提取交易時段（`^GSPC` 探針有效時優先保留）
fn pick_us_trading_period(
    current: Option<TradingPeriod>,
    current_probe_utc: Option<i64>,
    map: &HashMap<String, QuoteData>,
    now_ts: i64,
) -> Option<TradingPeriod> {
    if let Some(tp) = current
        && (!tp.is_stale(now_ts)
            || current_probe_utc.is_some_and(|t| now_ts.saturating_sub(t) <= 1800))
    {
        return Some(tp);
    }
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    for key in keys {
        if let Some(tp) = map.get(key).and_then(|q| q.trading_period) {
            return Some(tp);
        }
    }
    current
}

#[derive(Clone)]
pub struct WorkerCommandSender {
    inner: Sender<WorkerCommand>,
    shutdown: Arc<AtomicBool>,
}

impl WorkerCommandSender {
    pub fn send(&self, cmd: WorkerCommand) -> Result<(), Box<mpsc::SendError<WorkerCommand>>> {
        if matches!(cmd, WorkerCommand::Shutdown) {
            self.shutdown.store(true, Ordering::Release);
        }
        self.inner.send(cmd).map_err(Box::new)
    }
}

pub struct QuoteWorker {
    pub tx: WorkerCommandSender,
    pub rx: Receiver<WorkerEvent>,
    shutdown: Arc<AtomicBool>,
}

impl Drop for QuoteWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.tx.send(WorkerCommand::Shutdown);
    }
}

impl QuoteWorker {
    /// 啟動背景報價輪詢執行緒，`notify_hwnd` 為接收喚醒訊息的主視窗控制代碼
    pub fn spawn(initial_config: AppConfig, notify_hwnd: usize) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_wake = Arc::clone(&shutdown);
        let shutdown_worker = Arc::clone(&shutdown);

        let wake_ui = move || {
            if notify_hwnd != 0 && !shutdown_wake.load(Ordering::Acquire) {
                unsafe {
                    PostMessageW(notify_hwnd as HWND, WM_APP_WORKER_EVENT, 0, 0);
                }
            }
        };

        thread::spawn(move || {
            let agent = build_agent();
            let mut state = WorkerState::new(initial_config);

            loop {
                if shutdown_worker.load(Ordering::Acquire)
                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                {
                    break;
                }

                let status = current_market_status(state.config.include_us_extended);
                let interval_secs = state.config.refresh_mode.interval_secs();

                match state.config.market_filter {
                    MarketFilter::TwOnly => {
                        if state.should_poll(
                            state.tw_initial_done,
                            state.last_tw_fetch,
                            state.tw_consecutive_errors,
                        ) {
                            let fetch_gen = state.config_gen;
                            let now_utc = Utc::now();
                            let now_ts = now_utc.timestamp();
                            let mut periods_dirty = false;
                            let tw_probe_interval = probe_interval_for(
                                state.tw_period.is_some_and(|tp| !tp.is_tw_open(now_ts)),
                                state.last_tw_probe_utc,
                                now_ts,
                            );
                            if (!state.tw_initial_done || status.tw_open)
                                && !state
                                    .tw_period
                                    .is_some_and(|tp| !tp.is_stale(now_ts) && tp.is_tw_open(now_ts))
                                && is_elapsed(state.last_tw_probe, tw_probe_interval)
                            {
                                state.last_tw_probe = Some(Instant::now());
                                let probed = fetch_market_trading_period(&agent, "^TWII");
                                if shutdown_worker.load(Ordering::Acquire)
                                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                                {
                                    break;
                                }
                                if let Some(tp) = probed {
                                    state.last_tw_probe_utc = Some(Utc::now().timestamp());
                                    if state.tw_period != Some(tp) {
                                        state.tw_period = Some(tp);
                                        periods_dirty = true;
                                    }
                                }
                                if state.config.market_filter != MarketFilter::TwOnly
                                    || state.config_gen != fetch_gen
                                {
                                    if periods_dirty {
                                        let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                            tw: state.tw_period,
                                            us: state.us_period,
                                        });
                                    }
                                    continue;
                                }
                            }
                            let tw_open_now = resolve_tw_open_with_freshness(
                                state.tw_period,
                                state.last_tw_probe_utc,
                                now_utc,
                            );
                            let force_tw =
                                !state.tw_initial_done || !state.config.smart_market_hours;
                            let has_tw = state
                                .config
                                .watchlist
                                .iter()
                                .any(|s| s.market == Market::Tw);

                            if periods_dirty {
                                let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                    tw: state.tw_period,
                                    us: state.us_period,
                                });
                            }

                            if !has_tw {
                                state.emit_updated_if_changed(&evt_tx, &wake_ui);
                                state.tw_initial_done = true;
                                state.last_tw_fetch = Some(Instant::now());
                            } else if !force_tw && !tw_open_now {
                                state.emit_idle_closed(&evt_tx, &wake_ui);
                                state.tw_initial_done = true;
                                state.last_tw_fetch = Some(Instant::now());
                            } else {
                                state.emit_updating(&evt_tx, &wake_ui);
                                let tw_items: Vec<&StockItem> = state
                                    .config
                                    .watchlist
                                    .iter()
                                    .filter(|s| s.market == Market::Tw)
                                    .collect();
                                let res =
                                    fetch_tw_batch_with_cancel(&agent, &tw_items, &shutdown_worker);
                                if shutdown_worker.load(Ordering::Acquire)
                                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                                {
                                    break;
                                }
                                if state.config.market_filter != MarketFilter::TwOnly
                                    || state.config_gen != fetch_gen
                                {
                                    continue;
                                }
                                match res {
                                    Ok(map) => {
                                        state.tw_consecutive_errors = 0;
                                        if !map.is_empty() {
                                            let _ = evt_tx.send(WorkerEvent::QuotesUpdated(map));
                                        }
                                        state.last_emitted_status = Some(WorkerStatus::Updated);
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                    Err(e) => {
                                        state.tw_consecutive_errors =
                                            state.tw_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    }
                                }
                                wake_ui();
                                state.tw_initial_done = true;
                                state.last_tw_fetch = Some(Instant::now());
                            }
                        }
                    }
                    MarketFilter::UsOnly => {
                        if state.should_poll(
                            state.us_initial_done,
                            state.last_us_fetch,
                            state.us_consecutive_errors,
                        ) {
                            let fetch_gen = state.config_gen;
                            let now_utc = Utc::now();
                            let now_ts = now_utc.timestamp();
                            let mut periods_dirty = false;
                            let us_probe_interval = probe_interval_for(
                                state.us_period.is_some_and(|tp| {
                                    !tp.is_us_open(now_ts, state.config.include_us_extended)
                                }),
                                state.last_us_probe_utc,
                                now_ts,
                            );
                            if (!state.us_initial_done || status.us_open)
                                && !state.us_period.is_some_and(|tp| {
                                    !tp.is_stale(now_ts)
                                        && tp.is_us_open(now_ts, state.config.include_us_extended)
                                })
                                && is_elapsed(state.last_us_probe, us_probe_interval)
                            {
                                state.last_us_probe = Some(Instant::now());
                                let probed = fetch_market_trading_period(&agent, "^GSPC");
                                if shutdown_worker.load(Ordering::Acquire)
                                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                                {
                                    break;
                                }
                                if let Some(tp) = probed {
                                    state.last_us_probe_utc = Some(Utc::now().timestamp());
                                    if state.us_period != Some(tp) {
                                        state.us_period = Some(tp);
                                        periods_dirty = true;
                                    }
                                }
                                if state.config.market_filter != MarketFilter::UsOnly
                                    || state.config_gen != fetch_gen
                                {
                                    if periods_dirty {
                                        let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                            tw: state.tw_period,
                                            us: state.us_period,
                                        });
                                    }
                                    continue;
                                }
                            }
                            let us_open_now = resolve_us_phase_with_freshness(
                                state.us_period,
                                state.last_us_probe_utc,
                                now_utc,
                                state.config.include_us_extended,
                            ) != UsPhase::Closed;
                            let force_us =
                                !state.us_initial_done || !state.config.smart_market_hours;
                            let has_us = state
                                .config
                                .watchlist
                                .iter()
                                .any(|s| s.market == Market::Us);

                            if !has_us || (!force_us && !us_open_now) {
                                if periods_dirty {
                                    let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                        tw: state.tw_period,
                                        us: state.us_period,
                                    });
                                }
                                if !has_us {
                                    state.emit_updated_if_changed(&evt_tx, &wake_ui);
                                } else {
                                    state.emit_idle_closed(&evt_tx, &wake_ui);
                                }
                                state.us_initial_done = true;
                                state.last_us_fetch = Some(Instant::now());
                            } else {
                                state.emit_updating(&evt_tx, &wake_ui);
                                let us_items: Vec<&StockItem> = state
                                    .config
                                    .watchlist
                                    .iter()
                                    .filter(|s| s.market == Market::Us)
                                    .collect();
                                let (map, err) = fetch_us_quotes_with_cancel(
                                    &agent,
                                    &us_items,
                                    state.config.include_us_extended,
                                    &shutdown_worker,
                                );
                                if shutdown_worker.load(Ordering::Acquire)
                                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                                {
                                    break;
                                }
                                if state.config.market_filter != MarketFilter::UsOnly
                                    || state.config_gen != fetch_gen
                                {
                                    continue;
                                }
                                let picked = pick_us_trading_period(
                                    state.us_period,
                                    state.last_us_probe_utc,
                                    &map,
                                    Utc::now().timestamp(),
                                );
                                if picked != state.us_period {
                                    state.us_period = picked;
                                    state.last_us_probe_utc = Some(Utc::now().timestamp());
                                    periods_dirty = true;
                                }
                                if periods_dirty {
                                    let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                        tw: state.tw_period,
                                        us: state.us_period,
                                    });
                                }
                                if map.is_empty() {
                                    if let Some(e) = err {
                                        state.us_consecutive_errors =
                                            state.us_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    } else {
                                        state.us_consecutive_errors = 0;
                                        state.last_emitted_status = Some(WorkerStatus::Updated);
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                } else {
                                    state.us_consecutive_errors = 0;
                                    let _ = evt_tx.send(WorkerEvent::QuotesUpdated(map));
                                    state.last_emitted_status = Some(WorkerStatus::Updated);
                                    let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                }
                                wake_ui();
                                state.us_initial_done = true;
                                state.last_us_fetch = Some(Instant::now());
                            }
                        }
                    }
                    MarketFilter::FxOnly => {
                        if state.should_poll(
                            state.fx_initial_done,
                            state.last_fx_fetch,
                            state.fx_consecutive_errors,
                        ) {
                            let fetch_gen = state.config_gen;
                            let force_fx =
                                !state.fx_initial_done || !state.config.smart_market_hours;
                            if state.config.fx_watchlist.is_empty() {
                                state.emit_updated_if_changed(&evt_tx, &wake_ui);
                                state.fx_initial_done = true;
                                state.last_fx_fetch = Some(Instant::now());
                            } else if !force_fx && !is_fx_market_open() {
                                state.emit_idle_closed(&evt_tx, &wake_ui);
                                state.fx_initial_done = true;
                                state.last_fx_fetch = Some(Instant::now());
                            } else {
                                state.emit_updating(&evt_tx, &wake_ui);
                                let (fx_map, fx_err) = fetch_fx_quotes_with_cancel(
                                    &agent,
                                    &state.config.fx_watchlist,
                                    &shutdown_worker,
                                );
                                if shutdown_worker.load(Ordering::Acquire)
                                    || !state.drain_pending(&cmd_rx, &shutdown_worker)
                                {
                                    break;
                                }
                                if state.config.market_filter != MarketFilter::FxOnly
                                    || state.config_gen != fetch_gen
                                {
                                    continue;
                                }

                                if fx_map.is_empty() {
                                    if let Some(e) = fx_err {
                                        state.fx_consecutive_errors =
                                            state.fx_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    } else {
                                        state.fx_consecutive_errors = 0;
                                        state.last_emitted_status = Some(WorkerStatus::Updated);
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                } else {
                                    state.fx_consecutive_errors = 0;
                                    let _ = evt_tx.send(WorkerEvent::FxUpdated(fx_map));
                                    state.last_emitted_status = Some(WorkerStatus::Updated);
                                    let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                }
                                wake_ui();
                                state.fx_initial_done = true;
                                state.last_fx_fetch = Some(Instant::now());
                            }
                        }
                    }
                }

                let current_init_done = match state.config.market_filter {
                    MarketFilter::TwOnly => state.tw_initial_done,
                    MarketFilter::UsOnly => state.us_initial_done,
                    MarketFilter::FxOnly => state.fx_initial_done,
                };
                let should_block = (state.minimized && state.config.pause_when_minimized)
                    || (interval_secs.is_none() && current_init_done);

                let cmd_res = if should_block {
                    cmd_rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else if let Some(base_secs) = interval_secs {
                    let (last_t, errs) = match state.config.market_filter {
                        MarketFilter::TwOnly => (state.last_tw_fetch, state.tw_consecutive_errors),
                        MarketFilter::UsOnly => (state.last_us_fetch, state.us_consecutive_errors),
                        MarketFilter::FxOnly => (state.last_fx_fetch, state.fx_consecutive_errors),
                    };
                    let wait = remaining_wait(last_t, effective_interval(base_secs, errs));
                    cmd_rx.recv_timeout(wait)
                } else {
                    cmd_rx.recv_timeout(Duration::from_millis(50))
                };

                match cmd_res {
                    Ok(cmd) => {
                        if !state.apply_command(cmd)
                            || !state.drain_pending(&cmd_rx, &shutdown_worker)
                        {
                            shutdown_worker.store(true, Ordering::Release);
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        shutdown_worker.store(true, Ordering::Release);
                        break;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        });

        Self {
            tx: WorkerCommandSender {
                inner: cmd_tx,
                shutdown: Arc::clone(&shutdown),
            },
            rx: evt_rx,
            shutdown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_capped_and_monotonic() {
        assert_eq!(effective_interval(5, 0), Duration::from_secs(5));
        assert_eq!(effective_interval(5, 1), Duration::from_secs(10));
        assert_eq!(effective_interval(5, 3), Duration::from_secs(40));
        assert_eq!(effective_interval(5, 99), Duration::from_secs(40));
        // 60s 模式最慢 120 秒而非 480 秒
        assert_eq!(effective_interval(60, 1), Duration::from_secs(120));
        assert_eq!(effective_interval(60, 3), Duration::from_secs(120));
        assert_eq!(effective_interval(30, 3), Duration::from_secs(120));
    }

    #[test]
    fn elapsed_helpers_never_underflow_and_handle_none() {
        assert!(is_elapsed(None, Duration::from_secs(3600)));
        assert_eq!(
            remaining_wait(None, Duration::from_secs(30)),
            Duration::from_millis(200)
        );
        let now = Some(Instant::now());
        assert!(!is_elapsed(now, Duration::from_secs(3600)));
        assert!(remaining_wait(now, Duration::from_secs(30)) <= Duration::from_secs(30));
    }

    #[test]
    fn key_sets_ignore_order_position_and_name_changes() {
        let a = vec![
            StockItem {
                symbol: "2330".into(),
                name: "2330".into(),
                market: Market::Tw,
                shares: 0.0,
                avg_cost: 0.0,
            },
            StockItem {
                symbol: "0050".into(),
                name: "0050".into(),
                market: Market::Tw,
                shares: 0.0,
                avg_cost: 0.0,
            },
        ];
        // 重新排序、補上中文名與修改持股數，不應被視為市場標的異動
        let b = vec![
            StockItem {
                symbol: "0050".into(),
                name: "元大台灣50".into(),
                market: Market::Tw,
                shares: 1000.0,
                avg_cost: 180.0,
            },
            StockItem {
                symbol: "2330".into(),
                name: "台積電".into(),
                market: Market::Tw,
                shares: 500.0,
                avg_cost: 900.0,
            },
        ];
        assert_eq!(
            market_key_set(&a, Market::Tw),
            market_key_set(&b, Market::Tw)
        );

        let fx1 = vec![FxPair::new("USD", "TWD"), FxPair::new("JPY", "TWD")];
        let fx2 = vec![FxPair::new("JPY", "TWD"), FxPair::new("USD", "TWD")];
        assert_eq!(fx_key_set(&fx1), fx_key_set(&fx2));
    }

    #[test]
    fn manual_mode_schedule_change_resets_active_initial_done_and_config_gen() {
        let cfg = AppConfig {
            refresh_mode: crate::config::RefreshMode::Manual,
            market_filter: MarketFilter::UsOnly,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.us_initial_done = true;
        st.tw_initial_done = true;
        st.last_emitted_status = Some(WorkerStatus::IdleClosed);

        let mut next = cfg;
        next.include_us_extended = !next.include_us_extended;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(next)));
        assert!(!st.us_initial_done);
        assert!(st.tw_initial_done);
        assert_eq!(st.config_gen, 1);
        assert_eq!(st.last_emitted_status, None);
    }

    #[test]
    fn idle_closed_suppressed_until_reset_and_probe_interval_backs_off() {
        let mut st = WorkerState::new(AppConfig::default());
        let (evt_tx, evt_rx) = mpsc::channel();
        let wakes = std::sync::atomic::AtomicUsize::new(0);
        let wake = || {
            wakes.fetch_add(1, Ordering::Relaxed);
        };

        st.emit_idle_closed(&evt_tx, &wake);
        st.emit_idle_closed(&evt_tx, &wake);
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        assert_eq!(evt_rx.try_iter().count(), 1);

        st.apply_command(WorkerCommand::ForceRefresh);
        st.emit_idle_closed(&evt_tx, &wake);
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
        assert_eq!(evt_rx.try_iter().count(), 1);

        let now_ts = 1_700_000_000;
        assert_eq!(
            probe_interval_for(true, Some(now_ts - 60), now_ts),
            Duration::from_secs(900)
        );
        assert_eq!(
            probe_interval_for(false, Some(now_ts - 60), now_ts),
            Duration::from_secs(60)
        );
        assert_eq!(
            probe_interval_for(true, None, now_ts),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn pick_us_trading_period_is_deterministic_and_respects_authoritative_probe() {
        let now_ts = 1_700_000_000;
        let auth_tp = TradingPeriod {
            reg_start: now_ts - 100,
            reg_end: now_ts + 100,
            ..TradingPeriod::default()
        };
        let other_tp = TradingPeriod {
            reg_start: now_ts - 50,
            reg_end: now_ts + 200,
            ..TradingPeriod::default()
        };
        let mut map = HashMap::new();
        map.insert(
            "Us:MSFT".to_string(),
            QuoteData {
                symbol: "MSFT".into(),
                display_name: "MSFT".into(),
                market: Market::Us,
                price: 1.0,
                prev_close: 1.0,
                change: 0.0,
                change_percent: 0.0,
                open: None,
                high: None,
                low: None,
                volume: None,
                updated_at: String::new(),
                source: "Yahoo",
                trading_period: Some(other_tp),
                intraday_points: Vec::new(),
            },
        );
        // Authoritative fresh probe stays unchanged
        assert_eq!(
            pick_us_trading_period(Some(auth_tp), Some(now_ts), &map, now_ts),
            Some(auth_tp)
        );
        // Missing probe picks deterministically by sorted key
        map.insert(
            "Us:AAPL".to_string(),
            QuoteData {
                symbol: "AAPL".into(),
                display_name: "AAPL".into(),
                market: Market::Us,
                price: 1.0,
                prev_close: 1.0,
                change: 0.0,
                change_percent: 0.0,
                open: None,
                high: None,
                low: None,
                volume: None,
                updated_at: String::new(),
                source: "Yahoo",
                trading_period: Some(auth_tp),
                intraday_points: Vec::new(),
            },
        );
        assert_eq!(
            pick_us_trading_period(None, None, &map, now_ts),
            Some(auth_tp)
        );
    }

    #[test]
    fn worker_spawn_empty_watchlist_updates_and_shuts_down_cleanly() {
        let mut cfg = AppConfig::default();
        cfg.watchlist.clear();
        cfg.fx_watchlist.clear();
        cfg.refresh_mode = crate::config::RefreshMode::Manual;
        cfg.smart_market_hours = false;

        let worker = QuoteWorker::spawn(cfg.clone(), 0);
        let first_evt = worker
            .rx
            .recv_timeout(Duration::from_secs(3))
            .expect("empty watchlist worker should emit initial event");
        assert!(matches!(
            first_evt,
            WorkerEvent::Status(_)
                | WorkerEvent::MarketPeriods { .. }
                | WorkerEvent::QuotesUpdated(_)
                | WorkerEvent::FxUpdated(_)
        ));

        cfg.market_filter = MarketFilter::FxOnly;
        worker
            .tx
            .send(WorkerCommand::UpdateConfig(cfg))
            .expect("send UpdateConfig");
        worker
            .tx
            .send(WorkerCommand::Shutdown)
            .expect("send Shutdown");

        // 等待背景執行緒結束並釋放 event sender
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut disconnected = false;
        while Instant::now() < deadline {
            match worker.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            }
        }
        assert!(disconnected, "worker thread should exit after Shutdown");
    }
}
