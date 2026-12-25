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
