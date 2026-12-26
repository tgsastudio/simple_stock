//! 應用程式設定與自選股資料模型
//! 負責管理自選股清單、持股數量/成本、刷新模式、視窗幾何位置與加密讀寫。

use crate::i18n::SaveError;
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

    /// 判斷即時報價名稱是否應回寫更新存檔內的股票名稱：
    /// - 台股：補齊空白／代號，或將舊存檔英文名升級為中文原名
    /// - 美股：僅採用英文原名（ASCII），補齊空白／代號或將誤存中文譯名還原為英文名
    pub fn should_sync_quote_name(&self, quote_name: &str) -> bool {
        let q = quote_name.trim();
        if q.is_empty() || q.eq_ignore_ascii_case(&self.symbol) {
            return false;
        }
        let cur = self.name.trim();
        match self.market {
            Market::Tw => {
                if cur.is_empty() || cur.eq_ignore_ascii_case(&self.symbol) {
                    return true;
                }
                cur.is_ascii() && !q.is_ascii()
            }
            Market::Us => {
                if !q.is_ascii() {
                    return false;
                }
                cur.is_empty() || cur.eq_ignore_ascii_case(&self.symbol) || !cur.is_ascii()
            }
        }
    }

    /// 依市場統一規則決定顯示名稱（台股優先中文原名、美股優先英文原名，不隨介面語系混淆）
    pub fn resolve_display_name<'a>(
        &'a self,
        quote_name: Option<&'a str>,
        chart_name: Option<&'a str>,
    ) -> &'a str {
        let valid = |s: &str| {
            let t = s.trim();
            !t.is_empty() && !t.eq_ignore_ascii_case(&self.symbol)
        };
        let candidates = [quote_name, Some(self.name.as_str()), chart_name];

        match self.market {
            Market::Tw => {
                for cand in candidates.into_iter().flatten() {
                    if valid(cand) && !cand.is_ascii() {
                        return cand.trim();
                    }
                }
            }
            Market::Us => {
                for cand in candidates.into_iter().flatten() {
                    if valid(cand) && cand.is_ascii() {
                        return cand.trim();
                    }
                }
            }
        }
        for cand in candidates.into_iter().flatten() {
            if valid(cand) {
                return cand.trim();
            }
        }
        self.name.as_str()
    }

    /// 供所有報價／分時 parser 統一決定顯示名稱（清理控制字元並套用台股中文／美股英文原名規則）
    pub fn resolve_quote_display_name(&self, raw_quote_name: Option<&str>) -> String {
        let cleaned_quote = raw_quote_name
            .map(|s| s.trim_matches(|c: char| c.is_control() || c.is_whitespace()))
            .filter(|s| !s.is_empty());
        let resolved = self.resolve_display_name(cleaned_quote, None).trim();
        if resolved.is_empty() {
            self.symbol.to_uppercase()
        } else {
            resolved.to_string()
        }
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

// 保留 *Only 命名以維持既有設定檔 serde 相容性
#[allow(clippy::enum_variant_names)]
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
        format!(
            "{}{}=X",
            self.base.to_uppercase(),
            self.quote.to_uppercase()
        )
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

fn default_show_market_indices() -> bool {
    true
}

/// 靜態市場大盤指數定義
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarketIndexSpec {
    pub id: &'static str,
    pub market: Market,
    pub cnyes_symbol: Option<&'static str>,
    pub mis_channel: Option<&'static str>,
    pub mis_code: Option<&'static str>,
    pub yahoo_symbol: &'static str,
}

pub const TW_MARKET_INDICES: &[MarketIndexSpec] = &[
    MarketIndexSpec {
        id: "^TWII",
        market: Market::Tw,
        cnyes_symbol: Some("TWS:TSE01:INDEX"),
        mis_channel: Some("tse_t00.tw"),
        mis_code: Some("t00"),
        yahoo_symbol: "^TWII",
    },
    MarketIndexSpec {
        id: "^TWOII",
        market: Market::Tw,
        cnyes_symbol: Some("TWS:OTC01:INDEX"),
        mis_channel: Some("otc_o00.tw"),
        mis_code: Some("o00"),
        yahoo_symbol: "^TWOII",
    },
];

pub const US_MARKET_INDICES: &[MarketIndexSpec] = &[
    MarketIndexSpec {
        id: "^GSPC",
        market: Market::Us,
        cnyes_symbol: Some("GI:INX:INDEX"),
        mis_channel: None,
        mis_code: None,
        yahoo_symbol: "^GSPC",
    },
    MarketIndexSpec {
        id: "^IXIC",
        market: Market::Us,
        cnyes_symbol: Some("GI:IXIC:INDEX"),
        mis_channel: None,
        mis_code: None,
        yahoo_symbol: "^IXIC",
    },
    MarketIndexSpec {
        id: "^DJI",
        market: Market::Us,
        cnyes_symbol: Some("GI:DJI:INDEX"),
        mis_channel: None,
        mis_code: None,
        yahoo_symbol: "^DJI",
    },
    MarketIndexSpec {
        id: "^SOX",
        market: Market::Us,
        cnyes_symbol: Some("GI:SOX:INDEX"),
        mis_channel: None,
        mis_code: None,
        yahoo_symbol: "^SOX",
    },
];

pub fn market_indices(market: Market) -> &'static [MarketIndexSpec] {
    match market {
        Market::Tw => TW_MARKET_INDICES,
        Market::Us => US_MARKET_INDICES,
    }
}

pub fn display_symbol(symbol: &str) -> String {
    let trimmed = symbol.trim();
    trimmed.strip_prefix('^').unwrap_or(trimmed).to_uppercase()
}

pub fn find_market_index(id: &str) -> Option<&'static MarketIndexSpec> {
    let trimmed = id.trim();
    TW_MARKET_INDICES
        .iter()
        .chain(US_MARKET_INDICES.iter())
        .find(|spec| spec.id.eq_ignore_ascii_case(trimmed))
}

impl MarketIndexSpec {
    #[allow(clippy::wrong_self_convention)]
    pub fn to_stock_item(&self, display_name: &str) -> StockItem {
        StockItem {
            symbol: self.id.to_string(),
            name: display_name.to_string(),
            market: self.market,
            shares: 0.0,
            avg_cost: 0.0,
        }
    }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLoadIssue {
    ReadFailed,
    CorruptedBackedUp(String),
    CorruptedUnbacked,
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
    #[serde(default = "default_show_market_indices")]
    pub show_market_indices: bool,
    #[serde(skip)]
    pub(crate) skip_save_on_unbacked: bool,
    #[serde(skip)]
    pub(crate) load_issue: Option<ConfigLoadIssue>,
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
            show_market_indices: true,
            skip_save_on_unbacked: false,
            load_issue: None,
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
        // 固定使用者設定檔位置（不支援 Portable 模式，避免設定檔散落於執行檔旁）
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
        Self::prune_old_backups(path, &target);
        Some(target)
    }

    /// 僅保留最新 `MAX_CORRUPTED_BACKUPS` 份損毀備份（不動 `config.dat` 本身，亦絕不刪除剛建立的備份）
    fn prune_old_backups(path: &Path, keep: &Path) {
        const MAX_CORRUPTED_BACKUPS: usize = 10;
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let prefix = format!("{file_name}.");
        let Ok(entries) = fs::read_dir(parent) else {
            return;
        };
        let mut backups: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if !(name.starts_with(&prefix) && name.ends_with(".bak")) {
                    return None;
                }
                let meta = e.metadata().ok()?;
                let ts = meta.created().or_else(|_| meta.modified()).ok()?;
                Some((ts, e.path()))
            })
            .collect();
        if backups.len() <= MAX_CORRUPTED_BACKUPS {
            return;
        }
        backups.sort();
        let excess = backups.len() - MAX_CORRUPTED_BACKUPS;
        for (_, p) in backups.into_iter().filter(|(_, p)| p != keep).take(excess) {
            let _ = fs::remove_file(p);
        }
    }

    /// 讀取失敗或備份失敗時，一律拒絕覆寫既有設定檔；僅「內容損壞且已成功備份」允許重建。
    fn should_refuse_overwrite(read_failed: bool, backup_succeeded: bool) -> bool {
        read_failed || !backup_succeeded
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

    /// 正規化並清理所有設定欄位（透明度、停損警示百分比、股號與名稱空白、外匯清單）
    pub fn sanitize(&mut self) {
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.25, 1.0)
        } else {
            0.92
        };
        self.loss_alert_pct = if self.loss_alert_pct.is_finite() {
            self.loss_alert_pct.clamp(0.0, 100.0)
        } else {
            0.0
        };
        for item in &mut self.watchlist {
            let trimmed_sym = item.symbol.trim();
            if trimmed_sym.len() != item.symbol.len() {
                item.symbol = trimmed_sym.to_string();
            }
            let trimmed_name = item.name.trim();
            if trimmed_name.len() != item.name.len() {
                item.name = trimmed_name.to_string();
            }
            if !item.shares.is_finite() || item.shares < 0.0 {
                item.shares = 0.0;
            }
            if !item.avg_cost.is_finite() || item.avg_cost < 0.0 {
                item.avg_cost = 0.0;
            }
        }
        for rect_opt in [
            &mut self.window_standard,
            &mut self.window_floating,
            &mut self.window_sidebar,
        ] {
            if let Some(r) = rect_opt
                && (!r.x.is_finite()
                    || !r.y.is_finite()
                    || !r.width.is_finite()
                    || !r.height.is_finite())
            {
                *rect_opt = None;
            }
        }
        self.sanitize_fx_watchlist();
    }

    fn read_file_with_retry(path: &Path) -> Result<Vec<u8>, std::io::Error> {
        for _ in 0..3 {
            match fs::read(path) {
                Ok(bytes) => return Ok(bytes),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Interrupted
                    ) || matches!(e.raw_os_error(), Some(5 | 32 | 33)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                Err(e) => return Err(e),
            }
        }
        fs::read(path)
    }

    fn load_from_path(dat_path: &Path) -> Self {
        let dat_exists = match fs::exists(dat_path) {
            Ok(exists) => exists,
            Err(e) => {
                eprintln!("[Stock TW] Failed to check config {:?}: {e}", dat_path);
                let mut cfg = Self {
                    load_issue: Some(ConfigLoadIssue::ReadFailed),
                    skip_save_on_unbacked: true,
                    ..Self::default()
                };
                cfg.sanitize();
                return cfg;
            }
        };
        if dat_exists {
            // 區分「I/O 讀取失敗」與「內容真的損壞」：讀取失敗即使備份成功也可能只是暫時性鎖檔，
            // 不可讓後續 save() 覆蓋既有的使用者設定檔。
            let mut read_failed = false;
            match Self::read_file_with_retry(dat_path) {
                Ok(raw) => {
                    if let Ok(bytes) = storage::decrypt_bytes(&raw)
                        && let Ok(mut cfg) = serde_json::from_slice::<AppConfig>(&bytes)
                    {
                        cfg.sanitize();
                        return cfg;
                    }
                }
                Err(e) => {
                    read_failed = true;
                    eprintln!("[Stock TW] Failed to read config {:?}: {e}", dat_path);
                }
            }
            // 解密或解析失敗：先備份原檔，避免後續 save() 直接覆蓋使用者資料；
            // 若是 I/O 讀取失敗（例如檔案暫時被鎖定），則跳過備份並標記為 ReadFailed。
            let mut cfg = Self::default();
            let bak_opt = if read_failed {
                None
            } else {
                Self::backup_corrupted_file(dat_path)
            };
            let backup_succeeded = bak_opt.is_some();
            if read_failed {
                cfg.load_issue = Some(ConfigLoadIssue::ReadFailed);
            } else if let Some(bak_path) = bak_opt {
                let name = bak_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("config.dat.bak")
                    .to_string();
                cfg.load_issue = Some(ConfigLoadIssue::CorruptedBackedUp(name));
            } else {
                cfg.load_issue = Some(ConfigLoadIssue::CorruptedUnbacked);
            }
            if Self::should_refuse_overwrite(read_failed, backup_succeeded) {
                if read_failed {
                    eprintln!(
                        "[Stock TW] Config read failed for {:?}; refusing to overwrite existing file to protect user data.",
                        dat_path
                    );
                } else if !backup_succeeded {
                    eprintln!(
                        "[Stock TW] Failed to back up unreadable config {:?}; refusing to overwrite existing file.",
                        dat_path
                    );
                }
                cfg.skip_save_on_unbacked = true;
            }
            cfg.sanitize();
            return cfg;
        }

        // Seamless migration from legacy plaintext config.json -> encrypted config.dat
        let legacy_json = dat_path.with_extension("json");
        if matches!(fs::exists(&legacy_json), Ok(true))
            && let Ok(text) = fs::read_to_string(&legacy_json)
            && let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text)
        {
            cfg.sanitize();
            if cfg.try_save_to_path(dat_path).is_ok() {
                let _ = fs::remove_file(&legacy_json);
            }
            return cfg;
        }

        let mut cfg = Self::default();
        cfg.sanitize();
        cfg
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    fn try_save_to_path(&self, path: &Path) -> Result<(), SaveError> {
        if self.skip_save_on_unbacked {
            return Err(SaveError::RefuseOverwriteUnbacked);
        }
        let mut sanitized = self.clone();
        sanitized.sanitize();
        let bytes = serde_json::to_vec(&sanitized)
            .map_err(|e| SaveError::SerializeFailed(e.to_string()))?;
        storage::write_encrypted(path, &bytes)
    }

    pub fn try_save(&self) -> Result<(), SaveError> {
        let path = Self::config_path();
        self.try_save_to_path(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_corrupted_file_preserves_existing_backups() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_cfg_bak_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("config.dat");
        fs::write(&src, b"corrupted-v1").unwrap();

        let bak1 = AppConfig::backup_corrupted_file(&src).expect("first backup failed");
        assert!(src.exists(), "original file must not be deleted");
        assert_eq!(
            bak1.file_name().unwrap().to_str().unwrap(),
            "config.dat.bak"
        );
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
    fn backup_corrupted_file_prunes_to_cap_and_keeps_original_and_newest() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_cfg_bak_cap_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("config.dat");
        // 無關檔案不可被清理
        fs::write(dir.join("config.dat.tmp"), b"tmp").unwrap();
        fs::write(dir.join("other.bak"), b"other").unwrap();

        let mut last = None;
        for i in 0..15 {
            fs::write(&src, format!("corrupted-{i}")).unwrap();
            last = AppConfig::backup_corrupted_file(&src);
            assert!(last.is_some(), "backup {i} failed");
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let count = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("config.dat.") && n.ends_with(".bak")
            })
            .count();
        assert_eq!(count, 10, "backups must be capped at 10");
        assert!(src.exists(), "original file must not be deleted");
        assert!(last.unwrap().exists(), "newest backup must be kept");
        assert!(dir.join("config.dat.tmp").exists());
        assert!(dir.join("other.bak").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_protection_truth_table() {
        // 讀取失敗（可能只是暫時鎖檔）或備份失敗時，一律拒絕覆寫既有設定檔
        assert!(AppConfig::should_refuse_overwrite(true, true));
        assert!(AppConfig::should_refuse_overwrite(true, false));
        assert!(AppConfig::should_refuse_overwrite(false, false));
        // 僅「內容確實損壞且已成功備份」才允許以預設值重建設定檔
        assert!(!AppConfig::should_refuse_overwrite(false, true));
    }

    #[test]
    fn fx_pair_validation_and_sanitize() {
        // US1D 不可被靜默截斷成 USD
        assert!(!FxPair::new("US1D", "TWD").is_valid());
        assert!(!FxPair::new("USDT", "TWD").is_valid());
        assert!(!FxPair::new("USD", "USD").is_valid());
        assert!(FxPair::new(" usd ", "twd").is_valid());

        let mut cfg = AppConfig {
            fx_watchlist: vec![
                FxPair {
                    base: " usd ".into(),
                    quote: "twd".into(),
                },
                FxPair {
                    base: "USD".into(),
                    quote: "TWD".into(),
                }, // 重複
                FxPair {
                    base: "US1D".into(),
                    quote: "TWD".into(),
                }, // 無效
                FxPair {
                    base: "JPY".into(),
                    quote: "JPY".into(),
                }, // 同幣別
                FxPair {
                    base: "jpy".into(),
                    quote: "twd".into(),
                },
            ],
            ..Default::default()
        };
        cfg.sanitize_fx_watchlist();
        assert_eq!(cfg.fx_watchlist.len(), 2);
        assert_eq!(cfg.fx_watchlist[0].key(), "USD/TWD");
        assert_eq!(cfg.fx_watchlist[1].key(), "JPY/TWD");
    }

    #[test]
    fn stock_item_pnl_guards_non_finite_values() {
        let ok_item = StockItem {
            symbol: "2330".into(),
            name: "TSMC".into(),
            market: Market::Tw,
            shares: 1000.0,
            avg_cost: 900.0,
        };
        assert!(ok_item.pnl(1000.0).is_some());
        assert_eq!(ok_item.pnl(f64::NAN), None);
        assert_eq!(ok_item.pnl(f64::INFINITY), None);
        assert_eq!(ok_item.pnl(0.0), None);

        let nan_item = StockItem {
            symbol: "2330".into(),
            name: "TSMC".into(),
            market: Market::Tw,
            shares: f64::NAN,
            avg_cost: 900.0,
        };
        assert!(!nan_item.has_position());
        assert_eq!(nan_item.pnl(1000.0), None);

        let ovf_item = StockItem {
            symbol: "2330".into(),
            name: "TSMC".into(),
            market: Market::Tw,
            shares: 1e308,
            avg_cost: 1e10,
        };
        assert_eq!(ovf_item.pnl(1000.0), None);
    }

    #[test]
    fn stock_name_sync_and_display_priority_matrix() {
        // 1. 空白或僅有代號的新股：收到有效報價名稱應自動補全
        let new_tw = StockItem {
            symbol: "0050".into(),
            name: "0050".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert!(new_tw.should_sync_quote_name("元大台灣50"));
        assert!(!new_tw.should_sync_quote_name(""));
        assert!(!new_tw.should_sync_quote_name("0050"));

        // 2. 舊存檔殘留純英文名稱的台股：收到中文報價應升級為中文，且顯示時優先中文
        let legacy_tw = StockItem {
            symbol: "00406A".into(),
            name: "CTBC INVESTMENTS CO LTD CTBC TA".into(),
            market: Market::Tw,
            shares: 10000.0,
            avg_cost: 6.85,
        };
        assert!(legacy_tw.should_sync_quote_name("主動中信台灣收益"));
        assert!(!legacy_tw.should_sync_quote_name("CTBC INVESTMENTS"));
        assert_eq!(
            legacy_tw.resolve_display_name(Some("主動中信台灣收益"), Some("CTBC INVESTMENTS")),
            "主動中信台灣收益"
        );

        // 3. 存檔已經是中文、chart 回傳英文、報價尚未取得：仍保留中文名稱
        let zh_tw = StockItem {
            symbol: "00406A".into(),
            name: "主動中信台灣收益".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert!(!zh_tw.should_sync_quote_name("CTBC INVESTMENTS"));
        assert_eq!(
            zh_tw.resolve_display_name(None, Some("CTBC INVESTMENTS")),
            "主動中信台灣收益"
        );

        // 4. 離線且皆無名稱：退回代號本身
        let empty_tw = StockItem {
            symbol: "2454".into(),
            name: "2454".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert_eq!(empty_tw.resolve_display_name(None, None), "2454");

        // 5. 美股統一規則：優先英文原名（ASCII），不讓 Cnyes 中文譯名覆蓋或顯示
        let us_item = StockItem {
            symbol: "NVDA".into(),
            name: "NVDA".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert!(us_item.should_sync_quote_name("NVIDIA Corporation"));
        assert!(!us_item.should_sync_quote_name("輝達"));
        assert_eq!(
            us_item.resolve_display_name(Some("NVIDIA"), Some("NVIDIA Corporation")),
            "NVIDIA"
        );
        assert_eq!(
            us_item.resolve_display_name(Some("輝達"), Some("NVIDIA Corporation")),
            "NVIDIA Corporation"
        );
        let us_legacy_zh = StockItem {
            symbol: "AAPL".into(),
            name: "蘋果".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert!(us_legacy_zh.should_sync_quote_name("Apple Inc."));
        assert_eq!(
            us_legacy_zh.resolve_display_name(Some("蘋果"), Some("Apple Inc.")),
            "Apple Inc."
        );
        let us_saved_en = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA Corp.".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert!(!us_saved_en.should_sync_quote_name("輝達"));
        assert_eq!(
            us_saved_en.resolve_display_name(Some("輝達"), None),
            "NVIDIA Corp."
        );
    }

    #[test]
    fn legacy_config_migration_and_negative_window_coords() {
        let json = r#"{
            "view_mode": "Sidebar",
            "market_filter": "All",
            "language": "Ko",
            "window_standard": { "x": -8, "y": -8, "width": 480, "height": 560 },
            "window_floating": { "x": -1920, "y": 120, "width": 420, "height": 480 }
        }"#;
        let mut cfg: AppConfig = serde_json::from_str(json).expect("legacy config parse failed");
        assert_eq!(cfg.view_mode, ViewMode::Standard);
        assert_eq!(cfg.market_filter, MarketFilter::TwOnly);
        assert_eq!(cfg.language, LanguageSetting::En);
        assert_eq!(
            cfg.window_rect_for(ViewMode::Standard).map(|r| (r.x, r.y)),
            Some((-8.0, -8.0))
        );
        assert_eq!(
            cfg.window_rect_for(ViewMode::FloatingWidget)
                .map(|r| (r.x, r.y)),
            Some((-1920.0, 120.0))
        );

        cfg.set_window_rect_for(
            ViewMode::Standard,
            WindowRect {
                x: -12.0,
                y: 0.0,
                width: 500.0,
                height: 600.0,
            },
        );
        assert_eq!(
            cfg.window_rect_for(ViewMode::Standard).map(|r| r.x),
            Some(-12.0)
        );
    }

    #[test]
    fn stock_item_key_and_position_boundaries() {
        let tw = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        let us = StockItem {
            symbol: "2330".into(),
            name: "2330".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        // 不同市場相同代號不可互擋
        assert_ne!(tw.key(), us.key());

        // 無持股或負數邊界
        assert!(!tw.has_position());
        assert_eq!(tw.pnl(1000.0), None);
        let neg_shares = StockItem {
            shares: -10.0,
            avg_cost: 100.0,
            ..tw.clone()
        };
        assert!(!neg_shares.has_position());
        assert_eq!(neg_shares.pnl(120.0), None);
        let zero_cost = StockItem {
            shares: 10.0,
            avg_cost: 0.0,
            ..tw.clone()
        };
        assert!(!zero_cost.has_position());
        assert_eq!(zero_cost.pnl(120.0), None);

        // 對稱單邊無效持股（shares == 0.0 && avg_cost > 0.0）與負現價
        let zero_shares = StockItem {
            shares: 0.0,
            avg_cost: 100.0,
            ..tw.clone()
        };
        assert!(!zero_shares.has_position());
        assert_eq!(zero_shares.pnl(100.0), None);

        let valid_pos = StockItem {
            shares: 10.0,
            avg_cost: 100.0,
            ..tw.clone()
        };
        assert!(valid_pos.has_position());
        assert_eq!(valid_pos.pnl(-5.0), None);
    }

    #[test]
    fn sanitize_clamps_values_and_trims_watchlist() {
        let mut cfg = AppConfig {
            opacity: f32::NAN,
            loss_alert_pct: f64::INFINITY,
            watchlist: vec![StockItem {
                symbol: "  2330 ".into(),
                name: " 台積電  ".into(),
                market: Market::Tw,
                shares: 0.0,
                avg_cost: 0.0,
            }],
            fx_watchlist: vec![
                FxPair {
                    base: " usd ".into(),
                    quote: "twd".into(),
                },
                FxPair {
                    base: "BAD1".into(),
                    quote: "TWD".into(),
                },
            ],
            ..Default::default()
        };
        cfg.sanitize();
        assert!((cfg.opacity - 0.92).abs() < f32::EPSILON);
        assert_eq!(cfg.loss_alert_pct, 0.0);
        assert_eq!(cfg.watchlist[0].symbol, "2330");
        assert_eq!(cfg.watchlist[0].name, "台積電");
        assert_eq!(cfg.fx_watchlist.len(), 1);

        cfg.opacity = 0.05;
        cfg.loss_alert_pct = 250.0;
        cfg.sanitize();
        assert!((cfg.opacity - 0.25).abs() < f32::EPSILON);
        assert_eq!(cfg.loss_alert_pct, 100.0);

        cfg.opacity = 1.8;
        cfg.loss_alert_pct = -3.0;
        cfg.watchlist = vec![
            StockItem {
                symbol: "2330".into(),
                name: "台積電".into(),
                market: Market::Tw,
                shares: f64::NAN,
                avg_cost: -50.0,
            },
            StockItem {
                symbol: "NVDA".into(),
                name: "NVIDIA".into(),
                market: Market::Us,
                shares: -10.0,
                avg_cost: f64::INFINITY,
            },
        ];
        cfg.window_standard = Some(WindowRect {
            x: f32::NAN,
            y: 10.0,
            width: 480.0,
            height: 560.0,
        });
        cfg.window_floating = Some(WindowRect {
            x: 100.0,
            y: f32::INFINITY,
            width: 320.0,
            height: 380.0,
        });
        cfg.window_sidebar = Some(WindowRect {
            x: 0.0,
            y: 0.0,
            width: f32::NEG_INFINITY,
            height: 500.0,
        });
        cfg.sanitize();
        assert!((cfg.opacity - 1.0).abs() < f32::EPSILON);
        assert_eq!(cfg.loss_alert_pct, 0.0);
        assert_eq!(cfg.watchlist[0].shares, 0.0);
        assert_eq!(cfg.watchlist[0].avg_cost, 0.0);
        assert_eq!(cfg.watchlist[1].shares, 0.0);
        assert_eq!(cfg.watchlist[1].avg_cost, 0.0);
        assert_eq!(cfg.window_standard, None);
        assert_eq!(cfg.window_floating, None);
        assert_eq!(cfg.window_sidebar, None);
    }

    #[test]
    fn load_from_path_migrates_legacy_json_and_protects_corrupted_dat() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_cfg_load_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Legacy config.json migration -> creates config.dat and deletes config.json
        let dat_path = dir.join("config.dat");
        let legacy_path = dir.join("config.json");
        fs::write(
            &legacy_path,
            r#"{"opacity": 0.1, "loss_alert_pct": 150.0, "watchlist":[{"symbol":" 2330 ","name":" 台積電 ","market":"Tw"}]}"#,
        )
        .unwrap();

        let migrated = AppConfig::load_from_path(&dat_path);
        assert!(dat_path.exists());
        assert!(!legacy_path.exists());
        assert!((migrated.opacity - 0.25).abs() < f32::EPSILON);
        assert_eq!(migrated.loss_alert_pct, 100.0);
        assert_eq!(migrated.watchlist[0].symbol, "2330");

        let reloaded = AppConfig::load_from_path(&dat_path);
        assert_eq!(reloaded.watchlist[0].name, "台積電");
        assert_eq!(reloaded.load_issue, None);

        // 2. Corrupted config.dat -> backed up, original untouched if backup skipped
        fs::write(&dat_path, b"not-valid-dpapi").unwrap();
        let recovered = AppConfig::load_from_path(&dat_path);
        assert!(!recovered.skip_save_on_unbacked);
        assert!(matches!(
            recovered.load_issue,
            Some(ConfigLoadIssue::CorruptedBackedUp(ref n)) if n == "config.dat.bak"
        ));
        assert!(dir.join("config.dat.bak").exists());

        // 3. Guard when skip_save_on_unbacked is set: try_save_to_path must refuse even if target path does not exist
        let protected = AppConfig {
            skip_save_on_unbacked: true,
            ..Default::default()
        };
        assert_eq!(
            protected.try_save_to_path(&dat_path),
            Err(SaveError::RefuseOverwriteUnbacked)
        );
        assert_eq!(fs::read(&dat_path).unwrap(), b"not-valid-dpapi");
        let missing_path = dir.join("missing.dat");
        assert_eq!(
            protected.try_save_to_path(&missing_path),
            Err(SaveError::RefuseOverwriteUnbacked)
        );
        assert!(!missing_path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn show_market_indices_defaults_true_and_market_index_lookup() {
        let json = r#"{"dark_mode": false}"#;
        let cfg: AppConfig = serde_json::from_str(json).expect("legacy json parse failed");
        assert!(cfg.show_market_indices);
        assert!(AppConfig::default().show_market_indices);

        let tw_indices = market_indices(Market::Tw);
        assert_eq!(tw_indices.len(), 2);
        assert_eq!(tw_indices[0].id, "^TWII");
        assert_eq!(tw_indices[0].cnyes_symbol, Some("TWS:TSE01:INDEX"));
        assert_eq!(tw_indices[0].mis_channel, Some("tse_t00.tw"));
        assert_eq!(tw_indices[0].mis_code, Some("t00"));
        assert_eq!(tw_indices[1].id, "^TWOII");

        let us_indices = market_indices(Market::Us);
        assert_eq!(us_indices.len(), 4);
        assert_eq!(
            us_indices.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec!["^GSPC", "^IXIC", "^DJI", "^SOX"]
        );

        assert_eq!(find_market_index("^twii").map(|s| s.id), Some("^TWII"));
        assert_eq!(find_market_index("^Twoii").map(|s| s.id), Some("^TWOII"));
        assert_eq!(find_market_index(" ^gspc ").map(|s| s.id), Some("^GSPC"));
        assert_eq!(
            find_market_index("^SOX").map(|s| s.yahoo_symbol),
            Some("^SOX")
        );
        assert_eq!(find_market_index("2330"), None);

        let spec = find_market_index("^TWII").unwrap();
        let item = spec.to_stock_item("加權指數");
        assert_eq!(item.symbol, "^TWII");
        assert_eq!(item.name, "加權指數");
        assert_eq!(item.market, Market::Tw);
        assert_eq!(item.shares, 0.0);
        assert_eq!(item.avg_cost, 0.0);
    }

    #[test]
    fn load_from_path_refuses_overwrite_when_config_is_directory() {
        let dir = std::env::temp_dir().join(format!(
            "stock_tw_cfg_dir_io_fail_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let dat_as_dir = dir.join("config.dat");
        fs::create_dir_all(&dat_as_dir).unwrap();

        let cfg = AppConfig::load_from_path(&dat_as_dir);
        assert_eq!(cfg.load_issue, Some(ConfigLoadIssue::ReadFailed));
        assert!(cfg.skip_save_on_unbacked);
        assert!(
            !dir.join("config.dat.bak").exists(),
            "I/O read failure must not create .bak"
        );
        assert_eq!(
            cfg.try_save_to_path(&dat_as_dir),
            Err(SaveError::RefuseOverwriteUnbacked)
        );
        assert!(dat_as_dir.is_dir());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_quote_display_name_strips_control_chars_and_falls_back_to_symbol() {
        let blank_tw = StockItem {
            symbol: "2330".into(),
            name: "   ".into(),
            market: Market::Tw,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert_eq!(
            blank_tw.resolve_quote_display_name(Some("\x00\t 台積電 \r\n")),
            "台積電"
        );
        assert_eq!(
            blank_tw.resolve_quote_display_name(Some("  \x07\n\t  ")),
            "2330"
        );
        assert_eq!(blank_tw.resolve_quote_display_name(None), "2330");

        let lowercase_us = StockItem {
            symbol: "aapl".into(),
            name: "\t \n".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert_eq!(lowercase_us.resolve_quote_display_name(None), "AAPL");
        assert_eq!(
            lowercase_us.resolve_quote_display_name(Some(" \x1bApple Inc.\x00 ")),
            "Apple Inc."
        );
        // 美股若報價回傳中文譯名且本地無有效英文名，會退回大寫代碼
        assert_eq!(
            lowercase_us.resolve_quote_display_name(Some("蘋果")),
            "蘋果"
        );
        let saved_us = StockItem {
            symbol: "nvda".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 0.0,
            avg_cost: 0.0,
        };
        assert_eq!(saved_us.resolve_quote_display_name(Some("輝達")), "NVIDIA");
    }

    #[test]
    fn load_from_path_first_launch_and_corrupted_legacy_json() {
        let dir = std::env::temp_dir().join(format!(
            "stock_tw_cfg_first_launch_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. 首次啟動：無 config.dat 亦無 config.json -> 回傳預設值且不建立檔案
        let dat_path = dir.join("config.dat");
        let first = AppConfig::load_from_path(&dat_path);
        assert_eq!(first.load_issue, None);
        assert!(!first.skip_save_on_unbacked);
        assert_eq!(first.watchlist.len(), AppConfig::default().watchlist.len());
        assert!(!dat_path.exists());

        // 2. 損壞的舊版 config.json -> 回傳預設值且不得刪除原檔
        let legacy_path = dir.join("config.json");
        fs::write(&legacy_path, b"{not valid json").unwrap();
        let after_bad_legacy = AppConfig::load_from_path(&dat_path);
        assert_eq!(after_bad_legacy.load_issue, None);
        assert!(!after_bad_legacy.skip_save_on_unbacked);
        assert!(!dat_path.exists());
        assert_eq!(fs::read(&legacy_path).unwrap(), b"{not valid json");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enum_helpers_and_display_symbol_cover_all_variants() {
        assert_eq!(Market::Tw.badge(), "TW");
        assert_eq!(Market::Us.badge(), "US");

        assert_eq!(
            RefreshMode::all(),
            [
                RefreshMode::Fast5s,
                RefreshMode::Balanced15s,
                RefreshMode::Eco30s,
                RefreshMode::UltraEco60s,
                RefreshMode::Manual,
            ]
        );
        assert_eq!(RefreshMode::Fast5s.interval_secs(), Some(5));
        assert_eq!(RefreshMode::Balanced15s.interval_secs(), Some(15));
        assert_eq!(RefreshMode::Eco30s.interval_secs(), Some(30));
        assert_eq!(RefreshMode::UltraEco60s.interval_secs(), Some(60));
        assert_eq!(RefreshMode::Manual.interval_secs(), None);

        let std_sz = ViewMode::Standard.default_size();
        assert!((std_sz[0] - 480.0).abs() < f32::EPSILON);
        assert!((std_sz[1] - 560.0).abs() < f32::EPSILON);
        let flt_sz = ViewMode::FloatingWidget.default_size();
        assert!((flt_sz[0] - 320.0).abs() < f32::EPSILON);
        assert!((flt_sz[1] - 380.0).abs() < f32::EPSILON);

        assert!(ColorScheme::TwRedUp.is_red_up(Market::Tw));
        assert!(ColorScheme::TwRedUp.is_red_up(Market::Us));
        assert!(!ColorScheme::UsGreenUp.is_red_up(Market::Tw));
        assert!(!ColorScheme::UsGreenUp.is_red_up(Market::Us));
        assert!(ColorScheme::AutoByMarket.is_red_up(Market::Tw));
        assert!(!ColorScheme::AutoByMarket.is_red_up(Market::Us));

        let fx = FxPair::new(" usd ", " jpy ");
        assert_eq!(fx.yahoo_symbol(), "USDJPY=X");
        assert_eq!(fx.key(), "USD/JPY");

        assert_eq!(display_symbol("^TWII"), "TWII");
        assert_eq!(display_symbol(" ^gspc "), "GSPC");
        assert_eq!(display_symbol("2330"), "2330");
        assert_eq!(display_symbol(" aapl "), "AAPL");
    }

    #[test]
    fn stock_item_pnl_exact_arithmetic() {
        // 正報酬
        let gain_item = StockItem {
            symbol: "2330".into(),
            name: "台積電".into(),
            market: Market::Tw,
            shares: 1000.0,
            avg_cost: 900.0,
        };
        let (profit, pct) = gain_item.pnl(1000.0).expect("positive pnl");
        assert!((profit - 100_000.0).abs() < 1e-9);
        assert!((pct - (100_000.0 / 900_000.0) * 100.0).abs() < 1e-9);

        // 負報酬
        let loss_item = StockItem {
            symbol: "NVDA".into(),
            name: "NVIDIA".into(),
            market: Market::Us,
            shares: 10.0,
            avg_cost: 200.0,
        };
        let (profit, pct) = loss_item.pnl(150.0).expect("negative pnl");
        assert!((profit + 500.0).abs() < 1e-9);
        assert!((pct + 25.0).abs() < 1e-9);

        // 零損益
        let flat_item = StockItem {
            symbol: "0050".into(),
            name: "元大台灣50".into(),
            market: Market::Tw,
            shares: 250.0,
            avg_cost: 123.45,
        };
        let (profit, pct) = flat_item.pnl(123.45).expect("zero pnl");
        assert!(profit.abs() < 1e-9);
        assert!(pct.abs() < 1e-9);
    }
}
