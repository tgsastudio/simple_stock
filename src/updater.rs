//! GitHub Releases 自動更新檢查模組
//! 連線查詢 `tgsastudio/simple_stock` 最新 Release 版本並與目前版本比對。

use crate::quote::build_agent;
use serde_json::Value;

const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/tgsastudio/simple_stock/releases/latest";

/// Microsoft Store 商品頁面協定連結（直接喚起 Store App 的 Stock TW 頁面）
pub const STORE_PROTOCOL_URL: &str = "ms-windows-store://pdp/?productid=9MX5CQC9PMW0";

/// 偵測目前是否執行於 Microsoft Store (MSIX) 套件容器中。
/// 透過 Windows 原生 `GetCurrentPackageFullName` 判斷，零額外依賴；
/// 亦支援透過環境變數 `STOCK_TW_FORCE_STORE=1` 模擬 Store 版以利本機測試。
pub fn is_microsoft_store_package() -> bool {
    if std::env::var_os("STOCK_TW_FORCE_STORE").is_some_and(|v| v == "1") {
        return true;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFullName(
            package_full_name_length: *mut u32,
            package_full_name: *mut u16,
        ) -> i32;
    }
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
    let mut len: u32 = 0;
    let rc = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
    rc == ERROR_SUCCESS || rc == ERROR_INSUFFICIENT_BUFFER
}

/// 自動檢查更新間隔：30 天（秒）
pub const AUTO_UPDATE_INTERVAL_SECS: i64 = 30 * 24 * 60 * 60;

/// 判斷距離上次檢查更新是否已超過 1 個月（30 天）
pub fn should_auto_check_update(last_check_ts: i64, now_ts: i64) -> bool {
    last_check_ts <= 0 || now_ts.saturating_sub(last_check_ts) > AUTO_UPDATE_INTERVAL_SECS
}

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub latest_version: String,
    pub download_url: String,
    pub has_update: bool,
}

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

pub fn check_for_updates(current_version: &str) -> Result<UpdateCheckResult, String> {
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
                download_url: "https://github.com/tgsastudio/simple_stock/releases".to_string(),
                has_update: false,
            });
        }
        Err(e) => return Err(format!("{e}")),
    };

    let body: Value = resp.into_json().map_err(|e| format!("{e}"))?;
    let tag = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or(current_version);
    let latest_clean = tag.trim().trim_start_matches(['v', 'V']).to_string();

    let mut download_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/tgsastudio/simple_stock/releases")
        .to_string();

    if let Some(assets) = body.get("assets").and_then(|v| v.as_array()) {
        for asset in assets {
            if let (Some(name), Some(url)) = (
                asset.get("name").and_then(|v| v.as_str()),
                asset.get("browser_download_url").and_then(|v| v.as_str()),
            ) {
                if name.to_ascii_lowercase().ends_with(".exe") {
                    download_url = url.to_string();
                    break;
                }
            }
        }
    }

    let has_update = parse_semver(&latest_clean) > parse_semver(current_version);
    Ok(UpdateCheckResult {
        latest_version: latest_clean,
        download_url,
        has_update,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_auto_update_interval_rule() {
        let now = 1_800_000_000i64;
        assert!(should_auto_check_update(0, now));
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
}
