# 安全性政策（Security Policy）

## 支援版本

本專案僅維護最新發布版本，舊版請先升級後再回報問題。

| 版本 | 支援狀態 |
| --- | --- |
| 1.4.x（最新） | ✅ 接受回報並修正 |
| 1.3.x 及更早 | ❌ 不再維護，請更新至最新版 |

## 回報安全性問題

**請勿**在公開的 Issues 中揭露安全性漏洞。請改用 GitHub 的私人回報管道：

👉 [Private vulnerability report](https://github.com/tgsastudio/simple_stock/security/advisories/new)

回報時請盡量包含：

- 問題類型（例如：資料外洩、權限提升、更新流程竄改、記憶體安全）
- 受影響版本與 Windows 版本
- 重現步驟或概念驗證（PoC）
- 實際影響與你認為的嚴重程度

## 處理流程

| 階段 | 說明 |
| --- | --- |
| 確認 | 收到回報後盡量於 7 天內回覆 |
| 評估 | 判斷影響範圍與嚴重程度，必要時與你確認細節 |
| 修正 | 於後續版本修正，並在 Release Notes 標註 |
| 公開 | 修正釋出後再公開細節（協調揭露），可依意願列名致謝 |

本專案為個人維護的免費開源專案，處理時程採善意努力（best-effort），恕無法提供獎金。

## 安全設計

- **不收集資料**：無帳號、無追蹤、無廣告，不上傳自選股、持股或任何個人資料。
- **本機加密**：設定與持股以 Windows DPAPI 加密儲存於 `%APPDATA%\tgsastudio\simple_stock\config\config.dat`，檔案不含明文。
- **唯讀網路請求**：僅對公開報價與匯率端點（TWSE／TPEx、鉅亨網、Yahoo Finance）及 GitHub Releases 發出唯讀 HTTPS 請求。
- **不要求管理員權限**：`asInvoker` 執行、安裝程式 `PrivilegesRequired=lowest`，不觸發 UAC 提權。
- **可驗證的發布**：所有安裝檔皆由 GitHub Actions 以公開原始碼編譯，並隨附 `SHA256SUMS.txt` 供比對。

## 不在範圍內

- 報價、匯率資料本身的延遲、錯誤或中斷（資料來源為第三方公開端點）。
- 未購買商業簽章憑證導致的 SmartScreen 提示（屬預期行為，可自行比對 SHA256）。
- 需要本機管理員權限、實體接觸或已遭入侵系統才能觸發的問題。
- 第三方服務（GitHub、Yahoo Finance、鉅亨網、臺灣銀行）自身的漏洞。

## 授權

本專案採用 [MIT License](LICENSE)。
