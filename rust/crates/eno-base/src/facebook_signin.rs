//! `src/lib/facebook-signin.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
//!
//! Where the button may show (`facebookAvailableHere`, `facebookIosApp`, `facebookSignInInIosApp`) is asked in the browser alone and stays
//! there.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{to_lower_case, trim};
use serde_json::Value;

/// The provider's name at the sign-in server.
pub const FACEBOOK_PROVIDER: &str = "facebook";

/// Facebook's login page, which the connect flow opens.
pub const FACEBOOK_DIALOG: &str = "https://www.facebook.com/dialog/oauth";

/// `isFacebookLinked`: `provider`, or one of the list `providers`, names Facebook in any case. ⛔ The account's email then goes to no other
/// ad network, and a caller without the account's checked claims must take the answer as yes.
#[must_use]
pub fn is_facebook_linked(app_metadata: Option<&Value>) -> bool {
    let names_it = |p: &Value| {
        p.as_str()
            .is_some_and(|p| to_lower_case(trim(p)) == FACEBOOK_PROVIDER)
    };
    let field = |name| app_metadata.and_then(|m| m.get(name));
    field("provider").is_some_and(names_it)
        || field("providers")
            .and_then(Value::as_array)
            .is_some_and(|list| list.iter().any(names_it))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expat_guides::recorded;

    #[test]
    fn as_in_typescript() {
        let cases = recorded::<Value, bool>("facebook");
        assert!(cases.len() > 20);
        for (metadata, answer) in cases {
            assert_eq!(is_facebook_linked(Some(&metadata)), answer, "{metadata}");
        }
        assert!(!is_facebook_linked(None));
    }
}
