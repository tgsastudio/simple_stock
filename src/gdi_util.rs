//! 共用 Win32 GDI 雙緩衝與 DPI 縮放工具

use std::ptr;

use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ,
    SelectObject,
};

/// 邏輯像素換算為實體 DPI 像素（基準 96 DPI）
#[inline]
pub fn scale_px(dpi: u32, px: i32) -> i32 {
    ((px as f32) * (dpi as f32) / 96.0).round() as i32
}

/// 可重用的 Win32 GDI 離屏雙緩衝（避免每次 `WM_PAINT` 重新配置 DC 與 Bitmap）
pub struct BackBuffer {
    dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    w: i32,
    h: i32,
}

impl BackBuffer {
    pub fn empty() -> Self {
        Self {
            dc: ptr::null_mut(),
            bmp: ptr::null_mut(),
            old_bmp: ptr::null_mut(),
            w: 0,
            h: 0,
        }
    }

    #[inline]
    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn ensure(&mut self, hdc: HDC, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        if !self.dc.is_null() && !self.bmp.is_null() && self.w == w && self.h == h {
            return;
        }
        self.destroy();
        unsafe {
            let mem_dc = CreateCompatibleDC(hdc);
            let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
            if !mem_dc.is_null() && !mem_bmp.is_null() {
                let old_bmp = SelectObject(mem_dc, mem_bmp as _);
                self.dc = mem_dc;
                self.bmp = mem_bmp;
                self.old_bmp = old_bmp;
                self.w = w;
                self.h = h;
            } else {
                if !mem_bmp.is_null() {
                    DeleteObject(mem_bmp as _);
                }
                if !mem_dc.is_null() {
                    DeleteDC(mem_dc);
                }
            }
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.dc.is_null() && !self.old_bmp.is_null() {
                SelectObject(self.dc, self.old_bmp);
                self.old_bmp = ptr::null_mut();
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp as _);
                self.bmp = ptr::null_mut();
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
                self.dc = ptr::null_mut();
            }
        }
        self.w = 0;
        self.h = 0;
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};

    #[test]
    fn scale_px_handles_standard_and_high_dpi() {
        assert_eq!(scale_px(96, 10), 10);
        assert_eq!(scale_px(120, 10), 13);
        assert_eq!(scale_px(144, 10), 15);
        assert_eq!(scale_px(192, 10), 20);
        assert_eq!(scale_px(288, 10), 30);
        assert_eq!(scale_px(192, 0), 0);
        assert_eq!(scale_px(96, -10), -10);
        assert_eq!(scale_px(120, -10), -13);
        assert_eq!(scale_px(144, -10), -15);
        assert_eq!(scale_px(192, -10), -20);
    }

    #[test]
    fn back_buffer_reuses_same_size_and_cleans_up() {
        let mut bb = BackBuffer::empty();
        assert!(bb.dc().is_null());

        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        assert!(!screen_dc.is_null());

        // 0 或負尺寸不得配置
        bb.ensure(screen_dc, 0, 100);
        assert!(bb.dc().is_null());
        bb.ensure(screen_dc, 100, -10);
        assert!(bb.dc().is_null());

        // 正常配置與同尺寸複用
        bb.ensure(screen_dc, 64, 48);
        let first_dc = bb.dc();
        assert!(!first_dc.is_null());
        bb.ensure(screen_dc, 64, 48);
        assert_eq!(bb.dc(), first_dc);

        // 尺寸變更後重建仍有效
        bb.ensure(screen_dc, 96, 64);
        assert!(!bb.dc().is_null());

        // 冪等釋放
        bb.destroy();
        assert!(bb.dc().is_null());
        bb.destroy();
        assert!(bb.dc().is_null());

        unsafe {
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
    }

    #[test]
    fn back_buffer_handles_null_hdc_overflow_size_and_drop() {
        let mut bb = BackBuffer::empty();
        // 傳入 null HDC 且尺寸超出 bitmap 限制時，CreateCompatibleBitmap 失敗並安全退回空狀態
        bb.ensure(ptr::null_mut(), i32::MAX, i32::MAX);
        assert!(bb.dc().is_null());

        // 傳入 null HDC 且正常尺寸不會 panic，離開作用域時由 Drop 安全釋放
        {
            let mut scoped = BackBuffer::empty();
            scoped.ensure(ptr::null_mut(), 32, 32);
        }
    }
}
