//! `src/lib/email-alias.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! One mailbox, one account: an address that only forwards into another mailbox would name that account here, before anything looks
//! for it.
//!
//! ⛔ No address does since 2026-12-12: every one is its own account. A line here for a mailbox that does not forward gives its account to
//! somebody else, so it may come only together with the mail routing, one address at a time and never as a rule for a whole domain. The
//! sign-in form has the same list (`sign-in-form.tsx`).

#![warn(unused, clippy::all, clippy::todo)]

/// The address of the account. `email` is trimmed and in small letters already.
#[must_use]
pub fn canonical_email(email: &str) -> &str {
    email
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_is_its_own_account() {
        // The first one stood in the list until 2026-12-12.
        for email in ["support@eno.vn", "support@eno.forum", "a@example.test", ""] {
            assert_eq!(canonical_email(email), email);
        }
    }
}
