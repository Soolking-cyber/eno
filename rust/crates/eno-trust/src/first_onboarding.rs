//! `src/lib/core/first-onboarding.ts`: what the first choice of an account type sets off beside the profile's own row.

#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt, time::Duration};

use axum::http::HeaderMap;
use eno_base::{
    attribution::{Attribution, parse_attribution_cookie},
    consent_value::server_consent,
    mcp_read_capped::header_text,
    site_legal::tos_acceptance_stamp,
};
use eno_core::{
    cx::Cx,
    handle::{HandleOwner, auto_claim_handle},
    meta_capi::{
        MetaIdentifiers, meta_capi_configured, meta_user_data_from_headers, send_meta_capi_event,
    },
};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use js_compat::{
    date,
    value::{to_number, to_text, truthy},
};
use serde_json::{Map, Value};
use uuid::Uuid;

/// The columns of `Profile` a first onboarding reads.
#[derive(Clone)]
pub struct OnboardingProfile {
    pub id: Uuid,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub display_name: Option<String>,
    pub tos_version: Option<String>,
}

/// It names a person: that may not reach a log.
impl fmt::Debug for OnboardingProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingProfile").finish_non_exhaustive()
    }
}

/// The request behind an onboarding.
pub struct Visitor<'a> {
    pub headers: &'a HeaderMap,
    /// `eno_guard`'s answer.
    pub client_ip: &'a str,
    /// `isCurrentUserAppleLinkedByClaims()`; asked only where Meta is told of conversions. `true` where nobody can say.
    pub apple_linked: BoxFuture<'a, bool>,
}

/// How long each of the two tasks after the answer may take (decision 48).
const LIMIT: Duration = Duration::from_secs(15);

/// Keeps the channel that brought the visitor, if they allowed analytics, and tells Meta of the registration, by the rules of
/// [`eno_core::meta_capi`]. Both happen after the answer, so call it inside [`Db::run_to_end`]. `phone` is the one just given, not yet in `profile`.
pub async fn first_onboarding_effects(
    cx: &Cx,
    visitor: Visitor<'_>,
    profile: &OnboardingProfile,
    account_type: &str,
    phone: Option<&str>,
) {
    let headers = visitor.headers;
    let channel = channel(headers, DbTime::now());
    if let Some(channel) = channel.clone() {
        let (db, id) = (cx.db.clone(), profile.id);
        cx.db
            .spawn_tracked("onboarding.attribution", LIMIT, async move {
                if let Err(error) = keep(&db, id, &channel, DbTime::now()).await {
                    tracing::error!(
                        error,
                        "[attr] persist failed (run the Profile schema push?)"
                    );
                }
            });
    }
    if !meta_capi_configured(&cx.config) {
        return;
    }
    // ⛔ An address from Sign in with Apple never goes to Meta.
    let person = MetaIdentifiers {
        email: profile.email.clone(),
        phone: phone.map(str::to_owned),
        external_id: Some(profile.id.to_string()),
        apple_linked: Some(visitor.apple_linked.await),
    };
    let Ok(user) = meta_user_data_from_headers(headers, visitor.client_ip, person) else {
        tracing::error!("[meta-capi] CompleteRegistration: a cookie of Meta cannot be read");
        return;
    };
    let source_url = header_text(headers, "referer");
    let custom = custom_data(account_type, channel);
    let own = cx.clone();
    cx.db.spawn_tracked("onboarding.meta", LIMIT, async move {
        let url = source_url.as_deref();
        let name = "CompleteRegistration";
        send_meta_capi_event(&own, name, None, url, Some(&user), Some(custom)).await;
    });
}

/// The channel, only with consent to analytics.
fn channel(headers: &HeaderMap, now: DbTime) -> Option<Attribution> {
    if !server_consent(headers, now.millis()).a {
        return None;
    }
    // Several headers of cookies are one list.
    let cookies = headers.get_all("cookie").iter();
    let cookies: Vec<String> = cookies
        .map(|value| value.as_bytes().iter().map(|&b| char::from(b)).collect())
        .collect();
    parse_attribution_cookie(Some(&cookies.join("; ")))
}

fn custom_data(account_type: &str, channel: Option<Attribution>) -> Map<String, Value> {
    let mut custom = Map::new();
    custom.insert("content_name".to_owned(), "eno_account".into());
    custom.insert("status".to_owned(), account_type.into());
    if let Some(channel) = channel {
        custom.insert("source".to_owned(), channel.source);
        custom.insert("medium".to_owned(), channel.medium);
        if let Some(campaign) = channel.campaign {
            custom.insert("campaign".to_owned(), campaign);
        }
    }
    custom
}

/// All or nothing, as Prisma: the browser can write anything into its cookie, and one value of a wrong kind keeps the others out too.
async fn keep(db: &Db, id: Uuid, channel: &Attribution, now: DbTime) -> Result<(), String> {
    let text = |value: Option<&Value>| match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("a value of the cookie is no text"),
    };
    let landed = landed_at(channel.landing_at.as_ref(), now).ok_or("no time of landing")?;
    let kept = sqlx::query(
        r#"UPDATE "Profile" SET "attrSource" = $2, "attrMedium" = $3, "attrCampaign" = $4, "attrReferrer" = $5, "attrLandingAt" = $6,
             "updatedAt" = $7 WHERE id = $1"#,
    )
    .bind(id)
    .bind(text(Some(&channel.source))?)
    .bind(text(Some(&channel.medium))?)
    .bind(text(channel.campaign.as_ref())?)
    .bind(text(channel.referrer.as_ref())?)
    .bind(landed)
    .bind(now)
    .execute(db.one_write())
    .await;
    match kept {
        Ok(done) if done.rows_affected() == 1 => Ok(()),
        Ok(_) => Err("no such profile".to_owned()),
        Err(error) => Err(DbError::from(error).to_string()),
    }
}

/// `landingAt ? new Date(landingAt) : new Date()`; `None` for a date that is none.
#[allow(clippy::cast_possible_truncation)]
fn landed_at(value: Option<&Value>, now: DbTime) -> Option<DbTime> {
    let ms = match value.filter(|value| truthy(Some(value))) {
        None => return Some(now),
        Some(value @ (Value::Number(_) | Value::Bool(_))) => {
            date::time_clip(to_number(Some(value)))
        }
        Some(value) => date::parse(&to_text(Some(value))).ok()?,
    };
    if ms.is_nan() {
        return None;
    }
    // A year before the first is no date for Prisma.
    DbTime::from_millis(ms as i64).filter(|at| at.as_utc().year() > 0)
}

/// What an individual's first step writes. ⛔ The caller writes it in its own transaction with
/// `"accountType" = 'individual' … WHERE id = $1 AND "accountType" IS NULL`: a type somebody chose meanwhile stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnboardingWrite {
    /// `tosAcceptedAt` and `tosVersion`; `None` leaves both as they are.
    pub tos: Option<(DbTime, &'static str)>,
    /// The account has no name yet: the caller writes the one it has checked.
    pub name_if_none: bool,
}

/// The account step for a form that keeps its place. The caller must have shown the line about the Terms beside its button.
#[must_use]
pub fn individual_onboarding_write(
    display_name: Option<&str>,
    tos_version: Option<&str>,
    now: DbTime,
) -> OnboardingWrite {
    OnboardingWrite {
        tos: tos_acceptance_stamp(tos_version, now),
        name_if_none: display_name.is_none_or(str::is_empty),
    }
}

/// After that write is saved: the personal handle, then [`first_onboarding_effects`]. Never fails.
pub async fn after_individual_onboarding(
    cx: &Cx,
    visitor: Visitor<'_>,
    profile: &OnboardingProfile,
    name: Option<&str>,
) {
    auto_claim_handle(&cx.db, &HandleOwner::Profile(profile.id), name).await;
    let phone = profile.phone.as_deref();
    first_onboarding_effects(cx, visitor, profile, "individual", phone).await;
}

#[cfg(test)]
#[path = "first_onboarding_tests.rs"]
mod tests;
