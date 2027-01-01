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
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, compute_row_hash};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tower::ServiceExt;

const JOBS: &str = "new-apple,price-stats,school-proof-retention,secondhand-showcase,teacher-draft-retention,video-gc, warm-translations";

type Asked = Arc<Mutex<Vec<String>>>;

/// The tests take rights and policies away for a moment, so one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    let names: Value = serde_json::from_slice(&body).unwrap_or_default();
    let names = names["prefixes"].as_array().into_iter().flatten();
    Json(names.map(|name| json!({ "name": name })).collect())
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

/// Every escape of a JSON text, and a letter outside ASCII.
const ODD: &str = r#"E'tm-"\\/\b\f\n\r\t\x01\x7fé\u2028'"#;

async fn the_audit_log_is_out_of_reach() {
    let mut db = common::owner().await;
    let mut may = async |what: &str| -> bool {
        let sql = AssertSqlSafe(format!("SELECT {what}"));
        let may = sqlx::query_scalar(sql).fetch_one(&mut db).await;
        may.expect("may")
    };
    for right in ["SELECT", "INSERT", "UPDATE", "REFERENCES"] {
        let any = format!("has_any_column_privilege('eno_rust', 'compliance_audit', '{right}')");
        assert!(!may(&any).await, "{right}");
    }
    let whole = "has_table_privilege('eno_rust', 'compliance_audit', 'DELETE, TRUNCATE, TRIGGER, MAINTAIN')";
    assert!(!may(whole).await);
    let sequence =
        "has_sequence_privilege('eno_rust', 'compliance_audit_id_seq', 'USAGE, SELECT, UPDATE')";
    assert!(!may(sequence).await);
    let badge = r#"has_any_column_privilege('eno_rust', '"Listing"', 'UPDATE')"#;
    assert!(!may(badge).await);
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Line {
    occurred_at: eno_db::DbTime,
    actor_type: String,
    actor_id: Option<String>,
    actor_ip: Option<String>,
    action: String,
    subject_type: String,
    subject_id: String,
    detail: Value,
    legal_basis: Option<String>,
    prev_hash: Option<String>,
    row_hash: String,
}

/// The function of the database writes the row, so its hash must be the one the app's own code gives that row.
async fn the_audit_rows_are_those_of_the_app() {
    let mut db = common::owner().await;
    let lines: Vec<Line> =
        sqlx::query_as("SELECT * FROM compliance_audit ORDER BY id DESC LIMIT 2")
            .fetch_all(&mut db)
            .await
            .expect("lines");
    let mut teachers = Vec::new();
    for line in &lines {
        assert_eq!(
            (&*line.actor_type, &*line.action, &*line.subject_type),
            ("system", "teacher.zalo.off", "profile")
        );
        assert_eq!(line.detail["reason"], "sweep_cover_off");
        assert!(line.actor_id.is_none() && line.actor_ip.is_none() && line.legal_basis.is_none());
        let row = AuditInput {
            actor_type: ActorType::System,
            actor_id: None,
            actor_ip: None,
            action: &line.action,
            subject_type: SubjectType::Profile,
            subject_id: &line.subject_id,
            detail: &line.detail,
            legal_basis: None,
        };
        let hash = compute_row_hash(line.prev_hash.as_deref(), &row, line.occurred_at);
        assert_eq!(line.row_hash, hash, "{}", line.detail);
        teachers.push((
            line.detail["teacherProfileId"].clone(),
            line.subject_id.clone(),
        ));
    }
    teachers.sort_by(|a, b| a.1.cmp(&b.1));
    let odd = "tm-\"\\/\u{8}\u{c}\n\r\t\u{1}\u{7f}é\u{2028}";
    assert_eq!(teachers, [(json!("tm-off"), id(2)), (json!(odd), id(3))]);
    assert_eq!(count("compliance_audit_verify_chain()").await, 0);
}

#[tokio::test]
async fn the_nightly_jobs_need_exactly_their_rights() {
    let _turn = TURN.lock().await;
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
        "close_late_school_proofs('2999-01-01', NULL)",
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
        "EXECUTE ON FUNCTION public.set_price_badges()",
        r#"INSERT ("n") ON "PriceStat""#,
        r#"UPDATE ("n") ON "PriceStat""#,
        r#"SELECT ("updatedAt") ON "PriceStat""#,
        r#"DELETE ON "PriceStat""#,
    ] {
        site.needs("price-stats", right).await;
    }
    for right in [
        "close_late_school_proofs(timestamp, text[])",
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
    // The run alone needs this: a rehearsal erases no number.
    seed().await;
    let right = "EXECUTE ON FUNCTION public.drop_cover_number(text)";
    run([format!("REVOKE {right} FROM eno_rust")]).await;
    let ran = site.get("teacher-draft-retention", "word").await;
    run([format!("GRANT {right} TO eno_rust")]).await;
    assert_eq!(ran.0, 500);
    let numbers = r#""TeacherPrivate" WHERE "coverZalo" IS NOT NULL"#;
    assert_eq!(count(numbers).await, 2);

    the_audit_log_is_out_of_reach().await;

    // While the log is busy a number stays where it is.
    let mut busy = common::owner().await;
    let lock = |name| format!("SELECT {name}(hashtext('compliance_audit'))");
    let held = busy.execute(AssertSqlSafe(lock("pg_advisory_lock"))).await;
    held.expect("lock");
    let ran = site.get("teacher-draft-retention", "word").await;
    busy.execute(AssertSqlSafe(lock("pg_advisory_unlock")))
        .await
        .expect("unlock");
    assert_eq!(ran.0, 500);
    assert_eq!(count(numbers).await, 2);

    // Without its policy a table has no rows for this login, and no error says so: every clip then looks abandoned.
    run([r#"ALTER POLICY eno_rust_select ON "Listing" USING (false)"#.to_owned()]).await;
    let as_it_was = rows().await;
    let bands = (
        site.get("price-stats/rehearsal", "word").await.0,
        site.get("price-stats", "word").await.0,
    );
    let (rehearsed, ran) = (
        site.get("video-gc/rehearsal", "word").await,
        site.get("video-gc", "word").await,
    );
    run([r#"ALTER POLICY eno_rust_select ON "Listing" USING (true)"#.to_owned()]).await;
    assert_eq!(bands, (500, 500));
    assert!(rows().await == as_it_was, "a refused run removed something");
    assert_eq!((rehearsed.0, ran.0), (500, 500), "{ran:?}");
    let why = "refused, nothing deleted: 2 files look abandoned, no listing shows a clip";
    assert_eq!(ran.1, json!({ "error": why, "orphans": 2 }));
    assert!(site.asked().is_empty(), "a refused run deleted something");

    seed().await;
    // A second one, whose id needs every escape of a JSON text.
    run([
        r#"UPDATE "TeacherProfile" SET "coverOpen" = false WHERE id = 'tm-on'"#.to_owned(),
        format!("UPDATE \"TeacherProfile\" SET id = {ODD} WHERE id = 'tm-on'"),
    ])
    .await;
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

    let rehearsed = site.rehearse("teacher-draft-retention").await;
    let ran = site.run("teacher-draft-retention").await;
    let counts = [
        "deleted",
        "outcomeSessionsPurged",
        "signInRecordsPurged",
        "zalo",
    ];
    same(&rehearsed, &ran, &counts);
    let zalo = json!({ "poolKeysErased": 1, "countsDeleted": 1, "numbersDeleted": 2 });
    assert_eq!(
        counts.map(|name| ran[name].clone()),
        [json!(1), json!(1), json!(1), zalo]
    );
    assert_eq!(count("compliance_audit").await, audited + 2);
    the_audit_rows_are_those_of_the_app().await;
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

const SHOP: &str = "cmt78nvif0000gpq48kvzmxjw";
const SHOP_OWNER: &str = "a7dcc001-3521-4732-a07b-fda02d50b3b6";
/// Eno runs this one too, and it has no new goods.
const USED_SHOP: &str = "cmtr9qva90000glq44fkjs18b";
const USED_SHOP_OWNER: &str = "26101f3e-bb4a-45bc-8bf1-d2f0720e41cc";

/// The same goods in a shop with new goods, in another one eno runs and in one of a stranger.
async fn seed_goods() {
    let mut sql = vec![
        r#"DELETE FROM "Listing" WHERE "categoryId" = 't2-c'"#.to_owned(),
        format!(r#"DELETE FROM "Seller" WHERE id IN ('{SHOP}', '{USED_SHOP}', 't2-other')"#),
        r#"DELETE FROM "Profile" WHERE email LIKE '%@t2.example.test'"#.to_owned(),
        r#"DELETE FROM "Category" WHERE id = 't2-c'"#.to_owned(),
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('t2-c', 't2-things', 'T', 'T', 'x', 'x')"#.to_owned(),
        format!(r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES ('{SHOP_OWNER}', 'shop@t2.example.test', 't2-shop', now()),
             ('{USED_SHOP_OWNER}', 'used@t2.example.test', 't2-used', now())"#),
        format!(r#"INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") VALUES ('{SHOP}', 'CellphoneS', '{SHOP_OWNER}', true),
             ('{USED_SHOP}', 'Used', '{USED_SHOP_OWNER}', true), ('t2-other', 'Other', NULL, true)"#),
    ];
    for (shop, mark) in [(SHOP, 'a'), (USED_SHOP, 'b'), ("t2-other", 'c')] {
        for (name, external, status, channel, aisle) in [
            ("stale", Some("new:1"), "active", None, "phones"),
            ("fresh", Some("new:2"), "active", None, "phones"),
            ("sold", Some("new:4"), "sold", None, "phones"),
            ("by-hand", Some("new:5"), "sold", Some("external"), "phones"),
            ("aisle", Some("new:6"), "sold", None, "visa-legal"),
            ("hidden", Some("new:7"), "hidden", None, "phones"),
            ("feed", Some("8"), "active", None, "phones"),
            ("feed-sold", Some("9"), "sold", None, "phones"),
            ("own", None, "active", None, "phones"),
        ] {
            let text = |v: Option<&str>| v.map_or("NULL".to_owned(), |v| format!("'{v}'"));
            sql.push(format!(
                r#"INSERT INTO "Listing" (id, title, description, price, currency, condition, location, city, images, "categoryId", "subcategorySlug", "sellerId", "externalId",
                     "affiliateUrl", "soldChannel", status, verified, "listingType", "updatedAt")
                   VALUES ('{mark}-0a1b-{name}', 'T', 'D', 1000000, '₫', 'new', 'Q1', 'HCMC', '[]', 't2-c', '{aisle}', '{shop}', {}, NULL, {}, '{status}', true, 'sell', '2026-01-01')"#,
                text(external), text(channel)
            ));
        }
    }
    sql.push(
        r#"INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt") SELECT id, 'https://go.example.test/staff',
             now() - CASE WHEN id LIKE '%fresh' THEN interval '1 day' ELSE interval '8 days' END FROM "Listing" WHERE "categoryId" = 't2-c' AND status = 'active'"#.to_owned(),
    );
    run(sql).await;
}

/// Every listing and link of the seed.
async fn goods() -> Vec<String> {
    let mut db = common::owner().await;
    let rows = r#"SELECT concat_ws(' ', l.id, l.status, l.price, l."affiliateUrl", p.url, p."updatedAt", l."updatedAt")
        FROM "Listing" l LEFT JOIN "PartnerPurchaseLink" p ON p."listingId" = l.id WHERE l."categoryId" = 't2-c' ORDER BY l.id COLLATE "C""#;
    let rows = sqlx::query_scalar(rows).fetch_all(&mut db).await;
    rows.expect("goods")
}

fn changed(before: &[String], after: &[String]) -> Vec<String> {
    let new = after.iter().filter(|row| !before.contains(row));
    new.map(|row| row.split(' ').take(3).collect::<Vec<_>>().join(" "))
        .collect()
}

#[tokio::test]
async fn the_night_of_the_new_goods_needs_exactly_its_rights() {
    let _turn = TURN.lock().await;
    let site = Site::start().await;
    let mut service = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("service");

    // Each function, asked for everything there is, changes the new goods of the one shop alone, and of those only what its step is about.
    let all = r#"(SELECT array_agg(id) FROM "Listing" WHERE "categoryId" = 't2-c')"#;
    let prices = |price: &str| {
        format!("new_goods_priced({all}, (SELECT array_agg('{price}'::float8) FROM unnest({all})))")
    };
    for (call, rows) in [
        (
            format!("new_goods_sold({all})"),
            vec!["a-0a1b-fresh sold 1000000", "a-0a1b-stale sold 1000000"],
        ),
        (
            format!("new_goods_back({all})"),
            vec!["a-0a1b-sold active 1000000"],
        ),
        (
            format!("new_goods_refused({all})"),
            vec![
                "a-0a1b-aisle hidden 1000000",
                "a-0a1b-by-hand hidden 1000000",
                "a-0a1b-sold hidden 1000000",
            ],
        ),
        (
            prices("1400000"),
            vec![
                "a-0a1b-aisle sold 1400000",
                "a-0a1b-by-hand sold 1400000",
                "a-0a1b-fresh active 1400000",
                "a-0a1b-sold sold 1400000",
                "a-0a1b-stale active 1400000",
            ],
        ),
        (prices("NaN"), vec![]),
        (prices("599999"), vec![]),
        (prices("1400001"), vec![]),
        (prices("Infinity"), vec![]),
        (
            format!("new_goods_confirmed('{SHOP}', {all})"),
            vec!["a-0a1b-fresh active 1000000", "a-0a1b-stale active 1000000"],
        ),
        (format!("new_goods_confirmed('{USED_SHOP}', {all})"), vec![]),
        (format!("new_goods_confirmed('t2-other', {all})"), vec![]),
    ] {
        seed_goods().await;
        let before = goods().await;
        let wrote: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT {call}")))
            .fetch_one(&mut service)
            .await
            .unwrap_or_else(|error| panic!("{error}: {call}"));
        assert_eq!(changed(&before, &goods().await), rows, "{call}");
        assert_eq!(usize::try_from(wrote).expect("rows"), rows.len(), "{call}");
    }
    for (shop, count) in [(SHOP, 2_i64), (USED_SHOP, 0), ("t2-other", 0)] {
        let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM new_goods_links($1)")
            .bind(shop)
            .fetch_one(&mut service)
            .await
            .expect("links");
        assert_eq!(seen, count, "{shop}");
    }
    // The ends of the band, for a stored price that is near enough.
    for (stored, asked, rows) in [
        ("500000", "400000", 5_i64),
        ("500000", "399999", 0),
        ("200000000", "250000000", 5),
        ("200000000", "250000001", 0),
    ] {
        seed_goods().await;
        run([format!(
            r#"UPDATE "Listing" SET price = {stored} WHERE "categoryId" = 't2-c'"#
        )])
        .await;
        let wrote: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT {}", prices(asked))))
            .fetch_one(&mut service)
            .await
            .expect("priced");
        assert_eq!(wrote, rows, "{stored} {asked}");
    }
    for (many, fits) in [(200, true), (201, false)] {
        let call = format!(
            "SELECT new_goods_priced(array_fill('x'::text, ARRAY[{many}]), array_fill(1e6::float8, ARRAY[{many}]))"
        );
        let priced = sqlx::query_scalar::<_, i64>(AssertSqlSafe(call))
            .fetch_one(&mut service)
            .await;
        assert_eq!(priced.is_ok(), fits, "{many}: {priced:?}");
    }
    // Once the pair is broken eno runs the shop no longer.
    run([format!(
        r#"UPDATE "Seller" SET "officialPartner" = false WHERE id = '{SHOP}'"#
    )])
    .await;
    let sold: i64 = sqlx::query_scalar(AssertSqlSafe(format!("SELECT new_goods_sold({all})")))
        .fetch_one(&mut service)
        .await
        .expect("sold");
    assert_eq!(sold, 0);

    let mut db = common::owner().await;
    for (what, right) in [
        (r#"'"PartnerPurchaseLink"'"#, "INSERT, UPDATE"),
        // The sitemap asks when a link last changed, and nobody where it leads.
        (r#"'"PartnerPurchaseLink"', 'url'"#, "SELECT"),
        (r#"'"Listing"'"#, "INSERT, UPDATE"),
    ] {
        let asked = if what.contains(',') {
            "has_column_privilege"
        } else {
            "has_any_column_privilege"
        };
        let sql = format!("SELECT {asked}('eno_rust', {what}, '{right}')");
        let may: bool = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut db)
            .await
            .expect("may");
        assert!(!may, "{what}");
    }
    for inner in [
        "new_goods_shops()",
        "new_goods_unconfirmed(timestamp)",
        "new_goods_expired(timestamp)",
    ] {
        let sql = format!("SELECT has_function_privilege('eno_rust', '{inner}', 'EXECUTE')");
        let may: bool = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut db)
            .await
            .expect("inner");
        assert!(!may, "{inner}");
    }

    // No page can be read here, so what is left of the night is the row nobody confirmed for a week. A rehearsal leaves nothing and foresees it.
    seed_goods().await;
    let before = goods().await;
    let would = site.rehearse("new-apple").await;
    assert_eq!(goods().await, before);
    assert_eq!(
        (&would["sold"], &would["night"]["ok"]),
        (&json!(1), &json!(false)),
        "{would}"
    );
    let (status, ran) = site.get("new-apple", "word").await;
    assert_eq!((status, &ran["results"]), (502, &would["night"]["results"]));
    assert_eq!(
        changed(&before, &goods().await),
        ["a-0a1b-stale sold 1000000"]
    );
    let left = site.rehearse("new-apple").await;
    assert_ne!(would["before"], would["after"]);
    assert_eq!(would["after"], left["before"]);
    assert_eq!(left["before"], left["after"]);
    let right = "EXECUTE ON FUNCTION public.new_goods_links(text)";
    site.needs("new-apple", right).await;
    let right = "EXECUTE ON FUNCTION public.new_goods_digest()";
    run([format!("REVOKE {right} FROM eno_rust")]).await;
    let refused = site.get("new-apple/rehearsal", "word").await.0;
    run([format!("GRANT {right} TO eno_rust")]).await;
    assert_eq!(refused, 500);
}

fn shelf_owner() -> &'static str {
    "00000000-0000-4000-8000-000000079001"
}

/// Two shops that sell eSIMs, one of rental cars, one with an owner under the name of a shop, and one the shelf does not know. `n` listings each, the
/// first the oldest.
async fn seed_shelves(shops: &[(&str, &str, bool, &str, usize)]) {
    let mut sql = vec![
        r#"DELETE FROM "Listing" WHERE "categoryId" = 't3-c'"#.to_owned(),
        r#"DELETE FROM "Seller" WHERE id LIKE 't3-%'"#.to_owned(),
        r#"DELETE FROM "Profile" WHERE email = 'shop@t3.example.test'"#.to_owned(),
        r#"DELETE FROM "Category" WHERE id = 't3-c'"#.to_owned(),
        r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('t3-c', 't3-things', 'T', 'T', 'x', 'x')"#.to_owned(),
        format!(r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES ('{}', 'shop@t3.example.test', 't3', now())"#, shelf_owner()),
    ];
    for (shop, name, owned, shelf, n) in shops {
        let owner = if *owned {
            format!("'{}'", shelf_owner())
        } else {
            "NULL".to_owned()
        };
        sql.push(format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES ('t3-{shop}', '{name}', {owner})"#
        ));
        sql.push(format!(
            r#"INSERT INTO "Listing" (id, title, description, price, currency, condition, location, city, images, "categoryId", "subcategorySlug", "sellerId",
                 status, verified, "listingType", "createdAt", "updatedAt")
               SELECT 't3-{shop}-' || n, 'T', 'D', 5, '₫', 'new', 'Q1', 'HCMC', '[]', 't3-c', '{shelf}', 't3-{shop}', 'active', true, 'sell',
                 '2026-01-01'::timestamp + n * interval '1 day', '2026-02-01' FROM generate_series(1, {n}) n"#
        ));
    }
    run(sql).await;
}

/// The listings of the seed that are on sale, and when any of the others was changed.
async fn shelves() -> (Vec<String>, Vec<String>) {
    let mut db = common::owner().await;
    let mut ids = async |status: &str| -> Vec<String> {
        let sql = format!(
            r#"SELECT substr(id, 4) FROM "Listing" WHERE "categoryId" = 't3-c' AND status = '{status}' ORDER BY id COLLATE "C""#
        );
        let rows = sqlx::query_scalar(AssertSqlSafe(sql)).fetch_all(&mut db);
        rows.await.expect("shelves")
    };
    (ids("active").await, ids("hidden").await)
}

const SHELVES_SQL: &str = include_str!("../../../scripts/rust-login-timers-3.sql");

/// Puts the function in the database as `sql` has it. Who may call it stays as it was.
async fn put_function(sql: &str) {
    let mut db = common::owner().await;
    let done = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(&mut db)
        .await;
    done.expect("function");
}

async fn service() -> PgConnection {
    let db = PgConnection::connect(&common::url("eno_rust")).await;
    db.expect("service")
}

/// Asks for one listing of the seed, as it was read.
async fn hide_in(db: &mut PgConnection, listing: &str) -> Result<i64, String> {
    let sql = format!(
        "SELECT shelf_extra_hidden('t3-{listing}', '2026-02-01 00:00:00', (now() AT TIME ZONE 'utc')::timestamp)"
    );
    let hidden = sqlx::query_scalar(AssertSqlSafe(sql)).fetch_one(db).await;
    hidden.map_err(|error| error.to_string())
}

/// A listing that was sold, with the time of its change as it was, on a shelf that is over its size: the answer, and its status.
async fn hide_a_sold_one() -> (i64, String) {
    seed_shelves(&[("a", "iTel", false, "esim", 4)]).await;
    run([r#"UPDATE "Listing" SET status = 'sold' WHERE id = 't3-a-1'"#.to_owned()]).await;
    let hidden = hide_in(&mut service().await, "a-1").await.expect("hide");
    let mut db = common::owner().await;
    let status = sqlx::query_scalar(r#"SELECT status FROM "Listing" WHERE id = 't3-a-1'"#);
    (hidden, status.fetch_one(&mut db).await.expect("status"))
}

/// One too many, and two calls for two listings, the second before the first has committed: the second's answer, and how many stay on sale.
async fn hide_two_at_once() -> (Option<i64>, usize) {
    seed_shelves(&[("a", "iTel", false, "esim", 3)]).await;
    let mut first = service().await;
    first.execute("BEGIN").await.expect("begin");
    assert_eq!(hide_in(&mut first, "a-3").await, Ok(1));
    let second = tokio::spawn(async { hide_in(&mut service().await, "a-2").await });
    let waiting = "pg_locks WHERE locktype = 'advisory' AND NOT granted AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
    let mut turns = 0;
    while !second.is_finished() && count(waiting).await == 0 {
        turns += 1;
        assert!(
            turns < 500,
            "the second call neither ends nor waits for the lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    first.execute("COMMIT").await.expect("commit");
    let second = second.await.expect("second");
    if let Err(error) = &second {
        assert!(error.contains("not one too many"), "{error}");
    }
    (second.ok(), shelves().await.0.len())
}

#[tokio::test]
async fn the_week_of_the_shelves_hides_only_what_is_too_much() {
    let _turn = TURN.lock().await;
    let site = Site::start().await;
    let job = "secondhand-showcase";
    let shops = [
        ("a", "iTel", false, "esim", 4),
        ("b", "Viettel", false, "esim", 2),
        ("c", "Mioto", false, "car-rental", 4),
        ("d", "Wintel", true, "esim", 4),
        ("e", "Somebody", false, "esim", 4),
        ("f", "MobiFone", false, "phones-tablets", 4),
    ];
    seed_shelves(&shops).await;
    let before = shelves().await;
    let would = site.rehearse(job).await;
    assert_eq!(shelves().await, before, "a rehearsal hid something");
    assert!(site.asked().is_empty(), "a rehearsal refreshed a page");
    // The newest go, and nothing of an owned shop, of one the shelf does not name, or of another shelf.
    let gone = ["a-3", "a-4", "c-4"];
    assert_eq!(would["totals"]["capTrim"], 3, "{would}");
    let left = site.get(job, "word").await;
    assert_eq!(left.0, 200, "{left:?}");
    let ran = left.1;
    assert_eq!(shelves().await.1, gone);
    assert_eq!(
        (&ran["caps"], &ran["totals"]),
        (&would["caps"], &would["totals"])
    );
    let asked = site.asked().concat();
    for page in ["/listings/t3-a-3", "/listings/t3-c-4"] {
        assert!(asked.contains(page), "{page}: {asked}");
    }
    // The stamp of the journal is on the row: by it the undo finds it.
    let mut db = common::owner().await;
    let stamp: String =
        sqlx::query_scalar(r#"SELECT "updatedAt"::text FROM "Listing" WHERE id = 't3-a-3'"#)
            .fetch_one(&mut db)
            .await
            .expect("stamp");
    let journal = &ran["journal"][0];
    assert!(
        journal["stamp"]
            .as_str()
            .expect("stamp")
            .starts_with(&stamp),
        "{journal} {stamp}"
    );
    assert_eq!(journal["fromUpdatedAt"], "2026-02-01 00:00:00");
    assert_eq!(site.rehearse(job).await["totals"]["capTrim"], 0);

    // The login itself: one listing at a time, as it was read, and never below the size of the shelf.
    let mut service = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("service");
    let mut hide = async |listing: &str, seen: &str, stamp: &str| -> Option<i64> {
        let sql = format!(
            "SELECT shelf_extra_hidden('t3-{listing}', '{seen}', (now() AT TIME ZONE 'utc' + interval '{stamp}')::timestamp)"
        );
        match sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut service)
            .await
        {
            Ok(hidden) => Some(hidden),
            Err(error) => {
                assert!(error.to_string().contains("not one too many"), "{error}");
                None
            }
        }
    };
    let read = "2026-02-01 00:00:00";
    seed_shelves(&shops).await;
    for (listing, seen, stamp, hidden) in [
        // Changed since it was read, or gone: nothing to do.
        ("a-1", "2026-02-02 00:00:00", "0", Some(0)),
        ("none", read, "0", Some(0)),
        ("a-1", read, "1 hour", None),
        ("b-1", read, "0", None),
        ("d-4", read, "0", None),
        ("e-4", read, "0", None),
        ("f-4", read, "0", None),
        ("a-1", read, "0", Some(1)),
        ("a-1", read, "0", Some(0)),
        ("a-2", read, "0", Some(1)),
        ("a-3", read, "0", None),
        ("c-1", read, "0", Some(1)),
        ("c-2", read, "0", None),
    ] {
        assert_eq!(hide(listing, seen, stamp).await, hidden, "{listing} {seen}");
    }
    // Six shops with two each are twelve: two too many in all, though no shop has too many.
    let six = ["iTel", "Local", "MobiFone", "SIM FPT", "Viettel", "Wintel"];
    let marks = ["g", "h", "i", "j", "k", "l"];
    let full: Vec<_> = marks
        .into_iter()
        .zip(six)
        .map(|(mark, name)| (mark, name, false, "esim", 2))
        .collect();
    seed_shelves(&full).await;
    for (listing, hidden) in [("g-1", Some(1)), ("h-1", Some(1)), ("i-1", None)] {
        assert_eq!(hide(listing, read, "0").await, hidden, "{listing}");
    }
    seed_shelves(&full).await;
    let would = site.rehearse(job).await;
    let ran = site.run(job).await;
    assert_eq!(ran["caps"], would["caps"]);
    let (left, gone) = shelves().await;
    assert_eq!(
        (left.len(), gone),
        (10, ["k-2", "l-2"].map(String::from).to_vec())
    );

    // Two things of the function that no case above would miss: each is taken out, and what it is there for then goes wrong.
    assert_eq!(hide_a_sold_one().await, (0, "sold".to_owned()));
    assert_eq!(hide_two_at_once().await, (None, 2));
    let without = async |part: &str| {
        assert_eq!(SHELVES_SQL.matches(part).count(), 1, "{part}");
        put_function(&SHELVES_SQL.replace(part, "")).await;
    };
    // The first of the two is the one of the UPDATE.
    put_function(&SHELVES_SQL.replacen(" AND l.status = 'active'", "", 1)).await;
    assert_eq!(hide_a_sold_one().await, (1, "hidden".to_owned()));
    without("  PERFORM pg_advisory_xact_lock(hashtext('shelf_extra_hidden'));\n").await;
    assert_eq!(hide_two_at_once().await, (Some(1), 1));
    put_function(SHELVES_SQL).await;

    // Another level would count the shelf as it was before the wait.
    seed_shelves(&shops).await;
    for (level, may) in [
        ("read committed", true),
        ("repeatable read", false),
        ("serializable", false),
    ] {
        let begin = format!("BEGIN ISOLATION LEVEL {level}");
        service.execute(AssertSqlSafe(begin)).await.expect("begin");
        let hidden = hide_in(&mut service, "a-1").await;
        service.execute("ROLLBACK").await.expect("rollback");
        match hidden {
            Ok(rows) => assert!(may && rows == 1, "{level}"),
            Err(error) => assert!(
                !may && error.contains("only at read committed"),
                "{level}: {error}"
            ),
        }
    }

    // Without the right the run fails and hides nothing, and so does the rehearsal: a comparison cannot fit then.
    seed_shelves(&shops).await;
    let right = "EXECUTE ON FUNCTION public.shelf_extra_hidden(text, text, timestamp)";
    site.needs(job, right).await;
    assert_eq!(shelves().await, before);
    seed_shelves(&[]).await;
    site.asked();
}
