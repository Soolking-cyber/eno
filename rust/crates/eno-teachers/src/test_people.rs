//! People of a throwaway database who are signed in: the functions of `scripts/rust-login-teachers.sql` answer nobody else.
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, PgConnection};
use eno_session::admin::Own;
use uuid::Uuid;

/// Their session has their own id.
#[allow(
    dead_code,
    reason = "area_teachers_1 takes this file too and only signs people in"
)]
pub(crate) const fn own(id: Uuid) -> Own {
    Own {
        id,
        session: Some(id),
    }
}

/// Signs everybody in who has an account now, or gets one later.
pub(crate) async fn all_signed_in(admin: &mut PgConnection) {
    sqlx::raw_sql(
        r#"INSERT INTO auth.users (id) SELECT id FROM public."Profile" ON CONFLICT DO NOTHING;
           INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM public."Profile" ON CONFLICT DO NOTHING;
           CREATE OR REPLACE FUNCTION public.test_signs_in() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$
           BEGIN
             INSERT INTO auth.users (id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
             INSERT INTO auth.sessions (id, user_id) VALUES (NEW.id, NEW.id) ON CONFLICT DO NOTHING;
             RETURN NEW;
           END $$;
           DROP TRIGGER IF EXISTS test_signs_in ON public."Profile";
           CREATE TRIGGER test_signs_in AFTER INSERT ON public."Profile" FOR EACH ROW EXECUTE FUNCTION public.test_signs_in()"#,
    )
    .execute(admin)
    .await
    .unwrap();
}

/// Somebody the auth server knows and the site has no account of.
#[allow(dead_code, reason = "not in every test that takes this file")]
pub(crate) async fn sign_in(admin: &mut PgConnection, id: Uuid) {
    for sql in [
        "INSERT INTO auth.users (id) VALUES ($1) ON CONFLICT DO NOTHING",
        "INSERT INTO auth.sessions (id, user_id) VALUES ($1, $1) ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(sql)
            .bind(id)
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}
