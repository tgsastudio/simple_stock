//! 安全本機儲存模組
//! 使用 Windows 原生 DPAPI (`CryptProtectData` / `CryptUnprotectData`) 搭配應用程式專屬熵值，
//! 確保自選股與持股成本在磁碟上為密文，防止其他使用者或其他程式讀取。

use crate::i18n::SaveError;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// 加密檔案識別檔頭（用於辨識合法的 Stock TW 加密設定檔）
const MAGIC_HEADER: &[u8; 5] = b"SSTK\x01";
/// 應用程式專屬額外熵值（即使其他程式同帳號呼叫 DPAPI，缺少此熵值仍無法解密）
const APP_ENTROPY: &[u8] = b"simple_stock::tgsastudio::dpapi::v1::#9F4A7C2E";

#[cfg(target_os = "windows")]
mod dpapi {
    use super::APP_ENTROPY;
    use crate::i18n::SaveError;
    use std::ptr;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x01;

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *const core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *const core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    pub fn encrypt(plaintext: &[u8]) -> Result<Vec<u8>, SaveError> {
        let cb_in = u32::try_from(plaintext.len()).map_err(|_| SaveError::InputTooLarge)?;
        // DPAPI 對輸入 blob 僅讀取不寫入，`*mut` 強轉只為符合 FFI 簽章
        let in_blob = DataBlob {
            cb_data: cb_in,
            pb_data: plaintext.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            cb_data: APP_ENTROPY.len() as u32,
            pb_data: APP_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                ptr::null(),
                &entropy_blob,
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };

        if ok == 0 {
            if !out_blob.pb_data.is_null() {
                unsafe {
                    LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
                }
            }
            return Err(SaveError::DpapiFailed);
        }

        if out_blob.cb_data == 0 || out_blob.pb_data.is_null() {
            if !out_blob.pb_data.is_null() {
                unsafe {
                    LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
                }
            }
            return Err(SaveError::DpapiFailed);
        }

        let result = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            let vec = slice.to_vec();
            LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            vec
        };
        Ok(result)
    }

    pub fn decrypt(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        let cb_in = u32::try_from(ciphertext.len())
            .map_err(|_| "DPAPI input exceeds u32::MAX".to_string())?;
        let in_blob = DataBlob {
            cb_data: cb_in,
            pb_data: ciphertext.as_ptr() as *mut u8,
        };
        let entropy_blob = DataBlob {
            cb_data: APP_ENTROPY.len() as u32,
            pb_data: APP_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                ptr::null_mut(),
                &entropy_blob,
                ptr::null_mut(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };

        if ok == 0 {
            if !out_blob.pb_data.is_null() {
                unsafe {
                    LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
                }
            }
            return Err("DPAPI CryptUnprotectData failed".to_string());
        }

        if out_blob.cb_data == 0 || out_blob.pb_data.is_null() {
            if !out_blob.pb_data.is_null() {
                unsafe {
                    LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
                }
            }
            if out_blob.cb_data == 0 {
                return Ok(Vec::new());
            }
            return Err("DPAPI CryptUnprotectData returned null buffer".to_string());
        }

        let result = unsafe {
            let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize);
            let vec = slice.to_vec();
            LocalFree(out_blob.pb_data as *mut core::ffi::c_void);
            vec
        };
        Ok(result)
    }
}

pub fn encrypt_bytes(plaintext: &[u8]) -> Result<Vec<u8>, SaveError> {
    #[cfg(target_os = "windows")]
    {
        let mut out = Vec::with_capacity(MAGIC_HEADER.len() + plaintext.len() + 256);
        out.extend_from_slice(MAGIC_HEADER);
        out.extend_from_slice(&dpapi::encrypt(plaintext)?);
        Ok(out)
    }
    /// Non-Windows fallback: plaintext passthrough (the app only supports Windows).
    #[cfg(not(target_os = "windows"))]
    {
        Ok(plaintext.to_vec())
    }
}

pub fn decrypt_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(target_os = "windows")]
    {
        if data.starts_with(MAGIC_HEADER) {
            dpapi::decrypt(&data[MAGIC_HEADER.len()..])
        } else {
            Err("Invalid encrypted file header".to_string())
        }
    }
    /// Non-Windows fallback: plaintext passthrough (the app only supports Windows).
    #[cfg(not(target_os = "windows"))]
    {
        Ok(data.to_vec())
    }
}

fn is_transient_win_io_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

/// 以 `MoveFileExW` + `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH` 進行原子性取代，
/// 確保目標檔舊內容被完整覆蓋且異動已寫入磁碟（`fs::rename` 不保證 flush）。
#[cfg(target_os = "windows")]
fn replace_file_atomic(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let from_w: Vec<u16> = from
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let to_w: Vec<u16> = to
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let ok = unsafe {
        MoveFileExW(
            from_w.as_ptr(),
            to_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn replace_file_atomic(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::rename(from, to)
}

pub fn write_encrypted(path: &Path, plaintext: &[u8]) -> Result<(), SaveError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| SaveError::CreateDirFailed(e.to_string()))?;
    }
    let encrypted = encrypt_bytes(plaintext)?;
    let tmp_path = path.with_extension(format!("dat.{}.tmp", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&encrypted)?;
        file.sync_all()
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(SaveError::WriteTempFailed(e.to_string()));
    }

    for attempt in 0..=3 {
        match replace_file_atomic(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 3 && is_transient_win_io_error(&e) => {
                thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(SaveError::RenameFailed(e.to_string()));
            }
        }
    }
    // 迴圈最後一次（attempt == 3）必定 return；此處僅為型別完整性，不會視為成功
    let _ = fs::remove_file(&tmp_path);
    Err(SaveError::RenameFailed("retry exhausted".to_string()))
}

#[cfg(test)]
pub fn read_encrypted(path: &Path) -> Result<Vec<u8>, String> {
    let raw = fs::read(path).map_err(|e| format!("Read failed: {e}"))?;
    decrypt_bytes(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dpapi_roundtrip_and_opacity() {
        let secret = br#"{"symbol":"2330","shares":1000,"avg_cost":950.5}"#;
        let encrypted = encrypt_bytes(secret).expect("DPAPI encrypt failed");
        assert!(encrypted.starts_with(MAGIC_HEADER));
        // Ensure plaintext symbols/numbers do not leak into ciphertext
        let enc_lossy = String::from_utf8_lossy(&encrypted);
        assert!(!enc_lossy.contains("2330"));
        assert!(!enc_lossy.contains("avg_cost"));

        let decrypted = decrypt_bytes(&encrypted).expect("DPAPI decrypt failed");
        assert_eq!(decrypted, secret);
    }

    #[test]
    fn test_dpapi_empty_plaintext_and_invalid_header() {
        let encrypted = encrypt_bytes(b"").expect("DPAPI encrypt empty failed");
        assert!(encrypted.starts_with(MAGIC_HEADER));
        let decrypted = decrypt_bytes(&encrypted).expect("DPAPI decrypt empty failed");
        assert!(decrypted.is_empty());

        assert!(decrypt_bytes(b"BAD!").is_err());
        assert!(decrypt_bytes(MAGIC_HEADER).is_err());
    }

    #[test]
    fn test_dpapi_valid_header_with_corrupted_payload() {
        let mut short_corrupted = MAGIC_HEADER.to_vec();
        short_corrupted.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        assert!(decrypt_bytes(&short_corrupted).is_err());

        // 竄改合法 DPAPI 密文最後一個位元組，亦須安全回傳 Err
        let mut tampered = encrypt_bytes(b"secret").expect("DPAPI encrypt failed");
        if let Some(last) = tampered.last_mut() {
            *last ^= 0xFF;
        }
        assert!(decrypt_bytes(&tampered).is_err());
    }

    #[test]
    fn test_write_and_read_encrypted_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_storage_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.dat");
        let payload = br#"{"hello":"world"}"#;

        write_encrypted(&path, payload).expect("write_encrypted failed");
        assert!(path.exists());
        assert!(
            !path
                .with_extension(format!("dat.{}.tmp", std::process::id()))
                .exists()
        );

        let read_back = read_encrypted(&path).expect("read_encrypted failed");
        assert_eq!(read_back, payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_transient_win_io_error_codes() {
        for code in [5, 32, 33] {
            let err = std::io::Error::from_raw_os_error(code);
            assert!(
                is_transient_win_io_error(&err),
                "expected code {code} to be transient"
            );
        }
        for code in [2, 3, 87, 183] {
            let err = std::io::Error::from_raw_os_error(code);
            assert!(
                !is_transient_win_io_error(&err),
                "expected code {code} not to be transient"
            );
        }
    }

    #[test]
    fn test_write_encrypted_cleans_up_temp_on_failure() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_storage_fail_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let target_as_dir = dir.join("config.dat");
        fs::create_dir_all(&target_as_dir).unwrap();

        let res = write_encrypted(&target_as_dir, br#"{"x":1}"#);
        assert!(matches!(res, Err(SaveError::RenameFailed(_))));
        assert!(
            !target_as_dir
                .with_extension(format!("dat.{}.tmp", std::process::id()))
                .exists(),
            "temp file must be cleaned up when atomic replace fails"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_write_encrypted_overwrites_existing_and_preserves_on_readonly_failure() {
        let dir = std::env::temp_dir().join(format!(
            "stock_tw_storage_overwrite_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.dat");

        let payload_v1 = br#"{"version":1,"symbol":"2330"}"#;
        let payload_v2 = br#"{"version":2,"symbol":"NVDA"}"#;

        write_encrypted(&path, payload_v1).expect("first write failed");
        assert_eq!(read_encrypted(&path).unwrap(), payload_v1);

        write_encrypted(&path, payload_v2).expect("overwrite write failed");
        assert_eq!(read_encrypted(&path).unwrap(), payload_v2);

        // 將目標檔設為唯讀，模擬覆寫失敗並驗證原檔內容完整保留
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms).unwrap();

        let err_res = write_encrypted(&path, br#"{"version":3}"#);
        assert!(matches!(err_res, Err(SaveError::RenameFailed(_))));
        assert_eq!(read_encrypted(&path).unwrap(), payload_v2);
        assert!(
            !path
                .with_extension(format!("dat.{}.tmp", std::process::id()))
                .exists(),
            "temp file must be cleaned up on overwrite failure"
        );

        let mut reset_perms = fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        reset_perms.set_readonly(false);
        fs::set_permissions(&path, reset_perms).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_write_encrypted_error_variants_and_relative_path() {
        let dir =
            std::env::temp_dir().join(format!("stock_tw_storage_errs_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. CreateDirFailed: 父層路徑是一個已存在的一般檔案
        let blocker_file = dir.join("not_a_dir");
        fs::write(&blocker_file, b"file").unwrap();
        let under_file = blocker_file.join("config.dat");
        assert!(matches!(
            write_encrypted(&under_file, b"data"),
            Err(SaveError::CreateDirFailed(_))
        ));

        // 2. WriteTempFailed: 無效檔名導致暫存檔建立失敗
        let invalid_name = dir.join("bad<name>.dat");
        assert!(matches!(
            write_encrypted(&invalid_name, b"data"),
            Err(SaveError::WriteTempFailed(_))
        ));

        // 3. 相對檔名（無父目錄）可正常寫入與讀回，並確保清理
        struct RemoveOnDrop(std::path::PathBuf);
        impl Drop for RemoveOnDrop {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let rel_name = format!("stock_tw_rel_storage_test_{}.dat", std::process::id());
        let rel_path = Path::new(&rel_name);
        let _guard = RemoveOnDrop(rel_path.to_path_buf());
        let payload = br#"{"rel":true}"#;
        write_encrypted(rel_path, payload).expect("relative path write failed");
        assert_eq!(read_encrypted(rel_path).unwrap(), payload);

        let _ = fs::remove_dir_all(&dir);
    }
}
