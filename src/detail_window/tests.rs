use super::*;
use crate::market_hours::TradingPeriod;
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
                let close_w = measure_text_width_gdi(dc, lang.chart_regular_close(), fonts.badge);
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
        resolve_closed_trading_day_tag(Lang::ZhTw, Market::Us, Some(&us_chart), None).as_deref(),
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
        resolve_closed_trading_day_tag(Lang::ZhTw, Market::Tw, Some(&tw_chart), None).as_deref(),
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
        resolve_closed_trading_day_tag(Lang::ZhTw, Market::Tw, Some(&tw_empty), None).as_deref(),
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
        // 極端矮視窗保護：不產生負高度或反轉座標且不溢出 chart_bottom
        let tiny = compute_detail_vertical_layout(sc(200), dpi);
        assert!(tiny.total_plot_h >= 0);
        assert!(tiny.plot_t <= tiny.line_b);
        assert!(tiny.line_b <= tiny.vol_t);
        assert!(tiny.vol_t <= tiny.vol_b);
        assert!(tiny.vol_b <= tiny.chart_bottom);
    }
}

#[test]
fn compressed_1080p_288dpi_and_tiny_avail_span_never_overflow_chart_bounds() {
    let assert_layout_bounds = |l: &DetailVerticalLayout, dpi: u32, is_index: bool, h: i32| {
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        assert!(
            l.total_plot_h >= 0,
            "dpi={dpi} is_index={is_index} h={h}: total_plot_h={} < 0",
            l.total_plot_h
        );
        assert!(
            l.plot_t <= l.line_b && l.line_b <= l.vol_t && l.vol_t <= l.vol_b,
            "dpi={dpi} is_index={is_index} h={h}: ordering violated plot_t={} line_b={} vol_t={} vol_b={}",
            l.plot_t,
            l.line_b,
            l.vol_t,
            l.vol_b
        );
        assert!(
            l.plot_t <= l.chart_bottom,
            "dpi={dpi} is_index={is_index} h={h}: plot_t={} > chart_bottom={}",
            l.plot_t,
            l.chart_bottom
        );
        let vol_b_limit = l.chart_bottom - sc(22);
        if vol_b_limit >= l.chart_top {
            assert!(
                l.vol_b <= vol_b_limit,
                "dpi={dpi} is_index={is_index} h={h}: vol_b={} > vol_b_limit={vol_b_limit}",
                l.vol_b
            );
        } else {
            assert!(
                l.vol_b <= l.chart_bottom,
                "dpi={dpi} is_index={is_index} h={h}: vol_b={} > chart_bottom={}",
                l.vol_b,
                l.chart_bottom
            );
        }
        if l.vol_t - l.line_b >= 2 {
            let div_y = (l.line_b + l.vol_t) / 2;
            assert!(
                l.line_b <= div_y && div_y <= l.vol_t && l.vol_t <= l.vol_b,
                "dpi={dpi} is_index={is_index} h={h}: div_y={div_y} out of [{}..={}, vol_b={}]",
                l.line_b,
                l.vol_t,
                l.vol_b
            );
        }
    };

    // 1920x1080 @ 288 DPI（工作區高度壓縮情境，含最小/初始視窗與多種客戶區高度）
    let dpi_288 = 288u32;
    for is_index in [false, true] {
        for &wa_h in &[984i32, 1032, 1040, 1080] {
            let (_, min_h) = detail_window_min_track_size(dpi_288, 1920, wa_h);
            let (_, init_h) = detail_window_initial_size(dpi_288, 1920, wa_h);
            for h in [min_h, init_h, (min_h - 120).max(1), (min_h - 200).max(1)] {
                let l = compute_detail_vertical_layout_for_mode(h, dpi_288, is_index);
                assert_layout_bounds(&l, dpi_288, is_index, h);
            }
        }
        for h in (700..=1080).step_by(2) {
            let l = compute_detail_vertical_layout_for_mode(h, dpi_288, is_index);
            assert_layout_bounds(&l, dpi_288, is_index, h);
        }
    }

    // 極端矮視窗（涵蓋 avail_span = 0..=2、vol_b_limit < chart_top + min_top_pad 與 vol_b_limit < chart_top）
    for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        for is_index in [false, true] {
            for logical_h in (120..=280).step_by(2) {
                let h = sc(logical_h);
                let l = compute_detail_vertical_layout_for_mode(h, dpi, is_index);
                assert_layout_bounds(&l, dpi, is_index, h);
            }
            for delta in -4..=4 {
                let h = sc(266) + delta;
                let l = compute_detail_vertical_layout_for_mode(h, dpi, is_index);
                assert_layout_bounds(&l, dpi, is_index, h);
            }
        }
    }
}

#[test]
fn compressed_detail_layout_280_to_900_never_overflows_timeline_all_dpi() {
    for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
        let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
        for is_index in [false, true] {
            for logical_h in 280..=900 {
                let h = sc(logical_h);
                let l = compute_detail_vertical_layout_for_mode(h, dpi, is_index);
                assert!(
                    l.vol_b + sc(19) <= l.chart_bottom,
                    "dpi={dpi} is_index={is_index} logical_h={logical_h}: timeline bottom ({}) overflows chart_bottom ({})",
                    l.vol_b + sc(19),
                    l.chart_bottom
                );
                assert!(
                    l.chart_bottom < l.cards_top,
                    "dpi={dpi} is_index={is_index} logical_h={logical_h}: chart_bottom ({}) >= cards_top ({})",
                    l.chart_bottom,
                    l.cards_top
                );
                assert!(
                    l.cards_bot - l.cards_top >= l.min_cards_h,
                    "dpi={dpi} is_index={is_index} logical_h={logical_h}: cards_h ({}) < min_cards_h ({})",
                    l.cards_bot - l.cards_top,
                    l.min_cards_h
                );
                assert!(l.cards_bot < l.foot_top);
                assert!(l.total_plot_h > 0);
                assert!(l.line_b > l.plot_t);
                assert!(l.vol_t > l.line_b);
                assert!(l.vol_b > l.vol_t);
            }
        }
    }
}

#[test]
fn detail_window_initial_and_min_track_sizes_stay_consistent_and_bounded() {
    for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
        for &(wa_w, wa_h) in &[(1366, 720), (1920, 984), (2560, 1340), (3840, 2080)] {
            let (min_w, min_h) = detail_window_min_track_size(dpi, wa_w, wa_h);
            let (init_w, init_h) = detail_window_initial_size(dpi, wa_w, wa_h);
            assert!(
                init_w >= min_w && init_w <= wa_w,
                "dpi={dpi} wa=({wa_w},{wa_h}): init_w={init_w} min_w={min_w}"
            );
            assert!(
                init_h >= min_h && init_h <= wa_h,
                "dpi={dpi} wa=({wa_w},{wa_h}): init_h={init_h} min_h={min_h}"
            );
        }
    }
}

#[test]
fn narrow_kv_cell_protects_value_width_and_records_ellipsis_tooltip() {
    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        for &lang in &[Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
                let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
                let fonts = DetailFonts::new(dpi, lang);
                let cell_w = sc(112);
                let lbl_gap = sc(6);

                // 涵蓋右側「持股與損益」與左側「當日行情」所有欄位標籤
                let all_labels = [
                    lang.lbl_shares(),
                    lang.lbl_avg_cost(),
                    lang.lbl_total_cost(),
                    lang.lbl_market_value(),
                    lang.lbl_unrealized_pnl(),
                    lang.lbl_return_pct(),
                    lang.lbl_open_price(),
                    lang.lbl_prev_close_price(),
                    lang.lbl_high_price(),
                    lang.lbl_low_price(),
                    lang.lbl_amplitude(),
                    lang.chart_volume(),
                    lang.volume(),
                ];
                let val = "+12,345.67".to_string();
                let v_std_w = measure_text_width_gdi(dc, &val, fonts.body_bold);
                let v_min_w = measure_text_width_gdi(dc, &val, fonts.badge);
                for lbl in all_labels {
                    let raw_lbl_w = measure_text_width_gdi(dc, lbl, fonts.small) + lbl_gap;
                    let (actual_lbl_w, lbl_draw_w, val_avail_w) = allocate_kv_cell_widths(
                        cell_w,
                        raw_lbl_w,
                        v_std_w,
                        v_min_w,
                        sc(38),
                        lbl_gap,
                    );
                    assert!(
                        val_avail_w >= ((cell_w * 55) / 100).min(v_std_w),
                        "lang={lang:?} dpi={dpi} lbl={lbl}: val_avail_w={val_avail_w} compressed below protected floor (cell_w={cell_w}, v_std_w={v_std_w})"
                    );
                    assert!(
                        val_avail_w >= v_min_w.min(cell_w - sc(38).min((cell_w * 45) / 100)),
                        "lang={lang:?} dpi={dpi} lbl={lbl}: val_avail_w={val_avail_w} < v_min_w={v_min_w}"
                    );
                    assert!(actual_lbl_w >= lbl_draw_w);
                }

                // 透過 draw_kv_rows 實際繪製窄卡片，確認四語系標籤縮略時皆會記錄完整 tooltip
                let card = RECT {
                    left: 0,
                    top: 0,
                    right: sc(230),
                    bottom: sc(118),
                };
                let lbl = lang.lbl_unrealized_pnl();
                let tip_val = "+1,234,567.89".to_string();
                let rows = [
                    (
                        KvCell::new(lang.lbl_shares(), "1,000".to_string(), 0),
                        KvCell::new(lang.lbl_avg_cost(), "123.45".to_string(), 0),
                    ),
                    (
                        KvCell::new(lang.lbl_total_cost(), "123,450.00".to_string(), 0),
                        KvCell::new(lang.lbl_market_value(), "135,795.67".to_string(), 0),
                    ),
                    (
                        KvCell::new(lbl, tip_val.clone(), 0),
                        KvCell::new(lang.lbl_return_pct(), "+10.00%".to_string(), 0),
                    ),
                ];
                let mut tooltips = Vec::new();
                draw_kv_rows(dc, &card, sc(44), &rows, &fonts, 0, &mut tooltips);
                assert!(
                    tooltips
                        .iter()
                        .any(|t| t.text.contains(lbl) && t.text.contains(&tip_val)),
                    "lang={lang:?} dpi={dpi}: expected tooltip containing full label and value, got {:?}",
                    tooltips.iter().map(|t| &t.text).collect::<Vec<_>>()
                );

                // 左側「當日行情」卡片窄寬下亦須保護核心價格數值並對縮略欄位記錄 tooltip
                let mkt_lbl = lang.lbl_prev_close_price();
                let mkt_tip_val = "1,234,567.89".to_string();
                let mkt_rows = [
                    (
                        KvCell::new(lang.lbl_open_price(), "42,589.12".to_string(), 0),
                        KvCell::new(mkt_lbl, mkt_tip_val.clone(), 0),
                    ),
                    (
                        KvCell::new(lang.lbl_high_price(), "42,710.50".to_string(), 0),
                        KvCell::new(lang.lbl_low_price(), "42,350.00".to_string(), 0),
                    ),
                    (
                        KvCell::new(lang.chart_volume(), "123,456,789".to_string(), 0),
                        KvCell::new(lang.lbl_amplitude(), "10.85%".to_string(), 0),
                    ),
                ];
                let mut mkt_tooltips = Vec::new();
                draw_kv_rows(dc, &card, sc(44), &mkt_rows, &fonts, 0, &mut mkt_tooltips);
                assert!(
                    mkt_tooltips
                        .iter()
                        .any(|t| t.text.contains(mkt_lbl) && t.text.contains(&mkt_tip_val)),
                    "lang={lang:?} dpi={dpi}: expected market card tooltip containing full label and value, got {:?}",
                    mkt_tooltips.iter().map(|t| &t.text).collect::<Vec<_>>()
                );
            }
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn plan_detail_window_slot_handles_mru_eviction_and_modal_guard() {
    // 1. 未滿 6 窗開新檔 -> OpenNew { evict: None }
    let mut entries = vec![("Tw:2330".to_string(), 101), ("Tw:2317".to_string(), 102)];
    assert_eq!(
        plan_detail_window_slot(&mut entries, "Tw:0050", 6, |_| true),
        DetailSlotPlan::OpenNew { evict: None }
    );
    assert_eq!(entries.len(), 2);

    // 2. 已存在同檔 -> WakeExisting(h) 且該項目移至尾端（MRU 更新）
    let mut entries = vec![
        ("Tw:2330".to_string(), 101),
        ("Tw:2317".to_string(), 102),
        ("Us:NVDA".to_string(), 103),
    ];
    assert_eq!(
        plan_detail_window_slot(&mut entries, "Tw:2330", 6, |_| true),
        DetailSlotPlan::WakeExisting(101)
    );
    assert_eq!(
        entries,
        vec![
            ("Tw:2317".to_string(), 102),
            ("Us:NVDA".to_string(), 103),
            ("Tw:2330".to_string(), 101),
        ]
    );

    // 3. 已滿 6 窗且全部可淘汰 -> 淘汰最早（index 0）視窗
    let mut full = vec![
        ("Tw:2330".to_string(), 101),
        ("Tw:2317".to_string(), 102),
        ("Tw:0050".to_string(), 103),
        ("Us:NVDA".to_string(), 104),
        ("Us:AAPL".to_string(), 105),
        ("Us:TSLA".to_string(), 106),
    ];
    assert_eq!(
        plan_detail_window_slot(&mut full, "Us:MSFT", 6, |_| true),
        DetailSlotPlan::OpenNew { evict: Some(101) }
    );
    assert_eq!(full.len(), 5);
    assert!(!full.iter().any(|(_, h)| *h == 101));

    // 4. 已滿 6 窗且最早 2 窗正開啟模態編輯（is_evictable == false）-> 跳過前 2 窗，淘汰第 3 窗
    let mut guarded = vec![
        ("Tw:2330".to_string(), 101),
        ("Tw:2317".to_string(), 102),
        ("Tw:0050".to_string(), 103),
        ("Us:NVDA".to_string(), 104),
        ("Us:AAPL".to_string(), 105),
        ("Us:TSLA".to_string(), 106),
    ];
    assert_eq!(
        plan_detail_window_slot(&mut guarded, "Us:MSFT", 6, |h| h != 101 && h != 102),
        DetailSlotPlan::OpenNew { evict: Some(103) }
    );
    assert_eq!(guarded.len(), 5);
    assert_eq!(guarded[0].1, 101);
    assert_eq!(guarded[1].1, 102);
    assert!(!guarded.iter().any(|(_, h)| *h == 103));

    // 5. 已滿 6 窗且全數 6 窗皆在模態編輯中 -> BlockedFocus(last_h) 且 entries 不變
    let locked_initial = vec![
        ("Tw:2330".to_string(), 101),
        ("Tw:2317".to_string(), 102),
        ("Tw:0050".to_string(), 103),
        ("Us:NVDA".to_string(), 104),
        ("Us:AAPL".to_string(), 105),
        ("Us:TSLA".to_string(), 106),
    ];
    let mut locked = locked_initial.clone();
    assert_eq!(
        plan_detail_window_slot(&mut locked, "Us:MSFT", 6, |_| false),
        DetailSlotPlan::BlockedFocus(106)
    );
    assert_eq!(locked, locked_initial);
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

                // 2. 市場狀態徽章（開市中 / 休市中 / 盤前/盤後）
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
                let edit_w = pill_width_for_text(dc, edit_txt, fonts.small_bold, sc(18), sc(74));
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

#[test]
fn top_header_560px_no_overlap_and_preserves_price_width_across_dpi_and_langs() {
    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
        let dpis = [96u32, 120, 144, 168, 192, 240, 288];

        for &dpi in &dpis {
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            let min_win_w = sc(560);
            let pad = sc(14);
            let top_y = sc(12);
            let btn_h = sc(26);
            let row2_y = top_y + sc(30);

            for &lang in &langs {
                let fonts = DetailFonts::new(dpi, lang);

                // 1. 頂部第一列右側按鈕由右至左排版（btn_web_link -> btn_refresh_icon -> 30s/5m/10m）
                let mut rx = min_win_w - pad;
                let web_txt = lang.btn_web_link();
                let web_w = pill_width_for_text(dc, web_txt, fonts.small_bold, sc(18), sc(58));
                let web_rc = RECT {
                    left: rx - web_w,
                    top: top_y,
                    right: rx,
                    bottom: top_y + btn_h,
                };
                assert!(
                    measure_text_width_gdi(dc, web_txt, fonts.small_bold) + sc(8) <= web_w,
                    "dpi={dpi} lang={lang:?}: web button text overflows pill"
                );
                rx -= web_w + sc(6);

                let ref_w = sc(30);
                let ref_rc = RECT {
                    left: rx - ref_w,
                    top: top_y,
                    right: rx,
                    bottom: top_y + btn_h,
                };
                let ref_meas =
                    measure_text_width_gdi(dc, lang.btn_refresh_icon(), fonts.small_bold);
                assert!(
                    ref_meas <= ref_w - sc(4),
                    "dpi={dpi} lang={lang:?}: refresh icon ({ref_meas}) overflows ref_w ({ref_w})"
                );
                assert!(ref_rc.right < web_rc.left);
                rx -= ref_w + sc(8);

                let mut prev_left = ref_rc.left;
                for choice in RefreshChoice::all().iter().rev() {
                    let cw = sc(36);
                    let crc = RECT {
                        left: rx - cw,
                        top: top_y,
                        right: rx,
                        bottom: top_y + btn_h,
                    };
                    let c_meas = measure_text_width_gdi(dc, choice.label(), fonts.small_bold);
                    assert!(
                        c_meas <= cw - sc(4),
                        "dpi={dpi} lang={lang:?}: choice {} ({c_meas}) overflows cw ({cw})",
                        choice.label()
                    );
                    assert!(crc.right < prev_left);
                    prev_left = crc.left;
                    rx -= cw + sc(4);
                }
                let leftmost_btn_x = prev_left;

                // 2. 頂部第一列左側：市場徽章 + 代碼名稱不與右側按鈕重疊
                let mkt_w = sc(30);
                for market in [Market::Tw, Market::Us] {
                    let mkt_meas = measure_text_width_gdi(dc, market.badge(), fonts.badge);
                    assert!(
                        mkt_meas <= mkt_w - sc(4),
                        "dpi={dpi} lang={lang:?}: market badge {} ({mkt_meas}) overflows mkt_w ({mkt_w})",
                        market.badge()
                    );
                }
                let mkt_rc_right = pad + mkt_w;
                let lx = mkt_rc_right + sc(8);
                assert!(
                    rx - sc(10) >= lx + sc(80),
                    "dpi={dpi} lang={lang:?}: title_max_r hit minimum floor and may overlap right controls (rx={rx}, lx={lx})"
                );
                let title_max_r = (rx - sc(10)).max(lx + sc(80));
                assert!(
                    title_max_r < leftmost_btn_x,
                    "dpi={dpi} lang={lang:?}: title_max_r ({title_max_r}) >= leftmost_btn_x ({leftmost_btn_x})"
                );

                let avail_for_title = title_max_r - lx;
                for title_str in [
                    "TWII 加權指數",
                    "GSPC S&P 500",
                    "NVDA NVIDIA Corporation Long Name",
                ] {
                    let title_meas_w = measure_text_width_gdi(dc, title_str, fonts.title);
                    let actual_title_w = title_meas_w.min(avail_for_title);
                    let title_right = lx + actual_title_w;
                    assert!(
                        title_right <= title_max_r && title_right < leftmost_btn_x,
                        "dpi={dpi} lang={lang:?} title={title_str}: title_right ({title_right}) overlaps right buttons ({leftmost_btn_x})"
                    );
                }

                // 3. 頂部第二列：現價 + 漲跌 vs 右側開/休市徽章，不重疊且完整保留現價寬度
                for badge in [
                    lang.market_open_badge(),
                    lang.market_closed_badge(),
                    lang.market_extended_badge(),
                ] {
                    let st_w = pill_width_for_text(dc, badge, fonts.badge, sc(18), sc(68));
                    let st_left = min_win_w - pad - st_w;
                    assert!(
                        st_left - sc(10) >= pad + sc(40),
                        "dpi={dpi} lang={lang:?} badge={badge}: st_left={st_left} crowds price area"
                    );
                    let avail_right = st_left - sc(10);
                    let avail_w = avail_right - pad;
                    let gap_pc = sc(10);

                    for (price_str, chg_str) in [
                        ("42,589.12", "+1,234.56 (+2.98%)"),
                        ("123,456.78", "-9,876.54 (-7.41%)"),
                    ] {
                        let price_w_lg = measure_text_width_gdi(dc, price_str, fonts.price);
                        let chg_w_lg = measure_text_width_gdi(dc, chg_str, fonts.change);
                        let raw_p_w = if price_w_lg + gap_pc + chg_w_lg <= avail_w {
                            price_w_lg
                        } else {
                            measure_text_width_gdi(dc, price_str, fonts.title)
                        };
                        let actual_price_w =
                            raw_p_w.min((avail_w - sc(40)).max(sc(30))).min(avail_w);
                        let price_rc = RECT {
                            left: pad,
                            top: row2_y,
                            right: pad + actual_price_w,
                            bottom: row2_y + sc(26),
                        };
                        let chg_left = (price_rc.right + gap_pc).min(avail_right);
                        assert!(
                            actual_price_w >= raw_p_w,
                            "dpi={dpi} lang={lang:?} badge={badge} price={price_str}: price width truncated ({actual_price_w} < {raw_p_w})"
                        );
                        assert!(
                            price_rc.right + gap_pc <= chg_left && chg_left < avail_right,
                            "dpi={dpi} lang={lang:?} badge={badge}: change rect [{chg_left}, {avail_right}] invalid or overlaps price"
                        );
                        assert!(
                            avail_right <= st_left - sc(10),
                            "dpi={dpi} lang={lang:?} badge={badge}: change rect overlaps market status badge"
                        );
                    }
                }
            }
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn price_fg_color_sign_and_norm_zero_pct_stay_consistent_across_layers() {
    use crate::win32_util::{norm_zero_pct, price_change_sign, price_colors, price_fg_color};

    for dark in [false, true] {
        for red_up in [false, true] {
            let up_col = price_colors(dark, red_up).fg;
            let down_col = price_colors(dark, !red_up).fg;
            let flat_col = price_fg_color(dark, red_up, 0.0);

            // 上漲 (+1.25)
            assert_eq!(price_fg_color(dark, red_up, 1.25), up_col);
            assert_eq!(price_change_sign(1.25), "+");
            assert!(norm_zero_pct(1.25) > 0.0);
            assert_eq!(format_pct_value(1.25, norm_zero_pct(1.25) > 0.0), "+1.25%");

            // 下跌 (-1.25)
            assert_eq!(price_fg_color(dark, red_up, -1.25), down_col);
            assert_eq!(price_change_sign(-1.25), "");
            assert!(norm_zero_pct(-1.25) < 0.0);
            assert_eq!(
                format_pct_value(-1.25, norm_zero_pct(-1.25) > 0.0),
                "-1.25%"
            );

            // 平盤 (0.0, -0.0, 1e-9) 須與主視窗一致：中性灰且無 + 號
            for flat in [0.0, -0.0, 1e-9, -1e-9] {
                assert_eq!(
                    price_fg_color(dark, red_up, flat),
                    flat_col,
                    "flat={flat} must match neutral flat color"
                );
                assert_ne!(flat_col, up_col);
                assert_ne!(flat_col, down_col);
                assert_eq!(price_change_sign(flat), "");
                assert_eq!(norm_zero_pct(flat), 0.0);
                assert_eq!(format_pct_value(flat, norm_zero_pct(flat) > 0.0), "0.00%");
            }

            // 非有限值 (NaN) 亦回傳中性灰與無正負號
            assert_eq!(price_fg_color(dark, red_up, f64::NAN), flat_col);
            assert_eq!(price_change_sign(f64::NAN), "");
            assert_eq!(norm_zero_pct(f64::NAN), 0.0);
            assert_eq!(
                format_pct_value(f64::NAN, norm_zero_pct(f64::NAN) > 0.0),
                "--"
            );
        }
    }
}

#[test]
fn active_pos_edit_guard_enforces_mutual_exclusion_and_cleans_stale_hwnds() {
    let cls = to_wide("STATIC");
    let title = to_wide("");
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let w1 = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        let w2 = CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            1,
            1,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        assert!(!w1.is_null() && !w2.is_null());

        let key = "TEST_GUARD_TW:2330";
        {
            let _guard = try_acquire_pos_edit(key, w1).expect("first acquire should succeed");
            assert!(
                try_acquire_pos_edit(key, w2).is_err(),
                "second acquire for same key must fail"
            );
            assert!(focus_active_edit_or_detail_modal_for_key(key));
            assert!(!focus_active_edit_or_detail_modal_for_key(
                "TEST_GUARD_US:NONE"
            ));
        }

        // Guard drop 後可重新取得
        assert!(!focus_active_edit_or_detail_modal_for_key(key));
        let leaked_guard = try_acquire_pos_edit(key, w1).expect("re-acquire after drop");
        std::mem::forget(leaked_guard);

        // 若原持有視窗已銷毀，註冊表應自動清理失效控制代碼並允許重新取得
        DestroyWindow(w1);
        assert!(!focus_active_edit_or_detail_modal_for_key(key));
        {
            let _guard2 = try_acquire_pos_edit(key, w2).expect("stale hwnd should be cleaned up");
        }
        DestroyWindow(w2);
    }
}

#[test]
fn draw_kv_rows_3col_prioritizes_value_and_records_ellipsis_tooltip() {
    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        for &lang in &[Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            for &dpi in &[96u32, 120, 144, 168, 192, 240, 288] {
                let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
                let fonts = DetailFonts::new(dpi, lang);

                // 較窄的 3 欄卡片（寬度 340px -> 每欄 ~94px），強制觸發標籤縮略並驗證數值優先權與 tooltip
                let narrow_card = RECT {
                    left: 0,
                    top: 0,
                    right: sc(340),
                    bottom: sc(104),
                };
                let lbl_gap = sc(6);
                let cell_w = ((narrow_card.right - narrow_card.left) - sc(28) - sc(20)) / 3;
                let val_str = "42,589.12".to_string();
                let v_std_w = measure_text_width_gdi(dc, &val_str, fonts.body_bold);
                let v_min_w = measure_text_width_gdi(dc, &val_str, fonts.badge);
                let prev_lbl = lang.lbl_prev_close_price();
                let raw_lbl_w = measure_text_width_gdi(dc, prev_lbl, fonts.small) + lbl_gap;
                let (actual_lbl_w, lbl_draw_w, val_avail_w) =
                    allocate_kv_cell_widths(cell_w, raw_lbl_w, v_std_w, v_min_w, sc(38), lbl_gap);
                assert!(actual_lbl_w >= lbl_draw_w);
                assert!(
                    val_avail_w >= v_min_w.min(cell_w - sc(38).min((cell_w * 45) / 100)),
                    "lang={lang:?} dpi={dpi}: 3col val_avail_w ({val_avail_w}) < protected floor"
                );

                let rows = [
                    (
                        KvCell::new(lang.lbl_open_price(), "42,589.12".to_string(), 0),
                        KvCell::new(lang.lbl_high_price(), "42,710.50".to_string(), 0),
                        KvCell::new(lang.volume(), "3.21B".to_string(), 0),
                    ),
                    (
                        KvCell::new(prev_lbl, val_str.clone(), 0),
                        KvCell::new(lang.lbl_low_price(), "42,350.00".to_string(), 0),
                        KvCell::new(lang.lbl_amplitude(), "0.85%".to_string(), 0),
                    ),
                ];
                let mut tooltips = Vec::new();
                draw_kv_rows_3col(dc, &narrow_card, sc(44), &rows, &fonts, 0, &mut tooltips);
                if actual_lbl_w < raw_lbl_w {
                    assert!(
                        tooltips
                            .iter()
                            .any(|t| t.text.contains(prev_lbl) && t.text.contains(&val_str)),
                        "lang={lang:?} dpi={dpi}: expected 3col tooltip containing '{prev_lbl}' and '{val_str}', got {:?}",
                        tooltips.iter().map(|t| &t.text).collect::<Vec<_>>()
                    );
                }
            }
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn crosshair_readout_closed_tag_and_chart_labels_fit_560px_across_dpi_and_langs() {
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
            let readout_avail = min_win_w - pad * 2 - sc(24);
            let plot_avail_min = sc(400);

            for &lang in &langs {
                let fonts = DetailFonts::new(dpi, lang);

                // 1) 十字準線查價列 (crosshair_price / crosshair_change / crosshair_vol) 於 560px
                let readout_msg = format!(
                    "10:30   {} 12,345.67   {} +123.45 (+1.01%)   {} {}",
                    lang.crosshair_price(),
                    lang.crosshair_change(),
                    lang.crosshair_vol(),
                    format_compact_volume(123_456_789, lang)
                );
                let fits_readout = measure_text_width_gdi(dc, &readout_msg, fonts.small_bold)
                    <= readout_avail
                    || measure_text_width_gdi(dc, &readout_msg, fonts.badge) <= readout_avail;
                assert!(
                    fits_readout,
                    "dpi={dpi} lang={lang:?}: crosshair readout '{readout_msg}' overflows {readout_avail}"
                );

                // 2) 收盤標題 + 交易日標籤 ("12/14") 並排寬度
                let title_avail = half_w - sc(28);
                let closed_title = lang.detail_market_card_closed();
                let title_w = measure_text_width_gdi(dc, closed_title, fonts.card_title);
                let tag_txt = lang.detail_trading_day_tag("12/14");
                let tag_avail = title_avail - title_w - sc(8);
                assert!(
                    tag_avail > 0,
                    "dpi={dpi} lang={lang:?}: no room for trading day tag after '{closed_title}'"
                );
                let tag_fits = measure_text_width_gdi(dc, &tag_txt, fonts.small) <= tag_avail
                    || measure_text_width_gdi(dc, &tag_txt, fonts.badge) <= tag_avail;
                assert!(
                    tag_fits,
                    "dpi={dpi} lang={lang:?}: closed tag '{tag_txt}' overflows tag_avail={tag_avail}"
                );

                // 3) 走勢圖昨收虛線標籤 (chart_prev_close)、載入中 (chart_loading) 與無資料 (chart_no_data)
                let prev_lbl = format!("{} 12,345.67", lang.chart_prev_close());
                let prev_w = measure_text_width_gdi(dc, &prev_lbl, fonts.small);
                assert!(
                    prev_w + sc(6) <= plot_avail_min - sc(8),
                    "dpi={dpi} lang={lang:?}: chart_prev_close '{prev_lbl}' overflows"
                );
                assert!(
                    measure_text_width_gdi(dc, lang.chart_loading(), fonts.small) <= readout_avail
                        && measure_text_width_gdi(dc, lang.chart_loading(), fonts.body)
                            <= plot_avail_min,
                    "dpi={dpi} lang={lang:?}: chart_loading overflows"
                );
                assert!(
                    measure_text_width_gdi(dc, lang.chart_no_data(), fonts.body) <= plot_avail_min,
                    "dpi={dpi} lang={lang:?}: chart_no_data overflows"
                );
            }
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn map_chart_point_at_pos_filters_nan_and_bounds() {
    let t0 = DateTime::parse_from_rfc3339("2026-06-15T09:00:00+08:00")
        .unwrap()
        .timestamp();
    let t1 = t0 + 30 * 60;
    let t2 = t0 + 60 * 60;
    let t_end = DateTime::parse_from_rfc3339("2026-06-15T13:30:00+08:00")
        .unwrap()
        .timestamp();
    let pts = vec![
        crate::quote::IntradayPoint {
            ts: t0,
            price: 100.0,
            volume: 10,
        },
        crate::quote::IntradayPoint {
            ts: t1,
            price: f64::NAN,
            volume: 20,
        },
        crate::quote::IntradayPoint {
            ts: t2,
            price: 102.0,
            volume: 30,
        },
    ];
    let chart = dummy_chart(
        Market::Tw,
        pts,
        Some(TradingPeriod {
            reg_start: t0,
            reg_end: t_end,
            ..Default::default()
        }),
    );
    let plot_rect = RECT {
        left: 0,
        top: 10,
        right: 540,
        bottom: 200,
    };

    // 有效點位 (t0 位於 x=0, t2 位於 x=120) 可正確命中
    assert_eq!(
        map_chart_point_at_pos(&chart, Market::Tw, false, &plot_rect, 0, 50, 12),
        Some(0)
    );
    assert_eq!(
        map_chart_point_at_pos(&chart, Market::Tw, false, &plot_rect, 120, 50, 12),
        Some(2)
    );

    // NaN 點位 (t1 位於 x=60) 必須被過濾為 None
    assert_eq!(
        map_chart_point_at_pos(&chart, Market::Tw, false, &plot_rect, 60, 50, 12),
        None
    );

    // 超出 plot_rect 邊界回傳 None
    assert_eq!(
        map_chart_point_at_pos(&chart, Market::Tw, false, &plot_rect, 0, 5, 12),
        None
    );
    assert_eq!(
        map_chart_point_at_pos(&chart, Market::Tw, false, &plot_rect, 600, 50, 12),
        None
    );
}

#[test]
fn detail_palette_matches_price_colors_across_themes() {
    for dark in [false, true] {
        for is_red_up in [false, true] {
            let pal = super::paint::build_detail_palette(dark, is_red_up);
            let up = crate::win32_util::price_colors(dark, is_red_up);
            let down = crate::win32_util::price_colors(dark, !is_red_up);
            assert_eq!(pal.up_col, up.fg);
            assert_eq!(pal.up_fill, up.fill);
            assert_eq!(pal.down_col, down.fg);
            assert_eq!(pal.down_fill, down.fill);
            assert_ne!(pal.bg_col, pal.text_primary);
            assert_ne!(pal.card_bg, pal.text_primary);
        }
    }
    let light_pal = super::paint::build_detail_palette(false, true);
    let dark_pal = super::paint::build_detail_palette(true, true);
    assert_ne!(light_pal.bg_col, dark_pal.bg_col);
    assert_ne!(light_pal.card_bg, dark_pal.card_bg);
}

#[test]
fn detail_light_palette_uses_light_surface_tokens() {
    let light = crate::win32_util::LIGHT_SURFACE;
    for is_red_up in [false, true] {
        let pal = super::paint::build_detail_palette(false, is_red_up);
        assert_eq!(pal.bg_col, light.bg);
        assert_eq!(pal.card_bg, light.card_bg);
        assert_eq!(pal.card_border, light.card_border);
        assert_eq!(pal.text_muted, light.text_muted);
        assert_eq!(pal.text_dim, light.text_dim);
        assert_eq!(pal.div_col, light.divider);
        assert_eq!(pal.grid_col, light.grid);
    }
}

#[test]
fn chart_volume_scale_cap_handles_empty_short_flat_and_closing_spike() {
    use super::paint::chart_volume_scale_cap;

    // 空輸入與全 0 成交量保底回傳 1
    assert_eq!(chart_volume_scale_cap(Vec::<u64>::new()), 1);
    assert_eq!(chart_volume_scale_cap([0, 0, 0]), 1);

    // 樣本數 < 10（開盤初期）不觸發封頂，維持純線性最大值
    assert_eq!(chart_volume_scale_cap([50, 40, 60, 5000]), 5000);

    // 平穩個股（最高根未超過 p98 的 1.5 倍）不觸發封頂
    let flat: Vec<u64> = (1..=60).map(|i| 100 + (i % 40) * 5).collect();
    let flat_max = *flat.iter().max().unwrap();
    assert_eq!(chart_volume_scale_cap(flat), flat_max);

    // 台股／美股通用：單根極端爆量（盤中 100..200、開/尾盤 12,000）→ 依 p98 * 1.15 封頂
    let mut with_spike: Vec<u64> = (0..269).map(|i| 100 + (i % 101)).collect();
    with_spike.push(12_000);
    let cap = chart_volume_scale_cap(with_spike);
    assert!(
        (200..=240).contains(&cap),
        "extreme spike should be capped near p98*1.15 (~230), got {cap}"
    );
}
