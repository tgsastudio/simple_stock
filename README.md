# Stock TW

輕量化 Windows 10 / 11 (x64) 即時看盤 Dashboard 軟體（支援台股、美股與貨幣匯率），以純原生 Rust 開發，資源使用優化至極小，且無須登入、0廣告與資料收集，完全保護你的隱私!

<div align="center">

[![Latest Release](https://img.shields.io/github/v/release/tgsastudio/simple_stock?style=flat-square&color=2563EB&label=Download)](https://github.com/tgsastudio/simple_stock/releases/latest)
[![Total Downloads](https://img.shields.io/github/downloads/tgsastudio/simple_stock/total?style=flat-square&color=10B981&label=Total%20Downloads)](https://somsubhra.github.io/github-release-stats/?username=tgsastudio&repository=simple_stock)
[![Latest Downloads](https://img.shields.io/github/downloads/tgsastudio/simple_stock/latest/total?style=flat-square&color=6366F1&label=Latest%20Downloads)](https://github.com/tgsastudio/simple_stock/releases/latest)
[![Release Date](https://img.shields.io/github/release-date/tgsastudio/simple_stock?style=flat-square&color=F59E0B&label=Updated)](https://github.com/tgsastudio/simple_stock/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-0EA5E9?style=flat-square)](https://github.com/tgsastudio/simple_stock/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-22C55E?style=flat-square)](LICENSE)

![Stock TW 主視窗與當日走勢詳情視窗](assets/showcase.png)

**不到 1 MB 執行檔 · 6–8 MB 記憶體 · 待機 0% CPU · 加密本機儲存 · 是想要快速看盤又注重隱私的好選擇**

</div>

---

## 下載安裝
請至 [GitHub Releases](https://github.com/tgsastudio/simple_stock/releases/latest) 下載最新版本的 Windows 安裝檔（`StockTW-Setup-x64-v*.exe`）：
- 支援 **Windows 10 / Windows 11 (64-bit)**，安裝與解除安裝精靈自動跟隨系統語系（繁體中文 / English）。
- 支援**舊版無痛覆蓋升級**，自動保留已儲存的自選股、持股成本與個人化設定。
- 解除安裝時可自由選擇**保留或刪除**個人設定資料（選擇保留後，未來重新安裝會自動載入）。

## 核心特色
- **極致輕量省電**：純原生 Win32 GDI 雙緩衝繪製（支援深/淺色主題與高 DPI），執行檔約 **0.9 MB**、記憶體僅 **6–8 MB**、待機 CPU 接近 **0%**。
- **台美股免登入即時報價**：台股（上市/上櫃/ETF）與美股（NASDAQ/NYSE/ETF/指數）開箱即用，無須帳號或 API Key，0資料收集上傳。
- **即時貨幣匯率與快速換匯**：支援「台股 / 美股 / 匯率」三分頁切換（預設 `USD/TWD`、`JPY/TWD`、`CNY/TWD`，可自由新增多國貨幣對與拖曳排序），提供 24/5 國際即期即時匯率、雙向「快速換匯計算機」與右鍵一鍵開啟臺灣銀行官網牌告。
- **個股詳情與當日走勢圖**：點擊個股開啟獨立詳情視窗，提供昨收基準上下分色折線圖、成交量、十字查價與開/休市狀態標記。
- **標準 / 浮動雙模式**：支援桌面浮動小工具（25%–100% 透明度與置頂）、市場分頁、拖曳排序與多螢幕位置自動記憶。
- **持股管理與即時損益**：支援線上搜尋加股，並依現價即時計算單檔與總投資組合（TWD / USD）未實現損益與報酬率。
- **智慧省電與隱私安全**：台美股與外匯 24/5 開盤時段自動感知、休市與最小化自動暫停；設定與持股採 **Windows DPAPI** 本機加密儲存，支援 4 國語系（繁中 / 簡中 / 英文 / 日文，不符預設英文）與開機自動啟動。

## 建置與測試（開發者）
```powershell
# 編譯 Release 最佳化版本
cargo build --release

# 執行單元測試（DPAPI 加解密 + 台美股即時報價與收益計算）
cargo test -- --nocapture

# 執行 10 項全功能自動化 Win32 E2E 測試（自動備份與還原個人設定檔）
powershell -NoProfile -ExecutionPolicy Bypass -File tests\e2e_win32.ps1

# 使用 Inno Setup 打包 Windows 安裝檔（輸出至 dist/）
ISCC.exe installer\simple_stock.iss
```

## Windows SmartScreen 提示說明與檔案驗證

本專案為免費開源個人專案，目前尚未購買商業程式碼簽章憑證，因此初次執行安裝檔時，Windows Defender SmartScreen 可能會顯示「Windows 已保護您的電腦」提示：

1. 點擊提示視窗中的 **「其他資訊（More info）」** → **「仍要執行（Run anyway）」** 即可正常安裝。
2. 每次 GitHub Release 皆由 GitHub Actions 公開原始碼自動編譯打包，並隨附 `SHA256SUMS.txt`，您可在 PowerShell 中驗證下載檔案完整性：
   ```powershell
   Get-FileHash .\StockTW-Setup-x64-v1.4.3.exe -Algorithm SHA256
   ```

## Privacy Notice & License

- **Privacy**: This program will **not** transfer any user information, watchlist, holdings, or personal data to other networked systems. All user preferences and holdings are stored exclusively on the local device and encrypted using Windows DPAPI. The application only performs read-only HTTPS requests to public market quote and exchange rate endpoints (Cnyes, TWSE/TPEx, Yahoo Finance) and GitHub Releases (when manually checking for updates).
- **License**: Released under the [MIT License](LICENSE).
