//! `src/lib/supabase/cookie-options.ts`; unit `shared:lib/supabase#1`, note `shared-lib_supabase-1.md`.
#![warn(unused, clippy::all)]

use js_compat::text::{to_lower_case, trim};

/// `authCookieOptions({ proto }).secure`. `production`: `NODE_ENV` is `production`. `local_auth`: `LOCAL_AUTH` or `NEXT_PUBLIC_LOCAL_AUTH`
/// is `1`, which only the preview on a developer's machine sets.
///
/// `proto` is the document's own scheme, which only a browser knows. A server passes None, never a header of the request: whoever sends the
/// request writes those.
///
/// These cookies must not be `HttpOnly`: the browser reads the session from them, and chat stops when it cannot.
#[must_use]
pub fn auth_cookie_secure(proto: Option<&str>, production: bool, local_auth: bool) -> bool {
    let scheme = trim(proto.unwrap_or_default());
    match scheme.strip_suffix(':').unwrap_or(scheme) {
        "" => production && !local_auth,
        scheme => to_lower_case(scheme) == "https",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Recorded {
        secure: Vec<(Option<String>, bool, bool, bool)>,
    }

    #[test]
    fn the_flag_is_the_one_of_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib_supabase-1.json");
        let Recorded { secure } = serde_json::from_str(recorded).unwrap();
        assert!(secure.len() > 400);
        for (proto, production, local, expected) in secure {
            let got = auth_cookie_secure(proto.as_deref(), production, local);
            assert_eq!(got, expected, "{proto:?} {production} {local}");
        }
    }
}
