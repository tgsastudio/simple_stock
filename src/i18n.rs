use crate::config::{ColorScheme, LanguageSetting, RefreshMode};

// l10n!: declare one UI string across four languages (ZhTw / ZhCn / En / Ja);
// a missing language fails to compile (see AGENTS.md four-language rule).
macro_rules! l10n {
    ($recv:ident, $zh_tw:expr, $zh_cn:expr, $en:expr, $ja:expr $(,)?) => {
        match $recv {
            Lang::ZhTw => $zh_tw,
            Lang::ZhCn => $zh_cn,
            Lang::En => $en,
            Lang::Ja => $ja,
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhTw,
    ZhCn,
    En,
    Ja,
}

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// 依 Windows LANGID 對應至支援語系（繁中 / 簡中 / 日文 / 英文），其餘預設英文
pub fn lang_from_lcid(lang_id: u16) -> Lang {
    let primary = lang_id & 0x03FF;
    let sub = (lang_id >> 10) & 0x003F;
    match primary {
        0x04 => {
            // 0x02 = zh-CN (0x0804), 0x04 = zh-SG (0x1004)
            if sub == 0x02 || sub == 0x04 {
                Lang::ZhCn
            } else {
                Lang::ZhTw
            }
        }
        0x11 => Lang::Ja,
        _ => Lang::En,
    }
}

/// 偵測作業系統介面語言（繁中 / 簡中 / 日文 / 英文；不符則預設英文）
pub fn detect_os_lang() -> Lang {
    #[cfg(target_os = "windows")]
    {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        lang_from_lcid(lang_id)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Lang::En
    }
}

pub fn resolve_lang(setting: LanguageSetting) -> Lang {
    match setting {
        LanguageSetting::Auto => detect_os_lang(),
        LanguageSetting::ZhTw => Lang::ZhTw,
        LanguageSetting::ZhCn => Lang::ZhCn,
        LanguageSetting::En => Lang::En,
        LanguageSetting::Ja => Lang::Ja,
    }
}

impl Lang {
    pub fn mode_standard(self) -> &'static str {
        l10n!(self, "標準", "标准", "Std", "標準")
    }
    pub fn mode_floating(self) -> &'static str {
        l10n!(self, "浮動", "浮动", "Float", "浮動")
    }

    pub fn btn_top_settings(self) -> &'static str {
        l10n!(self, "設定", "设置", "Set", "設定")
    }
    pub fn btn_top_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "刷",
            Lang::En => "R",
            Lang::Ja => "更",
        }
    }
    pub fn btn_top_pin(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "頂",
            Lang::En => "Pin",
            Lang::Ja => "固",
        }
    }

    pub fn filter_tw(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "台股",
            Lang::En => "TW",
            Lang::Ja => "台湾",
        }
    }
    pub fn filter_us(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "美股",
            Lang::En => "US",
            Lang::Ja => "米国",
        }
    }
    pub fn filter_fx(self) -> &'static str {
        l10n!(self, "匯率", "汇率", "FX", "為替")
    }

    pub fn empty_watchlist(self) -> &'static str {
        l10n!(
            self,
            "尚未設定自選股，請點擊右上角 ＋ 新增",
            "尚未设置自选股，请点击右上角 ＋ 新增",
            "Watchlist is empty. Click ＋ to add stocks.",
            "ウォッチリストが空です。右上の ＋ から追加してください。"
        )
    }

    pub fn prev_close(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "昨收：",
            Lang::En => "Prev Close: ",
            Lang::Ja => "前日終値：",
        }
    }
    pub fn open_price(self) -> &'static str {
        l10n!(self, "開盤：", "开盘：", "Open: ", "始値：")
    }
    pub fn high_low(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "最高/最低：",
            Lang::En => "High/Low: ",
            Lang::Ja => "高値/安値：",
        }
    }
    pub fn volume(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "成交量：",
            Lang::En => "Vol: ",
            Lang::Ja => "出来高：",
        }
    }
    pub fn source_updated(self, src: &str, time: &str) -> String {
        l10n!(
            self,
            format!("來源：{src} ・ 更新：{time}"),
            format!("来源：{src} ・ 更新：{time}"),
            format!("Source: {src} ・ Updated: {time}"),
            format!("提供：{src} ・ 更新：{time}")
        )
    }

    pub fn ctx_delete(self) -> &'static str {
        l10n!(self, "移除自選股", "移除自选股", "Remove", "リストから削除")
    }

    pub fn add_title(self) -> &'static str {
        l10n!(self, "新增自選股", "新增自选股", "Add Stock", "銘柄を追加")
    }
    pub fn add_prompt(self) -> &'static str {
        l10n!(
            self,
            "輸入台股代碼 (如 2330, 0050) 或美股代碼 (如 AAPL, NVDA)：",
            "输入台股代码 (如 2330, 0050) 或美股代码 (如 AAPL, NVDA)：",
            "Enter TW code (e.g. 2330, 0050) or US ticker (e.g. AAPL, NVDA):",
            "台湾株コード (例: 2330) または米国株ティッカー (例: AAPL, NVDA):"
        )
    }
    pub fn btn_search(self) -> &'static str {
        l10n!(self, "線上搜尋", "在线搜索", "Search", "オンライン検索")
    }
    pub fn label_market(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "市場：",
            Lang::En => "Market:",
            Lang::Ja => "市場：",
        }
    }
    pub fn market_tw(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "台股 (TW)",
            Lang::En => "Taiwan (TW)",
            Lang::Ja => "台湾株 (TW)",
        }
    }
    pub fn market_us(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "美股 (US)",
            Lang::En => "US (US)",
            Lang::Ja => "米国株 (US)",
        }
    }
    pub fn btn_add_direct(self) -> &'static str {
        l10n!(
            self,
            "直接加入自選股",
            "直接加入自选股",
            "Add to Watchlist",
            "リストに追加"
        )
    }
    pub fn searching(self) -> &'static str {
        l10n!(self, "搜尋中...", "搜索中...", "Searching...", "検索中...")
    }
    pub fn search_no_results(self) -> &'static str {
        l10n!(
            self,
            "查無符合結果",
            "未找到匹配结果",
            "No results",
            "該当する結果がありません"
        )
    }
    pub fn verifying_symbol(self) -> &'static str {
        l10n!(
            self,
            "正在驗證股票代碼...",
            "正在验证股票代码...",
            "Verifying symbol...",
            "銘柄コードを確認中..."
        )
    }
    pub fn symbol_not_found(self) -> &'static str {
        l10n!(
            self,
            "查無此股票代碼或無法取得報價，請確認代碼或改用線上搜尋",
            "查无此股票代码或无法获取报价，请确认代码或改用在线搜索",
            "Symbol not found or quote unavailable; check code or use Search",
            "銘柄が見つからないか株価を取得できません。コードを確認または検索してください"
        )
    }
    pub fn save_failed_msg(self, err: &str) -> String {
        match self {
            Lang::ZhTw => format!(
                "無法寫入設定檔，本次變更未套用。\n\n請確認磁碟空間或檔案存取權限是否正常。\n錯誤詳情：{err}"
            ),
            Lang::ZhCn => format!(
                "无法写入配置文件，本次变更未应用。\n\n请确认磁盘空间或文件访问权限是否正常。\n错误详情：{err}"
            ),
            Lang::En => format!(
                "Failed to save config file; changes were not applied.\n\nPlease check disk space or file permissions.\nDetails: {err}"
            ),
            Lang::Ja => format!(
                "設定ファイルの書き込みに失敗したため、変更は適用されませんでした。\n\n空き容量やアクセス権限を確認してください。\n詳細: {err}"
            ),
        }
    }
    pub fn invalid_number_msg(self) -> &'static str {
        l10n!(
            self,
            "請輸入有效的數字（僅限數字與小數點，不可為負數）",
            "请输入有效的数字（仅限数字与小数点，不可为负数）",
            "Please enter a valid number (digits and decimal point only, non-negative)",
            "有効な数値を入力してください（数字と小数点のみ・負数不可）"
        )
    }
    pub fn invalid_symbol_format_msg(self) -> &'static str {
        l10n!(
            self,
            "股票代碼格式不正確（請輸入英數代碼，若要以名稱查詢請按「線上搜尋」）",
            "股票代码格式不正确（请输入英数代码，若要以名称查询请按「在线搜索」）",
            "Invalid symbol format (use alphanumeric ticker, or click Search for names)",
            "銘柄コードの形式が正しくありません（英数字コードを入力するか検索をご利用ください）"
        )
    }
    pub fn invalid_percent_msg(self) -> &'static str {
        l10n!(
            self,
            "請輸入 0 到 100 之間的有效百分比",
            "请输入 0 到 100 之间的有效百分比",
            "Please enter a valid percentage between 0 and 100",
            "0 から 100 の間で有効なパーセンテージを入力してください"
        )
    }
    pub fn config_read_failed_msg(self) -> &'static str {
        l10n!(
            self,
            "設定檔目前無法讀取（可能被其他程式鎖定或權限不足）。\n\n為保護您的原有資料，目前已暫以預設清單顯示且禁止覆蓋原檔；請排除佔用或權限問題後重新啟動。",
            "配置文件当前无法读取（可能被其他程序锁定或权限不足）。\n\n为保护您的原有数据，目前已暂以默认列表显示且禁止覆盖原文件；请排除占用或权限问题后重新启动。",
            "The config file could not be read (it may be locked or lack permissions).\n\nTo protect your existing data, default settings are shown and overwriting is disabled. Please resolve the lock/permissions and restart.",
            "設定ファイルを読み込めませんでした（ロック中または権限不足の可能性があります）。\n\n既存データを保護するため、一時的に初期設定で表示し上書きを禁止しています。問題を解消して再起動してください。"
        )
    }
    pub fn config_corrupted_backed_up_msg(self, bak_name: &str) -> String {
        match self {
            Lang::ZhTw => format!(
                "設定檔損壞或無法解密，已自動為您備份原檔至：\n{bak_name}\n\n目前已暫以預設設定啟動。"
            ),
            Lang::ZhCn => format!(
                "配置文件损坏或无法解密，已自动为您备份原文件至：\n{bak_name}\n\n目前已暂以默认设置启动。"
            ),
            Lang::En => format!(
                "The config file was corrupted or could not be decrypted. Your original file was backed up to:\n{bak_name}\n\nStarted with default settings."
            ),
            Lang::Ja => format!(
                "設定ファイルが破損しているか復号できませんでした。元のファイルは以下にバックアップされました：\n{bak_name}\n\n初期設定で起動しました。"
            ),
        }
    }
    pub fn config_corrupted_unbacked_msg(self) -> &'static str {
        l10n!(
            self,
            "設定檔損壞或無法解密，且自動備份失敗。\n\n為保護您的原有資料，目前已暫以預設清單顯示且禁止覆蓋原檔。",
            "配置文件损坏或无法解密，且自动备份失败。\n\n为保护您的原有数据，目前已暂以默认列表显示且禁止覆盖原文件。",
            "The config file was corrupted and automatic backup failed.\n\nTo protect your existing data, default settings are shown and overwriting is disabled.",
            "設定ファイルが破損しており、自動バックアップにも失敗しました。\n\n既存データを保護するため、一時的に初期設定で表示し上書きを禁止しています。"
        )
    }
    pub fn search_results_header(self) -> &'static str {
        l10n!(
            self,
            "線上搜尋結果（單擊帶入、雙擊直接加入）：",
            "在线搜索结果（单击带入、双击直接加入）：",
            "Search results (click to fill, double-click to add):",
            "検索結果（クリックで入力、ダブルクリックで追加）："
        )
    }

    pub fn settings_title(self) -> &'static str {
        l10n!(self, "設定", "设置", "Settings", "設定")
    }
    pub fn sec_refresh(self) -> &'static str {
        l10n!(
            self,
            "刷新頻率與省電",
            "刷新频率与省电",
            "Refresh & Power",
            "更新間隔・省電力"
        )
    }
    pub fn chk_smart_hours(self) -> &'static str {
        l10n!(
            self,
            "開盤時段感知（休市自動停止輪詢）",
            "开盘时段感知（休市自动停止轮询）",
            "Market-hours aware (pause when closed)",
            "取引時間連動（休場時は自動停止）"
        )
    }
    pub fn chk_pause_min(self) -> &'static str {
        l10n!(
            self,
            "視窗最小化時暫停刷新",
            "窗口最小化时暂停刷新",
            "Pause refresh when minimized",
            "最小化時に更新を一時停止"
        )
    }
    pub fn chk_us_ext(self) -> &'static str {
        l10n!(
            self,
            "包含美股盤前/盤後時段",
            "包含美股盘前/盘后时段",
            "Include US pre/post-market hours",
            "米国株の時間外取引を含む"
        )
    }
    pub fn label_language(self) -> &'static str {
        l10n!(self, "介面語言", "界面语言", "Language", "表示言語")
    }
    pub fn label_color_scheme(self) -> &'static str {
        l10n!(self, "漲跌配色", "涨跌配色", "Color Scheme", "騰落カラー")
    }
    pub fn slider_opacity(self) -> &'static str {
        l10n!(
            self,
            "浮動模式透明度",
            "浮动模式透明度",
            "Floating Opacity",
            "浮動モード透明度"
        )
    }
    pub fn label_theme_color(self) -> &'static str {
        l10n!(self, "介面顏色", "界面颜色", "Theme Color", "テーマカラー")
    }
    pub fn theme_dark(self) -> &'static str {
        l10n!(self, "深色", "深色", "Dark", "ダーク")
    }
    pub fn theme_light(self) -> &'static str {
        l10n!(self, "淺色", "浅色", "Light", "ライト")
    }
    pub fn label_loss_alert(self) -> &'static str {
        l10n!(
            self,
            "虧損警示門檻",
            "亏损警示阈值",
            "Loss Alert",
            "損失警告閾値"
        )
    }
    pub fn loss_alert_hint(self) -> &'static str {
        l10n!(
            self,
            "%  (0 = 關閉)",
            "%  (0 = 关闭)",
            "%  (0 = Off)",
            "%  (0 = オフ)"
        )
    }
    pub fn chk_always_on_top(self) -> &'static str {
        l10n!(
            self,
            "視窗置頂 (Always on Top)",
            "窗口置顶 (Always on Top)",
            "Always on Top",
            "常に最前面に表示"
        )
    }
    pub fn chk_autostart(self) -> &'static str {
        l10n!(
            self,
            "隨 Windows 開機自動啟動",
            "随 Windows 开机自动启动",
            "Launch automatically on Windows startup",
            "Windows 起動時に自動起動する"
        )
    }
    pub fn autostart_failed(self) -> &'static str {
        l10n!(
            self,
            "無法更新 Windows 開機自動啟動設定（登錄檔寫入失敗，可能受系統原則限制）。",
            "无法更新 Windows 开机自动启动设置（注册表写入失败，可能受系统策略限制）。",
            "Failed to update the Windows startup setting (registry write failed; it may be restricted by system policy).",
            "Windows 起動時の自動起動設定を更新できませんでした（レジストリ書き込み失敗。ポリシーで制限されている可能性があります）。"
        )
    }
    pub fn autostart_unsupported(self) -> &'static str {
        l10n!(
            self,
            "隨 Windows 開機自動啟動（Microsoft Store 版請至 Windows 設定 > 應用程式 > 啟動 開啟）",
            "随 Windows 开机自动启动（Microsoft Store 版请在 Windows 设置 > 应用 > 启动 中开启）",
            "Launch on Windows startup (Store version: use Windows Settings > Apps > Startup)",
            "Windows 起動時に自動起動（Store 版は 設定 > アプリ > スタートアップ で変更）"
        )
    }
    pub fn tab_general(self) -> &'static str {
        l10n!(self, "一般", "常规", "General", "一般")
    }
    pub fn tab_appearance(self) -> &'static str {
        l10n!(self, "外觀", "外观", "Appearance", "外観")
    }
    pub fn tab_refresh(self) -> &'static str {
        l10n!(self, "刷新", "刷新", "Refresh", "更新")
    }
    pub fn tab_about(self) -> &'static str {
        l10n!(self, "關於", "关于", "About", "情報")
    }
    pub fn config_file_label(self) -> &'static str {
        l10n!(self, "設定檔：", "配置文件：", "Config: ", "設定ファイル：")
    }

    pub fn status_init(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "初始化中...",
            Lang::En => "Initializing...",
            Lang::Ja => "初期化中...",
        }
    }
    pub fn status_updating(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "更新中...",
            Lang::En => "Updating...",
            Lang::Ja => "更新中...",
        }
    }
    pub fn status_updated(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "已更新",
            Lang::En => "Updated",
            Lang::Ja => "更新済み",
        }
    }
    pub fn status_idle_closed(self) -> &'static str {
        l10n!(
            self,
            "休市待機中 (省電暫停)",
            "休市待机中 (省电暂停)",
            "Market closed (eco standby)",
            "休場中（省電力待機）"
        )
    }
    pub fn status_config_readonly(self) -> &'static str {
        l10n!(
            self,
            "設定檔讀取失敗，本次變更不會儲存",
            "设置文件读取失败，本次变更不会保存",
            "Config load failed; changes will not be saved this session",
            "設定ファイルの読み込みに失敗しました。今回の変更は保存されません"
        )
    }

    pub fn refresh_label(self, mode: RefreshMode) -> &'static str {
        match (self, mode) {
            (Lang::ZhTw, RefreshMode::Fast5s) => "5 秒 (極速)",
            (Lang::ZhTw, RefreshMode::Balanced15s) => "15 秒 (均衡)",
            (Lang::ZhTw, RefreshMode::Eco30s) => "30 秒 (省電)",
            (Lang::ZhTw, RefreshMode::UltraEco60s) => "60 秒 (超省電)",
            (Lang::ZhTw, RefreshMode::Manual) => "手動刷新",
            (Lang::ZhCn, RefreshMode::Fast5s) => "5 秒 (极速)",
            (Lang::ZhCn, RefreshMode::Balanced15s) => "15 秒 (均衡)",
            (Lang::ZhCn, RefreshMode::Eco30s) => "30 秒 (省电)",
            (Lang::ZhCn, RefreshMode::UltraEco60s) => "60 秒 (超省电)",
            (Lang::ZhCn, RefreshMode::Manual) => "手动刷新",
            (Lang::Ja, RefreshMode::Fast5s) => "5秒 (高速)",
            (Lang::Ja, RefreshMode::Balanced15s) => "15秒 (標準)",
            (Lang::Ja, RefreshMode::Eco30s) => "30秒 (省電力)",
            (Lang::Ja, RefreshMode::UltraEco60s) => "60秒 (超省電力)",
            (Lang::Ja, RefreshMode::Manual) => "手動更新",
            (Lang::En, RefreshMode::Fast5s) => "5s (Fast)",
            (Lang::En, RefreshMode::Balanced15s) => "15s (Balanced)",
            (Lang::En, RefreshMode::Eco30s) => "30s (Eco)",
            (Lang::En, RefreshMode::UltraEco60s) => "60s (Ultra Eco)",
            (Lang::En, RefreshMode::Manual) => "Manual",
        }
    }

    pub fn color_scheme_label(self, cs: ColorScheme) -> &'static str {
        match (self, cs) {
            (Lang::ZhTw, ColorScheme::TwRedUp) => "紅漲綠跌 (台股習慣)",
            (Lang::ZhTw, ColorScheme::UsGreenUp) => "綠漲紅跌 (美股習慣)",
            (Lang::ZhTw, ColorScheme::AutoByMarket) => "依市場自動配色",
            (Lang::ZhCn, ColorScheme::TwRedUp) => "红涨绿跌 (中台习惯)",
            (Lang::ZhCn, ColorScheme::UsGreenUp) => "绿涨红跌 (美股习惯)",
            (Lang::ZhCn, ColorScheme::AutoByMarket) => "按市场自动配色",
            (Lang::Ja, ColorScheme::TwRedUp) => "赤上げ・緑下げ",
            (Lang::Ja, ColorScheme::UsGreenUp) => "緑上げ・赤下げ",
            (Lang::Ja, ColorScheme::AutoByMarket) => "市場別で自動切替",
            (Lang::En, ColorScheme::TwRedUp) => "Red Up / Green Down (TW)",
            (Lang::En, ColorScheme::UsGreenUp) => "Green Up / Red Down (US)",
            (Lang::En, ColorScheme::AutoByMarket) => "Auto by Market",
        }
    }

    pub fn lang_setting_label(self, ls: LanguageSetting) -> &'static str {
        match ls {
            LanguageSetting::Auto => l10n!(
                self,
                "跟隨作業系統 (Auto)",
                "跟随操作系统 (Auto)",
                "Follow System (Auto)",
                "システム言語 (Auto)"
            ),
            LanguageSetting::ZhTw => "繁體中文",
            LanguageSetting::ZhCn => "简体中文",
            LanguageSetting::En => "English",
            LanguageSetting::Ja => "日本語",
        }
    }

    // 持股與收益相關標籤
    pub fn ctx_edit_position(self) -> &'static str {
        l10n!(
            self,
            "編輯持股 (持有量/成本)",
            "编辑持股 (持有量/成本)",
            "Edit Position (Qty/Cost)",
            "保有数を編集 (数量/取得単価)"
        )
    }
    pub fn btn_edit_pos_short(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持股",
            Lang::En => "Pos",
            Lang::Ja => "保有",
        }
    }
    pub fn edit_pos_title(self) -> &'static str {
        l10n!(
            self,
            "編輯持股",
            "编辑持股",
            "Edit Position",
            "保有情報を編集"
        )
    }
    pub fn label_shares(self) -> &'static str {
        l10n!(self, "持有數量：", "持有数量：", "Shares:", "保有数量：")
    }
    pub fn label_avg_cost(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持有成本：",
            Lang::En => "Avg Cost:",
            Lang::Ja => "取得単価：",
        }
    }
    pub fn label_cost_basis(self) -> &'static str {
        l10n!(self, "總成本：", "总成本：", "Cost Basis: ", "取得総額：")
    }
    pub fn label_market_value(self) -> &'static str {
        l10n!(self, "總市值：", "总市值：", "Market Value: ", "評価額：")
    }
    pub fn label_pnl(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "收益",
            Lang::En => "P&L",
            Lang::Ja => "損益",
        }
    }
    pub fn label_holding_short(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持股",
            Lang::En => "Qty",
            Lang::Ja => "保有",
        }
    }
    pub fn label_total_pnl(self) -> &'static str {
        l10n!(self, "總收益", "总收益", "Total P&L", "合計損益")
    }
    pub fn btn_save(self) -> &'static str {
        l10n!(self, "儲存", "保存", "Save", "保存")
    }
    pub fn btn_cancel(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "取消",
            Lang::En => "Cancel",
            Lang::Ja => "キャンセル",
        }
    }
    pub fn btn_close(self) -> &'static str {
        l10n!(self, "關閉", "关闭", "Close", "閉じる")
    }
    pub fn btn_clear_pos(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "清除持股",
            Lang::En => "Clear",
            Lang::Ja => "クリア",
        }
    }
    pub fn dpapi_encrypted_note(self) -> &'static str {
        l10n!(
            self,
            "🔒 資料已透過 Windows DPAPI 加密儲存，防止其他程式讀取",
            "🔒 数据已通过 Windows DPAPI 加密保存，防止其他程序读取",
            "🔒 Data encrypted via Windows DPAPI to prevent unauthorized access",
            "🔒 データは Windows DPAPI で暗号化保存され、他アプリから保護されます"
        )
    }
    pub fn about_author_title(self) -> &'static str {
        l10n!(self, "作者的話", "作者的话", "Author's Note", "開発者より")
    }
    pub fn about_author_body(self) -> &'static str {
        l10n!(
            self,
            "本人是資深工程師也是股市小蝦米，沒有頻繁交易需求但會不時想要看盤，覺得一般券商網站要登入很麻煩，財金網站又充滿了推銷廣告，故開發了這個軟體，也完全開源給大家使用。除了持續完善功能，也花了很多精力針對 RAM、CPU、Network 的使用優化。",
            "本人是资深工程师也是股市小散户，没有频繁交易需求但会不时想要看盘，觉得一般券商网站要登录很麻烦，财金网站又充满了推销广告，故开发了这个软件，也完全开源给大家使用。除了持续完善功能，也花了很多精力针对 RAM、CPU、Network 的使用优化。",
            "I'm a senior software engineer and a casual retail investor. I don't trade frequently, I just like checking the market from time to time. Logging into brokerage sites felt tedious and finance portals are packed with ads, so I built this app and made it completely open source. Beyond adding features, I've put significant effort into optimizing RAM, CPU, and network usage.",
            "本職はシニアエンジニア兼、ささやかな個人投資家です。頻繁な売買はしないものの時折相場を確認したく、証券会社のサイトはログインが面倒で金融サイトは広告だらけだったため本ソフトを開発し、完全オープンソースで公開しました。機能改善に加え、RAM・CPU・ネットワーク負荷の最適化にも注力しています。"
        )
    }
    pub fn about_faq_title(self) -> &'static str {
        l10n!(
            self,
            "常見問題（可捲動）",
            "常见问题（可滚动）",
            "FAQ (Scrollable)",
            "よくある質問（スクロール可）"
        )
    }
    pub fn about_faq_body(self) -> &'static str {
        l10n!(
            self,
            "Q: 為何數字不能「即時更新」，而是「定時更新」？\r\nA: 各位看到數字閃爍的即時更新機制，背後代表著「電腦資源的消耗」，而我們一般人看盤其實定時刷新就很足夠了。本軟體主打的就是輕量無負擔，筆電在外也省電。\r\n\r\nQ: GitHub 版與 Microsoft Store 版本有何差異？\r\nA: 通常 GitHub 可以獲得更快的軟體新功能與除錯更新；而 Microsoft Store 會是穩定版本更新。您可以依照您的需求，透過不同管道來安裝。\r\n\r\nQ: 軟體真的沒有收集個人資訊嗎？\r\nA: 自選股與持股都是您自行輸入與設定，沒有要求登入帳號，故您實際證券帳戶沒有洩漏或被駭的可能。軟體也「不上傳任何用戶端資料」。\r\n\r\nQ: 儲存的資料安全嗎？\r\nA: 本軟體的相關資料都是存在您本機（沒有上傳雲端），採用 DPAPI 加密技術綁定您的電腦，即便其他人取得了您的設定檔，也無法解密讀取（但如果您的電腦被駭客控制就另當別論了）。\r\n\r\nQ: 這個軟體可靠嗎？會收費嗎？\r\nA: 本軟體完全開源，可透過 GitHub 看到公開原始碼，同時我花了不少時間在效能與可靠性優化，開源無營利，大家可以放心使用。",
            "Q: 为何数字不能「即时更新」，而是「定时更新」？\r\nA: 各位看到数字闪烁的即时更新机制，背后代表着「电脑资源的消耗」，而我们一般人看盘其实定时刷新就很足够了。本软件主打的就是轻量无负担，笔记本在外也省电。\r\n\r\nQ: GitHub 版与 Microsoft Store 版本有何差异？\r\nA: 通常 GitHub 可以获得更快的软件新功能与除错更新；而 Microsoft Store 会是稳定版本更新。您可以依照您的需求，通过不同渠道来安装。\r\n\r\nQ: 软件真的没有收集个人信息吗？\r\nA: 自选股与持股都是您自行输入与设置，没有要求登录账号，故您实际证券账户没有泄漏或被黑的可能。软件也「不上传任何客户端数据」。\r\n\r\nQ: 保存的数据安全吗？\r\nA: 本软件的相关数据都是存在您本地（没有上传云端），采用 DPAPI 加密技术绑定您的电脑，即便其他人取得了您的配置文件，也无法解密读取（但如果您的电脑被黑客控制就另当别论了）。\r\n\r\nQ: 这个软件可靠吗？会收费吗？\r\nA: 本软件完全开源，可通过 GitHub 看到公开源代码，同时我花了不少时间在性能与可靠性优化，开源无营利，大家可以放心使用。",
            "Q: Why does it use scheduled updates instead of real-time ticking?\r\nA: Flashing real-time numbers consume extra CPU and battery in the background. For casual market checking, periodic refresh is plenty. This app focuses on being ultra-lightweight and battery-friendly on laptops.\r\n\r\nQ: What is the difference between the GitHub and Microsoft Store versions?\r\nA: The GitHub release receives new features and bug fixes faster, while the Microsoft Store version focuses on stable release updates. You can choose whichever channel best fits your needs.\r\n\r\nQ: Does the app really collect zero personal data?\r\nA: Your watchlist and holdings are entered and configured solely by you without any account login, so your real brokerage credentials are never at risk. The app never uploads any client data.\r\n\r\nQ: Is my saved data secure?\r\nA: All data is stored locally (never in the cloud) and encrypted with Windows DPAPI bound to your machine. Even if someone obtains your config file, it cannot be decrypted elsewhere (unless your PC itself is compromised).\r\n\r\nQ: Is this software trustworthy and free?\r\nA: It is completely open source on GitHub so anyone can inspect the code. A lot of care went into performance and reliability, with zero monetization—feel free to use it with confidence.",
            "Q: なぜリアルタイム更新ではなく定時更新なのですか？\r\nA: 数値が点滅し続けるリアルタイム更新は裏で CPU と電力を消費します。普段の相場確認には定時更新で十分であり、本ソフトは軽量さとノート PC での省電力性を重視しています。\r\n\r\nQ: GitHub 版と Microsoft Store 版の違いは何ですか？\r\nA: 通常、GitHub 版では新機能や不具合修正をより早く受け取ることができ、Microsoft Store 版では安定版のアップデートが配信されます。ご希望に合わせてお好きな配布元からインストールできます。\r\n\r\nQ: 本当に個人情報を収集していませんか？\r\nA: ウォッチリストや保有情報はすべてご自身で入力・設定し、証券口座のログインも不要なため情報漏洩の心配はありません。クライアントデータの外部送信も一切行いません。\r\n\r\nQ: 保存されたデータは安全ですか？\r\nA: 関連データはすべてローカルに保存され（クラウド送信なし）、PC に紐づく Windows DPAPI で暗号化されます。他人が設定ファイルを入手しても復号できません（PC 自体が乗っ取られた場合を除く）。\r\n\r\nQ: 信頼性や料金はどうなっていますか？\r\nA: GitHub でソースコードを完全公開しており、性能と信頼性の最適化にも力を入れています。非営利のオープンソースですので安心してお使いください。"
        )
    }
    pub fn btn_check_update(self) -> &'static str {
        l10n!(self, "檢查更新", "检查更新", "Check Updates", "更新を確認")
    }
    pub fn btn_go_website(self) -> &'static str {
        l10n!(self, "前往網站", "前往网站", "Website", "サイトへ")
    }
    pub fn btn_report_issue(self) -> &'static str {
        l10n!(self, "問題回報", "问题反馈", "Report Issue", "不具合報告")
    }
    pub fn store_update_note(self) -> &'static str {
        l10n!(
            self,
            "更新由 Microsoft Store 自動管理，可點擊按鈕前往確認",
            "更新由 Microsoft Store 自动管理，可点击按钮前往确认",
            "Updates are managed by Microsoft Store; click to check",
            "更新は Microsoft Store で自動管理されます（クリックで確認）"
        )
    }
    pub fn update_checking(self) -> &'static str {
        l10n!(
            self,
            "正在檢查 GitHub 最新版本...",
            "正在检查 GitHub 最新版本...",
            "Checking GitHub releases...",
            "GitHub の最新版を確認中..."
        )
    }
    pub fn update_up_to_date(self, ver: &str) -> String {
        l10n!(
            self,
            format!("目前已是最新版本 (v{ver})"),
            format!("当前已是最新版本 (v{ver})"),
            format!("Up to date (v{ver})"),
            format!("最新バージョンです (v{ver})")
        )
    }
    pub fn update_available(self, ver: &str) -> String {
        l10n!(
            self,
            format!("發現新版本 v{ver}！"),
            format!("发现新版本 v{ver}！"),
            format!("New version v{ver} available!"),
            format!("新しいバージョン v{ver} があります！")
        )
    }
    pub fn btn_download_update(self) -> &'static str {
        l10n!(self, "前往下載", "前往下载", "Download", "ダウンロード")
    }
    pub fn update_failed(self, err: &str) -> String {
        l10n!(
            self,
            format!("檢查更新失敗：{err}"),
            format!("检查更新失败：{err}"),
            format!("Update check failed: {err}"),
            format!("更新確認に失敗：{err}")
        )
    }
    pub fn update_prompt_title(self) -> &'static str {
        l10n!(
            self,
            "發現新版本",
            "发现新版本",
            "Update Available",
            "アップデートのお知らせ"
        )
    }
    pub fn update_prompt_body(self, current: &str, latest: &str) -> String {
        match self {
            Lang::ZhTw => format!(
                "偵測到新版本 v{latest}（目前版本 v{current}）。\r\n是否要前往下載最新安裝檔？"
            ),
            Lang::ZhCn => format!(
                "检测到新版本 v{latest}（当前版本 v{current}）。\r\n是否要前往下载最新安装包？"
            ),
            Lang::En => format!(
                "A new version v{latest} is available (current: v{current}).\r\nWould you like to download it now?"
            ),
            Lang::Ja => format!(
                "新しいバージョン v{latest} が利用可能です（現在: v{current}）。\r\nダウンロードページを開きますか？"
            ),
        }
    }

    pub fn detail_window_title(self, sym: &str, name: &str) -> String {
        l10n!(
            self,
            format!("{sym} {name} — 個股詳情與當日走勢"),
            format!("{sym} {name} — 个股详情与当日走势"),
            format!("{sym} {name} — Stock Detail & Intraday"),
            format!("{sym} {name} — 銘柄詳細・日中足")
        )
    }

    pub fn detail_window_title_closed(self, sym: &str, name: &str) -> String {
        l10n!(
            self,
            format!("{sym} {name} — 個股詳情與最近交易日走勢"),
            format!("{sym} {name} — 个股详情与最近交易日走势"),
            format!("{sym} {name} — Stock Detail & Last Session"),
            format!("{sym} {name} — 銘柄詳細・直近取引日")
        )
    }

    pub fn market_open_badge(self) -> &'static str {
        l10n!(self, "開市中", "开市中", "Market Open", "取引中")
    }

    pub fn market_closed_badge(self) -> &'static str {
        l10n!(self, "休市中", "休市中", "Closed", "休場")
    }

    pub fn market_extended_badge(self) -> &'static str {
        l10n!(self, "盤前/盤後", "盘前/盘后", "Pre/Post", "時間外")
    }

    pub fn btn_web_link(self) -> &'static str {
        l10n!(self, "網頁 ↗", "网页 ↗", "Web ↗", "Web ↗")
    }

    pub fn btn_refresh_icon(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "刷",
            Lang::En => "↻",
            Lang::Ja => "更",
        }
    }

    pub fn chart_loading(self) -> &'static str {
        l10n!(
            self,
            "正在載入當日走勢...",
            "正在加载当日走势...",
            "Loading intraday chart...",
            "日中チャート読込中..."
        )
    }

    pub fn chart_no_data(self) -> &'static str {
        l10n!(
            self,
            "暫無當日分時資料",
            "暂无当日分时数据",
            "No intraday data available",
            "日中データがありません"
        )
    }

    pub fn chart_prev_close(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "昨收",
            Lang::En => "Prev",
            Lang::Ja => "前日",
        }
    }

    pub fn chart_volume(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "成交量",
            Lang::En => "Vol",
            Lang::Ja => "出来高",
        }
    }

    pub fn chart_regular_open(self) -> &'static str {
        l10n!(self, "正規開盤", "常规开盘", "Reg Open", "通常開始")
    }

    pub fn chart_regular_close(self) -> &'static str {
        l10n!(self, "正規收盤", "常规收盘", "Reg Close", "通常終了")
    }

    pub fn crosshair_price(self) -> &'static str {
        l10n!(self, "現價", "现价", "Price", "現在値")
    }

    pub fn crosshair_change(self) -> &'static str {
        l10n!(self, "漲跌", "涨跌", "Chg", "前日比")
    }

    pub fn crosshair_vol(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "量",
            Lang::En => "Vol",
            Lang::Ja => "出来高",
        }
    }

    pub fn detail_market_card(self) -> &'static str {
        l10n!(self, "當日行情", "当日行情", "Day Summary", "本日相場")
    }

    pub fn detail_market_card_closed(self) -> &'static str {
        l10n!(
            self,
            "收盤行情",
            "收盘行情",
            "Closing Summary",
            "終値サマリー"
        )
    }

    pub fn detail_trading_day_tag(self, date_mm_dd: &str) -> String {
        match self {
            Lang::En => format!("({date_mm_dd})"),
            Lang::ZhTw | Lang::ZhCn | Lang::Ja => format!("（{date_mm_dd}）"),
        }
    }

    pub fn detail_position_card(self) -> &'static str {
        l10n!(
            self,
            "持股與損益",
            "持股与损益",
            "Position & P&L",
            "保有・損益"
        )
    }

    pub fn lbl_open_price(self) -> &'static str {
        l10n!(self, "開盤價", "开盘价", "Open", "始値")
    }

    pub fn lbl_prev_close_price(self) -> &'static str {
        l10n!(self, "昨收價", "昨收价", "Prev Close", "前日終値")
    }

    pub fn lbl_high_price(self) -> &'static str {
        l10n!(self, "最高價", "最高价", "High", "高値")
    }

    pub fn lbl_low_price(self) -> &'static str {
        l10n!(self, "最低價", "最低价", "Low", "安値")
    }

    pub fn lbl_amplitude(self) -> &'static str {
        l10n!(self, "當日振幅", "当日振幅", "Range", "値幅率")
    }

    pub fn lbl_shares(self) -> &'static str {
        l10n!(self, "持有股數", "持有股数", "Shares", "保有株数")
    }

    pub fn lbl_avg_cost(self) -> &'static str {
        l10n!(self, "平均成本", "平均成本", "Avg Cost", "取得単価")
    }

    pub fn lbl_total_cost(self) -> &'static str {
        l10n!(self, "總投入成本", "总投入成本", "Cost Basis", "取得総額")
    }

    pub fn lbl_market_value(self) -> &'static str {
        l10n!(self, "目前市值", "目前市值", "Market Value", "評価額")
    }

    pub fn lbl_unrealized_pnl(self) -> &'static str {
        l10n!(
            self,
            "未實現損益",
            "未实现损益",
            "Unrealized P&L",
            "評価損益"
        )
    }

    pub fn lbl_return_pct(self) -> &'static str {
        l10n!(self, "報酬率", "报酬率", "Return %", "損益率")
    }

    pub fn btn_edit_position(self) -> &'static str {
        l10n!(self, "編輯持股", "编辑持股", "Edit Pos", "保有編集")
    }

    pub fn no_position_hint(self) -> &'static str {
        l10n!(
            self,
            "尚未設定持股成本（點擊右上角「編輯持股」設定）",
            "尚未设置持股成本（点击右上角「编辑持股」设置）",
            "No position set (click \"Edit Pos\" to configure)",
            "保有情報が未設定です（「保有編集」から設定）"
        )
    }

    pub fn detail_footer_source(self, source: &str, updated: &str) -> String {
        l10n!(
            self,
            format!("資料來源：{source}（當日分時）  •  最後更新 {updated}"),
            format!("数据来源：{source}（当日分时）  •  最后更新 {updated}"),
            format!("Source: {source} (Intraday)  •  Updated {updated}"),
            format!("データ元: {source}（日中足）  •  更新 {updated}")
        )
    }

    pub fn esc_to_close(self) -> &'static str {
        l10n!(
            self,
            "Esc 關閉視窗",
            "Esc 关闭窗口",
            "Esc to close",
            "Esc で閉じる"
        )
    }

    // ------------------------------------------------------------------------
    // 貨幣匯率（FX）相關多語系
    // ------------------------------------------------------------------------
    pub fn empty_fx_watchlist(self) -> &'static str {
        l10n!(
            self,
            "尚未設定匯率清單，請點擊右上角 ＋ 新增",
            "尚未设置汇率列表，请点击右上角 ＋ 新增",
            "No currency pairs. Click ＋ to add.",
            "通貨ペアがありません。右上の ＋ から追加してください。"
        )
    }

    pub fn fx_converter_title(self) -> &'static str {
        l10n!(
            self,
            "快速換匯計算機",
            "快速换汇计算器",
            "Quick FX Converter",
            "かんたん為替計算"
        )
    }

    pub fn fx_add_title(self) -> &'static str {
        l10n!(
            self,
            "新增貨幣對",
            "新增货币对",
            "Add Currency Pair",
            "通貨ペアを追加"
        )
    }

    pub fn fx_base_label(self) -> &'static str {
        l10n!(self, "基準", "基准", "From", "元通貨")
    }

    pub fn fx_quote_label(self) -> &'static str {
        l10n!(self, "目標", "目标", "To", "先通貨")
    }

    pub fn fx_swap_btn(self) -> &'static str {
        l10n!(self, "⇄ 互換", "⇄ 互换", "⇄ Swap", "⇄ 入替")
    }

    pub fn fx_popular_pairs(self) -> &'static str {
        l10n!(
            self,
            "常用快速新增",
            "常用快速新增",
            "Popular Pairs",
            "よく使う通貨ペア"
        )
    }

    pub fn fx_spot_short(self) -> &'static str {
        l10n!(self, "即時", "实时", "Spot", "実勢")
    }

    pub fn ctx_fx_open_bot_web(self) -> &'static str {
        l10n!(
            self,
            "開啟台銀官網牌告 ↗",
            "打开台银官网牌价 ↗",
            "Open Bank of Taiwan Rates ↗",
            "台湾銀行レートを開く ↗"
        )
    }

    pub fn fx_err_same_currency(self) -> &'static str {
        l10n!(
            self,
            "基準與目標幣別不可相同",
            "基准与目标币种不可相同",
            "Base and quote currencies must differ",
            "元通貨と先通貨は異なるものを選択してください"
        )
    }

    pub fn fx_err_duplicate(self) -> &'static str {
        l10n!(
            self,
            "此貨幣對已在清單中",
            "此货币对已在列表中",
            "This currency pair is already in your list",
            "この通貨ペアは既に追加されています"
        )
    }

    pub fn add_err_duplicate(self) -> &'static str {
        l10n!(
            self,
            "此股票已在自選股清單中",
            "此股票已在自选股列表中",
            "This stock is already in your watchlist",
            "この銘柄は既にウォッチリストに追加されています"
        )
    }

    pub fn fx_rate_unavailable(self) -> &'static str {
        l10n!(
            self,
            "尚無即時匯率資料，請稍候或按刷新",
            "暂无实时汇率数据，请稍候或按刷新",
            "Live rate unavailable yet",
            "為替レート未取得です"
        )
    }

    pub fn fx_invalid_amount(self) -> &'static str {
        l10n!(
            self,
            "無效金額（請輸入 0 或正數）",
            "无效金额（请输入 0 或正数）",
            "Invalid amount (0 or positive number)",
            "無効な金額です（0以上の数値）"
        )
    }

    pub fn ctx_fx_open_web(self) -> &'static str {
        l10n!(
            self,
            "開啟網頁走勢",
            "打开网页走势",
            "Open Web Chart",
            "Webチャートを開く"
        )
    }

    pub fn ctx_fx_delete(self) -> &'static str {
        l10n!(self, "移除", "移除", "Remove", "削除")
    }

    pub fn fx_btn_add(self) -> &'static str {
        l10n!(self, "新增", "添加", "Add", "追加")
    }

    pub fn currency_name(self, code: &str) -> &'static str {
        match (self, code) {
            (Lang::ZhTw, "TWD") => "新台幣",
            (Lang::ZhTw, "USD") => "美元",
            (Lang::ZhTw, "JPY") => "日圓",
            (Lang::ZhTw, "CNY") => "人民幣",
            (Lang::ZhTw, "EUR") => "歐元",
            (Lang::ZhTw, "HKD") => "港幣",
            (Lang::ZhTw, "GBP") => "英鎊",
            (Lang::ZhTw, "KRW") => "韓元",
            (Lang::ZhTw, "AUD") => "澳幣",
            (Lang::ZhTw, "CAD") => "加幣",
            (Lang::ZhTw, "SGD") => "新加坡幣",
            (Lang::ZhTw, "CHF") => "瑞士法郎",
            (Lang::ZhTw, "THB") => "泰銖",
            (Lang::ZhTw, "VND") => "越南盾",
            (Lang::ZhTw, "MYR") => "馬來幣",
            (Lang::ZhTw, "NZD") => "紐幣",

            (Lang::ZhCn, "TWD") => "新台币",
            (Lang::ZhCn, "USD") => "美元",
            (Lang::ZhCn, "JPY") => "日元",
            (Lang::ZhCn, "CNY") => "人民币",
            (Lang::ZhCn, "EUR") => "欧元",
            (Lang::ZhCn, "HKD") => "港币",
            (Lang::ZhCn, "GBP") => "英镑",
            (Lang::ZhCn, "KRW") => "韩元",
            (Lang::ZhCn, "AUD") => "澳元",
            (Lang::ZhCn, "CAD") => "加元",
            (Lang::ZhCn, "SGD") => "新加坡元",
            (Lang::ZhCn, "CHF") => "瑞士法郎",
            (Lang::ZhCn, "THB") => "泰铢",
            (Lang::ZhCn, "VND") => "越南盾",
            (Lang::ZhCn, "MYR") => "林吉特",
            (Lang::ZhCn, "NZD") => "纽元",

            (Lang::Ja, "TWD") => "台湾ドル",
            (Lang::Ja, "USD") => "米ドル",
            (Lang::Ja, "JPY") => "日本円",
            (Lang::Ja, "CNY") => "人民元",
            (Lang::Ja, "EUR") => "ユーロ",
            (Lang::Ja, "HKD") => "香港ドル",
            (Lang::Ja, "GBP") => "英ポンド",
            (Lang::Ja, "KRW") => "韓国ウォン",
            (Lang::Ja, "AUD") => "豪ドル",
            (Lang::Ja, "CAD") => "カナダドル",
            (Lang::Ja, "SGD") => "シンガポールドル",
            (Lang::Ja, "CHF") => "スイスフラン",
            (Lang::Ja, "THB") => "タイバーツ",
            (Lang::Ja, "VND") => "ベトナムドン",
            (Lang::Ja, "MYR") => "リンギット",
            (Lang::Ja, "NZD") => "NZドル",

            (_, "TWD") => "New Taiwan Dollar",
            (_, "USD") => "US Dollar",
            (_, "JPY") => "Japanese Yen",
            (_, "CNY") => "Chinese Yuan",
            (_, "EUR") => "Euro",
            (_, "HKD") => "Hong Kong Dollar",
            (_, "GBP") => "British Pound",
            (_, "KRW") => "South Korean Won",
            (_, "AUD") => "Australian Dollar",
            (_, "CAD") => "Canadian Dollar",
            (_, "SGD") => "Singapore Dollar",
            (_, "CHF") => "Swiss Franc",
            (_, "THB") => "Thai Baht",
            (_, "VND") => "Vietnamese Dong",
            (_, "MYR") => "Malaysian Ringgit",
            (_, "NZD") => "New Zealand Dollar",
            _ => "",
        }
    }

    pub fn fx_pair_name(self, base: &str, quote: &str) -> String {
        let bn = self.currency_name(base);
        let qn = self.currency_name(quote);
        if !bn.is_empty() && !qn.is_empty() {
            format!("{bn} / {qn}")
        } else {
            format!("{base} / {quote}")
        }
    }

    // ------------------------------------------------------------------------
    // 鍵盤無障礙 / 未儲存變更 / 錯誤詳情 / 無持股提示（UX 修正）
    // ------------------------------------------------------------------------
    /// 底部狀態列右側的鍵盤操作提示
    pub fn hint_keyboard(self) -> &'static str {
        l10n!(
            self,
            "↑↓ 選取・Enter 詳情・E 持股・Del 移除・←→ 分頁",
            "↑↓ 选择・Enter 详情・E 持股・Del 移除・←→ 分页",
            "↑↓ Select · Enter Detail · E Pos · Del Remove · ←→ Tabs",
            "↑↓ 選択・Enter 詳細・E 保有・Del 削除・←→ タブ"
        )
    }

    /// 狀態列錯誤右側的「查看詳情」提示
    pub fn hint_view_error(self) -> &'static str {
        l10n!(
            self,
            "點擊查看詳情",
            "点击查看详情",
            "Click for details",
            "クリックで詳細"
        )
    }

    pub fn error_detail_title(self) -> &'static str {
        l10n!(self, "錯誤詳情", "错误详情", "Error Details", "エラー詳細")
    }

    pub fn possible_causes(self) -> &'static str {
        l10n!(
            self,
            "可能原因：網路未連線、DNS 解析失敗、防火牆或防毒軟體阻擋、報價服務暫時中斷。",
            "可能原因：网络未连接、DNS 解析失败、防火墙或杀毒软件阻挡、报价服务暂时中断。",
            "Possible causes: no network connection, DNS failure, firewall/antivirus blocking, or the quote service is temporarily down.",
            "考えられる原因：ネットワーク未接続、DNS 解決失敗、ファイアウォール/ウイルス対策による遮断、株価サービスの一時的な停止。"
        )
    }

    pub fn btn_copy_error(self) -> &'static str {
        l10n!(self, "複製錯誤", "复制错误", "Copy Error", "エラーをコピー")
    }

    pub fn btn_refresh(self) -> &'static str {
        l10n!(self, "重新整理", "刷新", "Refresh", "再読み込み")
    }

    pub fn unsaved_changes_title(self) -> &'static str {
        l10n!(
            self,
            "未儲存的變更",
            "未保存的更改",
            "Unsaved Changes",
            "未保存の変更"
        )
    }

    pub fn unsaved_changes_body(self) -> &'static str {
        l10n!(
            self,
            "您有未儲存的變更，確定要捨棄嗎？",
            "您有未保存的更改，确定要放弃吗？",
            "You have unsaved changes. Discard them?",
            "保存されていない変更があります。破棄しますか？"
        )
    }

    pub fn hint_no_position_summary(self) -> &'static str {
        l10n!(
            self,
            "尚未設定持股收益，點擊卡片「持股」按鈕開始",
            "尚未设置持股收益，点击卡片「持股」按钮开始",
            "No position P&L yet. Click a card's \"Pos\" button to start.",
            "保有損益が未設定です。カードの「保有」ボタンから開始"
        )
    }

    /// 有持股但報價尚未取得時的提示（避免與「未設定持股」混淆）
    pub fn hint_no_quote_yet(self) -> &'static str {
        l10n!(
            self,
            "已設定持股，尚未取得報價，待行情更新後顯示收益",
            "已设置持股，尚未取得报价，待行情更新后显示收益",
            "Position set; waiting for a quote to show P&L.",
            "保有情報は設定済み。株価取得後に損益を表示します。"
        )
    }

    /// 複製錯誤到剪貼簿失敗時的提示
    pub fn copy_failed_msg(self) -> &'static str {
        l10n!(
            self,
            "無法複製到剪貼簿（可能被其他程式佔用），請手動選取錯誤文字複製。",
            "无法复制到剪贴板（可能被其他程序占用），请手动选取错误文字复制。",
            "Couldn't copy to the clipboard (it may be in use by another app). Please select the error text and copy it manually.",
            "クリップボードにコピーできませんでした（他のアプリが使用中の可能性）。エラー文字を選択して手動でコピーしてください。"
        )
    }

    /// 主題訊息框「確定」按鈕
    pub fn btn_ok(self) -> &'static str {
        l10n!(self, "確定", "确定", "OK", "OK")
    }

    /// 主題訊息框「是」按鈕
    pub fn btn_yes(self) -> &'static str {
        l10n!(self, "是", "是", "Yes", "はい")
    }

    /// 主題訊息框「否」按鈕
    pub fn btn_no(self) -> &'static str {
        l10n!(self, "否", "否", "No", "いいえ")
    }

    /// 設定 → 關於分頁版本與安裝管道標籤
    pub fn about_version_label(self, ver: &str, is_store: bool, is_dev: bool) -> String {
        let channel = if is_store { "Store" } else { "GitHub" };
        let text = if is_dev {
            format!("v{ver}-dev ({channel})")
        } else {
            format!("Stock TW v{ver} ({channel})")
        };
        l10n!(self, text.clone(), text.clone(), text.clone(), text)
    }

    /// Microsoft Store 無法喚起提示
    pub fn store_unavailable(self) -> &'static str {
        l10n!(
            self,
            "無法開啟 Microsoft Store",
            "无法打开 Microsoft Store",
            "Microsoft Store unavailable",
            "Microsoft Store を開けません"
        )
    }

    /// 單填持有數量或單填持有成本（其一 > 0、另一為 0）之驗證提示
    pub fn invalid_partial_position_msg(self) -> &'static str {
        l10n!(
            self,
            "持有數量與持有成本須同時大於 0（無持股請皆填 0）",
            "持有数量与持有成本须同时大于 0（无持股请皆填 0）",
            "Shares and avg cost must both be > 0 (or both 0)",
            "保有数量と取得単価は両方 0 より大きくしてください（未保有は 0）"
        )
    }

    /// 刪除自選股確認訊息（明確標示代碼／名稱，若有設定持股一併提醒）
    pub fn confirm_delete_stock_msg(self, sym: &str, name: &str, has_pos: bool) -> String {
        let label = if name.is_empty() || name.eq_ignore_ascii_case(sym) {
            sym.to_string()
        } else {
            format!("{sym} ({name})")
        };
        if has_pos {
            l10n!(
                self,
                format!("確定要移除自選股 {label} 嗎？\n（已設定的持股數量與成本紀錄將一併移除）"),
                format!("确定要移除自选股 {label} 吗？\n（已设置的持股数量与成本记录将一并移除）"),
                format!(
                    "Remove {label} from your watchlist?\n(Saved position shares and cost basis will also be removed.)"
                ),
                format!(
                    "{label} をウォッチリストから削除しますか？\n（設定済みの保有数量と取得単価も削除されます）"
                )
            )
        } else {
            l10n!(
                self,
                format!("確定要移除自選股 {label} 嗎？"),
                format!("确定要移除自选股 {label} 吗？"),
                format!("Remove {label} from your watchlist?"),
                format!("{label} をウォッチリストから削除しますか？")
            )
        }
    }

    /// 刪除匯率貨幣對確認訊息
    pub fn confirm_delete_fx_msg(self, pair_key: &str) -> String {
        l10n!(
            self,
            format!("確定要移除貨幣對 {pair_key} 嗎？"),
            format!("确定要移除货币对 {pair_key} 吗？"),
            format!("Remove currency pair {pair_key}?"),
            format!("通貨ペア {pair_key} を削除しますか？")
        )
    }

    /// 清除持股確認訊息
    pub fn confirm_clear_pos_msg(self) -> &'static str {
        l10n!(
            self,
            "確定要清除這檔股票的持股股數與成本嗎？",
            "确定要清除这只股票的持股股数与成本吗？",
            "Clear shares and average cost for this stock?",
            "この銘柄の保有株数と平均取得単価をクリアしますか？"
        )
    }

    // ------------------------------------------------------------------------
    // 台股 / 美股大盤指數相關多語系
    // ------------------------------------------------------------------------
    /// 大盤指數完整名稱（標準模式與走勢視窗）
    pub fn index_name_full(self, id: &str) -> &'static str {
        match id {
            "^TWII" => l10n!(self, "加權指數", "加权指数", "TAIEX", "加権指数"),
            "^TWOII" => l10n!(self, "櫃買指數", "柜买指数", "TPEx", "OTC指数"),
            "^GSPC" => l10n!(self, "S&P 500", "S&P 500", "S&P 500", "S&P 500"),
            "^IXIC" => l10n!(self, "NASDAQ", "NASDAQ", "NASDAQ", "NASDAQ"),
            "^DJI" => l10n!(self, "道瓊", "道琼", "Dow", "ダウ"),
            "^SOX" => l10n!(self, "費半", "费半", "SOX", "SOX"),
            _ => "",
        }
    }

    /// 大盤指數極簡名稱（浮動模式單行顯示）
    pub fn index_name_short(self, id: &str) -> &'static str {
        match id {
            "^TWII" => l10n!(self, "加權", "加权", "TWII", "加権"),
            "^TWOII" => l10n!(self, "櫃買", "柜买", "OTC", "OTC"),
            "^GSPC" => l10n!(self, "S&P", "S&P", "S&P", "S&P"),
            "^IXIC" => l10n!(self, "IXIC", "IXIC", "IXIC", "IXIC"),
            "^DJI" => l10n!(self, "道瓊", "道琼", "Dow", "ダウ"),
            "^SOX" => l10n!(self, "費半", "费半", "SOX", "SOX"),
            _ => "",
        }
    }

    /// 市場分頁列最右側大盤指數迷你開關標籤
    pub fn toggle_market_indices(self) -> &'static str {
        l10n!(self, "大盤", "大盘", "Idx", "指数")
    }
}

/// 報價／搜尋／分時走勢結構化錯誤類型（分離「單行四語系摘要」與「診斷技術細節」）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteErrorKind {
    TwConnectionFailed,
    NetworkTimeout,
    NetworkConnect,
    HttpStatus(u16),
    InvalidResponse,
    QuoteNotFound,
    NoCurrentPrice,
    NoIntradayData,
    InvalidSymbol,
    InvalidFxPair,
    SearchConnect,
    SearchParse,
}

#[derive(Debug, Clone)]
pub struct QuoteError {
    pub kind: QuoteErrorKind,
    pub source: Option<&'static str>,
    pub target: Option<String>,
    pub detail: Option<String>,
}

impl QuoteError {
    pub fn new(kind: QuoteErrorKind) -> Self {
        Self {
            kind,
            source: None,
            target: None,
            detail: None,
        }
    }

    pub fn with_source(mut self, src: &'static str) -> Self {
        self.source = Some(src);
        self
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// 是否屬於網路／遠端服務層級錯誤（用於區分「網路斷線」與「查無此股票代碼」）
    pub fn is_network_error(&self) -> bool {
        matches!(
            self.kind,
            QuoteErrorKind::TwConnectionFailed
                | QuoteErrorKind::NetworkTimeout
                | QuoteErrorKind::NetworkConnect
                | QuoteErrorKind::HttpStatus(408 | 429 | 500..=599)
                | QuoteErrorKind::SearchConnect
        )
    }

    fn prefix(&self) -> String {
        match (self.source, self.target.as_deref()) {
            (Some(src), Some(tgt)) => format!("{src} ({tgt}) "),
            (Some(src), None) => format!("{src} "),
            (None, Some(tgt)) => format!("{tgt} "),
            (None, None) => String::new(),
        }
    }

    /// 面向一般單／雙行 UI 控制項的簡明四語系錯誤摘要（絕不含長網址或原始英文 stack）
    pub fn summary(&self, lang: Lang) -> String {
        let pfx = self.prefix();
        let tgt = self.target.as_deref().unwrap_or("--");
        let out = match self.kind {
            QuoteErrorKind::TwConnectionFailed => l10n!(
                lang,
                "台股報價連線失敗，請檢查網路連線".to_string(),
                "台股报价连接失败，请检查网络连接".to_string(),
                "TW stock quote connection failed".to_string(),
                "台湾株の株価接続に失敗しました".to_string()
            ),
            QuoteErrorKind::NetworkTimeout => l10n!(
                lang,
                format!("{pfx}報價連線逾時"),
                format!("{pfx}报价连接超时"),
                format!("{pfx}quote connection timed out"),
                format!("{pfx}株価接続がタイムアウトしました")
            ),
            QuoteErrorKind::NetworkConnect => l10n!(
                lang,
                format!("{pfx}報價連線失敗"),
                format!("{pfx}报价连接失败"),
                format!("{pfx}quote connection failed"),
                format!("{pfx}株価接続に失敗しました")
            ),
            QuoteErrorKind::HttpStatus(code) => l10n!(
                lang,
                format!("{pfx}伺服器回應異常 (HTTP {code})"),
                format!("{pfx}服务器响应异常 (HTTP {code})"),
                format!("{pfx}server error (HTTP {code})"),
                format!("{pfx}サーバー応答エラー (HTTP {code})")
            ),
            QuoteErrorKind::InvalidResponse => l10n!(
                lang,
                format!("{pfx}報價資料格式解析失敗"),
                format!("{pfx}报价数据格式解析失败"),
                format!("{pfx}invalid quote response format"),
                format!("{pfx}株価データの解析に失敗しました")
            ),
            QuoteErrorKind::QuoteNotFound => l10n!(
                lang,
                format!("查無 {tgt} 報價資料"),
                format!("查无 {tgt} 报价数据"),
                format!("Quote data not found for {tgt}"),
                format!("{tgt} の株価データが見つかりません")
            ),
            QuoteErrorKind::NoCurrentPrice => l10n!(
                lang,
                format!("{tgt} 暫無有效現價資料"),
                format!("{tgt} 暂无有效现价数据"),
                format!("No valid current price for {tgt}"),
                format!("{tgt} の有効な現在値がありません")
            ),
            QuoteErrorKind::NoIntradayData => lang.chart_no_data().to_string(),
            QuoteErrorKind::InvalidSymbol => l10n!(
                lang,
                "無效的股票代碼".to_string(),
                "无效的股票代码".to_string(),
                "Invalid stock symbol".to_string(),
                "無効な銘柄コードです".to_string()
            ),
            QuoteErrorKind::InvalidFxPair => l10n!(
                lang,
                format!("無效的貨幣對：{tgt}"),
                format!("无效的货币对：{tgt}"),
                format!("Invalid currency pair: {tgt}"),
                format!("無効な通貨ペア：{tgt}")
            ),
            QuoteErrorKind::SearchConnect => l10n!(
                lang,
                "線上搜尋連線失敗，請檢查網路連線".to_string(),
                "在线搜索连接失败，请检查网络连接".to_string(),
                "Online search connection failed; please check your network".to_string(),
                "オンライン検索の接続に失敗しました。通信環境を確認してください".to_string()
            ),
            QuoteErrorKind::SearchParse => l10n!(
                lang,
                "線上搜尋結果解析失敗".to_string(),
                "在线搜索结果解析失败".to_string(),
                "Failed to parse search results".to_string(),
                "検索結果の解析に失敗しました".to_string()
            ),
        };
        if lang == Lang::En && pfx.is_empty() {
            let mut chars = out.chars();
            match chars.next() {
                Some(first) if first.is_ascii_lowercase() => {
                    format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
                }
                _ => out,
            }
        } else {
            out
        }
    }

    /// 供「錯誤詳情」多行唯讀視窗與「複製錯誤」使用的完整診斷文字（四語系摘要 + 原始技術細節）
    pub fn diagnostic(&self, lang: Lang) -> String {
        let head = self.summary(lang);
        match self.detail.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(det) => {
                let lbl = l10n!(
                    lang,
                    "技術詳情：",
                    "技术详情：",
                    "Technical details:",
                    "技術詳細："
                );
                format!("{head}\r\n\r\n{lbl}\r\n{det}")
            }
            None => head,
        }
    }
}

/// 版本更新檢查結構化錯誤
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Timeout,
    Network,
    HttpStatus(u16),
    InvalidResponse,
}

impl UpdateError {
    pub fn summary(&self, lang: Lang) -> String {
        match self {
            UpdateError::Timeout => l10n!(
                lang,
                "連線逾時".to_string(),
                "连接超时".to_string(),
                "Connection timed out".to_string(),
                "接続がタイムアウトしました".to_string()
            ),
            UpdateError::Network => l10n!(
                lang,
                "無法連線至更新伺服器".to_string(),
                "无法连接至更新服务器".to_string(),
                "Could not connect to update server".to_string(),
                "更新サーバーに接続できません".to_string()
            ),
            UpdateError::HttpStatus(code) => format!("HTTP {code}"),
            UpdateError::InvalidResponse => l10n!(
                lang,
                "回應格式解析失敗".to_string(),
                "响应格式解析失败".to_string(),
                "Invalid response format".to_string(),
                "応答データの解析に失敗しました".to_string()
            ),
        }
    }
}

/// 設定檔儲存與 DPAPI 加密結構化錯誤
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    RefuseOverwriteUnbacked,
    SerializeFailed(String),
    InputTooLarge,
    DpapiFailed,
    CreateDirFailed(String),
    WriteTempFailed(String),
    RenameFailed(String),
    TargetNotFound,
}

impl SaveError {
    pub fn describe(&self, lang: Lang) -> String {
        match self {
            SaveError::RefuseOverwriteUnbacked => l10n!(
                lang,
                "原設定檔無法備份，為保護既有資料已禁止覆寫".to_string(),
                "原配置文件无法备份，为保护既有数据已禁止覆盖".to_string(),
                "Backup of unreadable config failed; overwriting is disabled to protect data"
                    .to_string(),
                "既存の設定ファイルをバックアップできないため、保護のため上書きを中止しました"
                    .to_string()
            ),
            SaveError::SerializeFailed(e) => l10n!(
                lang,
                format!("設定資料序列化失敗 ({e})"),
                format!("配置数据序列化失败 ({e})"),
                format!("Failed to serialize config ({e})"),
                format!("設定データのシリアライズに失敗 ({e})")
            ),
            SaveError::InputTooLarge => l10n!(
                lang,
                "設定資料超過加密長度上限".to_string(),
                "配置数据超过加密长度上限".to_string(),
                "Config data exceeds DPAPI size limit".to_string(),
                "設定データが暗号化サイズ上限を超えています".to_string()
            ),
            SaveError::DpapiFailed => l10n!(
                lang,
                "Windows DPAPI 資料加密失敗".to_string(),
                "Windows DPAPI 数据加密失败".to_string(),
                "Windows DPAPI encryption failed".to_string(),
                "Windows DPAPI 暗号化に失敗しました".to_string()
            ),
            SaveError::CreateDirFailed(e) => l10n!(
                lang,
                format!("無法建立設定檔資料夾 ({e})"),
                format!("无法创建配置文件目录 ({e})"),
                format!("Failed to create config directory ({e})"),
                format!("設定フォルダを作成できません ({e})")
            ),
            SaveError::WriteTempFailed(e) => l10n!(
                lang,
                format!("無法寫入暫存設定檔 ({e})"),
                format!("无法写入临时配置文件 ({e})"),
                format!("Failed to write temporary config file ({e})"),
                format!("一時設定ファイルの書き込みに失敗 ({e})")
            ),
            SaveError::RenameFailed(e) => l10n!(
                lang,
                format!("無法取代設定檔，可能被其他程式鎖定 ({e})"),
                format!("无法替换配置文件，可能被其他程序锁定 ({e})"),
                format!("Failed to replace config file; it may be locked ({e})"),
                format!("設定ファイルを置換できません。ロック中の可能性があります ({e})")
            ),
            SaveError::TargetNotFound => l10n!(
                lang,
                "該自選股已不存在，無法儲存持股".to_string(),
                "该自选股已不存在，无法保存持仓".to_string(),
                "Stock is no longer in watchlist; cannot save position".to_string(),
                "この銘柄はウォッチリストに存在しないため保存できません".to_string()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcid_maps_supported_and_falls_back_to_english() {
        assert_eq!(lang_from_lcid(0x0404), Lang::ZhTw); // zh-TW
        assert_eq!(lang_from_lcid(0x0C04), Lang::ZhTw); // zh-HK
        assert_eq!(lang_from_lcid(0x0804), Lang::ZhCn); // zh-CN
        assert_eq!(lang_from_lcid(0x1004), Lang::ZhCn); // zh-SG
        assert_eq!(lang_from_lcid(0x0411), Lang::Ja); // ja-JP
        assert_eq!(lang_from_lcid(0x0409), Lang::En); // en-US
        assert_eq!(lang_from_lcid(0x0412), Lang::En); // ko-KR -> fallback En
        assert_eq!(lang_from_lcid(0x0C0A), Lang::En); // es-ES -> fallback En
        assert_eq!(lang_from_lcid(0x040C), Lang::En); // fr-FR -> fallback En
        assert_eq!(lang_from_lcid(0x0407), Lang::En); // de-DE -> fallback En
    }

    #[test]
    fn legacy_ko_es_config_deserializes_to_english() {
        let ko: LanguageSetting = serde_json::from_str("\"Ko\"").unwrap();
        let es: LanguageSetting = serde_json::from_str("\"Es\"").unwrap();
        assert_eq!(ko, LanguageSetting::En);
        assert_eq!(es, LanguageSetting::En);
    }

    #[test]
    fn structured_errors_localize_across_all_langs_without_leaking_urls() {
        let qe = QuoteError::new(QuoteErrorKind::NetworkConnect)
            .with_source("Yahoo")
            .with_target("NVDA")
            .with_detail("https://query1.finance.yahoo.com/v8/finance/chart/NVDA: dns failed");
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            let sum = qe.summary(lang);
            assert!(!sum.is_empty());
            assert!(
                !sum.contains("https://"),
                "summary must not leak raw URL in {lang:?}: {sum}"
            );
            let diag = qe.diagnostic(lang);
            assert!(diag.contains(&sum));
            assert!(diag.contains("https://query1.finance.yahoo.com"));

            assert!(!UpdateError::Network.summary(lang).is_empty());
            assert!(!SaveError::RefuseOverwriteUnbacked.describe(lang).is_empty());
            assert!(!SaveError::DpapiFailed.describe(lang).is_empty());
            assert!(!SaveError::TargetNotFound.describe(lang).is_empty());
        }
    }

    #[test]
    fn all_ui_strings_non_empty_across_four_languages() {
        type LangStrGetter = (&'static str, fn(Lang) -> &'static str);
        let getters: &[LangStrGetter] = &[
            ("mode_standard", Lang::mode_standard),
            ("mode_floating", Lang::mode_floating),
            ("btn_top_settings", Lang::btn_top_settings),
            ("btn_top_refresh", Lang::btn_top_refresh),
            ("btn_top_pin", Lang::btn_top_pin),
            ("filter_tw", Lang::filter_tw),
            ("filter_us", Lang::filter_us),
            ("filter_fx", Lang::filter_fx),
            ("empty_watchlist", Lang::empty_watchlist),
            ("prev_close", Lang::prev_close),
            ("open_price", Lang::open_price),
            ("high_low", Lang::high_low),
            ("volume", Lang::volume),
            ("ctx_delete", Lang::ctx_delete),
            ("add_title", Lang::add_title),
            ("add_prompt", Lang::add_prompt),
            ("btn_search", Lang::btn_search),
            ("label_market", Lang::label_market),
            ("market_tw", Lang::market_tw),
            ("market_us", Lang::market_us),
            ("btn_add_direct", Lang::btn_add_direct),
            ("searching", Lang::searching),
            ("search_no_results", Lang::search_no_results),
            ("verifying_symbol", Lang::verifying_symbol),
            ("symbol_not_found", Lang::symbol_not_found),
            ("invalid_number_msg", Lang::invalid_number_msg),
            ("invalid_symbol_format_msg", Lang::invalid_symbol_format_msg),
            ("invalid_percent_msg", Lang::invalid_percent_msg),
            ("config_read_failed_msg", Lang::config_read_failed_msg),
            (
                "config_corrupted_unbacked_msg",
                Lang::config_corrupted_unbacked_msg,
            ),
            ("search_results_header", Lang::search_results_header),
            ("settings_title", Lang::settings_title),
            ("sec_refresh", Lang::sec_refresh),
            ("chk_smart_hours", Lang::chk_smart_hours),
            ("chk_pause_min", Lang::chk_pause_min),
            ("chk_us_ext", Lang::chk_us_ext),
            ("label_language", Lang::label_language),
            ("label_color_scheme", Lang::label_color_scheme),
            ("slider_opacity", Lang::slider_opacity),
            ("label_theme_color", Lang::label_theme_color),
            ("theme_dark", Lang::theme_dark),
            ("theme_light", Lang::theme_light),
            ("label_loss_alert", Lang::label_loss_alert),
            ("loss_alert_hint", Lang::loss_alert_hint),
            ("chk_always_on_top", Lang::chk_always_on_top),
            ("chk_autostart", Lang::chk_autostart),
            ("autostart_failed", Lang::autostart_failed),
            ("autostart_unsupported", Lang::autostart_unsupported),
            ("tab_general", Lang::tab_general),
            ("tab_appearance", Lang::tab_appearance),
            ("tab_refresh", Lang::tab_refresh),
            ("tab_about", Lang::tab_about),
            ("config_file_label", Lang::config_file_label),
            ("status_init", Lang::status_init),
            ("status_updating", Lang::status_updating),
            ("status_updated", Lang::status_updated),
            ("status_idle_closed", Lang::status_idle_closed),
            ("status_config_readonly", Lang::status_config_readonly),
            ("ctx_edit_position", Lang::ctx_edit_position),
            ("btn_edit_pos_short", Lang::btn_edit_pos_short),
            ("edit_pos_title", Lang::edit_pos_title),
            ("label_shares", Lang::label_shares),
            ("label_avg_cost", Lang::label_avg_cost),
            ("label_cost_basis", Lang::label_cost_basis),
            ("label_market_value", Lang::label_market_value),
            ("label_pnl", Lang::label_pnl),
            ("label_holding_short", Lang::label_holding_short),
            ("label_total_pnl", Lang::label_total_pnl),
            ("btn_save", Lang::btn_save),
            ("btn_cancel", Lang::btn_cancel),
            ("btn_close", Lang::btn_close),
            ("btn_clear_pos", Lang::btn_clear_pos),
            ("confirm_clear_pos_msg", Lang::confirm_clear_pos_msg),
            ("dpapi_encrypted_note", Lang::dpapi_encrypted_note),
            ("about_author_title", Lang::about_author_title),
            ("about_author_body", Lang::about_author_body),
            ("about_faq_title", Lang::about_faq_title),
            ("about_faq_body", Lang::about_faq_body),
            ("btn_check_update", Lang::btn_check_update),
            ("btn_go_website", Lang::btn_go_website),
            ("btn_report_issue", Lang::btn_report_issue),
            ("store_update_note", Lang::store_update_note),
            ("update_checking", Lang::update_checking),
            ("btn_download_update", Lang::btn_download_update),
            ("update_prompt_title", Lang::update_prompt_title),
            ("market_open_badge", Lang::market_open_badge),
            ("market_closed_badge", Lang::market_closed_badge),
            ("market_extended_badge", Lang::market_extended_badge),
            ("btn_web_link", Lang::btn_web_link),
            ("btn_refresh_icon", Lang::btn_refresh_icon),
            ("chart_loading", Lang::chart_loading),
            ("chart_no_data", Lang::chart_no_data),
            ("chart_prev_close", Lang::chart_prev_close),
            ("chart_volume", Lang::chart_volume),
            ("chart_regular_open", Lang::chart_regular_open),
            ("chart_regular_close", Lang::chart_regular_close),
            ("crosshair_price", Lang::crosshair_price),
            ("crosshair_change", Lang::crosshair_change),
            ("crosshair_vol", Lang::crosshair_vol),
            ("detail_market_card", Lang::detail_market_card),
            ("detail_market_card_closed", Lang::detail_market_card_closed),
            ("detail_position_card", Lang::detail_position_card),
            ("lbl_open_price", Lang::lbl_open_price),
            ("lbl_prev_close_price", Lang::lbl_prev_close_price),
            ("lbl_high_price", Lang::lbl_high_price),
            ("lbl_low_price", Lang::lbl_low_price),
            ("lbl_amplitude", Lang::lbl_amplitude),
            ("lbl_shares", Lang::lbl_shares),
            ("lbl_avg_cost", Lang::lbl_avg_cost),
            ("lbl_total_cost", Lang::lbl_total_cost),
            ("lbl_market_value", Lang::lbl_market_value),
            ("lbl_unrealized_pnl", Lang::lbl_unrealized_pnl),
            ("lbl_return_pct", Lang::lbl_return_pct),
            ("btn_edit_position", Lang::btn_edit_position),
            ("no_position_hint", Lang::no_position_hint),
            ("esc_to_close", Lang::esc_to_close),
            ("empty_fx_watchlist", Lang::empty_fx_watchlist),
            ("fx_converter_title", Lang::fx_converter_title),
            ("fx_add_title", Lang::fx_add_title),
            ("fx_base_label", Lang::fx_base_label),
            ("fx_quote_label", Lang::fx_quote_label),
            ("fx_swap_btn", Lang::fx_swap_btn),
            ("fx_popular_pairs", Lang::fx_popular_pairs),
            ("fx_spot_short", Lang::fx_spot_short),
            ("ctx_fx_open_bot_web", Lang::ctx_fx_open_bot_web),
            ("fx_err_same_currency", Lang::fx_err_same_currency),
            ("fx_err_duplicate", Lang::fx_err_duplicate),
            ("add_err_duplicate", Lang::add_err_duplicate),
            ("fx_rate_unavailable", Lang::fx_rate_unavailable),
            ("fx_invalid_amount", Lang::fx_invalid_amount),
            ("ctx_fx_open_web", Lang::ctx_fx_open_web),
            ("ctx_fx_delete", Lang::ctx_fx_delete),
            ("fx_btn_add", Lang::fx_btn_add),
            ("hint_keyboard", Lang::hint_keyboard),
            ("hint_view_error", Lang::hint_view_error),
            ("error_detail_title", Lang::error_detail_title),
            ("possible_causes", Lang::possible_causes),
            ("btn_copy_error", Lang::btn_copy_error),
            ("btn_refresh", Lang::btn_refresh),
            ("unsaved_changes_title", Lang::unsaved_changes_title),
            ("unsaved_changes_body", Lang::unsaved_changes_body),
            ("hint_no_position_summary", Lang::hint_no_position_summary),
            ("hint_no_quote_yet", Lang::hint_no_quote_yet),
            ("copy_failed_msg", Lang::copy_failed_msg),
            ("btn_ok", Lang::btn_ok),
            ("btn_yes", Lang::btn_yes),
            ("btn_no", Lang::btn_no),
            ("store_unavailable", Lang::store_unavailable),
            (
                "invalid_partial_position_msg",
                Lang::invalid_partial_position_msg,
            ),
            ("toggle_market_indices", Lang::toggle_market_indices),
        ];

        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            for &(name, f) in getters {
                let text = f(lang);
                assert!(
                    !text.trim().is_empty(),
                    "i18n method {name} returned empty string for {lang:?}"
                );
            }
            for id in ["^TWII", "^TWOII", "^GSPC", "^IXIC", "^DJI", "^SOX"] {
                assert!(
                    !lang.index_name_full(id).trim().is_empty(),
                    "index_name_full({id}) returned empty for {lang:?}"
                );
                assert!(
                    !lang.index_name_short(id).trim().is_empty(),
                    "index_name_short({id}) returned empty for {lang:?}"
                );
            }
            assert_eq!(lang.index_name_full("UNKNOWN"), "");
            assert_eq!(lang.index_name_short("UNKNOWN"), "");
        }
    }

    #[test]
    fn parameterized_formatters_and_labels_cover_all_four_languages() {
        let codes = [
            "TWD", "USD", "JPY", "CNY", "EUR", "HKD", "GBP", "KRW", "AUD", "CAD", "SGD", "CHF",
            "THB", "VND", "MYR", "NZD",
        ];

        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            let src_upd = lang.source_updated("Cnyes", "12:34:56");
            assert!(src_upd.contains("Cnyes") && src_upd.contains("12:34:56"));

            let save_err = lang.save_failed_msg("disk full");
            assert!(save_err.contains("disk full"));

            let bak_msg = lang.config_corrupted_backed_up_msg("config.dat.bak");
            assert!(bak_msg.contains("config.dat.bak"));

            for mode in RefreshMode::all() {
                assert!(!lang.refresh_label(mode).trim().is_empty());
            }
            for cs in [
                ColorScheme::TwRedUp,
                ColorScheme::UsGreenUp,
                ColorScheme::AutoByMarket,
            ] {
                assert!(!lang.color_scheme_label(cs).trim().is_empty());
            }
            for ls in [
                LanguageSetting::Auto,
                LanguageSetting::ZhTw,
                LanguageSetting::ZhCn,
                LanguageSetting::En,
                LanguageSetting::Ja,
            ] {
                assert!(!lang.lang_setting_label(ls).trim().is_empty());
            }

            assert!(lang.update_up_to_date("1.6.1").contains("1.6.1"));
            assert!(lang.update_available("1.7.0").contains("1.7.0"));
            assert!(lang.update_failed("timeout").contains("timeout"));
            let body = lang.update_prompt_body("1.6.1", "1.7.0");
            assert!(body.contains("1.6.1") && body.contains("1.7.0"));

            let det_open = lang.detail_window_title("2330", "台積電");
            assert!(det_open.contains("2330") && det_open.contains("台積電"));
            let det_closed = lang.detail_window_title_closed("NVDA", "NVIDIA");
            assert!(det_closed.contains("NVDA") && det_closed.contains("NVIDIA"));
            assert!(lang.detail_trading_day_tag("04/08").contains("04/08"));
            let det_footer = lang.detail_footer_source("Yahoo", "09:30:00");
            assert!(det_footer.contains("Yahoo") && det_footer.contains("09:30:00"));

            for code in codes {
                assert!(
                    !lang.currency_name(code).is_empty(),
                    "missing currency_name({code}) for {lang:?}"
                );
            }
            assert_eq!(lang.currency_name("ZZZ"), "");
            assert!(!lang.fx_pair_name("USD", "TWD").is_empty());
            assert_eq!(lang.fx_pair_name("XXX", "YYY"), "XXX / YYY");

            assert_eq!(
                lang.about_version_label("1.6.1", true, false),
                "Stock TW v1.6.1 (Store)"
            );
            assert_eq!(
                lang.about_version_label("1.6.1", true, true),
                "v1.6.1-dev (Store)"
            );
            assert_eq!(
                lang.about_version_label("1.6.1", false, false),
                "Stock TW v1.6.1 (GitHub)"
            );
            assert_eq!(
                lang.about_version_label("1.6.1", false, true),
                "v1.6.1-dev (GitHub)"
            );

            let del_pos = lang.confirm_delete_stock_msg("2330", "台積電", true);
            assert!(del_pos.contains("2330") && del_pos.contains("台積電"));
            let del_no_pos = lang.confirm_delete_stock_msg("NVDA", "NVDA", false);
            assert!(del_no_pos.contains("NVDA") && !del_no_pos.contains("(NVDA)"));
            let del_empty_name = lang.confirm_delete_stock_msg("AAPL", "", false);
            assert!(del_empty_name.contains("AAPL"));
            assert!(lang.confirm_delete_fx_msg("USD/TWD").contains("USD/TWD"));
        }
    }

    #[test]
    fn all_quote_update_save_errors_and_resolve_lang_covered() {
        let all_quote_kinds = [
            (QuoteErrorKind::TwConnectionFailed, true),
            (QuoteErrorKind::NetworkTimeout, true),
            (QuoteErrorKind::NetworkConnect, true),
            (QuoteErrorKind::HttpStatus(408), true),
            (QuoteErrorKind::HttpStatus(429), true),
            (QuoteErrorKind::HttpStatus(500), true),
            (QuoteErrorKind::HttpStatus(599), true),
            (QuoteErrorKind::HttpStatus(404), false),
            (QuoteErrorKind::InvalidResponse, false),
            (QuoteErrorKind::QuoteNotFound, false),
            (QuoteErrorKind::NoCurrentPrice, false),
            (QuoteErrorKind::NoIntradayData, false),
            (QuoteErrorKind::InvalidSymbol, false),
            (QuoteErrorKind::InvalidFxPair, false),
            (QuoteErrorKind::SearchConnect, true),
            (QuoteErrorKind::SearchParse, false),
        ];

        for (kind, expect_net) in all_quote_kinds {
            let qe = QuoteError::new(kind);
            assert_eq!(qe.is_network_error(), expect_net, "kind={kind:?}");
            for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
                let s = qe.summary(lang);
                assert!(!s.trim().is_empty());
                // 無 prefix 時，英文摘要首字必須大寫
                if lang == Lang::En {
                    let first = s.chars().next().unwrap();
                    assert!(
                        !first.is_ascii_lowercase(),
                        "English summary without prefix must be capitalized: {s}"
                    );
                }
                // detail 為 None 時 diagnostic 須等於 summary（不附帶技術詳情標題）
                assert_eq!(qe.diagnostic(lang), s);
                let qe_blank_det = QuoteError::new(kind).with_detail("   ");
                assert_eq!(qe_blank_det.diagnostic(lang), s);
            }
        }

        let all_update_errors = [
            UpdateError::Timeout,
            UpdateError::Network,
            UpdateError::HttpStatus(502),
            UpdateError::InvalidResponse,
        ];
        let all_save_errors = [
            SaveError::RefuseOverwriteUnbacked,
            SaveError::SerializeFailed("json".into()),
            SaveError::InputTooLarge,
            SaveError::DpapiFailed,
            SaveError::CreateDirFailed("perm".into()),
            SaveError::WriteTempFailed("io".into()),
            SaveError::RenameFailed("lock".into()),
            SaveError::TargetNotFound,
        ];
        for lang in [Lang::ZhTw, Lang::ZhCn, Lang::En, Lang::Ja] {
            for ue in &all_update_errors {
                assert!(!ue.summary(lang).trim().is_empty());
            }
            for se in &all_save_errors {
                assert!(!se.describe(lang).trim().is_empty());
            }
        }

        assert_eq!(resolve_lang(LanguageSetting::Auto), detect_os_lang());
        assert_eq!(resolve_lang(LanguageSetting::ZhTw), Lang::ZhTw);
        assert_eq!(resolve_lang(LanguageSetting::ZhCn), Lang::ZhCn);
        assert_eq!(resolve_lang(LanguageSetting::En), Lang::En);
        assert_eq!(resolve_lang(LanguageSetting::Ja), Lang::Ja);
    }
}
