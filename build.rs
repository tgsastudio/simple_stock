// Build script to embed the Windows application icon (.ico) and version info into simple_stock.exe.
// Supports both MinGW/GNU (windres) and MSVC (rc.exe via PATH or Windows SDK).
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver_dir in versions {
            let candidate = ver_dir.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_windres() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "windres.exe"
    } else {
        "windres"
    };
    // 1. Check PATH
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    // 2. WinGet installation path (sorted descending to prefer newest)
    if cfg!(windows) {
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let winget_packages = Path::new(&local_app_data).join(r"Microsoft\WinGet\Packages");
            if let Ok(entries) = fs::read_dir(winget_packages) {
                let mut dirs: Vec<PathBuf> = entries
                    .flatten()
                    .filter(|e| {
                        e.file_name()
                            .to_string_lossy()
                            .starts_with("BrechtSanders.WinLibs")
                    })
                    .map(|e| e.path())
                    .collect();
                dirs.sort();
                for dir in dirs.into_iter().rev() {
                    let candidate = dir.join("mingw64").join("bin").join(exe_name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        // 3. Common installation paths
        let candidates = [
            r"C:\mingw64\bin\windres.exe",
            r"C:\msys64\mingw64\bin\windres.exe",
            r"C:\Program Files\mingw64\bin\windres.exe",
        ];
        for p in candidates {
            let path = PathBuf::from(p);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn detect_dev_build() -> bool {
    println!("cargo:rerun-if-env-changed=GITHUB_REF");
    println!("cargo:rerun-if-env-changed=STOCK_TW_RELEASE");

    // 明確指定本機正式版建置
    if env::var("STOCK_TW_RELEASE").as_deref() == Ok("1") {
        return false;
    }

    // GitHub Actions 正式 tag 發布時，GITHUB_REF 為 refs/tags/vX.Y.Z
    let pkg_ver = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    if env::var("GITHUB_REF").as_deref() == Ok(format!("refs/tags/v{pkg_ver}").as_str()) {
        return false;
    }

    // 其餘本機或非正式 tag 建置一律視為 dev
    true
}

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!(
        "cargo:rustc-env=STOCK_TW_IS_DEV={}",
        if detect_dev_build() { "1" } else { "0" }
    );

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let out_dir = env::var("OUT_DIR").unwrap();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let rc_exe =
            find_rc_exe().expect("Could not locate Windows SDK rc.exe to embed application icon");
        let res_file = Path::new(&out_dir).join("app_icon.res");
        let status = Command::new(&rc_exe)
            .args(["/fo", res_file.to_str().unwrap(), "assets/app.rc"])
            .status()
            .expect("Failed to execute rc.exe");
        assert!(status.success(), "rc.exe failed with status {status}");
        println!(
            "cargo:rustc-link-arg-bin=simple_stock={}",
            res_file.display()
        );
        println!("cargo:rustc-link-arg-bin=simple_stock=/MANIFEST:NO");
    } else {
        let res_obj = Path::new(&out_dir).join("app_icon.o");
        let fallback = if cfg!(windows) {
            "windres.exe"
        } else {
            "windres"
        };
        let windres = find_windres().unwrap_or_else(|| PathBuf::from(fallback));
        let mut cmd = Command::new(&windres);
        // windres 內部會呼叫 gcc 作為預處理器，確保其所在目錄在子行程 PATH 中
        if let Some(bin_dir) = windres.parent().filter(|p| !p.as_os_str().is_empty()) {
            let current_path = env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![bin_dir.to_path_buf()];
            paths.extend(env::split_paths(&current_path));
            if let Ok(joined) = env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
        let status = cmd
            .args([
                "assets/app.rc",
                "-O",
                "coff",
                "-o",
                res_obj.to_str().unwrap(),
            ])
            .status()
            .expect("Failed to execute windres");
        assert!(status.success(), "windres failed with status {status}");
        println!(
            "cargo:rustc-link-arg-bin=simple_stock={}",
            res_obj.display()
        );
    }
}
