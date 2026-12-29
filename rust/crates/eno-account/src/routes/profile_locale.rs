//! `src/app/api/profile/locale/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The language a person has chosen, so that notices and mails come in it. The page sends it at every change of language and waits for nothing;
//! a guest gets 401. So does a session that has ended, for which TypeScript still writes until its token ends.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_base::i18n_langs::LANGS;
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, JSON_BODY_CAP, code, exports, read_json_within};
use eno_session::admin::Own;
use js_compat::text::trim;
use serde_json::{Value, json};
use uuid::Uuid;

use super::profile::{Auth, Refusal, answered, bad, has_no_text};

const PATH: &str = "/api/profile/locale";

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let auth = Auth::default();
    let post = move |State(cx): State<Cx>, request: Request| {
        let auth = auth.clone();
        async move {
            let next = Some(to_next);
            answered(&cx, &auth, PATH, next, request, async |caller, request| {
                // The token alone, without the auth server: this is asked often and opens nothing.
                let me = caller.profile_id().await.filter(|me| !me.is_empty());
                let me = me.and_then(|me| Uuid::try_parse(me).ok());
                let me = Own {
                    id: me.ok_or(ApiError::auth_required())?,
                    session: caller.session().await,
                };
                save_locale(&cx.db, me, request).await
            })
            .await
        }
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn save_locale(db: &Db, me: Own, request: Request) -> Result<Value, Refusal> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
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
    let own = db.clone();
    let kept = db.run_to_end(async move { keep(&own, me, locale).await });
    if !kept.await? {
        return Err(ApiError::auth_required().into());
    }
    Ok(json!({ "ok": true }))
}

/// Writes only what changed. False: the session has ended. A write that fails is a 500 here; TypeScript logs it and says `ok`. The page looks at
/// neither.
async fn keep(db: &Db, me: Own, locale: &'static str) -> Result<bool, DbError> {
    let kept = sqlx::query_scalar("SELECT public.own_language_set($1, $2, $3)");
    let kept = kept.bind(me.id).bind(me.session).bind(locale);
    Ok(kept.fetch_one(db.one_write()).await?)
}
