//! `src/app/api/profile/locale/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The language a person has chosen, so that notices and mails come in it. The page sends it at every change of language and waits for nothing;
//! a guest gets 401.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
};
use eno_base::i18n_langs::LANGS;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, code, exports, read_json_within};
use js_compat::text::trim;
use serde_json::{Value, json};
use uuid::Uuid;

use super::profile::{Auth, Refusal, answered, bad, has_no_text, one_row};

const PATH: &str = "/api/profile/locale";
/// `DEFAULT_JSON_CAP` of `route()`.
const MAX_BODY: usize = 64 * 1024;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = move |State(cx): State<Cx>, request: Request| {
        let auth = auth.clone();
        async move {
            answered(&cx, &auth, PATH, request, async |caller, request| {
                // The token alone, without the auth server: this is asked often and opens nothing.
                let me = caller.profile_id().await.filter(|me| !me.is_empty());
                save_locale(&cx.db, me.ok_or(ApiError::auth_required())?, request).await
            })
            .await
        }
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn save_locale(db: &Db, me: &str, request: Request) -> Result<Value, Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let fields = body.as_object().ok_or(ApiError::bad_request())?;
    let locale = fields.get("locale").filter(|value| !value.is_null());
    let locale = locale.filter(|value| !has_no_text(value));
    let locale = locale.map(|value| js_compat::value::to_text(Some(value)));
    let known = |text: String| {
        let sent = trim(&text);
        LANGS.iter().map(|l| l.as_str()).find(|code| *code == sent)
    };
    let locale = locale.and_then(known).ok_or(bad(code!("invalid_locale")))?;
    let me = Uuid::parse_str(me)
        .map_err(|_| Refusal::Fault(Error::Other("a token for no profile".to_owned())))?;
    let own = db.clone();
    db.run_to_end(async move { keep(&own, me, locale).await })
        .await?;
    Ok(json!({ "ok": true }))
}

/// Writes only what changed. A write that fails is logged: the page keeps the language by itself.
async fn keep(db: &Db, me: Uuid, locale: &'static str) -> Result<(), DbError> {
    let now: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT locale FROM "Profile" WHERE id = $1"#)
            .bind(me)
            .fetch_optional(db)
            .await?;
    if now.is_none_or(|now| now.as_deref() == Some(locale)) {
        return Ok(());
    }
    let write = r#"UPDATE "Profile" SET locale = $2, "updatedAt" = $3 WHERE id = $1"#;
    let write = sqlx::query(write).bind(me).bind(locale);
    let done = write.bind(DbTime::now()).execute(db.one_write()).await;
    if let Err(error) = done.map_err(DbError::from).and_then(one_row) {
        tracing::error!(op = "profile.saveLocale", %error, "a language was not kept");
    }
    Ok(())
}
