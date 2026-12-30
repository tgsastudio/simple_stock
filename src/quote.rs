//! 免登入即時報價抓取引擎
//! - 台股：優先透過證交所/櫃買中心公開即時 API 單次批次查詢，查無資料時自動切換 Yahoo Finance 備援。
//! - 美股：透過 Yahoo Finance v8 chart 公開端點查詢（無需登入或 crumb）。

use crate::config::{
    FxPair, Market, MarketIndexSpec, StockItem, TW_MARKET_INDICES, US_MARKET_INDICES,
};
use crate::i18n::{QuoteError, QuoteErrorKind};
use crate::market_hours::TradingPeriod;
use chrono::{Local, Utc};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct QuoteData {
    pub symbol: String,
    pub display_name: String,
    #[allow(dead_code)]
    pub market: Market,
    pub price: f64,
    pub prev_close: f64,
    pub change: f64,
    pub change_percent: f64,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub volume: Option<u64>,
    pub updated_at: String,
    pub source: &'static str,
    pub trading_period: Option<TradingPeriod>,
    pub intraday_points: Vec<IntradayPoint>,
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub symbol: String,
    pub name: String,
    pub market: Market,
    pub exchange: String,
}

#[derive(Debug, Clone)]
pub struct IntradayPoint {
    pub ts: i64,
    pub price: f64,
    pub volume: u64,
}

#[derive(Debug, Clone)]
pub struct IntradayChartData {
    #[allow(dead_code)]
    pub symbol: String,
    pub display_name: String,
    #[allow(dead_code)]
    pub market: Market,
    pub price: f64,
    pub prev_close: f64,
    pub change: f64,
    pub change_percent: f64,
    pub open: Option<f64>,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub volume: Option<u64>,
    pub trading_period: Option<TradingPeriod>,
    pub points: Vec<IntradayPoint>,
    pub updated_at: String,
    pub source: &'static str,
}

pub(crate) const MAX_JSON_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

fn read_json_from_reader<R: std::io::Read>(
    reader: R,
    max_bytes: u64,
) -> Result<Value, std::io::Error> {
    use std::io::Read;
    let mut buf = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("response body exceeds {} bytes limit", max_bytes),
        ));
    }
    serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

pub(crate) fn read_json_limited(
    resp: ureq::Response,
    max_bytes: u64,
) -> Result<Value, std::io::Error> {
    read_json_from_reader(resp.into_reader(), max_bytes)
}

fn create_agent() -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(8))
        .timeout_write(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36");
    if let Ok(tls) = native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(tls));
    }
    builder.build()
}

fn shared_agent_lock() -> &'static std::sync::RwLock<Option<ureq::Agent>> {
    static SHARED_AGENT: std::sync::OnceLock<std::sync::RwLock<Option<ureq::Agent>>> =
        std::sync::OnceLock::new();
    SHARED_AGENT.get_or_init(|| std::sync::RwLock::new(None))
}

pub fn build_agent() -> ureq::Agent {
    let lock = shared_agent_lock();
    if let Ok(guard) = lock.read()
        && let Some(agent) = guard.as_ref()
    {
        return agent.clone();
    }
    let mut guard = lock.write().unwrap_or_else(|e| e.into_inner());
    if let Some(agent) = guard.as_ref() {
        return agent.clone();
    }
    let agent = create_agent();
    *guard = Some(agent.clone());
    agent
}

pub fn reset_shared_agent() {
    let mut guard = shared_agent_lock()
        .write()
        .unwrap_or_else(|e| e.into_inner());
    *guard = None;
}

fn parse_f64_opt(v: Option<&Value>) -> Option<f64> {
    let val = match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == "-" {
                None
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    };
    val.filter(|v| v.is_finite())
}

fn parse_tw_lots_to_shares(v: Option<&Value>) -> Option<u64> {
    let lots = parse_f64_opt(v).filter(|&n| n >= 0.0)?;
    let shares = (lots * 1000.0).round();
    if shares.is_finite() && shares >= 0.0 && shares <= u64::MAX as f64 {
        Some(shares as u64)
    } else {
        None
    }
}

fn pick_non_empty_str<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn url_encode_component(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' => {
                out.push(b as char);
            }
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

pub(crate) fn normalize_tw_code(code: &str) -> &str {
    let trimmed = code.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() > 4 && bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".TWO") {
        &trimmed[..trimmed.len() - 4]
    } else if bytes.len() > 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".TW") {
        &trimmed[..trimmed.len() - 3]
    } else {
        trimmed
    }
}

fn parse_first_book_price(v: Option<&Value>) -> Option<f64> {
    let s = v?.as_str()?;
    for part in s.split('_') {
        if let Some(p) = part.trim().parse::<f64>().ok().filter(|v| v.is_finite())
            && p > 0.0
        {
            return Some(p);
        }
    }
    None
}

fn now_hms() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

/// 過濾股票代碼，僅保留合法代碼字元（英數字與 `.` `-` `_` `^`），防止 URL 參數注入
pub fn sanitize_symbol(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '^'))
        .collect();
    if clean == "." || clean == ".." {
        String::new()
    } else {
        clean
    }
}

pub(crate) fn is_timeout_error(t: &ureq::Transport) -> bool {
    if t.to_string().to_ascii_lowercase().contains("timed out") {
        return true;
    }
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(t);
    while let Some(err) = cur {
        if let Some(io_err) = err.downcast_ref::<std::io::Error>()
            && io_err.kind() == std::io::ErrorKind::TimedOut
        {
            return true;
        }
        cur = err.source();
    }
    false
}

fn should_short_circuit_batch(err: &QuoteError) -> bool {
    matches!(
        err.kind,
        QuoteErrorKind::HttpStatus(429)
            | QuoteErrorKind::NetworkTimeout
            | QuoteErrorKind::NetworkConnect
    )
}

/// 空白自選股僅抓取大盤指數時，若未取消且指數全部失敗，回傳最後錯誤或預設連線錯誤
fn finalize_empty_watchlist_indices_error(
    include_indices: bool,
    indices_empty: bool,
    cancelled: bool,
    last_err: Option<QuoteError>,
    fallback_kind: QuoteErrorKind,
    source: &'static str,
) -> Option<QuoteError> {
    if include_indices && indices_empty && !cancelled {
        Some(last_err.unwrap_or_else(|| QuoteError::new(fallback_kind).with_source(source)))
    } else {
        None
    }
}

/// 將 `ureq::Error` 轉為結構化 `QuoteError`（完整技術錯誤僅存於 `detail` 供診斷複製，不放入 `summary`）
fn ureq_err_to_quote_error(
    err: ureq::Error,
    source: Option<&'static str>,
    target: Option<String>,
    search: bool,
) -> QuoteError {
    let raw_detail = err.to_string();
    let kind = match err {
        ureq::Error::Status(code, _) => QuoteErrorKind::HttpStatus(code),
        ureq::Error::Transport(t) => {
            if search {
                QuoteErrorKind::SearchConnect
            } else if is_timeout_error(&t) {
                QuoteErrorKind::NetworkTimeout
            } else {
                QuoteErrorKind::NetworkConnect
            }
        }
    };
    let mut qe = QuoteError::new(kind).with_detail(raw_detail);
    if let Some(src) = source {
        qe = qe.with_source(src);
    }
    if let Some(tgt) = target {
        qe = qe.with_target(tgt);
    }
    qe
}

fn quote_err_detail(err: &QuoteError) -> String {
    err.detail
        .clone()
        .unwrap_or_else(|| format!("{:?}", err.kind))
}

struct TwBatchAcc<'a> {
    result: HashMap<String, QuoteData>,
    indices_result: HashMap<String, QuoteData>,
    details: Vec<String>,
    any_source_responded: bool,
    last_err: Option<QuoteError>,
    by_code: HashMap<String, Vec<&'a StockItem>>,
    /// 本輪批次中 TWSE/TPEx MIS 已因逾時／連線失敗而短路，後續大盤備援不再重試
    mis_short_circuited: bool,
    /// 本輪批次中 Yahoo 已因逾時／連線失敗而短路，後續大盤備援不再重試
    yahoo_short_circuited: bool,
}

impl<'a> TwBatchAcc<'a> {
    fn new(items: &[&'a StockItem]) -> Self {
        let mut by_code: HashMap<String, Vec<&'a StockItem>> = HashMap::new();
        for &item in items {
            let clean = sanitize_symbol(&item.symbol);
            let code = normalize_tw_code(&clean);
            if !code.is_empty() {
                by_code.entry(code.to_string()).or_default().push(item);
            }
        }
        Self {
            result: HashMap::new(),
            indices_result: HashMap::new(),
            details: Vec::new(),
            any_source_responded: false,
            last_err: None,
            by_code,
            mis_short_circuited: false,
            yahoo_short_circuited: false,
        }
    }

    fn merge_cnyes(
        &mut self,
        cnyes_map: HashMap<String, QuoteData>,
        cnyes_indices: HashMap<String, QuoteData>,
        cnyes_err: Option<QuoteError>,
    ) {
        if !cnyes_map.is_empty() {
            self.any_source_responded = true;
            self.result.extend(cnyes_map);
        }
        self.indices_result.extend(cnyes_indices);
        if let Some(e) = cnyes_err {
            self.details
                .push(format!("Cnyes: {}", quote_err_detail(&e)));
            self.last_err = Some(e);
        }
    }

    fn into_results(
        self,
        items_empty: bool,
    ) -> (
        Result<HashMap<String, QuoteData>, QuoteError>,
        HashMap<String, QuoteData>,
    ) {
        let stock_res = if self.result.is_empty() && !items_empty {
            let mut err = self.last_err.unwrap_or_else(|| {
                let kind = if self.any_source_responded {
                    QuoteErrorKind::QuoteNotFound
                } else {
                    QuoteErrorKind::TwConnectionFailed
                };
                QuoteError::new(kind).with_source("TW")
            });
            if !self.details.is_empty() {
                err = err.with_detail(self.details.join("\n"));
            }
            Err(err)
        } else {
            Ok(self.result)
        };
        (stock_res, self.indices_result)
    }
}

fn insert_tw_quote_for_code(
    code: &str,
    parsed: QuoteData,
    raw_quote_name: Option<&str>,
    by_code: &HashMap<String, Vec<&StockItem>>,
    stock_result: &mut HashMap<String, QuoteData>,
) {
    if let Some(matched) = by_code.get(code) {
        for &matched_item in matched {
            let mut q = parsed.clone();
            q.symbol = matched_item.symbol.to_uppercase();
            q.display_name = matched_item.resolve_quote_display_name(raw_quote_name);
            stock_result.insert(matched_item.key(), q);
        }
    } else {
        let key = format!("{:?}:{}", Market::Tw, code);
        stock_result.insert(key, parsed);
    }
}

fn fetch_mis_json(agent: &ureq::Agent, channels: &[String]) -> Result<Value, QuoteError> {
    let ts = Utc::now().timestamp_millis();
    let url = format!(
        "https://mis.twse.com.tw/stock/api/getStockInfo.jsp?ex_ch={}&json=1&delay=0&_={ts}",
        channels.join("|")
    );
    let resp = agent
        .get(&url)
        .set("Referer", "https://mis.twse.com.tw/")
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| ureq_err_to_quote_error(e, Some("TWSE"), None, false))?;
    read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("TWSE")
            .with_detail(e.to_string())
    })
}

fn parse_mis_tw_stock_response(body: &Value, acc: &mut TwBatchAcc<'_>) {
    let rt_ok = body.get("rtcode").and_then(|v| v.as_str()) == Some("0000");
    if !rt_ok {
        let rt = body
            .get("rtcode")
            .and_then(|v| v.as_str())
            .unwrap_or("missing");
        acc.details.push(format!("TWSE: rtcode={rt}"));
        acc.last_err.get_or_insert_with(|| {
            QuoteError::new(QuoteErrorKind::InvalidResponse).with_source("TWSE")
        });
        return;
    }
    acc.any_source_responded = true;
    let Some(arr) = body.get("msgArray").and_then(|v| v.as_array()) else {
        acc.details.push("TWSE: missing msgArray".to_string());
        acc.last_err.get_or_insert_with(|| {
            QuoteError::new(QuoteErrorKind::InvalidResponse).with_source("TWSE")
        });
        return;
    };
    let updated_at = now_hms();
    for entry in arr {
        let Some(raw_code) = entry
            .get("c")
            .and_then(|v| v.as_str())
            .filter(|c| !c.is_empty())
        else {
            continue;
        };
        let norm_code = normalize_tw_code(&raw_code.to_uppercase()).to_string();
        let Some(parsed) = parse_mis_quote_entry(
            entry,
            norm_code.clone(),
            &norm_code,
            Market::Tw,
            &updated_at,
        ) else {
            continue;
        };
        let raw_quote_name = entry.get("n").and_then(|v| v.as_str());
        insert_tw_quote_for_code(
            &norm_code,
            parsed,
            raw_quote_name,
            &acc.by_code,
            &mut acc.result,
        );
    }
}

/// Returns `true` if cancelled mid-flight.
fn fetch_mis_tw_missing_into(
    agent: &ureq::Agent,
    missing: &[&StockItem],
    acc: &mut TwBatchAcc<'_>,
    cancel: &AtomicBool,
) -> bool {
    for chunk in missing.chunks(25) {
        if cancel.load(Ordering::Acquire) {
            return true;
        }
        let mut channels = Vec::with_capacity(chunk.len() * 2);
        for item in chunk {
            let clean = sanitize_symbol(&item.symbol);
            let code = normalize_tw_code(&clean);
            if code.is_empty() {
                continue;
            }
            let encoded = url_encode_component(code);
            channels.push(format!("tse_{encoded}.tw"));
            channels.push(format!("otc_{encoded}.tw"));
        }
        if channels.is_empty() {
            continue;
        }
        match fetch_mis_json(agent, &channels) {
            Ok(body) => parse_mis_tw_stock_response(&body, acc),
            Err(qe) => {
                let prefix = if qe.kind == QuoteErrorKind::InvalidResponse {
                    "TWSE JSON"
                } else {
                    "TWSE"
                };
                acc.details
                    .push(format!("{prefix}: {}", quote_err_detail(&qe)));
                let stop = should_short_circuit_batch(&qe);
                acc.last_err = Some(qe);
                if stop {
                    acc.mis_short_circuited = true;
                    break;
                }
            }
        }
    }
    false
}

enum TwYahooOutcome {
    Found(QuoteData),
    Cancelled,
    Failed {
        err: QuoteError,
        detail: String,
        any_responded: bool,
        stop: bool,
    },
}

fn fetch_yahoo_tw_symbol(
    agent: &ureq::Agent,
    code: &str,
    item: &StockItem,
    cancel: &AtomicBool,
) -> TwYahooOutcome {
    let e_tw = match fetch_yahoo_single(agent, &format!("{code}.TW"), item, false) {
        Ok(q) => return TwYahooOutcome::Found(q),
        Err(e) => e,
    };
    if should_short_circuit_batch(&e_tw) {
        return TwYahooOutcome::Failed {
            detail: format!("Yahoo ({code}.TW): {}", quote_err_detail(&e_tw)),
            err: e_tw,
            any_responded: false,
            stop: true,
        };
    }
    if cancel.load(Ordering::Acquire) {
        return TwYahooOutcome::Cancelled;
    }
    match fetch_yahoo_single(agent, &format!("{code}.TWO"), item, false) {
        Ok(q) => TwYahooOutcome::Found(q),
        Err(e_two) => {
            let detail = format!(
                "Yahoo ({code}.TW): {}; ({code}.TWO): {}",
                quote_err_detail(&e_tw),
                quote_err_detail(&e_two)
            );
            let any_responded = !e_tw.is_network_error() || !e_two.is_network_error();
            let stop = should_short_circuit_batch(&e_two);
            TwYahooOutcome::Failed {
                err: e_two,
                detail,
                any_responded,
                stop,
            }
        }
    }
}

/// Returns `true` if cancelled mid-flight.
fn fetch_yahoo_tw_missing_into(
    agent: &ureq::Agent,
    items: &[&StockItem],
    acc: &mut TwBatchAcc<'_>,
    cancel: &AtomicBool,
) -> bool {
    for item in items {
        if cancel.load(Ordering::Acquire) {
            return true;
        }
        let key = item.key();
        if acc.result.contains_key(&key) {
            continue;
        }
        let clean = sanitize_symbol(&item.symbol);
        let code = normalize_tw_code(&clean);
        if code.is_empty() {
            continue;
        }
        match fetch_yahoo_tw_symbol(agent, code, item, cancel) {
            TwYahooOutcome::Found(q) => {
                acc.any_source_responded = true;
                acc.result.insert(key, q);
            }
            TwYahooOutcome::Cancelled => return true,
            TwYahooOutcome::Failed {
                err,
                detail,
                any_responded,
                stop,
            } => {
                if any_responded {
                    acc.any_source_responded = true;
                }
                acc.details.push(detail);
                acc.last_err = Some(err);
                if stop {
                    acc.yahoo_short_circuited = true;
                    break;
                }
            }
        }
    }
    false
}

/// Fetch Taiwan stock quotes in a single batch from Cnyes real-time API,
/// falling back to TWSE/TPEx MIS and Yahoo Finance for any missing symbols.
#[cfg(test)]
pub fn fetch_tw_batch(
    agent: &ureq::Agent,
    items: &[&StockItem],
) -> Result<HashMap<String, QuoteData>, QuoteError> {
    fetch_tw_batch_with_cancel(agent, items, &AtomicBool::new(false))
}

#[cfg(test)]
pub fn fetch_tw_batch_with_cancel(
    agent: &ureq::Agent,
    items: &[&StockItem],
    cancel: &AtomicBool,
) -> Result<HashMap<String, QuoteData>, QuoteError> {
    fetch_tw_batch_with_indices_and_cancel(agent, items, false, cancel).0
}

pub fn fetch_tw_batch_with_indices_and_cancel(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_indices: bool,
    cancel: &AtomicBool,
) -> (
    Result<HashMap<String, QuoteData>, QuoteError>,
    HashMap<String, QuoteData>,
) {
    if cancel.load(Ordering::Acquire) || (items.is_empty() && !include_indices) {
        return (Ok(HashMap::new()), HashMap::new());
    }

    let mut acc = TwBatchAcc::new(items);

    // 1. Primary: Cnyes batch real-time quote API (supports both TWSE & TPEx in real time,
    //    and bundles TW market indices in the first request with zero extra HTTP overhead).
    let (cnyes_map, cnyes_indices, cnyes_err) =
        fetch_cnyes_tw_batch(agent, items, include_indices, cancel);
    acc.merge_cnyes(cnyes_map, cnyes_indices, cnyes_err);

    if cancel.load(Ordering::Acquire) {
        return (Ok(acc.result), acc.indices_result);
    }

    if items.is_empty() {
        if include_indices
            && let Some(fb_err) = fetch_tw_indices_fallbacks(
                agent,
                &mut acc.indices_result,
                acc.mis_short_circuited,
                acc.yahoo_short_circuited,
                cancel,
            )
        {
            acc.last_err = Some(fb_err);
        }
        let stock_res = match finalize_empty_watchlist_indices_error(
            include_indices,
            acc.indices_result.is_empty(),
            cancel.load(Ordering::Acquire),
            acc.last_err,
            QuoteErrorKind::TwConnectionFailed,
            "TW",
        ) {
            Some(err) => Err(err),
            None => Ok(acc.result),
        };
        return (stock_res, acc.indices_result);
    }

    let missing: Vec<&StockItem> = items
        .iter()
        .copied()
        .filter(|i| !acc.result.contains_key(&i.key()))
        .collect();

    if !missing.is_empty() {
        // 2. Fallback: TWSE/TPEx MIS public API for any missing symbols (25 symbols per batch)
        if fetch_mis_tw_missing_into(agent, &missing, &mut acc, cancel) {
            return (Ok(acc.result), acc.indices_result);
        }
        // 3. Fallback: Yahoo Finance for any still-missing TW symbols
        if fetch_yahoo_tw_missing_into(agent, items, &mut acc, cancel) {
            return (Ok(acc.result), acc.indices_result);
        }
    }

    if include_indices && !cancel.load(Ordering::Acquire) {
        let _ = fetch_tw_indices_fallbacks(
            agent,
            &mut acc.indices_result,
            acc.mis_short_circuited,
            acc.yahoo_short_circuited,
            cancel,
        );
    }

    acc.into_results(items.is_empty())
}

fn parse_mis_quote_entry(
    entry: &Value,
    symbol: String,
    fallback_name: &str,
    market: Market,
    updated_at: &str,
) -> Option<QuoteData> {
    let prev_close = parse_f64_opt(entry.get("y")).filter(|&y| y > 0.0)?;
    let price = parse_f64_opt(entry.get("z"))
        .filter(|&p| p > 0.0)
        .or_else(|| parse_first_book_price(entry.get("b")))
        .or_else(|| parse_first_book_price(entry.get("a")))
        .unwrap_or(prev_close);

    let name = entry
        .get("n")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .to_string();

    let open = parse_f64_opt(entry.get("o")).filter(|&v| v > 0.0);
    let high = parse_f64_opt(entry.get("h")).filter(|&v| v > 0.0);
    let low = parse_f64_opt(entry.get("l")).filter(|&v| v > 0.0);
    let volume = parse_tw_lots_to_shares(entry.get("v"));

    let change = price - prev_close;
    let change_percent = if prev_close > 0.0 {
        (change / prev_close) * 100.0
    } else {
        0.0
    };

    Some(QuoteData {
        symbol,
        display_name: name,
        market,
        price,
        prev_close,
        change,
        change_percent,
        open,
        high,
        low,
        volume,
        updated_at: updated_at.to_string(),
        source: "TWSE",
        trading_period: None,
        intraday_points: Vec::new(),
    })
}

fn parse_mis_tw_indices_response(body: &Value, indices_result: &mut HashMap<String, QuoteData>) {
    if body.get("rtcode").and_then(|v| v.as_str()) != Some("0000") {
        return;
    }
    let Some(arr) = body.get("msgArray").and_then(|v| v.as_array()) else {
        return;
    };
    let updated_at = now_hms();
    for entry in arr {
        let Some(raw_code) = entry
            .get("c")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(spec) = TW_MARKET_INDICES.iter().find(|s| {
            s.mis_code
                .is_some_and(|mc| mc.eq_ignore_ascii_case(raw_code))
        }) else {
            continue;
        };
        if let Some(q) = parse_mis_quote_entry(
            entry,
            spec.id.to_string(),
            spec.id,
            spec.market,
            &updated_at,
        ) {
            indices_result.insert(spec.id.to_string(), q);
        }
    }
}

fn fetch_yahoo_missing_indices(
    agent: &ureq::Agent,
    specs: &[MarketIndexSpec],
    indices_map: &mut HashMap<String, QuoteData>,
    cancel: &AtomicBool,
) -> Option<QuoteError> {
    let mut last_err: Option<QuoteError> = None;
    for spec in specs {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if indices_map.contains_key(spec.id) {
            continue;
        }
        let dummy_item = spec.to_stock_item(spec.id);
        match fetch_yahoo_single(agent, spec.yahoo_symbol, &dummy_item, false) {
            Ok(q) => {
                indices_map.insert(spec.id.to_string(), q);
            }
            Err(e) => {
                let stop = should_short_circuit_batch(&e);
                last_err = Some(e);
                if stop {
                    break;
                }
            }
        }
    }
    last_err
}

fn fetch_tw_indices_fallbacks(
    agent: &ureq::Agent,
    indices_result: &mut HashMap<String, QuoteData>,
    skip_mis: bool,
    skip_yahoo: bool,
    cancel: &AtomicBool,
) -> Option<QuoteError> {
    let mut last_err: Option<QuoteError> = None;

    // Step 2: Single TWSE/TPEx MIS fallback request for any missing TW market indices
    let channels: Vec<String> = TW_MARKET_INDICES
        .iter()
        .filter(|spec| !indices_result.contains_key(spec.id))
        .filter_map(|spec| spec.mis_channel.map(str::to_string))
        .collect();
    if !skip_mis && !channels.is_empty() && !cancel.load(Ordering::Acquire) {
        match fetch_mis_json(agent, &channels) {
            Ok(body) => parse_mis_tw_indices_response(&body, indices_result),
            Err(e) => last_err = Some(e),
        }
    }

    // Step 3: Yahoo Finance fallback for any still-missing TW market indices
    if !skip_yahoo
        && let Some(yahoo_err) =
            fetch_yahoo_missing_indices(agent, TW_MARKET_INDICES, indices_result, cancel)
    {
        last_err = Some(yahoo_err);
    }

    last_err
}

fn parse_raw_shares(v: Option<&Value>) -> Option<u64> {
    let n = parse_f64_opt(v).filter(|&x| x >= 0.0)?;
    let shares = n.round();
    if shares.is_finite() && shares >= 0.0 && shares <= u64::MAX as f64 {
        Some(shares as u64)
    } else {
        None
    }
}

fn cnyes_volume_from_quote(quote: &Value, market: Market) -> Option<u64> {
    match market {
        Market::Tw => parse_tw_lots_to_shares(quote.get("800001"))
            .or_else(|| parse_tw_lots_to_shares(quote.get("200013"))),
        Market::Us => {
            parse_raw_shares(quote.get("200013")).or_else(|| parse_raw_shares(quote.get("800001")))
        }
    }
}

fn parse_cnyes_quote_entry(
    entry: &Value,
    symbol: String,
    fallback_name: &str,
    market: Market,
    updated_at: &str,
) -> Option<QuoteData> {
    let price = parse_f64_opt(entry.get("6")).filter(|&p| p > 0.0)?;
    let prev_close = parse_f64_opt(entry.get("21"))
        .filter(|&p| p > 0.0)
        .unwrap_or(price);
    let name = entry
        .get("200009")
        .and_then(|v| v.as_str())
        .map(|s| s.trim_matches(|c: char| c.is_control() || c.is_whitespace()))
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .to_string();
    let open = parse_f64_opt(entry.get("19")).filter(|&v| v > 0.0);
    let high = parse_f64_opt(entry.get("12")).filter(|&v| v > 0.0);
    let low = parse_f64_opt(entry.get("13")).filter(|&v| v > 0.0);
    let volume = cnyes_volume_from_quote(entry, market);

    let change = price - prev_close;
    let change_percent = if prev_close > 0.0 {
        (change / prev_close) * 100.0
    } else {
        0.0
    };

    Some(QuoteData {
        symbol,
        display_name: name,
        market,
        price,
        prev_close,
        change,
        change_percent,
        open,
        high,
        low,
        volume,
        updated_at: updated_at.to_string(),
        source: "Cnyes",
        trading_period: None,
        intraday_points: Vec::new(),
    })
}

fn try_insert_cnyes_index(
    entry: &Value,
    raw_sym: &str,
    specs: &[MarketIndexSpec],
    updated_at: &str,
    indices_result: &mut HashMap<String, QuoteData>,
) -> bool {
    let Some(spec) = specs.iter().find(|s| {
        s.cnyes_symbol
            .is_some_and(|cs| cs.eq_ignore_ascii_case(raw_sym))
    }) else {
        return false;
    };
    if let Some(q) =
        parse_cnyes_quote_entry(entry, spec.id.to_string(), spec.id, spec.market, updated_at)
    {
        indices_result.insert(spec.id.to_string(), q);
    }
    true
}

fn parse_cnyes_tw_response(
    body: &Value,
    by_code: &HashMap<String, Vec<&StockItem>>,
    include_indices: bool,
    stock_result: &mut HashMap<String, QuoteData>,
    indices_result: &mut HashMap<String, QuoteData>,
) -> Result<(), QuoteError> {
    let Some(arr) = body.get("data").and_then(|v| v.as_array()) else {
        return Err(QuoteError::new(QuoteErrorKind::InvalidResponse).with_source("Cnyes"));
    };

    let updated_at = now_hms();
    for entry in arr {
        let Some(raw_sym) = entry.get("0").and_then(|v| v.as_str()) else {
            continue;
        };
        if include_indices
            && try_insert_cnyes_index(
                entry,
                raw_sym,
                TW_MARKET_INDICES,
                &updated_at,
                indices_result,
            )
        {
            continue;
        }

        let code = normalize_tw_code(
            raw_sym
                .strip_prefix("TWS:")
                .and_then(|s| s.strip_suffix(":STOCK"))
                .unwrap_or(raw_sym),
        )
        .to_uppercase();
        if code.is_empty() {
            continue;
        }
        let Some(parsed) =
            parse_cnyes_quote_entry(entry, code.clone(), &code, Market::Tw, &updated_at)
        else {
            continue;
        };
        let raw_quote_name = entry.get("200009").and_then(|v| v.as_str());
        insert_tw_quote_for_code(&code, parsed, raw_quote_name, by_code, stock_result);
    }
    Ok(())
}

type CnyesBatchOutput = (
    HashMap<String, QuoteData>,
    HashMap<String, QuoteData>,
    Option<QuoteError>,
);

fn cnyes_chunks<'a>(items: &'a [&'a StockItem], include_indices: bool) -> Vec<&'a [&'a StockItem]> {
    if items.is_empty() {
        if include_indices {
            vec![&[][..]]
        } else {
            Vec::new()
        }
    } else {
        items.chunks(50).collect()
    }
}

fn fetch_cnyes_quotes_json(agent: &ureq::Agent, syms: &[String]) -> Result<Value, QuoteError> {
    let ts = Utc::now().timestamp_millis();
    let url = format!(
        "https://ws.api.cnyes.com/ws/api/v1/quote/quotes/{}?_={ts}",
        syms.join(",")
    );
    let resp = agent
        .get(&url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| ureq_err_to_quote_error(e, Some("Cnyes"), None, false))?;
    read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("Cnyes")
            .with_detail(e.to_string())
    })
}

fn fetch_cnyes_batch_inner(
    agent: &ureq::Agent,
    items: &[&StockItem],
    market: Market,
    include_indices: bool,
    cancel: &AtomicBool,
) -> CnyesBatchOutput {
    let mut stock_result = HashMap::new();
    let mut indices_result = HashMap::new();
    let mut last_err = None;

    let (prefix, specs) = match market {
        Market::Tw => ("TWS", TW_MARKET_INDICES),
        Market::Us => ("USS", US_MARKET_INDICES),
    };

    for (chunk_idx, chunk) in cnyes_chunks(items, include_indices).into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let mut by_code: HashMap<String, Vec<&StockItem>> = HashMap::new();
        let mut syms: Vec<String> = Vec::with_capacity(chunk.len() + specs.len());
        for &item in chunk {
            let clean = sanitize_symbol(&item.symbol);
            let code = match market {
                Market::Tw => normalize_tw_code(&clean),
                Market::Us => clean.as_str(),
            };
            if code.is_empty() {
                continue;
            }
            let entry = by_code.entry(code.to_string()).or_default();
            if entry.is_empty() {
                let encoded = url_encode_component(code);
                syms.push(format!("{prefix}:{encoded}:STOCK"));
            }
            entry.push(item);
        }
        if include_indices && chunk_idx == 0 {
            for spec in specs {
                if let Some(cnyes_sym) = spec.cnyes_symbol {
                    syms.push(cnyes_sym.to_string());
                }
            }
        }
        if syms.is_empty() {
            continue;
        }

        let body = match fetch_cnyes_quotes_json(agent, &syms) {
            Ok(b) => b,
            Err(qe) => {
                let stop = should_short_circuit_batch(&qe);
                last_err = Some(qe);
                if stop {
                    break;
                }
                continue;
            }
        };

        let parse_res = match market {
            Market::Tw => parse_cnyes_tw_response(
                &body,
                &by_code,
                include_indices,
                &mut stock_result,
                &mut indices_result,
            ),
            Market::Us => parse_cnyes_us_response(
                &body,
                &by_code,
                include_indices && chunk_idx == 0,
                &mut stock_result,
                &mut indices_result,
            ),
        };
        if let Err(e) = parse_res {
            last_err = Some(e);
        }
    }

    (stock_result, indices_result, last_err)
}

fn fetch_cnyes_tw_batch(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_indices: bool,
    cancel: &AtomicBool,
) -> CnyesBatchOutput {
    fetch_cnyes_batch_inner(agent, items, Market::Tw, include_indices, cancel)
}

/// Fetch raw Yahoo Finance v8 chart JSON and parse `QuoteData`.
fn fetch_yahoo_raw_and_quote(
    agent: &ureq::Agent,
    yahoo_symbol: &str,
    item: &StockItem,
    include_extended: bool,
    parse_points: bool,
) -> Result<(QuoteData, Value), QuoteError> {
    let encoded = url_encode_component(yahoo_symbol);
    let ext_param = if include_extended {
        "&includePrePost=true"
    } else {
        ""
    };
    let ts = Utc::now().timestamp_millis();
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{encoded}?interval=1m&range=1d{ext_param}&_={ts}"
    );

    let resp = agent
        .get(&url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| {
            ureq_err_to_quote_error(e, Some("Yahoo"), Some(yahoo_symbol.to_string()), false)
        })?;

    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("Yahoo")
            .with_target(yahoo_symbol)
            .with_detail(e.to_string())
    })?;

    let quote =
        parse_yahoo_quote_from_body(yahoo_symbol, item, include_extended, parse_points, &body)?;
    Ok((quote, body))
}

fn parse_yahoo_quote_from_body(
    yahoo_symbol: &str,
    item: &StockItem,
    include_extended: bool,
    parse_points: bool,
    body: &Value,
) -> Result<QuoteData, QuoteError> {
    let meta = body.pointer("/chart/result/0/meta").ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::QuoteNotFound)
            .with_source("Yahoo")
            .with_target(yahoo_symbol)
    })?;

    let reg_price = parse_f64_opt(meta.get("regularMarketPrice"))
        .filter(|&v| v.is_finite() && v > 0.0)
        .ok_or_else(|| {
            QuoteError::new(QuoteErrorKind::NoCurrentPrice)
                .with_source("Yahoo")
                .with_target(yahoo_symbol)
        })?;
    let reg_time = meta
        .get("regularMarketTime")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);

    // 延長時段僅採用盤前／盤中／盤後 1m 走勢最後價，不採用 Yahoo 24h 夜盤 fulldayPrice，
    // 確保主報價、漲跌幅與分時走勢圖（04:00–20:00 ET）口徑一致。
    let price = if include_extended {
        latest_extended_price(body, reg_time).unwrap_or(reg_price)
    } else {
        reg_price
    };

    let prev_close = parse_f64_opt(meta.get("chartPreviousClose"))
        .filter(|&v| v > 0.0)
        .or_else(|| parse_f64_opt(meta.get("previousClose")).filter(|&v| v > 0.0))
        .unwrap_or(price);
    let change = price - prev_close;
    let change_percent = if prev_close > 0.0 {
        (change / prev_close) * 100.0
    } else {
        0.0
    };

    let raw_quote_name =
        pick_non_empty_str(meta, "shortName").or_else(|| pick_non_empty_str(meta, "longName"));
    let display_name = item.resolve_quote_display_name(raw_quote_name);

    let high = parse_f64_opt(meta.get("regularMarketDayHigh")).filter(|&v| v > 0.0);
    let low = parse_f64_opt(meta.get("regularMarketDayLow")).filter(|&v| v > 0.0);
    let open = parse_f64_opt(meta.get("regularMarketOpen"))
        .filter(|&v| v > 0.0)
        .or_else(|| {
            body.pointer("/chart/result/0/indicators/quote/0/open/0")
                .and_then(|v| v.as_f64())
                .filter(|&v| v.is_finite() && v > 0.0)
        });
    let volume = meta.get("regularMarketVolume").and_then(|v| v.as_u64());

    let trading_period = parse_trading_period(meta);
    let intraday_points = if parse_points {
        parse_intraday_points(body, trading_period, include_extended)
    } else {
        Vec::new()
    };

    Ok(QuoteData {
        symbol: item.symbol.to_uppercase(),
        display_name,
        market: item.market,
        price,
        prev_close,
        change,
        change_percent,
        open,
        high,
        low,
        volume,
        updated_at: now_hms(),
        source: "Yahoo",
        trading_period,
        intraday_points,
    })
}

/// Fetch a single symbol from Yahoo Finance v8 chart API (no login / no crumb required).
/// When `include_extended` is true, requests pre/post-market bars and uses the latest
/// extended-hours close if its timestamp is newer than `regularMarketTime`.
pub fn fetch_yahoo_single(
    agent: &ureq::Agent,
    yahoo_symbol: &str,
    item: &StockItem,
    include_extended: bool,
) -> Result<QuoteData, QuoteError> {
    fetch_yahoo_raw_and_quote(agent, yahoo_symbol, item, include_extended, false).map(|(q, _)| q)
}

/// Parse 1-minute intraday points `(timestamp, close, volume)` from Yahoo v8 chart JSON.
fn parse_intraday_points(
    body: &Value,
    reg_period: Option<TradingPeriod>,
    include_extended: bool,
) -> Vec<IntradayPoint> {
    let Some(timestamps) = body
        .pointer("/chart/result/0/timestamp")
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    let Some(closes) = body
        .pointer("/chart/result/0/indicators/quote/0/close")
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    let volumes = body
        .pointer("/chart/result/0/indicators/quote/0/volume")
        .and_then(|v| v.as_array());

    let n = timestamps.len().min(closes.len());
    let mut all_points = Vec::with_capacity(n);
    for i in 0..n {
        let ts = match timestamps[i].as_i64() {
            Some(t) if t > 0 => t,
            _ => continue,
        };
        let price = match closes[i].as_f64().filter(|&p| p.is_finite() && p > 0.0) {
            Some(p) => p,
            None => continue,
        };
        let vol = volumes
            .and_then(|vs| vs.get(i))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        all_points.push(IntradayPoint {
            ts,
            price,
            volume: vol,
        });
    }

    if !include_extended
        && let Some(tp) = reg_period
        && tp.reg_start > 0
        && tp.reg_end > 0
        && all_points
            .iter()
            .any(|p| p.ts >= tp.reg_start && p.ts <= tp.reg_end)
    {
        all_points.retain(|p| p.ts >= tp.reg_start && p.ts <= tp.reg_end);
    }
    all_points
}

/// Fetch real-time 1-minute intraday chart data from Cnyes by full Cnyes symbol
/// (e.g. `TWS:2330:STOCK` or `TWS:TSE01:INDEX`).
fn fetch_cnyes_intraday_chart_by_symbol(
    agent: &ureq::Agent,
    cnyes_sym: &str,
    target_label: &str,
    item: &StockItem,
) -> Result<IntradayChartData, QuoteError> {
    let ts = Utc::now().timestamp_millis();
    let url = format!(
        "https://ws.api.cnyes.com/ws/api/v1/charting/history?symbol={cnyes_sym}&resolution=1&quote=1&_={ts}"
    );
    let resp = agent
        .get(&url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| {
            ureq_err_to_quote_error(e, Some("Cnyes"), Some(target_label.to_string()), false)
        })?;
    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("Cnyes")
            .with_target(target_label)
            .with_detail(e.to_string())
    })?;
    parse_cnyes_intraday_from_body(item, &body)
}

/// Fetch real-time 1-minute intraday chart data for a TW stock from Cnyes.
fn fetch_cnyes_intraday_chart(
    agent: &ureq::Agent,
    code: &str,
    item: &StockItem,
) -> Result<IntradayChartData, QuoteError> {
    let encoded_code = url_encode_component(code);
    let cnyes_sym = format!("TWS:{encoded_code}:STOCK");
    fetch_cnyes_intraday_chart_by_symbol(agent, &cnyes_sym, code, item)
}

fn intraday_chart_from_quote(quote: QuoteData) -> IntradayChartData {
    IntradayChartData {
        symbol: quote.symbol,
        display_name: quote.display_name,
        market: quote.market,
        price: quote.price,
        prev_close: quote.prev_close,
        change: quote.change,
        change_percent: quote.change_percent,
        open: quote.open,
        high: quote.high,
        low: quote.low,
        volume: quote.volume,
        trading_period: quote.trading_period,
        points: quote.intraday_points,
        updated_at: quote.updated_at,
        source: quote.source,
    }
}

fn parse_cnyes_session_period(data: &Value, market: Market) -> Option<TradingPeriod> {
    let pair = data
        .get("session")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|pair| pair.as_array())?;
    let start = pair.first()?.as_i64()?;
    let raw_end = pair.get(1)?.as_i64()?;
    if start <= 0 || raw_end <= start {
        return None;
    }
    // Cnyes 結束時間含收盤後緩衝（台股 13:35、美股 16:20）且未反映美股半日市，統一依市場正規時長對齊
    let reg_end = raw_end.min(start + crate::market_hours::regular_session_secs(market, start));
    Some(TradingPeriod {
        pre_start: start,
        pre_end: start,
        reg_start: start,
        reg_end,
        post_start: reg_end,
        post_end: reg_end,
    })
}

fn parse_cnyes_intraday_points(
    data: &Value,
    item: &StockItem,
) -> Result<(Vec<IntradayPoint>, Option<f64>), QuoteError> {
    let timestamps = data.get("t").and_then(|v| v.as_array()).ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::NoIntradayData)
            .with_source("Cnyes")
            .with_target(&item.symbol)
    })?;
    let closes = data.get("c").and_then(|v| v.as_array()).ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::NoIntradayData)
            .with_source("Cnyes")
            .with_target(&item.symbol)
    })?;
    let opens = data.get("o").and_then(|v| v.as_array());
    let volumes = data.get("v").and_then(|v| v.as_array());

    let n = timestamps.len().min(closes.len());
    let mut points = Vec::with_capacity(n);
    let mut earliest_open: Option<(i64, f64)> = None;
    for (i, ts_val) in timestamps.iter().enumerate().take(n) {
        let Some(ts) = ts_val.as_i64().filter(|&t| t > 0) else {
            continue;
        };
        let Some(p) = parse_f64_opt(closes.get(i)).filter(|&v| v > 0.0) else {
            continue;
        };
        let vol = volumes
            .and_then(|vs| match item.market {
                Market::Tw => parse_tw_lots_to_shares(vs.get(i)),
                Market::Us => parse_raw_shares(vs.get(i)),
            })
            .unwrap_or(0);
        if let Some(o_val) = opens
            .and_then(|os| parse_f64_opt(os.get(i)))
            .filter(|&v| v > 0.0)
            && earliest_open.is_none_or(|(min_ts, _)| ts < min_ts)
        {
            earliest_open = Some((ts, o_val));
        }
        points.push(IntradayPoint {
            ts,
            price: p,
            volume: vol,
        });
    }

    if points.is_empty() {
        return Err(QuoteError::new(QuoteErrorKind::NoIntradayData)
            .with_source("Cnyes")
            .with_target(&item.symbol));
    }

    // Cnyes 回傳順序為由新到舊，統一按時間戳由舊到新排序
    points.sort_by_key(|p| p.ts);

    let open = earliest_open
        .map(|(_, o)| o)
        .or_else(|| points.first().map(|p| p.price));

    Ok((points, open))
}

fn parse_cnyes_intraday_from_body(
    item: &StockItem,
    body: &Value,
) -> Result<IntradayChartData, QuoteError> {
    let data = body.get("data").ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("Cnyes")
            .with_target(&item.symbol)
    })?;
    if data.get("s").and_then(|v| v.as_str()) != Some("ok") {
        return Err(QuoteError::new(QuoteErrorKind::NoIntradayData)
            .with_source("Cnyes")
            .with_target(&item.symbol));
    }
    let quote = data.get("quote").filter(|v| v.is_object()).ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::QuoteNotFound)
            .with_source("Cnyes")
            .with_target(&item.symbol)
    })?;

    let price = parse_f64_opt(quote.get("6"))
        .filter(|&v| v > 0.0)
        .ok_or_else(|| {
            QuoteError::new(QuoteErrorKind::NoCurrentPrice)
                .with_source("Cnyes")
                .with_target(&item.symbol)
        })?;
    let prev_close = parse_f64_opt(quote.get("21"))
        .filter(|&v| v > 0.0)
        .unwrap_or(price);
    let change = price - prev_close;
    let change_percent = if prev_close > 0.0 {
        (change / prev_close) * 100.0
    } else {
        0.0
    };

    let display_name =
        item.resolve_quote_display_name(quote.get("200009").and_then(|v| v.as_str()));

    let high = parse_f64_opt(quote.get("12")).filter(|&v| v > 0.0);
    let low = parse_f64_opt(quote.get("13")).filter(|&v| v > 0.0);
    let volume = cnyes_volume_from_quote(quote, item.market);
    let trading_period = parse_cnyes_session_period(data, item.market);
    let (points, open) = parse_cnyes_intraday_points(data, item)?;

    Ok(IntradayChartData {
        symbol: item.symbol.to_uppercase(),
        display_name,
        market: item.market,
        price,
        prev_close,
        change,
        change_percent,
        open,
        high,
        low,
        volume,
        trading_period,
        points,
        updated_at: now_hms(),
        source: "Cnyes",
    })
}

/// Fetch intraday 1-minute chart data for a TW or US stock.
/// TW stocks prefer Cnyes real-time 1m intraday API (zero 20-min delay) and fall back to Yahoo Finance.
pub fn fetch_intraday_chart(
    agent: &ureq::Agent,
    item: &StockItem,
    include_us_extended: bool,
) -> Result<IntradayChartData, QuoteError> {
    if let Some(spec) = crate::config::find_market_index(&item.symbol) {
        let mut cnyes_err_detail: Option<String> = None;
        if let Some(cnyes_sym) = spec.cnyes_symbol {
            match fetch_cnyes_intraday_chart_by_symbol(agent, cnyes_sym, spec.id, item) {
                Ok(cnyes_chart) => return Ok(cnyes_chart),
                Err(e) => {
                    cnyes_err_detail =
                        Some(e.detail.clone().unwrap_or_else(|| format!("{:?}", e.kind)));
                }
            }
        }
        let (quote, _body) = fetch_yahoo_raw_and_quote(agent, spec.yahoo_symbol, item, false, true)
            .map_err(|mut e| {
                if let Some(cd) = cnyes_err_detail {
                    let yd = e.detail.clone().unwrap_or_else(|| format!("{:?}", e.kind));
                    e = e.with_detail(format!("Cnyes: {cd}\nYahoo: {yd}"));
                }
                e
            })?;
        return Ok(intraday_chart_from_quote(quote));
    }

    let clean = sanitize_symbol(&item.symbol);
    let code = normalize_tw_code(&clean);
    if code.is_empty() {
        return Err(QuoteError::new(QuoteErrorKind::InvalidSymbol));
    }
    if item.market == Market::Tw
        && let Ok(cnyes_chart) = fetch_cnyes_intraday_chart(agent, code, item)
    {
        return Ok(cnyes_chart);
    }
    let (quote, _body) = match item.market {
        Market::Tw => {
            match fetch_yahoo_raw_and_quote(agent, &format!("{code}.TW"), item, false, true) {
                Ok(res) => res,
                Err(_) => {
                    fetch_yahoo_raw_and_quote(agent, &format!("{code}.TWO"), item, false, true)?
                }
            }
        }
        Market::Us => fetch_yahoo_raw_and_quote(agent, &clean, item, include_us_extended, true)?,
    };

    Ok(intraday_chart_from_quote(quote))
}

/// 解析 Yahoo Finance `meta.currentTradingPeriod`
pub fn parse_trading_period(meta: &Value) -> Option<TradingPeriod> {
    let ctp = meta.get("currentTradingPeriod").filter(|v| v.is_object())?;
    let bounds = |key: &str| -> (i64, i64) {
        let obj = ctp.get(key);
        let s = obj
            .and_then(|o| o.get("start"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let e = obj
            .and_then(|o| o.get("end"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        (s, e)
    };
    let (pre_start, pre_end) = bounds("pre");
    let (reg_start, reg_end) = bounds("regular");
    let (post_start, post_end) = bounds("post");
    if reg_start <= 0 || reg_end <= 0 {
        return None;
    }
    Some(TradingPeriod {
        pre_start,
        pre_end,
        reg_start,
        reg_end,
        post_start,
        post_end,
    })
}

/// 查詢指定市場指數（如 `^TWII`、`^GSPC`）的最新實際交易時段
pub fn fetch_market_trading_period(
    agent: &ureq::Agent,
    yahoo_symbol: &str,
) -> Option<TradingPeriod> {
    let encoded = url_encode_component(yahoo_symbol);
    let url =
        format!("https://query1.finance.yahoo.com/v8/finance/chart/{encoded}?interval=1d&range=1d");
    let resp = agent.get(&url).call().ok()?;
    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).ok()?;
    let meta = body.pointer("/chart/result/0/meta")?;
    parse_trading_period(meta)
}

/// 從 Yahoo chart JSON 取得比 `regularMarketTime` 更新的盤前/盤後最新成交價
fn latest_extended_price(body: &Value, reg_time: i64) -> Option<f64> {
    let timestamps = body.pointer("/chart/result/0/timestamp")?.as_array()?;
    let closes = body
        .pointer("/chart/result/0/indicators/quote/0/close")?
        .as_array()?;
    let n = timestamps.len().min(closes.len());
    for i in (0..n).rev() {
        let Some(ts) = timestamps[i].as_i64().filter(|&t| t > 0) else {
            continue;
        };
        if let Some(p) = closes[i].as_f64().filter(|&v| v.is_finite() && v > 0.0) {
            if ts > reg_time {
                return Some(p);
            }
            break;
        }
    }
    None
}

/// Fetch US stock quotes via Yahoo Finance.
#[cfg(test)]
pub fn fetch_us_quotes(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_extended: bool,
) -> (HashMap<String, QuoteData>, Option<QuoteError>) {
    fetch_us_quotes_with_cancel(agent, items, include_extended, &AtomicBool::new(false))
}

pub fn fetch_us_quotes_with_cancel(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_extended: bool,
    cancel: &AtomicBool,
) -> (HashMap<String, QuoteData>, Option<QuoteError>) {
    let mut map = HashMap::new();
    let mut last_err = None;
    for item in items {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let sym = sanitize_symbol(&item.symbol);
        if sym.is_empty() {
            continue;
        }
        match fetch_yahoo_single(agent, &sym, item, include_extended) {
            Ok(q) => {
                map.insert(item.key(), q);
            }
            Err(e) => {
                let stop = should_short_circuit_batch(&e);
                last_err = Some(e);
                if stop {
                    break;
                }
            }
        }
    }
    (map, last_err)
}

#[cfg(test)]
fn parse_cnyes_us_indices_response(body: &Value, map: &mut HashMap<String, QuoteData>) {
    let mut stock_ignored = HashMap::new();
    let _ = parse_cnyes_us_response(body, &HashMap::new(), true, &mut stock_ignored, map);
}

fn parse_cnyes_us_response(
    body: &Value,
    by_sym: &HashMap<String, Vec<&StockItem>>,
    include_indices: bool,
    stock_result: &mut HashMap<String, QuoteData>,
    indices_result: &mut HashMap<String, QuoteData>,
) -> Result<(), QuoteError> {
    let Some(arr) = body.get("data").and_then(|v| v.as_array()) else {
        return Err(QuoteError::new(QuoteErrorKind::InvalidResponse).with_source("Cnyes"));
    };
    let updated_at = now_hms();
    for entry in arr {
        let Some(raw_sym) = entry.get("0").and_then(|v| v.as_str()) else {
            continue;
        };
        if include_indices
            && try_insert_cnyes_index(
                entry,
                raw_sym,
                US_MARKET_INDICES,
                &updated_at,
                indices_result,
            )
        {
            continue;
        }
        let code = raw_sym
            .strip_prefix("USS:")
            .and_then(|s| s.strip_suffix(":STOCK"))
            .unwrap_or(raw_sym)
            .to_uppercase();
        if code.is_empty() {
            continue;
        }
        let Some(matched) = by_sym.get(&code) else {
            continue;
        };
        for &matched_item in matched {
            let fallback = if !matched_item.name.is_empty() {
                matched_item.name.as_str()
            } else {
                matched_item.symbol.as_str()
            };
            let Some(mut q) = parse_cnyes_quote_entry(
                entry,
                matched_item.symbol.to_uppercase(),
                fallback,
                Market::Us,
                &updated_at,
            ) else {
                continue;
            };
            q.display_name = matched_item.resolve_quote_display_name(Some(&q.display_name));
            stock_result.insert(matched_item.key(), q);
        }
    }
    Ok(())
}

fn fetch_cnyes_us_batch(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_indices: bool,
    cancel: &AtomicBool,
) -> CnyesBatchOutput {
    fetch_cnyes_batch_inner(agent, items, Market::Us, include_indices, cancel)
}

fn fetch_us_extended_batch(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_indices: bool,
    cancel: &AtomicBool,
) -> (
    HashMap<String, QuoteData>,
    HashMap<String, QuoteData>,
    Option<QuoteError>,
) {
    let (indices_map, idx_err) = if include_indices {
        let (_, idx_map, idx_err) =
            fetch_us_batch_with_indices_and_cancel(agent, &[], false, true, cancel);
        (idx_map, idx_err)
    } else {
        (HashMap::new(), None)
    };
    if cancel.load(Ordering::Acquire) {
        return (HashMap::new(), indices_map, None);
    }
    let (stock_map, err) = if items.is_empty() {
        (
            HashMap::new(),
            finalize_empty_watchlist_indices_error(
                include_indices,
                indices_map.is_empty(),
                cancel.load(Ordering::Acquire),
                idx_err,
                QuoteErrorKind::NetworkConnect,
                "US",
            ),
        )
    } else {
        fetch_us_quotes_with_cancel(agent, items, true, cancel)
    };
    (stock_map, indices_map, err)
}

/// 抓取美股自選股與大盤指數：
/// - 正規盤／休市（`!include_extended_stocks`）：優先以 **Cnyes 單次合併批次**同時抓取個股與四大指數（1 次 Request），缺漏項目再退回 Yahoo Finance v8 chart。
/// - 盤前／盤後延伸時段（`include_extended_stocks`）：個股走 Yahoo Finance v8 chart 取得盤前／盤後成交價；大盤指數（若有需要）仍走 Cnyes 單次批次。
pub fn fetch_us_batch_with_indices_and_cancel(
    agent: &ureq::Agent,
    items: &[&StockItem],
    include_extended_stocks: bool,
    include_indices: bool,
    cancel: &AtomicBool,
) -> (
    HashMap<String, QuoteData>,
    HashMap<String, QuoteData>,
    Option<QuoteError>,
) {
    if cancel.load(Ordering::Acquire) {
        return (HashMap::new(), HashMap::new(), None);
    }

    if include_extended_stocks {
        return fetch_us_extended_batch(agent, items, include_indices, cancel);
    }

    // 正規盤／休市：Cnyes 單次合併請求同時拿回美股個股 + 四大指數
    let (mut stock_map, mut indices_map, mut last_err) =
        fetch_cnyes_us_batch(agent, items, include_indices, cancel);
    if cancel.load(Ordering::Acquire) {
        return (stock_map, indices_map, last_err);
    }

    // 缺漏的美股個股退回 Yahoo Finance v8 chart 備援
    let missing_stocks: Vec<&StockItem> = items
        .iter()
        .copied()
        .filter(|i| !stock_map.contains_key(&i.key()))
        .collect();
    let mut yahoo_short_circuited = false;
    if !missing_stocks.is_empty() {
        let (fallback_map, fb_err) =
            fetch_us_quotes_with_cancel(agent, &missing_stocks, false, cancel);
        stock_map.extend(fallback_map);
        if fb_err.as_ref().is_some_and(should_short_circuit_batch) {
            yahoo_short_circuited = true;
        }
        if fb_err.is_some() {
            last_err = fb_err;
        }
    }

    // 缺漏的美股大盤指數退回 Yahoo Finance v8 chart 備援（Yahoo 本輪已短路則不再重試）
    if include_indices
        && !yahoo_short_circuited
        && let Some(idx_fb_err) =
            fetch_yahoo_missing_indices(agent, US_MARKET_INDICES, &mut indices_map, cancel)
    {
        last_err = Some(idx_fb_err);
    }

    if items.is_empty() {
        last_err = finalize_empty_watchlist_indices_error(
            include_indices,
            indices_map.is_empty(),
            cancel.load(Ordering::Acquire),
            last_err,
            QuoteErrorKind::NetworkConnect,
            "US",
        );
    } else if !stock_map.is_empty() && stock_map.len() >= items.len() {
        last_err = None;
    }
    (stock_map, indices_map, last_err)
}

/// 抓取美股四大指數：優先透過 Cnyes 單次批次 API 取得全部 4 檔（1 次請求），
/// 若有缺漏再針對缺漏項目以 Yahoo Finance v8 chart 備援。
#[cfg(test)]
pub fn fetch_us_indices_with_cancel(
    agent: &ureq::Agent,
    cancel: &AtomicBool,
) -> HashMap<String, QuoteData> {
    fetch_us_batch_with_indices_and_cancel(agent, &[], false, true, cancel).1
}

/// 驗證單一股票代碼是否真實存在且可取得有效報價，成功時回傳顯示名稱
pub fn verify_stock_symbol(symbol: &str, market: Market) -> Result<String, QuoteError> {
    let clean = sanitize_symbol(symbol);
    if clean.is_empty() {
        return Err(QuoteError::new(QuoteErrorKind::InvalidSymbol));
    }
    let item = StockItem {
        symbol: clean.clone(),
        name: clean,
        market,
        shares: 0.0,
        avg_cost: 0.0,
    };
    let key = item.key();
    let agent = build_agent();
    let cancel = AtomicBool::new(false);
    let (map, err) = match market {
        Market::Tw => {
            match fetch_tw_batch_with_indices_and_cancel(&agent, &[&item], false, &cancel).0 {
                Ok(m) => (m, None),
                Err(e) => (HashMap::new(), Some(e)),
            }
        }
        Market::Us => fetch_us_quotes_with_cancel(&agent, &[&item], false, &cancel),
    };
    if let Some(q) = map.get(&key)
        && q.price.is_finite()
        && q.price > 0.0
    {
        let name = q.display_name.trim();
        return Ok(if name.is_empty() {
            item.symbol
        } else {
            name.to_string()
        });
    }
    if let Some(e) = err {
        if e.is_network_error() {
            return Err(e);
        }
        let mut not_found =
            QuoteError::new(QuoteErrorKind::QuoteNotFound).with_target(&item.symbol);
        if let Some(det) = e.detail {
            not_found = not_found.with_detail(det);
        }
        return Err(not_found);
    }
    Err(QuoteError::new(QuoteErrorKind::QuoteNotFound).with_target(&item.symbol))
}

/// Search symbols (TW & US) via Yahoo Finance public search endpoint.
pub fn search_symbols(query: &str) -> Result<Vec<SearchResult>, QuoteError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let agent = build_agent();
    let encoded = url_encode_component(trimmed);
    let url = format!(
        "https://query1.finance.yahoo.com/v1/finance/search?q={encoded}&quotesCount=8&newsCount=0&lang=zh-Hant-TW&region=TW"
    );

    let resp = agent
        .get(&url)
        .call()
        .map_err(|e| ureq_err_to_quote_error(e, Some("Yahoo"), None, true))?;
    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::SearchParse)
            .with_source("Yahoo")
            .with_detail(e.to_string())
    })?;

    Ok(parse_yahoo_search_quotes(&body))
}

pub(crate) fn parse_yahoo_search_quotes(body: &Value) -> Vec<SearchResult> {
    let mut out = Vec::new();
    if let Some(arr) = body.get("quotes").and_then(|v| v.as_array()) {
        for q in arr {
            let raw_sym = match q.get("symbol").and_then(|v| v.as_str()) {
                Some(s) => s,
                None => continue,
            };
            let exchange = pick_non_empty_str(q, "exchDisp")
                .or_else(|| pick_non_empty_str(q, "exchange"))
                .unwrap_or("")
                .to_string();

            if let Some(code) = raw_sym
                .strip_suffix(".TW")
                .or_else(|| raw_sym.strip_suffix(".TWO"))
            {
                let name = pick_non_empty_str(q, "longname")
                    .or_else(|| pick_non_empty_str(q, "shortname"))
                    .unwrap_or(raw_sym)
                    .to_string();
                out.push(SearchResult {
                    symbol: code.to_uppercase(),
                    name,
                    market: Market::Tw,
                    exchange,
                });
            } else if !raw_sym.contains('.') {
                let name = pick_non_empty_str(q, "shortname")
                    .or_else(|| pick_non_empty_str(q, "longname"))
                    .unwrap_or(raw_sym)
                    .to_string();
                out.push(SearchResult {
                    symbol: raw_sym.to_uppercase(),
                    name,
                    market: Market::Us,
                    exchange,
                });
            }
        }
    }
    out
}

/// Heuristic to guess market from user input (digits => TW, letters => US).
pub fn guess_market(symbol: &str) -> Market {
    if symbol
        .trim()
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_digit)
    {
        Market::Tw
    } else {
        Market::Us
    }
}

// ============================================================================
// 貨幣匯率（FX）報價
// ============================================================================

#[derive(Debug, Clone)]
pub struct FxQuoteData {
    #[allow(dead_code)]
    pub key: String,
    pub rate: f64,
    #[allow(dead_code)]
    pub prev_close: f64,
    pub change: f64,
    pub change_percent: f64,
    #[allow(dead_code)]
    pub updated_at: String,
}

/// 依匯率數值量級動態決定顯示小數位數（避免日圓/韓元/越南盾精度不足）
pub fn fx_decimals(rate: f64) -> usize {
    let a = rate.abs();
    if !a.is_finite() {
        2
    } else if a < 0.01 {
        5
    } else if a < 10.0 {
        4
    } else if a < 100.0 {
        3
    } else {
        2
    }
}

pub fn format_fx_rate(val: f64) -> String {
    if !val.is_finite() || val <= 0.0 {
        return "--".to_string();
    }
    let dec = fx_decimals(val);
    format!("{val:.dec$}")
}

pub fn format_fx_change(change: f64, ref_rate: f64) -> String {
    if !change.is_finite() {
        return "--".to_string();
    }
    let dec = fx_decimals(ref_rate);
    let threshold = 0.5 * 10_f64.powi(-(dec as i32));
    let delta = if change.abs() < threshold {
        0.0
    } else {
        change
    };
    let sign = if delta > 0.0 { "+" } else { "" };
    format!("{sign}{delta:.dec$}")
}

fn parse_fx_quote_from_body(pair: &FxPair, body: &Value) -> Result<FxQuoteData, QuoteError> {
    let meta = body.pointer("/chart/result/0/meta").ok_or_else(|| {
        QuoteError::new(QuoteErrorKind::QuoteNotFound)
            .with_source("FX")
            .with_target(pair.key())
    })?;

    let rate = parse_f64_opt(meta.get("regularMarketPrice"))
        .filter(|&v| v.is_finite() && v > 0.0)
        .ok_or_else(|| {
            QuoteError::new(QuoteErrorKind::NoCurrentPrice)
                .with_source("FX")
                .with_target(pair.key())
        })?;

    let prev_close = parse_f64_opt(meta.get("chartPreviousClose"))
        .filter(|&v| v.is_finite() && v > 0.0)
        .or_else(|| parse_f64_opt(meta.get("previousClose")).filter(|&v| v.is_finite() && v > 0.0))
        .unwrap_or(rate);

    let change = rate - prev_close;
    let change_percent = if prev_close > 0.0 {
        (change / prev_close) * 100.0
    } else {
        0.0
    };

    Ok(FxQuoteData {
        key: pair.key(),
        rate,
        prev_close,
        change,
        change_percent,
        updated_at: now_hms(),
    })
}

/// 抓取單一貨幣對之 Yahoo Finance 輕量即期匯率（`interval=1d&range=1d`）
fn fetch_fx_single(agent: &ureq::Agent, pair: &FxPair) -> Result<FxQuoteData, QuoteError> {
    if !pair.is_valid() {
        return Err(QuoteError::new(QuoteErrorKind::InvalidFxPair).with_target(pair.key()));
    }
    let yahoo_sym = url_encode_component(&pair.yahoo_symbol());
    let ts = Utc::now().timestamp_millis();
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{yahoo_sym}?interval=1d&range=1d&_={ts}"
    );
    let resp = agent
        .get(&url)
        .set("Cache-Control", "no-cache")
        .call()
        .map_err(|e| ureq_err_to_quote_error(e, Some("FX"), Some(pair.key()), false))?;
    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES).map_err(|e| {
        QuoteError::new(QuoteErrorKind::InvalidResponse)
            .with_source("FX")
            .with_target(pair.key())
            .with_detail(e.to_string())
    })?;

    parse_fx_quote_from_body(pair, &body)
}

pub fn fetch_fx_quotes_with_cancel(
    agent: &ureq::Agent,
    pairs: &[FxPair],
    cancel: &AtomicBool,
) -> (HashMap<String, FxQuoteData>, Option<QuoteError>) {
    let mut map = HashMap::new();
    let mut last_err = None;
    for pair in pairs {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if !pair.is_valid() {
            continue;
        }
        match fetch_fx_single(agent, pair) {
            Ok(q) => {
                map.insert(pair.key(), q);
            }
            Err(e) => {
                let stop = should_short_circuit_batch(&e);
                last_err = Some(e);
                if stop {
                    break;
                }
            }
        }
    }
    (map, last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires live network"]
    fn test_live_tw_and_us_quotes() {
        let agent = build_agent();
        let tw_item = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 1000.0,
            avg_cost: 1000.0,
        };
        let us_item = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 10.0,
            avg_cost: 120.0,
        };

        let tw_map = fetch_tw_batch(&agent, &[&tw_item]).expect("TW fetch failed");
        let tw_q = tw_map.get(&tw_item.key()).expect("2330 quote missing");
        println!(
            "TW 2330: {} @ {:.2} ({:+.2}%) via {}",
            tw_q.display_name, tw_q.price, tw_q.change_percent, tw_q.source
        );
        assert!(tw_q.price > 0.0);
        let (tw_pnl, tw_pct) = tw_item.pnl(tw_q.price).expect("TW pnl missing");
        println!("TW 2330 P&L: {:+.0} ({:+.2}%)", tw_pnl, tw_pct);

        let (us_map, us_err) = fetch_us_quotes(&agent, &[&us_item], true);
        let us_q = us_map
            .get(&us_item.key())
            .unwrap_or_else(|| panic!("NVDA quote missing: {:?}", us_err));
        println!(
            "US NVDA: {} @ {:.2} ({:+.2}%) via {}",
            us_q.display_name, us_q.price, us_q.change_percent, us_q.source
        );
        assert!(us_q.price > 0.0);
        let (us_pnl, us_pct) = us_item.pnl(us_q.price).expect("US pnl missing");
        println!(
            "US NVDA: {} @ {:.2} ({:+.2}%) via {}",
            us_q.display_name, us_q.price, us_q.change_percent, us_q.source
        );
        println!("US NVDA P&L: {:+.2} ({:+.2}%)", us_pnl, us_pct);
    }

    #[test]
    fn test_fx_rate_formatting() {
        assert_eq!(format_fx_rate(0.00128), "0.00128");
        assert_eq!(format_fx_rate(0.2135), "0.2135");
        assert_eq!(format_fx_rate(4.482), "4.4820");
        assert_eq!(format_fx_rate(32.452), "32.452");
        assert_eq!(format_fx_rate(154.25), "154.25");
        assert_eq!(format_fx_rate(f64::NAN), "--");
        assert_eq!(format_fx_rate(0.0), "--");
        assert_eq!(format_fx_change(0.085, 32.452), "+0.085");
        assert_eq!(format_fx_change(-0.0012, 0.2135), "-0.0012");
    }

    #[test]
    fn test_parse_yahoo_search_quotes_tw_us_filtering() {
        let json: Value = serde_json::json!({
            "quotes": [
                { "symbol": "0050.TW", "shortname": "YUANTA", "longname": "元大台灣50", "exchDisp": "Taiwan" },
                { "symbol": "8069.TWO", "shortname": "E INK", "longname": "", "exchDisp": "Taipei" },
                { "symbol": "0050.HK", "shortname": "HK FERRY", "longname": "香港小輪", "exchDisp": "HKSE" },
                { "symbol": "NVDA", "shortname": "NVIDIA Corporation", "longname": "NVIDIA Corp", "exchDisp": "NASDAQ" },
                { "symbol": "AAPL", "shortname": "", "longname": "Apple Inc.", "exchDisp": "NASDAQ" },
                { "symbol": "NVDA.TO", "shortname": "NVIDIA CDR", "exchDisp": "Toronto" }
            ]
        });
        let res = parse_yahoo_search_quotes(&json);
        assert_eq!(res.len(), 4);
        assert_eq!(
            (res[0].market, res[0].symbol.as_str(), res[0].name.as_str()),
            (Market::Tw, "0050", "元大台灣50")
        );
        assert_eq!(
            (res[1].market, res[1].symbol.as_str(), res[1].name.as_str()),
            (Market::Tw, "8069", "E INK")
        );
        assert_eq!(
            (res[2].market, res[2].symbol.as_str(), res[2].name.as_str()),
            (Market::Us, "NVDA", "NVIDIA Corporation")
        );
        assert_eq!(
            (res[3].market, res[3].symbol.as_str(), res[3].name.as_str()),
            (Market::Us, "AAPL", "Apple Inc.")
        );
    }

    #[test]
    fn test_guess_market_inputs() {
        assert_eq!(guess_market("0050"), Market::Tw);
        assert_eq!(guess_market(" 00406A "), Market::Tw);
        assert_eq!(guess_market("NVDA"), Market::Us);
        assert_eq!(guess_market("BRK.B"), Market::Us);
        assert_eq!(guess_market(""), Market::Us);
    }

    #[test]
    fn test_parse_f64_opt_and_book_price_reject_non_finite() {
        assert_eq!(parse_f64_opt(Some(&serde_json::json!("NaN"))), None);
        assert_eq!(parse_f64_opt(Some(&serde_json::json!("inf"))), None);
        assert_eq!(parse_f64_opt(Some(&serde_json::json!("-inf"))), None);
        assert_eq!(parse_f64_opt(Some(&serde_json::json!("-"))), None);
        assert_eq!(parse_f64_opt(Some(&serde_json::json!(""))), None);
        assert_eq!(
            parse_f64_opt(Some(&serde_json::json!("123.45"))),
            Some(123.45)
        );
        assert_eq!(parse_f64_opt(Some(&serde_json::json!(99.5))), Some(99.5));

        assert_eq!(
            parse_first_book_price(Some(&serde_json::json!("NaN_100.5"))),
            Some(100.5)
        );
        assert_eq!(
            parse_first_book_price(Some(&serde_json::json!("inf_-inf"))),
            None
        );
        assert_eq!(
            parse_first_book_price(Some(&serde_json::json!("0_250.0"))),
            Some(250.0)
        );
    }

    #[test]
    fn test_parse_intraday_points_regular_and_previous_session_fallback() {
        let tp = TradingPeriod {
            pre_start: 100,
            pre_end: 200,
            reg_start: 200,
            reg_end: 300,
            post_start: 300,
            post_end: 400,
        };
        // Case 1: Some points fall inside [200, 300] -> filter to regular window when !include_extended
        let body_in_window = serde_json::json!({
            "chart": { "result": [{
                "timestamp": [150, 220, 260, 350],
                "indicators": { "quote": [{ "close": [99.0, 100.0, 101.0, 102.0], "volume": [1, 2, 3, 4] }] }
            }]}
        });
        let reg_only = parse_intraday_points(&body_in_window, Some(tp), false);
        assert_eq!(reg_only.len(), 2);
        assert_eq!(reg_only[0].ts, 220);
        assert_eq!(reg_only[1].ts, 260);

        // Case 2: Pre-market / holiday where points are from previous session (< reg_start) -> keep unfiltered
        let body_prev_session = serde_json::json!({
            "chart": { "result": [{
                "timestamp": [50, 60, 70],
                "indicators": { "quote": [{ "close": [95.0, 96.0, 0.0], "volume": [10, 20, 30] }] }
            }]}
        });
        let prev = parse_intraday_points(&body_prev_session, Some(tp), false);
        assert_eq!(prev.len(), 2);
        assert_eq!(prev[0].ts, 50);
        assert_eq!(prev[1].ts, 60);
    }

    #[test]
    fn test_yahoo_meta_open_preferred_and_non_positive_reg_price_rejected() {
        let item = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let body_meta_open = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 140.0,
                    "regularMarketOpen": 138.5,
                    "chartPreviousClose": 135.0
                },
                "indicators": { "quote": [{ "open": [137.0] }] }
            }]}
        });
        let q1 = parse_yahoo_quote_from_body("NVDA", &item, false, false, &body_meta_open).unwrap();
        assert_eq!(q1.open, Some(138.5));

        let body_fallback_open = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 140.0,
                    "chartPreviousClose": 135.0
                },
                "indicators": { "quote": [{ "open": [137.0] }] }
            }]}
        });
        let q2 =
            parse_yahoo_quote_from_body("NVDA", &item, false, false, &body_fallback_open).unwrap();
        assert_eq!(q2.open, Some(137.0));

        let body_bad_price = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 0.0
                }
            }]}
        });
        assert!(parse_yahoo_quote_from_body("NVDA", &item, false, false, &body_bad_price).is_err());
    }

    #[test]
    fn test_yahoo_extended_ignores_overnight_fullday_price() {
        let item = StockItem {
            symbol: "VOO".into(),
            name: "Vanguard S&P 500 ETF".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let body = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 665.88,
                    "regularMarketTime": 1796763600,
                    "chartPreviousClose": 662.89,
                    "fulldayPrice": 662.30,
                    "fulldayChange": -0.59,
                    "fulldayChangePercent": -0.089
                },
                "timestamp": [1796763600, 1796777745],
                "indicators": { "quote": [{ "close": [665.88, 663.83] }] }
            }]}
        });

        let q_ext = parse_yahoo_quote_from_body("VOO", &item, true, false, &body).unwrap();
        assert!((q_ext.price - 663.83).abs() < 1e-9);
        assert!((q_ext.prev_close - 662.89).abs() < 1e-9);
        assert!(q_ext.change > 0.0);
        assert!(q_ext.intraday_points.is_empty());

        let q_reg = parse_yahoo_quote_from_body("VOO", &item, false, true, &body).unwrap();
        assert!((q_reg.price - 665.88).abs() < 1e-9);
        assert!((q_reg.prev_close - 662.89).abs() < 1e-9);
        assert_eq!(q_reg.intraday_points.len(), 2);

        // 末筆時間戳為 null 或 <= 0 時應略過而非提前中斷，且 chartPreviousClose=0 應退回 previousClose
        let body_edge = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 665.88,
                    "regularMarketTime": 1796763600,
                    "chartPreviousClose": 0.0,
                    "previousClose": 662.89
                },
                "timestamp": [1796763600, 1796777745, null, 0],
                "indicators": { "quote": [{ "close": [665.88, 663.83, 660.00, 659.00] }] }
            }]}
        });
        let q_edge = parse_yahoo_quote_from_body("VOO", &item, true, false, &body_edge).unwrap();
        assert!((q_edge.price - 663.83).abs() < 1e-9);
        assert!((q_edge.prev_close - 662.89).abs() < 1e-9);
    }

    #[test]
    fn test_parse_cnyes_intraday_descending_units_and_session_clamp() {
        let item = StockItem {
            symbol: "00406A".into(),
            name: "00406A".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let body = serde_json::json!({
            "data": {
                "s": "ok",
                "t": [1796691720, 1796691660, 1796691600],
                "o": [6.49, 6.45, 6.37],
                "c": [6.50, 6.48, 6.42],
                "v": [10.0, 25.0, 50.0],
                "session": [[1796691600, 1796708100]],
                "quote": {
                    "6": 6.50,
                    "12": 6.54,
                    "13": 6.31,
                    "21": 6.47,
                    "800001": 200.0,
                    "200009": "主動中信台灣收益"
                }
            }
        });
        let chart = parse_cnyes_intraday_from_body(&item, &body).expect("Cnyes parse failed");
        assert_eq!(chart.source, "Cnyes");
        assert_eq!(chart.display_name, "主動中信台灣收益");
        assert!((chart.price - 6.50).abs() < 1e-9);
        assert!((chart.prev_close - 6.47).abs() < 1e-9);
        assert_eq!(chart.open, Some(6.37));
        assert_eq!(chart.high, Some(6.54));
        assert_eq!(chart.low, Some(6.31));
        assert_eq!(chart.volume, Some(200_000));
        assert_eq!(chart.points.len(), 3);
        assert_eq!(chart.points[0].ts, 1796691600);
        assert_eq!(chart.points[0].volume, 50_000);
        assert_eq!(chart.points[2].ts, 1796691720);
        assert_eq!(chart.points[2].volume, 10_000);
        let tp = chart.trading_period.expect("session missing");
        assert_eq!(tp.reg_start, 1796691600);
        assert_eq!(tp.reg_end, 1796691600 + 4 * 3600 + 30 * 60);

        // Empty points must return Err so caller falls back to Yahoo
        let empty_body = serde_json::json!({
            "data": { "s": "ok", "t": [], "c": [], "quote": { "6": 6.50, "21": 6.47 } }
        });
        assert!(parse_cnyes_intraday_from_body(&item, &empty_body).is_err());
    }

    #[test]
    fn test_verify_stock_symbol_rejects_empty() {
        assert!(verify_stock_symbol("", Market::Tw).is_err());
        assert!(verify_stock_symbol("   ", Market::Us).is_err());
    }

    #[test]
    #[ignore = "requires live network"]
    fn test_live_verify_stock_symbol() {
        assert!(verify_stock_symbol("999999", Market::Tw).is_err());
        let ok_tw = verify_stock_symbol("2330", Market::Tw).expect("2330 should verify");
        assert!(!ok_tw.is_empty());
    }

    #[test]
    fn test_normalize_tw_code_and_lots_to_shares() {
        assert_eq!(normalize_tw_code("2330"), "2330");
        assert_eq!(normalize_tw_code(" 2330.TW "), "2330");
        assert_eq!(normalize_tw_code("6488.two"), "6488");
        assert_eq!(normalize_tw_code("00406A.Tw"), "00406A");
        assert_eq!(normalize_tw_code(".TW"), ".TW");

        assert_eq!(
            parse_tw_lots_to_shares(Some(&serde_json::json!("123"))),
            Some(123_000)
        );
        assert_eq!(
            parse_tw_lots_to_shares(Some(&serde_json::json!("1.5"))),
            Some(1_500)
        );
        assert_eq!(
            parse_tw_lots_to_shares(Some(&serde_json::json!(42))),
            Some(42_000)
        );
        assert_eq!(parse_tw_lots_to_shares(Some(&serde_json::json!("-"))), None);
        assert_eq!(parse_tw_lots_to_shares(Some(&serde_json::json!(-1))), None);
    }

    #[test]
    fn test_fx_prev_close_fallback_and_negative_zero_change() {
        let pair = FxPair::new("USD", "TWD");
        let body = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 32.60,
                    "chartPreviousClose": 0.0,
                    "previousClose": 32.50
                }
            }]}
        });
        let q = parse_fx_quote_from_body(&pair, &body).unwrap();
        assert!((q.prev_close - 32.50).abs() < 1e-9);
        assert!((q.change - 0.10).abs() < 1e-9);

        let body_nan = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 32.60,
                    "chartPreviousClose": "NaN",
                    "previousClose": 32.40
                }
            }]}
        });
        let q_nan = parse_fx_quote_from_body(&pair, &body_nan).unwrap();
        assert!((q_nan.prev_close - 32.40).abs() < 1e-9);

        assert_eq!(format_fx_change(-0.0001, 32.452), "0.000");
        assert_eq!(format_fx_change(-0.0, 32.452), "0.000");
        assert_eq!(format_fx_change(-0.001, 154.25), "0.00");
        assert_eq!(format_fx_change(-0.00001, 0.2135), "0.0000");
    }

    #[test]
    fn test_yahoo_null_and_empty_string_fallbacks_and_url_encode() {
        let search_json = serde_json::json!({
            "quotes": [
                { "symbol": "2330.TW", "shortname": null, "longname": "台積電", "exchDisp": null, "exchange": "TAI" },
                { "symbol": "AAPL", "shortname": "   ", "longname": "Apple Inc.", "exchDisp": "", "exchange": "NMS" }
            ]
        });
        let results = parse_yahoo_search_quotes(&search_json);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].name, "台積電");
        assert_eq!(results[0].exchange, "TAI");
        assert_eq!(results[1].name, "Apple Inc.");
        assert_eq!(results[1].exchange, "NMS");

        let item = StockItem {
            symbol: "AAPL".into(),
            name: "".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let quote_json = serde_json::json!({
            "chart": { "result": [{
                "meta": {
                    "regularMarketPrice": 200.0,
                    "chartPreviousClose": 198.0,
                    "shortName": null,
                    "longName": "Apple Inc."
                }
            }]}
        });
        let q = parse_yahoo_quote_from_body("AAPL", &item, false, false, &quote_json).unwrap();
        assert_eq!(q.display_name, "Apple Inc.");

        assert_eq!(url_encode_component("^TWII"), "%5ETWII");
        assert_eq!(url_encode_component("2330.TW"), "2330.TW");
        assert_eq!(url_encode_component("a b&c"), "a%20b%26c");
        assert!(should_short_circuit_batch(&QuoteError::new(
            QuoteErrorKind::HttpStatus(429)
        )));
        assert!(should_short_circuit_batch(&QuoteError::new(
            QuoteErrorKind::NetworkTimeout
        )));
        assert!(should_short_circuit_batch(&QuoteError::new(
            QuoteErrorKind::NetworkConnect
        )));
        assert!(!should_short_circuit_batch(&QuoteError::new(
            QuoteErrorKind::HttpStatus(404)
        )));
        assert_eq!(sanitize_symbol("."), "");
        assert_eq!(sanitize_symbol(".."), "");
        assert_eq!(sanitize_symbol(" .. "), "");
    }

    #[test]
    fn test_read_json_from_reader_enforces_limit() {
        let valid = br#"{"ok":true}"#;
        let parsed = read_json_from_reader(&valid[..], 64).expect("under limit should succeed");
        assert_eq!(parsed.get("ok").and_then(|v| v.as_bool()), Some(true));

        let exact_limit = valid.len() as u64;
        let parsed_exact =
            read_json_from_reader(&valid[..], exact_limit).expect("exact limit should succeed");
        assert_eq!(parsed_exact.get("ok").and_then(|v| v.as_bool()), Some(true));

        let over_limit = exact_limit - 1;
        let err = read_json_from_reader(&valid[..], over_limit)
            .expect_err("1 byte over limit should fail");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("exceeds"));
    }

    #[test]
    fn test_ureq_err_to_quote_error_classification() {
        let resp_429 = ureq::Response::new(429, "Too Many Requests", "").unwrap();
        let qe_429 = ureq_err_to_quote_error(
            ureq::Error::Status(429, resp_429),
            Some("Yahoo"),
            Some("NVDA".into()),
            false,
        );
        assert_eq!(qe_429.kind, QuoteErrorKind::HttpStatus(429));
        assert_eq!(qe_429.source, Some("Yahoo"));
        assert_eq!(qe_429.target.as_deref(), Some("NVDA"));
        assert!(qe_429.detail.is_some());
        assert!(should_short_circuit_batch(&qe_429));

        let resp_500 = ureq::Response::new(500, "Server Error", "").unwrap();
        let qe_500 = ureq_err_to_quote_error(
            ureq::Error::Status(500, resp_500),
            Some("TWSE"),
            None,
            false,
        );
        assert_eq!(qe_500.kind, QuoteErrorKind::HttpStatus(500));
        assert!(!should_short_circuit_batch(&qe_500));
    }

    #[test]
    fn test_parse_cnyes_tw_response_splits_stocks_and_indices() {
        let item_2330 = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let mut by_code: HashMap<String, Vec<&StockItem>> = HashMap::new();
        by_code.insert("2330".to_string(), vec![&item_2330]);

        let body = serde_json::json!({
            "data": [
                {
                    "0": "TWS:2330:STOCK",
                    "6": 1050.0,
                    "21": 1040.0,
                    "19": 1045.0,
                    "12": 1055.0,
                    "13": 1040.0,
                    "800001": 12345.0,
                    "200009": "台積電"
                },
                {
                    "0": "TWS:TSE01:INDEX",
                    "6": 23100.5,
                    "21": 23000.0,
                    "19": 23020.0,
                    "12": 23150.0,
                    "13": 22980.0,
                    "200009": "加權指數"
                },
                {
                    "0": "TWS:OTC01:INDEX",
                    "6": 258.4,
                    "21": 260.0,
                    "200009": "櫃買指數"
                }
            ]
        });

        let mut stock_result = HashMap::new();
        let mut indices_result = HashMap::new();
        parse_cnyes_tw_response(
            &body,
            &by_code,
            true,
            &mut stock_result,
            &mut indices_result,
        )
        .expect("cnyes response parse should succeed");

        assert_eq!(stock_result.len(), 1);
        let q_2330 = stock_result.get(&item_2330.key()).expect("2330 missing");
        assert_eq!(q_2330.symbol, "2330");
        assert_eq!(q_2330.display_name, "台積電");
        assert!((q_2330.price - 1050.0).abs() < 1e-9);
        assert_eq!(q_2330.volume, Some(12_345_000));
        assert_eq!(q_2330.source, "Cnyes");

        assert_eq!(indices_result.len(), 2);
        let twii = indices_result.get("^TWII").expect("^TWII missing");
        assert_eq!(twii.symbol, "^TWII");
        assert_eq!(twii.display_name, "加權指數");
        assert_eq!(twii.market, Market::Tw);
        assert!((twii.price - 23100.5).abs() < 1e-9);
        assert!((twii.change - 100.5).abs() < 1e-9);
        assert_eq!(twii.source, "Cnyes");

        let twoii = indices_result.get("^TWOII").expect("^TWOII missing");
        assert_eq!(twoii.symbol, "^TWOII");
        assert_eq!(twoii.display_name, "櫃買指數");
        assert!((twoii.price - 258.4).abs() < 1e-9);
        assert!((twoii.change - (-1.6)).abs() < 1e-9);
    }

    #[test]
    fn test_parse_mis_tw_indices_response_case_insensitive_code() {
        let body = serde_json::json!({
            "rtcode": "0000",
            "msgArray": [
                {
                    "c": "t00",
                    "n": "發行量加權股價指數",
                    "z": "23100.50",
                    "y": "23000.00",
                    "o": "23020.00",
                    "h": "23150.00",
                    "l": "22980.00",
                    "v": "320000"
                },
                {
                    "c": "O00",
                    "n": "櫃買指數",
                    "z": "-",
                    "y": "260.00"
                },
                {
                    "c": "2330",
                    "n": "台積電",
                    "z": "1050.00",
                    "y": "1040.00"
                }
            ]
        });

        let mut indices_result = HashMap::new();
        parse_mis_tw_indices_response(&body, &mut indices_result);

        assert_eq!(indices_result.len(), 2);
        let twii = indices_result.get("^TWII").expect("^TWII missing");
        assert_eq!(twii.symbol, "^TWII");
        assert_eq!(twii.display_name, "發行量加權股價指數");
        assert_eq!(twii.source, "TWSE");
        assert!((twii.price - 23100.5).abs() < 1e-9);
        assert!((twii.prev_close - 23000.0).abs() < 1e-9);
        assert_eq!(twii.open, Some(23020.0));
        assert_eq!(twii.high, Some(23150.0));
        assert_eq!(twii.low, Some(22980.0));

        let twoii = indices_result.get("^TWOII").expect("^TWOII missing");
        assert_eq!(twoii.symbol, "^TWOII");
        assert_eq!(twoii.display_name, "櫃買指數");
        assert!((twoii.price - 260.0).abs() < 1e-9);
        assert!((twoii.change - 0.0).abs() < 1e-9);
    }

    #[test]
    fn test_parse_cnyes_us_indices_response() {
        let body = serde_json::json!({
            "statusCode": 200,
            "data": [
                {
                    "0": "GI:INX:INDEX",
                    "200009": "S&P 500",
                    "6": 7428.48,
                    "21": 7378.44,
                    "19": 7396.35,
                    "12": 7431.88,
                    "13": 7393.87,
                    "200013": 297765.0
                },
                {
                    "0": "GI:DJI:INDEX",
                    "200009": "道瓊指數",
                    "6": 50458.14,
                    "21": 50106.46,
                    "200013": 73897567.0
                },
                {
                    "0": "GI:UNKNOWN:INDEX",
                    "6": 100.0,
                    "21": 99.0
                }
            ]
        });

        let mut map = HashMap::new();
        parse_cnyes_us_indices_response(&body, &mut map);

        assert_eq!(map.len(), 2);
        let spx = map.get("^GSPC").expect("^GSPC missing");
        assert_eq!(spx.source, "Cnyes");
        assert_eq!(spx.market, Market::Us);
        assert!((spx.price - 7428.48).abs() < 1e-9);
        assert_eq!(spx.volume, Some(297_765));

        let dji = map.get("^DJI").expect("^DJI missing");
        assert_eq!(dji.source, "Cnyes");
        assert!((dji.price - 50458.14).abs() < 1e-9);
        assert_eq!(dji.volume, Some(73_897_567));
    }

    #[test]
    fn test_parse_cnyes_us_response_splits_stocks_and_indices() {
        let nvda = StockItem {
            symbol: "NVDA".to_string(),
            name: "NVIDIA".to_string(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let spy = StockItem {
            symbol: "SPY".to_string(),
            name: "SPY".to_string(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let mut by_sym: HashMap<String, Vec<&StockItem>> = HashMap::new();
        by_sym.insert("NVDA".to_string(), vec![&nvda]);
        by_sym.insert("SPY".to_string(), vec![&spy]);

        let body = serde_json::json!({
            "statusCode": 200,
            "data": [
                {
                    "0": "USS:NVDA:STOCK",
                    "200009": "輝達",
                    "6": 142.81,
                    "21": 140.81,
                    "200013": 45640052.0
                },
                {
                    "0": "USS:SPY:STOCK",
                    "200009": "SPDR S&P 500 ETF",
                    "6": 739.6,
                    "21": 734.44,
                    "200013": 7135659.0
                },
                {
                    "0": "GI:INX:INDEX",
                    "200009": "S&P 500",
                    "6": 7430.44,
                    "21": 7378.44,
                    "200013": 314415.0
                }
            ]
        });

        let mut stock_result = HashMap::new();
        let mut indices_result = HashMap::new();
        parse_cnyes_us_response(&body, &by_sym, true, &mut stock_result, &mut indices_result)
            .expect("valid cnyes us batch response");

        assert_eq!(stock_result.len(), 2);
        assert_eq!(indices_result.len(), 1);
        let q_nvda = stock_result.get(&nvda.key()).expect("NVDA missing");
        assert_eq!(q_nvda.source, "Cnyes");
        assert_eq!(q_nvda.display_name, "NVIDIA");
        assert!((q_nvda.price - 142.81).abs() < 1e-9);
        assert_eq!(q_nvda.volume, Some(45_640_052));

        let q_spx = indices_result.get("^GSPC").expect("^GSPC missing");
        assert_eq!(q_spx.source, "Cnyes");
        assert!((q_spx.price - 7430.44).abs() < 1e-9);
    }

    #[test]
    fn test_batch_and_us_indices_cancelled_short_circuit() {
        let agent = build_agent();
        let cancel = AtomicBool::new(true);
        let (stock_res, idx_map) =
            fetch_tw_batch_with_indices_and_cancel(&agent, &[], true, &cancel);
        assert!(stock_res.expect("empty/cancelled should be Ok").is_empty());
        assert!(idx_map.is_empty());

        let us_idx = fetch_us_indices_with_cancel(&agent, &cancel);
        assert!(us_idx.is_empty());
    }

    #[test]
    fn test_parse_cnyes_tw_and_us_error_and_invalid_price_boundaries() {
        let tw_2330 = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let mut by_tw: HashMap<String, Vec<&StockItem>> = HashMap::new();
        by_tw.insert("2330".to_string(), vec![&tw_2330]);

        let us_nvda = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let mut by_us: HashMap<String, Vec<&StockItem>> = HashMap::new();
        by_us.insert("NVDA".to_string(), vec![&us_nvda]);

        for bad_body in [
            serde_json::json!({}),
            serde_json::json!({ "data": null }),
            serde_json::json!({ "data": { "bad": 1 } }),
            serde_json::json!({ "data": "not-an-array" }),
        ] {
            let mut s = HashMap::new();
            let mut i = HashMap::new();
            let err_tw = parse_cnyes_tw_response(&bad_body, &by_tw, false, &mut s, &mut i)
                .expect_err("missing/non-array data must fail for TW");
            assert_eq!(err_tw.kind, QuoteErrorKind::InvalidResponse);

            let err_us = parse_cnyes_us_response(&bad_body, &by_us, false, &mut s, &mut i)
                .expect_err("missing/non-array data must fail for US");
            assert_eq!(err_us.kind, QuoteErrorKind::InvalidResponse);
        }

        // 成交價 "6" 為 0.0 / 負數 / null 時安全略過，同批合法項目不受影響
        let tw_mixed = serde_json::json!({
            "data": [
                { "0": "TWS:2317:STOCK", "6": 0.0, "21": 150.0 },
                { "0": "TWS:0050:STOCK", "6": -10.0, "21": 190.0 },
                { "0": "TWS:2454:STOCK", "6": null, "21": 1200.0 },
                { "0": "TWS:2330:STOCK", "6": 1050.0, "21": 1040.0, "200009": "台積電" }
            ]
        });
        let mut tw_stocks = HashMap::new();
        let mut tw_indices = HashMap::new();
        parse_cnyes_tw_response(&tw_mixed, &by_tw, false, &mut tw_stocks, &mut tw_indices)
            .expect("mixed TW array should succeed");
        assert_eq!(tw_stocks.len(), 1);
        assert!(tw_stocks.contains_key(&tw_2330.key()));

        let us_mixed = serde_json::json!({
            "data": [
                { "0": "USS:AAPL:STOCK", "6": 0.0, "21": 220.0 },
                { "0": "USS:TSLA:STOCK", "6": -5.0, "21": 250.0 },
                { "0": "USS:MSFT:STOCK", "6": null, "21": 400.0 },
                { "0": "USS:NVDA:STOCK", "6": 140.0, "21": 138.0, "200009": "NVIDIA" }
            ]
        });
        let mut us_stocks = HashMap::new();
        let mut us_indices = HashMap::new();
        parse_cnyes_us_response(&us_mixed, &by_us, false, &mut us_stocks, &mut us_indices)
            .expect("mixed US array should succeed");
        assert_eq!(us_stocks.len(), 1);
        assert!(us_stocks.contains_key(&us_nvda.key()));
    }

    #[test]
    fn test_parse_cnyes_intraday_from_body_error_kinds() {
        let item = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };

        let missing_data = serde_json::json!({});
        assert_eq!(
            parse_cnyes_intraday_from_body(&item, &missing_data)
                .unwrap_err()
                .kind,
            QuoteErrorKind::InvalidResponse
        );

        let bad_status = serde_json::json!({ "data": { "s": "no_data" } });
        assert_eq!(
            parse_cnyes_intraday_from_body(&item, &bad_status)
                .unwrap_err()
                .kind,
            QuoteErrorKind::NoIntradayData
        );

        let missing_quote = serde_json::json!({ "data": { "s": "ok" } });
        assert_eq!(
            parse_cnyes_intraday_from_body(&item, &missing_quote)
                .unwrap_err()
                .kind,
            QuoteErrorKind::QuoteNotFound
        );

        let non_object_quote = serde_json::json!({ "data": { "s": "ok", "quote": [] } });
        assert_eq!(
            parse_cnyes_intraday_from_body(&item, &non_object_quote)
                .unwrap_err()
                .kind,
            QuoteErrorKind::QuoteNotFound
        );

        for bad_price in [
            serde_json::json!(0.0),
            serde_json::json!(-12.5),
            serde_json::json!(null),
        ] {
            let body = serde_json::json!({
                "data": { "s": "ok", "quote": { "6": bad_price, "21": 1000.0 } }
            });
            assert_eq!(
                parse_cnyes_intraday_from_body(&item, &body)
                    .unwrap_err()
                    .kind,
                QuoteErrorKind::NoCurrentPrice
            );
        }
    }

    #[test]
    fn test_parse_mis_quote_entry_fallback_and_prev_close_guard() {
        // z 為 "-" 時依序退回最佳買價 b
        let bid_fallback = serde_json::json!({
            "c": "2330",
            "n": "台積電",
            "z": "-",
            "b": "100.50_100.00_",
            "a": "101.00_101.50_",
            "y": "99.00"
        });
        let q_bid =
            parse_mis_quote_entry(&bid_fallback, "2330".into(), "2330", Market::Tw, "09:00:00")
                .expect("should fall back to best bid");
        assert!((q_bid.price - 100.50).abs() < 1e-9);
        assert!((q_bid.change - 1.50).abs() < 1e-9);

        // b 無效時退回最佳賣價 a
        let ask_fallback = serde_json::json!({
            "c": "2330",
            "n": "台積電",
            "z": "-",
            "b": "-",
            "a": "101.25_101.50_",
            "y": "99.00"
        });
        let q_ask =
            parse_mis_quote_entry(&ask_fallback, "2330".into(), "2330", Market::Tw, "09:00:00")
                .expect("should fall back to best ask");
        assert!((q_ask.price - 101.25).abs() < 1e-9);

        // 昨收 y <= 0 或缺失時安全拒絕回傳 None
        for bad_entry in [
            serde_json::json!({ "z": "100.00", "y": "0.00" }),
            serde_json::json!({ "z": "100.00", "y": "-5.00" }),
            serde_json::json!({ "z": "100.00", "y": "-" }),
            serde_json::json!({ "z": "100.00" }),
        ] {
            assert!(
                parse_mis_quote_entry(&bad_entry, "2330".into(), "2330", Market::Tw, "09:00:00")
                    .is_none()
            );
        }
    }

    #[test]
    fn test_parse_cnyes_tw_response_resolves_display_name_via_stock_item() {
        let legacy_ascii = StockItem {
            symbol: "00406A".into(),
            name: "CTBC INVESTMENTS".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let saved_zh = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let mut by_code: HashMap<String, Vec<&StockItem>> = HashMap::new();
        by_code.insert("00406A".to_string(), vec![&legacy_ascii]);
        by_code.insert("2330".to_string(), vec![&saved_zh]);

        let body = serde_json::json!({
            "data": [
                {
                    "0": "TWS:00406A:STOCK",
                    "6": 6.50,
                    "21": 6.45,
                    "200009": "主動中信台灣收益"
                },
                {
                    "0": "TWS:2330:STOCK",
                    "6": 1050.0,
                    "21": 1040.0,
                    "200009": "TSMC"
                }
            ]
        });

        let mut stock_result = HashMap::new();
        let mut indices_result = HashMap::new();
        parse_cnyes_tw_response(
            &body,
            &by_code,
            false,
            &mut stock_result,
            &mut indices_result,
        )
        .expect("parse should succeed");

        assert_eq!(
            stock_result.get(&legacy_ascii.key()).unwrap().display_name,
            "主動中信台灣收益"
        );
        assert_eq!(
            stock_result.get(&saved_zh.key()).unwrap().display_name,
            "台積電"
        );
    }

    #[test]
    fn test_finalize_empty_watchlist_indices_error_all_cases() {
        let captured = QuoteError::new(QuoteErrorKind::NetworkTimeout).with_source("Yahoo");

        // 1. With captured error -> preserves captured error
        let res = finalize_empty_watchlist_indices_error(
            true,
            true,
            false,
            Some(captured.clone()),
            QuoteErrorKind::TwConnectionFailed,
            "TW",
        )
        .expect("should preserve captured error");
        assert_eq!(res.kind, QuoteErrorKind::NetworkTimeout);
        assert_eq!(res.source, Some("Yahoo"));

        // 2. Without captured error -> falls back to default kind & source (TW and US)
        let tw_fb = finalize_empty_watchlist_indices_error(
            true,
            true,
            false,
            None,
            QuoteErrorKind::TwConnectionFailed,
            "TW",
        )
        .expect("should fall back when no error was captured");
        assert_eq!(tw_fb.kind, QuoteErrorKind::TwConnectionFailed);
        assert_eq!(tw_fb.source, Some("TW"));

        let us_fb = finalize_empty_watchlist_indices_error(
            true,
            true,
            false,
            None,
            QuoteErrorKind::NetworkConnect,
            "US",
        )
        .expect("should fall back when no error was captured");
        assert_eq!(us_fb.kind, QuoteErrorKind::NetworkConnect);
        assert_eq!(us_fb.source, Some("US"));

        // 3. Cancelled -> None (even if indices are empty and last_err is Some)
        assert!(
            finalize_empty_watchlist_indices_error(
                true,
                true,
                true,
                Some(captured.clone()),
                QuoteErrorKind::TwConnectionFailed,
                "TW",
            )
            .is_none()
        );

        // 4. Non-empty indices -> None (even if last_err is Some from an earlier source)
        assert!(
            finalize_empty_watchlist_indices_error(
                true,
                false,
                false,
                Some(captured.clone()),
                QuoteErrorKind::NetworkConnect,
                "US",
            )
            .is_none()
        );

        // 5. include_indices == false -> None
        assert!(
            finalize_empty_watchlist_indices_error(
                false,
                true,
                false,
                Some(captured),
                QuoteErrorKind::TwConnectionFailed,
                "TW",
            )
            .is_none()
        );
    }

    #[test]
    fn test_parse_mis_tw_stock_response_rtcode_and_missing_msg_array() {
        let item = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };

        // 1. rtcode != "0000"
        let mut acc_bad_rt = TwBatchAcc::new(&[&item]);
        let bad_rt = serde_json::json!({ "rtcode": "9999", "msgArray": [] });
        parse_mis_tw_stock_response(&bad_rt, &mut acc_bad_rt);
        assert!(!acc_bad_rt.any_source_responded);
        assert!(acc_bad_rt.result.is_empty());
        assert_eq!(acc_bad_rt.details, vec!["TWSE: rtcode=9999"]);
        assert_eq!(
            acc_bad_rt.last_err.as_ref().map(|e| e.kind),
            Some(QuoteErrorKind::InvalidResponse)
        );

        // 2. 缺少 rtcode
        let mut acc_missing_rt = TwBatchAcc::new(&[&item]);
        let no_rt = serde_json::json!({});
        parse_mis_tw_stock_response(&no_rt, &mut acc_missing_rt);
        assert!(!acc_missing_rt.any_source_responded);
        assert_eq!(acc_missing_rt.details, vec!["TWSE: rtcode=missing"]);

        // 3. rtcode == "0000" 但缺少 msgArray
        let mut acc_no_arr = TwBatchAcc::new(&[&item]);
        let no_arr = serde_json::json!({ "rtcode": "0000" });
        parse_mis_tw_stock_response(&no_arr, &mut acc_no_arr);
        assert!(acc_no_arr.any_source_responded);
        assert!(acc_no_arr.result.is_empty());
        assert_eq!(acc_no_arr.details, vec!["TWSE: missing msgArray"]);
        assert_eq!(
            acc_no_arr.last_err.as_ref().map(|e| e.kind),
            Some(QuoteErrorKind::InvalidResponse)
        );
    }

    #[test]
    fn test_parse_trading_period_valid_partial_and_invalid() {
        let full = serde_json::json!({
            "currentTradingPeriod": {
                "pre": { "start": 100, "end": 200 },
                "regular": { "start": 200, "end": 300 },
                "post": { "start": 300, "end": 400 }
            }
        });
        assert_eq!(
            parse_trading_period(&full),
            Some(TradingPeriod {
                pre_start: 100,
                pre_end: 200,
                reg_start: 200,
                reg_end: 300,
                post_start: 300,
                post_end: 400,
            })
        );

        let reg_only = serde_json::json!({
            "currentTradingPeriod": {
                "regular": { "start": 1000, "end": 2000 }
            }
        });
        assert_eq!(
            parse_trading_period(&reg_only),
            Some(TradingPeriod {
                pre_start: 0,
                pre_end: 0,
                reg_start: 1000,
                reg_end: 2000,
                post_start: 0,
                post_end: 0,
            })
        );

        for invalid in [
            serde_json::json!({}),
            serde_json::json!({ "currentTradingPeriod": null }),
            serde_json::json!({
                "currentTradingPeriod": { "regular": { "start": 0, "end": 200 } }
            }),
            serde_json::json!({
                "currentTradingPeriod": { "regular": { "start": 100, "end": 0 } }
            }),
        ] {
            assert_eq!(parse_trading_period(&invalid), None);
        }
    }

    #[test]
    fn test_is_timeout_error_offline_loopback() {
        use std::net::TcpListener;
        use std::sync::mpsc;

        // 1. 連上本機 loopback 後刻意不回應，觸發 read timeout
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback failed");
        let addr = listener.local_addr().unwrap();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let srv = std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                let _ = done_rx.recv_timeout(Duration::from_secs(2));
            }
        });

        let timeout_agent = ureq::AgentBuilder::new()
            .timeout_read(Duration::from_millis(50))
            .build();
        let err_timeout = timeout_agent
            .get(&format!("http://{addr}/"))
            .call()
            .expect_err("loopback silent server should time out");
        let _ = done_tx.send(());
        let _ = srv.join();

        match err_timeout {
            ureq::Error::Transport(ref t) => {
                assert!(is_timeout_error(t), "expected timeout transport error: {t}");
            }
            other => panic!("expected Transport error, got {other:?}"),
        }
        let qe_timeout = ureq_err_to_quote_error(err_timeout, Some("Yahoo"), None, false);
        assert_eq!(qe_timeout.kind, QuoteErrorKind::NetworkTimeout);

        // 2. 連線到立即中斷連線的 loopback 伺服器，觸發非 timeout 的 Transport 錯誤（避免 Windows 關閉埠 SYN 重試超時）
        let eof_listener = TcpListener::bind("127.0.0.1:0").expect("bind eof port failed");
        let eof_addr = eof_listener.local_addr().unwrap();
        let eof_srv = std::thread::spawn(move || {
            if let Ok((stream, _)) = eof_listener.accept() {
                drop(stream);
            }
        });

        let conn_agent = ureq::AgentBuilder::new()
            .timeout_read(Duration::from_secs(2))
            .build();
        let err_refused = conn_agent
            .get(&format!("http://{eof_addr}/"))
            .call()
            .expect_err("immediately closed server should fail");
        let _ = eof_srv.join();
        match err_refused {
            ureq::Error::Transport(ref t) => {
                assert!(
                    !is_timeout_error(t),
                    "immediate EOF must not be treated as timeout: {t}"
                );
            }
            other => panic!("expected Transport error, got {other:?}"),
        }
        let qe_search = ureq_err_to_quote_error(err_refused, Some("Yahoo"), None, true);
        assert_eq!(qe_search.kind, QuoteErrorKind::SearchConnect);
    }

    #[test]
    fn test_parse_cnyes_session_period_us_regular_and_half_day_clamp() {
        use chrono::{TimeZone, Utc};

        // 1. 美股一般交易日 2026-12-23 09:30 EST (14:30 UTC)：Cnyes 緩衝 6h50m 須裁切為 6.5h
        let normal_start = Utc
            .with_ymd_and_hms(2026, 12, 23, 14, 30, 0)
            .unwrap()
            .timestamp();
        let normal_raw_end = normal_start + 6 * 3600 + 50 * 60;
        let normal_data = serde_json::json!({
            "session": [[normal_start, normal_raw_end]]
        });
        let tp_normal = parse_cnyes_session_period(&normal_data, Market::Us)
            .expect("normal US session should parse");
        assert_eq!(tp_normal.reg_start, normal_start);
        assert_eq!(tp_normal.reg_end, normal_start + 6 * 3600 + 30 * 60);

        // 2. 美股半日市 2026-12-24 09:30 EST (14:30 UTC)：須裁切為 3.5h
        let half_start = Utc
            .with_ymd_and_hms(2026, 12, 24, 14, 30, 0)
            .unwrap()
            .timestamp();
        let half_raw_end = half_start + 6 * 3600 + 50 * 60;
        let half_data = serde_json::json!({
            "session": [[half_start, half_raw_end]]
        });
        let tp_half = parse_cnyes_session_period(&half_data, Market::Us)
            .expect("half-day US session should parse");
        assert_eq!(tp_half.reg_start, half_start);
        assert_eq!(tp_half.reg_end, half_start + 3 * 3600 + 30 * 60);

        // 3. 無效或反轉區間回傳 None
        let invalid_data = serde_json::json!({ "session": [[normal_start, normal_start]] });
        assert_eq!(parse_cnyes_session_period(&invalid_data, Market::Us), None);
        let zero_start = serde_json::json!({ "session": [[0, normal_raw_end]] });
        assert_eq!(parse_cnyes_session_period(&zero_start, Market::Us), None);
    }

    #[test]
    fn test_parse_cnyes_intraday_points_us_volume_not_multiplied() {
        let us_item = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let data = serde_json::json!({
            "t": [1796740260, 1796740200],
            "o": [141.0, 140.0],
            "c": [142.5, 140.8],
            "v": [2500.0, 10.0]
        });
        let (points, open) =
            parse_cnyes_intraday_points(&data, &us_item).expect("US intraday points should parse");
        assert_eq!(points.len(), 2);
        assert_eq!(points[0].ts, 1796740200);
        assert_eq!(points[0].volume, 10);
        assert_eq!(points[1].ts, 1796740260);
        assert_eq!(points[1].volume, 2500);
        assert!(open.is_some_and(|v| (v - 140.0).abs() < 1e-9));
    }

    #[test]
    fn test_reset_shared_agent_rebuilds_cleanly() {
        let _first = build_agent();
        reset_shared_agent();
        let rebuilt = build_agent();
        assert!(
            shared_agent_lock()
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
        );
        drop(rebuilt);
        reset_shared_agent();
        let _rebuilt_again = build_agent();
        assert!(
            shared_agent_lock()
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
        );
    }

    #[test]
    fn test_tcp_mock_disconnect_half_open_and_recovery_after_agent_reset() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

        const MODE_OK: u8 = 0;
        const MODE_DROP: u8 = 1;
        const MODE_BLACKHOLE: u8 = 2;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock tcp listener failed");
        let addr = listener.local_addr().unwrap();
        listener
            .set_nonblocking(true)
            .expect("set_nonblocking failed");

        let mode = Arc::new(AtomicU8::new(MODE_OK));
        let stop = Arc::new(AtomicBool::new(false));
        let accepted_conns = Arc::new(AtomicUsize::new(0));
        let mode_srv = Arc::clone(&mode);
        let stop_srv = Arc::clone(&stop);
        let accepted_srv = Arc::clone(&accepted_conns);

        let srv = std::thread::spawn(move || {
            let mut held_sockets = Vec::new();
            while !stop_srv.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let conn_id = accepted_srv.fetch_add(1, Ordering::AcqRel) + 1;
                        let cur_mode = mode_srv.load(Ordering::Acquire);
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                        let mut req_buf = [0u8; 1024];
                        let _ = stream.read(&mut req_buf);
                        match cur_mode {
                            MODE_OK => {
                                let body = format!("{{\"ok\":true,\"conn\":{conn_id}}}");
                                let resp = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                                let _ = stream.write_all(resp.as_bytes());
                                let _ = stream.flush();
                                // 刻意保留 socket 不回應第二筆請求，模擬休眠後連線池內殘留的 half-open TCP 連線
                                held_sockets.push(stream);
                            }
                            MODE_DROP => {
                                // 立即斷開連線（模擬網路中斷 / Connection Reset / EOF）
                                drop(stream);
                            }
                            MODE_BLACKHOLE => {
                                // 保持靜默不回應，模擬路由器靜默丟包直到 client read timeout
                                held_sockets.push(stream);
                            }
                            _ => drop(stream),
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
            drop(held_sockets);
        });

        let url = format!("http://{addr}/quote");

        // 階段 1：休眠前正常連線（Keep-Alive 進入全域共用連線池）
        reset_shared_agent();
        let resp1 = build_agent()
            .get(&url)
            .call()
            .expect("initial mock request should succeed");
        let json1 = read_json_limited(resp1, 4096).expect("initial json should parse");
        assert_eq!(json1["ok"], serde_json::json!(true));
        assert_eq!(accepted_conns.load(Ordering::Acquire), 1);

        // 階段 2：模擬網路中斷（遠端立即斷線 EOF）-> 正確回報 NetworkConnect 且不卡死
        mode.store(MODE_DROP, Ordering::Release);
        reset_shared_agent();
        let err_drop = build_agent()
            .get(&url)
            .call()
            .expect_err("dropped network request must fail");
        let qe_drop = ureq_err_to_quote_error(err_drop, Some("Mock"), None, false);
        assert_eq!(qe_drop.kind, QuoteErrorKind::NetworkConnect);

        // 階段 3：模擬 Half-Open 靜默黑洞逾時 -> 於讀逾時內乾淨返回 NetworkTimeout
        mode.store(MODE_BLACKHOLE, Ordering::Release);
        let fast_timeout_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(1))
            .timeout_read(Duration::from_millis(250))
            .timeout(Duration::from_secs(1))
            .build();
        let started = std::time::Instant::now();
        let err_blackhole = fast_timeout_agent
            .get(&url)
            .call()
            .expect_err("blackhole socket must time out");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "half-open timeout took too long: {:?}",
            started.elapsed()
        );
        let qe_timeout = ureq_err_to_quote_error(err_blackhole, Some("Mock"), None, false);
        assert_eq!(qe_timeout.kind, QuoteErrorKind::NetworkTimeout);

        // 階段 4：模擬喚醒／網路恢復 + reset_shared_agent() -> 拋棄失效連線池並立即以新 TCP 連線恢復成功
        mode.store(MODE_OK, Ordering::Release);
        reset_shared_agent();
        let resp_recovered = build_agent()
            .get(&url)
            .call()
            .expect("request after agent reset and network recovery should succeed");
        let json_recovered =
            read_json_limited(resp_recovered, 4096).expect("recovered json should parse");
        assert_eq!(json_recovered["ok"], serde_json::json!(true));
        assert!(
            accepted_conns.load(Ordering::Acquire) >= 4,
            "recovery must establish a fresh TCP connection"
        );

        stop.store(true, Ordering::Release);
        let _ = srv.join();
    }
}
