//! 應用程式設定與自選股資料模型
//! 負責管理自選股清單、持股數量/成本、刷新模式、視窗幾何位置與加密讀寫。

use crate::storage;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// 市場分類（台股 / 美股）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Market {
    Tw,
    Us,
}

impl Market {
    pub fn badge(self) -> &'static str {
        match self {
            Market::Tw => "TW",
            Market::Us => "US",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StockItem {
    pub symbol: String,
    pub name: String,
    pub market: Market,
    #[serde(default)]
    pub shares: f64,
    #[serde(default)]
    pub avg_cost: f64,
}

impl StockItem {
    pub fn key(&self) -> String {
        format!("{:?}:{}", self.market, self.symbol.to_uppercase())
    }

    pub fn has_position(&self) -> bool {
        self.shares.is_finite()
            && self.avg_cost.is_finite()
            && self.shares > 0.0
            && self.avg_cost > 0.0
    }

    /// Returns (profit_amount, profit_percent) given current price.
    pub fn pnl(&self, current_price: f64) -> Option<(f64, f64)> {
        if !self.has_position() || !current_price.is_finite() || current_price <= 0.0 {
            return None;
        }
        let cost_basis = self.shares * self.avg_cost;
        let market_value = self.shares * current_price;
        if !cost_basis.is_finite() || cost_basis <= 0.0 || !market_value.is_finite() {
            return None;
        }
        let profit = market_value - cost_basis;
        let pct = (profit / cost_basis) * 100.0;
        if !profit.is_finite() || !pct.is_finite() {
            return None;
        }
        Some((profit, pct))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefreshMode {
    Fast5s,
    Balanced15s,
    Eco30s,
    UltraEco60s,
    Manual,
}

impl RefreshMode {
    pub fn interval_secs(self) -> Option<u64> {
        match self {
            RefreshMode::Fast5s => Some(5),
            RefreshMode::Balanced15s => Some(15),
            RefreshMode::Eco30s => Some(30),
            RefreshMode::UltraEco60s => Some(60),
            RefreshMode::Manual => None,
        }
    }

    pub fn all() -> [RefreshMode; 5] {
        [
            RefreshMode::Fast5s,
            RefreshMode::Balanced15s,
            RefreshMode::Eco30s,
            RefreshMode::UltraEco60s,
            RefreshMode::Manual,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewMode {
    #[serde(alias = "Sidebar")]
    Standard,
    FloatingWidget,
}

impl ViewMode {
    pub fn default_size(self) -> [f32; 2] {
        match self {
            ViewMode::Standard => [480.0, 560.0],
            ViewMode::FloatingWidget => [320.0, 380.0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorScheme {
    TwRedUp,
    UsGreenUp,
    AutoByMarket,
}

impl ColorScheme {
    pub fn is_red_up(self, market: Market) -> bool {
        match self {
            ColorScheme::TwRedUp => true,
            ColorScheme::UsGreenUp => false,
            ColorScheme::AutoByMarket => market == Market::Tw,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarketFilter {
    #[serde(alias = "All")]
    TwOnly,
    UsOnly,
    FxOnly,
}

/// 貨幣對項目（例如 USD/TWD、JPY/TWD、CNY/TWD）
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FxPair {
    pub base: String,
    pub quote: String,
}

impl FxPair {
    /// 僅去除前後空白並轉大寫，不任意截斷字元；後續由 `is_valid()` 嚴格驗證是否為 3 碼英文字母
    pub fn new(base: &str, quote: &str) -> Self {
        Self {
            base: base.trim().to_uppercase(),
            quote: quote.trim().to_uppercase(),
        }
    }

    pub fn key(&self) -> String {
        format!("{}/{}", self.base.to_uppercase(), self.quote.to_uppercase())
    }

    pub fn yahoo_symbol(&self) -> String {
        format!("{}{}=X", self.base.to_uppercase(), self.quote.to_uppercase())
    }

    pub fn is_valid(&self) -> bool {
        self.base.len() == 3
            && self.quote.len() == 3
            && self.base.chars().all(|c| c.is_ascii_alphabetic())
            && self.quote.chars().all(|c| c.is_ascii_alphabetic())
            && !self.base.eq_ignore_ascii_case(&self.quote)
    }
}

pub fn default_fx_watchlist() -> Vec<FxPair> {
    vec![
        FxPair::new("USD", "TWD"),
        FxPair::new("JPY", "TWD"),
        FxPair::new("CNY", "TWD"),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortDisplay {
    Custom,
    ChangeDesc,
    ChangeAsc,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 介面語言設定（支援跟隨作業系統與四種語系；舊設定 Ko/Es 自動向下相容回退至英文）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageSetting {
    Auto,
    ZhTw,
    ZhCn,
    #[serde(alias = "Ko", alias = "Es")]
    En,
    Ja,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub watchlist: Vec<StockItem>,
    pub refresh_mode: RefreshMode,
    pub smart_market_hours: bool,
    pub pause_when_minimized: bool,
    pub include_us_extended: bool,
    pub view_mode: ViewMode,
    pub color_scheme: ColorScheme,
    pub always_on_top: bool,
    pub opacity: f32,
    pub dark_mode: bool,
    pub market_filter: MarketFilter,
    pub sort_display: SortDisplay,
    pub language: LanguageSetting,
    pub window_standard: Option<WindowRect>,
    pub window_sidebar: Option<WindowRect>,
    pub window_floating: Option<WindowRect>,
    pub last_update_check: i64,
    pub loss_alert_pct: f64,
    #[serde(default = "default_fx_watchlist")]
    pub fx_watchlist: Vec<FxPair>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            watchlist: vec![
                StockItem {
                    symbol: "2330".to_string(),
                    name: "台積電".to_string(),
                    market: Market::Tw,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "0050".to_string(),
                    name: "元大台灣50".to_string(),
                    market: Market::Tw,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "2317".to_string(),
                    name: "鴻海".to_string(),
                    market: Market::Tw,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "NVDA".to_string(),
                    name: "NVIDIA".to_string(),
                    market: Market::Us,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "AAPL".to_string(),
                    name: "Apple".to_string(),
                    market: Market::Us,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
                StockItem {
                    symbol: "TSLA".to_string(),
                    name: "Tesla".to_string(),
                    market: Market::Us,
                    shares: 0.0,
                    avg_cost: 0.0,
                },
            ],
            refresh_mode: RefreshMode::Balanced15s,
            smart_market_hours: true,
            pause_when_minimized: true,
            include_us_extended: true,
            view_mode: ViewMode::Standard,
            color_scheme: ColorScheme::TwRedUp,
            always_on_top: false,
            opacity: 0.92,
            dark_mode: true,
            market_filter: MarketFilter::TwOnly,
            sort_display: SortDisplay::Custom,
            language: LanguageSetting::Auto,
            window_standard: None,
            window_sidebar: None,
            window_floating: None,
            last_update_check: 0,
            loss_alert_pct: 7.0,
            fx_watchlist: default_fx_watchlist(),
        }
    }
}

impl AppConfig {
    pub fn window_rect_for(&self, mode: ViewMode) -> Option<WindowRect> {
        match mode {
            ViewMode::Standard => self.window_standard,
            ViewMode::FloatingWidget => self.window_floating,
        }
    }

    pub fn set_window_rect_for(&mut self, mode: ViewMode, rect: WindowRect) {
        match mode {
            ViewMode::Standard => self.window_standard = Some(rect),
            ViewMode::FloatingWidget => self.window_floating = Some(rect),
        }
    }
    pub fn config_path() -> PathBuf {
        // Portable mode: if config.dat or legacy config.json exists next to the executable, use it.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable_dat = dir.join("config.dat");
                let portable_json = dir.join("config.json");
                if portable_dat.exists() || portable_json.exists() {
                    return portable_dat;
                }
            }
        }
        if let Some(proj) = directories::ProjectDirs::from("com", "tgsastudio", "simple_stock") {
            return proj.config_dir().join("config.dat");
        }
        PathBuf::from("config.dat")
    }

    /// 當既有設定檔解密或解析失敗時，先備份原檔（絕不刪除原檔，亦不覆蓋既有備份）
    fn backup_corrupted_file(path: &Path) -> Option<PathBuf> {
        let file_name = path.file_name()?.to_string_lossy();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let first = parent.join(format!("{file_name}.bak"));
        let target = if !first.exists() {
            first
        } else {
            let ts = Local::now().format("%Y%m%d_%H%M%S");
            let dated = parent.join(format!("{file_name}.{ts}.bak"));
            if !dated.exists() {
                dated
            } else {
                let mut chosen = None;
                for n in 1..=100 {
                    let cand = parent.join(format!("{file_name}.{ts}_{n}.bak"));
                    if !cand.exists() {
                        chosen = Some(cand);
                        break;
                    }
                }
                chosen?
            }
        };
        fs::copy(path, &target).ok()?;
        Some(target)
    }

    /// 正規化並過濾無效與重複的貨幣對
    pub fn sanitize_fx_watchlist(&mut self) {
        let mut seen = HashSet::new();
        let mut cleaned = Vec::with_capacity(self.fx_watchlist.len());
        for p in &self.fx_watchlist {
            let norm = FxPair::new(&p.base, &p.quote);
            if norm.is_valid() && seen.insert(norm.key()) {
                cleaned.push(norm);
            }
        }
        self.fx_watchlist = cleaned;
    }

    pub fn load() -> Self {
        let dat_path = Self::config_path();
        if dat_path.exists() {
            if let Ok(bytes) = storage::read_encrypted(&dat_path) {
                if let Ok(mut cfg) = serde_json::from_slice::<AppConfig>(&bytes) {
                    cfg.sanitize_fx_watchlist();
                    return cfg;
                }
            }
            // 解密或解析失敗：先備份原檔，避免後續 save() 直接覆蓋使用者資料
            let _ = Self::backup_corrupted_file(&dat_path);
            return Self::default();
        }

        // Seamless migration from legacy plaintext config.json -> encrypted config.dat
        let legacy_json = dat_path.with_extension("json");
        if legacy_json.exists() {
            if let Ok(text) = fs::read_to_string(&legacy_json) {
                if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                    cfg.sanitize_fx_watchlist();
                    cfg.save();
                    let _ = fs::remove_file(&legacy_json);
                    return cfg;
                }
            }
        }

        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = storage::write_encrypted(&path, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_corrupted_file_preserves_existing_backups() {
        let dir = std::env::temp_dir().join(format!(
            "stock_tw_cfg_bak_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("config.dat");
        fs::write(&src, b"corrupted-v1").unwrap();

        let bak1 = AppConfig::backup_corrupted_file(&src).expect("first backup failed");
        assert!(src.exists(), "original file must not be deleted");
        assert_eq!(bak1.file_name().unwrap().to_str().unwrap(), "config.dat.bak");
        assert_eq!(fs::read(&bak1).unwrap(), b"corrupted-v1");

        // 第二次備份不可覆蓋既有 .bak，須產生帶時間戳的新檔
        fs::write(&src, b"corrupted-v2").unwrap();
        let bak2 = AppConfig::backup_corrupted_file(&src).expect("second backup failed");
        assert_ne!(bak1, bak2);
        assert_eq!(fs::read(&bak1).unwrap(), b"corrupted-v1");
        assert_eq!(fs::read(&bak2).unwrap(), b"corrupted-v2");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fx_pair_validation_and_sanitize() {
        // US1D 不可被靜默截斷成 USD
        assert!(!FxPair::new("US1D", "TWD").is_valid());
        assert!(!FxPair::new("USDT", "TWD").is_valid());
        assert!(!FxPair::new("USD", "USD").is_valid());
        assert!(FxPair::new(" usd ", "twd").is_valid());

        let mut cfg = AppConfig::default();
        cfg.fx_watchlist = vec![
            FxPair { base: " usd ".into(), quote: "twd".into() },
            FxPair { base: "USD".into(), quote: "TWD".into() }, // 重複
            FxPair { base: "US1D".into(), quote: "TWD".into() }, // 無效
            FxPair { base: "JPY".into(), quote: "JPY".into() }, // 同幣別
            FxPair { base: "jpy".into(), quote: "twd".into() },
        ];
        cfg.sanitize_fx_watchlist();
        assert_eq!(cfg.fx_watchlist.len(), 2);
        assert_eq!(cfg.fx_watchlist[0].key(), "USD/TWD");
        assert_eq!(cfg.fx_watchlist[1].key(), "JPY/TWD");
    }

    #[test]
    fn stock_item_pnl_guards_non_finite_values() {
        let ok_item = StockItem { symbol: "2330".into(), name: "TSMC".into(), market: Market::Tw, shares: 1000.0, avg_cost: 900.0 };
        assert!(ok_item.pnl(1000.0).is_some());
        assert_eq!(ok_item.pnl(f64::NAN), None);
        assert_eq!(ok_item.pnl(f64::INFINITY), None);
        assert_eq!(ok_item.pnl(0.0), None);

        let nan_item = StockItem { symbol: "2330".into(), name: "TSMC".into(), market: Market::Tw, shares: f64::NAN, avg_cost: 900.0 };
        assert!(!nan_item.has_position());
        assert_eq!(nan_item.pnl(1000.0), None);

        let ovf_item = StockItem { symbol: "2330".into(), name: "TSMC".into(), market: Market::Tw, shares: 1e308, avg_cost: 1e10 };
        assert_eq!(ovf_item.pnl(1000.0), None);
    }
}
