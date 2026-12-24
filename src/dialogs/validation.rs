use super::*;

/// 檢查直接加入自選股時的股票代碼格式（不含空白、中文或無效字元，且須含至少一個英數字元）
pub(super) fn is_valid_stock_symbol_format(sym: &str, market: Market) -> bool {
    let s = sym.trim();
    if s.is_empty() || s.len() > 20 || !s.chars().any(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    match market {
        Market::Tw => s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'),
        Market::Us => s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '^')),
    }
}

/// 嚴格解析選填非負十進位數值（空白視為 0.0；非空白僅允許數字、千分位逗號與最多一個小數點）
pub(super) fn parse_optional_nonneg_decimal(raw: &str) -> Result<f64, ()> {
    let clean = raw.trim().replace(',', "");
    if clean.is_empty() {
        return Err(()); // 讓呼叫者顯示警告，禁止靜默 fallback 為 0
    }
    let mut dot_count = 0u32;
    let mut has_digit = false;
    for ch in clean.chars() {
        if ch.is_ascii_digit() {
            has_digit = true;
        } else if ch == '.' {
            dot_count += 1;
            if dot_count > 1 {
                return Err(());
            }
        } else {
            return Err(());
        }
    }
    if !has_digit {
        return Err(());
    }
    match clean.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 => Ok(if v == 0.0 { 0.0 } else { v }),
        _ => Err(()),
    }
}

/// 驗證對話框內數值輸入欄位；格式錯誤時跳出主題警示框並將游標聚焦回該欄位
pub(super) fn validate_decimal_field(
    hwnd: HWND,
    ctrl_id: i32,
    lang: Lang,
    dark: bool,
    title: &str,
) -> Option<f64> {
    let raw = get_ctrl_text(hwnd, ctrl_id);
    match parse_optional_nonneg_decimal(&raw) {
        Ok(v) => Some(v),
        Err(()) => {
            show_themed_message(
                hwnd,
                title,
                lang.invalid_number_msg(),
                MsgKind::Warn,
                dark,
                lang,
            );
            unsafe {
                SetFocus(GetDlgItem(hwnd, ctrl_id));
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_optional_nonneg_decimal() {
        // 空欄位/純空白不可靜默 fallback 為 0，須回傳 Err 讓呼叫者顯示警告
        assert!(parse_optional_nonneg_decimal("").is_err());
        assert!(parse_optional_nonneg_decimal("   ").is_err());
        assert_eq!(parse_optional_nonneg_decimal("0"), Ok(0.0));
        assert_eq!(parse_optional_nonneg_decimal("100"), Ok(100.0));
        assert_eq!(parse_optional_nonneg_decimal("12.345"), Ok(12.345));
        assert_eq!(parse_optional_nonneg_decimal("1,234.56"), Ok(1234.56));
        assert_eq!(parse_optional_nonneg_decimal(".5"), Ok(0.5));

        assert!(parse_optional_nonneg_decimal("-1").is_err());
        assert!(parse_optional_nonneg_decimal("+10").is_err());
        assert!(parse_optional_nonneg_decimal("abc").is_err());
        assert!(parse_optional_nonneg_decimal("100a").is_err());
        assert!(parse_optional_nonneg_decimal("12.3.4").is_err());
        assert!(parse_optional_nonneg_decimal(".").is_err());
        assert!(parse_optional_nonneg_decimal("1e5").is_err());
        assert!(parse_optional_nonneg_decimal("NaN").is_err());
        assert!(parse_optional_nonneg_decimal("inf").is_err());
    }

    #[test]
    fn test_stock_symbol_format_validation() {
        assert!(is_valid_stock_symbol_format("2330", Market::Tw));
        assert!(is_valid_stock_symbol_format("00631L", Market::Tw));
        assert!(is_valid_stock_symbol_format("2330.TW", Market::Tw));
        assert!(is_valid_stock_symbol_format("NVDA", Market::Us));
        assert!(is_valid_stock_symbol_format("BRK-B", Market::Us));
        assert!(is_valid_stock_symbol_format("BRK.B", Market::Us));
        assert!(is_valid_stock_symbol_format("^GSPC", Market::Us));

        assert!(!is_valid_stock_symbol_format("", Market::Tw));
        assert!(!is_valid_stock_symbol_format("台積電", Market::Tw));
        assert!(!is_valid_stock_symbol_format("2330 0050", Market::Tw));
        assert!(!is_valid_stock_symbol_format("AAPL!", Market::Us));
        assert!(!is_valid_stock_symbol_format("蘋果", Market::Us));
        assert!(!is_valid_stock_symbol_format("...", Market::Tw));
        assert!(!is_valid_stock_symbol_format("-", Market::Us));
        assert!(!is_valid_stock_symbol_format("^", Market::Us));
    }
}
