//! `src/lib/supabase-admin.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! Of the client that may do everything only the files are here ([`eno_fetch::storage`], with a login for files). Its calls to the auth
//! server need the service key, which Rust never holds.

#![warn(unused, clippy::all, clippy::todo)]

use eno_fetch::storage::Storage;

use crate::cx::Error;

/// Public: pictures of listings.
pub const LISTINGS_BUCKET: &str = "listings";

/// Private: receipts and chat pictures of disputes. Only by signed links, from routes that have checked who asks.
pub const EVIDENCE_BUCKET: &str = "evidence";

/// Public: videos of listings.
pub const LISTING_VIDEOS_BUCKET: &str = "listing-videos";

/// Private: licences, passports, bank statements. Only by links of ten minutes, for admins.
pub const BUSINESS_VERIFICATION_BUCKET: &str = "business-verification";

/// Private: CVs name the phone and address a teacher has not shared yet.
pub const TEACHER_CVS_BUCKET: &str = "teacher-cvs";

/// Private: videos a teacher sends on request.
pub const TEACHER_VIDEOS_BUCKET: &str = "teacher-videos";

/// `getSupabaseAdmin().storage`: `cx.storage`, or the error of the TypeScript when it is not set up.
///
/// # Errors
/// [`Error::Other`] without a login for files.
pub fn admin_storage(storage: Option<&Storage>) -> Result<&Storage, Error> {
    storage.ok_or_else(|| {
        Error::Other(
            "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY"
                .to_owned(),
        )
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn without_a_login_it_is_the_error_of_the_typescript() {
        let error = admin_storage(None).unwrap_err().to_string();
        assert_eq!(
            error,
            "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY"
        );
        let storage = Storage::new("https://sb.example.test", None, "a-login-for-files").unwrap();
        assert!(admin_storage(Some(&storage)).is_ok());
    }
}
