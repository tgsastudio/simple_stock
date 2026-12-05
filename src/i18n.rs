//! 多語系模組（繁體中文 / 简体中文 / English / 日本語）
//! 預設呼叫 Windows 原生 `GetUserDefaultUILanguage()` 自動跟隨作業系統語言；
//! 若系統語系不在支援清單內，預設使用英文（English）。

use crate::config::{ColorScheme, LanguageSetting, RefreshMode};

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
        match self {
            Lang::ZhTw => "標準",
            Lang::ZhCn => "标准",
            Lang::En => "Std",
            Lang::Ja => "標準",
        }
    }
    pub fn mode_floating(self) -> &'static str {
        match self {
            Lang::ZhTw => "浮動",
            Lang::ZhCn => "浮动",
            Lang::En => "Float",
            Lang::Ja => "浮動",
        }
    }

    pub fn btn_top_settings(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定",
            Lang::ZhCn => "设置",
            Lang::En => "Set",
            Lang::Ja => "設定",
        }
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

    #[allow(dead_code)]
    pub fn filter_all(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "全部",
            Lang::En => "All",
            Lang::Ja => "全て",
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
        match self {
            Lang::ZhTw => "匯率",
            Lang::ZhCn => "汇率",
            Lang::En => "FX",
            Lang::Ja => "為替",
        }
    }

    pub fn empty_watchlist(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚未設定自選股，請點擊右上角 ＋ 新增",
            Lang::ZhCn => "尚未设置自选股，请点击右上角 ＋ 新增",
            Lang::En => "Watchlist is empty. Click ＋ to add stocks.",
            Lang::Ja => "ウォッチリストが空です。右上の ＋ から追加してください。",
        }
    }

    pub fn prev_close(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "昨收：",
            Lang::En => "Prev Close: ",
            Lang::Ja => "前日終値：",
        }
    }
    pub fn open_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤：",
            Lang::ZhCn => "开盘：",
            Lang::En => "Open: ",
            Lang::Ja => "始値：",
        }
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
        match self {
            Lang::ZhTw => format!("來源：{src} ・ 更新：{time}"),
            Lang::ZhCn => format!("来源：{src} ・ 更新：{time}"),
            Lang::En => format!("Source: {src} ・ Updated: {time}"),
            Lang::Ja => format!("提供：{src} ・ 更新：{time}"),
        }
    }

    pub fn ctx_pin_top(self) -> &'static str {
        match self {
            Lang::ZhTw => "移至最頂",
            Lang::ZhCn => "移至顶部",
            Lang::En => "Move to Top",
            Lang::Ja => "一番上へ移動",
        }
    }
    pub fn ctx_move_up(self) -> &'static str {
        match self {
            Lang::ZhTw => "↑ 上移一格",
            Lang::ZhCn => "↑ 上移一格",
            Lang::En => "↑ Move Up",
            Lang::Ja => "↑ 上へ移動",
        }
    }
    pub fn ctx_move_down(self) -> &'static str {
        match self {
            Lang::ZhTw => "↓ 下移一格",
            Lang::ZhCn => "↓ 下移一格",
            Lang::En => "↓ Move Down",
            Lang::Ja => "↓ 下へ移動",
        }
    }
    pub fn ctx_delete(self) -> &'static str {
        match self {
            Lang::ZhTw => "移除自選股",
            Lang::ZhCn => "移除自选股",
            Lang::En => "Remove",
            Lang::Ja => "リストから削除",
        }
    }

    pub fn add_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增自選股",
            Lang::ZhCn => "新增自选股",
            Lang::En => "Add Stock",
            Lang::Ja => "銘柄を追加",
        }
    }
    pub fn add_prompt(self) -> &'static str {
        match self {
            Lang::ZhTw => "輸入台股代碼 (如 2330, 0050) 或美股代碼 (如 AAPL, NVDA)：",
            Lang::ZhCn => "输入台股代码 (如 2330, 0050) 或美股代码 (如 AAPL, NVDA)：",
            Lang::En => "Enter TW code (e.g. 2330, 0050) or US ticker (e.g. AAPL, NVDA):",
            Lang::Ja => "台湾株コード (例: 2330) または米国株ティッカー (例: AAPL, NVDA):",
        }
    }
    pub fn btn_search(self) -> &'static str {
        match self {
            Lang::ZhTw => "線上搜尋",
            Lang::ZhCn => "在线搜索",
            Lang::En => "Search",
            Lang::Ja => "オンライン検索",
        }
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
        match self {
            Lang::ZhTw => "直接加入自選股",
            Lang::ZhCn => "直接加入自选股",
            Lang::En => "Add to Watchlist",
            Lang::Ja => "リストに追加",
        }
    }
    pub fn searching(self) -> &'static str {
        match self {
            Lang::ZhTw => "搜尋中...",
            Lang::ZhCn => "搜索中...",
            Lang::En => "Searching...",
            Lang::Ja => "検索中...",
        }
    }
    pub fn search_no_results(self) -> &'static str {
        match self {
            Lang::ZhTw => "查無符合結果",
            Lang::ZhCn => "未找到匹配结果",
            Lang::En => "No results",
            Lang::Ja => "該当する結果がありません",
        }
    }
    pub fn search_results_header(self) -> &'static str {
        match self {
            Lang::ZhTw => "線上搜尋結果（單擊帶入、雙擊直接加入）：",
            Lang::ZhCn => "在线搜索结果（单击带入、双击直接加入）：",
            Lang::En => "Search results (click to fill, double-click to add):",
            Lang::Ja => "検索結果（クリックで入力、ダブルクリックで追加）：",
        }
    }

    pub fn settings_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定",
            Lang::ZhCn => "设置",
            Lang::En => "Settings",
            Lang::Ja => "設定",
        }
    }
    pub fn sec_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw => "刷新頻率與省電",
            Lang::ZhCn => "刷新频率与省电",
            Lang::En => "Refresh & Power",
            Lang::Ja => "更新間隔・省電力",
        }
    }
    pub fn chk_smart_hours(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤時段感知（休市自動停止輪詢）",
            Lang::ZhCn => "开盘时段感知（休市自动停止轮询）",
            Lang::En => "Market-hours aware (pause when closed)",
            Lang::Ja => "取引時間連動（休場時は自動停止）",
        }
    }
    pub fn chk_pause_min(self) -> &'static str {
        match self {
            Lang::ZhTw => "視窗最小化時暫停刷新",
            Lang::ZhCn => "窗口最小化时暂停刷新",
            Lang::En => "Pause refresh when minimized",
            Lang::Ja => "最小化時に更新を一時停止",
        }
    }
    pub fn chk_us_ext(self) -> &'static str {
        match self {
            Lang::ZhTw => "包含美股盤前/盤後時段",
            Lang::ZhCn => "包含美股盘前/盘后时段",
            Lang::En => "Include US pre/post-market hours",
            Lang::Ja => "米国株の時間外取引を含む",
        }
    }
    pub fn label_language(self) -> &'static str {
        match self {
            Lang::ZhTw => "介面語言",
            Lang::ZhCn => "界面语言",
            Lang::En => "Language",
            Lang::Ja => "表示言語",
        }
    }
    pub fn label_color_scheme(self) -> &'static str {
        match self {
            Lang::ZhTw => "漲跌配色",
            Lang::ZhCn => "涨跌配色",
            Lang::En => "Color Scheme",
            Lang::Ja => "騰落カラー",
        }
    }
    pub fn slider_opacity(self) -> &'static str {
        match self {
            Lang::ZhTw => "浮動模式透明度",
            Lang::ZhCn => "浮动模式透明度",
            Lang::En => "Floating Opacity",
            Lang::Ja => "浮動モード透明度",
        }
    }
    pub fn chk_dark(self) -> &'static str {
        match self {
            Lang::ZhTw => "深色主題",
            Lang::ZhCn => "深色主题",
            Lang::En => "Dark Theme",
            Lang::Ja => "ダークテーマ",
        }
    }
    pub fn label_loss_alert(self) -> &'static str {
        match self {
            Lang::ZhTw => "虧損警示門檻",
            Lang::ZhCn => "亏损警示阈值",
            Lang::En => "Loss Alert (%)",
            Lang::Ja => "損失警告閾値",
        }
    }
    pub fn loss_alert_hint(self) -> &'static str {
        match self {
            Lang::ZhTw => "%  (0 = 關閉)",
            Lang::ZhCn => "%  (0 = 关闭)",
            Lang::En => "%  (0 = Off)",
            Lang::Ja => "%  (0 = オフ)",
        }
    }
    pub fn chk_always_on_top(self) -> &'static str {
        match self {
            Lang::ZhTw => "視窗置頂 (Always on Top)",
            Lang::ZhCn => "窗口置顶 (Always on Top)",
            Lang::En => "Always on Top",
            Lang::Ja => "常に最前面に表示",
        }
    }
    pub fn chk_autostart(self) -> &'static str {
        match self {
            Lang::ZhTw => "隨 Windows 開機自動啟動",
            Lang::ZhCn => "随 Windows 开机自动启动",
            Lang::En => "Launch automatically on Windows startup",
            Lang::Ja => "Windows 起動時に自動起動する",
        }
    }
    pub fn autostart_failed(self) -> &'static str {
        match self {
            Lang::ZhTw => "無法更新 Windows 開機自動啟動設定（登錄檔寫入失敗，可能受系統原則限制）。",
            Lang::ZhCn => "无法更新 Windows 开机自动启动设置（注册表写入失败，可能受系统策略限制）。",
            Lang::En => "Failed to update the Windows startup setting (registry write failed; it may be restricted by system policy).",
            Lang::Ja => "Windows 起動時の自動起動設定を更新できませんでした（レジストリ書き込み失敗。ポリシーで制限されている可能性があります）。",
        }
    }
    pub fn autostart_unsupported(self) -> &'static str {
        match self {
            Lang::ZhTw => "隨 Windows 開機自動啟動（Microsoft Store 版請至 Windows 設定 > 應用程式 > 啟動 開啟）",
            Lang::ZhCn => "随 Windows 开机自动启动（Microsoft Store 版请在 Windows 设置 > 应用 > 启动 中开启）",
            Lang::En => "Launch on Windows startup (Store version: use Windows Settings > Apps > Startup)",
            Lang::Ja => "Windows 起動時に自動起動（Store 版は 設定 > アプリ > スタートアップ で変更）",
        }
    }
    pub fn tab_general(self) -> &'static str {
        match self {
            Lang::ZhTw => "一般",
            Lang::ZhCn => "常规",
            Lang::En => "General",
            Lang::Ja => "一般",
        }
    }
    pub fn tab_appearance(self) -> &'static str {
        match self {
            Lang::ZhTw => "外觀",
            Lang::ZhCn => "外观",
            Lang::En => "Appearance",
            Lang::Ja => "外観",
        }
    }
    pub fn tab_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw => "刷新",
            Lang::ZhCn => "刷新",
            Lang::En => "Refresh",
            Lang::Ja => "更新",
        }
    }
    pub fn tab_about(self) -> &'static str {
        match self {
            Lang::ZhTw => "關於",
            Lang::ZhCn => "关于",
            Lang::En => "About",
            Lang::Ja => "情報",
        }
    }
    pub fn config_file_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定檔：",
            Lang::ZhCn => "配置文件：",
            Lang::En => "Config: ",
            Lang::Ja => "設定ファイル：",
        }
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
        match self {
            Lang::ZhTw => "休市待機中 (省電暫停)",
            Lang::ZhCn => "休市待机中 (省电暂停)",
            Lang::En => "Market closed (eco standby)",
            Lang::Ja => "休場中（省電力待機）",
        }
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
            LanguageSetting::Auto => match self {
                Lang::ZhTw => "跟隨作業系統 (Auto)",
                Lang::ZhCn => "跟随操作系统 (Auto)",
                Lang::En => "Follow System (Auto)",
                Lang::Ja => "システム言語 (Auto)",
            },
            LanguageSetting::ZhTw => "繁體中文",
            LanguageSetting::ZhCn => "简体中文",
            LanguageSetting::En => "English",
            LanguageSetting::Ja => "日本語",
        }
    }

    // 持股與收益相關標籤
    pub fn ctx_edit_position(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股 (持有量/成本)",
            Lang::ZhCn => "编辑持股 (持有量/成本)",
            Lang::En => "Edit Position (Qty/Cost)",
            Lang::Ja => "保有数を編集 (数量/取得単価)",
        }
    }
    pub fn btn_edit_pos_short(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持股",
            Lang::En => "Pos",
            Lang::Ja => "保有",
        }
    }
    pub fn edit_pos_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股",
            Lang::ZhCn => "编辑持股",
            Lang::En => "Edit Position",
            Lang::Ja => "保有情報を編集",
        }
    }
    pub fn label_shares(self) -> &'static str {
        match self {
            Lang::ZhTw => "持有數量：",
            Lang::ZhCn => "持有数量：",
            Lang::En => "Shares:",
            Lang::Ja => "保有数量：",
        }
    }
    pub fn label_avg_cost(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持有成本：",
            Lang::En => "Avg Cost:",
            Lang::Ja => "取得単価：",
        }
    }
    pub fn label_cost_basis(self) -> &'static str {
        match self {
            Lang::ZhTw => "總成本：",
            Lang::ZhCn => "总成本：",
            Lang::En => "Cost Basis: ",
            Lang::Ja => "取得総額：",
        }
    }
    pub fn label_market_value(self) -> &'static str {
        match self {
            Lang::ZhTw => "總市值：",
            Lang::ZhCn => "总市值：",
            Lang::En => "Market Value: ",
            Lang::Ja => "評価額：",
        }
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
        match self {
            Lang::ZhTw => "總收益",
            Lang::ZhCn => "总收益",
            Lang::En => "Total P&L",
            Lang::Ja => "合計損益",
        }
    }
    pub fn btn_save(self) -> &'static str {
        match self {
            Lang::ZhTw => "儲存",
            Lang::ZhCn => "保存",
            Lang::En => "Save",
            Lang::Ja => "保存",
        }
    }
    pub fn btn_cancel(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "取消",
            Lang::En => "Cancel",
            Lang::Ja => "キャンセル",
        }
    }
    pub fn btn_close(self) -> &'static str {
        match self {
            Lang::ZhTw => "關閉",
            Lang::ZhCn => "关闭",
            Lang::En => "Close",
            Lang::Ja => "閉じる",
        }
    }
    pub fn btn_clear_pos(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "清除持股",
            Lang::En => "Clear",
            Lang::Ja => "クリア",
        }
    }
    pub fn dpapi_encrypted_note(self) -> &'static str {
        match self {
            Lang::ZhTw => "🔒 資料已透過 Windows DPAPI 加密儲存，防止其他程式讀取",
            Lang::ZhCn => "🔒 数据已通过 Windows DPAPI 加密保存，防止其他程序读取",
            Lang::En => "🔒 Data encrypted via Windows DPAPI to prevent unauthorized access",
            Lang::Ja => "🔒 データは Windows DPAPI で暗号化保存され、他アプリから保護されます",
        }
    }
    pub fn about_author_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "作者的話",
            Lang::ZhCn => "作者的话",
            Lang::En => "Author's Note",
            Lang::Ja => "開発者より",
        }
    }
    pub fn about_author_body(self) -> &'static str {
        match self {
            Lang::ZhTw => "本人是資深工程師也是股市小蝦米，沒有頻繁交易需求但會不時想要看盤，覺得一般券商網站要登入很麻煩，財金網站又充滿了推銷廣告，故開發了這個軟體，也完全開源給大家使用。除了持續完善功能，也花了很多精力針對 RAM、CPU、Network 的使用優化。",
            Lang::ZhCn => "本人是资深工程师也是股市小散户，没有频繁交易需求但会不时想要看盘，觉得一般券商网站要登录很麻烦，财金网站又充满了推销广告，故开发了这个软件，也完全开源给大家使用。除了持续完善功能，也花了很多精力针对 RAM、CPU、Network 的使用优化。",
            Lang::En => "I'm a senior software engineer and a casual retail investor. I don't trade frequently, I just like checking the market from time to time. Logging into brokerage sites felt tedious and finance portals are packed with ads, so I built this app and made it completely open source. Beyond adding features, I've put significant effort into optimizing RAM, CPU, and network usage.",
            Lang::Ja => "本職はシニアエンジニア兼、ささやかな個人投資家です。頻繁な売買はしないものの時折相場を確認したく、証券会社のサイトはログインが面倒で金融サイトは広告だらけだったため本ソフトを開発し、完全オープンソースで公開しました。機能改善に加え、RAM・CPU・ネットワーク負荷の最適化にも注力しています。",
        }
    }
    pub fn about_faq_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "常見問題（可捲動）",
            Lang::ZhCn => "常见问题（可滚动）",
            Lang::En => "FAQ (Scrollable)",
            Lang::Ja => "よくある質問（スクロール可）",
        }
    }
    pub fn about_faq_body(self) -> &'static str {
        match self {
            Lang::ZhTw => "Q: 為何數字不能「即時更新」，而是「定時更新」？\r\nA: 各位看到數字閃爍的即時更新機制，背後代表著「電腦資源的消耗」，而我們一般人看盤其實定時刷新就很足夠了。本軟體主打的就是輕量無負擔，筆電在外也省電。\r\n\r\nQ: GitHub 版與 Microsoft Store 版本有何差異？\r\nA: 通常 GitHub 可以獲得更快的軟體新功能與除錯更新；而 Microsoft Store 會是穩定版本更新。您可以依照您的需求，透過不同管道來安裝。\r\n\r\nQ: 軟體真的沒有收集個人資訊嗎？\r\nA: 自選股與持股都是您自行輸入與設定，沒有要求登入帳號，故您實際證券帳戶沒有洩漏或被駭的可能。軟體也「不上傳任何用戶端資料」。\r\n\r\nQ: 儲存的資料安全嗎？\r\nA: 本軟體的相關資料都是存在您本機（沒有上傳雲端），採用 DPAPI 加密技術綁定您的電腦，即便其他人取得了您的設定檔，也無法解密讀取（但如果您的電腦被駭客控制就另當別論了）。\r\n\r\nQ: 這個軟體可靠嗎？會收費嗎？\r\nA: 本軟體完全開源，可透過 GitHub 看到公開原始碼，同時我花了不少時間在效能與可靠性優化，開源無營利，大家可以放心使用。",
            Lang::ZhCn => "Q: 为何数字不能「即时更新」，而是「定时更新」？\r\nA: 各位看到数字闪烁的即时更新机制，背后代表着「电脑资源的消耗」，而我们一般人看盘其实定时刷新就很足够了。本软件主打的就是轻量无负担，笔记本在外也省电。\r\n\r\nQ: GitHub 版与 Microsoft Store 版本有何差异？\r\nA: 通常 GitHub 可以获得更快的软件新功能与除错更新；而 Microsoft Store 会是稳定版本更新。您可以依照您的需求，通过不同渠道来安装。\r\n\r\nQ: 软件真的没有收集个人信息吗？\r\nA: 自选股与持股都是您自行输入与设置，没有要求登录账号，故您实际证券账户没有泄漏或被黑的可能。软件也「不上传任何客户端数据」。\r\n\r\nQ: 保存的数据安全吗？\r\nA: 本软件的相关数据都是存在您本地（没有上传云端），采用 DPAPI 加密技术绑定您的电脑，即便其他人取得了您的配置文件，也无法解密读取（但如果您的电脑被黑客控制就另当别论了）。\r\n\r\nQ: 这个软件可靠吗？会收费吗？\r\nA: 本软件完全开源，可通过 GitHub 看到公开源代码，同时我花了不少时间在性能与可靠性优化，开源无营利，大家可以放心使用。",
            Lang::En => "Q: Why does it use scheduled updates instead of real-time ticking?\r\nA: Flashing real-time numbers consume extra CPU and battery in the background. For casual market checking, periodic refresh is plenty. This app focuses on being ultra-lightweight and battery-friendly on laptops.\r\n\r\nQ: What is the difference between the GitHub and Microsoft Store versions?\r\nA: The GitHub release receives new features and bug fixes faster, while the Microsoft Store version focuses on stable release updates. You can choose whichever channel best fits your needs.\r\n\r\nQ: Does the app really collect zero personal data?\r\nA: Your watchlist and holdings are entered and configured solely by you without any account login, so your real brokerage credentials are never at risk. The app never uploads any client data.\r\n\r\nQ: Is my saved data secure?\r\nA: All data is stored locally (never in the cloud) and encrypted with Windows DPAPI bound to your machine. Even if someone obtains your config file, it cannot be decrypted elsewhere (unless your PC itself is compromised).\r\n\r\nQ: Is this software trustworthy and free?\r\nA: It is completely open source on GitHub so anyone can inspect the code. A lot of care went into performance and reliability, with zero monetization—feel free to use it with confidence.",
            Lang::Ja => "Q: なぜリアルタイム更新ではなく定時更新なのですか？\r\nA: 数値が点滅し続けるリアルタイム更新は裏で CPU と電力を消費します。普段の相場確認には定時更新で十分であり、本ソフトは軽量さとノート PC での省電力性を重視しています。\r\n\r\nQ: GitHub 版と Microsoft Store 版の違いは何ですか？\r\nA: 通常、GitHub 版では新機能や不具合修正をより早く受け取ることができ、Microsoft Store 版では安定版のアップデートが配信されます。ご希望に合わせてお好きな配布元からインストールできます。\r\n\r\nQ: 本当に個人情報を収集していませんか？\r\nA: ウォッチリストや保有情報はすべてご自身で入力・設定し、証券口座のログインも不要なため情報漏洩の心配はありません。クライアントデータの外部送信も一切行いません。\r\n\r\nQ: 保存されたデータは安全ですか？\r\nA: 関連データはすべてローカルに保存され（クラウド送信なし）、PC に紐づく Windows DPAPI で暗号化されます。他人が設定ファイルを入手しても復号できません（PC 自体が乗っ取られた場合を除く）。\r\n\r\nQ: 信頼性や料金はどうなっていますか？\r\nA: GitHub でソースコードを完全公開しており、性能と信頼性の最適化にも力を入れています。非営利のオープンソースですので安心してお使いください。",
        }
    }
    pub fn btn_check_update(self) -> &'static str {
        match self {
            Lang::ZhTw => "檢查更新",
            Lang::ZhCn => "检查更新",
            Lang::En => "Check Updates",
            Lang::Ja => "更新を確認",
        }
    }
    pub fn btn_go_website(self) -> &'static str {
        match self {
            Lang::ZhTw => "前往網站",
            Lang::ZhCn => "前往网站",
            Lang::En => "Website",
            Lang::Ja => "サイトへ",
        }
    }
    pub fn btn_report_issue(self) -> &'static str {
        match self {
            Lang::ZhTw => "問題回報",
            Lang::ZhCn => "问题反馈",
            Lang::En => "Report Issue",
            Lang::Ja => "不具合報告",
        }
    }
    pub fn store_update_note(self) -> &'static str {
        match self {
            Lang::ZhTw => "更新由 Microsoft Store 自動管理，可點擊按鈕前往確認",
            Lang::ZhCn => "更新由 Microsoft Store 自动管理，可点击按钮前往确认",
            Lang::En => "Updates are managed by Microsoft Store; click to check",
            Lang::Ja => "更新は Microsoft Store で自動管理されます（クリックで確認）",
        }
    }
    pub fn update_checking(self) -> &'static str {
        match self {
            Lang::ZhTw => "正在檢查 GitHub 最新版本...",
            Lang::ZhCn => "正在检查 GitHub 最新版本...",
            Lang::En => "Checking GitHub releases...",
            Lang::Ja => "GitHub の最新版を確認中...",
        }
    }
    pub fn update_up_to_date(self, ver: &str) -> String {
        match self {
            Lang::ZhTw => format!("目前已是最新版本 (v{ver})"),
            Lang::ZhCn => format!("当前已是最新版本 (v{ver})"),
            Lang::En => format!("Up to date (v{ver})"),
            Lang::Ja => format!("最新バージョンです (v{ver})"),
        }
    }
    pub fn update_available(self, ver: &str) -> String {
        match self {
            Lang::ZhTw => format!("發現新版本 v{ver}！"),
            Lang::ZhCn => format!("发现新版本 v{ver}！"),
            Lang::En => format!("New version v{ver} available!"),
            Lang::Ja => format!("新しいバージョン v{ver} があります！"),
        }
    }
    pub fn btn_download_update(self) -> &'static str {
        match self {
            Lang::ZhTw => "前往下載",
            Lang::ZhCn => "前往下载",
            Lang::En => "Download",
            Lang::Ja => "ダウンロード",
        }
    }
    pub fn update_failed(self, err: &str) -> String {
        match self {
            Lang::ZhTw => format!("檢查更新失敗：{err}"),
            Lang::ZhCn => format!("检查更新失败：{err}"),
            Lang::En => format!("Update check failed: {err}"),
            Lang::Ja => format!("更新確認に失敗：{err}"),
        }
    }
    pub fn update_prompt_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "發現新版本",
            Lang::ZhCn => "发现新版本",
            Lang::En => "Update Available",
            Lang::Ja => "アップデートのお知らせ",
        }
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
        match self {
            Lang::ZhTw => format!("{sym} {name} — 個股詳情與當日走勢"),
            Lang::ZhCn => format!("{sym} {name} — 个股详情与当日走势"),
            Lang::En => format!("{sym} {name} — Stock Detail & Intraday"),
            Lang::Ja => format!("{sym} {name} — 銘柄詳細・日中足"),
        }
    }

    pub fn detail_window_title_closed(self, sym: &str, name: &str) -> String {
        match self {
            Lang::ZhTw => format!("{sym} {name} — 個股詳情與最近交易日走勢"),
            Lang::ZhCn => format!("{sym} {name} — 个股详情与最近交易日走势"),
            Lang::En => format!("{sym} {name} — Stock Detail & Last Session"),
            Lang::Ja => format!("{sym} {name} — 銘柄詳細・直近取引日"),
        }
    }

    pub fn market_open_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "開市中",
            Lang::ZhCn => "开市中",
            Lang::En => "Market Open",
            Lang::Ja => "取引中",
        }
    }

    pub fn market_closed_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "已休市",
            Lang::ZhCn => "已休市",
            Lang::En => "Closed",
            Lang::Ja => "休場",
        }
    }

    pub fn market_extended_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "盤前/盤後",
            Lang::ZhCn => "盘前/盘后",
            Lang::En => "Pre/Post",
            Lang::Ja => "時間外",
        }
    }

    pub fn btn_web_link(self) -> &'static str {
        match self {
            Lang::ZhTw => "網頁 ↗",
            Lang::ZhCn => "网页 ↗",
            Lang::En => "Web ↗",
            Lang::Ja => "Web ↗",
        }
    }

    pub fn btn_refresh_icon(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "刷",
            Lang::En => "↻",
            Lang::Ja => "更",
        }
    }

    pub fn chart_loading(self) -> &'static str {
        match self {
            Lang::ZhTw => "正在載入當日走勢...",
            Lang::ZhCn => "正在加载当日走势...",
            Lang::En => "Loading intraday chart...",
            Lang::Ja => "日中チャート読込中...",
        }
    }

    pub fn chart_no_data(self) -> &'static str {
        match self {
            Lang::ZhTw => "暫無當日分時資料",
            Lang::ZhCn => "暂无当日分时数据",
            Lang::En => "No intraday data available",
            Lang::Ja => "日中データがありません",
        }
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

    pub fn crosshair_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "現價",
            Lang::ZhCn => "现价",
            Lang::En => "Price",
            Lang::Ja => "現在値",
        }
    }

    pub fn crosshair_change(self) -> &'static str {
        match self {
            Lang::ZhTw => "漲跌",
            Lang::ZhCn => "涨跌",
            Lang::En => "Chg",
            Lang::Ja => "前日比",
        }
    }

    pub fn crosshair_vol(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "量",
            Lang::En => "Vol",
            Lang::Ja => "出来高",
        }
    }

    pub fn detail_market_card(self) -> &'static str {
        match self {
            Lang::ZhTw => "當日行情",
            Lang::ZhCn => "当日行情",
            Lang::En => "Day Summary",
            Lang::Ja => "本日相場",
        }
    }

    pub fn detail_market_card_closed(self) -> &'static str {
        match self {
            Lang::ZhTw => "收盤行情",
            Lang::ZhCn => "收盘行情",
            Lang::En => "Closing Summary",
            Lang::Ja => "終値サマリー",
        }
    }

    pub fn detail_prev_trading_day_tag(self) -> &'static str {
        match self {
            Lang::ZhTw => "（前交易日）",
            Lang::ZhCn => "（前交易日）",
            Lang::En => "(Prev. Trading Day)",
            Lang::Ja => "（前営業日）",
        }
    }

    pub fn detail_position_card(self) -> &'static str {
        match self {
            Lang::ZhTw => "持股與損益",
            Lang::ZhCn => "持股与损益",
            Lang::En => "Position & P&L",
            Lang::Ja => "保有・損益",
        }
    }

    pub fn lbl_open_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤價",
            Lang::ZhCn => "开盘价",
            Lang::En => "Open",
            Lang::Ja => "始値",
        }
    }

    pub fn lbl_prev_close_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "昨收價",
            Lang::ZhCn => "昨收价",
            Lang::En => "Prev Close",
            Lang::Ja => "前日終値",
        }
    }

    pub fn lbl_high_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "最高價",
            Lang::ZhCn => "最高价",
            Lang::En => "High",
            Lang::Ja => "高値",
        }
    }

    pub fn lbl_low_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "最低價",
            Lang::ZhCn => "最低价",
            Lang::En => "Low",
            Lang::Ja => "安値",
        }
    }

    pub fn lbl_amplitude(self) -> &'static str {
        match self {
            Lang::ZhTw => "當日振幅",
            Lang::ZhCn => "当日振幅",
            Lang::En => "Range",
            Lang::Ja => "値幅率",
        }
    }

    pub fn lbl_shares(self) -> &'static str {
        match self {
            Lang::ZhTw => "持有股數",
            Lang::ZhCn => "持有股数",
            Lang::En => "Shares",
            Lang::Ja => "保有株数",
        }
    }

    pub fn lbl_avg_cost(self) -> &'static str {
        match self {
            Lang::ZhTw => "平均成本",
            Lang::ZhCn => "平均成本",
            Lang::En => "Avg Cost",
            Lang::Ja => "取得単価",
        }
    }

    pub fn lbl_total_cost(self) -> &'static str {
        match self {
            Lang::ZhTw => "總投入成本",
            Lang::ZhCn => "总投入成本",
            Lang::En => "Cost Basis",
            Lang::Ja => "取得総額",
        }
    }

    pub fn lbl_market_value(self) -> &'static str {
        match self {
            Lang::ZhTw => "目前市值",
            Lang::ZhCn => "目前市值",
            Lang::En => "Market Value",
            Lang::Ja => "評価額",
        }
    }

    pub fn lbl_unrealized_pnl(self) -> &'static str {
        match self {
            Lang::ZhTw => "未實現損益",
            Lang::ZhCn => "未实现损益",
            Lang::En => "Unrealized P&L",
            Lang::Ja => "評価損益",
        }
    }

    pub fn lbl_return_pct(self) -> &'static str {
        match self {
            Lang::ZhTw => "報酬率",
            Lang::ZhCn => "报酬率",
            Lang::En => "Return %",
            Lang::Ja => "損益率",
        }
    }

    pub fn btn_edit_position(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股",
            Lang::ZhCn => "编辑持股",
            Lang::En => "Edit Pos",
            Lang::Ja => "保有編集",
        }
    }

    pub fn no_position_hint(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚未設定持股成本（點擊右上角「編輯持股」設定）",
            Lang::ZhCn => "尚未设置持股成本（点击右上角「编辑持股」设置）",
            Lang::En => "No position set (click \"Edit Pos\" to configure)",
            Lang::Ja => "保有情報が未設定です（「保有編集」から設定）",
        }
    }

    pub fn detail_footer_source(self, source: &str, updated: &str) -> String {
        match self {
            Lang::ZhTw => format!("資料來源：{source}（當日分時）  •  最後更新 {updated}"),
            Lang::ZhCn => format!("数据来源：{source}（当日分时）  •  最后更新 {updated}"),
            Lang::En => format!("Source: {source} (Intraday)  •  Updated {updated}"),
            Lang::Ja => format!("データ元: {source}（日中足）  •  更新 {updated}"),
        }
    }

    pub fn esc_to_close(self) -> &'static str {
        match self {
            Lang::ZhTw => "Esc 關閉視窗",
            Lang::ZhCn => "Esc 关闭窗口",
            Lang::En => "Esc to close",
            Lang::Ja => "Esc で閉じる",
        }
    }

    // ------------------------------------------------------------------------
    // 貨幣匯率（FX）相關多語系
    // ------------------------------------------------------------------------
    pub fn empty_fx_watchlist(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚未設定匯率清單，請點擊右上角 ＋ 新增",
            Lang::ZhCn => "尚未设置汇率列表，请点击右上角 ＋ 新增",
            Lang::En => "No currency pairs. Click ＋ to add.",
            Lang::Ja => "通貨ペアがありません。右上の ＋ から追加してください。",
        }
    }

    pub fn fx_converter_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "快速換匯計算機",
            Lang::ZhCn => "快速换汇计算器",
            Lang::En => "Quick FX Converter",
            Lang::Ja => "かんたん為替計算",
        }
    }

    pub fn fx_add_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增貨幣對",
            Lang::ZhCn => "新增货币对",
            Lang::En => "Add Currency Pair",
            Lang::Ja => "通貨ペアを追加",
        }
    }

    pub fn fx_base_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "基準",
            Lang::ZhCn => "基准",
            Lang::En => "From",
            Lang::Ja => "元通貨",
        }
    }

    pub fn fx_quote_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "目標",
            Lang::ZhCn => "目标",
            Lang::En => "To",
            Lang::Ja => "先通貨",
        }
    }

    pub fn fx_swap_btn(self) -> &'static str {
        match self {
            Lang::ZhTw => "⇄ 互換",
            Lang::ZhCn => "⇄ 互换",
            Lang::En => "⇄ Swap",
            Lang::Ja => "⇄ 入替",
        }
    }

    pub fn fx_popular_pairs(self) -> &'static str {
        match self {
            Lang::ZhTw => "常用快速新增",
            Lang::ZhCn => "常用快速新增",
            Lang::En => "Popular Pairs",
            Lang::Ja => "よく使う通貨ペア",
        }
    }

    pub fn fx_spot_short(self) -> &'static str {
        match self {
            Lang::ZhTw => "即時",
            Lang::ZhCn => "实时",
            Lang::En => "Spot",
            Lang::Ja => "実勢",
        }
    }

    pub fn ctx_fx_open_bot_web(self) -> &'static str {
        match self {
            Lang::ZhTw => "開啟台銀官網牌告 ↗",
            Lang::ZhCn => "打开台银官网牌价 ↗",
            Lang::En => "Open Bank of Taiwan Rates ↗",
            Lang::Ja => "台湾銀行レートを開く ↗",
        }
    }

    pub fn fx_err_same_currency(self) -> &'static str {
        match self {
            Lang::ZhTw => "基準與目標幣別不可相同",
            Lang::ZhCn => "基准与目标币种不可相同",
            Lang::En => "Base and quote currencies must differ",
            Lang::Ja => "元通貨と先通貨は異なるものを選択してください",
        }
    }

    pub fn fx_err_duplicate(self) -> &'static str {
        match self {
            Lang::ZhTw => "此貨幣對已在清單中",
            Lang::ZhCn => "此货币对已在列表中",
            Lang::En => "This currency pair is already in your list",
            Lang::Ja => "この通貨ペアは既に追加されています",
        }
    }

    pub fn add_err_duplicate(self) -> &'static str {
        match self {
            Lang::ZhTw => "此股票已在自選股清單中",
            Lang::ZhCn => "此股票已在自选股列表中",
            Lang::En => "This stock is already in your watchlist",
            Lang::Ja => "この銘柄は既にウォッチリストに追加されています",
        }
    }

    pub fn fx_rate_unavailable(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚無即時匯率資料，請稍候或按刷新",
            Lang::ZhCn => "暂无实时汇率数据，请稍候或按刷新",
            Lang::En => "Live rate unavailable yet",
            Lang::Ja => "為替レート未取得です",
        }
    }

    pub fn ctx_fx_convert(self) -> &'static str {
        match self {
            Lang::ZhTw => "快速換匯試算",
            Lang::ZhCn => "快速换汇试算",
            Lang::En => "Quick Convert",
            Lang::Ja => "為替計算",
        }
    }

    pub fn ctx_fx_open_web(self) -> &'static str {
        match self {
            Lang::ZhTw => "開啟網頁走勢",
            Lang::ZhCn => "打开网页走势",
            Lang::En => "Open Web Chart",
            Lang::Ja => "Webチャートを開く",
        }
    }

    pub fn fx_btn_add(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增",
            Lang::ZhCn => "添加",
            Lang::En => "Add",
            Lang::Ja => "追加",
        }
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
}
