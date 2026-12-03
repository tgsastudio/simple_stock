//! 多語系模組（繁體中文 / 简体中文 / English / 日本語 / 한국어 / Español）
//! 預設呼叫 Windows 原生 `GetUserDefaultUILanguage()` 自動跟隨作業系統語言。

use crate::config::{ColorScheme, LanguageSetting, RefreshMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhTw,
    ZhCn,
    En,
    Ja,
    Ko,
    Es,
}

#[cfg(target_os = "windows")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// 偵測作業系統介面語言（繁中 / 簡中 / 日文 / 韓文 / 西班牙文 / 英文）
pub fn detect_os_lang() -> Lang {
    #[cfg(target_os = "windows")]
    {
        let lang_id = unsafe { GetUserDefaultUILanguage() };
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
            0x12 => Lang::Ko,
            0x0A => Lang::Es,
            _ => Lang::En,
        }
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
        LanguageSetting::Ko => Lang::Ko,
        LanguageSetting::Es => Lang::Es,
    }
}

impl Lang {
    pub fn mode_standard(self) -> &'static str {
        match self {
            Lang::ZhTw => "標準",
            Lang::ZhCn => "标准",
            Lang::En => "Std",
            Lang::Ja => "標準",
            Lang::Ko => "표준",
            Lang::Es => "Est",
        }
    }
    pub fn mode_floating(self) -> &'static str {
        match self {
            Lang::ZhTw => "浮動",
            Lang::ZhCn => "浮动",
            Lang::En => "Float",
            Lang::Ja => "浮動",
            Lang::Ko => "플로팅",
            Lang::Es => "Flot",
        }
    }

    pub fn btn_top_settings(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定",
            Lang::ZhCn => "设置",
            Lang::En => "Set",
            Lang::Ja => "設定",
            Lang::Ko => "설정",
            Lang::Es => "Cfg",
        }
    }
    pub fn btn_top_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "刷",
            Lang::En | Lang::Es => "R",
            Lang::Ja => "更",
            Lang::Ko => "새",
        }
    }
    pub fn btn_top_pin(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "頂",
            Lang::En => "Pin",
            Lang::Ja => "固",
            Lang::Ko => "고정",
            Lang::Es => "Fij",
        }
    }

    #[allow(dead_code)]
    pub fn filter_all(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "全部",
            Lang::En => "All",
            Lang::Ja => "全て",
            Lang::Ko => "전체",
            Lang::Es => "Todo",
        }
    }
    pub fn filter_tw(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "台股",
            Lang::En | Lang::Es => "TW",
            Lang::Ja => "台湾",
            Lang::Ko => "대만",
        }
    }
    pub fn filter_us(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "美股",
            Lang::En => "US",
            Lang::Ja => "米国",
            Lang::Ko => "미국",
            Lang::Es => "EEUU",
        }
    }
    pub fn filter_fx(self) -> &'static str {
        match self {
            Lang::ZhTw => "匯率",
            Lang::ZhCn => "汇率",
            Lang::En => "FX",
            Lang::Ja => "為替",
            Lang::Ko => "환율",
            Lang::Es => "FX",
        }
    }

    pub fn empty_watchlist(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚未設定自選股，請點擊右上角 ＋ 新增",
            Lang::ZhCn => "尚未设置自选股，请点击右上角 ＋ 新增",
            Lang::En => "Watchlist is empty. Click ＋ to add stocks.",
            Lang::Ja => "ウォッチリストが空です。右上の ＋ から追加してください。",
            Lang::Ko => "관심 종목이 비어 있습니다. 우측 상단 ＋로 추가하세요.",
            Lang::Es => "Lista vacía. Pulsa ＋ para agregar acciones.",
        }
    }

    pub fn prev_close(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "昨收：",
            Lang::En => "Prev Close: ",
            Lang::Ja => "前日終値：",
            Lang::Ko => "전일종가: ",
            Lang::Es => "Cierre ant.: ",
        }
    }
    pub fn open_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤：",
            Lang::ZhCn => "开盘：",
            Lang::En => "Open: ",
            Lang::Ja => "始値：",
            Lang::Ko => "시가: ",
            Lang::Es => "Apertura: ",
        }
    }
    pub fn high_low(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "最高/最低：",
            Lang::En => "High/Low: ",
            Lang::Ja => "高値/安値：",
            Lang::Ko => "고가/저가: ",
            Lang::Es => "Máx/Mín: ",
        }
    }
    pub fn volume(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "成交量：",
            Lang::En => "Vol: ",
            Lang::Ja => "出来高：",
            Lang::Ko => "거래량: ",
            Lang::Es => "Vol.: ",
        }
    }
    pub fn source_updated(self, src: &str, time: &str) -> String {
        match self {
            Lang::ZhTw => format!("來源：{src} ・ 更新：{time}"),
            Lang::ZhCn => format!("来源：{src} ・ 更新：{time}"),
            Lang::En => format!("Source: {src} ・ Updated: {time}"),
            Lang::Ja => format!("提供：{src} ・ 更新：{time}"),
            Lang::Ko => format!("출처: {src} ・ 업데이트: {time}"),
            Lang::Es => format!("Fuente: {src} ・ Act.: {time}"),
        }
    }

    pub fn ctx_pin_top(self) -> &'static str {
        match self {
            Lang::ZhTw => "移至最頂",
            Lang::ZhCn => "移至顶部",
            Lang::En => "Move to Top",
            Lang::Ja => "一番上へ移動",
            Lang::Ko => "맨 위로 이동",
            Lang::Es => "Mover arriba",
        }
    }
    pub fn ctx_move_up(self) -> &'static str {
        match self {
            Lang::ZhTw => "↑ 上移一格",
            Lang::ZhCn => "↑ 上移一格",
            Lang::En => "↑ Move Up",
            Lang::Ja => "↑ 上へ移動",
            Lang::Ko => "↑ 위로 이동",
            Lang::Es => "↑ Subir",
        }
    }
    pub fn ctx_move_down(self) -> &'static str {
        match self {
            Lang::ZhTw => "↓ 下移一格",
            Lang::ZhCn => "↓ 下移一格",
            Lang::En => "↓ Move Down",
            Lang::Ja => "↓ 下へ移動",
            Lang::Ko => "↓ 아래로 이동",
            Lang::Es => "↓ Bajar",
        }
    }
    pub fn ctx_delete(self) -> &'static str {
        match self {
            Lang::ZhTw => "移除自選股",
            Lang::ZhCn => "移除自选股",
            Lang::En => "Remove",
            Lang::Ja => "リストから削除",
            Lang::Ko => "목록에서 제거",
            Lang::Es => "Eliminar",
        }
    }

    pub fn add_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增自選股",
            Lang::ZhCn => "新增自选股",
            Lang::En => "Add Stock",
            Lang::Ja => "銘柄を追加",
            Lang::Ko => "종목 추가",
            Lang::Es => "Agregar acción",
        }
    }
    pub fn add_prompt(self) -> &'static str {
        match self {
            Lang::ZhTw => "輸入台股代碼 (如 2330, 0050) 或美股代碼 (如 AAPL, NVDA)：",
            Lang::ZhCn => "输入台股代码 (如 2330, 0050) 或美股代码 (如 AAPL, NVDA)：",
            Lang::En => "Enter TW code (e.g. 2330, 0050) or US ticker (e.g. AAPL, NVDA):",
            Lang::Ja => "台湾株コード (例: 2330) または米国株ティッカー (例: AAPL, NVDA):",
            Lang::Ko => "대만 종목코드(예: 2330) 또는 미국 티커(예: AAPL, NVDA) 입력:",
            Lang::Es => "Código TW (ej. 2330) o ticker EEUU (ej. AAPL, NVDA):",
        }
    }
    pub fn btn_search(self) -> &'static str {
        match self {
            Lang::ZhTw => "線上搜尋",
            Lang::ZhCn => "在线搜索",
            Lang::En => "Search",
            Lang::Ja => "オンライン検索",
            Lang::Ko => "온라인 검색",
            Lang::Es => "Buscar",
        }
    }
    pub fn label_market(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "市場：",
            Lang::En => "Market:",
            Lang::Ja => "市場：",
            Lang::Ko => "시장:",
            Lang::Es => "Mercado:",
        }
    }
    pub fn market_tw(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "台股 (TW)",
            Lang::En => "Taiwan (TW)",
            Lang::Ja => "台湾株 (TW)",
            Lang::Ko => "대만 (TW)",
            Lang::Es => "Taiwán (TW)",
        }
    }
    pub fn market_us(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "美股 (US)",
            Lang::En => "US (US)",
            Lang::Ja => "米国株 (US)",
            Lang::Ko => "미국 (US)",
            Lang::Es => "EE.UU. (US)",
        }
    }
    pub fn label_name_short(self) -> &'static str {
        match self {
            Lang::ZhTw => "名稱 (選填)：",
            Lang::ZhCn => "名称 (选填)：",
            Lang::En => "Name (opt):",
            Lang::Ja => "名称 (任意)：",
            Lang::Ko => "이름 (선택):",
            Lang::Es => "Nombre (opc):",
        }
    }
    pub fn btn_add_direct(self) -> &'static str {
        match self {
            Lang::ZhTw => "直接加入自選股",
            Lang::ZhCn => "直接加入自选股",
            Lang::En => "Add to Watchlist",
            Lang::Ja => "リストに追加",
            Lang::Ko => "목록에 추가",
            Lang::Es => "Agregar",
        }
    }
    pub fn searching(self) -> &'static str {
        match self {
            Lang::ZhTw => "搜尋中...",
            Lang::ZhCn => "搜索中...",
            Lang::En => "Searching...",
            Lang::Ja => "検索中...",
            Lang::Ko => "검색 중...",
            Lang::Es => "Buscando...",
        }
    }
    pub fn search_no_results(self) -> &'static str {
        match self {
            Lang::ZhTw => "查無符合結果",
            Lang::ZhCn => "未找到匹配结果",
            Lang::En => "No results",
            Lang::Ja => "該当する結果がありません",
            Lang::Ko => "검색 결과가 없습니다",
            Lang::Es => "Sin resultados",
        }
    }
    pub fn search_results_header(self) -> &'static str {
        match self {
            Lang::ZhTw => "線上搜尋結果（單擊帶入、雙擊直接加入）：",
            Lang::ZhCn => "在线搜索结果（单击带入、双击直接加入）：",
            Lang::En => "Search results (click to fill, double-click to add):",
            Lang::Ja => "検索結果（クリックで入力、ダブルクリックで追加）：",
            Lang::Ko => "검색 결과 (클릭하여 입력, 더블클릭으로 추가):",
            Lang::Es => "Resultados (clic para llenar, doble clic para agregar):",
        }
    }

    pub fn settings_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定",
            Lang::ZhCn => "设置",
            Lang::En => "Settings",
            Lang::Ja => "設定",
            Lang::Ko => "설정",
            Lang::Es => "Configuración",
        }
    }
    pub fn sec_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw => "刷新頻率與省電",
            Lang::ZhCn => "刷新频率与省电",
            Lang::En => "Refresh & Power",
            Lang::Ja => "更新間隔・省電力",
            Lang::Ko => "새로고침 및 절전",
            Lang::Es => "Actualización",
        }
    }
    pub fn chk_smart_hours(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤時段感知（休市自動停止輪詢）",
            Lang::ZhCn => "开盘时段感知（休市自动停止轮询）",
            Lang::En => "Market-hours aware (pause when closed)",
            Lang::Ja => "取引時間連動（休場時は自動停止）",
            Lang::Ko => "장 시간 감지 (휴장 시 자동 일시정지)",
            Lang::Es => "Horario de mercado (pausar al cierre)",
        }
    }
    pub fn chk_pause_min(self) -> &'static str {
        match self {
            Lang::ZhTw => "視窗最小化時暫停刷新",
            Lang::ZhCn => "窗口最小化时暂停刷新",
            Lang::En => "Pause refresh when minimized",
            Lang::Ja => "最小化時に更新を一時停止",
            Lang::Ko => "최소화 시 새로고침 일시정지",
            Lang::Es => "Pausar al minimizar",
        }
    }
    pub fn chk_us_ext(self) -> &'static str {
        match self {
            Lang::ZhTw => "包含美股盤前/盤後時段",
            Lang::ZhCn => "包含美股盘前/盘后时段",
            Lang::En => "Include US pre/post-market hours",
            Lang::Ja => "米国株の時間外取引を含む",
            Lang::Ko => "미국 장전/장후 거래 포함",
            Lang::Es => "Incluir horario extendido de EE.UU.",
        }
    }
    pub fn label_language(self) -> &'static str {
        match self {
            Lang::ZhTw => "介面語言",
            Lang::ZhCn => "界面语言",
            Lang::En => "Language",
            Lang::Ja => "表示言語",
            Lang::Ko => "표시 언어",
            Lang::Es => "Idioma",
        }
    }
    pub fn label_color_scheme(self) -> &'static str {
        match self {
            Lang::ZhTw => "漲跌配色",
            Lang::ZhCn => "涨跌配色",
            Lang::En => "Color Scheme",
            Lang::Ja => "騰落カラー",
            Lang::Ko => "등락 색상",
            Lang::Es => "Esquema de color",
        }
    }
    pub fn slider_opacity(self) -> &'static str {
        match self {
            Lang::ZhTw => "浮動模式透明度",
            Lang::ZhCn => "浮动模式透明度",
            Lang::En => "Floating Opacity",
            Lang::Ja => "浮動モード透明度",
            Lang::Ko => "플로팅 투명도",
            Lang::Es => "Opacidad flotante",
        }
    }
    pub fn chk_dark(self) -> &'static str {
        match self {
            Lang::ZhTw => "深色主題",
            Lang::ZhCn => "深色主题",
            Lang::En => "Dark Theme",
            Lang::Ja => "ダークテーマ",
            Lang::Ko => "다크 테마",
            Lang::Es => "Tema oscuro",
        }
    }
    pub fn label_loss_alert(self) -> &'static str {
        match self {
            Lang::ZhTw => "虧損警示門檻",
            Lang::ZhCn => "亏损警示阈值",
            Lang::En => "Loss Alert (%)",
            Lang::Ja => "損失警告閾値",
            Lang::Ko => "손실 경고 기준",
            Lang::Es => "Alerta pérdida (%)",
        }
    }
    pub fn chk_always_on_top(self) -> &'static str {
        match self {
            Lang::ZhTw => "視窗置頂 (Always on Top)",
            Lang::ZhCn => "窗口置顶 (Always on Top)",
            Lang::En => "Always on Top",
            Lang::Ja => "常に最前面に表示",
            Lang::Ko => "항상 위에 표시",
            Lang::Es => "Siempre visible",
        }
    }
    pub fn chk_autostart(self) -> &'static str {
        match self {
            Lang::ZhTw => "隨 Windows 開機自動啟動",
            Lang::ZhCn => "随 Windows 开机自动启动",
            Lang::En => "Launch automatically on Windows startup",
            Lang::Ja => "Windows 起動時に自動起動する",
            Lang::Ko => "Windows 시작 시 자동 실행",
            Lang::Es => "Iniciar automáticamente con Windows",
        }
    }
    pub fn autostart_failed(self) -> &'static str {
        match self {
            Lang::ZhTw => "無法更新 Windows 開機自動啟動設定（登錄檔寫入失敗，可能受系統原則限制）。",
            Lang::ZhCn => "无法更新 Windows 开机自动启动设置（注册表写入失败，可能受系统策略限制）。",
            Lang::En => "Failed to update the Windows startup setting (registry write failed; it may be restricted by system policy).",
            Lang::Ja => "Windows 起動時の自動起動設定を更新できませんでした（レジストリ書き込み失敗。ポリシーで制限されている可能性があります）。",
            Lang::Ko => "Windows 시작 프로그램 설정을 업데이트하지 못했습니다 (레지스트리 쓰기 실패, 시스템 정책 제한 가능).",
            Lang::Es => "No se pudo actualizar el inicio automático de Windows (error de registro; puede estar restringido por directiva).",
        }
    }
    pub fn autostart_unsupported(self) -> &'static str {
        match self {
            Lang::ZhTw => "隨 Windows 開機自動啟動（Microsoft Store 版請至 Windows 設定 > 應用程式 > 啟動 開啟）",
            Lang::ZhCn => "随 Windows 开机自动启动（Microsoft Store 版请在 Windows 设置 > 应用 > 启动 中开启）",
            Lang::En => "Launch on Windows startup (Store version: use Windows Settings > Apps > Startup)",
            Lang::Ja => "Windows 起動時に自動起動（Store 版は 設定 > アプリ > スタートアップ で変更）",
            Lang::Ko => "Windows 시작 시 자동 실행 (Store 버전: 설정 > 앱 > 시작 프로그램)",
            Lang::Es => "Inicio con Windows (versión Store: Configuración > Aplicaciones > Inicio)",
        }
    }
    pub fn tab_general(self) -> &'static str {
        match self {
            Lang::ZhTw => "一般",
            Lang::ZhCn => "常规",
            Lang::En => "General",
            Lang::Ja => "一般",
            Lang::Ko => "일반",
            Lang::Es => "General",
        }
    }
    pub fn tab_appearance(self) -> &'static str {
        match self {
            Lang::ZhTw => "外觀",
            Lang::ZhCn => "外观",
            Lang::En => "Appearance",
            Lang::Ja => "外観",
            Lang::Ko => "외관",
            Lang::Es => "Apariencia",
        }
    }
    pub fn tab_refresh(self) -> &'static str {
        match self {
            Lang::ZhTw => "刷新",
            Lang::ZhCn => "刷新",
            Lang::En => "Refresh",
            Lang::Ja => "更新",
            Lang::Ko => "새로고침",
            Lang::Es => "Actualizar",
        }
    }
    pub fn tab_about(self) -> &'static str {
        match self {
            Lang::ZhTw => "關於",
            Lang::ZhCn => "关于",
            Lang::En => "About",
            Lang::Ja => "情報",
            Lang::Ko => "정보",
            Lang::Es => "Acerca de",
        }
    }
    pub fn config_file_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "設定檔：",
            Lang::ZhCn => "配置文件：",
            Lang::En => "Config: ",
            Lang::Ja => "設定ファイル：",
            Lang::Ko => "설정 파일: ",
            Lang::Es => "Config.: ",
        }
    }

    pub fn status_init(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "初始化中...",
            Lang::En => "Initializing...",
            Lang::Ja => "初期化中...",
            Lang::Ko => "초기화 중...",
            Lang::Es => "Inicializando...",
        }
    }
    pub fn status_updating(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "更新中...",
            Lang::En => "Updating...",
            Lang::Ja => "更新中...",
            Lang::Ko => "업데이트 중...",
            Lang::Es => "Actualizando...",
        }
    }
    pub fn status_updated(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "已更新",
            Lang::En => "Updated",
            Lang::Ja => "更新済み",
            Lang::Ko => "업데이트됨",
            Lang::Es => "Actualizado",
        }
    }
    pub fn status_idle_closed(self) -> &'static str {
        match self {
            Lang::ZhTw => "休市待機中 (省電暫停)",
            Lang::ZhCn => "休市待机中 (省电暂停)",
            Lang::En => "Market closed (eco standby)",
            Lang::Ja => "休場中（省電力待機）",
            Lang::Ko => "휴장 대기 중 (절전)",
            Lang::Es => "Mercado cerrado (ahorro)",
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
            (Lang::Ko, RefreshMode::Fast5s) => "5초 (고속)",
            (Lang::Ko, RefreshMode::Balanced15s) => "15초 (균형)",
            (Lang::Ko, RefreshMode::Eco30s) => "30초 (절전)",
            (Lang::Ko, RefreshMode::UltraEco60s) => "60초 (초절전)",
            (Lang::Ko, RefreshMode::Manual) => "수동 새로고침",
            (Lang::Es, RefreshMode::Fast5s) => "5s (Rápido)",
            (Lang::Es, RefreshMode::Balanced15s) => "15s (Equilibrado)",
            (Lang::Es, RefreshMode::Eco30s) => "30s (Eco)",
            (Lang::Es, RefreshMode::UltraEco60s) => "60s (Ultra Eco)",
            (Lang::Es, RefreshMode::Manual) => "Manual",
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
            (Lang::Ko, ColorScheme::TwRedUp) => "빨강 상승 / 초록 하락",
            (Lang::Ko, ColorScheme::UsGreenUp) => "초록 상승 / 빨강 하락",
            (Lang::Ko, ColorScheme::AutoByMarket) => "시장별 자동 색상",
            (Lang::Es, ColorScheme::TwRedUp) => "Rojo sube / Verde baja",
            (Lang::Es, ColorScheme::UsGreenUp) => "Verde sube / Rojo baja",
            (Lang::Es, ColorScheme::AutoByMarket) => "Automático por mercado",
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
                Lang::Ko => "시스템 언어 (Auto)",
                Lang::Es => "Seguir sistema (Auto)",
            },
            LanguageSetting::ZhTw => "繁體中文",
            LanguageSetting::ZhCn => "简体中文",
            LanguageSetting::En => "English",
            LanguageSetting::Ja => "日本語",
            LanguageSetting::Ko => "한국어",
            LanguageSetting::Es => "Español",
        }
    }

    // 持股與收益相關標籤
    pub fn ctx_edit_position(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股 (持有量/成本)",
            Lang::ZhCn => "编辑持股 (持有量/成本)",
            Lang::En => "Edit Position (Qty/Cost)",
            Lang::Ja => "保有数を編集 (数量/取得単価)",
            Lang::Ko => "보유 정보 편집 (수량/평단가)",
            Lang::Es => "Editar posición (Cant./Costo)",
        }
    }
    pub fn btn_edit_pos_short(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持股",
            Lang::En => "Pos",
            Lang::Ja => "保有",
            Lang::Ko => "보유",
            Lang::Es => "Pos",
        }
    }
    pub fn edit_pos_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股",
            Lang::ZhCn => "编辑持股",
            Lang::En => "Edit Position",
            Lang::Ja => "保有情報を編集",
            Lang::Ko => "보유 정보 편집",
            Lang::Es => "Editar posición",
        }
    }
    pub fn label_shares(self) -> &'static str {
        match self {
            Lang::ZhTw => "持有數量：",
            Lang::ZhCn => "持有数量：",
            Lang::En => "Shares:",
            Lang::Ja => "保有数量：",
            Lang::Ko => "보유 수량:",
            Lang::Es => "Cantidad:",
        }
    }
    pub fn label_avg_cost(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持有成本：",
            Lang::En => "Avg Cost:",
            Lang::Ja => "取得単価：",
            Lang::Ko => "평균 단가:",
            Lang::Es => "Costo prom.:",
        }
    }
    pub fn label_cost_basis(self) -> &'static str {
        match self {
            Lang::ZhTw => "總成本：",
            Lang::ZhCn => "总成本：",
            Lang::En => "Cost Basis: ",
            Lang::Ja => "取得総額：",
            Lang::Ko => "총 매입가: ",
            Lang::Es => "Costo total: ",
        }
    }
    pub fn label_market_value(self) -> &'static str {
        match self {
            Lang::ZhTw => "總市值：",
            Lang::ZhCn => "总市值：",
            Lang::En => "Market Value: ",
            Lang::Ja => "評価額：",
            Lang::Ko => "평가 금액: ",
            Lang::Es => "Valor actual: ",
        }
    }
    pub fn label_pnl(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "收益",
            Lang::En => "P&L",
            Lang::Ja => "損益",
            Lang::Ko => "손익",
            Lang::Es => "G/P",
        }
    }
    pub fn label_holding_short(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "持股",
            Lang::En => "Qty",
            Lang::Ja => "保有",
            Lang::Ko => "보유",
            Lang::Es => "Cant.",
        }
    }
    pub fn label_total_pnl(self) -> &'static str {
        match self {
            Lang::ZhTw => "總收益",
            Lang::ZhCn => "总收益",
            Lang::En => "Total P&L",
            Lang::Ja => "合計損益",
            Lang::Ko => "총 손익",
            Lang::Es => "Total G/P",
        }
    }
    pub fn btn_save(self) -> &'static str {
        match self {
            Lang::ZhTw => "儲存",
            Lang::ZhCn => "保存",
            Lang::En => "Save",
            Lang::Ja => "保存",
            Lang::Ko => "저장",
            Lang::Es => "Guardar",
        }
    }
    pub fn btn_cancel(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "取消",
            Lang::En => "Cancel",
            Lang::Ja => "キャンセル",
            Lang::Ko => "취소",
            Lang::Es => "Cancelar",
        }
    }
    pub fn btn_close(self) -> &'static str {
        match self {
            Lang::ZhTw => "關閉",
            Lang::ZhCn => "关闭",
            Lang::En => "Close",
            Lang::Ja => "閉じる",
            Lang::Ko => "닫기",
            Lang::Es => "Cerrar",
        }
    }
    pub fn btn_clear_pos(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "清除持股",
            Lang::En => "Clear",
            Lang::Ja => "クリア",
            Lang::Ko => "초기화",
            Lang::Es => "Limpiar",
        }
    }
    pub fn dpapi_encrypted_note(self) -> &'static str {
        match self {
            Lang::ZhTw => "🔒 資料已透過 Windows DPAPI 加密儲存，防止其他程式讀取",
            Lang::ZhCn => "🔒 数据已通过 Windows DPAPI 加密保存，防止其他程序读取",
            Lang::En => "🔒 Data encrypted via Windows DPAPI to prevent unauthorized access",
            Lang::Ja => "🔒 データは Windows DPAPI で暗号化保存され、他アプリから保護されます",
            Lang::Ko => "🔒 데이터는 Windows DPAPI로 암호화되어 다른 프로그램의 접근을 차단합니다",
            Lang::Es => "🔒 Datos cifrados con Windows DPAPI para evitar accesos no autorizados",
        }
    }
    pub fn btn_check_update(self) -> &'static str {
        match self {
            Lang::ZhTw => "檢查更新",
            Lang::ZhCn => "检查更新",
            Lang::En => "Check Updates",
            Lang::Ja => "更新を確認",
            Lang::Ko => "업데이트 확인",
            Lang::Es => "Buscar act.",
        }
    }
    pub fn update_checking(self) -> &'static str {
        match self {
            Lang::ZhTw => "正在檢查 GitHub 最新版本...",
            Lang::ZhCn => "正在检查 GitHub 最新版本...",
            Lang::En => "Checking GitHub releases...",
            Lang::Ja => "GitHub の最新版を確認中...",
            Lang::Ko => "GitHub 최신 버전 확인 중...",
            Lang::Es => "Comprobando GitHub Releases...",
        }
    }
    pub fn update_up_to_date(self, ver: &str) -> String {
        match self {
            Lang::ZhTw => format!("目前已是最新版本 (v{ver})"),
            Lang::ZhCn => format!("当前已是最新版本 (v{ver})"),
            Lang::En => format!("Up to date (v{ver})"),
            Lang::Ja => format!("最新バージョンです (v{ver})"),
            Lang::Ko => format!("최신 버전입니다 (v{ver})"),
            Lang::Es => format!("Actualizado (v{ver})"),
        }
    }
    pub fn update_available(self, ver: &str) -> String {
        match self {
            Lang::ZhTw => format!("發現新版本 v{ver}！"),
            Lang::ZhCn => format!("发现新版本 v{ver}！"),
            Lang::En => format!("New version v{ver} available!"),
            Lang::Ja => format!("新しいバージョン v{ver} があります！"),
            Lang::Ko => format!("새 버전 v{ver} 사용 가능!"),
            Lang::Es => format!("¡Nueva versión v{ver} disponible!"),
        }
    }
    pub fn btn_download_update(self) -> &'static str {
        match self {
            Lang::ZhTw => "前往下載",
            Lang::ZhCn => "前往下载",
            Lang::En => "Download",
            Lang::Ja => "ダウンロード",
            Lang::Ko => "다운로드",
            Lang::Es => "Descargar",
        }
    }
    pub fn update_failed(self, err: &str) -> String {
        match self {
            Lang::ZhTw => format!("檢查更新失敗：{err}"),
            Lang::ZhCn => format!("检查更新失败：{err}"),
            Lang::En => format!("Update check failed: {err}"),
            Lang::Ja => format!("更新確認に失敗：{err}"),
            Lang::Ko => format!("업데이트 확인 실패: {err}"),
            Lang::Es => format!("Error al comprobar: {err}"),
        }
    }
    pub fn update_prompt_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "發現新版本",
            Lang::ZhCn => "发现新版本",
            Lang::En => "Update Available",
            Lang::Ja => "アップデートのお知らせ",
            Lang::Ko => "새 버전 알림",
            Lang::Es => "Actualización disponible",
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
            Lang::Ko => format!(
                "새 버전 v{latest}을(를) 사용할 수 있습니다 (현재: v{current}).\r\n다운로드하시겠습니까?"
            ),
            Lang::Es => format!(
                "Hay una nueva versión v{latest} disponible (actual: v{current}).\r\n¿Deseas descargarla ahora?"
            ),
        }
    }

    pub fn detail_window_title(self, sym: &str, name: &str) -> String {
        match self {
            Lang::ZhTw => format!("{sym} {name} — 個股詳情與當日走勢"),
            Lang::ZhCn => format!("{sym} {name} — 个股详情与当日走势"),
            Lang::En => format!("{sym} {name} — Stock Detail & Intraday"),
            Lang::Ja => format!("{sym} {name} — 銘柄詳細・日中足"),
            Lang::Ko => format!("{sym} {name} — 종목 상세 및 장중 차트"),
            Lang::Es => format!("{sym} {name} — Detalle e Intradía"),
        }
    }

    pub fn market_open_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "開市中",
            Lang::ZhCn => "开市中",
            Lang::En => "Market Open",
            Lang::Ja => "取引中",
            Lang::Ko => "장중",
            Lang::Es => "Abierto",
        }
    }

    pub fn market_closed_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "已休市",
            Lang::ZhCn => "已休市",
            Lang::En => "Closed",
            Lang::Ja => "休場",
            Lang::Ko => "장마감",
            Lang::Es => "Cerrado",
        }
    }

    pub fn market_extended_badge(self) -> &'static str {
        match self {
            Lang::ZhTw => "盤前/盤後",
            Lang::ZhCn => "盘前/盘后",
            Lang::En => "Pre/Post",
            Lang::Ja => "時間外",
            Lang::Ko => "시간외",
            Lang::Es => "Extendido",
        }
    }

    pub fn btn_web_link(self) -> &'static str {
        match self {
            Lang::ZhTw => "網頁 ↗",
            Lang::ZhCn => "网页 ↗",
            Lang::En => "Web ↗",
            Lang::Ja => "Web ↗",
            Lang::Ko => "웹 ↗",
            Lang::Es => "Web ↗",
        }
    }

    pub fn btn_refresh_icon(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "刷",
            Lang::En => "↻",
            Lang::Ja => "更",
            Lang::Ko => "새",
            Lang::Es => "↻",
        }
    }

    pub fn chart_loading(self) -> &'static str {
        match self {
            Lang::ZhTw => "正在載入當日走勢...",
            Lang::ZhCn => "正在加载当日走势...",
            Lang::En => "Loading intraday chart...",
            Lang::Ja => "日中チャート読込中...",
            Lang::Ko => "장중 차트 불러오는 중...",
            Lang::Es => "Cargando gráfico intradía...",
        }
    }

    pub fn chart_no_data(self) -> &'static str {
        match self {
            Lang::ZhTw => "暫無當日分時資料",
            Lang::ZhCn => "暂无当日分时数据",
            Lang::En => "No intraday data available",
            Lang::Ja => "日中データがありません",
            Lang::Ko => "장중 데이터가 없습니다",
            Lang::Es => "Sin datos intradía",
        }
    }

    pub fn chart_prev_close(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "昨收",
            Lang::En => "Prev",
            Lang::Ja => "前日",
            Lang::Ko => "전일",
            Lang::Es => "Ant.",
        }
    }

    pub fn chart_volume(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "成交量",
            Lang::En => "Vol",
            Lang::Ja => "出来高",
            Lang::Ko => "거래량",
            Lang::Es => "Vol.",
        }
    }

    pub fn crosshair_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "現價",
            Lang::ZhCn => "现价",
            Lang::En => "Price",
            Lang::Ja => "現在値",
            Lang::Ko => "현재가",
            Lang::Es => "Precio",
        }
    }

    pub fn crosshair_change(self) -> &'static str {
        match self {
            Lang::ZhTw => "漲跌",
            Lang::ZhCn => "涨跌",
            Lang::En => "Chg",
            Lang::Ja => "前日比",
            Lang::Ko => "등락",
            Lang::Es => "Var",
        }
    }

    pub fn crosshair_vol(self) -> &'static str {
        match self {
            Lang::ZhTw | Lang::ZhCn => "量",
            Lang::En => "Vol",
            Lang::Ja => "出来高",
            Lang::Ko => "량",
            Lang::Es => "Vol",
        }
    }

    pub fn detail_market_card(self) -> &'static str {
        match self {
            Lang::ZhTw => "當日行情",
            Lang::ZhCn => "当日行情",
            Lang::En => "Day Summary",
            Lang::Ja => "本日相場",
            Lang::Ko => "당일 시세",
            Lang::Es => "Resumen del día",
        }
    }

    pub fn detail_position_card(self) -> &'static str {
        match self {
            Lang::ZhTw => "持股與損益",
            Lang::ZhCn => "持股与损益",
            Lang::En => "Position & P&L",
            Lang::Ja => "保有・損益",
            Lang::Ko => "보유 및 손익",
            Lang::Es => "Posición y P&L",
        }
    }

    pub fn lbl_open_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "開盤價",
            Lang::ZhCn => "开盘价",
            Lang::En => "Open",
            Lang::Ja => "始値",
            Lang::Ko => "시가",
            Lang::Es => "Apertura",
        }
    }

    pub fn lbl_prev_close_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "昨收價",
            Lang::ZhCn => "昨收价",
            Lang::En => "Prev Close",
            Lang::Ja => "前日終値",
            Lang::Ko => "전일 종가",
            Lang::Es => "Cierre ant.",
        }
    }

    pub fn lbl_high_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "最高價",
            Lang::ZhCn => "最高价",
            Lang::En => "High",
            Lang::Ja => "高値",
            Lang::Ko => "고가",
            Lang::Es => "Máximo",
        }
    }

    pub fn lbl_low_price(self) -> &'static str {
        match self {
            Lang::ZhTw => "最低價",
            Lang::ZhCn => "最低价",
            Lang::En => "Low",
            Lang::Ja => "安値",
            Lang::Ko => "저가",
            Lang::Es => "Mínimo",
        }
    }

    pub fn lbl_amplitude(self) -> &'static str {
        match self {
            Lang::ZhTw => "當日振幅",
            Lang::ZhCn => "当日振幅",
            Lang::En => "Range",
            Lang::Ja => "値幅率",
            Lang::Ko => "변동폭",
            Lang::Es => "Amplitud",
        }
    }

    pub fn lbl_shares(self) -> &'static str {
        match self {
            Lang::ZhTw => "持有股數",
            Lang::ZhCn => "持有股数",
            Lang::En => "Shares",
            Lang::Ja => "保有株数",
            Lang::Ko => "보유 수량",
            Lang::Es => "Acciones",
        }
    }

    pub fn lbl_avg_cost(self) -> &'static str {
        match self {
            Lang::ZhTw => "平均成本",
            Lang::ZhCn => "平均成本",
            Lang::En => "Avg Cost",
            Lang::Ja => "取得単価",
            Lang::Ko => "평균 단가",
            Lang::Es => "Costo prom.",
        }
    }

    pub fn lbl_total_cost(self) -> &'static str {
        match self {
            Lang::ZhTw => "總投入成本",
            Lang::ZhCn => "总投入成本",
            Lang::En => "Cost Basis",
            Lang::Ja => "取得総額",
            Lang::Ko => "총 매수금",
            Lang::Es => "Costo total",
        }
    }

    pub fn lbl_market_value(self) -> &'static str {
        match self {
            Lang::ZhTw => "目前市值",
            Lang::ZhCn => "目前市值",
            Lang::En => "Market Value",
            Lang::Ja => "評価額",
            Lang::Ko => "평가금액",
            Lang::Es => "Valor actual",
        }
    }

    pub fn lbl_unrealized_pnl(self) -> &'static str {
        match self {
            Lang::ZhTw => "未實現損益",
            Lang::ZhCn => "未实现损益",
            Lang::En => "Unrealized P&L",
            Lang::Ja => "評価損益",
            Lang::Ko => "평가손익",
            Lang::Es => "Ganancia/Pérd.",
        }
    }

    pub fn lbl_return_pct(self) -> &'static str {
        match self {
            Lang::ZhTw => "報酬率",
            Lang::ZhCn => "报酬率",
            Lang::En => "Return %",
            Lang::Ja => "騰落率",
            Lang::Ko => "수익률",
            Lang::Es => "Rendimiento",
        }
    }

    pub fn btn_edit_position(self) -> &'static str {
        match self {
            Lang::ZhTw => "編輯持股",
            Lang::ZhCn => "编辑持股",
            Lang::En => "Edit Pos",
            Lang::Ja => "保有編集",
            Lang::Ko => "보유 편집",
            Lang::Es => "Editar pos.",
        }
    }

    pub fn no_position_hint(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚未設定持股成本（點擊右上角「編輯持股」設定）",
            Lang::ZhCn => "尚未设置持股成本（点击右上角「编辑持股」设置）",
            Lang::En => "No position set (click \"Edit Pos\" to configure)",
            Lang::Ja => "保有情報が未設定です（「保有編集」から設定）",
            Lang::Ko => "보유 정보가 없습니다 (「보유 편집」에서 설정)",
            Lang::Es => "Sin posición (pulsa \"Editar pos.\" para configurar)",
        }
    }

    pub fn detail_footer_source(self, source: &str, updated: &str) -> String {
        match self {
            Lang::ZhTw => format!("資料來源：{source}（當日分時）  •  最後更新 {updated}"),
            Lang::ZhCn => format!("数据来源：{source}（当日分时）  •  最后更新 {updated}"),
            Lang::En => format!("Source: {source} (Intraday)  •  Updated {updated}"),
            Lang::Ja => format!("データ元: {source}（日中足）  •  更新 {updated}"),
            Lang::Ko => format!("출처: {source} (장중)  •  업데이트 {updated}"),
            Lang::Es => format!("Fuente: {source} (Intradía)  •  Actualizado {updated}"),
        }
    }

    pub fn esc_to_close(self) -> &'static str {
        match self {
            Lang::ZhTw => "Esc 關閉視窗",
            Lang::ZhCn => "Esc 关闭窗口",
            Lang::En => "Esc to close",
            Lang::Ja => "Esc で閉じる",
            Lang::Ko => "Esc 닫기",
            Lang::Es => "Esc para cerrar",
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
            Lang::Ko => "환율 목록이 비어 있습니다. 우측 상단 ＋로 추가하세요.",
            Lang::Es => "Sin divisas. Pulsa ＋ para agregar.",
        }
    }

    pub fn fx_converter_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "快速換匯計算機",
            Lang::ZhCn => "快速换汇计算器",
            Lang::En => "Quick FX Converter",
            Lang::Ja => "かんたん為替計算",
            Lang::Ko => "빠른 환율 계산기",
            Lang::Es => "Conversor FX",
        }
    }

    pub fn fx_add_title(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增貨幣對",
            Lang::ZhCn => "新增货币对",
            Lang::En => "Add Currency Pair",
            Lang::Ja => "通貨ペアを追加",
            Lang::Ko => "통화쌍 추가",
            Lang::Es => "Agregar par FX",
        }
    }

    pub fn fx_base_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "基準",
            Lang::ZhCn => "基准",
            Lang::En => "From",
            Lang::Ja => "元通貨",
            Lang::Ko => "기준",
            Lang::Es => "De",
        }
    }

    pub fn fx_quote_label(self) -> &'static str {
        match self {
            Lang::ZhTw => "目標",
            Lang::ZhCn => "目标",
            Lang::En => "To",
            Lang::Ja => "先通貨",
            Lang::Ko => "대상",
            Lang::Es => "A",
        }
    }

    pub fn fx_swap_btn(self) -> &'static str {
        match self {
            Lang::ZhTw => "⇄ 互換",
            Lang::ZhCn => "⇄ 互换",
            Lang::En => "⇄ Swap",
            Lang::Ja => "⇄ 入替",
            Lang::Ko => "⇄ 전환",
            Lang::Es => "⇄ Invertir",
        }
    }

    pub fn fx_popular_pairs(self) -> &'static str {
        match self {
            Lang::ZhTw => "常用快速新增",
            Lang::ZhCn => "常用快速新增",
            Lang::En => "Popular Pairs",
            Lang::Ja => "よく使う通貨ペア",
            Lang::Ko => "자주 쓰는 통화쌍",
            Lang::Es => "Pares populares",
        }
    }

    pub fn fx_spot_short(self) -> &'static str {
        match self {
            Lang::ZhTw => "即時",
            Lang::ZhCn => "实时",
            Lang::En => "Spot",
            Lang::Ja => "実勢",
            Lang::Ko => "실시간",
            Lang::Es => "Spot",
        }
    }

    pub fn ctx_fx_open_bot_web(self) -> &'static str {
        match self {
            Lang::ZhTw => "開啟台銀官網牌告 ↗",
            Lang::ZhCn => "打开台银官网牌价 ↗",
            Lang::En => "Open Bank of Taiwan Rates ↗",
            Lang::Ja => "台湾銀行レートを開く ↗",
            Lang::Ko => "대만은행 고시환율 열기 ↗",
            Lang::Es => "Abrir tasas de Bank of Taiwan ↗",
        }
    }

    pub fn fx_err_same_currency(self) -> &'static str {
        match self {
            Lang::ZhTw => "基準與目標幣別不可相同",
            Lang::ZhCn => "基准与目标币种不可相同",
            Lang::En => "Base and quote currencies must differ",
            Lang::Ja => "元通貨と先通貨は異なるものを選択してください",
            Lang::Ko => "기준 통화와 대상 통화는 달라야 합니다",
            Lang::Es => "Las divisas origen y destino deben ser distintas",
        }
    }

    pub fn fx_err_duplicate(self) -> &'static str {
        match self {
            Lang::ZhTw => "此貨幣對已在清單中",
            Lang::ZhCn => "此货币对已在列表中",
            Lang::En => "This currency pair is already in your list",
            Lang::Ja => "この通貨ペアは既に追加されています",
            Lang::Ko => "이미 목록에 있는 통화쌍입니다",
            Lang::Es => "Este par de divisas ya está en la lista",
        }
    }

    pub fn fx_rate_unavailable(self) -> &'static str {
        match self {
            Lang::ZhTw => "尚無即時匯率資料，請稍候或按刷新",
            Lang::ZhCn => "暂无实时汇率数据，请稍候或按刷新",
            Lang::En => "Live rate unavailable yet",
            Lang::Ja => "為替レート未取得です",
            Lang::Ko => "실시간 환율 데이터가 없습니다",
            Lang::Es => "Tipo de cambio aún no disponible",
        }
    }

    pub fn ctx_fx_convert(self) -> &'static str {
        match self {
            Lang::ZhTw => "快速換匯試算",
            Lang::ZhCn => "快速换汇试算",
            Lang::En => "Quick Convert",
            Lang::Ja => "為替計算",
            Lang::Ko => "빠른 환율 계산",
            Lang::Es => "Conversor rápido",
        }
    }

    pub fn ctx_fx_open_web(self) -> &'static str {
        match self {
            Lang::ZhTw => "開啟網頁走勢",
            Lang::ZhCn => "打开网页走势",
            Lang::En => "Open Web Chart",
            Lang::Ja => "Webチャートを開く",
            Lang::Ko => "웹 차트 열기",
            Lang::Es => "Abrir gráfico web",
        }
    }

    pub fn fx_btn_add(self) -> &'static str {
        match self {
            Lang::ZhTw => "新增",
            Lang::ZhCn => "添加",
            Lang::En => "Add",
            Lang::Ja => "追加",
            Lang::Ko => "추가",
            Lang::Es => "Agregar",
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

            (Lang::Ko, "TWD") => "대만 달러",
            (Lang::Ko, "USD") => "미국 달러",
            (Lang::Ko, "JPY") => "일본 엔",
            (Lang::Ko, "CNY") => "중국 위안",
            (Lang::Ko, "EUR") => "유로",
            (Lang::Ko, "HKD") => "홍콩 달러",
            (Lang::Ko, "GBP") => "영국 파운드",
            (Lang::Ko, "KRW") => "한국 원",
            (Lang::Ko, "AUD") => "호주 달러",
            (Lang::Ko, "CAD") => "캐나다 달러",
            (Lang::Ko, "SGD") => "싱가포르 달러",
            (Lang::Ko, "CHF") => "스위스 프랑",
            (Lang::Ko, "THB") => "태국 바트",
            (Lang::Ko, "VND") => "베트남 동",
            (Lang::Ko, "MYR") => "말레이시아 링깃",
            (Lang::Ko, "NZD") => "뉴질랜드 달러",

            (Lang::Es, "TWD") => "Dólar taiwanés",
            (Lang::Es, "USD") => "Dólar EE.UU.",
            (Lang::Es, "JPY") => "Yen japonés",
            (Lang::Es, "CNY") => "Yuan chino",
            (Lang::Es, "EUR") => "Euro",
            (Lang::Es, "HKD") => "Dólar HK",
            (Lang::Es, "GBP") => "Libra esterlina",
            (Lang::Es, "KRW") => "Won surcoreano",
            (Lang::Es, "AUD") => "Dólar australiano",
            (Lang::Es, "CAD") => "Dólar canadiense",
            (Lang::Es, "SGD") => "Dólar Singapur",
            (Lang::Es, "CHF") => "Franco suizo",
            (Lang::Es, "THB") => "Baht tailandés",
            (Lang::Es, "VND") => "Dong vietnamita",
            (Lang::Es, "MYR") => "Ringgit malayo",
            (Lang::Es, "NZD") => "Dólar neozelandés",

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
