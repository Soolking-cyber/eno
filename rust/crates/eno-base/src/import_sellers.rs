//! `src/lib/import-sellers.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.
//!
//! The platform-owned sellers whose rows are imported reference listings, pinned by id.

/// The order is the TypeScript's. The first five are the rental importers.
pub const IMPORT_SELLERS: [&str; 32] = [
    "bds-vn-import-seller-0001",
    "cmub0wead0000zrq418bqq27m",
    "nhatot-import-seller-0001",
    "muaban-net-import-seller-0001",
    "honeycomb-import-seller-0001",
    "careerlink-vn-import-seller-0001",
    "eslcafe-com-import-seller-0001",
    "teast-co-import-seller-0001",
    "vietnamteachingjobs-com-import-seller-0001",
    "eslgorilla-com-import-seller-0001",
    "eslboards-com-import-seller-0001",
    "tefl-org-import-seller-0001",
    "vas-edu-vn-import-seller-0001",
    "eiv-edu-vn-import-seller-0001",
    "nordanglia-com-import-seller-0001",
    "inspirededu-com-import-seller-0001",
    "vieclam24h-vn-import-seller-0001",
    "rmit-edu-vn-import-seller-0001",
    "theteflacademy-com-import-seller-0001",
    "vietnamworks-com-import-seller-0001",
    "tesljobs-com-import-seller-0001",
    "fpt-edu-vn-import-seller-0001",
    "wishlistjobs-com-import-seller-0001",
    "asq-international-com-import-seller-0001",
    "teachatlanguagelink-com-import-seller-0001",
    "eslbase-com-import-seller-0001",
    "linkedin-com-import-seller-0001",
    "sna-edu-vn-import-seller-0001",
    "pennschool-edu-vn-import-seller-0001",
    "wass-edu-vn-import-seller-0001",
    "mogi-vn-import-seller-0001",
    "alonhadat-com-vn-import-seller-0001",
];

pub const RENTAL_IMPORT_SELLERS: [&str; 5] = [
    "bds-vn-import-seller-0001",
    "cmub0wead0000zrq418bqq27m",
    "nhatot-import-seller-0001",
    "muaban-net-import-seller-0001",
    "honeycomb-import-seller-0001",
];

/// Exact and case-sensitive.
pub fn is_import_seller(id: &str) -> bool {
    IMPORT_SELLERS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded by `w/shared-lib-22/oracle/pure.ts`.
    #[test]
    fn lists_and_answers_are_the_type_scripts() {
        type Rec = (Vec<String>, Vec<String>, Vec<(String, bool)>);
        let text = include_str!("../tests/fixtures/import-sellers.json");
        let Ok((all, rental, asked)) = serde_json::from_str::<Rec>(text) else {
            unreachable!("bad fixture")
        };
        assert_eq!(all, IMPORT_SELLERS);
        assert_eq!(rental, RENTAL_IMPORT_SELLERS);
        for (id, want) in asked {
            assert_eq!(is_import_seller(&id), want, "{id:?}");
        }
    }
}
