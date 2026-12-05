//! 背景報價輪詢執行緒
//! 負責依照使用者設定的刷新頻率、雙市場開盤時段感知與視窗最小化狀態，
//! 在背景批次抓取台股與美股報價，並在有新資料時透過 Win32 `PostMessageW` 喚醒主視窗重繪。

use crate::config::{AppConfig, FxPair, Market, MarketFilter, StockItem};
use crate::market_hours::{
    TradingPeriod, UsPhase, current_market_status, is_fx_market_open, resolve_tw_open,
    resolve_us_phase,
};
use crate::quote::{
    FxQuoteData, QuoteData, build_agent, fetch_fx_quotes_with_cancel,
    fetch_market_trading_period, fetch_tw_batch_with_cancel, fetch_us_quotes_with_cancel,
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
    Error(String),
}

/// 判斷距上次時間點是否已達到指定間隔；`None` 代表尚未執行過或已要求立即刷新（完全避免 Windows 開機未滿 1 小時 `Instant` 減法溢位）
fn is_elapsed(last: Option<Instant>, required: Duration) -> bool {
    last.map_or(true, |t| t.elapsed() >= required)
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

#[derive(Clone)]
pub struct WorkerCommandSender {
    inner: Sender<WorkerCommand>,
    shutdown: Arc<AtomicBool>,
}

impl WorkerCommandSender {
    pub fn send(&self, cmd: WorkerCommand) -> Result<(), mpsc::SendError<WorkerCommand>> {
        if matches!(cmd, WorkerCommand::Shutdown) {
            self.shutdown.store(true, Ordering::Release);
        }
        self.inner.send(cmd)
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
            let mut config = initial_config;
            let mut minimized = false;
            let mut tw_initial_done = false;
            let mut us_initial_done = false;
            let mut fx_initial_done = false;
            let mut tw_consecutive_errors: u32 = 0;
            let mut us_consecutive_errors: u32 = 0;
            let mut fx_consecutive_errors: u32 = 0;
            let mut last_tw_fetch: Option<Instant> = None;
            let mut last_us_fetch: Option<Instant> = None;
            let mut last_fx_fetch: Option<Instant> = None;
            let mut tw_period: Option<TradingPeriod> = None;
            let mut us_period: Option<TradingPeriod> = None;
            let mut last_tw_probe: Option<Instant> = None;
            let mut last_us_probe: Option<Instant> = None;

            loop {
                if shutdown_worker.load(Ordering::Acquire) {
                    break;
                }

                let status = current_market_status(config.include_us_extended);
                let interval_secs = config.refresh_mode.interval_secs();

                let should_poll = |init_done: bool, last_t: Option<Instant>, errs: u32| -> bool {
                    if !init_done {
                        true
                    } else if minimized && config.pause_when_minimized {
                        false
                    } else if let Some(base_secs) = interval_secs {
                        is_elapsed(last_t, effective_interval(base_secs, errs))
                    } else {
                        false
                    }
                };

                match config.market_filter {
                    MarketFilter::TwOnly => {
                        if should_poll(tw_initial_done, last_tw_fetch, tw_consecutive_errors) {
                            let now_utc = Utc::now();
                            let now_ts = now_utc.timestamp();
                            let mut periods_dirty = false;
                            if (!tw_initial_done || status.tw_open)
                                && !tw_period
                                    .is_some_and(|tp| !tp.is_stale(now_ts) && tp.is_tw_open(now_ts))
                                && is_elapsed(last_tw_probe, Duration::from_secs(60))
                            {
                                last_tw_probe = Some(Instant::now());
                                if let Some(tp) = fetch_market_trading_period(&agent, "^TWII") {
                                    if tw_period != Some(tp) {
                                        tw_period = Some(tp);
                                        periods_dirty = true;
                                    }
                                }
                                if shutdown_worker.load(Ordering::Acquire) {
                                    break;
                                }
                            }
                            let tw_open_now = resolve_tw_open(tw_period, now_utc);
                            let force_tw = !tw_initial_done || !config.smart_market_hours;
                            let tw_items: Vec<&StockItem> = config
                                .watchlist
                                .iter()
                                .filter(|s| s.market == Market::Tw)
                                .collect();

                            if periods_dirty {
                                let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                    tw: tw_period,
                                    us: us_period,
                                });
                            }

                            if tw_items.is_empty() {
                                let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                wake_ui();
                            } else if !force_tw && !tw_open_now {
                                let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::IdleClosed));
                                wake_ui();
                            } else {
                                let res = fetch_tw_batch_with_cancel(
                                    &agent,
                                    &tw_items,
                                    &shutdown_worker,
                                );
                                if shutdown_worker.load(Ordering::Acquire) {
                                    break;
                                }
                                match res {
                                    Ok(map) => {
                                        tw_consecutive_errors = 0;
                                        if !map.is_empty() {
                                            let _ = evt_tx.send(WorkerEvent::QuotesUpdated(map));
                                        }
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                    Err(e) => {
                                        tw_consecutive_errors =
                                            tw_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    }
                                }
                                wake_ui();
                            }
                            tw_initial_done = true;
                            last_tw_fetch = Some(Instant::now());
                        }
                    }
                    MarketFilter::UsOnly => {
                        if should_poll(us_initial_done, last_us_fetch, us_consecutive_errors) {
                            let now_utc = Utc::now();
                            let now_ts = now_utc.timestamp();
                            let mut periods_dirty = false;
                            if (!us_initial_done || status.us_open)
                                && !us_period.is_some_and(|tp| {
                                    !tp.is_stale(now_ts)
                                        && tp.is_us_open(now_ts, config.include_us_extended)
                                })
                                && is_elapsed(last_us_probe, Duration::from_secs(60))
                            {
                                last_us_probe = Some(Instant::now());
                                if let Some(tp) = fetch_market_trading_period(&agent, "^GSPC") {
                                    if us_period != Some(tp) {
                                        us_period = Some(tp);
                                        periods_dirty = true;
                                    }
                                }
                                if shutdown_worker.load(Ordering::Acquire) {
                                    break;
                                }
                            }
                            let us_open_now =
                                resolve_us_phase(us_period, now_utc, config.include_us_extended)
                                    != UsPhase::Closed;
                            let force_us = !us_initial_done || !config.smart_market_hours;
                            let us_items: Vec<&StockItem> = config
                                .watchlist
                                .iter()
                                .filter(|s| s.market == Market::Us)
                                .collect();

                            if us_items.is_empty() || (!force_us && !us_open_now) {
                                if periods_dirty {
                                    let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                        tw: tw_period,
                                        us: us_period,
                                    });
                                }
                                let st = if us_items.is_empty() {
                                    WorkerStatus::Updated
                                } else {
                                    WorkerStatus::IdleClosed
                                };
                                let _ = evt_tx.send(WorkerEvent::Status(st));
                                wake_ui();
                            } else {
                                let (map, err) = fetch_us_quotes_with_cancel(
                                    &agent,
                                    &us_items,
                                    config.include_us_extended,
                                    &shutdown_worker,
                                );
                                if shutdown_worker.load(Ordering::Acquire) {
                                    break;
                                }
                                for q in map.values() {
                                    if let Some(tp) = q.trading_period {
                                        if us_period != Some(tp) {
                                            us_period = Some(tp);
                                            periods_dirty = true;
                                        }
                                        break;
                                    }
                                }
                                if periods_dirty {
                                    let _ = evt_tx.send(WorkerEvent::MarketPeriods {
                                        tw: tw_period,
                                        us: us_period,
                                    });
                                }
                                if map.is_empty() {
                                    if let Some(e) = err {
                                        us_consecutive_errors =
                                            us_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    } else {
                                        us_consecutive_errors = 0;
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                } else {
                                    us_consecutive_errors = 0;
                                    let _ = evt_tx.send(WorkerEvent::QuotesUpdated(map));
                                    let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                }
                                wake_ui();
                            }
                            us_initial_done = true;
                            last_us_fetch = Some(Instant::now());
                        }
                    }
                    MarketFilter::FxOnly => {
                        if should_poll(fx_initial_done, last_fx_fetch, fx_consecutive_errors) {
                            let force_fx = !fx_initial_done || !config.smart_market_hours;
                            if config.fx_watchlist.is_empty() {
                                let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                wake_ui();
                            } else if !force_fx && !is_fx_market_open() {
                                let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::IdleClosed));
                                wake_ui();
                            } else {
                                let (fx_map, fx_err) = fetch_fx_quotes_with_cancel(
                                    &agent,
                                    &config.fx_watchlist,
                                    &shutdown_worker,
                                );
                                if shutdown_worker.load(Ordering::Acquire) {
                                    break;
                                }

                                if fx_map.is_empty() {
                                    if let Some(e) = fx_err {
                                        fx_consecutive_errors =
                                            fx_consecutive_errors.saturating_add(1);
                                        let _ = evt_tx.send(WorkerEvent::Error(e));
                                    } else {
                                        fx_consecutive_errors = 0;
                                        let _ =
                                            evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                    }
                                } else {
                                    fx_consecutive_errors = 0;
                                    let _ = evt_tx.send(WorkerEvent::FxUpdated(fx_map));
                                    let _ = evt_tx.send(WorkerEvent::Status(WorkerStatus::Updated));
                                }
                                wake_ui();
                            }
                            fx_initial_done = true;
                            last_fx_fetch = Some(Instant::now());
                        }
                    }
                }

                let current_init_done = match config.market_filter {
                    MarketFilter::TwOnly => tw_initial_done,
                    MarketFilter::UsOnly => us_initial_done,
                    MarketFilter::FxOnly => fx_initial_done,
                };
                let should_block = (minimized && config.pause_when_minimized)
                    || (interval_secs.is_none() && current_init_done);

                let cmd_res = if should_block {
                    cmd_rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else if let Some(base_secs) = interval_secs {
                    let (last_t, errs) = match config.market_filter {
                        MarketFilter::TwOnly => (last_tw_fetch, tw_consecutive_errors),
                        MarketFilter::UsOnly => (last_us_fetch, us_consecutive_errors),
                        MarketFilter::FxOnly => (last_fx_fetch, fx_consecutive_errors),
                    };
                    let wait = remaining_wait(last_t, effective_interval(base_secs, errs));
                    cmd_rx.recv_timeout(wait)
                } else {
                    cmd_rx.recv_timeout(Duration::from_millis(50))
                };

                match cmd_res {
                    Ok(WorkerCommand::UpdateConfig(new_cfg)) => {
                        let tw_changed = market_key_set(&new_cfg.watchlist, Market::Tw)
                            != market_key_set(&config.watchlist, Market::Tw);
                        let us_changed = market_key_set(&new_cfg.watchlist, Market::Us)
                            != market_key_set(&config.watchlist, Market::Us);
                        let fx_changed =
                            fx_key_set(&new_cfg.fx_watchlist) != fx_key_set(&config.fx_watchlist);
                        let tab_changed = new_cfg.market_filter != config.market_filter;
                        let schedule_changed = new_cfg.refresh_mode != config.refresh_mode
                            || new_cfg.smart_market_hours != config.smart_market_hours
                            || new_cfg.include_us_extended != config.include_us_extended;
                        config = new_cfg;

                        if tw_changed {
                            tw_initial_done = false;
                            tw_consecutive_errors = 0;
                        }
                        if us_changed {
                            us_initial_done = false;
                            us_consecutive_errors = 0;
                        }
                        if fx_changed {
                            fx_initial_done = false;
                            fx_consecutive_errors = 0;
                        }
                        if tab_changed {
                            // 切換分頁時，若目標分頁尚未抓過或距上次超過 10 秒，立即刷新該分頁
                            match config.market_filter {
                                MarketFilter::TwOnly
                                    if !tw_initial_done
                                        || is_elapsed(last_tw_fetch, Duration::from_secs(10)) =>
                                {
                                    last_tw_fetch = None;
                                    tw_consecutive_errors = 0;
                                }
                                MarketFilter::UsOnly
                                    if !us_initial_done
                                        || is_elapsed(last_us_fetch, Duration::from_secs(10)) =>
                                {
                                    last_us_fetch = None;
                                    us_consecutive_errors = 0;
                                }
                                MarketFilter::FxOnly
                                    if !fx_initial_done
                                        || is_elapsed(last_fx_fetch, Duration::from_secs(10)) =>
                                {
                                    last_fx_fetch = None;
                                    fx_consecutive_errors = 0;
                                }
                                _ => {}
                            }
                        }
                        if schedule_changed {
                            // 刷新設定變更後立即輪詢目前分頁並重設退避
                            last_tw_fetch = None;
                            last_us_fetch = None;
                            last_fx_fetch = None;
                            tw_consecutive_errors = 0;
                            us_consecutive_errors = 0;
                            fx_consecutive_errors = 0;
                        }
                    }
                    Ok(WorkerCommand::ForceRefresh) => match config.market_filter {
                        MarketFilter::TwOnly => {
                            tw_initial_done = false;
                            tw_consecutive_errors = 0;
                        }
                        MarketFilter::UsOnly => {
                            us_initial_done = false;
                            us_consecutive_errors = 0;
                        }
                        MarketFilter::FxOnly => {
                            fx_initial_done = false;
                            fx_consecutive_errors = 0;
                        }
                    },
                    Ok(WorkerCommand::SetMinimized(is_min)) => {
                        minimized = is_min;
                    }
                    Ok(WorkerCommand::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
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
            StockItem { symbol: "2330".into(), name: "2330".into(), market: Market::Tw, shares: 0.0, avg_cost: 0.0 },
            StockItem { symbol: "0050".into(), name: "0050".into(), market: Market::Tw, shares: 0.0, avg_cost: 0.0 },
        ];
        // 重新排序、補上中文名與修改持股數，不應被視為市場標的異動
        let b = vec![
            StockItem { symbol: "0050".into(), name: "元大台灣50".into(), market: Market::Tw, shares: 1000.0, avg_cost: 180.0 },
            StockItem { symbol: "2330".into(), name: "台積電".into(), market: Market::Tw, shares: 500.0, avg_cost: 900.0 },
        ];
        assert_eq!(market_key_set(&a, Market::Tw), market_key_set(&b, Market::Tw));

        let fx1 = vec![FxPair::new("USD", "TWD"), FxPair::new("JPY", "TWD")];
        let fx2 = vec![FxPair::new("JPY", "TWD"), FxPair::new("USD", "TWD")];
        assert_eq!(fx_key_set(&fx1), fx_key_set(&fx2));
    }
}
