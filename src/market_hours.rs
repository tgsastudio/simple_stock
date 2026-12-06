//! 台股與美股開盤時段偵測模組
//! 用於智慧省電：非開盤時段自動停止背景輪詢，減少網路喚醒與電力消耗。

use chrono::{Datelike, FixedOffset, Timelike, Utc, Weekday};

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
    /// 判斷此交易時段快取是否已過期（`reg_end` 早於目前時間超過 1 天）
    pub fn is_stale(self, now_ts: i64) -> bool {
        self.reg_end <= 0 || now_ts > self.reg_end.saturating_add(86_400)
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

pub fn current_market_status_at(now_utc: chrono::DateTime<Utc>, include_us_extended: bool) -> MarketStatus {
    // Taiwan: UTC+8, Mon-Fri 08:55 - 13:35
    let tw_offset = FixedOffset::east_opt(8 * 3600).unwrap();
    let tw_now = now_utc.with_timezone(&tw_offset);
    let tw_weekday = !matches!(tw_now.weekday(), Weekday::Sat | Weekday::Sun);
    let tw_mins = tw_now.hour() * 60 + tw_now.minute();
    let tw_open = tw_weekday && (8 * 60 + 55..=13 * 60 + 35).contains(&tw_mins);

    let us_open = calendar_us_phase_at(now_utc, include_us_extended) != UsPhase::Closed;

    MarketStatus { tw_open, us_open }
}

/// 依美東日曆時段計算美股交易階段（供無 Yahoo period 或 period 已過期時退回使用）
pub fn calendar_us_phase_at(now_utc: chrono::DateTime<Utc>, include_us_extended: bool) -> UsPhase {
    let us_offset = us_eastern_offset(now_utc);
    let us_now = now_utc.with_timezone(&us_offset);
    if matches!(us_now.weekday(), Weekday::Sat | Weekday::Sun) {
        return UsPhase::Closed;
    }
    let us_mins = us_now.hour() * 60 + us_now.minute();
    if (9 * 60 + 30..=16 * 60 + 5).contains(&us_mins) {
        UsPhase::Regular
    } else if include_us_extended && (4 * 60..=20 * 60).contains(&us_mins) {
        UsPhase::Extended
    } else {
        UsPhase::Closed
    }
}

/// 解析台股目前是否開盤：優先使用未過期的 Yahoo `TradingPeriod`，否則退回日曆判斷
pub fn resolve_tw_open(period: Option<TradingPeriod>, now_utc: chrono::DateTime<Utc>) -> bool {
    let now_ts = now_utc.timestamp();
    match period {
        Some(tp) if !tp.is_stale(now_ts) => tp.is_tw_open(now_ts),
        _ => current_market_status_at(now_utc, false).tw_open,
    }
}

/// 解析美股目前交易階段：優先使用未過期的 Yahoo `TradingPeriod`，否則退回日曆判斷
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
        assert_eq!(resolve_us_phase(Some(stale_tp), us_reg_time, true), UsPhase::Regular);
    }
}
