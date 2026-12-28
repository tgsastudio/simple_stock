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

#[test]
fn strip_main_window_intraday_points_frees_capacity() {
    let mut q = mk_quote("NVDA", Market::Us, 150.0);
    q.intraday_points.push(crate::quote::IntradayPoint {
        ts: 1_700_000_000,
        price: 150.0,
        volume: 100,
    });
    assert!(!q.intraday_points.is_empty());
    strip_main_window_intraday_points(&mut q);
    assert!(q.intraday_points.is_empty());
    assert_eq!(q.intraday_points.capacity(), 0);
}

#[test]
fn resolve_window_pos_in_bounds_preserves_dwm_negative_and_clamps_offscreen() {
    let rect = |x: f32, y: f32| WindowRect {
        x,
        y,
        width: 480.0,
        height: 560.0,
    };

    // 單螢幕 (0, 0, 1920, 1080)：DWM 隱形邊框負座標完整保留不被夾成 0
    let single = (0, 0, 1920, 1080);
    assert_eq!(
        resolve_window_pos_in_bounds(&rect(-7.0, 0.0), single),
        (-7, 0)
    );
    assert_eq!(
        resolve_window_pos_in_bounds(&rect(-14.0, -8.0), single),
        (-14, -8)
    );

    // 雙螢幕負座標 (-1920, 0, 3840, 1080)：左側副螢幕 DWM 邊框座標完整保留
    let dual = (-1920, 0, 3840, 1080);
    assert_eq!(
        resolve_window_pos_in_bounds(&rect(-1927.0, 100.0), dual),
        (-1927, 100)
    );

    // 完全離屏座標安全夾回可視範圍
    let (cx, cy) = resolve_window_pos_in_bounds(&rect(-5000.0, 9999.0), single);
    assert_eq!((cx, cy), (0, 1080 - 120));
    let (dx, dy) = resolve_window_pos_in_bounds(&rect(-5000.0, 9999.0), dual);
    assert_eq!((dx, dy), (-1920, 1080 - 120));
}

#[test]
fn remap_hit_rects_indices_swaps_all_stock_targets_only() {
    let dummy_rect = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 40,
    };
    let mut hits = vec![
        HitRect {
            rect: dummy_rect,
            target: HitTarget::StockCard(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::DragHandle(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::OpenQuote(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::EditPos(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::StockCard(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::DragHandle(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::OpenQuote(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::EditPos(2),
        },
        // 無關股票索引與非股票按鈕應保持不變
        HitRect {
            rect: dummy_rect,
            target: HitTarget::StockCard(5),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::Refresh,
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::TogglePin,
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxDragHandle(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::MarketIndex(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::ErrorDetail,
        },
    ];

    remap_hit_rects_indices(&mut hits, &[0, 2], &[2, 0]);

    let targets: Vec<HitTarget> = hits.into_iter().map(|h| h.target).collect();
    assert_eq!(
        targets,
        vec![
            HitTarget::StockCard(2),
            HitTarget::DragHandle(2),
            HitTarget::OpenQuote(2),
            HitTarget::EditPos(2),
            HitTarget::StockCard(0),
            HitTarget::DragHandle(0),
            HitTarget::OpenQuote(0),
            HitTarget::EditPos(0),
            HitTarget::StockCard(5),
            HitTarget::Refresh,
            HitTarget::TogglePin,
            HitTarget::FxDragHandle(0),
            HitTarget::FxCard(2),
            HitTarget::MarketIndex(0),
            HitTarget::ErrorDetail,
        ]
    );
}

#[test]
fn should_prevent_sleep_truth_table() {
    assert!(should_prevent_sleep(ViewMode::Standard, true, false));
    assert!(!should_prevent_sleep(ViewMode::Standard, false, false));
    assert!(!should_prevent_sleep(ViewMode::Standard, true, true));
    assert!(!should_prevent_sleep(ViewMode::Standard, false, true));
    assert!(!should_prevent_sleep(ViewMode::FloatingWidget, true, false));
    assert!(!should_prevent_sleep(
        ViewMode::FloatingWidget,
        false,
        false
    ));
    assert!(!should_prevent_sleep(ViewMode::FloatingWidget, true, true));
    assert!(!should_prevent_sleep(ViewMode::FloatingWidget, false, true));
}

#[test]
fn worker_status_and_error_transitions() {
    use crate::i18n::QuoteErrorKind;

    // 1. Updating + Error -> Updated 且記錄 last_error
    let mut status = WorkerStatus::Updating;
    let mut last_error = None;
    apply_worker_error_event(
        &mut status,
        &mut last_error,
        QuoteError::new(QuoteErrorKind::NetworkTimeout),
    );
    assert_eq!(status, WorkerStatus::Updated);
    assert_eq!(
        last_error.as_ref().and_then(|e| e.quote_kind()),
        Some(QuoteErrorKind::NetworkTimeout)
    );

    // 2. Initializing + Error -> Updated 且記錄 last_error
    status = WorkerStatus::Initializing;
    last_error = None;
    apply_worker_error_event(
        &mut status,
        &mut last_error,
        QuoteError::new(QuoteErrorKind::TwConnectionFailed),
    );
    assert_eq!(status, WorkerStatus::Updated);
    assert_eq!(
        last_error.as_ref().and_then(|e| e.quote_kind()),
        Some(QuoteErrorKind::TwConnectionFailed)
    );

    // 3. Status(Updated) -> 清除報價錯誤 last_error
    apply_worker_status_event(&mut status, &mut last_error, WorkerStatus::Updated);
    assert_eq!(status, WorkerStatus::Updated);
    assert!(last_error.is_none());

    // 4. Status(Updating) 不會清除既有錯誤，Status(IdleClosed) 才清除報價錯誤 last_error
    apply_worker_error_event(
        &mut status,
        &mut last_error,
        QuoteError::new(QuoteErrorKind::NetworkConnect),
    );
    apply_worker_status_event(&mut status, &mut last_error, WorkerStatus::Updating);
    assert_eq!(status, WorkerStatus::Updating);
    assert!(last_error.is_some());

    apply_worker_status_event(&mut status, &mut last_error, WorkerStatus::IdleClosed);
    assert_eq!(status, WorkerStatus::IdleClosed);
    assert!(last_error.is_none());

    // 5. Status(Updated / IdleClosed) 不可清除未解決的 SaveError
    last_error = Some(AppError::Save(SaveError::DpapiFailed));
    apply_worker_status_event(&mut status, &mut last_error, WorkerStatus::Updated);
    assert!(matches!(
        last_error,
        Some(AppError::Save(SaveError::DpapiFailed))
    ));
    apply_worker_status_event(&mut status, &mut last_error, WorkerStatus::IdleClosed);
    assert!(matches!(
        last_error,
        Some(AppError::Save(SaveError::DpapiFailed))
    ));
}

#[test]
fn worker_error_and_refresh_preserve_unresolved_save_error() {
    use crate::i18n::QuoteErrorKind;

    // apply_worker_error_event 不可覆蓋未解決的 SaveError，但仍須將 Updating 轉為 Updated
    let mut status = WorkerStatus::Updating;
    let mut last_error = Some(AppError::Save(SaveError::DpapiFailed));
    apply_worker_error_event(
        &mut status,
        &mut last_error,
        QuoteError::new(QuoteErrorKind::NetworkTimeout),
    );
    assert_eq!(status, WorkerStatus::Updated);
    assert!(matches!(
        last_error,
        Some(AppError::Save(SaveError::DpapiFailed))
    ));

    // clear_quote_error_on_refresh 僅清除 QuoteError，保留 SaveError 與 None
    let mut quote_err = Some(AppError::Quote(QuoteError::new(
        QuoteErrorKind::NetworkConnect,
    )));
    clear_quote_error_on_refresh(&mut quote_err);
    assert!(quote_err.is_none());

    let mut save_err = Some(AppError::Save(SaveError::DpapiFailed));
    clear_quote_error_on_refresh(&mut save_err);
    assert!(matches!(
        save_err,
        Some(AppError::Save(SaveError::DpapiFailed))
    ));

    let mut no_err = None;
    clear_quote_error_on_refresh(&mut no_err);
    assert!(no_err.is_none());
}

#[test]
fn app_error_save_localizes_via_save_error_describe_across_all_langs() {
    let err = AppError::Save(SaveError::RenameFailed("locked".to_string()));
    for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
        let expected = SaveError::RenameFailed("locked".to_string()).describe(lang);
        assert!(!expected.is_empty());
        assert_eq!(err.summary(lang), expected);
        assert_eq!(err.diagnostic(lang), expected);
    }
}

#[test]
fn try_save_once_with_retry_retries_once_on_error() {
    let mut attempts = 0;
    let res = try_save_once_with_retry(|| {
        attempts += 1;
        Ok(())
    });
    assert_eq!(res, Ok(()));
    assert_eq!(attempts, 1);

    let mut attempts = 0;
    let res = try_save_once_with_retry(|| {
        attempts += 1;
        if attempts == 1 {
            Err(SaveError::RenameFailed("transient".to_string()))
        } else {
            Ok(())
        }
    });
    assert_eq!(res, Ok(()));
    assert_eq!(attempts, 2);

    let mut attempts = 0;
    let res = try_save_once_with_retry(|| {
        attempts += 1;
        Err(SaveError::DpapiFailed)
    });
    assert_eq!(res, Err(SaveError::DpapiFailed));
    assert_eq!(attempts, 2);
}

#[test]
fn compute_list_bottom_clamps_to_list_top_and_respects_status_bar() {
    // 正常視窗高度：清單下緣止於狀態列與邊距之上
    assert_eq!(compute_list_bottom(560, 24, 4, 120), 532);
    assert_eq!(compute_list_bottom(400, 0, 8, 96), 392);

    // 最小高度且開啟大盤指數時，list_top 可能接近或高於視窗可用底線；
    // list_bottom 須夾限於 list_top（不強推 +40px 覆蓋狀態列）
    let bottom = compute_list_bottom(220, 24, 4, 210);
    assert_eq!(bottom, 210);
    assert!(bottom <= 210);

    // 剛好貼齊狀態列邊界時
    assert_eq!(compute_list_bottom(238, 24, 4, 210), 210);

    // 極端極矮高度（height - bottom_bar_h - bottom_gap < 0）仍夾限為 list_top
    assert_eq!(compute_list_bottom(20, 24, 4, 180), 180);
}

#[test]
fn remap_fx_hit_rects_indices_swaps_fx_targets_only() {
    let dummy_rect = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 40,
    };
    let mut hits = vec![
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxDragHandle(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxDragHandle(2),
        },
        // 範圍外匯率索引與非匯率目標應保持不變
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(5),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxConverterBar,
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::StockCard(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::DragHandle(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::Refresh,
        },
    ];

    remap_fx_hit_rects_indices(&mut hits, &[0, 2], &[2, 0]);

    let targets: Vec<HitTarget> = hits.into_iter().map(|h| h.target).collect();
    assert_eq!(
        targets,
        vec![
            HitTarget::FxCard(2),
            HitTarget::FxDragHandle(2),
            HitTarget::FxCard(0),
            HitTarget::FxDragHandle(0),
            HitTarget::FxCard(5),
            HitTarget::FxConverterBar,
            HitTarget::StockCard(0),
            HitTarget::DragHandle(2),
            HitTarget::Refresh,
        ]
    );
}

#[test]
fn should_show_bottom_bar_truth_table() {
    assert!(should_show_bottom_bar(ViewMode::Standard, false, false));
    assert!(should_show_bottom_bar(ViewMode::Standard, true, false));
    assert!(should_show_bottom_bar(ViewMode::Standard, false, true));
    assert!(should_show_bottom_bar(ViewMode::Standard, true, true));

    assert!(!should_show_bottom_bar(
        ViewMode::FloatingWidget,
        false,
        false
    ));
    assert!(should_show_bottom_bar(
        ViewMode::FloatingWidget,
        true,
        false
    ));
    assert!(should_show_bottom_bar(
        ViewMode::FloatingWidget,
        false,
        true
    ));
    assert!(should_show_bottom_bar(ViewMode::FloatingWidget, true, true));
}

#[test]
fn remap_hit_rects_indices_multi_item_shift_0_to_3_and_3_to_0() {
    let dummy_rect = RECT {
        left: 0,
        top: 0,
        right: 100,
        bottom: 40,
    };
    let make_stock_hits = |indices: &[usize]| -> Vec<HitRect> {
        let mut out = Vec::new();
        for &i in indices {
            out.push(HitRect {
                rect: dummy_rect,
                target: HitTarget::StockCard(i),
            });
            out.push(HitRect {
                rect: dummy_rect,
                target: HitTarget::DragHandle(i),
            });
            out.push(HitRect {
                rect: dummy_rect,
                target: HitTarget::OpenQuote(i),
            });
            out.push(HitRect {
                rect: dummy_rect,
                target: HitTarget::EditPos(i),
            });
        }
        out.push(HitRect {
            rect: dummy_rect,
            target: HitTarget::Refresh,
        });
        out
    };

    // 1) 將第 0 項拖移至第 3 項位置：old_visible=[0,1,2,3] -> new_visible=[1,2,3,0]
    let mut hits_fwd = make_stock_hits(&[0, 1, 2, 3]);
    remap_hit_rects_indices(&mut hits_fwd, &[0, 1, 2, 3], &[1, 2, 3, 0]);
    let targets_fwd: Vec<HitTarget> = hits_fwd.into_iter().map(|h| h.target).collect();
    assert_eq!(
        targets_fwd,
        vec![
            HitTarget::StockCard(1),
            HitTarget::DragHandle(1),
            HitTarget::OpenQuote(1),
            HitTarget::EditPos(1),
            HitTarget::StockCard(2),
            HitTarget::DragHandle(2),
            HitTarget::OpenQuote(2),
            HitTarget::EditPos(2),
            HitTarget::StockCard(3),
            HitTarget::DragHandle(3),
            HitTarget::OpenQuote(3),
            HitTarget::EditPos(3),
            HitTarget::StockCard(0),
            HitTarget::DragHandle(0),
            HitTarget::OpenQuote(0),
            HitTarget::EditPos(0),
            HitTarget::Refresh,
        ]
    );

    // 2) 將第 3 項拖移至第 0 項位置：old_visible=[0,1,2,3] -> new_visible=[3,0,1,2]
    let mut hits_bwd = make_stock_hits(&[0, 1, 2, 3]);
    remap_hit_rects_indices(&mut hits_bwd, &[0, 1, 2, 3], &[3, 0, 1, 2]);
    let targets_bwd: Vec<HitTarget> = hits_bwd.into_iter().map(|h| h.target).collect();
    assert_eq!(
        targets_bwd,
        vec![
            HitTarget::StockCard(3),
            HitTarget::DragHandle(3),
            HitTarget::OpenQuote(3),
            HitTarget::EditPos(3),
            HitTarget::StockCard(0),
            HitTarget::DragHandle(0),
            HitTarget::OpenQuote(0),
            HitTarget::EditPos(0),
            HitTarget::StockCard(1),
            HitTarget::DragHandle(1),
            HitTarget::OpenQuote(1),
            HitTarget::EditPos(1),
            HitTarget::StockCard(2),
            HitTarget::DragHandle(2),
            HitTarget::OpenQuote(2),
            HitTarget::EditPos(2),
            HitTarget::Refresh,
        ]
    );

    // 3) 跨市場混排清單拖移（非當前市場項目夾雜於 idx=1, 3）：old=[0,2,4,5] -> new=[2,4,5,0]
    let mut hits_mixed = make_stock_hits(&[0, 2, 4, 5]);
    remap_hit_rects_indices(&mut hits_mixed, &[0, 2, 4, 5], &[2, 4, 5, 0]);
    let targets_mixed: Vec<HitTarget> = hits_mixed.into_iter().map(|h| h.target).collect();
    assert_eq!(
        targets_mixed,
        vec![
            HitTarget::StockCard(2),
            HitTarget::DragHandle(2),
            HitTarget::OpenQuote(2),
            HitTarget::EditPos(2),
            HitTarget::StockCard(4),
            HitTarget::DragHandle(4),
            HitTarget::OpenQuote(4),
            HitTarget::EditPos(4),
            HitTarget::StockCard(5),
            HitTarget::DragHandle(5),
            HitTarget::OpenQuote(5),
            HitTarget::EditPos(5),
            HitTarget::StockCard(0),
            HitTarget::DragHandle(0),
            HitTarget::OpenQuote(0),
            HitTarget::EditPos(0),
            HitTarget::Refresh,
        ]
    );

    // 4) 匯率清單 4 項移位（0->3 與 3->0）
    let mut fx_hits = vec![
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxDragHandle(0),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(1),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(2),
        },
        HitRect {
            rect: dummy_rect,
            target: HitTarget::FxCard(3),
        },
    ];
    remap_fx_hit_rects_indices(&mut fx_hits, &[0, 1, 2, 3], &[1, 2, 3, 0]);
    assert_eq!(
        fx_hits.iter().map(|h| h.target).collect::<Vec<_>>(),
        vec![
            HitTarget::FxCard(1),
            HitTarget::FxDragHandle(1),
            HitTarget::FxCard(2),
            HitTarget::FxCard(3),
            HitTarget::FxCard(0),
        ]
    );
    remap_fx_hit_rects_indices(&mut fx_hits, &[0, 1, 2, 3], &[3, 0, 1, 2]);
    assert_eq!(
        fx_hits.iter().map(|h| h.target).collect::<Vec<_>>(),
        vec![
            HitTarget::FxCard(0),
            HitTarget::FxDragHandle(0),
            HitTarget::FxCard(1),
            HitTarget::FxCard(2),
            HitTarget::FxCard(3),
        ]
    );
}

#[test]
fn main_window_narrow_layouts_fit_across_dpi_and_langs() {
    use crate::config::RefreshMode;
    use crate::win32_util::price_change_sign;
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetDC, ReleaseDC};

    let currencies = [
        "TWD", "USD", "JPY", "CNY", "EUR", "HKD", "GBP", "KRW", "AUD", "CAD", "SGD", "CHF", "THB",
        "VND", "MYR", "NZD",
    ];

    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        assert!(!dc.is_null());

        let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
        let dpis = [96u32, 120, 144, 168, 192, 240, 288];

        for &dpi in &dpis {
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;

            for &lang in &langs {
                let mut fonts = FontSet::new(dpi, lang);

                // 1. 頂部刷新按鈕（btn_top_refresh，寬度 sc(22)，兩模式共用）與標題剩餘寬度
                let refresh_lbl = lang.btn_top_refresh();
                let refresh_w = measure_text_width_gdi(dc, refresh_lbl, fonts.small);
                let refresh_avail = sc(22) - sc(2);
                assert!(
                    refresh_w > 0 && refresh_w <= refresh_avail,
                    "btn_top_refresh '{refresh_lbl}' overflow @ {dpi}dpi {lang:?}: {refresh_w} > {refresh_avail}"
                );
                let pad = sc(10);
                let gap4 = sc(4);
                let full_title_w = measure_text_width_gdi(dc, "Stock TW", fonts.title);
                // Floating 260px: Close(22) + Set(32) + Add(22) + Ref(22) + Std(34) + Float(36) + 6*gap4
                let float_btns_w = sc(22) + sc(32) + sc(22) + sc(22) + sc(34) + sc(36) + gap4 * 6;
                let float_title_right = (sc(260) - pad - float_btns_w - gap4).max(pad);
                assert!(
                    float_title_right - pad >= sc(40),
                    "Floating260 title_avail too narrow @ {dpi}dpi {lang:?}: {}",
                    float_title_right - pad
                );
                // Standard 300px: Set(32) + Add(22) + Ref(22) + Pin(28) + Std(34) + Float(36) + 6*gap4
                let std_btns_w = sc(32) + sc(22) + sc(22) + sc(28) + sc(34) + sc(36) + gap4 * 6;
                let std_title_right = (sc(300) - pad - std_btns_w - gap4).max(pad);
                assert!(
                    std_title_right - pad >= full_title_w,
                    "Standard300 title_avail ({}) < 'Stock TW' ({full_title_w}) @ {dpi}dpi {lang:?}",
                    std_title_right - pad
                );

                // 2. 篩選分頁文字（filter_tw / filter_us / filter_fx）+ 右側大盤開關，於浮動 260px 與標準 300px
                for (mode_name, win_w, base_tab_px) in
                    [("Floating260", 260, 42), ("Standard300", 300, 48)]
                {
                    let bar_right = sc(win_w) - pad;
                    let mut fx = pad;
                    let base_tab_w = sc(base_tab_px);

                    for (tab_name, lbl, has_open_dot) in [
                        ("filter_tw", lang.filter_tw(), true),
                        ("filter_us", lang.filter_us(), true),
                        ("filter_fx", lang.filter_fx(), false),
                    ] {
                        let tab_w = if has_open_dot {
                            base_tab_w + sc(8)
                        } else {
                            base_tab_w
                        };
                        let txt_avail = if has_open_dot { tab_w - sc(10) } else { tab_w };
                        let tw = measure_text_width_gdi(dc, lbl, fonts.small);
                        assert!(
                            tw <= txt_avail,
                            "{mode_name} {tab_name} '{lbl}' overflow @ {dpi}dpi {lang:?}: {tw} > {txt_avail}"
                        );
                        if has_open_dot {
                            // 開市綠點右緣約在 fr.left + sc(9) + sc(3).max(2) = sc(12)，置中文字不應覆蓋綠點
                            let centered_left_offset = sc(10) + (txt_avail - tw) / 2;
                            let dot_right_offset = sc(9) + sc(3).max(2);
                            assert!(
                                centered_left_offset >= dot_right_offset,
                                "{mode_name} {tab_name} '{lbl}' collides with open dot @ {dpi}dpi {lang:?}: {centered_left_offset} < {dot_right_offset}"
                            );
                        }
                        fx += tab_w + sc(4);
                    }
                    assert!(
                        fx - sc(4) <= bar_right,
                        "{mode_name} filter tabs exceed window width @ {dpi}dpi {lang:?}: {} > {bar_right}",
                        fx - sc(4)
                    );

                    // 大盤指數開關（與分頁列同列右側）不可隱藏亦不可重疊
                    let min_left = fx + sc(4);
                    let toggle_lbl_w =
                        measure_text_width_gdi(dc, lang.toggle_market_indices(), fonts.xs);
                    let toggle_left = bar_right - sc(3) - sc(24) - sc(4) - toggle_lbl_w - sc(3);
                    assert!(
                        toggle_left > min_left,
                        "{mode_name} indices toggle hidden/overlaps tabs @ {dpi}dpi {lang:?}: toggle_left={toggle_left} <= min_left={min_left}"
                    );
                }

                // 2.5 總收益摘要列（label_total_pnl + 金額，含第三階無標籤回退）與底部狀態列（狀態文案 / 錯誤入口 / hint_keyboard）
                for (mode_name, win_w) in [("Floating260", 260), ("Standard300", 300)] {
                    let sum_avail_w = sc(win_w) - pad * 2 - sc(16);
                    for (market, profit, pct) in [
                        (Market::Tw, 12_345_678.0, 123.45),
                        (Market::Us, -12_345_678.0, -45.67),
                        (Market::Tw, -123_456_789.0, -100.0),
                        (Market::Us, -123_456_789.0, -100.0),
                    ] {
                        let sign = price_change_sign(profit);
                        let p = norm_zero_pct(pct);
                        let draw_txt = paint::select_summary_bar_text(
                            dc,
                            &fonts,
                            lang,
                            market,
                            profit,
                            pct,
                            sum_avail_w,
                        );
                        let sum_w = measure_text_width_gdi(dc, &draw_txt, fonts.xs);
                        assert!(
                            sum_w <= sum_avail_w,
                            "{mode_name} summary bar ({market:?}) '{draw_txt}' overflow @ {dpi}dpi {lang:?}: {sum_w} > {sum_avail_w}"
                        );
                        let pct_suffix = format!("({sign}{p:.2}%)");
                        assert!(
                            draw_txt.ends_with(&pct_suffix),
                            "{mode_name} summary bar ({market:?}) '{draw_txt}' missing return pct '{pct_suffix}' @ {dpi}dpi {lang:?}"
                        );
                    }

                    // 底部狀態列（對應所有 RefreshMode 右側標籤保留寬度）
                    for rm in RefreshMode::all() {
                        let refresh_txt = lang.refresh_label(rm);
                        let rw = measure_text_width_gdi(dc, refresh_txt, fonts.small).min(sc(120));
                        let right_left = (sc(win_w) - pad - rw - sc(2)).max(pad);
                        let left_avail = (right_left - sc(8) - pad).max(0);
                        assert!(
                            left_avail >= sc(100),
                            "{mode_name} status left_avail too narrow ({left_avail}) for {rm:?} @ {dpi}dpi {lang:?}"
                        );

                        let updated_sample = format!("{} 12:34:56", lang.status_updated());
                        for st_txt in [
                            lang.status_init(),
                            lang.status_updating(),
                            updated_sample.as_str(),
                            lang.status_idle_closed(),
                        ] {
                            let fits = measure_text_width_gdi(dc, st_txt, fonts.small)
                                <= left_avail
                                || measure_text_width_gdi(dc, st_txt, fonts.xs) <= left_avail;
                            assert!(
                                fits,
                                "{mode_name} status '{st_txt}' overflow @ {dpi}dpi {lang:?} ({rm:?}): avail={left_avail}"
                            );
                        }

                        let err_prefix = format!("⚠ [{}]", lang.hint_view_error());
                        let err_prefix_w = measure_text_width_gdi(dc, &err_prefix, fonts.small);
                        assert!(
                            err_prefix_w <= left_avail,
                            "{mode_name} error entry prefix '{err_prefix}' overflow @ {dpi}dpi {lang:?}: {err_prefix_w} > {left_avail}"
                        );
                    }
                }

                // Standard 預設寬度 (480px) 底部狀態列：hint_keyboard 與 status_config_readonly 須完整容納
                {
                    let rw_max = RefreshMode::all()
                        .into_iter()
                        .map(|rm| {
                            measure_text_width_gdi(dc, lang.refresh_label(rm), fonts.small)
                                .min(sc(120))
                        })
                        .max()
                        .unwrap_or(0);
                    let std480_left_avail =
                        ((sc(480) - pad - rw_max - sc(2)).max(pad) - sc(8) - pad).max(0);
                    for txt in [lang.hint_keyboard(), lang.status_config_readonly()] {
                        let fits = measure_text_width_gdi(dc, txt, fonts.small)
                            <= std480_left_avail
                            || measure_text_width_gdi(dc, txt, fonts.xs) <= std480_left_avail;
                        assert!(
                            fits,
                            "Standard480 '{txt}' overflow @ {dpi}dpi {lang:?}: avail={std480_left_avail}"
                        );
                    }
                }

                // 3. 窄寬度（260px 浮動最小寬 / 300px 標準最小寬，含捲軸保留 sc(8)）卡片第 3 列大額損益與虧損警示膠囊
                for (mode_name, win_w, allow_drag) in
                    [("Floating260", 260, false), ("Standard300", 300, true)]
                {
                    let sb_reserve = sc(8);
                    let card_left = pad;
                    let card_right = sc(win_w) - pad - sb_reserve;
                    let lx = card_left + sc(10) + if allow_drag { sc(22) } else { 0 };
                    let right_pad = card_right - sc(10);
                    let mid_x = card_left + (card_right - card_left) / 2 + sc(8);
                    let right_left = mid_x - sc(18);
                    let gap = sc(6);
                    let row3_w = (right_pad - lx).max(0);
                    let min_hold_w = sc(64).min((row3_w - gap).max(0) * 35 / 100);
                    let pnl_max_left = (right_left - sc(42))
                        .max(lx + min_hold_w + gap)
                        .min(right_pad);
                    let pnl_avail_w = (right_pad - pnl_max_left).max(0);

                    assert!(
                        min_hold_w >= sc(48),
                        "{mode_name} min_hold_w too narrow @ {dpi}dpi {lang:?}: {min_hold_w}"
                    );

                    for (case_name, profit, pct, is_loss_alert) in [
                        ("large_gain", 12_345_678.0, 123.45, false),
                        ("large_loss", -12_345_678.0, -45.67, false),
                        ("loss_alert_pill", -12_345_678.0, -45.67, true),
                    ] {
                        let p_sign = price_change_sign(profit);
                        let disp_pct = norm_zero_pct(pct);
                        let format_pnl = |amt: String, with_label: bool| {
                            let prefix = if is_loss_alert {
                                if with_label {
                                    format!("⚠ {} ", lang.label_pnl())
                                } else {
                                    "⚠ ".to_string()
                                }
                            } else if with_label {
                                format!("{} ", lang.label_pnl())
                            } else {
                                String::new()
                            };
                            format!("{prefix}{p_sign}{amt} ({p_sign}{disp_pct:.2}%)")
                        };
                        let full_pnl_txt = format_pnl(format_number(profit, 0), true);
                        let pill_pad = if is_loss_alert { sc(12) } else { 0 };
                        let pnl_text_avail = (pnl_avail_w - pill_pad).max(0);
                        let fits_pnl = |s: &str| {
                            measure_text_width_gdi(dc, s, fonts.small_bold) <= pnl_text_avail
                                || measure_text_width_gdi(dc, s, fonts.xs_bold) <= pnl_text_avail
                        };
                        let pnl_txt = if fits_pnl(&full_pnl_txt) {
                            full_pnl_txt
                        } else {
                            let compact_amt = format_compact_amount(profit, lang);
                            let compact_labeled = format_pnl(compact_amt.clone(), true);
                            if fits_pnl(&compact_labeled) {
                                compact_labeled
                            } else {
                                format_pnl(compact_amt, false)
                            }
                        };
                        let pnl_font = if measure_text_width_gdi(dc, &pnl_txt, fonts.small_bold)
                            <= pnl_text_avail
                        {
                            fonts.small_bold
                        } else {
                            fonts.xs_bold
                        };
                        let pnl_tw = measure_text_width_gdi(dc, &pnl_txt, pnl_font);

                        assert!(
                            pnl_tw <= pnl_text_avail,
                            "{mode_name} {case_name} '{pnl_txt}' overflow @ {dpi}dpi {lang:?}: {pnl_tw} > {pnl_text_avail}"
                        );

                        let hold_right = if is_loss_alert {
                            let pill_left = (right_pad - pnl_tw - sc(12)).max(pnl_max_left);
                            assert!(
                                pill_left >= pnl_max_left,
                                "{mode_name} {case_name} pill_left < pnl_max_left @ {dpi}dpi {lang:?}"
                            );
                            (pill_left - gap).max(lx)
                        } else {
                            let pnl_actual_left = (right_pad - pnl_tw).max(pnl_max_left);
                            (pnl_actual_left - gap).max(lx)
                        };
                        let hold_avail = hold_right - lx;
                        assert!(
                            hold_avail >= min_hold_w,
                            "{mode_name} {case_name} hold_avail crushed @ {dpi}dpi {lang:?}: {hold_avail} < {min_hold_w}"
                        );
                    }

                    // 4. 匯率卡片窄寬版面（代碼、匯率、漲跌與最長貨幣對名稱保留區）
                    let is_compact = !allow_drag;
                    let sx = lx + if is_compact { 0 } else { sc(30) };
                    let rate_min_left = (sx + sc(58)).min(right_pad);
                    let max_rate_w = (right_pad - rate_min_left).max(0);
                    let rate_str = "32.5000";
                    let rate_w = measure_text_width_gdi(dc, rate_str, fonts.price).min(max_rate_w);
                    let rate_left = (right_pad - rate_w).max(rate_min_left);
                    let code_avail = (rate_left - sc(8) - sx).max(0);
                    let sample_code = "USD/TWD";
                    assert!(
                        measure_text_width_gdi(dc, sample_code, fonts.name) <= code_avail,
                        "{mode_name} FX code '{sample_code}' clipped @ {dpi}dpi {lang:?}: avail={code_avail}"
                    );

                    let chg_str = if is_compact {
                        "+0.31%"
                    } else {
                        "+0.1234 (+0.31%)"
                    };
                    let max_chg_w = ((card_right - card_left) * 55 / 100).max(sc(48));
                    let chg_fits = measure_text_width_gdi(dc, chg_str, fonts.small) <= max_chg_w
                        || measure_text_width_gdi(dc, chg_str, fonts.xs) <= max_chg_w;
                    assert!(
                        chg_fits,
                        "{mode_name} FX change '{chg_str}' overflow @ {dpi}dpi {lang:?}: max={max_chg_w}"
                    );
                    let chg_w = if measure_text_width_gdi(dc, chg_str, fonts.small) <= max_chg_w {
                        measure_text_width_gdi(dc, chg_str, fonts.small)
                    } else {
                        measure_text_width_gdi(dc, chg_str, fonts.xs).min(max_chg_w)
                    };
                    let name_right = (right_pad - chg_w - sc(8)).max(lx + sc(30));
                    assert!(
                        name_right - lx >= sc(52),
                        "{mode_name} FX pair_name avail too narrow @ {dpi}dpi {lang:?}: {}",
                        name_right - lx
                    );
                    // 驗證最長貨幣對名稱於標準預設寬 (480px) 可完整呈現
                    let longest_pair = currencies
                        .iter()
                        .flat_map(|&b| currencies.iter().map(move |&q| lang.fx_pair_name(b, q)))
                        .max_by_key(|s| measure_text_width_gdi(dc, s, fonts.small))
                        .unwrap();
                    let std480_fx_name_avail = sc(480) - pad * 2 - sc(8) - sc(42) - chg_w - sc(8);
                    assert!(
                        measure_text_width_gdi(dc, &longest_pair, fonts.small)
                            <= std480_fx_name_avail,
                        "Standard480 FX longest pair '{longest_pair}' clipped @ {dpi}dpi {lang:?}: avail={std480_fx_name_avail}"
                    );
                }

                fonts.destroy();
            }
        }

        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn summary_bar_text_three_tier_fallback_across_dpi_and_langs() {
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetDC, ReleaseDC};

    unsafe {
        let screen_dc = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen_dc);
        assert!(!dc.is_null());

        let langs = [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja];
        let dpis = [96u32, 120, 144, 168, 192, 240, 288];
        let profit = -123_456_789.0;
        let pct = -100.0;

        for &dpi in &dpis {
            let sc = |px: i32| ((px as f32) * (dpi as f32) / 96.0).round() as i32;
            let floating_avail_w = sc(260) - sc(10) * 2 - sc(16);

            for &lang in &langs {
                let mut fonts = FontSet::new(dpi, lang);
                let compact_amt = format_compact_amount(profit, lang);

                for (market, cur_code, dec) in [(Market::Tw, "TWD", 0), (Market::Us, "USD", 2)] {
                    // 1. Floating260 大額損益不可超出可用寬度且報酬率不得截斷
                    let float_txt = paint::select_summary_bar_text(
                        dc,
                        &fonts,
                        lang,
                        market,
                        profit,
                        pct,
                        floating_avail_w,
                    );
                    assert!(
                        measure_text_width_gdi(dc, &float_txt, fonts.xs) <= floating_avail_w,
                        "Floating260 summary bar overflow @ {dpi}dpi {lang:?} {market:?}: '{float_txt}'"
                    );
                    assert!(
                        float_txt.ends_with("(-100.00%)"),
                        "Floating260 summary bar missing return pct @ {dpi}dpi {lang:?} {market:?}: '{float_txt}'"
                    );

                    // 2. 驗證三階回退精確切換：完整 -> 精簡含標籤 -> 精簡省略左側標籤
                    let tier1_expected = format!(
                        "{}  |  {cur_code} {} (-100.00%)",
                        lang.label_total_pnl(),
                        format_number(profit, dec)
                    );
                    let tier2_expected = format!(
                        "{}  |  {cur_code} {compact_amt} (-100.00%)",
                        lang.label_total_pnl()
                    );
                    let tier3_expected = format!("{cur_code} {compact_amt} (-100.00%)");

                    let w_tier1 = measure_text_width_gdi(dc, &tier1_expected, fonts.small);
                    assert_eq!(
                        paint::select_summary_bar_text(
                            dc, &fonts, lang, market, profit, pct, w_tier1
                        ),
                        tier1_expected
                    );

                    let w_tier2 = measure_text_width_gdi(dc, &tier2_expected, fonts.xs);
                    assert_eq!(
                        paint::select_summary_bar_text(
                            dc, &fonts, lang, market, profit, pct, w_tier2
                        ),
                        tier2_expected
                    );

                    let w_tier3 = measure_text_width_gdi(dc, &tier3_expected, fonts.xs);
                    assert!(w_tier3 < w_tier2);
                    let got_tier3 = paint::select_summary_bar_text(
                        dc, &fonts, lang, market, profit, pct, w_tier3,
                    );
                    assert_eq!(got_tier3, tier3_expected);
                    assert!(!got_tier3.contains(lang.label_total_pnl()));
                }

                fonts.destroy();
            }
        }

        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }
}

#[test]
fn pin_button_dark_unselected_matches_idle_pill_and_contrasts_active() {
    let (idle_bg, idle_hov, idle_bd, idle_fg) = paint::pin_button_colors(true, false);
    let (act_bg, _, act_bd, act_fg) = paint::pin_button_colors(true, true);

    // 深色模式未選中底色與一般 pill_idle 一致，避免誤認為已點選
    assert_eq!(idle_bg, rgb(28, 34, 46));
    assert_eq!(idle_hov, rgb(46, 44, 36));
    assert_eq!(idle_bd, rgb(78, 66, 40));
    assert_eq!(idle_fg, rgb(172, 148, 96));

    // 與已點選狀態（亮琥珀金）維持明確視覺落差
    assert_ne!(idle_bg, act_bg);
    assert_ne!(idle_bd, act_bd);
    assert_ne!(idle_fg, act_fg);
}

#[test]
fn main_light_surface_and_well_palette_maintain_distinct_contrast() {
    use crate::win32_util::LIGHT_SURFACE;

    let well = paint::well_palette(false);
    assert_eq!(paint::main_light_bg(), LIGHT_SURFACE.bg);
    assert_eq!(well.bg, LIGHT_SURFACE.well_bg);
    assert_eq!(well.hover, LIGHT_SURFACE.well_hover);
    assert_eq!(well.border, LIGHT_SURFACE.well_border);
    assert_eq!(well.line, LIGHT_SURFACE.well_line);

    let surfaces = [
        LIGHT_SURFACE.bg,
        LIGHT_SURFACE.card_bg,
        LIGHT_SURFACE.pill_idle,
        well.bg,
        LIGHT_SURFACE.card_border,
    ];
    for i in 0..surfaces.len() {
        for j in (i + 1)..surfaces.len() {
            assert_ne!(
                surfaces[i], surfaces[j],
                "light surface colors at indices {i} and {j} must remain distinct"
            );
        }
    }
}
