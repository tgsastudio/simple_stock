# Stock TW 資料源、取用時機與資源控管總覽

本文件彙整 **Stock TW (`tgsastudio/simple_stock`)** 所有聯網功能的資料來源、備援順序、請求方式、欄位解析差異與效能／節流機制（對應 [src/quote.rs](../src/quote.rs)、[src/worker.rs](../src/worker.rs)、[src/detail_window.rs](../src/detail_window.rs)、[src/updater.rs](../src/updater.rs)）。

> **核心原則**：全程免登入、免 API Key、零 HTML 爬蟲；共用 `ureq::Agent` Keep-Alive 連線池；單次回應體上限 `4 MB`（`MAX_JSON_RESPONSE_BYTES`）與 `redirects(0)` 防護。

---

## 1. 全功能資料源與請求方式速查表

| 功能模組 | 主要資料源 | 備援資料源 | 請求模式 | 更新時機 |
| :--- | :--- | :--- | :--- | :--- |
| **台股自選股 ＋ 台股大盤**（`^TWII`、`^TWOII`） | **Cnyes 鉅亨網**（`ws.api.cnyes.com`） | ① TWSE/TPEx MIS<br>② Yahoo v8 chart | **單次合併批次**<br>（≤ 50 檔個股 ＋ 2 檔大盤 = **1 次請求**） | 僅停留在「台股」分頁時；依刷新設定（5s/15s/30s/60s）；休市僅首次抓 1 次 |
| **美股自選股 ＋ 美股大盤**（正規盤／休市） | **Cnyes 鉅亨網**（`ws.api.cnyes.com`） | Yahoo v8 chart（僅補缺漏標的） | **單次合併批次**<br>（≤ 50 檔個股 ＋ 4 檔大盤 = **1 次請求**） | 僅停留在「美股」分頁時；個股依設定頻率，美股大盤正規盤最短 **15s** 節流 |
| **美股自選股**（盤前／盤後延伸時段） | **Yahoo v8 chart**（`includePrePost=true`） | — | 逐檔請求（N 檔 = N 次） | 僅當**開啟盤前／盤後選項**且**實際處於延伸時段**時切換；大盤於延伸時段不重複抓 |
| **美股大盤**（獨立抓取） | **Cnyes 鉅亨網**（`GI:INX/IXIC/DJI/SOX:INDEX`） | Yahoo v8 chart（僅補缺漏） | **單次批次**（4 檔 = **1 次請求**） | 僅在大盤開關 ON 時；延伸時段／休市僅首次抓 1 次；正規盤最短 15s 節流 |
| **匯率（FX）** | **Yahoo v8 chart**（`{BASE}{QUOTE}=X`） | — | 逐對請求（`interval=1d&range=1d`） | 僅停留在「匯率」分頁時；外匯 24/5 開市期間依設定頻率，週末休市僅首次抓 1 次 |
| **開休市交易時段探針** | **Yahoo v8 chart**（`^TWII`、`^GSPC`） | 本地行事曆規則（`market_hours.rs`） | 單次輕量查詢（`interval=1d&range=1d`） | 首次載入或開盤窗口內且快取過期時；休市確認後降頻至 **15 分鐘** |
| **個股／大盤詳情走勢子視窗** | 台股個股／台美大盤：**Cnyes 1m charting**<br>美股個股：**Yahoo v8 chart (1m)** | 台股／大盤失敗 → **Yahoo v8 chart (1m)** | 單窗單次請求（每窗獨立） | 開窗抓 1 次；盤中依子視窗設定（**30s / 5m / 10m**）更新；休市／最小化停刷 |
| **新增自選股 — 線上搜尋** | **Yahoo v1 search** | — | 使用者點擊「搜尋」單次觸發 | 純手動觸發（無自動背景輪詢） |
| **新增自選股 — 代碼驗證** | 複用台股 Cnyes/MIS/Yahoo 或美股 Yahoo 單檔驗證 | 同上 | 使用者送出新增時單次觸發 | 純手動觸發 |
| **版本更新檢查** | **GitHub Releases API**（`releases/latest`） | — | 單次 GET | 非 Store 版：自動每 **24 小時**最多 1 次，或設定視窗手動點擊檢查 |

---

## 2. 各資料源端點與欄位解析區隔

### 2.1 Cnyes 鉅亨網（即時報價批次 & 1 分鐘分時）
- **批次報價端點**：`https://ws.api.cnyes.com/ws/api/v1/quote/quotes/{SYM1},{SYM2},...?_={ts}`
- **1 分鐘分時端點**：`https://ws.api.cnyes.com/ws/api/v1/charting/history?symbol={SYM}&resolution=1&quote=1&_={ts}`
- **代碼命名規則**：
  - 台股個股：`TWS:{CODE}:STOCK`（例：`TWS:2330:STOCK`）
  - 台股大盤：`TWS:TSE01:INDEX`（加權）、`TWS:OTC01:INDEX`（櫃買）
  - 美股個股／ETF：`USS:{SYMBOL}:STOCK`（例：`USS:NVDA:STOCK`、`USS:SPY:STOCK`）
  - 美股大盤：`GI:INX:INDEX`（S&P 500）、`GI:IXIC:INDEX`（NASDAQ）、`GI:DJI:INDEX`（道瓊）、`GI:SOX:INDEX`（費半）
- **台股 vs. 美股解析差異（關鍵）**：
  - 共通欄位：`6` 現價、`21` 昨收、`19` 開盤、`12` 最高、`13` 最低、`200009` 名稱（解析時去除控制字元與空白）。
  - **成交量單位**：台股 `800001` / `200013` 為**張**（須 `× 1000` 轉股數）；美股 `200013` / `800001` 已是**原始股數**（直接取整，不乘 1000）。
  - **分時收盤時間**：台股 Cnyes `session` 結尾含 5 分鐘盤後定價緩衝（13:35），夾限為 `start + 4.5h` 對齊 13:30；美股保留原始 `session` 結尾（支援 6.5h 正規盤與 3.5h 半日盤）。
  - **時間戳排序**：Cnyes 1m 分時陣列由新到舊回傳，解析後統一依 `ts` 由舊到新排序。

### 2.2 TWSE / TPEx MIS 公開即時 API（台股第一備援）
- **端點**：`https://mis.twse.com.tw/stock/api/getStockInfo.jsp?ex_ch={CH1}|{CH2}...&json=1&delay=0&_={ts}`（需帶 `Referer: https://mis.twse.com.tw/`）
- **批次上限**：每批 25 檔（每檔同時查 `tse_{code}.tw` 與 `otc_{code}.tw`）；台股大盤使用 `tse_t00.tw` 與 `otc_o00.tw`。
- **欄位解析**：`z` 成交價（盤中無成交時依序回退第一檔委買 `b` → 委賣 `a` → 昨收 `y`）、`y` 昨收、`o` 開、`h` 高、`l` 低、`n` 名稱、`v` 成交量（張 → `× 1000` 股）。

### 2.3 Yahoo Finance v8 Chart & v1 Search
- **報價／1m 分時端點**：`https://query1.finance.yahoo.com/v8/finance/chart/{SYM}?interval=1m&range=1d[&includePrePost=true]&_={ts}`
- **輕量日線／匯率／開休市探針**：`https://query1.finance.yahoo.com/v8/finance/chart/{SYM}?interval=1d&range=1d`
- **關鍵字搜尋端點**：`https://query1.finance.yahoo.com/v1/finance/search?q={Q}&quotesCount=8&newsCount=0&lang=zh-Hant-TW&region=TW`
- **解析重點**：
  - 支援盤前／盤後延長交易（透過比對 `timestamp` > `regularMarketTime` 取得最新延伸成交價 `latest_extended_price`）。
  - `meta.currentTradingPeriod` 提供權威開休市時段（`pre` / `regular` / `post`），用於準確辨識國定假日與美股半日盤。
  - 成交量直接為**股數**（`as_u64`）。

### 2.4 GitHub Releases API（更新檢查）
- **端點**：`https://api.github.com/repos/tgsastudio/simple_stock/releases/latest`
- **安全防護**：下載連結強制驗證白名單前綴 `https://github.com/tgsastudio/simple_stock/releases/download/`，不符則安全回退至 Releases 網頁。

---

## 3. 取用時機與節流／省資源機制

### 3.1 主視窗背景輪詢（`QuoteWorker`）
1. **分頁嚴格隔離**：只更新當前停留的分頁（台股 / 美股 / 匯率）；停在匯率時完全不抓股票與大盤。切換分頁時僅在「尚未抓過」或「距上次 > 10 秒」才立即刷新。
2. **大盤開關即時省流**：
   - 主介面右上角迷你開關為 **OFF** 時，背景完全不抓大盤（0 請求）；由 ON 切 OFF 不觸發重抓。
   - 由 OFF 切 ON 時，立即補抓目前分頁大盤。
3. **智慧開休市省電（`smart_market_hours`）**：
   - 開啟時，休市期間僅於啟動首次抓取最後收盤價，之後進入 `IdleClosed` 待機（0 請求）。
   - 美股大盤無盤前／盤後報價：延伸時段僅抓首次收盤點數，之後不再重複請求；正規盤亦節流最短 **15 秒** 一次（即使個股設為 5s 快速刷新）。
4. **最小化暫停（`pause_when_minimized`）**：視窗最小化時暫停所有定時輪詢（0 請求）。
5. **錯誤短路與指數退避**：
   - 單批次遇到 `HTTP 429`、連線失敗或超時立即短路中止，不繼續對其餘標的狂打。
   - 連續失敗時輪詢間隔自動指數退避：`base × 2^n`（上限 **120 秒**），恢復或手動按「刷」即重設。
6. **即時取消與代數保護**：切分頁、變更設定或關閉程式時，透過 `AtomicBool` 立即中斷進行中的批次請求，並以 `config_gen` 丟棄過期回應。

### 3.2 個股／大盤詳情子視窗（`detail_window`）
1. **多窗上限與同檔去重**：最多同時開啟 **6 窗**（`MAX_OPEN_DETAIL_WINDOWS = 6`），重複點擊同一標的僅喚醒既有視窗。
2. **低頻刷新**：每窗預設最短 **30 秒**（可切換 `30s` / `5m` / `10m`）；最壞情境（盤中開滿 6 窗 @ 30s）平均僅 **每 5 秒 1 次請求**。
3. **休市與最小化停刷**：`WM_TIMER` 檢查開盤狀態與最小化狀態，休市或縮小時完全不發請求。
4. **防重入保護**：前一次抓取尚未返回（`loading && fetch_rx.is_some()`）時，定時器不疊加新請求。
5. **資源釋放**：所有子視窗共用 `DETAIL_HTTP_AGENT` 連線池；關閉視窗立即 `KillTimer` 並釋放 GDI 雙緩衝點陣圖。
