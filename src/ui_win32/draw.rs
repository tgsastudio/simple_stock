use super::*;

pub(super) unsafe fn draw_hline(hdc: HDC, x1: i32, x2: i32, y: i32, color: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, color);
        let old = SelectObject(hdc, pen as _);
        MoveToEx(hdc, x1, y, ptr::null_mut());
        LineTo(hdc, x2, y);
        SelectObject(hdc, old);
        DeleteObject(pen as _);
    }
}

pub(super) unsafe fn draw_round_box(hdc: HDC, r: &RECT, fill: u32, border: u32, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, brush as _);
        let old_p = SelectObject(hdc, pen as _);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush as _);
        DeleteObject(pen as _);
    }
}

pub(super) unsafe fn draw_dot(hdc: HDC, cx: i32, cy: i32, r: i32, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let pen = CreatePen(PS_SOLID, 1, color);
        let old_b = SelectObject(hdc, brush as _);
        let old_p = SelectObject(hdc, pen as _);
        Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(brush as _);
        DeleteObject(pen as _);
    }
}

/// 以指定粗細的描邊繪製圓角焦點框（不填色，用於鍵盤焦點環）
pub(super) unsafe fn draw_focus_ring(hdc: HDC, r: &RECT, color: u32, radius: i32, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old_p = SelectObject(hdc, pen as _);
        let old_b = SelectObject(hdc, GetStockObject(NULL_BRUSH) as _);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        DeleteObject(pen as _);
    }
}

pub(super) unsafe fn draw_text(
    hdc: HDC,
    text: &str,
    rect: &RECT,
    font: HFONT,
    color: u32,
    flags: u32,
) {
    unsafe {
        let old_f = SelectObject(hdc, font as _);
        SetTextColor(hdc, color);
        let mut r = *rect;
        let w = to_wide(text);
        DrawTextW(
            hdc,
            w.as_ptr(),
            (w.len() - 1) as i32,
            &mut r,
            flags | DT_NOPREFIX,
        );
        SelectObject(hdc, old_f);
    }
}

/// 計算文字在字型清單中第一個不超過 `max_w` 的寬度；若全數超過則回傳最後字型寬度並夾在 `max_w` 內
pub(super) fn fit_text_width(dc: HDC, text: &str, fonts: &[HFONT], max_w: i32) -> i32 {
    for &f in fonts {
        let w = measure_text_width_gdi(dc, text, f);
        if w <= max_w {
            return w;
        }
    }
    fonts
        .last()
        .map(|&f| measure_text_width_gdi(dc, text, f).min(max_w))
        .unwrap_or(0)
}

/// 繪製可自動換行且水平、垂直雙向置中的空清單提示文字
pub(super) unsafe fn draw_empty_centered(
    dc: HDC,
    text: &str,
    area: &RECT,
    font: HFONT,
    color: u32,
    h_pad: i32,
) {
    if text.is_empty() {
        return;
    }
    let inner_l = area.left + h_pad;
    let inner_r = (area.right - h_pad).max(inner_l + 20);
    unsafe {
        let old_f = SelectObject(dc, font as _);
        SetTextColor(dc, color);
        let w = to_wide(text);
        let len = (w.len() - 1) as i32;
        let mut calc_r = RECT {
            left: inner_l,
            top: area.top,
            right: inner_r,
            bottom: area.bottom,
        };
        DrawTextW(
            dc,
            w.as_ptr(),
            len,
            &mut calc_r,
            DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
        );
        let th = (calc_r.bottom - calc_r.top).max(1);
        let top = (area.top + ((area.bottom - area.top - th) / 2)).max(area.top);
        let mut draw_r = RECT {
            left: inner_l,
            top,
            right: inner_r,
            bottom: area.bottom,
        };
        DrawTextW(
            dc,
            w.as_ptr(),
            len,
            &mut draw_r,
            DT_WORDBREAK | DT_CENTER | DT_NOPREFIX,
        );
        SelectObject(dc, old_f);
    }
}
