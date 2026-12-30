//! 背景報價輪詢執行緒
//! 負責依照使用者設定的刷新頻率、雙市場開盤時段感知與視窗最小化狀態，
//! 在背景批次抓取台股與美股報價，並在有新資料時透過 Win32 `PostMessageW` 喚醒主視窗重繪。

use crate::config::{AppConfig, FxPair, Market, MarketFilter, StockItem};
use crate::i18n::QuoteError;
use crate::market_hours::{
    MarketPeriodSnapshot, MarketPhase, MarketStatus, TradingPeriod, UsPhase, current_market_status,
    is_fx_market_open, is_period_trusted, resolve_market_phase,
};
use crate::quote::{
    FxQuoteData, QuoteData, build_agent, fetch_fx_quotes_with_cancel, fetch_market_trading_period,
    fetch_tw_batch_with_indices_and_cancel, fetch_us_batch_with_indices_and_cancel,
};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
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
    PowerResume,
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
    IndicesUpdated(HashMap<String, QuoteData>),
    FxUpdated(HashMap<String, FxQuoteData>),
    MarketPeriods(MarketPeriodSnapshot),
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

fn should_probe_inactive_market(
    is_active_tab: bool,
    calendar_says_open: bool,
    has_period: bool,
    paused_minimized: bool,
    last_probe: Option<Instant>,
) -> bool {
    !is_active_tab
        && !paused_minimized
        && calendar_says_open
        && !has_period
        && is_elapsed(last_probe, Duration::from_secs(60))
}

struct WorkerState {
    config: AppConfig,
    minimized: bool,
    tw_initial_done: bool,
    tw_indices_initial_done: bool,
    tw_indices_attempted: bool,
    us_initial_done: bool,
    us_indices_initial_done: bool,
    us_indices_attempted: bool,
    fx_initial_done: bool,
    tw_consecutive_errors: u32,
    us_consecutive_errors: u32,
    fx_consecutive_errors: u32,
    last_tw_fetch: Option<Instant>,
    last_us_fetch: Option<Instant>,
    last_us_indices_fetch: Option<Instant>,
    last_fx_fetch: Option<Instant>,
    tw_period: Option<TradingPeriod>,
    us_period: Option<TradingPeriod>,
    last_tw_probe: Option<Instant>,
    last_us_probe: Option<Instant>,
    last_tw_probe_utc: Option<i64>,
    last_us_probe_utc: Option<i64>,
    tw_probe_failed: bool,
    us_probe_failed: bool,
    agent_reset_needed: bool,
    config_gen: u64,
    last_emitted_status: Option<WorkerStatus>,
}

impl WorkerState {
    fn new(initial_config: AppConfig) -> Self {
        Self {
            config: initial_config,
            minimized: false,
            tw_initial_done: false,
            tw_indices_initial_done: false,
            tw_indices_attempted: false,
            us_initial_done: false,
            us_indices_initial_done: false,
            us_indices_attempted: false,
            fx_initial_done: false,
            tw_consecutive_errors: 0,
            us_consecutive_errors: 0,
            fx_consecutive_errors: 0,
            last_tw_fetch: None,
            last_us_fetch: None,
            last_us_indices_fetch: None,
            last_fx_fetch: None,
            tw_period: None,
            us_period: None,
            last_tw_probe: None,
            last_us_probe: None,
            last_tw_probe_utc: None,
            last_us_probe_utc: None,
            tw_probe_failed: false,
            us_probe_failed: false,
            agent_reset_needed: false,
            config_gen: 0,
            last_emitted_status: None,
        }
    }

    fn apply_command(&mut self, cmd: WorkerCommand) -> bool {
        match cmd {
            WorkerCommand::UpdateConfig(new_cfg) => {
                self.update_config(new_cfg);
                true
            }
            WorkerCommand::ForceRefresh => {
                self.force_refresh();
                true
            }
            WorkerCommand::PowerResume => {
                self.power_resume();
                true
            }
            WorkerCommand::SetMinimized(is_min) => {
                self.minimized = is_min;
                true
            }
            WorkerCommand::Shutdown => false,
        }
    }

    fn update_config(&mut self, new_cfg: AppConfig) {
        let tw_changed = market_key_set(&new_cfg.watchlist, Market::Tw)
            != market_key_set(&self.config.watchlist, Market::Tw);
        let us_changed = market_key_set(&new_cfg.watchlist, Market::Us)
            != market_key_set(&self.config.watchlist, Market::Us);
        let fx_changed = fx_key_set(&new_cfg.fx_watchlist) != fx_key_set(&self.config.fx_watchlist);
        let tab_changed = new_cfg.market_filter != self.config.market_filter;
        let schedule_changed = new_cfg.refresh_mode != self.config.refresh_mode
            || new_cfg.smart_market_hours != self.config.smart_market_hours
            || new_cfg.include_us_extended != self.config.include_us_extended;
        let indices_toggled_on = !self.config.show_market_indices && new_cfg.show_market_indices;
        self.config = new_cfg;

        if tw_changed {
            self.tw_initial_done = false;
            self.tw_indices_attempted = false;
            self.tw_consecutive_errors = 0;
        }
        if us_changed {
            self.us_initial_done = false;
            self.us_indices_attempted = false;
            self.us_consecutive_errors = 0;
        }
        if fx_changed {
            self.fx_initial_done = false;
            self.fx_consecutive_errors = 0;
        }
        if tab_changed {
            self.reset_tab_on_switch();
        }
        if schedule_changed {
            self.reset_on_schedule_change();
        }
        let indices_refresh_needed = indices_toggled_on && self.reset_on_indices_enabled();
        if tw_changed
            || us_changed
            || fx_changed
            || tab_changed
            || schedule_changed
            || indices_refresh_needed
        {
            self.config_gen = self.config_gen.wrapping_add(1);
        }
    }

    fn reset_tab_on_switch(&mut self) {
        self.last_emitted_status = None;
        // 切換分頁時，若目標分頁尚未抓過或距上次超過 10 秒，立即刷新該分頁
        match self.config.market_filter {
            MarketFilter::TwOnly
                if !self.tw_initial_done
                    || self.tw_needs_indices()
                    || is_elapsed(self.last_tw_fetch, Duration::from_secs(10)) =>
            {
                self.tw_initial_done = false;
                self.tw_indices_attempted = false;
                self.last_tw_fetch = None;
                self.tw_consecutive_errors = 0;
            }
            MarketFilter::UsOnly
                if !self.us_initial_done
                    || self.us_needs_indices()
                    || is_elapsed(self.last_us_fetch, Duration::from_secs(10)) =>
            {
                self.us_initial_done = false;
                self.us_indices_attempted = false;
                self.last_us_fetch = None;
                self.us_consecutive_errors = 0;
            }
            MarketFilter::FxOnly
                if !self.fx_initial_done
                    || is_elapsed(self.last_fx_fetch, Duration::from_secs(10)) =>
            {
                self.fx_initial_done = false;
                self.last_fx_fetch = None;
                self.fx_consecutive_errors = 0;
            }
            _ => {}
        }
    }

    fn reset_on_schedule_change(&mut self) {
        self.last_emitted_status = None;
        // 刷新設定變更後立即輪詢目前分頁並重設退避（含 Manual 模式）
        self.last_tw_fetch = None;
        self.last_us_fetch = None;
        self.last_us_indices_fetch = None;
        self.last_fx_fetch = None;
        self.tw_consecutive_errors = 0;
        self.us_consecutive_errors = 0;
        self.fx_consecutive_errors = 0;
        self.tw_indices_initial_done = false;
        self.us_indices_initial_done = false;
        self.tw_indices_attempted = false;
        self.us_indices_attempted = false;
        match self.config.market_filter {
            MarketFilter::TwOnly => self.tw_initial_done = false,
            MarketFilter::UsOnly => self.us_initial_done = false,
            MarketFilter::FxOnly => self.fx_initial_done = false,
        }
    }

    fn reset_on_indices_enabled(&mut self) -> bool {
        // 兩市場皆標記待補抓大盤（僅於實際停留該分頁時才發送請求，切頁零遺漏、非當前分頁零浪費）
        self.tw_indices_initial_done = false;
        self.us_indices_initial_done = false;
        self.tw_indices_attempted = false;
        self.us_indices_attempted = false;
        self.last_us_indices_fetch = None;
        match self.config.market_filter {
            MarketFilter::TwOnly => {
                self.tw_initial_done = false;
                self.last_tw_fetch = None;
                self.tw_consecutive_errors = 0;
                true
            }
            MarketFilter::UsOnly => {
                self.us_initial_done = false;
                self.last_us_fetch = None;
                self.us_consecutive_errors = 0;
                true
            }
            MarketFilter::FxOnly => false,
        }
    }

    fn force_refresh(&mut self) {
        self.config_gen = self.config_gen.wrapping_add(1);
        self.last_emitted_status = None;
        match self.config.market_filter {
            MarketFilter::TwOnly => {
                self.tw_initial_done = false;
                self.tw_indices_initial_done = false;
                self.tw_indices_attempted = false;
                self.tw_consecutive_errors = 0;
                self.last_tw_probe = None;
                self.tw_probe_failed = false;
            }
            MarketFilter::UsOnly => {
                self.us_initial_done = false;
                self.us_indices_initial_done = false;
                self.us_indices_attempted = false;
                self.last_us_indices_fetch = None;
                self.us_consecutive_errors = 0;
                self.last_us_probe = None;
                self.us_probe_failed = false;
            }
            MarketFilter::FxOnly => {
                self.fx_initial_done = false;
                self.fx_consecutive_errors = 0;
            }
        }
    }

    fn power_resume(&mut self) {
        self.config_gen = self.config_gen.wrapping_add(1);
        self.last_emitted_status = None;
        self.agent_reset_needed = true;
        self.last_tw_probe = None;
        self.last_us_probe = None;
        self.tw_probe_failed = false;
        self.us_probe_failed = false;
        self.tw_initial_done = false;
        self.tw_indices_initial_done = false;
        self.tw_indices_attempted = false;
        self.last_tw_fetch = None;
        self.tw_consecutive_errors = 0;
        self.us_initial_done = false;
        self.us_indices_initial_done = false;
        self.us_indices_attempted = false;
        self.last_us_fetch = None;
        self.last_us_indices_fetch = None;
        self.us_consecutive_errors = 0;
        self.fx_initial_done = false;
        self.last_fx_fetch = None;
        self.fx_consecutive_errors = 0;
    }

    fn last_fetch_and_errors(&self) -> (Option<Instant>, u32) {
        match self.config.market_filter {
            MarketFilter::TwOnly => (self.last_tw_fetch, self.tw_consecutive_errors),
            MarketFilter::UsOnly => (self.last_us_fetch, self.us_consecutive_errors),
            MarketFilter::FxOnly => (self.last_fx_fetch, self.fx_consecutive_errors),
        }
    }

    fn market_period_mut(
        &mut self,
        market: Market,
    ) -> (
        &mut Option<TradingPeriod>,
        &mut Option<Instant>,
        &mut Option<i64>,
        &mut bool,
    ) {
        match market {
            Market::Tw => (
                &mut self.tw_period,
                &mut self.last_tw_probe,
                &mut self.last_tw_probe_utc,
                &mut self.tw_probe_failed,
            ),
            Market::Us => (
                &mut self.us_period,
                &mut self.last_us_probe,
                &mut self.last_us_probe_utc,
                &mut self.us_probe_failed,
            ),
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

    fn tw_needs_indices(&self) -> bool {
        self.config.show_market_indices && !self.tw_indices_initial_done
    }

    fn us_needs_indices(&self) -> bool {
        self.config.show_market_indices && !self.us_indices_initial_done
    }

    fn current_init_done(&self) -> bool {
        match self.config.market_filter {
            MarketFilter::TwOnly => {
                self.tw_initial_done
                    && (!self.config.show_market_indices
                        || self.tw_indices_initial_done
                        || self.tw_indices_attempted)
            }
            MarketFilter::UsOnly => {
                self.us_initial_done
                    && (!self.config.show_market_indices
                        || self.us_indices_initial_done
                        || self.us_indices_attempted)
            }
            MarketFilter::FxOnly => self.fx_initial_done,
        }
    }

    fn should_fetch_us_indices_now(&self, us_phase_now: UsPhase) -> bool {
        self.config.show_market_indices
            && (!self.us_indices_initial_done
                || ((!self.config.smart_market_hours || us_phase_now == UsPhase::Regular)
                    && is_elapsed(self.last_us_indices_fetch, Duration::from_secs(15))))
    }

    fn use_extended_us_stocks(&self, us_phase_now: UsPhase) -> bool {
        self.config.include_us_extended && us_phase_now == UsPhase::Extended
    }

    fn periods_snapshot(&self) -> MarketPeriodSnapshot {
        MarketPeriodSnapshot {
            tw: self.tw_period,
            tw_fetched_utc: self.last_tw_probe_utc,
            us: self.us_period,
            us_fetched_utc: self.last_us_probe_utc,
        }
    }

    fn emit_market_periods(&self, evt_tx: &Sender<WorkerEvent>) {
        let _ = evt_tx.send(WorkerEvent::MarketPeriods(self.periods_snapshot()));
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

    fn force_market_poll(&self, market: Market) -> bool {
        let (initial_done, indices_attempted) = match market {
            Market::Tw => (self.tw_initial_done, self.tw_indices_attempted),
            Market::Us => (self.us_initial_done, self.us_indices_attempted),
        };
        !initial_done
            || (self.config.show_market_indices && !indices_attempted)
            || !self.config.smart_market_hours
    }

    fn settle_skipped_stock_poll(
        &mut self,
        market: Market,
        evt_tx: &Sender<WorkerEvent>,
        wake_ui: &impl Fn(),
    ) {
        if self.last_emitted_status.is_some() {
            return;
        }
        let has_items = self.config.watchlist.iter().any(|s| s.market == market);
        let want_indices = self.config.show_market_indices;
        let is_open = self
            .periods_snapshot()
            .phase_for(market, self.config.include_us_extended, Utc::now())
            .is_open();
        if self.config.smart_market_hours && !is_open && (has_items || want_indices) {
            self.emit_idle_closed(evt_tx, wake_ui);
        } else {
            self.emit_updated_if_changed(evt_tx, wake_ui);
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

    fn emit_indices_fetch_failed(&mut self, evt_tx: &Sender<WorkerEvent>, err: Option<QuoteError>) {
        if let Some(e) = err {
            let _ = evt_tx.send(WorkerEvent::Error(e));
        } else {
            self.last_emitted_status = Some(WorkerStatus::Updated);
            let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
        }
    }
}

/// 判斷休市探針重試間隔：前次探針失敗時改用 30 秒短冷卻避免鎖死，
/// 若剛探測到休市時段則降頻為 15 分鐘，否則維持 60 秒
fn probe_interval_for(
    is_closed_period: bool,
    probe_utc: Option<i64>,
    last_probe_failed: bool,
    now_ts: i64,
) -> Duration {
    if last_probe_failed {
        Duration::from_secs(30)
    } else if is_closed_period && probe_utc.is_some_and(|t| now_ts.saturating_sub(t) <= 1800) {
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
        && is_period_trusted(tp, current_probe_utc, now_ts)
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

struct WorkerCtx<'a> {
    agent: ureq::Agent,
    cmd_rx: &'a Receiver<WorkerCommand>,
    evt_tx: &'a Sender<WorkerEvent>,
    shutdown: &'a AtomicBool,
    wake_ui: &'a dyn Fn(),
}

impl WorkerCtx<'_> {
    fn check_shutdown_or_drain(&self, state: &mut WorkerState) -> bool {
        self.shutdown.load(Ordering::Acquire) || !state.drain_pending(self.cmd_rx, self.shutdown)
    }

    fn refresh_agent_if_needed(&mut self, state: &mut WorkerState) {
        if state.agent_reset_needed {
            self.agent = build_agent();
            state.agent_reset_needed = false;
        }
    }

    fn emit_updated_force(&self, state: &mut WorkerState) {
        state.last_emitted_status = Some(WorkerStatus::Updated);
        let _ = self.evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
    }

    fn emit_empty_map_outcome(
        &self,
        state: &mut WorkerState,
        consecutive_errors: &mut u32,
        err: Option<QuoteError>,
    ) {
        if let Some(e) = err {
            *consecutive_errors = consecutive_errors.saturating_add(1);
            let _ = self.evt_tx.send(WorkerEvent::Error(e));
        } else {
            *consecutive_errors = 0;
            self.emit_updated_force(state);
        }
    }
}

enum ProbeStep {
    Proceed { periods_dirty: bool },
    Stale,
    Shutdown,
}

struct UsFetchOutcome {
    quotes: HashMap<String, QuoteData>,
    indices: HashMap<String, QuoteData>,
    err: Option<QuoteError>,
    has_us: bool,
    should_fetch_indices: bool,
    periods_dirty: bool,
}

fn run_worker_loop(ctx: &mut WorkerCtx<'_>, state: &mut WorkerState) {
    loop {
        if ctx.check_shutdown_or_drain(state) {
            return;
        }
        ctx.refresh_agent_if_needed(state);

        let status = current_market_status(state.config.include_us_extended);
        let interval_secs = state.config.refresh_mode.interval_secs();

        if probe_inactive_markets(ctx, state, status).is_break() {
            return;
        }
        ctx.refresh_agent_if_needed(state);

        let pre_gen = state.config_gen;
        let pre_filter = state.config.market_filter;
        let poll_flow = match pre_filter {
            MarketFilter::TwOnly => poll_tw_market(ctx, state, status.tw_open),
            MarketFilter::UsOnly => poll_us_market(ctx, state, status.us_open),
            MarketFilter::FxOnly => poll_fx_market(ctx, state),
        };
        if poll_flow.is_break() {
            return;
        }
        if state.config_gen != pre_gen || state.config.market_filter != pre_filter {
            continue;
        }

        if wait_for_next_command(ctx, state, interval_secs).is_break() {
            return;
        }
    }
}

fn probe_inactive_markets(
    ctx: &mut WorkerCtx<'_>,
    state: &mut WorkerState,
    status: MarketStatus,
) -> ControlFlow<()> {
    // 非當前分頁若行事曆顯示開盤且尚未取得真實 TradingPeriod，補做一次輕量探針，
    // 避免國定假日（如啟動於美股／匯率分頁）時，台股／美股分頁旁仍誤亮綠燈
    if probe_inactive_market(ctx, state, Market::Tw, status.tw_open).is_break() {
        return ControlFlow::Break(());
    }
    ctx.refresh_agent_if_needed(state);
    probe_inactive_market(ctx, state, Market::Us, status.us_open)
}

fn probe_inactive_market(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    market: Market,
    calendar_open: bool,
) -> ControlFlow<()> {
    let paused_minimized = state.minimized && state.config.pause_when_minimized;
    let (is_active_tab, has_period, last_probe, symbol) = match market {
        Market::Tw => (
            state.config.market_filter == MarketFilter::TwOnly,
            state.tw_period.is_some(),
            state.last_tw_probe,
            "^TWII",
        ),
        Market::Us => (
            state.config.market_filter == MarketFilter::UsOnly,
            state.us_period.is_some(),
            state.last_us_probe,
            "^GSPC",
        ),
    };
    if !should_probe_inactive_market(
        is_active_tab,
        calendar_open,
        has_period,
        paused_minimized,
        last_probe,
    ) {
        return ControlFlow::Continue(());
    }

    let (_, probe_inst, _, _) = state.market_period_mut(market);
    *probe_inst = Some(Instant::now());
    let probed = fetch_market_trading_period(&ctx.agent, symbol);
    if ctx.check_shutdown_or_drain(state) {
        return ControlFlow::Break(());
    }
    let agent_reset_needed = state.agent_reset_needed;
    let (slot, _, probe_utc, probe_failed) = state.market_period_mut(market);
    if let Some(tp) = probed {
        *probe_failed = false;
        *probe_utc = Some(Utc::now().timestamp());
        if *slot != Some(tp) {
            *slot = Some(tp);
            state.emit_market_periods(ctx.evt_tx);
            (ctx.wake_ui)();
        }
    } else if !agent_reset_needed {
        *probe_failed = true;
    }
    ControlFlow::Continue(())
}

fn maybe_probe_market_period(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    market: Market,
    calendar_open: bool,
    now_ts: i64,
    fetch_gen: u64,
) -> ProbeStep {
    let include_us_extended = state.config.include_us_extended;
    let is_open = |tp: TradingPeriod| match market {
        Market::Tw => tp.is_tw_open(now_ts),
        Market::Us => tp.is_us_open(now_ts, include_us_extended),
    };
    let (init_done, period, last_probe, last_probe_utc, last_probe_failed, symbol, expected_filter) =
        match market {
            Market::Tw => (
                state.tw_initial_done,
                state.tw_period,
                state.last_tw_probe,
                state.last_tw_probe_utc,
                state.tw_probe_failed,
                "^TWII",
                MarketFilter::TwOnly,
            ),
            Market::Us => (
                state.us_initial_done,
                state.us_period,
                state.last_us_probe,
                state.last_us_probe_utc,
                state.us_probe_failed,
                "^GSPC",
                MarketFilter::UsOnly,
            ),
        };
    let probe_interval = probe_interval_for(
        period.is_some_and(|tp| !is_open(tp)),
        last_probe_utc,
        last_probe_failed,
        now_ts,
    );
    let should_probe = (!init_done || calendar_open)
        && !period.is_some_and(|tp| !tp.is_stale(now_ts) && is_open(tp))
        && is_elapsed(last_probe, probe_interval);
    if !should_probe {
        return ProbeStep::Proceed {
            periods_dirty: false,
        };
    }

    let (_, probe_inst, _, _) = state.market_period_mut(market);
    *probe_inst = Some(Instant::now());
    let probed = fetch_market_trading_period(&ctx.agent, symbol);
    if ctx.check_shutdown_or_drain(state) {
        return ProbeStep::Shutdown;
    }

    let mut periods_dirty = false;
    if let Some(tp) = probed {
        let (slot, _, probe_utc, probe_failed) = state.market_period_mut(market);
        *probe_failed = false;
        *probe_utc = Some(Utc::now().timestamp());
        if *slot != Some(tp) {
            *slot = Some(tp);
            periods_dirty = true;
        }
    } else if state.config.market_filter == expected_filter && state.config_gen == fetch_gen {
        let (_, _, _, probe_failed) = state.market_period_mut(market);
        *probe_failed = true;
    }
    if state.config.market_filter != expected_filter || state.config_gen != fetch_gen {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        return ProbeStep::Stale;
    }
    ProbeStep::Proceed { periods_dirty }
}

fn maybe_probe_tw_period(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    calendar_tw_open: bool,
    now_ts: i64,
    fetch_gen: u64,
) -> ProbeStep {
    maybe_probe_market_period(ctx, state, Market::Tw, calendar_tw_open, now_ts, fetch_gen)
}

fn maybe_probe_us_period(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    calendar_us_open: bool,
    now_ts: i64,
    fetch_gen: u64,
) -> ProbeStep {
    maybe_probe_market_period(ctx, state, Market::Us, calendar_us_open, now_ts, fetch_gen)
}

fn poll_tw_market(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    calendar_tw_open: bool,
) -> ControlFlow<()> {
    let tw_init_done = state.current_init_done();
    if !state.should_poll(
        tw_init_done,
        state.last_tw_fetch,
        state.tw_consecutive_errors,
    ) {
        state.settle_skipped_stock_poll(Market::Tw, ctx.evt_tx, &ctx.wake_ui);
        return ControlFlow::Continue(());
    }

    let fetch_gen = state.config_gen;
    let now_utc = Utc::now();
    let periods_dirty =
        match maybe_probe_tw_period(ctx, state, calendar_tw_open, now_utc.timestamp(), fetch_gen) {
            ProbeStep::Shutdown => return ControlFlow::Break(()),
            ProbeStep::Stale => return ControlFlow::Continue(()),
            ProbeStep::Proceed { periods_dirty } => periods_dirty,
        };

    let tw_open_now = resolve_market_phase(
        Market::Tw,
        state.tw_period,
        state.last_tw_probe_utc,
        false,
        now_utc,
    )
    .is_open();
    let force_tw = state.force_market_poll(Market::Tw);
    let has_tw = state
        .config
        .watchlist
        .iter()
        .any(|s| s.market == Market::Tw);
    let want_tw_indices = state.config.show_market_indices;

    if periods_dirty {
        state.emit_market_periods(ctx.evt_tx);
    }

    if !has_tw && !want_tw_indices {
        state.emit_updated_if_changed(ctx.evt_tx, &ctx.wake_ui);
        state.tw_initial_done = true;
        state.last_tw_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }
    if !force_tw && !tw_open_now {
        state.emit_idle_closed(ctx.evt_tx, &ctx.wake_ui);
        state.tw_initial_done = true;
        state.last_tw_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }

    state.emit_updating(ctx.evt_tx, &ctx.wake_ui);
    let tw_items: Vec<&StockItem> = state
        .config
        .watchlist
        .iter()
        .filter(|s| s.market == Market::Tw)
        .collect();
    let (res, idx_map) = fetch_tw_batch_with_indices_and_cancel(
        &ctx.agent,
        &tw_items,
        want_tw_indices,
        ctx.shutdown,
    );
    if ctx.check_shutdown_or_drain(state) {
        return ControlFlow::Break(());
    }
    if state.config.market_filter != MarketFilter::TwOnly || state.config_gen != fetch_gen {
        return ControlFlow::Continue(());
    }

    apply_tw_fetch_result(ctx, state, res, idx_map, has_tw, want_tw_indices);
    (ctx.wake_ui)();
    state.tw_initial_done = true;
    state.last_tw_fetch = Some(Instant::now());
    ControlFlow::Continue(())
}

fn apply_tw_fetch_result(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    res: Result<HashMap<String, QuoteData>, QuoteError>,
    idx_map: HashMap<String, QuoteData>,
    has_tw: bool,
    want_tw_indices: bool,
) {
    let got_tw_indices = !idx_map.is_empty();
    if want_tw_indices {
        state.tw_indices_attempted = true;
        if got_tw_indices {
            state.tw_indices_initial_done = true;
        }
    }
    if got_tw_indices {
        if let Some(tp) = idx_map.get("^TWII").and_then(|q| q.trading_period) {
            state.last_tw_probe = Some(Instant::now());
            state.last_tw_probe_utc = Some(Utc::now().timestamp());
            state.tw_probe_failed = false;
            if state.tw_period != Some(tp) {
                state.tw_period = Some(tp);
                state.emit_market_periods(ctx.evt_tx);
            }
        }
        let _ = ctx.evt_tx.send(WorkerEvent::IndicesUpdated(idx_map));
    }
    if has_tw {
        match res {
            Ok(map) => {
                state.tw_consecutive_errors = 0;
                if !map.is_empty() {
                    let _ = ctx.evt_tx.send(WorkerEvent::QuotesUpdated(map));
                }
                ctx.emit_updated_force(state);
            }
            Err(e) => {
                state.tw_consecutive_errors = state.tw_consecutive_errors.saturating_add(1);
                let _ = ctx.evt_tx.send(WorkerEvent::Error(e));
            }
        }
    } else if want_tw_indices && !got_tw_indices {
        state.tw_consecutive_errors = state.tw_consecutive_errors.saturating_add(1);
        state.emit_indices_fetch_failed(ctx.evt_tx, res.err());
    } else {
        state.tw_consecutive_errors = 0;
        ctx.emit_updated_force(state);
    }
}

fn poll_us_market(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    calendar_us_open: bool,
) -> ControlFlow<()> {
    let us_init_done = state.current_init_done();
    if !state.should_poll(
        us_init_done,
        state.last_us_fetch,
        state.us_consecutive_errors,
    ) {
        state.settle_skipped_stock_poll(Market::Us, ctx.evt_tx, &ctx.wake_ui);
        return ControlFlow::Continue(());
    }

    let fetch_gen = state.config_gen;
    let now_utc = Utc::now();
    let periods_dirty =
        match maybe_probe_us_period(ctx, state, calendar_us_open, now_utc.timestamp(), fetch_gen) {
            ProbeStep::Shutdown => return ControlFlow::Break(()),
            ProbeStep::Stale => return ControlFlow::Continue(()),
            ProbeStep::Proceed { periods_dirty } => periods_dirty,
        };

    let us_phase_now = match resolve_market_phase(
        Market::Us,
        state.us_period,
        state.last_us_probe_utc,
        state.config.include_us_extended,
        now_utc,
    ) {
        MarketPhase::Open => UsPhase::Regular,
        MarketPhase::Extended => UsPhase::Extended,
        MarketPhase::Closed => UsPhase::Closed,
    };
    let us_active_now = us_phase_now != UsPhase::Closed;
    let force_us = state.force_market_poll(Market::Us);
    let has_us = state
        .config
        .watchlist
        .iter()
        .any(|s| s.market == Market::Us);
    let want_us_indices = state.config.show_market_indices;

    if (!has_us && !want_us_indices) || (!force_us && !us_active_now) {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        if !has_us && !want_us_indices {
            state.emit_updated_if_changed(ctx.evt_tx, &ctx.wake_ui);
        } else {
            state.emit_idle_closed(ctx.evt_tx, &ctx.wake_ui);
        }
        state.us_initial_done = true;
        state.last_us_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }

    // 美股指數無盤前盤後報價，延伸時段不重複刷；正規盤亦節流至少 15 秒一次（避免 5s 模式過度請求）
    let should_fetch_us_indices = state.should_fetch_us_indices_now(us_phase_now);
    if !has_us && !should_fetch_us_indices {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        state.us_consecutive_errors = 0;
        state.emit_updated_if_changed(ctx.evt_tx, &ctx.wake_ui);
        state.us_initial_done = true;
        state.last_us_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }

    state.emit_updating(ctx.evt_tx, &ctx.wake_ui);
    let us_items: Vec<&StockItem> = if has_us {
        state
            .config
            .watchlist
            .iter()
            .filter(|s| s.market == Market::Us)
            .collect()
    } else {
        Vec::new()
    };
    // 僅於實際處於美股盤前／盤後延伸時段且使用者開啟延伸報價時，個股改走 Yahoo 抓盤前／盤後；
    // 正規盤與休市時個股＋四大指數合併於單次 Cnyes 批次請求完成（缺漏才走 Yahoo 備援）
    let use_extended_stocks = state.use_extended_us_stocks(us_phase_now);

    let (map, idx_map, err) = fetch_us_batch_with_indices_and_cancel(
        &ctx.agent,
        &us_items,
        use_extended_stocks,
        should_fetch_us_indices,
        ctx.shutdown,
    );
    if ctx.check_shutdown_or_drain(state) {
        return ControlFlow::Break(());
    }
    if state.config.market_filter != MarketFilter::UsOnly || state.config_gen != fetch_gen {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        return ControlFlow::Continue(());
    }

    apply_us_fetch_result(
        ctx,
        state,
        UsFetchOutcome {
            quotes: map,
            indices: idx_map,
            err,
            has_us,
            should_fetch_indices: should_fetch_us_indices,
            periods_dirty,
        },
    );
    (ctx.wake_ui)();
    state.us_initial_done = true;
    state.last_us_fetch = Some(Instant::now());
    ControlFlow::Continue(())
}

fn apply_us_fetch_result(ctx: &WorkerCtx<'_>, state: &mut WorkerState, outcome: UsFetchOutcome) {
    let mut periods_dirty = outcome.periods_dirty;
    let got_us_indices = !outcome.indices.is_empty();
    if outcome.should_fetch_indices {
        state.us_indices_attempted = true;
        if got_us_indices {
            state.us_indices_initial_done = true;
            state.last_us_indices_fetch = Some(Instant::now());
        }
    }
    if got_us_indices {
        if let Some(tp) = outcome.indices.get("^GSPC").and_then(|q| q.trading_period) {
            state.last_us_probe = Some(Instant::now());
            state.last_us_probe_utc = Some(Utc::now().timestamp());
            state.us_probe_failed = false;
            if state.us_period != Some(tp) {
                state.us_period = Some(tp);
                periods_dirty = true;
            }
        }
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
            periods_dirty = false;
        }
        let _ = ctx
            .evt_tx
            .send(WorkerEvent::IndicesUpdated(outcome.indices));
    }

    if outcome.has_us {
        let picked = pick_us_trading_period(
            state.us_period,
            state.last_us_probe_utc,
            &outcome.quotes,
            Utc::now().timestamp(),
        );
        if picked != state.us_period {
            state.us_period = picked;
            state.last_us_probe_utc = Some(Utc::now().timestamp());
            periods_dirty = true;
        }
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        if outcome.quotes.is_empty() {
            let mut errs = state.us_consecutive_errors;
            ctx.emit_empty_map_outcome(state, &mut errs, outcome.err);
            state.us_consecutive_errors = errs;
        } else {
            state.us_consecutive_errors = 0;
            let _ = ctx.evt_tx.send(WorkerEvent::QuotesUpdated(outcome.quotes));
            ctx.emit_updated_force(state);
        }
    } else if outcome.should_fetch_indices && !got_us_indices {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        state.us_consecutive_errors = state.us_consecutive_errors.saturating_add(1);
        state.emit_indices_fetch_failed(ctx.evt_tx, outcome.err);
    } else {
        if periods_dirty {
            state.emit_market_periods(ctx.evt_tx);
        }
        state.us_consecutive_errors = 0;
        ctx.emit_updated_force(state);
    }
}

fn poll_fx_market(ctx: &WorkerCtx<'_>, state: &mut WorkerState) -> ControlFlow<()> {
    if !state.should_poll(
        state.fx_initial_done,
        state.last_fx_fetch,
        state.fx_consecutive_errors,
    ) {
        if state.last_emitted_status.is_none() {
            state.emit_updated_if_changed(ctx.evt_tx, &ctx.wake_ui);
        }
        return ControlFlow::Continue(());
    }

    let fetch_gen = state.config_gen;
    let force_fx = !state.fx_initial_done || !state.config.smart_market_hours;
    if state.config.fx_watchlist.is_empty() {
        state.emit_updated_if_changed(ctx.evt_tx, &ctx.wake_ui);
        state.fx_initial_done = true;
        state.last_fx_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }
    if !force_fx && !is_fx_market_open() {
        state.emit_idle_closed(ctx.evt_tx, &ctx.wake_ui);
        state.fx_initial_done = true;
        state.last_fx_fetch = Some(Instant::now());
        return ControlFlow::Continue(());
    }

    state.emit_updating(ctx.evt_tx, &ctx.wake_ui);
    let (fx_map, fx_err) =
        fetch_fx_quotes_with_cancel(&ctx.agent, &state.config.fx_watchlist, ctx.shutdown);
    if ctx.check_shutdown_or_drain(state) {
        return ControlFlow::Break(());
    }
    if state.config.market_filter != MarketFilter::FxOnly || state.config_gen != fetch_gen {
        return ControlFlow::Continue(());
    }

    apply_fx_fetch_result(ctx, state, fx_map, fx_err);
    (ctx.wake_ui)();
    state.fx_initial_done = true;
    state.last_fx_fetch = Some(Instant::now());
    ControlFlow::Continue(())
}

fn apply_fx_fetch_result(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    fx_map: HashMap<String, FxQuoteData>,
    fx_err: Option<QuoteError>,
) {
    if fx_map.is_empty() {
        let mut errs = state.fx_consecutive_errors;
        ctx.emit_empty_map_outcome(state, &mut errs, fx_err);
        state.fx_consecutive_errors = errs;
    } else {
        state.fx_consecutive_errors = 0;
        let _ = ctx.evt_tx.send(WorkerEvent::FxUpdated(fx_map));
        ctx.emit_updated_force(state);
    }
}

fn wait_for_next_command(
    ctx: &WorkerCtx<'_>,
    state: &mut WorkerState,
    interval_secs: Option<u64>,
) -> ControlFlow<()> {
    let current_init_done = state.current_init_done();
    let should_block = (state.minimized && state.config.pause_when_minimized)
        || (interval_secs.is_none() && current_init_done);

    let cmd_res = if should_block {
        ctx.cmd_rx
            .recv()
            .map_err(|_| RecvTimeoutError::Disconnected)
    } else if let Some(base_secs) = interval_secs {
        let (last_t, errs) = state.last_fetch_and_errors();
        let wait = remaining_wait(last_t, effective_interval(base_secs, errs));
        ctx.cmd_rx.recv_timeout(wait)
    } else {
        ctx.cmd_rx.recv_timeout(Duration::from_millis(50))
    };

    match cmd_res {
        Ok(cmd) => {
            if !state.apply_command(cmd) || !state.drain_pending(ctx.cmd_rx, ctx.shutdown) {
                ctx.shutdown.store(true, Ordering::Release);
                return ControlFlow::Break(());
            }
        }
        Err(RecvTimeoutError::Disconnected) => {
            ctx.shutdown.store(true, Ordering::Release);
            return ControlFlow::Break(());
        }
        Err(RecvTimeoutError::Timeout) => {}
    }
    ControlFlow::Continue(())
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
            let mut state = WorkerState::new(initial_config);
            let mut ctx = WorkerCtx {
                agent: build_agent(),
                cmd_rx: &cmd_rx,
                evt_tx: &evt_tx,
                shutdown: &shutdown_worker,
                wake_ui: &wake_ui,
            };
            run_worker_loop(&mut ctx, &mut state);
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
            probe_interval_for(true, Some(now_ts - 60), false, now_ts),
            Duration::from_secs(900)
        );
        assert_eq!(
            probe_interval_for(false, Some(now_ts - 60), false, now_ts),
            Duration::from_secs(60)
        );
        assert_eq!(
            probe_interval_for(true, None, false, now_ts),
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
                | WorkerEvent::MarketPeriods(_)
                | WorkerEvent::QuotesUpdated(_)
                | WorkerEvent::IndicesUpdated(_)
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

    #[test]
    fn toggle_market_indices_only_resets_and_bumps_gen_when_turned_on() {
        let mut cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            show_market_indices: true,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.tw_initial_done = true;
        st.last_tw_fetch = Some(Instant::now());
        st.tw_consecutive_errors = 2;
        st.config_gen = 5;

        // 開 → 關：絕不重設初始旗標、錯誤計數或遞增 config_gen
        cfg.show_market_indices = false;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        assert!(st.tw_initial_done);
        assert!(st.last_tw_fetch.is_some());
        assert_eq!(st.tw_consecutive_errors, 2);
        assert_eq!(st.config_gen, 5);

        // 關 → 開（台股分頁）：立即重設並遞增 config_gen
        cfg.show_market_indices = true;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
        assert!(!st.tw_initial_done);
        assert!(st.last_tw_fetch.is_none());
        assert_eq!(st.tw_consecutive_errors, 0);
        assert_eq!(st.config_gen, 6);

        // 關 → 開（美股分頁）：同步重設 us_initial_done 與 us_indices_initial_done 並遞增 config_gen
        let mut us_cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            show_market_indices: false,
            ..Default::default()
        };
        let mut us_st = WorkerState::new(us_cfg.clone());
        us_st.us_initial_done = true;
        us_st.us_indices_initial_done = true;
        us_st.last_us_fetch = Some(Instant::now());
        us_st.us_consecutive_errors = 1;
        us_st.config_gen = 10;

        us_cfg.show_market_indices = true;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg)));
        assert!(!us_st.us_initial_done);
        assert!(!us_st.us_indices_initial_done);
        assert!(us_st.last_us_fetch.is_none());
        assert_eq!(us_st.us_consecutive_errors, 0);
        assert_eq!(us_st.config_gen, 11);

        // 關 → 開（外匯分頁）：不抓大盤，不應遞增 config_gen
        let mut fx_cfg = AppConfig {
            market_filter: MarketFilter::FxOnly,
            show_market_indices: false,
            ..Default::default()
        };
        let mut fx_st = WorkerState::new(fx_cfg.clone());
        fx_st.fx_initial_done = true;
        fx_st.config_gen = 3;
        fx_cfg.show_market_indices = true;
        assert!(fx_st.apply_command(WorkerCommand::UpdateConfig(fx_cfg)));
        assert!(fx_st.fx_initial_done);
        assert_eq!(fx_st.config_gen, 3);
    }

    #[test]
    fn force_refresh_and_schedule_change_reset_us_indices_initial_done() {
        let cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.us_initial_done = true;
        st.us_indices_initial_done = true;
        st.us_consecutive_errors = 3;

        assert!(st.apply_command(WorkerCommand::ForceRefresh));
        assert!(!st.us_initial_done);
        assert!(!st.us_indices_initial_done);
        assert_eq!(st.us_consecutive_errors, 0);
        assert_eq!(st.config_gen, 1);

        st.us_indices_initial_done = true;
        let mut next = cfg;
        next.include_us_extended = !next.include_us_extended;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(next)));
        assert!(!st.us_indices_initial_done);
        assert_eq!(st.config_gen, 2);
    }

    #[test]
    fn cross_tab_toggle_indices_never_leaves_either_market_unfetched() {
        // 模擬：在美股分頁關閉大盤 -> 切到台股分頁（只抓個股未抓大盤）-> 在台股開啟大盤 -> 再切回美股
        let mut cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            show_market_indices: true,
            refresh_mode: crate::config::RefreshMode::Manual,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.us_initial_done = true;
        st.us_indices_initial_done = true;
        st.last_us_fetch = Some(Instant::now());

        // 1. 美股分頁關閉大盤
        cfg.show_market_indices = false;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));

        // 2. 切台股分頁並模擬跑完一次個股抓取（因大盤關閉，tw_indices_initial_done 仍為 false）
        cfg.market_filter = MarketFilter::TwOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        st.tw_initial_done = true;
        st.last_tw_fetch = Some(Instant::now());
        assert!(!st.tw_indices_initial_done);

        // 3. 台股分頁開啟大盤：必須立即觸發台股抓取，同時標記美股大盤待補抓
        cfg.show_market_indices = true;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        let tw_needs = st.config.show_market_indices && !st.tw_indices_initial_done;
        assert!(tw_needs);
        assert!(st.should_poll(st.tw_initial_done && !tw_needs, st.last_tw_fetch, 0));
        assert!(!st.us_indices_initial_done);

        // 4. 模擬台股抓完後切回美股分頁（即使美股剛抓過且在 Manual 模式，仍須補抓美股大盤）
        st.tw_initial_done = true;
        st.tw_indices_initial_done = true;
        cfg.market_filter = MarketFilter::UsOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
        let us_needs = st.config.show_market_indices && !st.us_indices_initial_done;
        assert!(us_needs);
        assert!(st.should_poll(st.us_initial_done && !us_needs, st.last_us_fetch, 0));
    }

    #[test]
    fn exhaustive_index_operation_and_scenario_matrix() {
        use crate::config::RefreshMode;

        // 1. 反向跨分頁：台股關閉 -> 切美股跑完個股 -> 美股開啟 -> 切回台股（含 Manual 與 Balanced15s 兩種模式）
        for mode in [RefreshMode::Balanced15s, RefreshMode::Manual] {
            let mut cfg = AppConfig {
                market_filter: MarketFilter::TwOnly,
                show_market_indices: true,
                refresh_mode: mode,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg.clone());
            st.tw_initial_done = true;
            st.tw_indices_initial_done = true;
            st.last_tw_fetch = Some(Instant::now());

            cfg.show_market_indices = false;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
            assert_eq!(st.config_gen, 0, "關閉大盤不應觸發重抓");

            cfg.market_filter = MarketFilter::UsOnly;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
            st.us_initial_done = true;
            st.last_us_fetch = Some(Instant::now());
            assert!(!st.us_indices_initial_done);

            cfg.show_market_indices = true;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
            assert!(st.us_needs_indices());
            assert!(!st.current_init_done(), "Manual 模式下也不可阻塞補抓");
            assert!(st.should_poll(st.current_init_done(), st.last_us_fetch, 0));

            st.us_initial_done = true;
            st.us_indices_initial_done = true;
            cfg.market_filter = MarketFilter::TwOnly;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
            assert!(st.tw_needs_indices());
            assert!(!st.current_init_done());
            assert!(st.should_poll(st.current_init_done(), st.last_tw_fetch, 0));
        }

        // 2. 經過匯率分頁中轉：台股關 -> 切匯率 -> 切美股 -> 開啟 -> 切匯率（不應抓）-> 切台股（須補抓）
        {
            let mut cfg = AppConfig {
                market_filter: MarketFilter::TwOnly,
                show_market_indices: true,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg.clone());
            st.tw_initial_done = true;
            st.tw_indices_initial_done = true;

            cfg.show_market_indices = false;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            cfg.market_filter = MarketFilter::FxOnly;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            st.fx_initial_done = true;
            st.last_fx_fetch = Some(Instant::now());
            assert!(st.current_init_done());

            cfg.market_filter = MarketFilter::UsOnly;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            st.us_initial_done = true;
            cfg.show_market_indices = true;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            assert!(st.us_needs_indices());
            st.us_initial_done = true;
            st.us_indices_initial_done = true;

            // 切匯率：FX 分頁不受大盤旗標影響
            cfg.market_filter = MarketFilter::FxOnly;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            assert!(st.current_init_done());

            // 再切台股：須補抓台股大盤
            cfg.market_filter = MarketFilter::TwOnly;
            st.apply_command(WorkerCommand::UpdateConfig(cfg));
            assert!(st.tw_needs_indices());
            assert!(!st.current_init_done());
        }

        // 3. 快速連點同批排隊（ON -> OFF -> ON）不漏抓
        {
            let mut cfg = AppConfig {
                market_filter: MarketFilter::TwOnly,
                show_market_indices: true,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg.clone());
            st.tw_initial_done = true;
            st.tw_indices_initial_done = true;
            st.last_tw_fetch = Some(Instant::now());

            cfg.show_market_indices = false;
            st.apply_command(WorkerCommand::UpdateConfig(cfg.clone()));
            cfg.show_market_indices = true;
            st.apply_command(WorkerCommand::UpdateConfig(cfg));
            assert!(st.tw_needs_indices());
            assert!(!st.tw_initial_done);
            assert!(st.last_tw_fetch.is_none());
        }

        // 4. 美股 5s 節流 × 三種開休市階段（Regular / Extended / Closed）× 延伸報價開關
        {
            let cfg = AppConfig {
                market_filter: MarketFilter::UsOnly,
                show_market_indices: true,
                refresh_mode: RefreshMode::Fast5s,
                smart_market_hours: true,
                include_us_extended: true,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg);

            // 首次尚未抓過大盤：任何階段皆應抓首次收盤／即時點數
            assert!(st.should_fetch_us_indices_now(UsPhase::Regular));
            assert!(st.should_fetch_us_indices_now(UsPhase::Extended));
            assert!(st.should_fetch_us_indices_now(UsPhase::Closed));

            // 抓完首次大盤後（剛抓完 < 15s）
            st.us_indices_initial_done = true;
            st.last_us_indices_fetch = Some(Instant::now());
            assert!(
                !st.should_fetch_us_indices_now(UsPhase::Regular),
                "5s 模式 15s 內節流"
            );
            assert!(
                !st.should_fetch_us_indices_now(UsPhase::Extended),
                "延伸時段不重複刷大盤"
            );
            assert!(
                !st.should_fetch_us_indices_now(UsPhase::Closed),
                "休市不重複刷大盤"
            );

            // 超過 15s 後：僅正規盤恢復抓取，延伸時段與休市仍不抓
            st.last_us_indices_fetch = Instant::now().checked_sub(Duration::from_secs(16));
            if st.last_us_indices_fetch.is_some() {
                assert!(st.should_fetch_us_indices_now(UsPhase::Regular));
                assert!(!st.should_fetch_us_indices_now(UsPhase::Extended));
                assert!(!st.should_fetch_us_indices_now(UsPhase::Closed));
            }

            // 手動按刷：重設節流立即抓
            st.apply_command(WorkerCommand::ForceRefresh);
            assert!(st.should_fetch_us_indices_now(UsPhase::Extended));
            assert!(st.should_fetch_us_indices_now(UsPhase::Closed));

            // 美股個股路由：僅在 Extended + include_us_extended=true 才走 Yahoo 延伸；其餘走 Cnyes 批次
            assert!(st.use_extended_us_stocks(UsPhase::Extended));
            assert!(!st.use_extended_us_stocks(UsPhase::Regular));
            assert!(!st.use_extended_us_stocks(UsPhase::Closed));
            st.config.include_us_extended = false;
            assert!(!st.use_extended_us_stocks(UsPhase::Extended));
        }

        // 5. 最小化暫停 × 還原恢復
        {
            let cfg = AppConfig {
                market_filter: MarketFilter::TwOnly,
                show_market_indices: true,
                pause_when_minimized: true,
                refresh_mode: RefreshMode::Fast5s,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg);
            st.tw_initial_done = true;
            st.tw_indices_initial_done = true;
            st.last_tw_fetch = None;

            st.apply_command(WorkerCommand::SetMinimized(true));
            assert!(!st.should_poll(st.current_init_done(), st.last_tw_fetch, 0));

            st.apply_command(WorkerCommand::SetMinimized(false));
            assert!(st.should_poll(st.current_init_done(), st.last_tw_fetch, 0));
        }

        // 6. 空自選股 × 大盤開關（ON 須觸發抓大盤；OFF 零請求早退）
        {
            let mut cfg = AppConfig {
                watchlist: Vec::new(),
                market_filter: MarketFilter::TwOnly,
                show_market_indices: false,
                ..Default::default()
            };
            let mut st = WorkerState::new(cfg.clone());
            st.tw_initial_done = true;
            assert!(!st.tw_needs_indices());
            assert!(st.current_init_done());

            cfg.show_market_indices = true;
            st.apply_command(WorkerCommand::UpdateConfig(cfg));
            assert!(st.tw_needs_indices());
            assert!(!st.current_init_done());
        }
    }

    #[test]
    fn inactive_market_holiday_probe_triggers_once_when_calendar_open() {
        // 啟動於美股／匯率分頁、台股行事曆顯示開盤但尚無 TradingPeriod：應觸發單次探針
        assert!(should_probe_inactive_market(
            false, true, false, false, None
        ));
        // 已是當前分頁：交由當前分頁既有邏輯探測，不重複打
        assert!(!should_probe_inactive_market(
            true, true, false, false, None
        ));
        // 已取得 TradingPeriod：不再背景探測
        assert!(!should_probe_inactive_market(
            false, true, true, false, None
        ));
        // 行事曆本就休市（例如夜間／週末）：不浪費請求
        assert!(!should_probe_inactive_market(
            false, false, false, false, None
        ));
        // 視窗最小化暫停：0 請求
        assert!(!should_probe_inactive_market(
            false, true, false, true, None
        ));
        // 剛探測失敗未滿 60 秒：節流不重複打
        assert!(!should_probe_inactive_market(
            false,
            true,
            false,
            false,
            Some(Instant::now())
        ));
    }

    #[test]
    fn current_init_done_requires_indices_when_enabled() {
        // TwOnly: 開啟大盤時須同時完成個股與大盤首次抓取
        let mut tw_cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            show_market_indices: true,
            ..Default::default()
        };
        let mut tw_st = WorkerState::new(tw_cfg.clone());
        tw_st.tw_initial_done = true;
        tw_st.tw_indices_initial_done = false;
        assert!(!tw_st.current_init_done());

        tw_st.tw_indices_initial_done = true;
        assert!(tw_st.current_init_done());

        tw_st.tw_indices_initial_done = false;
        tw_cfg.show_market_indices = false;
        assert!(tw_st.apply_command(WorkerCommand::UpdateConfig(tw_cfg)));
        assert!(tw_st.current_init_done());

        // UsOnly: 開啟大盤時須同時完成個股與大盤首次抓取
        let mut us_cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            show_market_indices: true,
            ..Default::default()
        };
        let mut us_st = WorkerState::new(us_cfg.clone());
        us_st.us_initial_done = true;
        us_st.us_indices_initial_done = false;
        assert!(!us_st.current_init_done());

        us_st.us_indices_initial_done = true;
        assert!(us_st.current_init_done());

        us_st.us_indices_initial_done = false;
        us_cfg.show_market_indices = false;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg)));
        assert!(us_st.current_init_done());

        // FxOnly: 不受大盤開關影響，僅看 fx_initial_done
        let fx_cfg = AppConfig {
            market_filter: MarketFilter::FxOnly,
            show_market_indices: true,
            ..Default::default()
        };
        let mut fx_st = WorkerState::new(fx_cfg);
        assert!(!fx_st.current_init_done());
        fx_st.fx_initial_done = true;
        assert!(fx_st.current_init_done());
    }

    #[test]
    fn manual_mode_indices_failure_avoids_busy_loop_and_resets_on_triggers() {
        use crate::config::RefreshMode;

        // 台股 Manual 模式：首次抓大盤失敗後，tw_indices_attempted 變為 true，
        // current_init_done() 為 true（可阻塞休眠不忙迴圈），但 tw_needs_indices() 仍為 true
        let mut tw_cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            show_market_indices: true,
            refresh_mode: RefreshMode::Manual,
            ..Default::default()
        };
        let mut tw_st = WorkerState::new(tw_cfg.clone());
        assert!(!tw_st.current_init_done());
        assert!(tw_st.should_poll(tw_st.current_init_done(), tw_st.last_tw_fetch, 0));

        tw_st.tw_initial_done = true;
        tw_st.tw_indices_initial_done = false;
        tw_st.tw_indices_attempted = true;
        tw_st.last_tw_fetch = Some(Instant::now());
        tw_st.tw_consecutive_errors = 1;
        assert!(tw_st.tw_needs_indices());
        assert!(tw_st.current_init_done());
        assert!(!tw_st.should_poll(
            tw_st.current_init_done(),
            tw_st.last_tw_fetch,
            tw_st.tw_consecutive_errors
        ));

        // 切至其他分頁再切回台股：因 tw_needs_indices() 為 true，須重置 attempted 並重試一次
        tw_cfg.market_filter = MarketFilter::FxOnly;
        assert!(tw_st.apply_command(WorkerCommand::UpdateConfig(tw_cfg.clone())));
        tw_cfg.market_filter = MarketFilter::TwOnly;
        assert!(tw_st.apply_command(WorkerCommand::UpdateConfig(tw_cfg.clone())));
        assert!(!tw_st.tw_indices_attempted);
        assert!(!tw_st.current_init_done());
        assert!(tw_st.should_poll(tw_st.current_init_done(), tw_st.last_tw_fetch, 0));

        // ForceRefresh 亦須重置 tw_indices_attempted
        tw_st.tw_initial_done = true;
        tw_st.tw_indices_attempted = true;
        assert!(tw_st.apply_command(WorkerCommand::ForceRefresh));
        assert!(!tw_st.tw_indices_attempted);
        assert!(!tw_st.current_init_done());

        // 美股 Manual 模式：首次抓大盤失敗後同樣進入阻塞休眠；自動輪詢模式逾時後仍可重試
        let mut us_cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            show_market_indices: true,
            refresh_mode: RefreshMode::Manual,
            ..Default::default()
        };
        let mut us_st = WorkerState::new(us_cfg.clone());
        us_st.us_initial_done = true;
        us_st.us_indices_initial_done = false;
        us_st.us_indices_attempted = true;
        us_st.last_us_fetch = Some(Instant::now());
        us_st.us_consecutive_errors = 1;
        assert!(us_st.us_needs_indices());
        assert!(us_st.current_init_done());
        assert!(!us_st.should_poll(
            us_st.current_init_done(),
            us_st.last_us_fetch,
            us_st.us_consecutive_errors
        ));

        // show_market_indices 由 false 切 true 須重置 attempted
        us_cfg.show_market_indices = false;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg.clone())));
        us_cfg.show_market_indices = true;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg.clone())));
        assert!(!us_st.us_indices_attempted);
        assert!(!us_st.current_init_done());

        // 自動輪詢模式下，即使 attempted = true，逾時後仍須繼續重試直到抓到大盤
        us_cfg.refresh_mode = RefreshMode::Balanced15s;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg)));
        us_st.us_initial_done = true;
        us_st.us_indices_attempted = true;
        us_st.last_us_fetch = Instant::now().checked_sub(Duration::from_secs(31));
        if us_st.last_us_fetch.is_some() {
            assert!(us_st.should_poll(us_st.current_init_done(), us_st.last_us_fetch, 1));
        }
    }

    #[test]
    fn switching_back_to_fx_after_10s_resets_fx_initial_done_in_manual_mode() {
        use crate::config::RefreshMode;

        let mut cfg = AppConfig {
            market_filter: MarketFilter::FxOnly,
            refresh_mode: RefreshMode::Manual,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.fx_initial_done = true;
        st.last_fx_fetch = Some(Instant::now());

        // 10 秒內切回：不重置 fx_initial_done
        cfg.market_filter = MarketFilter::TwOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        cfg.market_filter = MarketFilter::FxOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        assert!(st.fx_initial_done);
        assert!(st.current_init_done());

        // 超過 10 秒切回：必須重置 fx_initial_done 並立即允許刷新
        st.last_fx_fetch = Instant::now().checked_sub(Duration::from_secs(11));
        if st.last_fx_fetch.is_some() {
            st.fx_consecutive_errors = 2;
            cfg.market_filter = MarketFilter::TwOnly;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
            cfg.market_filter = MarketFilter::FxOnly;
            assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
            assert!(!st.fx_initial_done);
            assert!(st.last_fx_fetch.is_none());
            assert_eq!(st.fx_consecutive_errors, 0);
            assert!(!st.current_init_done());
            assert!(st.should_poll(st.current_init_done(), st.last_fx_fetch, 0));
        }
    }

    #[test]
    fn empty_watchlist_indices_failure_emits_error_or_updated_status() {
        let mut st = WorkerState::new(AppConfig::default());
        let (evt_tx, evt_rx) = mpsc::channel();
        st.last_emitted_status = Some(WorkerStatus::Updating);

        // 無具體 QuoteError 時送出 Updated 並更新 last_emitted_status，避免卡在 Updating
        st.emit_indices_fetch_failed(&evt_tx, None);
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updated))
        ));

        // 有具體 QuoteError 時送出 Error 事件
        st.last_emitted_status = Some(WorkerStatus::Updating);
        let err = QuoteError::new(crate::i18n::QuoteErrorKind::NetworkTimeout);
        st.emit_indices_fetch_failed(&evt_tx, Some(err));
        assert!(matches!(evt_rx.try_recv(), Ok(WorkerEvent::Error(_))));
    }

    fn make_test_quote(symbol: &str, market: Market, tp: Option<TradingPeriod>) -> QuoteData {
        QuoteData {
            symbol: symbol.into(),
            display_name: symbol.into(),
            market,
            price: 100.0,
            prev_close: 99.0,
            change: 1.0,
            change_percent: 1.01,
            open: Some(99.5),
            high: Some(101.0),
            low: Some(99.0),
            volume: Some(1000),
            updated_at: "12:00:00".into(),
            source: "Test",
            trading_period: tp,
            intraday_points: Vec::new(),
        }
    }

    #[test]
    fn apply_fetch_results_handle_success_failure_and_index_periods() {
        let (_cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let shutdown = AtomicBool::new(false);
        let wake = || {};
        let ctx = WorkerCtx {
            agent: build_agent(),
            cmd_rx: &cmd_rx,
            evt_tx: &evt_tx,
            shutdown: &shutdown,
            wake_ui: &wake,
        };
        let mut st = WorkerState::new(AppConfig::default());

        // 1. TW 成功（含 ^TWII period）：清除 tw_consecutive_errors 並回寫 tw_period
        st.tw_consecutive_errors = 3;
        let tw_tp = TradingPeriod {
            reg_start: 1_700_000_000,
            reg_end: 1_700_016_200,
            ..TradingPeriod::default()
        };
        let mut tw_quotes = HashMap::new();
        tw_quotes.insert("Tw:2330".into(), make_test_quote("2330", Market::Tw, None));
        let mut tw_idx = HashMap::new();
        tw_idx.insert(
            "^TWII".into(),
            make_test_quote("^TWII", Market::Tw, Some(tw_tp)),
        );
        apply_tw_fetch_result(&ctx, &mut st, Ok(tw_quotes), tw_idx, true, true);
        assert_eq!(st.tw_consecutive_errors, 0);
        assert!(st.tw_indices_attempted);
        assert!(st.tw_indices_initial_done);
        assert_eq!(st.tw_period, Some(tw_tp));
        assert!(st.last_tw_probe_utc.is_some());
        let evts: Vec<_> = evt_rx.try_iter().collect();
        assert!(
            evts.iter()
                .any(|e| matches!(e, WorkerEvent::MarketPeriods(_)))
        );
        assert!(
            evts.iter()
                .any(|e| matches!(e, WorkerEvent::IndicesUpdated(_)))
        );
        assert!(
            evts.iter()
                .any(|e| matches!(e, WorkerEvent::QuotesUpdated(_)))
        );
        assert!(
            evts.iter()
                .any(|e| matches!(e, WorkerEvent::Status(WorkerStatus::Updated)))
        );

        // 2. TW 失敗：遞增 tw_consecutive_errors 並發出 Error
        apply_tw_fetch_result(
            &ctx,
            &mut st,
            Err(QuoteError::new(crate::i18n::QuoteErrorKind::NetworkTimeout)),
            HashMap::new(),
            true,
            false,
        );
        assert_eq!(st.tw_consecutive_errors, 1);
        assert!(matches!(evt_rx.try_recv(), Ok(WorkerEvent::Error(_))));

        // 3. US 成功（含 ^GSPC period）：清除 us_consecutive_errors 並回寫 us_period
        st.us_consecutive_errors = 2;
        let us_tp = TradingPeriod {
            reg_start: 1_700_040_000,
            reg_end: 1_700_063_400,
            ..TradingPeriod::default()
        };
        let mut us_quotes = HashMap::new();
        us_quotes.insert("Us:NVDA".into(), make_test_quote("NVDA", Market::Us, None));
        let mut us_idx = HashMap::new();
        us_idx.insert(
            "^GSPC".into(),
            make_test_quote("^GSPC", Market::Us, Some(us_tp)),
        );
        apply_us_fetch_result(
            &ctx,
            &mut st,
            UsFetchOutcome {
                quotes: us_quotes,
                indices: us_idx,
                err: None,
                has_us: true,
                should_fetch_indices: true,
                periods_dirty: false,
            },
        );
        assert_eq!(st.us_consecutive_errors, 0);
        assert!(st.us_indices_attempted);
        assert!(st.us_indices_initial_done);
        assert!(st.last_us_indices_fetch.is_some());
        assert_eq!(st.us_period, Some(us_tp));
        let us_evts: Vec<_> = evt_rx.try_iter().collect();
        assert!(
            us_evts
                .iter()
                .any(|e| matches!(e, WorkerEvent::MarketPeriods(_)))
        );
        assert!(
            us_evts
                .iter()
                .any(|e| matches!(e, WorkerEvent::IndicesUpdated(_)))
        );
        assert!(
            us_evts
                .iter()
                .any(|e| matches!(e, WorkerEvent::QuotesUpdated(_)))
        );

        // 4. US 失敗：遞增 us_consecutive_errors 並發出 Error
        apply_us_fetch_result(
            &ctx,
            &mut st,
            UsFetchOutcome {
                quotes: HashMap::new(),
                indices: HashMap::new(),
                err: Some(QuoteError::new(crate::i18n::QuoteErrorKind::NetworkConnect)),
                has_us: true,
                should_fetch_indices: false,
                periods_dirty: false,
            },
        );
        assert_eq!(st.us_consecutive_errors, 1);
        assert!(matches!(evt_rx.try_recv(), Ok(WorkerEvent::Error(_))));

        // 5. FX 成功與失敗
        st.fx_consecutive_errors = 4;
        let mut fx_map = HashMap::new();
        fx_map.insert(
            "USD/TWD".into(),
            FxQuoteData {
                key: "USD/TWD".into(),
                rate: 32.5,
                prev_close: 32.4,
                change: 0.1,
                change_percent: 0.31,
                updated_at: "12:00:00".into(),
            },
        );
        apply_fx_fetch_result(&ctx, &mut st, fx_map, None);
        assert_eq!(st.fx_consecutive_errors, 0);
        let fx_evts: Vec<_> = evt_rx.try_iter().collect();
        assert!(
            fx_evts
                .iter()
                .any(|e| matches!(e, WorkerEvent::FxUpdated(_)))
        );

        apply_fx_fetch_result(
            &ctx,
            &mut st,
            HashMap::new(),
            Some(QuoteError::new(crate::i18n::QuoteErrorKind::NetworkTimeout)),
        );
        assert_eq!(st.fx_consecutive_errors, 1);
        assert!(matches!(evt_rx.try_recv(), Ok(WorkerEvent::Error(_))));
    }

    #[test]
    fn update_config_resets_only_the_market_whose_watchlist_changed() {
        let base_cfg = AppConfig::default();
        let mut st = WorkerState::new(base_cfg.clone());
        let mark_all_done = |s: &mut WorkerState| {
            s.tw_initial_done = true;
            s.tw_indices_attempted = true;
            s.tw_consecutive_errors = 2;
            s.us_initial_done = true;
            s.us_indices_attempted = true;
            s.us_consecutive_errors = 3;
            s.fx_initial_done = true;
            s.fx_consecutive_errors = 4;
        };

        // 1. 僅新增台股標的 -> 僅重設 TW，US/FX 保持不變
        mark_all_done(&mut st);
        let mut cfg_tw = base_cfg.clone();
        cfg_tw.watchlist.push(StockItem {
            symbol: "2454".into(),
            name: "聯發科".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        });
        st.update_config(cfg_tw.clone());
        assert!(!st.tw_initial_done);
        assert!(!st.tw_indices_attempted);
        assert_eq!(st.tw_consecutive_errors, 0);
        assert!(st.us_initial_done);
        assert!(st.us_indices_attempted);
        assert_eq!(st.us_consecutive_errors, 3);
        assert!(st.fx_initial_done);
        assert_eq!(st.fx_consecutive_errors, 4);

        // 2. 僅移除美股標的 -> 僅重設 US，TW/FX 保持不變
        mark_all_done(&mut st);
        let mut cfg_us = cfg_tw;
        cfg_us.watchlist.retain(|s| s.symbol != "NVDA");
        st.update_config(cfg_us.clone());
        assert!(st.tw_initial_done);
        assert!(st.tw_indices_attempted);
        assert_eq!(st.tw_consecutive_errors, 2);
        assert!(!st.us_initial_done);
        assert!(!st.us_indices_attempted);
        assert_eq!(st.us_consecutive_errors, 0);
        assert!(st.fx_initial_done);
        assert_eq!(st.fx_consecutive_errors, 4);

        // 3. 僅變動外匯清單 -> 僅重設 FX，TW/US 保持不變
        mark_all_done(&mut st);
        let mut cfg_fx = cfg_us;
        cfg_fx.fx_watchlist.push(FxPair::new("EUR", "TWD"));
        st.update_config(cfg_fx);
        assert!(st.tw_initial_done);
        assert_eq!(st.tw_consecutive_errors, 2);
        assert!(st.us_initial_done);
        assert_eq!(st.us_consecutive_errors, 3);
        assert!(!st.fx_initial_done);
        assert_eq!(st.fx_consecutive_errors, 0);
    }

    #[test]
    fn emit_updated_if_changed_and_drain_pending_channel_disconnect() {
        let mut st = WorkerState::new(AppConfig::default());
        let (evt_tx, evt_rx) = mpsc::channel();
        let wakes = std::sync::atomic::AtomicUsize::new(0);
        let wake = || {
            wakes.fetch_add(1, Ordering::Relaxed);
        };

        // 連續呼叫 emit_updated_if_changed 僅送出一次
        st.emit_updated_if_changed(&evt_tx, &wake);
        st.emit_updated_if_changed(&evt_tx, &wake);
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        assert_eq!(evt_rx.try_iter().count(), 1);

        st.emit_updating(&evt_tx, &wake);
        st.emit_updated_if_changed(&evt_tx, &wake);
        assert_eq!(wakes.load(Ordering::Relaxed), 3);
        assert_eq!(evt_rx.try_iter().count(), 2);

        // drain_pending: 正常清空佇列後回傳 true；通道斷線時設定 shutdown 並回傳 false
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let shutdown = AtomicBool::new(false);
        cmd_tx.send(WorkerCommand::SetMinimized(true)).unwrap();
        assert!(st.drain_pending(&cmd_rx, &shutdown));
        assert!(st.minimized);
        assert!(!shutdown.load(Ordering::Acquire));

        drop(cmd_tx);
        assert!(!st.drain_pending(&cmd_rx, &shutdown));
        assert!(shutdown.load(Ordering::Acquire));
    }

    #[test]
    fn m1_switch_back_within_10s_settles_updating_status_for_all_tabs() {
        use crate::config::RefreshMode;

        let (_cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let shutdown = AtomicBool::new(false);
        let wakes = std::sync::atomic::AtomicUsize::new(0);
        let wake = || {
            wakes.fetch_add(1, Ordering::Relaxed);
        };
        let ctx = WorkerCtx {
            agent: build_agent(),
            cmd_rx: &cmd_rx,
            evt_tx: &evt_tx,
            shutdown: &shutdown,
            wake_ui: &wake,
        };

        let now_ts = Utc::now().timestamp();
        let closed_tp = TradingPeriod {
            reg_start: now_ts - 7200,
            reg_end: now_ts - 3600,
            ..TradingPeriod::default()
        };
        let open_tp = TradingPeriod {
            reg_start: now_ts - 600,
            reg_end: now_ts + 3600,
            ..TradingPeriod::default()
        };

        let mut cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            refresh_mode: RefreshMode::Manual,
            smart_market_hours: true,
            show_market_indices: false,
            watchlist: vec![
                StockItem {
                    symbol: "2330".into(),
                    name: "台積電".into(),
                    market: Market::Tw,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "NVDA".into(),
                    name: "NVIDIA".into(),
                    market: Market::Us,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
            ],
            fx_watchlist: vec![FxPair::new("USD", "TWD")],
            ..Default::default()
        };

        let mut st = WorkerState::new(cfg.clone());
        st.tw_initial_done = true;
        st.last_tw_fetch = Some(Instant::now());
        st.tw_period = Some(closed_tp);
        st.last_tw_probe_utc = Some(now_ts);
        st.last_emitted_status = Some(WorkerStatus::IdleClosed);

        // 切至美股分頁後觸發 Updating，接著於 10 秒內切回台股（不重置 tw_initial_done）
        cfg.market_filter = MarketFilter::UsOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        st.emit_updating(&evt_tx, &wake);
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updating))
        ));

        cfg.market_filter = MarketFilter::TwOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        assert!(st.tw_initial_done);
        assert!(st.last_emitted_status.is_none());

        // 台股休市 + smart_market_hours + 有自選：應補發 IdleClosed 避免卡在 Updating
        assert!(matches!(
            poll_tw_market(&ctx, &mut st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::IdleClosed));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::IdleClosed))
        ));

        // 已有收斂狀態時不再重複發送
        let wake_before = wakes.load(Ordering::Relaxed);
        assert!(matches!(
            poll_tw_market(&ctx, &mut st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(wakes.load(Ordering::Relaxed), wake_before);
        assert!(evt_rx.try_recv().is_err());

        // 台股開盤時應補發 Updated
        st.tw_period = Some(open_tp);
        st.last_emitted_status = None;
        assert!(matches!(
            poll_tw_market(&ctx, &mut st, true),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updated))
        ));

        // 台股休市但關閉智慧省電時應補發 Updated
        st.tw_period = Some(closed_tp);
        st.config.smart_market_hours = false;
        st.last_emitted_status = None;
        assert!(matches!(
            poll_tw_market(&ctx, &mut st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updated))
        ));

        // 美股分頁：10 秒內切回，休市時補發 IdleClosed、開盤時補發 Updated
        st.config.smart_market_hours = true;
        st.us_initial_done = true;
        st.last_us_fetch = Some(Instant::now());
        st.us_period = Some(closed_tp);
        st.last_us_probe_utc = Some(now_ts);
        cfg.market_filter = MarketFilter::UsOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg.clone())));
        assert!(st.us_initial_done);
        assert!(st.last_emitted_status.is_none());
        assert!(matches!(
            poll_us_market(&ctx, &mut st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::IdleClosed));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::IdleClosed))
        ));

        st.us_period = Some(open_tp);
        st.last_emitted_status = None;
        assert!(matches!(
            poll_us_market(&ctx, &mut st, true),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updated))
        ));

        // 外匯分頁：10 秒內切回時補發 Updated
        st.fx_initial_done = true;
        st.last_fx_fetch = Some(Instant::now());
        cfg.market_filter = MarketFilter::FxOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
        assert!(st.fx_initial_done);
        assert!(st.last_emitted_status.is_none());
        assert!(matches!(
            poll_fx_market(&ctx, &mut st),
            ControlFlow::Continue(())
        ));
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::Updated))
        ));
        assert!(evt_rx.try_recv().is_err());
    }

    #[test]
    fn m3_indices_failure_after_attempt_respects_smart_market_hours_when_closed() {
        use crate::config::RefreshMode;

        let (_cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<WorkerEvent>();
        let shutdown = AtomicBool::new(false);
        let wake = || {};
        let ctx = WorkerCtx {
            agent: build_agent(),
            cmd_rx: &cmd_rx,
            evt_tx: &evt_tx,
            shutdown: &shutdown,
            wake_ui: &wake,
        };

        let now_ts = Utc::now().timestamp();
        let closed_tp = TradingPeriod {
            reg_start: now_ts - 7200,
            reg_end: now_ts - 3600,
            ..TradingPeriod::default()
        };

        // 1. 台股：個股成功但大盤指數全敗（tw_indices_attempted = true, tw_indices_initial_done = false）
        let tw_cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            refresh_mode: RefreshMode::Balanced15s,
            smart_market_hours: true,
            show_market_indices: true,
            watchlist: vec![StockItem {
                symbol: "2330".into(),
                name: "台積電".into(),
                market: Market::Tw,
                shares: 0.0,
                avg_cost: 0.0,
            }],
            ..Default::default()
        };
        let mut tw_st = WorkerState::new(tw_cfg);
        tw_st.tw_initial_done = true;
        assert!(tw_st.force_market_poll(Market::Tw));

        tw_st.tw_indices_initial_done = false;
        tw_st.tw_indices_attempted = true;
        tw_st.tw_consecutive_errors = 0;
        tw_st.last_tw_fetch = None;
        tw_st.tw_period = Some(closed_tp);
        tw_st.last_tw_probe = Some(Instant::now());
        tw_st.last_tw_probe_utc = Some(now_ts);
        assert!(!tw_st.force_market_poll(Market::Tw));

        assert!(matches!(
            poll_tw_market(&ctx, &mut tw_st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(tw_st.last_emitted_status, Some(WorkerStatus::IdleClosed));
        assert!(tw_st.last_tw_fetch.is_some());
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::IdleClosed))
        ));
        assert!(evt_rx.try_recv().is_err());

        // ForceRefresh 應重置 attempted 並允許重試
        assert!(tw_st.apply_command(WorkerCommand::ForceRefresh));
        assert!(!tw_st.tw_indices_attempted);
        assert!(tw_st.force_market_poll(Market::Tw));

        // 2. 美股：個股成功但大盤指數全敗（us_indices_attempted = true, us_indices_initial_done = false）
        let mut us_cfg = AppConfig {
            market_filter: MarketFilter::UsOnly,
            refresh_mode: RefreshMode::Balanced15s,
            smart_market_hours: true,
            show_market_indices: true,
            watchlist: vec![StockItem {
                symbol: "NVDA".into(),
                name: "NVIDIA".into(),
                market: Market::Us,
                shares: 0.0,
                avg_cost: 0.0,
            }],
            ..Default::default()
        };
        let mut us_st = WorkerState::new(us_cfg.clone());
        us_st.us_initial_done = true;
        assert!(us_st.force_market_poll(Market::Us));

        us_st.us_indices_initial_done = false;
        us_st.us_indices_attempted = true;
        us_st.us_consecutive_errors = 0;
        us_st.last_us_fetch = None;
        us_st.us_period = Some(closed_tp);
        us_st.last_us_probe = Some(Instant::now());
        us_st.last_us_probe_utc = Some(now_ts);
        assert!(!us_st.force_market_poll(Market::Us));

        assert!(matches!(
            poll_us_market(&ctx, &mut us_st, false),
            ControlFlow::Continue(())
        ));
        assert_eq!(us_st.last_emitted_status, Some(WorkerStatus::IdleClosed));
        assert!(us_st.last_us_fetch.is_some());
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Status(WorkerStatus::IdleClosed))
        ));
        assert!(evt_rx.try_recv().is_err());

        // 重切大盤開關應重置 attempted 並允許重試
        us_cfg.show_market_indices = false;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg.clone())));
        us_cfg.show_market_indices = true;
        assert!(us_st.apply_command(WorkerCommand::UpdateConfig(us_cfg)));
        assert!(!us_st.us_indices_attempted);
        assert!(us_st.force_market_poll(Market::Us));

        // 關閉智慧省電時仍強制輪詢
        us_st.us_initial_done = true;
        us_st.us_indices_attempted = true;
        us_st.config.smart_market_hours = false;
        assert!(us_st.force_market_poll(Market::Us));
    }

    #[test]
    fn probe_interval_uses_short_retry_after_failure_even_when_closed_period_recent() {
        let now_ts = 1_700_000_000;
        assert_eq!(
            probe_interval_for(true, Some(now_ts - 60), true, now_ts),
            Duration::from_secs(30)
        );
        assert_eq!(
            probe_interval_for(false, None, true, now_ts),
            Duration::from_secs(30)
        );
        assert_eq!(
            probe_interval_for(true, Some(now_ts - 60), false, now_ts),
            Duration::from_secs(900)
        );
    }

    #[test]
    fn power_resume_resets_probes_errors_and_marks_agent_and_markets_for_refresh() {
        let mut st = WorkerState::new(AppConfig::default());
        st.config_gen = 4;
        st.last_emitted_status = Some(WorkerStatus::IdleClosed);
        st.last_tw_probe = Some(Instant::now());
        st.last_us_probe = Some(Instant::now());
        st.tw_probe_failed = true;
        st.us_probe_failed = true;
        st.tw_initial_done = true;
        st.tw_indices_initial_done = true;
        st.tw_indices_attempted = true;
        st.last_tw_fetch = Some(Instant::now());
        st.tw_consecutive_errors = 3;
        st.us_initial_done = true;
        st.us_indices_initial_done = true;
        st.us_indices_attempted = true;
        st.last_us_fetch = Some(Instant::now());
        st.last_us_indices_fetch = Some(Instant::now());
        st.us_consecutive_errors = 2;
        st.fx_initial_done = true;
        st.last_fx_fetch = Some(Instant::now());
        st.fx_consecutive_errors = 4;

        assert!(st.apply_command(WorkerCommand::PowerResume));
        assert_eq!(st.config_gen, 5);
        assert_eq!(st.last_emitted_status, None);
        assert!(st.agent_reset_needed);
        assert!(st.last_tw_probe.is_none());
        assert!(st.last_us_probe.is_none());
        assert!(!st.tw_probe_failed);
        assert!(!st.us_probe_failed);
        assert!(!st.tw_initial_done);
        assert!(!st.tw_indices_initial_done);
        assert!(!st.tw_indices_attempted);
        assert!(st.last_tw_fetch.is_none());
        assert_eq!(st.tw_consecutive_errors, 0);
        assert!(!st.us_initial_done);
        assert!(!st.us_indices_initial_done);
        assert!(!st.us_indices_attempted);
        assert!(st.last_us_fetch.is_none());
        assert!(st.last_us_indices_fetch.is_none());
        assert_eq!(st.us_consecutive_errors, 0);
        assert!(!st.fx_initial_done);
        assert!(st.last_fx_fetch.is_none());
        assert_eq!(st.fx_consecutive_errors, 0);
    }

    #[test]
    fn force_refresh_clears_active_market_probe_cooldown() {
        let mut cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg.clone());
        st.last_tw_probe = Some(Instant::now());
        st.tw_probe_failed = true;
        st.last_us_probe = Some(Instant::now());
        st.us_probe_failed = true;

        assert!(st.apply_command(WorkerCommand::ForceRefresh));
        assert!(st.last_tw_probe.is_none());
        assert!(!st.tw_probe_failed);
        assert!(st.last_us_probe.is_some());
        assert!(st.us_probe_failed);

        cfg.market_filter = MarketFilter::UsOnly;
        assert!(st.apply_command(WorkerCommand::UpdateConfig(cfg)));
        assert!(st.apply_command(WorkerCommand::ForceRefresh));
        assert!(st.last_us_probe.is_none());
        assert!(!st.us_probe_failed);
    }

    #[test]
    fn network_outage_backoff_and_recovery_clears_error_state() {
        use crate::i18n::QuoteErrorKind;

        let cfg = AppConfig {
            market_filter: MarketFilter::TwOnly,
            ..Default::default()
        };
        let mut st = WorkerState::new(cfg);
        let (_cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let shutdown = AtomicBool::new(false);
        let wake_ui = || {};
        let ctx = WorkerCtx {
            agent: build_agent(),
            cmd_rx: &cmd_rx,
            evt_tx: &evt_tx,
            shutdown: &shutdown,
            wake_ui: &wake_ui,
        };

        // 1. 模擬連續兩次網路中斷（NetworkTimeout / NetworkConnect）
        apply_tw_fetch_result(
            &ctx,
            &mut st,
            Err(QuoteError::new(QuoteErrorKind::NetworkTimeout)),
            HashMap::new(),
            true,
            false,
        );
        assert_eq!(st.tw_consecutive_errors, 1);
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Error(e)) if e.kind == QuoteErrorKind::NetworkTimeout
        ));

        apply_tw_fetch_result(
            &ctx,
            &mut st,
            Err(QuoteError::new(QuoteErrorKind::NetworkConnect)),
            HashMap::new(),
            true,
            false,
        );
        assert_eq!(st.tw_consecutive_errors, 2);
        assert_eq!(
            effective_interval(30, st.tw_consecutive_errors),
            Duration::from_secs(120)
        );
        assert!(matches!(
            evt_rx.try_recv(),
            Ok(WorkerEvent::Error(e)) if e.kind == QuoteErrorKind::NetworkConnect
        ));

        // 2. 模擬網路恢復並成功抓回報價 -> 連續錯誤歸零、送出 QuotesUpdated 與 Status(Updated)
        let mut recovered = HashMap::new();
        recovered.insert(
            "TW:2330".to_string(),
            QuoteData {
                symbol: "2330".into(),
                display_name: "台積電".into(),
                market: Market::Tw,
                price: 1000.0,
                prev_close: 990.0,
                change: 10.0,
                change_percent: 1.01,
                open: Some(995.0),
                high: Some(1005.0),
                low: Some(992.0),
                volume: Some(12345),
                updated_at: "12:00:00".into(),
                source: "Mock",
                trading_period: None,
                intraday_points: Vec::new(),
            },
        );
        apply_tw_fetch_result(&ctx, &mut st, Ok(recovered), HashMap::new(), true, false);
        assert_eq!(st.tw_consecutive_errors, 0);
        assert_eq!(st.last_emitted_status, Some(WorkerStatus::Updated));
        let mut saw_quotes = false;
        let mut saw_updated = false;
        while let Ok(evt) = evt_rx.try_recv() {
            match evt {
                WorkerEvent::QuotesUpdated(m) if m.contains_key("TW:2330") => saw_quotes = true,
                WorkerEvent::Status(WorkerStatus::Updated) => saw_updated = true,
                _ => {}
            }
        }
        assert!(saw_quotes, "network recovery must emit QuotesUpdated");
        assert!(saw_updated, "network recovery must emit Status(Updated)");
    }
}
