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

const MAX_POSITION_VALUE: f64 = 1e15;

/// 嚴格解析非負十進位數值（拒絕空白、負數、科學記號、超界或非法千分位逗號；僅允許標準千分位逗號與最多一個小數點）
pub(super) fn parse_optional_nonneg_decimal(raw: &str) -> Result<f64, ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(()); // 讓呼叫者顯示警告，禁止靜默 fallback 為 0
    }
    let mut parts = trimmed.split('.');
    let int_part = parts.next().ok_or(())?;
    let frac_part = parts.next();
    if parts.next().is_some() {
        return Err(());
    }
    if int_part.contains(',') {
        let mut groups = int_part.split(',');
        let first = groups.next().ok_or(())?;
        if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
            return Err(());
        }
        for g in groups {
            if g.len() != 3 || !g.bytes().all(|b| b.is_ascii_digit()) {
                return Err(());
            }
        }
    } else if !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    if let Some(frac) = frac_part
        && !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(());
    }
    let clean = trimmed.replace(',', "");
    if !clean.bytes().any(|b| b.is_ascii_digit()) {
        return Err(());
    }
    match clean.parse::<f64>() {
        Ok(v) if v.is_finite() && (0.0..=MAX_POSITION_VALUE).contains(&v) => {
            Ok(if v == 0.0 { 0.0 } else { v })
        }
        _ => Err(()),
    }
}

/// 持股輸入（數量／成本）成對驗證錯誤類型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PositionPairError {
    InvalidShares,
    InvalidCost,
    PartialPosition { zero_shares: bool },
}

/// 依序解析並驗證持股數量與平均成本（須同為 0 或同時大於 0）
pub(super) fn parse_and_validate_position_pair(
    shares_raw: &str,
    cost_raw: &str,
) -> Result<(f64, f64), PositionPairError> {
    let shares =
        parse_optional_nonneg_decimal(shares_raw).map_err(|()| PositionPairError::InvalidShares)?;
    let cost =
        parse_optional_nonneg_decimal(cost_raw).map_err(|()| PositionPairError::InvalidCost)?;
    if (shares > 0.0) != (cost > 0.0) {
        return Err(PositionPairError::PartialPosition {
            zero_shares: shares == 0.0,
        });
    }
    let total = shares * cost;
    if !total.is_finite() || total > MAX_POSITION_VALUE {
        return Err(PositionPairError::InvalidCost);
    }
    Ok((shares, cost))
}

/// 判斷「新增自選股」對話框的持股欄位是否含有未儲存的輸入（任一欄非空且非 0，或格式無效）
pub(super) fn has_unsaved_add_position_input(shares_raw: &str, cost_raw: &str) -> bool {
    [shares_raw, cost_raw].iter().any(|raw| {
        if raw.trim().is_empty() {
            return false;
        }
        match parse_optional_nonneg_decimal(raw) {
            Ok(v) => v != 0.0,
            Err(()) => true,
        }
    })
}

/// 判斷「編輯持股」對話框目前輸入是否與初始值不同（trim 後比對）
pub(super) fn is_position_edit_dirty(
    shares_cur: &str,
    cost_cur: &str,
    shares_init: &str,
    cost_init: &str,
) -> bool {
    shares_cur.trim() != shares_init.trim() || cost_cur.trim() != cost_init.trim()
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
        assert_eq!(
            parse_optional_nonneg_decimal("1,234,567.89"),
            Ok(1_234_567.89)
        );
        assert_eq!(parse_optional_nonneg_decimal(".5"), Ok(0.5));
        assert_eq!(parse_optional_nonneg_decimal("1000000000000000"), Ok(1e15));

        assert!(parse_optional_nonneg_decimal("-1").is_err());
        assert!(parse_optional_nonneg_decimal("+10").is_err());
        assert!(parse_optional_nonneg_decimal("abc").is_err());
        assert!(parse_optional_nonneg_decimal("100a").is_err());
        assert!(parse_optional_nonneg_decimal("12.3.4").is_err());
        assert!(parse_optional_nonneg_decimal(".").is_err());
        assert!(parse_optional_nonneg_decimal("1e5").is_err());
        assert!(parse_optional_nonneg_decimal("NaN").is_err());
        assert!(parse_optional_nonneg_decimal("inf").is_err());
        // 負零、尾端小數點、非法逗號與上界邊界
        assert!(parse_optional_nonneg_decimal("-0").is_err());
        assert_eq!(parse_optional_nonneg_decimal("10."), Ok(10.0));
        assert!(parse_optional_nonneg_decimal("1,,000").is_err());
        assert!(parse_optional_nonneg_decimal("12,34").is_err());
        assert!(parse_optional_nonneg_decimal("1,23").is_err());
        assert!(parse_optional_nonneg_decimal(",100").is_err());
        assert!(parse_optional_nonneg_decimal("10.1,2").is_err());
        assert!(parse_optional_nonneg_decimal("1,000,").is_err());
        assert!(parse_optional_nonneg_decimal("1234,567").is_err());
        assert!(parse_optional_nonneg_decimal("1000000000000001").is_err());
        assert!(parse_optional_nonneg_decimal("999999999999999999999").is_err());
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

        // 長度邊界（20 字元合法，21 字元拒絕）與前後空白修整
        let sym20 = "ABCDEFGHIJ1234567890";
        let sym21 = "ABCDEFGHIJ12345678901";
        assert_eq!(sym20.len(), 20);
        assert_eq!(sym21.len(), 21);
        assert!(is_valid_stock_symbol_format(sym20, Market::Tw));
        assert!(is_valid_stock_symbol_format(sym20, Market::Us));
        assert!(!is_valid_stock_symbol_format(sym21, Market::Tw));
        assert!(!is_valid_stock_symbol_format(sym21, Market::Us));
        assert!(is_valid_stock_symbol_format("  2330  ", Market::Tw));
        assert!(is_valid_stock_symbol_format("  AAPL  ", Market::Us));
        assert!(is_valid_stock_symbol_format(
            "  ABCDEFGHIJ1234567890  ",
            Market::Us
        ));

        // 台股禁止 '-' / '^'，美股允許 '-' / '^'
        assert!(!is_valid_stock_symbol_format("BRK-B", Market::Tw));
        assert!(!is_valid_stock_symbol_format("^TWII", Market::Tw));
        assert!(!is_valid_stock_symbol_format("^GSPC", Market::Tw));
        assert!(is_valid_stock_symbol_format("^GSPC", Market::Us));
        assert!(is_valid_stock_symbol_format("BRK-B", Market::Us));

        assert!(!is_valid_stock_symbol_format("", Market::Tw));
        assert!(!is_valid_stock_symbol_format("台積電", Market::Tw));
        assert!(!is_valid_stock_symbol_format("2330 0050", Market::Tw));
        assert!(!is_valid_stock_symbol_format("AAPL!", Market::Us));
        assert!(!is_valid_stock_symbol_format("蘋果", Market::Us));
        assert!(!is_valid_stock_symbol_format("...", Market::Tw));
        assert!(!is_valid_stock_symbol_format("-", Market::Us));
        assert!(!is_valid_stock_symbol_format("^", Market::Us));
    }

    #[test]
    fn test_parse_and_validate_position_pair() {
        // 正常值：同為 0 或同時大於 0（含千分位逗號與空白修整）
        assert_eq!(parse_and_validate_position_pair("0", "0"), Ok((0.0, 0.0)));
        assert_eq!(
            parse_and_validate_position_pair("0.00", "0"),
            Ok((0.0, 0.0))
        );
        assert_eq!(
            parse_and_validate_position_pair("100", "50.5"),
            Ok((100.0, 50.5))
        );
        assert_eq!(
            parse_and_validate_position_pair(" 1,000 ", " 1,234.56 "),
            Ok((1000.0, 1234.56))
        );
        assert_eq!(
            parse_and_validate_position_pair("25.5", ".5"),
            Ok((25.5, 0.5))
        );

        // 單邊為 0
        assert_eq!(
            parse_and_validate_position_pair("100", "0"),
            Err(PositionPairError::PartialPosition { zero_shares: false })
        );
        assert_eq!(
            parse_and_validate_position_pair("0", "500"),
            Err(PositionPairError::PartialPosition { zero_shares: true })
        );

        // 空白、負數、非數字
        assert_eq!(
            parse_and_validate_position_pair("", "500"),
            Err(PositionPairError::InvalidShares)
        );
        assert_eq!(
            parse_and_validate_position_pair("   ", "0"),
            Err(PositionPairError::InvalidShares)
        );
        assert_eq!(
            parse_and_validate_position_pair("100", ""),
            Err(PositionPairError::InvalidCost)
        );
        assert_eq!(
            parse_and_validate_position_pair("-1", "500"),
            Err(PositionPairError::InvalidShares)
        );
        assert_eq!(
            parse_and_validate_position_pair("100", "-5"),
            Err(PositionPairError::InvalidCost)
        );
        assert_eq!(
            parse_and_validate_position_pair("abc", "500"),
            Err(PositionPairError::InvalidShares)
        );
        assert_eq!(
            parse_and_validate_position_pair("100", "xyz"),
            Err(PositionPairError::InvalidCost)
        );
        assert_eq!(
            parse_and_validate_position_pair("abc", "xyz"),
            Err(PositionPairError::InvalidShares)
        );
        // 乘積與單欄超過 MAX_POSITION_VALUE (1e15) 邊界
        assert_eq!(
            parse_and_validate_position_pair("100000000", "10000000"),
            Ok((1e8, 1e7))
        );
        assert_eq!(
            parse_and_validate_position_pair("100000000", "100000000"),
            Err(PositionPairError::InvalidCost)
        );
        assert_eq!(
            parse_and_validate_position_pair("1000000000000001", "1"),
            Err(PositionPairError::InvalidShares)
        );
        assert_eq!(
            parse_and_validate_position_pair("1", "1000000000000001"),
            Err(PositionPairError::InvalidCost)
        );
    }

    #[test]
    fn test_has_unsaved_add_position_input() {
        assert!(!has_unsaved_add_position_input("", ""));
        assert!(!has_unsaved_add_position_input("   ", "  "));
        assert!(!has_unsaved_add_position_input("0", "0"));
        assert!(!has_unsaved_add_position_input("0.0", "0.00"));
        assert!(!has_unsaved_add_position_input("0", ""));
        assert!(!has_unsaved_add_position_input("", "0"));

        assert!(has_unsaved_add_position_input("100", "0"));
        assert!(has_unsaved_add_position_input("0", "500"));
        assert!(has_unsaved_add_position_input("1,000", "0"));
        assert!(has_unsaved_add_position_input("10", "20.5"));
        assert!(has_unsaved_add_position_input("-1", "0"));
        assert!(has_unsaved_add_position_input("0", "abc"));
        assert!(has_unsaved_add_position_input("abc", ""));
    }

    #[test]
    fn test_is_position_edit_dirty() {
        assert!(!is_position_edit_dirty("100", "50.00", "100", "50.00"));
        assert!(!is_position_edit_dirty(" 100 ", " 50.00 ", "100", "50.00"));
        assert!(!is_position_edit_dirty("0", "0", " 0 ", " 0 "));

        assert!(is_position_edit_dirty("101", "50.00", "100", "50.00"));
        assert!(is_position_edit_dirty("100", "50.5", "100", "50.00"));
        assert!(is_position_edit_dirty("", "50.00", "100", "50.00"));
        assert!(is_position_edit_dirty("1,000", "50.00", "1000", "50.00"));
    }
}
