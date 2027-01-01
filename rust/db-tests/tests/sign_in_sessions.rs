//! Signing out, and what a sign-in asks of the database, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`: the record is written by its functions alone, and nothing of it can be read.

mod common;
mod signed_in;

use eno_db::RoleCheck;
use signed_in::{ALPHA, BETA, By, Test, run, server_with};
use tokio::net::TcpListener;

const PATH: &str = "/api/auth/signed-out";
const RECORD: &str = "SELECT concat_ws(' ', profile_id, host(first_seen_ip), host(sign_out_ip), signed_out_at IS NOT NULL,
    signed_in_at = (SELECT s.created_at FROM auth.sessions s WHERE s.id = session_id)) FROM sign_in_record
    WHERE profile_id::text LIKE '00000000-0000-4000-8000-0000000000b_' ORDER BY 1";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_signs_out_is_written_down_and_nobody_else() {
    let mut test = Test::new(RECORD).await;
    run(["DELETE FROM sign_in_record WHERE profile_id::text LIKE '00000000-0000-4000-8000-0000000000b_'".to_owned()]).await;
    // The switch of these routes is off in the server of the other tests.
    let app = server_with(&test.stand, &[("ENO_RS_SIGN_IN", "on")]);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    test.address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    let (alpha, _) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));

    let nobody = test.ask("POST", PATH, By::Nobody, "", "").await;
    assert_eq!(
        (nobody.status, &*nobody.body),
        (401, r#"{"error":"auth_required"}"#)
    );
    let answer = test.ask("POST", PATH, By::App(&alpha), "", "").await;
    assert_eq!((answer.status, &*answer.body), (200, r#"{"ok":true}"#));
    let expected = format!("{ALPHA} 203.0.113.9 203.0.113.9 t t");
    // Written after the answer.
    for _ in 0..50 {
        if test.rows().await == [expected.as_str()] {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("{:?}", test.rows().await);
}

/// Yes or no is all it learns about an account, and the tables stay closed.
#[tokio::test]
async fn the_login_asks_for_a_partner_and_reads_no_table() {
    let db = common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
        .await
        .expect("the service's login");
    run([
        r#"INSERT INTO "Profile" (id, email, phone, "updatedAt") VALUES ('00000000-0000-4000-8000-0000000051c1', 'c1@own2.example.test', '+84900051001', now()),
             ('00000000-0000-4000-8000-0000000051c2', 'c2@own2.example.test', '+84900051002', now()) ON CONFLICT DO NOTHING"#.to_owned(),
        r#"INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") VALUES ('own2-c1', 'x', '00000000-0000-4000-8000-0000000051c1', true),
             ('own2-c2', 'x', '00000000-0000-4000-8000-0000000051c2', false) ON CONFLICT DO NOTHING"#.to_owned(),
    ])
    .await;
    for (email, phone, partner) in [
        (Some("c1@own2.example.test"), None, true),
        (None, Some("+84900051001"), true),
        (Some("c2@own2.example.test"), None, false),
        (None, Some("+84900051002"), false),
        (Some("nobody@own2.example.test"), None, false),
        (None, None, false),
    ] {
        let asked = sqlx::query_scalar("SELECT is_partner_account($1, $2)")
            .bind(email)
            .bind(phone);
        let said: bool = asked.fetch_one(&db).await.expect("the function");
        assert_eq!(said, partner, "{email:?} {phone:?}");
    }
    for sql in [
        "SELECT session_id FROM sign_in_record",
        "DELETE FROM sign_in_record",
        "UPDATE sign_in_record SET signed_out_at = NULL",
        "SELECT id FROM auth.sessions",
        r#"SELECT email FROM "Profile""#,
    ] {
        let refused = sqlx::query(sql).execute(db.one_write()).await;
        let refused = refused.expect_err(sql);
        let state = refused.as_database_error().and_then(|error| error.code());
        assert_eq!(state.as_deref(), Some("42501"), "{sql}: {refused}");
    }
}
