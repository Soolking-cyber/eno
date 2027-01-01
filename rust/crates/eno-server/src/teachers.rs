//! Teachers and schools: what a teacher reads and changes about the own profile, what a school sees of a teacher who shares it, and the votes,
//! suggestions and reports about schools.
//!
//! The functions of `scripts/rust-login-teachers.sql` decide who sees what: the login has no right on the tables of teachers. Mounted with the
//! routes of [`crate::own_reads`], whose settings these need. The links to a CV and a video also need [`FILES_KEY`]; without it they are not
//! mounted, and `eno-route.sh on` refuses their group.
//!
//! With Next stay: every route that asks a model or a voice, whatever needs a key to an identity, and what sends a message into a chat.

use axum::Router;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_fetch::storage::Storage;
use js_compat::base64;
use serde_json::Value;

use crate::{
    to_next::to_next,
    uploads::{RENEW, days_left},
};

/// A login for the storage that only reads the two private buckets (`scripts/rust-private-files-role.sql`).
const FILES_KEY: &str = "ENO_RS_PRIVATE_FILES_KEY";

/// The role it is a token of: never that of the uploads, nor one that may do more.
const ROLE: &str = "eno_rust_private_files";

fn role(token: &str) -> Option<String> {
    let claims = base64::decode_lenient(token.split('.').nth(1)?);
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    Some(claims.get("role")?.as_str()?.to_owned())
}

fn files(var: impl Fn(&str) -> Option<String>) -> Result<Storage, String> {
    private_files(var, FILES_KEY, ROLE, "scripts/rust-private-files-role.sql")
}

/// A login for the storage: the token of `only` in the setting `name`, and of no other role. `script` makes the role and says how to renew
/// the token.
///
/// # Errors
/// The error names the setting, never a value.
pub(crate) fn private_files(
    var: impl Fn(&str) -> Option<String>,
    name: &str,
    only: &str,
    script: &str,
) -> Result<Storage, String> {
    let needed = |name: &str| {
        let value = var(name).filter(|value| !value.is_empty());
        value.ok_or_else(|| format!("{name} is not set"))
    };
    let public = needed("NEXT_PUBLIC_SUPABASE_URL")?;
    // On a developer's machine the storage is a stand-in at an address the client for the outside refuses.
    let here = var("ENO_RS_FAKE_SERVICES").map(|_| public.as_str());
    let key = needed(name)?;
    let storage = Storage::new(&public, here, &key);
    let storage = storage.map_err(|error| format!("{name}: {error}"))?;
    let left = days_left(name, &key, DbTime::now().millis())?;
    if left.is_some_and(|days| days < 0) {
        return Err(format!("{name} has ended"));
    }
    if left.is_some() && role(&key).as_deref() != Some(only) {
        return Err(format!("{name} is not a token of {only}"));
    }
    if let Some(days) = left.filter(|days| *days < RENEW) {
        tracing::error!(days, "{name} ends soon: {script} says how to renew it");
    }
    Ok(storage)
}

/// [`files`], where a setting that is missing is an error in the log.
pub(crate) fn files_or_none(var: impl Fn(&str) -> Option<String>) -> Option<Storage> {
    files(var)
        .inspect_err(|error| tracing::error!(%error, "the links to CVs and videos are not mounted"))
        .ok()
}

pub(crate) fn routes(files: Option<&Storage>) -> Router<Cx> {
    use eno_schools::routes::{
        id_complaint, id_review, id_vote, reviews_id_report, reviews_id_vote, state, suggest,
    };
    use eno_teachers::routes::{
        contact, cv, me_check_in, me_cover_zalo, me_draft, me_job_dms, me_video, video, video_share,
    };

    let all = Router::new()
        .merge(state::routes())
        .merge(suggest::routes())
        .merge(id_review::routes(to_next))
        .merge(id_vote::routes())
        .merge(id_complaint::routes())
        .merge(reviews_id_vote::routes())
        .merge(reviews_id_report::routes())
        .merge(me_check_in::routes())
        .merge(me_draft::routes())
        .merge(me_cover_zalo::reads())
        .merge(me_job_dms::routes())
        .merge(contact::routes())
        .merge(video_share::reads());
    if files.is_none() {
        return all;
    }
    all.merge(cv::routes())
        .merge(video::routes())
        .merge(me_video::reads())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_token_that_has_ended_or_is_of_another_role_is_refused() {
        let token = |role: &str, end: i64| {
            let claims = format!(r#"{{"role":"{role}","exp":{end}}}"#);
            format!("h.{}.s", base64::encode_url(claims.as_bytes()))
        };
        let with = |key: String| {
            files(|name| match name {
                "NEXT_PUBLIC_SUPABASE_URL" => Some("http://127.0.0.1:1".to_owned()),
                "ENO_RS_FAKE_SERVICES" => Some("true".to_owned()),
                FILES_KEY => Some(key.clone()),
                _ => None,
            })
            .map(|_| ())
        };
        let later = DbTime::now().millis() / 1000 + 90 * 86_400;
        assert_eq!(with(token(ROLE, later)), Ok(()));
        assert!(
            with(token(ROLE, 1_700_000_000))
                .unwrap_err()
                .contains("ended")
        );
        let uploads = with(token("eno_rust_files", later)).unwrap_err();
        assert!(uploads.contains("is not a token of"), "{uploads}");
        assert!(with(token("service_role", later)).is_err());
    }
}
