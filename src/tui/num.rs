//! Number conversions for display and layout.

/// `num / den` as a float, for percentages, rates and short token counts.
#[expect(
    clippy::cast_precision_loss,
    reason = "display values stay far below 2^52, where f64 is exact"
)]
pub fn ratio(num: u64, den: u64) -> f64 {
    num as f64 / den as f64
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
    fn cells_saturate() {
        assert_eq!(cells(80), 80);
        assert_eq!(cells(usize::MAX), u16::MAX);
    }
}
