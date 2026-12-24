use super::*;

#[derive(Debug, Clone)]
pub(super) struct ChartTimeAxis {
    pub(super) start_ts: i64,
    pub(super) end_ts: i64,
    pub(super) ticks: Vec<(i64, String)>,
    pub(super) us_regular_bounds: Option<(i64, i64)>,
}

pub(super) fn market_tz_offset(market: Market, ts: i64) -> FixedOffset {
    match market {
        Market::Tw => FixedOffset::east_opt(8 * 3600).unwrap(),
        Market::Us => {
            let utc = DateTime::from_timestamp(ts, 0).unwrap_or_else(Utc::now);
            us_eastern_offset(utc)
        }
    }
}

pub(super) fn format_ts_hm_for_market(market: Market, ts: i64) -> String {
    let Some(utc) = DateTime::from_timestamp(ts, 0) else {
        return "--:--".to_string();
    };
    let offset = market_tz_offset(market, ts);
    utc.with_timezone(&offset).format("%H:%M").to_string()
}

pub(super) fn active_trading_period(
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

pub(super) fn resolve_market_open_at(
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

pub(super) fn resolve_closed_trading_day_tag(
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

pub(super) fn format_trading_day_tag(lang: Lang, market: Market, ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    let utc = DateTime::from_timestamp(ts, 0)?;
    let offset = market_tz_offset(market, ts);
    let mm_dd = utc.with_timezone(&offset).format("%m/%d").to_string();
    Some(lang.detail_trading_day_tag(&mm_dd))
}

pub(super) fn local_day_hm_ts(ref_ts: i64, offset: FixedOffset, hour: u32, min: u32) -> i64 {
    let utc = DateTime::from_timestamp(ref_ts, 0).unwrap_or_else(Utc::now);
    let local_date = utc.with_timezone(&offset).date_naive();
    local_date
        .and_hms_opt(hour, min, 0)
        .and_then(|ndt| offset.from_local_datetime(&ndt).single())
        .map_or(ref_ts, |dt| dt.timestamp())
}

pub(super) fn ts_to_plot_x(ts: i64, start_ts: i64, end_ts: i64, plot_l: i32, plot_w: i32) -> i32 {
    let span = (end_ts - start_ts).max(1) as f64;
    let ratio = ((ts - start_ts) as f64 / span).clamp(0.0, 1.0);
    plot_l + (ratio * plot_w as f64).round() as i32
}

pub(super) fn blend_rgb(fg: u32, bg: u32, alpha: f32) -> u32 {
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

pub(super) fn map_x_to_point_index(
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

pub(super) fn resolve_chart_time_axis(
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

pub(super) fn chart_timezone_label_for(market: Market, last_ts: Option<i64>) -> &'static str {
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
