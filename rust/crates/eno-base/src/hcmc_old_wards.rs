//! `src/lib/hcmc-old-wards.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! Others also import `HCMC_OLD_WARDS`.

use std::sync::LazyLock;

/// `(district, lowest code, highest code, wards joined by "|")`, from the exported table. The test below fails if it
/// does not parse.
pub static HCMC_OLD_WARDS: LazyLock<Vec<(&'static str, u32, u32, &'static str)>> =
    LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../contract/hcmc-old-wards.json"))
            .unwrap_or_default()
    });

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_table() {
        assert_eq!(HCMC_OLD_WARDS.len(), 24);
        let names: usize = HCMC_OLD_WARDS.iter().map(|r| r.3.split('|').count()).sum();
        assert_eq!(names, 273);
        assert_eq!(HCMC_OLD_WARDS[0].0, "Quận 1");
        assert_eq!((HCMC_OLD_WARDS[23].1, HCMC_OLD_WARDS[23].2), (27664, 27682));
    }
}
