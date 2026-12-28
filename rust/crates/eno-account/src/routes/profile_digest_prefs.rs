//! `src/app/api/profile/digest-prefs/route.ts`; unit `area:profile#1`, note `area-profile-1.md`.
//!
//! The switch for the weekly mail, for a person who is signed in. A switch is one yes or no of the profile: [`Switch`] serves the one for
//! the daily reminder too.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{code, exports};
use eno_session::admin::Profile;
use serde_json::{Value, json};
use uuid::Uuid;

use super::profile::{Asked, Auth, Refusal, bad, for_profile, one_row, read_body};

pub(super) struct Switch {
    pub path: &'static str,
    /// Its name in the body and in the answer.
    pub key: &'static str,
    pub is_on: fn(&Profile) -> bool,
    /// `$1` the profile, `$2` the switch, `$3` the time.
    pub write: &'static str,
}

static WEEKLY_DIGEST: Switch = Switch {
    path: "/api/profile/digest-prefs",
    key: "weeklyDigestOptIn",
    is_on: |profile| profile.weekly_digest_opt_in,
    write: r#"UPDATE "Profile" SET "weeklyDigestOptIn" = $2, "updatedAt" = $3 WHERE id = $1"#,
};

pub fn routes() -> Router<Cx> {
    WEEKLY_DIGEST.routes()
}

impl Switch {
    pub(super) fn routes(&'static self) -> Router<Cx> {
        let auth = Auth::default();
        let own = auth.clone();
        let get = move |State(cx): State<Cx>, request: Request| {
            let auth = own.clone();
            async move { for_profile(cx, &auth, self.path, request, |asked| self.read(asked)).await }
        };
        let post = move |State(cx): State<Cx>, request: Request| {
            let auth = auth.clone();
            async move { for_profile(cx, &auth, self.path, request, |asked| self.set(asked)).await }
        };
        Router::new().route(self.path, exports().get(get).post(post).done())
    }

    async fn read(&self, asked: Asked) -> Result<Value, Refusal> {
        Ok(json!({ self.key: (self.is_on)(&asked.profile) }))
    }

    async fn set(&'static self, asked: Asked) -> Result<Value, Refusal> {
        let body = read_body(asked.request).await?;
        let on = body.get(self.key).and_then(Value::as_bool);
        let on = on.ok_or(bad(code!("invalid")))?;
        let (db, me) = (asked.cx.db, asked.profile.id);
        let own = db.clone();
        db.run_to_end(async move { self.save(&own, me, on).await })
            .await?;
        Ok(json!({ "ok": true, self.key: on }))
    }

    async fn save(&self, db: &Db, me: Uuid, on: bool) -> Result<(), DbError> {
        let write = sqlx::query(self.write).bind(me).bind(on);
        let done = write.bind(DbTime::now()).execute(db.one_write()).await?;
        one_row(done)
    }
}
