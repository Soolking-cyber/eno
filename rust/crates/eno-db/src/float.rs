/// The number TypeScript reads from a `double precision` column. The server answers node-postgres in text with
/// `extra_float_digits = 0`, 15 significant digits; sqlx reads the full binary value.
///
/// Use it on every float that reaches JSON or a cursor. Never store its result in place of the original.
#[must_use]
pub fn float15(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    format!("{value:.14e}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::float15;

    #[test]
    fn keeps_fifteen_digits() {
        assert_eq!(float15(0.1 + 0.2), 0.3);
        assert_eq!(float15(10.776_889_123_456_789), 10.776_889_123_456_8);
        assert_eq!(float15(12_000_000.0), 12_000_000.0);
        assert_eq!(float15(0.0), 0.0);
        assert!(float15(f64::NAN).is_nan());
    }
}
