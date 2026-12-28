//! `src/lib/rental-check/desk.ts`; unit `shared:lib/rental-check#1`, note `shared-lib_rental-check-1.md`.

use js_compat::text::{to_lower_case, trim};

/// `RENTAL_CHECK_OPERATOR_EMAIL`, else the default; read on every call. A value of only white space is kept, so it gives "".
#[must_use]
pub fn rental_operator_email() -> String {
    let set = std::env::var_os("RENTAL_CHECK_OPERATOR_EMAIL");
    operator_email_from(set.as_ref().map(|v| v.to_string_lossy()).as_deref())
}

fn operator_email_from(set: Option<&str>) -> String {
    let address = set.filter(|v| !v.is_empty()).unwrap_or("support@eno.forum");
    to_lower_case(trim(address))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{operator_email_from, rental_operator_email};
    use std::process::Command;

    const NAME: &str = "RENTAL_CHECK_OPERATOR_EMAIL";
    const EXPECTED: &str = "ENO_TEST_EXPECTED_OPERATOR";

    /// Setting a variable of this process is unsafe, so the test starts itself again with the variable set.
    #[test]
    fn reads_the_environment() {
        if let Ok(expected) = std::env::var(EXPECTED) {
            assert_eq!(rental_operator_email(), expected);
            return;
        }
        let this = std::thread::current().name().unwrap().to_owned();
        let mut seen = 0;
        let lines = include_str!("../tests/fixtures/rental_check.jsonl").lines();
        for line in lines.filter(|l| l.contains(r#""f":"email""#)).take(13) {
            let case = js_compat::json::parse(line).unwrap();
            let mut again = Command::new(std::env::current_exe().unwrap());
            again
                .args([this.as_str(), "--exact"])
                .env_remove(NAME)
                .env(EXPECTED, case["out"].as_str().unwrap());
            if let Some(set) = case["in"].as_str() {
                again.env(NAME, set);
            }
            let out = again.output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success(), "{line}\n{said}");
            // A name that matches nothing would pass too.
            assert!(said.contains("1 passed"), "{said}");
            seen += 1;
        }
        assert_eq!(seen, 13);
    }

    #[test]
    fn same_as_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/rental_check.jsonl").lines() {
            let case = js_compat::json::parse(line).unwrap();
            if case["f"] == "email" {
                let got = operator_email_from(case["in"].as_str());
                assert_eq!(got, case["out"].as_str().unwrap(), "{line}");
                seen += 1;
            }
        }
        assert!(seen > 300, "{seen}");
    }
}
