//! 台股與美股開盤時段偵測模組
//! 用於智慧省電：非開盤時段自動停止背景輪詢，減少網路喚醒與電力消耗。

use crate::config::Market;
use chrono::{Datelike, FixedOffset, Timelike, Utc, Weekday};

/// 全專案統一之市場交易階段（台股與美股共用單一型別）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarketPhase {
    Open,
    Extended,
    Closed,
}

impl MarketPhase {
    pub fn is_open(self) -> bool {
        !matches!(self, MarketPhase::Closed)
    }
}

/// 雙市場權威交易時段快取快照（含最近一次向 Yahoo 探測的時間戳，供主視窗／Worker／詳情視窗共用）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarketPeriodSnapshot {
    pub tw: Option<TradingPeriod>,
    pub tw_fetched_utc: Option<i64>,
    pub us: Option<TradingPeriod>,
    pub us_fetched_utc: Option<i64>,
}

impl MarketPeriodSnapshot {
    /// 依快照與探測時間戳取得指定市場目前的統一交易階段
    pub fn phase_for(
        self,
        market: Market,
        include_us_extended: bool,
        now_utc: chrono::DateTime<Utc>,
    ) -> MarketPhase {
        match market {
            Market::Tw => {
                resolve_market_phase(market, self.tw, self.tw_fetched_utc, false, now_utc)
            }
            Market::Us => resolve_market_phase(
                market,
                self.us,
                self.us_fetched_utc,
                include_us_extended,
                now_utc,
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsPhase {
    Regular,
    Extended,
    Closed,
}

#[derive(Debug, Clone, Copy)]
pub struct MarketStatus {
    pub tw_open: bool,
    pub us_open: bool,
}

/// 由 Yahoo Finance `meta.currentTradingPeriod` 解析出的實際交易時段（Unix 秒）
/// 可自動反映台美股國定假日休市、颱風假與美股提前收盤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TradingPeriod {
    pub pre_start: i64,
    pub pre_end: i64,
    pub reg_start: i64,
    pub reg_end: i64,
    pub post_start: i64,
    pub post_end: i64,
}

impl TradingPeriod {
    /// 判斷此交易時段快取是否已過期或格式異常（`reg_start`/`reg_end` 無效、區間反轉或 `reg_end` 早於目前時間超過 1 天）
    pub fn is_stale(self, now_ts: i64) -> bool {
        self.reg_start <= 0
            || self.reg_end <= 0
            || self.reg_end < self.reg_start
            || now_ts > self.reg_end.saturating_add(86_400)
    }

    /// 判斷目前時間是否處於台股正規交易時段
    pub fn is_tw_open(self, now_ts: i64) -> bool {
        self.reg_start > 0 && now_ts >= self.reg_start && now_ts <= self.reg_end
    }

    /// 判斷目前時間所處的美股交易階段（正規盤、盤前/盤後、休市）
    pub fn us_phase(self, now_ts: i64, include_extended: bool) -> UsPhase {
        if self.reg_start > 0 && now_ts >= self.reg_start && now_ts <= self.reg_end {
            return UsPhase::Regular;
        }
        if include_extended {
            let in_pre = self.pre_start > 0 && now_ts >= self.pre_start && now_ts <= self.pre_end;
            let in_post =
                self.post_start > 0 && now_ts >= self.post_start && now_ts <= self.post_end;
            if in_pre || in_post {
                return UsPhase::Extended;
            }
        }
        UsPhase::Closed
    }

    /// 判斷目前時間是否處於美股交易時段（含或不含盤前/盤後）
    pub fn is_us_open(self, now_ts: i64, include_extended: bool) -> bool {
        self.us_phase(now_ts, include_extended) != UsPhase::Closed
    }
}

/// Check if a UTC instant is within US Eastern Daylight Time
/// (2nd Sunday in March 02:00 EST = 07:00 UTC, to 1st Sunday in November 02:00 EDT = 06:00 UTC).
fn is_us_dst(utc: chrono::DateTime<Utc>) -> bool {
    let month = utc.month();
    if !(3..=11).contains(&month) {
        return false;
    }
    if month > 3 && month < 11 {
        return true;
    }
    let day = utc.day();
    let weekday_from_sun = utc.weekday().num_days_from_sunday();
    // 本週日的日期（可能 <= 0，代表仍在上個月）
    let prev_sunday = day as i32 - weekday_from_sun as i32;
    if month == 3 {
        // 3 月第 2 個週日 = 本週日落在 8..=14
        if prev_sunday > 14 {
            return true;
        }
        if prev_sunday >= 8 {
            // 切換當天（週日）07:00 UTC 前仍為 EST；週一之後必為 EDT
            return weekday_from_sun > 0 || utc.hour() >= 7;
        }
        false
    } else {
        // 11 月第 1 個週日 = 本週日落在 1..=7
        if prev_sunday < 1 {
            return true;
        }
        if prev_sunday <= 7 {
            // 切換當天（週日）06:00 UTC 前仍為 EDT；週一之後必為 EST
            return weekday_from_sun == 0 && utc.hour() < 6;
        }
        false
    }
}

/// 回傳指定 UTC 時間對應的美東時區位移（自動判斷夏令/冬令時間）
pub fn us_eastern_offset(utc: chrono::DateTime<Utc>) -> FixedOffset {
    let secs = if is_us_dst(utc) { -4 * 3600 } else { -5 * 3600 };
    FixedOffset::east_opt(secs).unwrap()
}

pub fn current_market_status_at(
    now_utc: chrono::DateTime<Utc>,
    include_us_extended: bool,
) -> MarketStatus {
    // Taiwan: UTC+8, Mon-Fri 08:55 - 13:35
    let tw_offset = FixedOffset::east_opt(8 * 3600).unwrap();
    let tw_now = now_utc.with_timezone(&tw_offset);
    let tw_weekday = !matches!(tw_now.weekday(), Weekday::Sat | Weekday::Sun);
    let tw_mins = tw_now.hour() * 60 + tw_now.minute();
    let tw_open = tw_weekday && (8 * 60 + 55..=13 * 60 + 35).contains(&tw_mins);

    let us_open = calendar_us_phase_at(now_utc, include_us_extended) != UsPhase::Closed;

    MarketStatus { tw_open, us_open }
}

/// 判斷指定美東日期是否為美股標準半日市（提前於 13:00 ET 收盤）
/// - 平安夜（12/24，若為平日）
/// - 獨立日前一日（7/3，若為週一～週四）
/// - 感恩節隔日（黑色星期五：11 月第 4 個週五，落在 11/23～11/29）
pub fn is_us_early_close_date(date: chrono::NaiveDate) -> bool {
    let wd = date.weekday();
    if matches!(wd, Weekday::Sat | Weekday::Sun) {
        return false;
    }
    let m = date.month();
    let d = date.day();
    (m == 12 && d == 24)
        || (m == 7 && d == 3 && !matches!(wd, Weekday::Fri))
        || (m == 11 && wd == Weekday::Fri && (23..=29).contains(&d))
}

/// 回傳指定市場正規交易時段長度（秒），統一供 Cnyes session 緩衝裁切與分時圖軸線使用
pub fn regular_session_secs(market: Market, reg_start_ts: i64) -> i64 {
    match market {
        // 台股 09:00–13:30（4.5 小時）
        Market::Tw => 4 * 3600 + 30 * 60,
        // 美股半日市 09:30–13:00（3.5 小時）；一般交易日 09:30–16:00（6.5 小時）
        Market::Us => {
            let early_close = chrono::DateTime::from_timestamp(reg_start_ts, 0)
                .map(|utc| {
                    let offset = us_eastern_offset(utc);
                    is_us_early_close_date(utc.with_timezone(&offset).date_naive())
                })
                .unwrap_or(false);
            if early_close {
                3 * 3600 + 30 * 60
            } else {
                6 * 3600 + 30 * 60
            }
        }
    }
}

/// 依美東日曆時段計算美股交易階段（供無 Yahoo period 或 period 已過期時退回使用）
pub fn calendar_us_phase_at(now_utc: chrono::DateTime<Utc>, include_us_extended: bool) -> UsPhase {
    let us_offset = us_eastern_offset(now_utc);
    let us_now = now_utc.with_timezone(&us_offset);
    if matches!(us_now.weekday(), Weekday::Sat | Weekday::Sun) {
        return UsPhase::Closed;
    }
    let us_mins = us_now.hour() * 60 + us_now.minute();
    let reg_end_mins = if is_us_early_close_date(us_now.date_naive()) {
        13 * 60 + 5
    } else {
        16 * 60 + 5
    };
    if (9 * 60 + 30..=reg_end_mins).contains(&us_mins) {
        UsPhase::Regular
    } else if include_us_extended && (4 * 60..=20 * 60).contains(&us_mins) {
        UsPhase::Extended
    } else {
        UsPhase::Closed
    }
}

pub fn is_period_trusted(tp: TradingPeriod, fetched_at_ts: Option<i64>, now_ts: i64) -> bool {
    if tp.reg_start <= 0 || tp.reg_end < tp.reg_start {
        return false;
    }
    if let Some(ft) = fetched_at_ts
        && now_ts.saturating_sub(ft) <= 12 * 3600
    {
        return true;
    }
    now_ts <= tp.reg_end.saturating_add(4 * 3600)
}

/// 解析台股目前是否開盤：優先使用未過期的 Yahoo `TradingPeriod`，否則退回日曆判斷
#[cfg(test)]
pub fn resolve_tw_open(period: Option<TradingPeriod>, now_utc: chrono::DateTime<Utc>) -> bool {
    let now_ts = now_utc.timestamp();
    match period {
        Some(tp) if !tp.is_stale(now_ts) => tp.is_tw_open(now_ts),
        _ => current_market_status_at(now_utc, false).tw_open,
    }
}

/// 解析台股目前是否開盤（含最近一次成功向 Yahoo 探測時間）：
/// 若 Yahoo `TradingPeriod` 於 12 小時內剛取得且結構有效，即使遇週一或連假使 `reg_end` 超過 24 小時仍信任之；
/// 若探測時間已久，僅在 `reg_end + 4 小時` 內信任，否則退回日曆判斷（避免昨日時段卡住今日開盤）。
pub fn resolve_tw_open_with_freshness(
    period: Option<TradingPeriod>,
    fetched_at_ts: Option<i64>,
    now_utc: chrono::DateTime<Utc>,
) -> bool {
    let now_ts = now_utc.timestamp();
    match period {
        Some(tp) if is_period_trusted(tp, fetched_at_ts, now_ts) => tp.is_tw_open(now_ts),
        _ => current_market_status_at(now_utc, false).tw_open,
    }
}

/// 解析美股目前交易階段：優先使用未過期的 Yahoo `TradingPeriod`，否則退回日曆判斷
#[cfg(test)]
pub fn resolve_us_phase(
    period: Option<TradingPeriod>,
    now_utc: chrono::DateTime<Utc>,
    include_us_extended: bool,
) -> UsPhase {
    let now_ts = now_utc.timestamp();
    match period {
        Some(tp) if !tp.is_stale(now_ts) => tp.us_phase(now_ts, include_us_extended),
        _ => calendar_us_phase_at(now_utc, include_us_extended),
    }
}

/// 解析美股目前交易階段（含最近一次成功向 Yahoo 探測時間）：
/// 若 Yahoo `TradingPeriod` 於 12 小時內剛取得且結構有效，即使遇週一或連假使 `reg_end` 超過 24 小時仍信任之；
/// 若探測時間已久，僅在 `reg_end + 4 小時` 內信任，否則退回日曆判斷。
pub fn resolve_us_phase_with_freshness(
    period: Option<TradingPeriod>,
    fetched_at_ts: Option<i64>,
    now_utc: chrono::DateTime<Utc>,
    include_us_extended: bool,
) -> UsPhase {
    let now_ts = now_utc.timestamp();
    match period {
        Some(tp) if is_period_trusted(tp, fetched_at_ts, now_ts) => {
            tp.us_phase(now_ts, include_us_extended)
        }
        _ => calendar_us_phase_at(now_utc, include_us_extended),
    }
}

/// 全專案唯一開市／休市判定入口（Single Source of Truth）：
/// - 台股：回傳 `Open` 或 `Closed`
/// - 美股：回傳 `Open`（正規盤）、`Extended`（盤前／盤後）或 `Closed`
///
/// 優先信任 12 小時內剛向 Yahoo 探測的有效 `TradingPeriod`（正確辨識週一／連假國定假日）；
/// 若無有效快取則自動退回本地行事曆規則（含美股夏令時間與延伸時段）。
pub fn resolve_market_phase(
    market: Market,
    period: Option<TradingPeriod>,
    fetched_at_ts: Option<i64>,
    include_us_extended: bool,
    now_utc: chrono::DateTime<Utc>,
) -> MarketPhase {
    match market {
        Market::Tw => {
            if resolve_tw_open_with_freshness(period, fetched_at_ts, now_utc) {
                MarketPhase::Open
            } else {
                MarketPhase::Closed
            }
        }
        Market::Us => match resolve_us_phase_with_freshness(
            period,
            fetched_at_ts,
            now_utc,
            include_us_extended,
        ) {
            UsPhase::Regular => MarketPhase::Open,
            UsPhase::Extended => MarketPhase::Extended,
            UsPhase::Closed => MarketPhase::Closed,
        },
    }
}

/// 統一開市／休市判定（含備援時段）：
/// 優先採用主視窗共用的權威快照（帶 `fetched_at_ts` 支援連假判斷）；
/// 若快照尚無可信時段，再退回詳情視窗個別抓回的 `fallback_period`，最後退回日曆規則。
pub fn resolve_market_phase_with_fallback(
    market: Market,
    snapshot: MarketPeriodSnapshot,
    fallback_period: Option<TradingPeriod>,
    include_us_extended: bool,
    now_utc: chrono::DateTime<Utc>,
) -> MarketPhase {
    let now_ts = now_utc.timestamp();
    let (snap_period, snap_fetched) = match market {
        Market::Tw => (snapshot.tw, snapshot.tw_fetched_utc),
        Market::Us => (snapshot.us, snapshot.us_fetched_utc),
    };
    if let Some(tp) = snap_period
        && is_period_trusted(tp, snap_fetched, now_ts)
    {
        return resolve_market_phase(market, Some(tp), snap_fetched, include_us_extended, now_utc);
    }
    resolve_market_phase(market, fallback_period, None, include_us_extended, now_utc)
}

pub fn current_market_status(include_us_extended: bool) -> MarketStatus {
    current_market_status_at(Utc::now(), include_us_extended)
}

/// 判斷指定 UTC 時間是否處於全球外匯 24/5 交易時段
/// （美東週日 17:00 開盤至美東週五 17:00 收盤，自動反映美東夏令／冬令時差）
pub fn is_fx_market_open_at(utc: chrono::DateTime<Utc>) -> bool {
    let us_offset = us_eastern_offset(utc);
    let us_now = utc.with_timezone(&us_offset);
    match us_now.weekday() {
        Weekday::Sat => false,
        Weekday::Sun => us_now.hour() >= 17,
        Weekday::Fri => us_now.hour() < 17,
        _ => true,
    }
}

/// 判斷目前是否處於全球外匯 24/5 交易時段
pub fn is_fx_market_open() -> bool {
    is_fx_market_open_at(Utc::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
    }

    #[test]
    fn dst_spring_forward_boundary() {
        // 2025-03-09 (Sun) 07:00 UTC -> EDT
        assert!(!is_us_dst(utc(2025, 3, 9, 6, 59)));
        assert!(is_us_dst(utc(2025, 3, 9, 7, 0)));
        // Monday right after the switch must be EDT
        assert!(is_us_dst(utc(2025, 3, 10, 0, 0)));
        // Week before is still EST
        assert!(!is_us_dst(utc(2025, 3, 2, 12, 0)));
        assert!(!is_us_dst(utc(2025, 3, 8, 23, 0)));
        // 2026-03-08 is the 2nd Sunday
        assert!(!is_us_dst(utc(2026, 3, 8, 6, 59)));
        assert!(is_us_dst(utc(2026, 3, 8, 7, 0)));
        assert!(is_us_dst(utc(2026, 3, 31, 0, 0)));
    }

    #[test]
    fn dst_fall_back_boundary() {
        // 2025-11-02 (Sun) 06:00 UTC -> EST
        assert!(is_us_dst(utc(2025, 11, 2, 5, 59)));
        assert!(!is_us_dst(utc(2025, 11, 2, 6, 0)));
        assert!(!is_us_dst(utc(2025, 11, 3, 0, 0)));
        // 2026-11-01 is the 1st Sunday (first day of month)
        assert!(is_us_dst(utc(2026, 11, 1, 5, 59)));
        assert!(!is_us_dst(utc(2026, 11, 1, 6, 0)));
        // Before the switch it is still EDT
        assert!(is_us_dst(utc(2025, 11, 1, 12, 0)));
        assert!(is_us_dst(utc(2025, 10, 31, 12, 0)));
        // Mid-Nov, Dec, Jan/Feb are EST
        assert!(!is_us_dst(utc(2025, 11, 20, 12, 0)));
        assert!(!is_us_dst(utc(2025, 12, 25, 12, 0)));
        assert!(!is_us_dst(utc(2026, 2, 1, 12, 0)));
    }

    #[test]
    fn trading_period_boundaries() {
        let tp = TradingPeriod {
            pre_start: 100,
            pre_end: 200,
            reg_start: 200,
            reg_end: 300,
            post_start: 300,
            post_end: 400,
        };
        assert!(tp.is_tw_open(250));
        assert!(!tp.is_tw_open(150));
        assert_eq!(tp.us_phase(150, true), UsPhase::Extended);
        assert_eq!(tp.us_phase(150, false), UsPhase::Closed);
        assert_eq!(tp.us_phase(250, false), UsPhase::Regular);
        assert_eq!(tp.us_phase(500, true), UsPhase::Closed);
        assert!(!TradingPeriod::default().is_tw_open(0));
    }

    #[test]
    fn fx_market_hours_24_5() {
        // 2026-04-10 is Friday (EDT = UTC-4): 20:59 UTC = 16:59 EDT (open), 21:00 UTC = 17:00 EDT (closed)
        assert!(is_fx_market_open_at(utc(2026, 4, 10, 20, 59)));
        assert!(!is_fx_market_open_at(utc(2026, 4, 10, 21, 0)));
        // Saturday is always closed
        assert!(!is_fx_market_open_at(utc(2026, 4, 11, 12, 0)));
        // Sunday 20:59 UTC = 16:59 EDT (closed), 21:00 UTC = 17:00 EDT (open)
        assert!(!is_fx_market_open_at(utc(2026, 4, 12, 20, 59)));
        assert!(is_fx_market_open_at(utc(2026, 4, 12, 21, 0)));
        // Wednesday is always open
        assert!(is_fx_market_open_at(utc(2026, 4, 8, 3, 0)));
    }

    #[test]
    fn stale_period_falls_back_to_calendar_status() {
        // 2026-04-08 (Wed) 02:00 UTC = 10:00 UTC+8 (TW open), 22:00 EDT Tue (US closed)
        let tw_open_time = utc(2026, 4, 8, 2, 0);
        // 2026-04-08 (Wed) 14:00 UTC = 10:00 EDT (US Regular)
        let us_reg_time = utc(2026, 4, 8, 14, 0);
        // 2026-04-08 (Wed) 12:00 UTC = 08:00 EDT (US Extended)
        let us_ext_time = utc(2026, 4, 8, 12, 0);

        // None period 應退回日曆判斷
        assert!(resolve_tw_open(None, tw_open_time));
        assert_eq!(resolve_us_phase(None, us_reg_time, true), UsPhase::Regular);
        assert_eq!(resolve_us_phase(None, us_ext_time, true), UsPhase::Extended);
        assert_eq!(resolve_us_phase(None, us_ext_time, false), UsPhase::Closed);

        // 過期超過 1 天的舊 period 應被視為 stale 並退回日曆
        let stale_tp = TradingPeriod {
            reg_start: tw_open_time.timestamp() - 200_000,
            reg_end: tw_open_time.timestamp() - 100_000,
            ..TradingPeriod::default()
        };
        assert!(stale_tp.is_stale(tw_open_time.timestamp()));
        assert!(resolve_tw_open(Some(stale_tp), tw_open_time));
        assert_eq!(
            resolve_us_phase(Some(stale_tp), us_reg_time, true),
            UsPhase::Regular
        );
    }

    #[test]
    fn freshness_handles_monday_holiday_stale_probe_and_malformed_period() {
        // 1. 週一休市（連假）：Yahoo 剛於週一上午探測回傳週五的 TradingPeriod（reg_end 已超過 24 小時）
        // 週五 2026-04-03 09:00~13:30 UTC+8 (01:00~05:30 UTC)
        let fri_tp = TradingPeriod {
            reg_start: utc(2026, 4, 3, 1, 0).timestamp(),
            reg_end: utc(2026, 4, 3, 5, 30).timestamp(),
            ..TradingPeriod::default()
        };
        // 週一 2026-04-06 10:00 UTC+8 (02:00 UTC)
        let mon_holiday_tw = utc(2026, 4, 6, 2, 0);
        let fresh_fetch = Some(mon_holiday_tw.timestamp() - 300); // 5 分鐘前剛探測
        // 即使 fri_tp.is_stale() 為 true，因剛向 Yahoo 取得，仍應信任並判定為休市
        assert!(fri_tp.is_stale(mon_holiday_tw.timestamp()));
        assert!(!resolve_tw_open_with_freshness(
            Some(fri_tp),
            fresh_fetch,
            mon_holiday_tw
        ));

        // 美股週一休市情境：週五 2026-04-03 13:30~20:00 UTC，週一 14:00 UTC 剛探測
        let fri_us_tp = TradingPeriod {
            reg_start: utc(2026, 4, 3, 13, 30).timestamp(),
            reg_end: utc(2026, 4, 3, 20, 0).timestamp(),
            ..TradingPeriod::default()
        };
        let mon_holiday_us = utc(2026, 4, 6, 14, 0);
        assert_eq!(
            resolve_us_phase_with_freshness(
                Some(fri_us_tp),
                Some(mon_holiday_us.timestamp() - 600),
                mon_holiday_us,
                true,
            ),
            UsPhase::Closed
        );

        // 2. 週二開盤但探測時間已過期（超過 12 小時且超過昨日 reg_end + 4h）：應退回日曆判斷為開盤
        // 週二 2026-04-07 10:00 UTC+8 (02:00 UTC)
        let tue_open_tw = utc(2026, 4, 7, 2, 0);
        let stale_fetch = Some(tue_open_tw.timestamp() - 13 * 3600);
        assert!(resolve_tw_open_with_freshness(
            Some(fri_tp),
            stale_fetch,
            tue_open_tw
        ));

        let tue_open_us = utc(2026, 4, 7, 14, 0);
        assert_eq!(
            resolve_us_phase_with_freshness(
                Some(fri_us_tp),
                Some(tue_open_us.timestamp() - 13 * 3600),
                tue_open_us,
                true,
            ),
            UsPhase::Regular
        );

        // 3. 格式異常（reg_start == 0 或 reg_end < reg_start）：視為 stale 並退回日曆判斷
        let malformed_zero = TradingPeriod {
            reg_start: 0,
            reg_end: tue_open_tw.timestamp() + 3600,
            ..TradingPeriod::default()
        };
        assert!(malformed_zero.is_stale(tue_open_tw.timestamp()));
        assert!(resolve_tw_open(Some(malformed_zero), tue_open_tw));
        assert!(resolve_tw_open_with_freshness(
            Some(malformed_zero),
            Some(tue_open_tw.timestamp()),
            tue_open_tw
        ));

        let malformed_inverted = TradingPeriod {
            reg_start: tue_open_us.timestamp() + 3600,
            reg_end: tue_open_us.timestamp(),
            ..TradingPeriod::default()
        };
        assert!(malformed_inverted.is_stale(tue_open_us.timestamp()));
        assert_eq!(
            resolve_us_phase_with_freshness(
                Some(malformed_inverted),
                Some(tue_open_us.timestamp()),
                tue_open_us,
                true,
            ),
            UsPhase::Regular
        );
    }

    #[test]
    fn unified_market_phase_consistent_for_holidays_and_us_extended() {
        // 1. 週一國定假日（2026-04-06 02:00 UTC = 10:00 UTC+8），剛探測到上週五收盤的 period
        let fri_tw_tp = TradingPeriod {
            reg_start: utc(2026, 4, 3, 1, 0).timestamp(),
            reg_end: utc(2026, 4, 3, 5, 30).timestamp(),
            ..TradingPeriod::default()
        };
        let mon_holiday_tw = utc(2026, 4, 6, 2, 0);
        let snap = MarketPeriodSnapshot {
            tw: Some(fri_tw_tp),
            tw_fetched_utc: Some(mon_holiday_tw.timestamp() - 120),
            ..Default::default()
        };
        assert_eq!(
            snap.phase_for(Market::Tw, false, mon_holiday_tw),
            MarketPhase::Closed
        );
        assert_eq!(
            resolve_market_phase_with_fallback(Market::Tw, snap, None, false, mon_holiday_tw),
            MarketPhase::Closed
        );
        assert!(!snap.phase_for(Market::Tw, false, mon_holiday_tw).is_open());

        // 2. 美股延伸時段（2026-04-08 12:00 UTC = 08:00 EDT），無 period 快照時仍正確回傳 Extended
        let us_ext = utc(2026, 4, 8, 12, 0);
        let empty = MarketPeriodSnapshot::default();
        assert_eq!(
            empty.phase_for(Market::Us, true, us_ext),
            MarketPhase::Extended
        );
        assert_eq!(
            resolve_market_phase_with_fallback(Market::Us, empty, None, true, us_ext),
            MarketPhase::Extended
        );
        assert_eq!(
            empty.phase_for(Market::Us, false, us_ext),
            MarketPhase::Closed
        );
        assert!(empty.phase_for(Market::Us, true, us_ext).is_open());

        // 3. 美股正規盤（2026-04-08 14:00 UTC = 10:00 EDT）
        let us_reg = utc(2026, 4, 8, 14, 0);
        assert_eq!(empty.phase_for(Market::Us, true, us_reg), MarketPhase::Open);
    }

    #[test]
    fn regular_session_secs_handles_tw_us_and_early_close_days() {
        let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // 平安夜（2026-12-24 週四）：半日市
        assert!(is_us_early_close_date(d(2026, 12, 24)));
        // 一般交易日（2026-12-23 週三）
        assert!(!is_us_early_close_date(d(2026, 12, 23)));
        // 黑色星期五（2026-11-27 週五）
        assert!(is_us_early_close_date(d(2026, 11, 27)));
        // 獨立日前一日：2025-07-03（週四）為半日市；2026-07-03（週五）為休市補假非半日市
        assert!(is_us_early_close_date(d(2025, 7, 3)));
        assert!(!is_us_early_close_date(d(2026, 7, 3)));

        let xmas_eve_open = utc(2026, 12, 24, 14, 30).timestamp(); // 09:30 EST
        assert_eq!(
            regular_session_secs(Market::Us, xmas_eve_open),
            3 * 3600 + 30 * 60
        );
        let normal_us_open = utc(2026, 12, 23, 14, 30).timestamp();
        assert_eq!(
            regular_session_secs(Market::Us, normal_us_open),
            6 * 3600 + 30 * 60
        );
        let tw_open = utc(2026, 12, 24, 1, 0).timestamp(); // 09:00 CST
        assert_eq!(
            regular_session_secs(Market::Tw, tw_open),
            4 * 3600 + 30 * 60
        );

        // 2026-12-24 13:30 EST (18:30 UTC) 在日曆判斷上應為休市（已過 13:05 緩衝）
        let xmas_eve_after = utc(2026, 12, 24, 18, 30);
        assert_eq!(calendar_us_phase_at(xmas_eve_after, false), UsPhase::Closed);
    }

    #[test]
    fn exact_minute_boundaries_for_tw_us_and_weekend_calendar() {
        // 台股 (UTC+8, Wed 2026-04-08): 08:54 / 08:55 與 13:35 / 13:36
        assert!(!current_market_status_at(utc(2026, 4, 8, 0, 54), false).tw_open);
        assert!(current_market_status_at(utc(2026, 4, 8, 0, 55), false).tw_open);
        assert!(current_market_status_at(utc(2026, 4, 8, 5, 35), false).tw_open);
        assert!(!current_market_status_at(utc(2026, 4, 8, 5, 36), false).tw_open);

        // 美股 EDT (UTC-4, Wed 2026-04-08): 03:59/04:00, 09:29/09:30, 16:05/16:06, 20:00/20:01 ET
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 7, 59), true),
            UsPhase::Closed
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 8, 0), true),
            UsPhase::Extended
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 8, 0), false),
            UsPhase::Closed
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 13, 29), true),
            UsPhase::Extended
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 13, 29), false),
            UsPhase::Closed
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 13, 30), false),
            UsPhase::Regular
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 20, 5), false),
            UsPhase::Regular
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 20, 6), false),
            UsPhase::Closed
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 8, 20, 6), true),
            UsPhase::Extended
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 9, 0, 0), true),
            UsPhase::Extended
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 9, 0, 1), true),
            UsPhase::Closed
        );

        // 美股週五 19:59 EST (冬令 UTC-5) = UTC 週六 00:59，仍屬週五美東延伸盤
        assert_eq!(
            calendar_us_phase_at(utc(2026, 1, 10, 0, 59), true),
            UsPhase::Extended
        );
        assert!(current_market_status_at(utc(2026, 1, 10, 0, 59), true).us_open);
        assert_eq!(
            calendar_us_phase_at(utc(2026, 1, 10, 1, 0), true),
            UsPhase::Extended
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 1, 10, 1, 1), true),
            UsPhase::Closed
        );

        // 週末行事曆：台股週六/週日 10:00 CST、美股週六/週日 12:00 ET 皆為休市
        assert!(!current_market_status_at(utc(2026, 4, 11, 2, 0), true).tw_open);
        assert!(!current_market_status_at(utc(2026, 4, 12, 2, 0), true).tw_open);
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 11, 16, 0), true),
            UsPhase::Closed
        );
        assert_eq!(
            calendar_us_phase_at(utc(2026, 4, 12, 16, 0), true),
            UsPhase::Closed
        );
    }

    #[test]
    fn fx_winter_est_and_dst_transition_sunday_boundaries() {
        // 冬令 EST (UTC-5): 2026-01-09 週五 22:00 UTC 收盤；2026-01-11 週日 22:00 UTC 開盤
        assert!(is_fx_market_open_at(utc(2026, 1, 9, 21, 59)));
        assert!(!is_fx_market_open_at(utc(2026, 1, 9, 22, 0)));
        assert!(!is_fx_market_open_at(utc(2026, 1, 11, 21, 59)));
        assert!(is_fx_market_open_at(utc(2026, 1, 11, 22, 0)));

        // 春季切換週日 (2025-03-09): 07:00 UTC 起進入 EDT (UTC-4)，故 17:00 EDT = 21:00 UTC
        assert!(!is_fx_market_open_at(utc(2025, 3, 9, 20, 59)));
        assert!(is_fx_market_open_at(utc(2025, 3, 9, 21, 0)));

        // 秋季切換週日 (2025-11-02): 06:00 UTC 起切回 EST (UTC-5)，故 17:00 EST = 22:00 UTC
        assert!(!is_fx_market_open_at(utc(2025, 11, 2, 21, 59)));
        assert!(is_fx_market_open_at(utc(2025, 11, 2, 22, 0)));
    }

    #[test]
    fn period_trusted_4h_boundary_and_fallback_period_recovery() {
        let tp = TradingPeriod {
            reg_start: 1_700_000_000,
            reg_end: 1_700_016_200,
            ..TradingPeriod::default()
        };
        // fetched_at_ts == None 時，於 reg_end + 4 小時內仍受信任，超過即失效
        assert!(is_period_trusted(tp, None, tp.reg_end + 4 * 3600));
        assert!(!is_period_trusted(tp, None, tp.reg_end + 4 * 3600 + 1));
        assert!(!is_period_trusted(
            TradingPeriod {
                reg_start: 0,
                reg_end: 100,
                ..TradingPeriod::default()
            },
            None,
            50
        ));
        assert!(!is_period_trusted(
            TradingPeriod {
                reg_start: 200,
                reg_end: 100,
                ..TradingPeriod::default()
            },
            None,
            150
        ));

        // 週三台股盤中 10:00 CST (2026-04-08 02:00 UTC)：快照已過期，但 fallback_period
        // 剛結束於 2 小時前（reg_end + 4h 內仍受信任）且顯示休市，應優先採用 fallback_period
        let tw_check_time = utc(2026, 4, 8, 2, 0);
        let stale_snap_tp = TradingPeriod {
            reg_start: tw_check_time.timestamp() - 200_000,
            reg_end: tw_check_time.timestamp() - 180_000,
            ..TradingPeriod::default()
        };
        let fallback_closed_tp = TradingPeriod {
            reg_start: tw_check_time.timestamp() - 7200 - 16_200,
            reg_end: tw_check_time.timestamp() - 7200,
            ..TradingPeriod::default()
        };
        let stale_snap = MarketPeriodSnapshot {
            tw: Some(stale_snap_tp),
            tw_fetched_utc: Some(tw_check_time.timestamp() - 13 * 3600),
            ..Default::default()
        };
        assert_eq!(
            resolve_market_phase_with_fallback(
                Market::Tw,
                stale_snap,
                Some(fallback_closed_tp),
                false,
                tw_check_time,
            ),
            MarketPhase::Closed
        );
    }

    #[test]
    fn early_close_date_weekend_dec24_and_nov30_boundary() {
        let d = |y, m, day| chrono::NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // 12/24 落在週六或週日時非半日市
        assert!(!is_us_early_close_date(d(2022, 12, 24)));
        assert!(!is_us_early_close_date(d(2023, 12, 24)));
        // 11/30 即使是週五也不是 11 月第 4 個週五（23..=29 邊界）
        assert!(!is_us_early_close_date(d(2029, 11, 30)));
        assert!(is_us_early_close_date(d(2029, 11, 23)));
        assert!(!is_us_early_close_date(d(2026, 11, 20)));
    }
}
