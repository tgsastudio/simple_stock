# Stock TW UX 修正計畫（implementation-ready）

> 依 `docs/ux-audit/report.md` 四項缺口。全部改動集中於 `src/ui_win32.rs`、`src/dialogs.rs`、`src/win32_util.rs`、`src/i18n.rs`。
> 全程使用繁體中文註解；新增任何 UI 文字皆須以 `l10n!` 巨集補齊 4 語系（缺語系會編譯失敗）。

## 共通約束
- 不得刪除/覆蓋使用者 `config.dat`；維持 `asInvoker` 不提權。
- 所有 Win32 重入點（`open_*_dialog`、`MessageBoxW`、`SetForegroundWindow` 等）呼叫前，不可跨 `RefCell` 借用；沿用現有 `cell.borrow()` / `borrow_mut()` 區塊模式。
- 數字/百分比驗證沿用既有 `parse_optional_nonneg_decimal`（選填留空＝0 為正確語意，勿改）。
- 完成後必須：`cargo build --release --offline` 成功、`cargo test --offline` 全數通過（0 failed）。

---

## 變更 1：主視窗鍵盤無障礙（ui_win32.rs）優先度 高

### 1a. AppState 新增欄位
- `kbd_focus: Option<usize>`：鍵盤焦點所在的「可見清單索引」（以 `visible_indices()` 的 nth 表示，避免受篩選影響）。

### 1b. paint() 焦點環
- 於卡片繪製迴圈中，若 `Some(kbd_focus)` 對除此張可見卡片，於該卡 `card_r` 外緣以 `accent_blue`（深/淺色皆用 `rgb(96,165,250)`）畫 2px 焦點框（`draw_round_box` 先畫外框再畫卡片，或於卡片後以 `RoundRect` 描邊）。
- 浮動/標準模式皆適用；滑鼠移動後可選擇清除 `kbd_focus`（滑鼠操作時設為 None，鍵盤操作時設為 Some）。

### 1c. WM_KEYDOWN（main_wndproc 新增分支）
- `VK_UP` / `VK_DOWN`：在 `visible_indices()` 內移動 `kbd_focus`（初始 None→UP 取最後一張、DOWN 取第一張），並確保焦點卡捲入可視範圍（調整 `scroll_y` 使該卡完整顯示），`repaint()`。
- `VK_RETURN`：對 `kbd_focus` 卡呼叫 `open_stock_detail_window`（等同 `OpenQuote`）。
- `VK_DELETE` / `VK_BACK`：對 `kbd_focus` 卡先彈 `MB_YESNO` 確認（`ctx_delete` 文案），確認後走與 `show_context_menu` 的 `CMD_CTX_DELETE` 相同交易式刪除＋回滾＋`show_save_failed_alert`。
- `VK_LEFT` / `VK_RIGHT`：在 `[TwOnly, UsOnly, FxOnly]` 間切換 `market_filter`（沿用 `Filter` 分支的 needs_initial / save_and_sync / reset scroll 邏輯；抽出共用 helper 避免重複）。
- `VK_ESCAPE`：`PostMessageW(hwnd, WM_CLOSE, 0, 0)`。
- 其餘鍵：`DefWindowProcW`。
- 所有分支注意 `Rc` 重入安全（沿用 `main_wndproc` 開頭的 `Rc::from_raw` 保護）。

### 1d. 鍵盤提示（i18n）
- 新增 `hint_keyboard()`：繁「↑↓ 選取・Enter 詳情・E 持股・Del 移除・←→ 分頁」等 4 語系。
- 於底部狀態列右側（現 `refresh_label` 位置）在「有 KBD 焦點或滑鼠 hover 狀態列」時改顯示此提示；否則維持 `refresh_label`。保持單行 `DT_END_ELLIPSIS`。

---

## 變更 2：對話框關閉未警告未儲存變更（dialogs.rs）優先度 中

### 2a. 編輯持股（open_edit_position_dialog / edit_pos_wndproc）
- 記錄初始字串 `shares_init` / `cost_init`（已有）。
- 新增 dirty 判斷：目前 `ID_EP_SHARES`/`ID_EP_COST` 文字 trim 後 != 初始 trim → dirty。
- `ID_EP_CANCEL` / `IDCANCEL` / `WM_CLOSE`：若 dirty → 彈 `MB_YESNO`（標題 `edit_pos_title`，內容 `unsaved_changes_body()`）；回傳 IDYES 才 `done=true`，IDNO 則保留對話框（並 `SetFocus` 回焦點欄位）。

### 2b. 設定（open_settings_dialog / settings_wndproc）
- 建立初始快照：記錄初始 language/color/opacity/refresh/dark/top/smart/pause/usext/loss 值（可於建立控制項後讀回存成 struct 或比對 `st.cfg` 初始 clone）。
- `ID_SET_CANCEL` / `IDCANCEL` / `WM_CLOSE`：若任一控制項與初始不同 → `MB_YESNO`（標題 `settings_title`，內容 `unsaved_changes_body()`）；IDYES 才關閉，IDNO 保留。
- 注意：`ID_SET_SAVE` 成功路徑不提示，直接關閉（既有行為）。

### 2c. i18n 新增
- `unsaved_changes_title()`、`unsaved_changes_body()`（4 語系；內容如「您有未儲存的變更，確定要捨棄嗎？」）。

---

## 變更 3：錯誤訊息過長被截斷（ui_win32.rs + dialogs.rs + win32_util.rs）優先度 中

### 3a. HitTarget 與狀態列
- `HitTarget` 新增 `ErrorDetail`。
- paint() 底部狀態列：當 `error_text.is_some()` 時，文字改為 `format!("⚠ {} · {}", 原文, lang.hint_view_error())`（hint_view_error 4 語系，如「點擊查看詳情」），並 push `HitRect{ 狀態列左側矩形, ErrorDetail }`。
- `WM_LBUTTONDOWN` 命中 `ErrorDetail` → 呼叫 `open_error_detail_dialog(hwnd, err, &cfg)`。

### 3b. 錯誤詳情對話框（dialogs.rs 新增 `open_error_detail_dialog`）
- 唯讀多行 EDIT（`ES_READONLY | WS_VSCROLL | ES_MULTILINE`）顯示完整錯誤文字。
- 上方 `possible_causes()` 提示（4 語系：網路未連線／DNS／防火牆／服務暫時中斷）。
- 按鈕：`btn_copy_error()`（複製錯誤）、`btn_refresh()`（重新整理 → 呼叫傳入的 callback 或回傳訊號讓主視窗送 `ForceRefresh`）、`btn_close()`。
- 複製：win32_util 新增 `copy_to_clipboard(text: &str)`（`OpenClipboard`/`EmptyClipboard`/`SetClipboardData` CF_UNICODETEXT/`CloseClipboard`，全域記憶體配置）。

### 3c. i18n 新增
- `hint_view_error()`、`error_detail_title()`、`possible_causes()`、`btn_copy_error()`、`btn_refresh()`（4 語系）。

### 3d. 重新整理串接
- `open_error_detail_dialog` 回傳 `bool`（是否按了重新整理）；主視窗於呼叫後若為 true 則送 `WorkerCommand::ForceRefresh` 並設 `worker_status=Updating`、`repaint()`（沿用 `Refresh` 分支邏輯，抽 helper）。

---

## 變更 4：總收益列版面跳動（ui_win32.rs）優先度 低

- 目前 `compute_market_total_pnl` 回傳 None 時整列省略。
- 改為：在「非 FX 分頁」且該市場 `watchlist` 有股票但 `compute_market_total_pnl` 為 None（無持股）時，仍畫一條**與總收益列同高（`self.sc(26)`）**的提示列，內容 `hint_no_position_summary()`（4 語系，如「尚未設定持股收益，點擊卡片『持股』按鈕開始」），色 `text_muted`，`draw_round_box` 同 `card_col`/`card_border`，`y += sum_h + sc(6)`。
- i18n 新增 `hint_no_position_summary()`。

---

## 驗收標準（由主代理執行）
1. `cargo build --release --offline` 成功（0 error）。
2. `cargo test --offline`：`test result: ok. N passed; 0 failed`。
3. 程式碼走查確認：
   - [ ] main_wndproc 有 WM_KEYDOWN，含 ↑↓/Enter/Del(含確認)/←→/Esc；paint 有焦點環。
   - [ ] 兩個對話框 cancel/close 有 dirty 判斷 + MB_YESNO 確認。
   - [ ] 狀態列錯誤可點擊開啟詳情；詳情含完整錯誤+複製+重新整理；win32_util 有 copy_to_clipboard。
   - [ ] 無持股時有固定高度提示列。
   - [ ] 所有新增 UI 文字皆 4 語系（grep 確認無缺漏、編譯通過即佐證）。
   - [ ] 無跨 RefCell 借用的重入風險（borrow 區塊化）。
4. 不得修改 `config.dat`、不得改 `app.manifest` 提權設定。

## 環境（cargo 前置）
```powershell
$mingw = (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -Directory | Select-Object -First 1).FullName
$env:PATH = "$env:USERPROFILE\.cargo\bin;$mingw;$env:PATH"
cargo build --release --offline
cargo test --offline
```