use crate::{MarketDataError, Result};

pub fn scale_from_decimal(value: &str) -> Result<u8> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 18
    {
        return Err(MarketDataError::InvalidInstrument(format!(
            "invalid decimal rule {value:?}"
        )));
    }
    Ok(fraction.len() as u8)
}

/// Converts a positive non-exponential decimal string to exact scaled units.
/// Excess fractional digits are rejected instead of rounded.
pub fn decimal_to_units(value: &str, scale: u8) -> Result<u64> {
    if scale > 18 {
        return Err(MarketDataError::InvalidInstrument(
            "decimal scale cannot exceed 18".into(),
        ));
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let fraction = fraction.trim_end_matches('0');
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > usize::from(scale)
    {
        return Err(MarketDataError::InvalidMessage(format!(
            "decimal {value:?} cannot be represented at scale {scale}"
        )));
    }
    let multiplier = 10_u128.pow(u32::from(scale));
    let whole_units = whole
        .parse::<u128>()
        .map_err(|_| MarketDataError::InvalidMessage("decimal integer overflow".into()))?
        .checked_mul(multiplier)
        .ok_or_else(|| MarketDataError::InvalidMessage("decimal overflow".into()))?;
    let padded_fraction = format!("{fraction:0<width$}", width = usize::from(scale));
    let fraction_units = if padded_fraction.is_empty() {
        0
    } else {
        padded_fraction
            .parse::<u128>()
            .map_err(|_| MarketDataError::InvalidMessage("invalid decimal fraction".into()))?
    };
    let units = whole_units
        .checked_add(fraction_units)
        .ok_or_else(|| MarketDataError::InvalidMessage("decimal overflow".into()))?;
    u64::try_from(units)
        .map_err(|_| MarketDataError::InvalidMessage("decimal exceeds u64 units".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_exact_units_without_float_rounding() {
        assert_eq!(decimal_to_units("4.00000200", 8).unwrap(), 400_000_200);
        assert_eq!(decimal_to_units("12", 3).unwrap(), 12_000);
    }

    #[test]
    fn rejects_rounding_and_invalid_forms() {
        assert!(decimal_to_units("1.001", 2).is_err());
        assert!(decimal_to_units("1e-8", 8).is_err());
        assert!(decimal_to_units("-1", 8).is_err());
        assert!(decimal_to_units("1.0x", 8).is_err());
    }
}
