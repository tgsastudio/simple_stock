# 可用性工程規範（Usability Engineering Requirements）

每項功能都必須針對真實使用情境設計，
而不僅僅是順利的正常路徑（Happy Path）。

## 1. 輸入驗證（Input Validation）
- 驗證輸入型別與允許的格式。
- 提供清楚明確的驗證回饋。
- 阻止無效資料被送出。
- 驗證失敗時保留使用者已輸入的內容。
- 使用合適的輸入型別與輸入模式。
- 同時在前端與後端進行驗證。
- 不可僅依賴系統或瀏覽器原生的基本驗證。

## 2. 操作回饋（Operation Feedback）
每個具實質影響的使用者操作都必須提供明確回饋。

範例：
- 載入中（Loading）
- 處理中（Processing）
- 成功（Success）
- 失敗（Failure）
- 警告（Warning）

絕不讓使用者不確定操作是否已經成功。

## 3. 錯誤處理（Error Handling）
- 以使用者易懂的語言說明發生了什麼問題。
- 建議使用者如何解決該問題。
- 保留使用者已輸入的內容與尚未儲存的編輯工作。
- 失敗後絕不靜默關閉對話框。
- 在伺服端／寫檔尚未確認成功前，絕不回報成功。

## 4. 對話框與表單行為（Dialog and Form Behavior）
- 僅在作業成功完成或使用者明確取消時才關閉對話框。
- 儲存失敗時必須保持對話框開啟。
- 發生 API 或網路錯誤後保留表單內的輸入值。
- 捨棄未儲存的變更前應先警告使用者。

## 5. 邊界條件（Edge Cases）
必須考量以下情境：
- 空白輸入（Empty input）
- 無效輸入（Invalid input）
- 邊界值（Boundary values）
- 重複送出（Duplicate submissions）
- 網路中斷（Network interruption）
- 伺服器錯誤（Server errors）
- 權限錯誤（Permission errors）
- 工作階段過期（Session expiration）
- 回應緩慢（Slow responses）
- 並行更新（Concurrent updates）

## 6. 狀態管理（State Management）
每個互動元件都必須明確定義其相關狀態：

- 初始（Initial）
- 編輯中（Editing）
- 無效（Invalid）
- 送出中（Submitting）
- 成功（Success）
- 失敗（Failure）
- 停用（Disabled）
- 空狀態（Empty）

## 7. UX 驗收標準（UX Acceptance Criteria）
在功能實作完成前，必須驗證以下項目：
- 驗證正常使用者流程。
- 驗證無效輸入時的行為。
- 驗證失敗後的復原流程。
- 驗證資料與輸入內容的保留。
- 驗證載入中與成功的回饋提示。
- 驗證鍵盤操作與無障礙（Accessibility）行為。

不可僅因主要功能正常運作就視為開發完成。
