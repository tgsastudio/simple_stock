# Stock TW 測試案例與 QA 檢查手冊 (Test Cases)

本文件彙整 **Stock TW (`simple_stock`)** 的自動化測試項目與手動實機檢查清單，供手動測試人員、CI 流程及自動化測試工具參考與對照。

---

## 一、自動化測試總覽與執行方式

### 1. 單元測試（Rust Unit Tests — 涵蓋各核心模組離線測試，另含 2 項連網 `#[ignore]`）

```powershell
# 執行前需將 cargo 與 MinGW-w64 加入 PATH
cargo test --offline -- --nocapture

# 若需一併執行即時連網測試
cargo test -- --ignored --nocapture
```

| 模組 | 測試項目 / 涵蓋場景 | 測試名稱 |
| :--- | :--- | :--- |
| **設定與相容** (`src/config.rs`) | 舊版欄位相容（`Sidebar`→`Standard`、`All`→`TwOnly`、`Ko`→`En`）與負座標視窗位置保留 | `legacy_config_migration_and_negative_window_coords` |
| | 股票名稱同步與顯示優先順序矩陣（空白補全、舊存檔英文升級中文、既有中文不覆蓋、離線退回代號、美股順序） | `stock_name_sync_and_display_priority_matrix` |
| | 台美股同代碼隔離（`Tw:2330` ≠ `Us:2330`）、零股數／負數／零成本持倉邊界 | `stock_item_key_and_position_boundaries` |
| | 持倉損益計算對 `NaN`、`Infinity`、零價與溢位之安全防護 | `stock_item_pnl_guards_non_finite_values` |
| | 貨幣對（FX）合法性驗證、空白修剪與重複過濾 | `fx_pair_validation_and_sanitize` |
| | 損壞設定檔自動備份且不覆蓋既有 `.bak` 檔案 | `backup_corrupted_file_preserves_existing_backups` |
| **多國語系** (`src/i18n.rs`) | Windows LCID 映射繁中／簡中／日／英，未知語系預設英文 | `lcid_maps_supported_and_falls_back_to_english` |
| | 舊版語系設定（`Ko`、`Es`）反序列化相容為英文 | `legacy_ko_es_config_deserializes_to_english` |
| | 結構化錯誤 4 語系在地化且不外洩原始 URL | `structured_errors_localize_across_all_langs_without_leaking_urls` |
| | 4 語系全 UI 文案方法非空窮舉檢核 | `all_ui_strings_non_empty_across_four_languages` |
| **開休市邏輯** (`src/market_hours.rs`) | 台股／美股開休市時段邊界判斷 | `trading_period_boundaries` |
| | 美股夏令時間（Spring Forward）邊界切換 | `dst_spring_forward_boundary` |
| | 美股冬令時間（Fall Back）邊界切換 | `dst_fall_back_boundary` |
| | 外匯 24/5 開休市時段判斷 | `fx_market_hours_24_5` |
| | 過期交易區間退回日曆狀態判斷 | `stale_period_falls_back_to_calendar_status` |
| **報價與搜尋** (`src/quote.rs`) | Yahoo 搜尋結果解析（`.TW`/`.TWO` 中文 `longname` 優先、`.HK`/`.TO` 過濾） | `test_parse_yahoo_search_quotes_tw_us_filtering` |
| | 市場推測邏輯（`0050`、`00406A`、`NVDA`、`BRK.B`、空字串） | `test_guess_market_inputs` |
| | 台股（Cnyes/TWSE）與美股（Yahoo）即時報價連線與損益計算 | `test_live_tw_and_us_quotes` |
| | 匯率動態小數位格式化與漲跌顯示 | `test_fx_rate_formatting` |
| **UI 與計算** (`src/ui_win32.rs` / `src/dialogs/` / `src/gdi_util.rs` / `src/detail_window.rs`) | 台股／美股總收益分開計算、零價／NaN 略過與 `-0.0` 正規化 | `test_market_total_pnl_separation_and_edge_cases` |
| | 快速換匯試算匯率解析與無效輸入防護 | `test_fx_converter_rate_resolution_and_input_guards` |
| | 4 語系 × 7 DPI（96–288）GDI 排版不跑版矩陣測試 | `new_strings_fit_across_dpi_and_langs` |
| | 共用 `scale_px` 與 `BackBuffer` 雙緩衝生命週期 | `scale_px_handles_standard_and_high_dpi`、`back_buffer_reuses_same_size_and_cleans_up` |
| **加密與安全** (`src/storage.rs` / `src/win32_util.rs`) | Windows DPAPI 加解密往返、密文不透光、瞬斷錯誤碼與寫入失敗暫存檔清理 | `test_dpapi_roundtrip_and_opacity`、`test_transient_win_io_error_codes`、`test_write_encrypted_cleans_up_temp_on_failure` |
| | 外部連結白名單僅允許 `https://` 與 `ms-windows-store://` | `test_external_url_scheme_whitelist` |
| **更新檢查** (`src/updater.rs`) | SemVer 版本比對與邊界案例 | `test_parse_semver_and_edge_cases` |
| | GitHub Release JSON 多格式解析 | `test_parse_github_release_json_variants` |
| | 自動檢查更新時間間隔規則 | `test_auto_update_interval_rule` |
| | Store 模式環境變數切換測試 | `test_force_store_env_flag` |
| | Store 套件環境偵測不閃退 | `test_store_package_detection_does_not_panic` |
| **背景輪詢** (`src/worker.rs`) | 連線失敗指數退避上限與單調性 | `backoff_is_capped_and_monotonic` |
| | 經過時間計算防下溢與 `None` 處理 | `elapsed_helpers_never_underflow_and_handle_none` |
| | Watchlist Key 集合比對（忽略順序、持倉與名稱異動） | `key_sets_ignore_order_position_and_name_changes` |
| | 初始完成狀態須依大盤開關要求大盤首次抓取完成 | `current_init_done_requires_indices_when_enabled` |

---

### 2. Win32 GUI 端對端測試（Win32 E2E — 共 19 項）

> 腳本會自動備份並還原 `%APPDATA%\tgsastudio\simple_stock\config\config.dat`（含清理測試期間新產生的 `.bak` 檔）與開機自動啟動登錄檔。

```powershell
taskkill /IM simple_stock.exe /F 2>$null
powershell -NoProfile -ExecutionPolicy Bypass -File "tests\e2e_win32.ps1"
```

| 編號 | 測試場景 | 預期結果 |
| :---: | :--- | :--- |
| **1** | 初次啟動與高 DPI 視窗尺寸 | 斷言預設為標準模式（非浮動）、視窗可視且客戶區寬高大於 0 |
| **2** | 雙模式切換（標準 ↔ 浮動 ↔ 標準） | 浮動模式移除標題列邊框（`WS_CAPTION`），切回標準模式完整還原 |
| **3** | 視窗置頂切換（Always on Top） | `頂` 按鈕可正常切換 `WS_EX_TOPMOST` 狀態（True ↔ False） |
| **4** | 無效代碼阻擋與新增自選股 | 先輸入 `999999` 顯示查無此股錯誤並停留視窗，再輸入 `2454`、股數 `100`、成本 `1000` 成功存檔 |
| **4b** | 重複加入阻擋與深色警示框版面 | 再次加入 `2454` 時跳出 `StockTW_MsgBoxDlg_v1`、按鈕／圖示不跑版、背景為深色、新增視窗維持開啟 |
| **5** | 線上關鍵字搜尋與 `Esc` 關閉 | 搜尋 `MSFT` 回傳多筆結果，按 `Esc` 立即關閉對話框 |
| **6** | 編輯持股、即時試算與落盤持久化 | 設定 `500` @ `900` 預覽顯示 `450,000`；儲存重開驗證 `#101` 為 `500`、`#102` 含 `900` |
| **7** | 設定視窗四分頁、語系重繪與系統整合 | 四分頁切換與 5 語系選項正確；切為英文後重開標題為 `Settings`；切淺色主題；自動啟動寫入／移除；GitHub 更新檢查成功 |
| **7c** | 淺色主題自繪警示框版面與色彩 | 淺色模式下重複加入 `2454` 跳出 `StockTW_MsgBoxDlg_v1`，按鈕／圖示不跑版且背景為淺色 |
| **8** | 市場分頁、捲動防誤觸與匯率工具 | 捲動後雙擊分頁不被卡片攔截；TW/US/FX 切換、同幣別防呆、成功新增 `GBP/JPY`、換匯試算與手動刷新正常 |
| **8b** | 鍵盤導覽與個股詳情子視窗 | `↓` 選取卡片、`Enter` 開啟詳情子視窗、同檔再次開啟喚醒既有視窗不重複 |
| **8b-sync** | 詳情子視窗編輯互斥與回寫同步 | 詳情內按 `E` 開編輯框時主視窗同檔按 `E` 受互斥保護僅維持 1 窗；於詳情存 `600` @ `850` 後關閉詳情，主視窗開啟驗證同步為 `600` / `850` |
| **8b2** | 跨分頁大盤開關與唯讀走勢視窗 | 美股關大盤 → 切台股開大盤 → 台／美股大盤皆可開啟唯讀詳情視窗（忽略 `E` 編輯） |
| **8c** | 未儲存變更提示與鍵盤刪除確認 | `E` 編輯修改後取消觸發 Dirty Guard；`Delete` 先取消保留、再確認刪除，重開確認原第 0 筆股票已移除 |
| **9** | DPAPI 加密與資源上限檢核 | `config.dat` 具 `SSTK\x01` 標頭且無明文代號外洩；`Private RAM < 20 MB` |
| **10** | DWM 負座標位置還原與單一執行個體 | 安全視窗高度移至 `(-7, 180)` 關閉重啟後精準還原（不誤夾為 0）；重複執行第 2 個實例自動退出並喚醒原視窗 |
| **11** | Store 模式 UI 驗證與安全退出 | Microsoft Store 環境下僅顯示單一檢查更新與作者說明／FAQ 項目，測畢以 `WM_CLOSE` 關閉避免跨步驟污染 |
| **12** | 交易式存檔失敗保護（一般模式） | 重新以一般模式啟動，將 `config.dat` 設為唯讀後儲存設定跳出警示且設定視窗不誤關 |
| **13** | 浮動模式 `✕` 關閉與獨立位置記憶 | 浮動模式移動至 `(320, 220)` 後點擊右上角 `✕` 關閉，重啟維持浮動模式且精準還原座標 |

---

## 二、手動實機測試檢查表（Manual QA Checklist）

自動化測試較難覆蓋視覺美感、多螢幕／多 DPI 與安裝包互動，每次重大 UI 調整或發布前建議逐項確認：

### A. 主視窗與外觀互動
- [ ] **多 DPI 縮放（100% / 150% / 200%）**：文字、卡片邊距、按鈕無截斷或重疊。
- [ ] **深色 / 淺色主題**：頂部 `頂`（琥珀金）與 `刷`（青藍）按鈕清晰可辨，漲跌紅綠配色切換正確。
- [ ] **浮動模式透明度**：設定 25%–100% 透明度即時生效；點擊浮動右上角 `✕` 關閉後，重開能記憶位置與透明度。
- [ ] **雙螢幕與負座標**：將視窗拖曳至副螢幕或貼齊螢幕邊緣（DWM 隱形負座標）後關閉，重開仍在原位。
- [ ] **右鍵選單操作**：編輯持股、移除自選股皆即時反映在對應分頁上，總收益列依台／美股分頁獨立計算；選單不再提供順序調整（排序一律使用拖曳把手）。

### B. 新增自選股與報價名稱
- [ ] **台股線上搜尋**：搜尋 `0050`、`2330` 顯示中文名稱（如 `元大台灣50`），單擊帶入代碼與市場，雙擊可直接加入。
- [ ] **美股線上搜尋**：搜尋 `NVDA`、`AAPL` 顯示 `[US] 代碼 - 英文名稱`，加入後正常顯示。
- [ ] **直接輸入代碼加入**：未經搜尋直接輸入台股代碼（如 `0050`），待報價回來後自動更新為中文名稱並寫入存檔。
- [ ] **重複加入提示**：無論「直接加入」或「雙擊搜尋結果」，若自選股已存在皆跳出提示並阻擋新增。

### C. 個股詳情子視窗
- [ ] **多開與單一防重**：可同時開啟最多 6 個不同股票的詳情視窗；重複點擊同一檔會喚醒既有視窗。
- [ ] **休市狀態辨識**：休市期間視窗標題顯示「最近交易日走勢」，左下角卡片顯示「**收盤行情**」與黃色「**（前交易日）**」，右上角維持 `已休市`。
- [ ] **走勢圖細節**：滑鼠懸停十字準線與價格膠囊流暢；X 軸首尾時間（如 `09:00`、`13:30`）完整顯示不裁切；頂部優先顯示中文名稱。

### D. 安裝程式與解除安裝（Inno Setup）
- [ ] **語系自動匹配與 Fallback**：繁中／簡中／日文／英文 Windows 自動顯示對應語言（無語言選單彈窗）；可透過 `/LANG=english`、`/LANG=chinesesimplified`、`/LANG=japanese` 驗證各語系全部頁面與取消安裝彈窗皆無英文殘留。
- [ ] **覆蓋升級不觸發 UAC**：直接執行新版安裝包可偵測舊版並無縫升級，保留原 `config.dat` 自選股與持股，且全程無需系統管理員提權。
- [ ] **解除安裝「刪除資料 / 保留資料」**：
  - 視窗寬度與文字換行在各解析度／DPI 下比例正常，預設焦點在「保留資料」。
  - 選擇「**保留資料**」或按 `Esc`／`✕`：保留 `%APPDATA%\tgsastudio\simple_stock\config\config.dat`，重裝後自動載入原設定。
  - 選擇「**刪除資料**」：清除設定資料夾與設定檔。

---

## 三、發布前必檢閘門（Release Gate）

1. `cargo test --offline -- --nocapture` 全數通過（0 failed）。
2. `tests\e2e_win32.ps1` 全數通過（`ExitCode = 0`）。
3. Inno Setup (`ISCC.exe`) 無錯誤編譯產出 `dist\StockTW-Setup-x64-vX.Y.Z.exe`。
4. 使用者本機實測確認無誤後，才可更新版號、打 Tag 與觸發 Release。
