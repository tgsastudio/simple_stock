//! Stock TW 程式進入點
//! 採用純 Windows 原生 Win32 GDI 精修介面（無 OpenGL、無內嵌字型檔），
//! 兼顧極低記憶體佔用（~6–15 MB）與細膩深色介面質感，並建立具名 Mutex 配合安裝升級。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod detail_window;
mod dialogs;
mod gdi_util;
mod i18n;
mod market_hours;
mod quote;
mod storage;
mod ui_win32;
mod updater;
mod win32_util;
mod worker;

struct SingleInstanceGuard(windows_sys::Win32::Foundation::HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

fn wake_existing_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetLastActivePopup, IsIconic, IsWindow, SW_RESTORE, SW_SHOW,
        SetForegroundWindow, ShowWindow,
    };

    let cls = win32_util::to_wide("StockTW_MainWindow_v2");
    for attempt in 0..5 {
        let existing = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
        if !existing.is_null() {
            unsafe {
                if IsIconic(existing) != 0 {
                    ShowWindow(existing, SW_RESTORE);
                } else {
                    ShowWindow(existing, SW_SHOW);
                }
                win32_util::ensure_window_and_popup_on_screen(existing);
                let popup = GetLastActivePopup(existing);
                let fg = if !popup.is_null() && IsWindow(popup) != 0 {
                    popup
                } else {
                    existing
                };
                SetForegroundWindow(fg);
            }
            return;
        }
        if attempt < 4 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

fn acquire_named_single_instance(
    mutex_name: &str,
    wake_on_conflict: bool,
) -> Option<SingleInstanceGuard> {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE,
    };

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *mut core::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> HANDLE;
    }

    let name = win32_util::to_wide(mutex_name);
    unsafe {
        let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        let err = GetLastError();
        if handle.is_null() {
            if err == ERROR_ACCESS_DENIED && wake_on_conflict {
                wake_existing_window();
            }
            return None;
        }
        let guard = SingleInstanceGuard(handle);
        if err == ERROR_ALREADY_EXISTS {
            if wake_on_conflict {
                wake_existing_window();
            }
            return None;
        }
        Some(guard)
    }
}

/// 建立本機具名 Mutex，供單一執行個體檢查與 Inno Setup 安裝程式透過 Restart Manager 偵測升級。
/// 若已有執行中的實例，會喚醒原本的主視窗並回傳 `None` 結束本次重複啟動。
fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    acquire_named_single_instance("Local\\simple_stock_app_mutex", true)
}

#[cfg(target_os = "windows")]
fn harden_dll_search_path() {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetDefaultDllDirectories(directory_flags: u32) -> i32;
    }
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    harden_dll_search_path();
    let Some(_app_mutex) = acquire_single_instance() else {
        return;
    };
    ui_win32::run_win32_app();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_single_instance_mutex_exclusivity_and_reacquire_after_drop() {
        let mutex_name = format!("Local\\simple_stock_unit_test_mutex_{}", std::process::id());
        let first = acquire_named_single_instance(&mutex_name, false);
        assert!(first.is_some(), "first mutex acquisition should succeed");

        let second = acquire_named_single_instance(&mutex_name, false);
        assert!(
            second.is_none(),
            "second acquisition while held should return None"
        );

        drop(first);

        let third = acquire_named_single_instance(&mutex_name, false);
        assert!(third.is_some(), "re-acquisition after Drop should succeed");
    }
}
