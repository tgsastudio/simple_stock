# AGENTS.md — Stock TW 開發與檢查流程規範

本文件記錄 **Stock TW (`tgsastudio/simple_stock`)** 的開發規範、本機測試協作流程、自動化檢查項目與發布流程。每次接手本專案時請務必遵守以下原則。

---

## 1. 專案定位與核心架構原則

- **技術棧**：純原生 Rust + **Windows 原生 Win32 GDI** 雙緩衝繪製（零 OpenGL / WebView / .NET / Python 依賴），支援 Windows 10 / 11 (x64)。
- **資源目標**：執行檔 `< 1.2 MB`、實際專用記憶體（Private RAM）`< 20 MB`（維持 ~6–8 MB）、待機 CPU 接近 `0%`。
- **不可破壞的產品規格**：
  - **雙模式介面**：僅保留「標準（100% 不透明）」與「浮動（25%–100% 透明度可調）」兩種模式，不加回側邊條模式（舊設定檔需維持 `#[serde(alias = "Sidebar")]` 相容）。
  - **跨模式一致功能**：標準與浮動模式皆須支援「台股 / 美股 / 匯率」三分頁切換（舊設定檔 `MarketFilter::All` 需維持 `#[serde(alias = "All")]` 向下相容至 `TwOnly`）與依當前股票分頁獨立顯示「總收益（TWD 或 USD）」摘要列；個股詳情支援同時開啟多個子視窗（上限 6 窗、同檔自動喚醒），母視窗維持單一執行個體。
  - **頂部按鈕視覺區隔**：`頂`（置頂）使用琥珀金色系、`刷`（刷新）使用青藍色系，深/淺色主題皆須清晰辨識。
  - **四國語系**：繁體中文 (`ZhTw`)、簡體中文 (`ZhCn`)、English (`En`)、日本語 (`Ja`)，預設 `Auto` 自動跟隨系統語系（系統語系不符時預設英文，`LanguageSetting::En` 維持 `#[serde(alias = "Ko", alias = "Es")]` 向下相容）；新增任何 UI 文字皆須補齊 4 種語系。
  - **單一執行個體**：透過 `Local\simple_stock_app_mutex` 限制只能開啟一個視窗；重複啟動時自動喚醒既有視窗（若已最小化則 `SW_RESTORE` 還原並帶至最前景）。
  - **視窗位置記憶**：包含標準模式與浮動模式獨立記憶、支援 Windows DWM 隱形邊框負座標、浮動 `✕` 須走 `WM_CLOSE`、`WM_EXITSIZEMOVE` 即時存檔。
  - **高 DPI 適配**：開發者實機為 **200% 縮放（192 DPI）**，所有介面、對話框、按鈕與文字排版皆須 Per-Monitor V2 DPI 感知，不得重疊或截斷。
  - **資料安全與保留**：所有設定與持股成本皆經 Windows DPAPI + 熵值加密儲存於 `%APPDATA%\tgsastudio\simple_stock\config\config.dat`；**嚴禁刪除或覆蓋使用者的個人 `config.dat`**。
  - **輸入格式驗證與交易式存檔**：
    - 所有使用者輸入欄位皆須依欄位語意做嚴格格式檢查（不只數值欄位——包含股票代碼格式、持股數量／成本非負小數、百分比 `0..=100` 範圍等），格式錯誤時須明確提示並阻止送出，**嚴禁靜默 fallback 為 `0`、截斷或預設值**。
    - 主動變更清單或設定的存檔（新增／刪除／編輯持股／設定儲存／匯率變更）須採交易式寫入（`try_save()`），寫檔失敗時必須立即回滾為原本狀態並明確跳出警告，不得在畫面呈現未寫入的項目或套用未保存的設定。
  - **UX 工程規範（必須遵守）**：所有功能開發、表單與對話框互動、錯誤處理與驗收皆須嚴格遵守 [UX_REQUIREMENTS.md](UX_REQUIREMENTS.md)（輸入驗證、操作回饋、失敗保留輸入與視窗、邊界條件與 UX 驗收標準）。
  - **單一真相來源與禁止重複邏輯（DRY / Single Source of Truth）**：
    - 凡屬同一業務判定、資料解析、輸入驗證、數值／百分比格式化、調色盤色碼或 GDI 基礎繪製邏輯，**一律須收斂為唯一共用函式／結構**，禁止在主視窗、子視窗、對話框或背景 Worker 各自複製一份或寫簡化版。
    - 新增或強化共用函式取代舊規則時，**必須同步遷移所有呼叫端並將舊函式下架（刪除或限縮至 `#[cfg(test)]`）**，防止後續開發誤用舊入口造成跨層行為不一致。
    - 新增共用規則時，須同步補上**跨層一致性單元測試**（確保同一輸入／狀態在不同視窗與背景執行緒得到相同結果）。
  - **最小權限原則**：`assets/app.manifest` 須維持 `requestedExecutionLevel level="asInvoker" uiAccess="false"`，`installer/simple_stock.iss` 須維持 `PrivilegesRequired=lowest`（不啟用 `PrivilegesRequiredOverridesAllowed=dialog`），確保執行檔與安裝程式皆不觸發 UAC 系統管理員提權。

---

## 2. 本機工具鏈與環境注意事項

- **Rust 工具鏈**：`stable-x86_64-pc-windows-gnu`（`%USERPROFILE%\.cargo\bin`）
- **MinGW-w64 (WinLibs)**：`$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin`（提供 `windres.exe`、`dlltool.exe` 等）
  - 每次執行 `cargo` 前，需將上述兩個路徑加入 `$env:PATH`。
- **Inno Setup 6**：`$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe`
- **PowerShell 5.1**：串接指令請使用 `;` 搭配 `if ($LASTEXITCODE -eq 0)`，避免使用不支援的 `&&`。

---

## 3. 日常開發與實測協作流程

> **核心原則：異動完成後先讓使用者在本機實測確認，確認沒問題並明確指示後再進行封裝與發布（Release）。**

### UI 修改前置流程（先圖後改）

1. **先製作 UI 範例圖**：凡涉及介面外觀或排版調整，在修改程式碼之前，必須先產出 UI 範例圖供使用者檢視（未確認前**不得**先行實作）。
2. **微調須重出圖確認**：若使用者對範例圖提出修改意見，須依意見重新產出範例圖並再次確認，直到使用者明確同意（例如「ok」）才可開始實作。
3. **不擅動未提及的 UI**：實作時僅修改使用者明確指定並確認的項目，不得擅自更動其他既有的畫面樣式、標籤或排版。
4. **真實圖示一致性**：任何新增視窗（含子視窗）及 `README.md` / Store 宣傳圖中的視窗標題列，皆須使用正式應用程式圖示（`assets/icon.ico` 或 `msix/Assets/Square150x150Logo.png`），不得使用佔位字元或失真縮圖。

### 實作與本機交付步驟

每次修改程式碼或 UI 後，依序執行以下步驟：

1. **編譯 Release 執行檔**
   ```powershell
   $mingw = (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -Directory | Select-Object -First 1).FullName
   $env:PATH = "$env:USERPROFILE\.cargo\bin;$mingw;$env:PATH"
   cargo build --release --offline
   ```
2. **執行自動化檢查（見第 4 節）**
   - 必須全部通過才可交付使用者實測。
3. **同步覆蓋至使用者本機安裝路徑**
   - 因 Agent 執行於非互動桌面，啟動的 GUI 不會出現在使用者畫面上；請先關閉執行中的 `simple_stock.exe`，再覆蓋本機安裝目錄：
   ```powershell
   taskkill /IM simple_stock.exe /F 2>$null
   Copy-Item -Path "D:\dev\projects\stock widget\target\release\simple_stock.exe" -Destination "$env:LOCALAPPDATA\Programs\Stock TW\simple_stock.exe" -Force
   ```
4. **回報使用者實測**
   - 以繁體中文簡潔說明本次異動內容與 E2E 驗證結果，請使用者雙擊桌面 **Stock TW** 圖示親自確認。
5. **分支同步**
   - 若直接於 `main` 分支完成提交並推送，須同步將 `main` 合併進 `dev`（`git checkout -B dev origin/dev; git merge main; git push origin dev; git checkout main`），保持 `dev` 分支為最新狀態。

---

## 4. 檢查與驗證流程（Verification Checklist）

> **E2E 執行政策（重要）**：Agent 與使用者執行於同一個互動桌面 session（無管理員權限、無 Sandbox／VM），
> Win32 GUI E2E 一定會在使用者桌面上跳出視窗並快速切換 UI。因此：
> - **預設只跑** `cargo build --release --offline` + `cargo test`（完全不碰使用者桌面）。
> - **E2E 僅在**「重大 UI／功能變更」或「Release 前」執行，且**必須先取得使用者同意**（可指定時段）。
> - 執行 E2E 前先確認 `simple_stock.exe` 已關閉；結束後重開程式並回報結果。
>
> **執行觸發與測試資產紀律**：
> - **不得搶跑**：若使用者僅在指派角色、確認規則或回覆前置條件（尚未明確下達「開始驗收」或「release」指令），應僅記錄規則並待命，不得擅自啟動建置、單元測試或 E2E。
> - **保留根目錄 DPI 測試檔**：根目錄下的未追蹤檔案 `96`、`120`、`144`、`168`、`192`、`240`、`288` 供 E2E 測試使用，**嚴禁刪除、修改或納入 `git commit`**。

### A. 自動化全功能 Win32 E2E 測試（重大變更／Release 前，需使用者同意）
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "D:\dev\projects\stock widget\tests\e2e_win32.ps1"
```
> 腳本會自動備份並在結束時完整還原使用者的 `config.dat`。

目前涵蓋 19 項必檢項目：
1. 新啟動視窗可視與預設標準模式／高 DPI 尺寸檢查
2. 雙模式切換（`標準 ↔ 浮動`）與 `WS_EX_LAYERED` 透明度驗證
3. 視窗置頂切換（`Always on Top`）
4. 無效代碼 `999999` 攔截與新增自選股（含持股股數與成本）
4b. 重複加入股票阻擋與深色自繪警示框版面／色彩檢查
5. 線上關鍵字搜尋與 `Esc` 關閉對話框
6. 編輯持股無效／單邊輸入保留、即時收益預覽計算與落盤持久化
7. 設定視窗四分頁切換、多語系（En／Ja）重繪、75% 透明度、開機自動啟動寫入與移除、GitHub 最新版本檢查
7c. 淺色主題自繪警示框版面與背景色彩驗證
8. 市場分頁切換、捲動防誤觸、匯率增刪（重複阻擋／`IDNO` 與 `IDYES` 刪除）、快速換匯 `#604`/`#606` 驗證與手動刷新
8b. 鍵盤導覽、個股詳情單一喚醒、`5m`/`10m` 刷新週期切換（`F5`）與多檔並開（3 窗獨立 HWND）
8b-sync. 詳情子視窗編輯持股同檔互斥保護與回寫主視窗同步
8b2. 跨分頁大盤開關排列組合與台／美股唯讀大盤走勢視窗
8c. 編輯持股 Dirty Guard（先否保留再是捨棄）與鍵盤 `Delete` 刪除確認
9. DPAPI 加密驗證（`SSTK\x01` 標頭且無明文外洩）與記憶體檢核（`Private RAM < 20 MB`）
10. 重啟後 DWM 負座標 `(-7, 180)` 還原與單一執行個體喚醒（最小化 `IsIconic` → `SW_RESTORE`）
11. Microsoft Store 模擬模式關於分頁與作者說明／FAQ 檢查
12. 唯讀 `config.dat` 交易式寫入失敗警示、視窗保留與回滾驗證（設定 + 編輯持股）
13. 浮動模式 `✕` 關閉、75% 透明度持久化、獨立座標記憶與切回標準模式座標交叉驗證（仍為 `(-7, 180)`）

- 若新增重要功能或修正回歸 Bug，應同步在 `tests/e2e_win32.ps1` 補上對應斷言。

### B. 單元測試（報價 / DPAPI / 收益邏輯有變動時必跑）
```powershell
cargo test -- --nocapture
```

### C. 多語系 × 多解析度排版驗證（新增/修改任何 UI 文字或固定尺寸控制項時必跑）
> 對應 `UX_REQUIREMENTS.md` 第 8 條。任何新 UI 字串或固定尺寸控制項，須以 GDI `DT_CALCRECT` 量測測試，對 **4 語系（繁中/簡中/英/日）× 多 DPI（96/120/144/168/192/240/288）** 矩陣逐一斷言不跑版（換行高度 ≤ 控制項高度、單行寬 ≤ 可用寬）。英文/日文通常最長，為重點對象；不得只驗 192 DPI 繁中。
```powershell
cargo test new_strings_fit_across_dpi_and_langs -- --nocapture
```
> 新增固定尺寸控制項或 UI 字串時，須同步擴充該矩陣測試涵蓋新項目。
> 同步確認符合 `UX_REQUIREMENTS.md` 第 9 條「Win32 UI/UX 防回歸工程鐵律」（192–288 DPI 工作區高度夾限、核心數值寬度優先、跨視窗同步交易式寫檔、淘汰視窗模態保護、高頻拖曳 `hits` 同步、跨模式錯誤回饋與 `WS_TABSTOP`）。

### D. Coding Style 檢查（每次修改程式碼後必跑，交付／Commit／Release 前必須通過）
> 所有 Rust 程式碼須符合 `rustfmt` 預設風格與 `clippy` 無警告。
```powershell
cargo fmt --check
cargo clippy --offline --all-targets
```
> - `cargo fmt --check` 有差異時，執行 `cargo fmt` 修正後再交付；不得帶著格式差異 commit。
> - `cargo clippy` 須 0 警告、0 錯誤。

### E. 依賴安全性稽核（Release 前必跑）
> 檢查 `Cargo.lock` 內所有相依套件是否出現已知安全漏洞（RustSec Advisory）。
```powershell
cargo audit
```
> - Release 前必須通過（**0 vulnerabilities**）；若出現 `unmaintained` 等 warning，須記錄於評估中並在必要時規劃替代套件遷移。

---

## 5. 封裝與發布流程（Release）

> 僅在使用者給出**明確包含「release」字樣**的指示（例如「可以 release」、「release 吧」）時才可執行；一般「ok」確認或單純 commit 請求不得自行觸發 Release。
> - **版本號遞增原則（SemVer）**：依正常語意版本邏輯遞增；小修正或局部調整僅動末位（patch，例如 `1.5.0` → `1.5.1`），除非有明確大型功能里程碑或使用者指定，否則不無故跳升次版本（minor）。
> - **驗收與發布分工**：由主 Agent 統籌整體流程，將獨立的建置、測試、規格／UX 審查等子任務平行派發給 `flash` 模型 subagent 執行。

1. **同步更新版本號**（例如 `1.2.1`）：
   - `Cargo.toml`（`version`）
   - `assets/app.rc`（`FILEVERSION`、`PRODUCTVERSION`、`FileVersion`、`ProductVersion`）
   - `assets/app.manifest`（`version`）
   - `installer/simple_stock.iss`（`AppVersion`、`VersionInfoVersion`、`OutputBaseFilename`）
   - `README.md`（如有功能異動與 `SHA256` 範例檔名，務必一併更新）
2. **本機建置、安全稽核與安裝檔驗證**：
   - 執行 `cargo audit` 確認依賴套件 **0 vulnerabilities**
   - 執行 `cargo build --release --offline`
   - 執行 `& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /Q "installer\simple_stock.iss"` 確認 `dist\StockTW-Setup-x64-vX.Y.Z.exe` 編譯成功
   - **安裝包保留規則（必做）**：每次於 `dist\` 產出或下載安裝包後，自動刪除較舊的檔案，`.exe` 與 `.msix` **各自僅保留最新的 4 個檔案**（`StockTW-Setup-x64-v*.exe` 留最新 4 檔，`StockTW-*.msix` 留最新 4 檔）：
     ```powershell
     Get-ChildItem "dist\StockTW-Setup-x64-v*.exe" | Sort-Object LastWriteTime -Descending | Select-Object -Skip 4 | Remove-Item -Force
     Get-ChildItem "dist\StockTW-*.msix" | Sort-Object LastWriteTime -Descending | Select-Object -Skip 4 | Remove-Item -Force
     ```
   - 視需要補跑一次 E2E 驗證並同步 `.exe` 至本機安裝路徑
3. **Commit、Tag 與推送觸發 CI**：
   ```powershell
   git add ...
   git commit -m "feat/fix: vX.Y.Z - ..."
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```
4. **等待 GitHub Actions 完成並更新 Release Notes**：
   - `.github/workflows/release.yml` 會以 Windows MSVC 自動編譯、打包安裝檔、產生 `SHA256SUMS.txt` 並建立 GitHub Release。
   - **資產規範**：僅提供 Windows 安裝檔（`StockTW-Setup-x64-vX.Y.Z.exe`）與 `SHA256SUMS.txt`，**不提供** Portable 免安裝版本。
   - 監控 CI 完成（`gh run watch <run_id> --exit-status`）後，**必須**撰寫繁體中文 Release Notes 並寫入該 Release，確認資產清單完整後才算發布完成。**不可只保留自動產生的 `Full Changelog` 連結。**
    - **撰寫方式**：依本次實際變更內容（`git log vPREV..vX.Y.Z`、`git diff`）整理，寫入暫存檔後執行 `gh release edit vX.Y.Z --title "vX.Y.Z" --notes-file <notes.md>`。
    - **Release 標題格式**：GitHub Release 標題須固定為 `vX.Y.Z`（不可加上 `Stock TW ` 等前綴），以維持版本列表一致性。
    - **內容格式**（精簡、面向使用者，無異動的區段可省略）：
      - `## 🛠 vX.Y.Z 更新內容` 標題
      - `### 新增`、`### 修正`、`### 改善`：條列使用者可感知的變化，說明「修了什麼、影響什麼情境」，不貼程式碼細節
      - `### 內部`：測試、重構等非使用者可見的異動（選填）
      - **不可**包含 `Full Changelog` 連結（結尾不放 `**Full Changelog**: ...`）
    - 寫入後以 `gh release view vX.Y.Z --json body,assets` 確認內容與資產皆正確。

---

## 6. 溝通規範

- 全程使用**繁體中文**回覆。
- 回覆保持精簡、重點條列，不重複貼出冗長內容。

---

## 7. 專案指定知識庫（NotebookLM）

- **知識庫名稱**：`Stock TW 開發知識庫`
- **Notebook ID**：`461922ad-655b-47ff-8202-7183aca35b17`
- **網址**：https://notebook.google.com/notebook/461922ad-655b-47ff-8202-7183aca35b17
- **使用方式**：當使用者要求查詢知識庫或需要參考專案背景、設計與歷史決策時，優先透過 `notebooklm` MCP（`notebook_query` / `notebook_get`）查詢此 Notebook ID。
- **團隊成員本機設定（每人一次）**：
  1. 安裝 CLI：`uv tool install notebooklm-mcp-cli`
  2. 登入已授權的 Google 帳號：`nlm login`
  3. 於全域 `~/.gemini/config/mcp_config.json` 加入（`uvx` 可跨電腦通用）：
     ```json
     {
       "mcpServers": {
         "notebooklm": {
           "command": "uvx",
           "args": ["--from", "notebooklm-mcp-cli", "notebooklm-mcp"],
           "env": { "NOTEBOOKLM_HL": "zh-TW" }
         }
       }
     }
     ```
