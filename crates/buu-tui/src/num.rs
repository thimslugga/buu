//! Number conversions for display and layout.

/// `num / den` as a float, for percentages, rates and short token counts.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "display values stay far below 2^52, where f64 is exact"
)]
pub fn ratio(num: u64, den: u64) -> f64 {
    num as f64 / den as f64
}

/// A count as a float, for averages and bar widths.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "counts stay far below 2^52, where f64 is exact"
)]
pub fn float(n: usize) -> f64 {
    n as f64
}

/// A float rounded to a count. A negative value or NaN gives 0, and a value past
/// `usize::MAX` gives `usize::MAX`.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`as` from a float saturates, which is the result this function promises"
)]
pub fn round(x: f64) -> usize {
    x.round() as usize
}

/// A count of terminal cells as `u16`, saturating at `u16::MAX`.
pub fn cells(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_divides() {
        assert!((ratio(1, 4) - 0.25).abs() < f64::EPSILON);
    }

    #[test]
    fn float_and_round_convert_counts() {
        assert!((float(4) - 4.0).abs() < f64::EPSILON);
        assert_eq!(round(2.5), 3);
        assert_eq!(round(-1.0), 0);
        assert_eq!(round(f64::NAN), 0);
        assert_eq!(round(f64::INFINITY), usize::MAX);
    }

    #[test]
    fn cells_saturate() {
        assert_eq!(cells(80), 80);
        assert_eq!(cells(usize::MAX), u16::MAX);
    }
}
