//! GitHub Releases 自動更新檢查模組
//! 連線查詢 `tgsastudio/simple_stock` 最新 Release 版本並與目前版本比對。

use crate::i18n::UpdateError;
use crate::quote::{MAX_JSON_RESPONSE_BYTES, build_agent, is_timeout_error, read_json_limited};
use crate::win32_util::open_url_in_browser;
use serde_json::Value;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/tgsastudio/simple_stock/releases/latest";

/// Microsoft Store 商品頁面協定連結（直接喚起 Store App 的 Stock TW 頁面）
pub const STORE_PROTOCOL_URL: &str = "ms-windows-store://pdp/?productid=9MX5CQC9PMW0";

/// Microsoft Store 網頁版商品頁面（當 Store App 無法喚起時作為備援）
pub const STORE_WEB_URL: &str = "https://apps.microsoft.com/detail/9MX5CQC9PMW0";

/// GitHub Releases 網頁（安全退回連結使用）
pub const GITHUB_RELEASES_WEB_URL: &str = "https://github.com/tgsastudio/simple_stock/releases";
/// GitHub Wiki 網頁（供 Store 版「前往網站」與「問題回報」按鈕開啟）
pub const GITHUB_WIKI_URL: &str = "https://github.com/tgsastudio/simple_stock/wiki";
const GITHUB_REPO_URL_PREFIX: &str = "https://github.com/tgsastudio/simple_stock/";
const GITHUB_RELEASE_DOWNLOAD_URL_PREFIX: &str =
    "https://github.com/tgsastudio/simple_stock/releases/download/";

#[cfg(test)]
use crate::win32_util::should_force_store_from_env;

/// 偵測目前是否執行於 Microsoft Store (MSIX) 套件容器中。
/// 委派 `win32_util::is_microsoft_store_or_forced()` 確保與開機自動啟動判斷完全一致。
pub fn is_microsoft_store_package() -> bool {
    crate::win32_util::is_microsoft_store_or_forced()
}

/// 喚起 Microsoft Store 檢查更新；若系統未安裝或無法啟動 Store App，自動改以瀏覽器開啟網頁版商店頁面
pub fn open_store_update_page() -> bool {
    if open_url_in_browser(STORE_PROTOCOL_URL) {
        return true;
    }
    open_url_in_browser(STORE_WEB_URL)
}

/// 自動檢查更新間隔：30 天（秒）
pub const AUTO_UPDATE_INTERVAL_SECS: i64 = 30 * 24 * 60 * 60;

/// 判斷距離上次檢查更新是否已超過 1 個月（30 天）；若系統時鐘曾往回調導致 `last_check_ts > now_ts` 亦重新檢查
pub fn should_auto_check_update(last_check_ts: i64, now_ts: i64) -> bool {
    last_check_ts <= 0
        || last_check_ts > now_ts
        || now_ts.saturating_sub(last_check_ts) > AUTO_UPDATE_INTERVAL_SECS
}

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub latest_version: String,
    pub download_url: String,
    pub has_update: bool,
}

/// 僅解析 `major.minor.patch` 三段數字；預發行後綴（如 `-rc1`）與第 4 段以後會被忽略。
/// 本專案發布版本號固定為 `X.Y.Z`，故不比較預發行標籤。
fn parse_semver(s: &str) -> (u32, u32, u32) {
    let clean = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    (major, minor, patch)
}

fn parse_github_release_json(body: &Value, current_version: &str) -> UpdateCheckResult {
    let tag = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(current_version);
    let latest_clean = tag.trim_start_matches(['v', 'V']).to_string();

    let mut download_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with(GITHUB_REPO_URL_PREFIX) && !u.contains(".."))
        .unwrap_or(GITHUB_RELEASES_WEB_URL)
        .to_string();

    if let Some(assets) = body.get("assets").and_then(|v| v.as_array()) {
        for asset in assets {
            if let (Some(name), Some(url)) = (
                asset.get("name").and_then(|v| v.as_str()),
                asset.get("browser_download_url").and_then(|v| v.as_str()),
            ) && name.to_ascii_lowercase().ends_with(".exe")
                && url.starts_with(GITHUB_RELEASE_DOWNLOAD_URL_PREFIX)
                && !url.contains("..")
            {
                download_url = url.to_string();
                break;
            }
        }
    }

    let has_update = parse_semver(&latest_clean) > parse_semver(current_version);
    UpdateCheckResult {
        latest_version: latest_clean,
        download_url,
        has_update,
    }
}

pub fn check_for_updates(current_version: &str) -> Result<UpdateCheckResult, UpdateError> {
    let agent = build_agent();
    let resp = match agent
        .get(GITHUB_LATEST_RELEASE_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(404, _)) => {
            return Ok(UpdateCheckResult {
                latest_version: current_version.to_string(),
                download_url: GITHUB_RELEASES_WEB_URL.to_string(),
                has_update: false,
            });
        }
        Err(ureq::Error::Status(code, _)) => return Err(UpdateError::HttpStatus(code)),
        Err(ureq::Error::Transport(t)) => {
            if is_timeout_error(&t) {
                return Err(UpdateError::Timeout);
            }
            return Err(UpdateError::Network);
        }
    };

    let body: Value = read_json_limited(resp, MAX_JSON_RESPONSE_BYTES)
        .map_err(|_| UpdateError::InvalidResponse)?;
    Ok(parse_github_release_json(&body, current_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn test_auto_update_interval_rule() {
        let now = 1_800_000_000i64;
        assert!(should_auto_check_update(0, now));
        assert!(should_auto_check_update(now + 60, now));
        assert!(!should_auto_check_update(now - 100, now));
        assert!(!should_auto_check_update(
            now - AUTO_UPDATE_INTERVAL_SECS,
            now
        ));
        assert!(should_auto_check_update(
            now - AUTO_UPDATE_INTERVAL_SECS - 1,
            now
        ));
    }

    #[test]
    fn test_store_package_detection_does_not_panic() {
        // 本機 cargo test 環境為未封裝 Win32 執行檔，應回傳 false
        assert!(!is_microsoft_store_package());
    }

    #[test]
    fn test_force_store_env_flag() {
        assert!(!should_force_store_from_env(None));
        assert!(!should_force_store_from_env(Some(OsStr::new(""))));
        assert!(!should_force_store_from_env(Some(OsStr::new("0"))));
        assert!(!should_force_store_from_env(Some(OsStr::new("true"))));
        assert!(should_force_store_from_env(Some(OsStr::new("1"))));
    }

    #[test]
    fn test_parse_semver_and_edge_cases() {
        assert_eq!(parse_semver("1.4.3"), (1, 4, 3));
        assert_eq!(parse_semver("v1.4.10"), (1, 4, 10));
        assert_eq!(parse_semver("V2.0.1-rc1"), (2, 0, 1));
        assert_eq!(parse_semver("1.5"), (1, 5, 0));
        assert_eq!(parse_semver(""), (0, 0, 0));
        assert_eq!(parse_semver("invalid"), (0, 0, 0));
        assert!(parse_semver("v1.4.10") > parse_semver("v1.4.2"));
    }

    #[test]
    fn test_parse_github_release_json_variants() {
        // 1. 發現新版且有 .exe 安裝檔
        let newer = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                { "name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/SHA256SUMS.txt" },
                { "name": "StockTW-Setup-x64-v1.5.0.exe", "browser_download_url": "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/StockTW-Setup-x64-v1.5.0.exe" }
            ]
        });
        let res = parse_github_release_json(&newer, "1.4.3");
        assert!(res.has_update);
        assert_eq!(res.latest_version, "1.5.0");
        assert_eq!(
            res.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/StockTW-Setup-x64-v1.5.0.exe"
        );

        // 2. 有新版但無 .exe 資產時，退回 html_url
        let no_exe = serde_json::json!({
            "tag_name": "v1.4.4",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.4.4",
            "assets": [
                { "name": "source.zip", "browser_download_url": "https://example.com/source.zip" }
            ]
        });
        let res2 = parse_github_release_json(&no_exe, "1.4.3");
        assert!(res2.has_update);
        assert_eq!(
            res2.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/tag/v1.4.4"
        );

        // 3. 遠端版本等於目前版本
        let same = serde_json::json!({
            "tag_name": "v1.4.3",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.4.3"
        });
        let res3 = parse_github_release_json(&same, "1.4.3");
        assert!(!res3.has_update);

        // 4. JSON 缺欄位時安全退回
        let empty = serde_json::json!({});
        let res4 = parse_github_release_json(&empty, "1.4.3");
        assert!(!res4.has_update);
        assert_eq!(res4.latest_version, "1.4.3");
        assert_eq!(res4.download_url, GITHUB_RELEASES_WEB_URL);
    }

    #[test]
    fn test_untrusted_download_url_falls_back_to_releases_page() {
        // Unverified .exe asset URL must not overwrite a valid prefix-checked html_url
        let evil_asset_valid_html = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                { "name": "StockTW-Setup.exe", "browser_download_url": "https://evil.example.com/Setup.exe" }
            ]
        });
        let res1 = parse_github_release_json(&evil_asset_valid_html, "1.4.3");
        assert_eq!(
            res1.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0"
        );

        let evil_html = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "http://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0"
        });
        let res2 = parse_github_release_json(&evil_html, "1.4.3");
        assert_eq!(res2.download_url, GITHUB_RELEASES_WEB_URL);

        // Blank/whitespace tag_name falls back to current_version
        let blank_tag = serde_json::json!({
            "tag_name": "   ",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0"
        });
        let res3 = parse_github_release_json(&blank_tag, "1.4.3");
        assert_eq!(res3.latest_version, "1.4.3");
        assert!(!res3.has_update);

        // Non-/releases/download/ .exe URL (e.g. blob/main) must be rejected
        let blob_exe = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                { "name": "foo.exe", "browser_download_url": "https://github.com/tgsastudio/simple_stock/blob/main/foo.exe" }
            ]
        });
        let res4 = parse_github_release_json(&blob_exe, "1.4.3");
        assert_eq!(
            res4.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0"
        );

        // Path traversal ("..") in browser_download_url or html_url must be rejected
        let traversal_asset = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                { "name": "foo.exe", "browser_download_url": "https://github.com/tgsastudio/simple_stock/releases/download/../../evil/foo.exe" }
            ]
        });
        let res5 = parse_github_release_json(&traversal_asset, "1.4.3");
        assert_eq!(
            res5.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0"
        );

        let traversal_html = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/../evil"
        });
        let res6 = parse_github_release_json(&traversal_html, "1.4.3");
        assert_eq!(res6.download_url, GITHUB_RELEASES_WEB_URL);
    }

    #[test]
    fn test_parse_github_release_json_downgrade_uppercase_exe_fallback_and_v_only_tag() {
        // 1. 遠端版本低於目前版本 -> has_update == false
        let older = serde_json::json!({
            "tag_name": "v1.4.2",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.4.2"
        });
        let res_older = parse_github_release_json(&older, "1.4.3");
        assert!(!res_older.has_update);
        assert_eq!(res_older.latest_version, "1.4.2");

        // 2. 大寫 .EXE 副檔名仍應辨識為合法安裝檔資產
        let upper_exe = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                {
                    "name": "StockTW-Setup-x64-v1.5.0.EXE",
                    "browser_download_url": "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/StockTW-Setup-x64-v1.5.0.EXE"
                }
            ]
        });
        let res_upper = parse_github_release_json(&upper_exe, "1.4.3");
        assert!(res_upper.has_update);
        assert_eq!(
            res_upper.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/StockTW-Setup-x64-v1.5.0.EXE"
        );

        // 3. 第一個 .exe 來源不可信時，應繼續尋找並採用第二個可信的 .exe
        let fallback_second = serde_json::json!({
            "tag_name": "v1.5.0",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v1.5.0",
            "assets": [
                {
                    "name": "Untrusted.exe",
                    "browser_download_url": "https://evil.example.com/Untrusted.exe"
                },
                {
                    "name": "Trusted.exe",
                    "browser_download_url": "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/Trusted.exe"
                }
            ]
        });
        let res_second = parse_github_release_json(&fallback_second, "1.4.3");
        assert_eq!(
            res_second.download_url,
            "https://github.com/tgsastudio/simple_stock/releases/download/v1.5.0/Trusted.exe"
        );

        // 4. tag_name 僅為 "v" 時，去除前綴後為空字串且不會誤報有更新
        let v_only = serde_json::json!({
            "tag_name": "v",
            "html_url": "https://github.com/tgsastudio/simple_stock/releases/tag/v"
        });
        let res_v = parse_github_release_json(&v_only, "1.4.3");
        assert_eq!(res_v.latest_version, "");
        assert!(!res_v.has_update);
    }
}
