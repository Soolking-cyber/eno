//! `src/app/api/profile/digest-prefs/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The switch for the weekly mail, for a person who is signed in. A switch is one yes or no of the profile: [`Switch`] serves the one for
//! the daily reminder too.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{JSON_BODY_CAP, code, exports, read_json_within};
use eno_session::admin::Own;
use serde_json::{Value, json};

use super::profile::{Auth, Refusal, bad, for_own};

pub(super) struct Switch {
    pub path: &'static str,
    /// Its name in the body and in the answer.
    pub key: &'static str,
    /// Its name in `own_mail_switches` and `own_mail_switch_set`.
    pub name: &'static str,
}

static WEEKLY_DIGEST: Switch = Switch {
    path: "/api/profile/digest-prefs",
    key: "weeklyDigestOptIn",
    name: "weekly",
};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    WEEKLY_DIGEST.routes(to_next)
}

impl Switch {
    pub(super) fn routes(&'static self, to_next: fn() -> Response) -> Router<Cx> {
        let auth = Auth::default();
        let own = auth.clone();
        let get = move |State(cx): State<Cx>, request: Request| {
            let auth = own.clone();
            async move {
                let read = |db, me, _| self.read(db, me);
                for_own(cx, &auth, self.path, to_next, request, read).await
            }
        };
        let post = move |State(cx): State<Cx>, request: Request| {
            let auth = auth.clone();
            async move {
                let set = |db, me, request| self.set(db, me, request);
                for_own(cx, &auth, self.path, to_next, request, set).await
            }
        };
        Router::new().route(self.path, exports().get(get).post(post).done())
    }

    async fn read(&self, db: Db, me: Own) -> Result<Value, Refusal> {
        let switches: (bool, bool) =
            sqlx::query_as("SELECT weekly, daily FROM public.own_mail_switches($1, $2)")
                .bind(me.id)
                .bind(me.session)
                .fetch_one(&db)
                .await
                .map_err(DbError::from)?;
        let on = if self.name == "weekly" {
            switches.0
        } else {
            switches.1
        };
        Ok(json!({ self.key: on }))
    }

    async fn set(&'static self, db: Db, me: Own, request: Request) -> Result<Value, Refusal> {
        let body = read_json_within(request, JSON_BODY_CAP).await;
        // Whatever the content type. A bare `null` is refused too.
        let body = body.ok().filter(|body| !body.is_null());
        let body = body.ok_or(Refusal::InvalidBody)?;
        let on = body.get(self.key).and_then(Value::as_bool);
        let on = on.ok_or(bad(code!("invalid")))?;
        let own = db.clone();
        db.run_to_end(async move { self.save(&own, me, on).await })
            .await?;
        Ok(json!({ "ok": true, self.key: on }))
    }

    async fn save(&self, db: &Db, me: Own, on: bool) -> Result<(), DbError> {
        let write = sqlx::query_scalar("SELECT public.own_mail_switch_set($1, $2, $3, $4)");
        let write = write.bind(me.id).bind(me.session).bind(self.name).bind(on);
        // Prisma's `update`: a row that is not there is an error.
        if !write.fetch_one(db.one_write()).await? {
            return Err(sqlx::Error::RowNotFound.into());
        }
        Ok(())
    }
}
