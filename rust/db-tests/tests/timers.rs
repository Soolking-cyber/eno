//! The nightly jobs through the whole server, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`. The storage
//! is a stand-in; no translator is set.
//!
//! For each job: a rehearsal says what the run then does and leaves every row as it was, and without a right it fails.

mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::{Body, Bytes, to_bytes},
    extract::State,
    http::{Method, Request, Uri},
};
use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Executor};
use tower::ServiceExt;

const JOBS: &str =
    "price-stats,school-proof-retention,teacher-draft-retention,video-gc, warm-translations";

type Asked = Arc<Mutex<Vec<String>>>;

/// The bucket of clips: one a listing shows, one nobody shows, a new one, and a folder. Everything else is noted.
async fn stand_in(
    State(asked): State<Asked>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Json<Value> {
    if uri.path().contains("/object/list/") {
        let file = |name: &str, at: &str| json!({ "name": name, "created_at": at });
        return Json(json!([
            file("1700000000000-shown.mp4", "2026-01-01T00:00:00.000Z"),
            file("1700000000000-gone.mp4", "2026-01-01T00:00:00.000Z"),
            file("1700000000000-new.mp4", "2099-01-01T00:00:00.000Z"),
            file("folder", "2026-01-01T00:00:00.000Z"),
        ]));
    }
    let said = format!("{method} {} {}", uri.path(), String::from_utf8_lossy(&body));
    asked.lock().expect("lock").push(said);
    Json(json!([]))
}

struct Site {
    app: Router,
    asked: Asked,
}

impl Site {
    async fn start() -> Self {
        let asked = Asked::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let stand = Router::new().fallback(stand_in).with_state(asked.clone());
        tokio::spawn(async move { axum::serve(listener, stand).await });
        let env = move |name: &str| {
            let value = match name {
                "EDGE_SECRET" => "edge",
                "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
                "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
                "NEXT_PUBLIC_SUPABASE_URL" | "ENO_NEXT_URL" => &base,
                "ENO_INTERNAL_SECRET" => return Some("i".repeat(64)),
                "ENO_RS_FILES_KEY" => "files",
                "ENO_RS_FAKE_SERVICES" => "http://127.0.0.1:1",
                "ENO_RS_TIMERS" => JOBS,
                "CRON_SECRET" => "word",
                "HIDDEN_DESK_OWNER_EMAILS" => "desk@tm.example.test",
                _ => return None,
            };
            Some(value.to_owned())
        };
        let guard = eno_guard::Guard::new(eno_server::settings(&env).expect("settings"));
        let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
        let pilot = eno_server::pilot(&env).expect("pilot");
        let app = eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app");
        Self { app, asked }
    }

    /// As eno-cron.sh asks: past nginx, so without the edge secret.
    async fn get(&self, path: &str, word: &str) -> (u16, Value) {
        let request = Request::get(format!("/api/cron/{path}"))
            .header("host", "eno.vn")
            .header("authorization", format!("Bearer {word}"));
        let request = request.body(Body::empty()).expect("request");
        let answer = self.app.clone().oneshot(request).await.expect("answer");
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 99_999).await.expect("body");
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn rehearse(&self, job: &str) -> Value {
        let (status, said) = self.get(&format!("{job}/rehearsal"), "word").await;
        assert_eq!(status, 200, "{job}: {said}");
        said
    }

    async fn run(&self, job: &str) -> Value {
        let (status, said) = self.get(job, "word").await;
        assert_eq!(status, 200, "{job}: {said}");
        said
    }

    /// Without this right neither the rehearsal nor the run works.
    async fn needs(&self, job: &str, right: &str) {
        run([format!("REVOKE {right} FROM eno_rust")]).await;
        let path = format!("{job}/rehearsal");
        let (rehearsed, ran) = (self.get(&path, "word").await, self.get(job, "word").await);
        run([format!("GRANT {right} TO eno_rust")]).await;
        assert_eq!((rehearsed.0, ran.0), (500, 500), "{job} without {right}");
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("lock"))
    }
}

async fn run(statements: impl IntoIterator<Item = String>) {
    let mut db = common::owner().await;
    for sql in statements {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

/// Every row the jobs may touch.
async fn rows() -> String {
    let tables = [
        "\"PriceStat\"",
        "\"SchoolEmployment\"",
        "\"SchoolVoteEvent\"",
        "\"TeacherDraft\"",
        "\"TeacherPrivate\"",
        "\"TeacherZaloReveal\"",
        "\"Translation\"",
        "outcome_session",
        "sign_in_record",
        "compliance_audit",
    ];
    let one = |table: &str| {
        format!(
            "coalesce((SELECT string_agg(to_jsonb(t)::text, chr(10) ORDER BY to_jsonb(t)::text) FROM {table} t), '')"
        )
    };
    let badges = r#"coalesce((SELECT string_agg(id || coalesce("marketPosition", ''), ',' ORDER BY id) FROM "Listing"), '')"#;
    let all = tables.map(one).join(" || chr(12) || ");
    let mut db = common::owner().await;
    sqlx::query_scalar(AssertSqlSafe(format!("SELECT {all} || {badges}")))
        .fetch_one(&mut db)
        .await
        .expect("rows")
}

async fn count(what: &str) -> i64 {
    let mut db = common::owner().await;
    sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {what}")))
        .fetch_one(&mut db)
        .await
        .expect("count")
}

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-00000007{n:04}")
}

async fn seed() {
    let mut sql = vec![
        r#"DELETE FROM "Listing" WHERE id LIKE 'tm-%'"#.to_owned(),
        r#"DELETE FROM "Seller" WHERE id LIKE 'tm-%'"#.to_owned(),
        r#"DELETE FROM "School" WHERE id LIKE 'tm-%'"#.to_owned(),
        r#"DELETE FROM "Profile" WHERE email LIKE '%@tm.example.test'"#.to_owned(),
        r#"DELETE FROM "TeacherZaloReveal" WHERE id LIKE 'tm-%'"#.to_owned(),
        r#"DELETE FROM "PriceStat""#.to_owned(),
        r#"DELETE FROM "Category" WHERE id = 'tm-c'"#.to_owned(),
        "DELETE FROM sign_in_record".to_owned(),
        "DELETE FROM outcome_session".to_owned(),
    ];
    for (n, name) in [(0, "desk"), (1, "a"), (2, "b"), (3, "c")] {
        let id = id(n);
        sql.push(format!(
            r#"INSERT INTO "Profile" (id, email, "updatedAt") VALUES ('{id}', '{name}@tm.example.test', now())"#
        ));
        sql.push(format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES ('tm-{name}', '{name}', '{id}')"#
        ));
    }
    let (a, b, c) = (id(1), id(2), id(3));
    sql.extend([
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('tm-c', 'tm-things', 'T', 'T', 'x', 'x')"#.to_owned(),
        // Twelve of one model: a band, and a badge for each.
        r#"INSERT INTO "Listing" (id, title, description, price, currency, condition, location, city, images, "categoryId", "subcategorySlug", "sellerId",
             "brandSlug", model, status, verified, "listingType", video, "updatedAt")
           SELECT 'tm-' || n, 'Thing ' || n, 'Text', 1000000 + n * 10000, '₫', 'used', 'Q1', 'HCMC', '[]', 'tm-c', 'phones', 'tm-a', 'tm-brand', 'M1', 'active', true, 'sell',
                  CASE WHEN n = 1 THEN 'https://x.supabase.co/storage/v1/object/public/listing-videos/1700000000000-shown.mp4' END, now()
             FROM generate_series(1, 12) n"#.to_owned(),
        r#"INSERT INTO "PriceStat" ("brandSlug", model, segment, n, p25, median, p75, "updatedAt") VALUES ('tm-old', 'M', 's', 9, 1, 2, 3, now() - interval '3 days')"#.to_owned(),
        // One proof nobody looked at in time, one decided long ago, and one still open.
        r#"INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('tm-s', 'tm-s', 'S', 'language_centre', now())"#.to_owned(),
        format!(r#"INSERT INTO "SchoolEmployment" (id, "schoolId", "profileId", status, "linkedinUrl", challenge, "purgeAt", "updatedAt") VALUES
             ('tm-1', 'tm-s', '{a}', 'pending', 'l', 'c', now() - interval '2 days', now()), ('tm-2', 'tm-s', '{b}', 'rejected', 'l', NULL, now() - interval '2 days', now()),
             ('tm-3', 'tm-s', '{c}', 'pending', 'l', 'c', now() + interval '2 days', now())"#),
        // The first is superseded; the second stands, as old as it is; the third took a vote back.
        format!(r#"INSERT INTO "SchoolVoteEvent" ("schoolId", "profileId", value, at) VALUES
             ('tm-s', '{a}', 1, now() - interval '900 days'), ('tm-s', '{a}', 1, now() - interval '800 days'), ('tm-s', '{b}', 0, now() - interval '800 days')"#),
        format!(r#"INSERT INTO "TeacherDraft" ("profileId", data, step, "updatedAt") VALUES ('{a}', '{{}}', 'x', now() - interval '91 days'), ('{b}', '{{}}', 'x', now() - interval '80 days')"#),
    ]);
    for (teacher, account, open) in [("tm-off", &b, false), ("tm-on", &c, true)] {
        sql.push(format!(
            r#"INSERT INTO "TeacherProfile" (id, "profileId", "fullName", headline, nationality, "currentCity", "consentPublicAt", "coverOpen", "coverRateVnd", "coverConsentVersion",
                 "coverConsentAt", "coverSlots", "coverAreas", "updatedAt")
               VALUES ('{teacher}', '{account}', 'N', 'H', 'GB', 'HCMC', now(), {open}, 100000, 'v', now(), '{{mon-am}}', '{{q1}}', now())"#
        ));
        sql.push(format!(
            r#"INSERT INTO "TeacherPrivate" ("teacherProfileId", "coverZalo", "updatedAt") VALUES ('{teacher}', '0900000000', now())"#
        ));
    }
    sql.extend([
        r#"INSERT INTO "TeacherZaloReveal" (id, "viewerName", "teacherProfileId", "grantAt", day, "poolKey") VALUES
             ('tm-1', 'V', NULL, now(), '2020-01-01', NULL), ('tm-2', 'V', 'tm-on', now(), '2020-01-01', 'k'), ('tm-3', 'V', NULL, now(), '2099-01-01', 'k')"#.to_owned(),
        "INSERT INTO outcome_session (id, channel, family, lang, market, started_at) VALUES ('tm-1', 'direct', 'home', 'en', 'vn', now() - interval '29 weeks'),
             ('tm-2', 'direct', 'home', 'en', 'vn', now() - interval '27 weeks')".to_owned(),
        // One long over, one whose session has just gone.
        format!("INSERT INTO sign_in_record (session_id, profile_id, signed_in_at, ended_seen_at) VALUES
             (gen_random_uuid(), '{a}', now() - interval '500 days', now() - interval '401 days'), (gen_random_uuid(), '{a}', now(), NULL)"),
    ]);
    run(sql).await;
}

/// The same numbers, whatever else each says.
fn same(rehearsed: &Value, ran: &Value, names: &[&str]) {
    for name in names {
        assert!(!rehearsed[*name].is_null(), "{name}: {rehearsed}");
        assert_eq!(rehearsed[*name], ran[*name], "{name}");
    }
}

#[tokio::test]
async fn the_nightly_jobs_need_exactly_their_rights() {
    seed().await;
    let site = Site::start().await;
    for path in ["price-stats", "price-stats/rehearsal", "video-gc/rehearsal"] {
        assert_eq!(site.get(path, "other").await.0, 401, "{path}");
    }
    assert_eq!(site.get("licence-holds", "word").await.0, 404);
    // The desks are kept for ten minutes once they are known, so this comes first.
    let desks = "EXECUTE ON FUNCTION public.desk_seller_ids(text[])";
    site.needs("price-stats", desks).await;
    seed().await;

    // Whatever time the service names, the clock of the database has the last word.
    let far = [
        "close_late_school_proofs('2999-01-01', 'x', NULL)",
        "erase_school_proof_links('2999-01-01', NULL)",
        "prune_school_votes('2999-01-01', NULL)",
        "purge_teacher_drafts('2999-01-01')",
        "erase_cover_view_keys('2999-01-01')",
        "drop_orphan_cover_views('2999-01-01')",
    ];
    let mut db = common::owner().await;
    let done: Vec<i64> = sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT unnest(ARRAY[{}])",
        far.join(", ")
    )))
    .fetch_all(&mut db)
    .await
    .expect("sweeps");
    assert_eq!(done, [1, 1, 2, 1, 1, 1]);
    // A number goes only while the cover is off, whoever is named.
    let open: bool = sqlx::query_scalar("SELECT drop_cover_number('tm-on')")
        .fetch_one(&mut db)
        .await
        .expect("open");
    assert!(!open);
    seed().await;
    let as_it_was = rows().await;
    let mut said = Vec::new();
    for job in [
        "price-stats",
        "school-proof-retention",
        "teacher-draft-retention",
        "video-gc",
        "warm-translations",
    ] {
        said.push(site.rehearse(job).await);
        assert!(
            rows().await == as_it_was,
            "the rehearsal of {job} left something"
        );
    }
    assert!(site.asked().is_empty(), "a rehearsal changed the storage");

    for right in [
        r#"UPDATE ("marketPosition") ON "Listing""#,
        r#"INSERT ("n") ON "PriceStat""#,
        r#"UPDATE ("n") ON "PriceStat""#,
        r#"SELECT ("updatedAt") ON "PriceStat""#,
        r#"DELETE ON "PriceStat""#,
    ] {
        site.needs("price-stats", right).await;
    }
    for right in [
        "close_late_school_proofs(timestamp, text, text[])",
        "erase_school_proof_links(timestamp, text[])",
        "prune_school_votes(timestamp, text[])",
    ] {
        let right = format!("EXECUTE ON FUNCTION public.{right}");
        site.needs("school-proof-retention", &right).await;
    }
    for right in [
        "purge_teacher_drafts(timestamp)",
        "erase_cover_view_keys(text)",
        "drop_orphan_cover_views(text)",
        "cover_numbers_to_drop(bigint)",
        "sweep_sign_in_records()",
    ] {
        let right = format!("EXECUTE ON FUNCTION public.{right}");
        site.needs("teacher-draft-retention", &right).await;
    }
    site.needs("teacher-draft-retention", "DELETE ON outcome_session")
        .await;
    // The run alone needs these: a rehearsal erases no number. Each failure leaves the number where it is.
    for right in [
        "EXECUTE ON FUNCTION public.drop_cover_number(text)",
        r#"SELECT ("id") ON compliance_audit"#,
        r#"SELECT ("rowHash") ON compliance_audit"#,
        r#"INSERT ("detail") ON compliance_audit"#,
        "USAGE ON SEQUENCE compliance_audit_id_seq",
    ] {
        seed().await;
        run([format!("REVOKE {right} FROM eno_rust")]).await;
        let ran = site.get("teacher-draft-retention", "word").await;
        run([format!("GRANT {right} TO eno_rust")]).await;
        assert_eq!(ran.0, 500, "{right}");
        let kept = r#""TeacherPrivate" WHERE "coverZalo" IS NOT NULL"#;
        assert_eq!(count(kept).await, 2, "{right}");
    }

    seed().await;
    let audited = count("compliance_audit").await;
    let ran = site.run("price-stats").await;
    same(
        &said[0],
        &ran,
        &["segments", "fallback", "pruned", "positioned"],
    );
    assert_eq!(ran["pruned"], 1);
    let low = r#""Listing" WHERE id LIKE 'tm-%' AND "marketPosition" = 'low'"#;
    assert_eq!(count(low).await, 3);
    let after = site.rehearse("price-stats").await;
    assert_ne!(said[0]["before"], said[0]["after"]);
    assert_eq!(said[0]["after"], after["before"]);
    assert_eq!(after["before"], after["after"]);

    let ran = site.run("school-proof-retention").await;
    let counts = ["expired", "erased", "reviews", "voteEvents"];
    same(&said[1], &ran, &counts);
    assert_eq!(
        counts.map(|name| ran[name].as_u64()),
        [1, 1, 0, 2].map(Some)
    );
    let links = r#""SchoolEmployment" WHERE "linkedinUrl" IS NOT NULL"#;
    assert_eq!(count(links).await, 1);

    let ran = site.run("teacher-draft-retention").await;
    let counts = [
        "deleted",
        "outcomeSessionsPurged",
        "signInRecordsPurged",
        "zalo",
    ];
    same(&said[2], &ran, &counts);
    let zalo = json!({ "poolKeysErased": 1, "countsDeleted": 1, "numbersDeleted": 1 });
    assert_eq!(
        counts.map(|name| ran[name].clone()),
        [json!(1), json!(1), json!(1), zalo]
    );
    assert_eq!(count("compliance_audit").await, audited + 1);
    assert_eq!(
        count("sign_in_record WHERE ended_seen_at IS NOT NULL").await,
        1
    );

    let ran = site.run("video-gc").await;
    same(&said[3], &ran, &["referenced", "removed"]);
    assert_eq!(ran["removed"], 1);
    let asked = site.asked();
    assert!(
        asked.len() == 1 && asked[0].contains("gone.mp4"),
        "{asked:?}"
    );

    // The run itself is not tried here: it asks translators. Its rights are those of /api/translate.
    assert!(said[4]["totalMissing"].as_u64() > Some(1000), "{}", said[4]);
}
