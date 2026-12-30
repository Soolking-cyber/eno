//! `oracle/seller.ts` recorded the TypeScript on the same rows: `[seed, body, seller, answer, changed columns, codes the register was asked
//! about, trust points given]`. `CORE6_DB="$(fleetdb shared-lib_core-6)"`; the tables are emptied.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::Map;
use tokio::sync::MutexGuard;

use super::*;

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The throwaway database, for the tests of this unit one after the other.
pub(crate) struct Run {
    url: String,
    pub(crate) admin: PgConnection,
    _turn: MutexGuard<'static, ()>,
}

impl Run {
    pub(crate) async fn start() -> Self {
        let turn = ONE_AT_A_TIME.lock().await;
        let url = std::env::var("CORE6_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
            "not the throwaway database"
        );
        let mut run = Self {
            admin: PgConnection::connect(&url).await.unwrap(),
            url,
            _turn: turn,
        };
        // The functions know the storage of the site by its address; the recordings have another.
        run.sql("DO $$ BEGIN EXECUTE regexp_replace(pg_get_functiondef('public.is_our_picture(text)'::regprocedure), '''https?://[^/]+/', '''https://files.example/', 'g'); END $$").await;
        run
    }

    pub(crate) async fn sql(&mut self, sql: &str) {
        let sql = sql.to_owned();
        let done = sqlx::query(AssertSqlSafe(sql)).execute(&mut self.admin);
        done.await.unwrap();
    }

    pub(crate) async fn all(&mut self, statements: &Value) {
        for sql in statements.as_array().unwrap() {
            self.sql(sql.as_str().unwrap()).await;
        }
    }

    /// With the settings of the recordings and `more`.
    pub(crate) fn cx(&self, more: &[(&str, &str)]) -> Cx {
        let settings = [
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
            ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
            ("NEXT_PUBLIC_SUPABASE_URL", "https://files.example"),
        ];
        let settings = settings.iter().chain(more);
        let config = DbConfig::new(&self.url).unwrap().role_check(RoleCheck::Off);
        Cx {
            db: Db::open(&config).unwrap(),
            fetch: eno_fetch::Fetch::public().unwrap(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(
                settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            )),
        }
    }
}

pub(crate) fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

const FACE: &str = "https://files.example/storage/v1/object/public/listings/a.webp";

/// `SEEDS` of the recording.
fn seed(name: &str) -> String {
    let id = [
        ("legalName", "Nguyễn Thị Mẫu"),
        ("legalAddress", "1 Phố Mẫu"),
        ("idNumber", "012345678901"),
        ("taxCode", "0123456781"),
    ];
    let full = [
        ("bio", "b"),
        ("location", "l"),
        ("avatarUrl", FACE),
        ("phone", "+84900000001"),
    ];
    let approved = seller_identity_hash(&SellerIdentity {
        name: "Lan Shop".to_owned(),
        legal_name: Some(id[0].1.to_owned()),
        legal_address: Some(id[1].1.to_owned()),
        id_number: Some(id[2].1.to_owned()),
        tax_code: Some(id[3].1.to_owned()),
    });
    let badge = [
        ("verifiedIdentityHash", approved.as_str()),
        ("verifiedAt", "2026-01-01"),
        ("verifiedUntil", "2027-01-01"),
        ("verifiedBy", "staff"),
    ];
    let mut columns = vec![
        ("id", "s1"),
        ("ownerId", "00000000-0000-4000-8000-000000000001"),
        ("name", "Lan Shop"),
    ];
    if ["full", "badgefull"].contains(&name) {
        columns.extend(full);
    }
    if ["id", "badge", "badgefull", "fresh", "stale"].contains(&name) {
        columns.extend(id);
    }
    if ["badge", "badgefull"].contains(&name) {
        columns.extend(badge);
    }
    let names: Vec<String> = columns.iter().map(|(c, _)| format!("\"{c}\"")).collect();
    let values: Vec<String> = columns.iter().map(|(_, v)| format!("'{v}'")).collect();
    let (mut names, mut values) = (names.join(", "), values.join(", "));
    if ["badgefull", "fresh", "stale", "unnamedtax"].contains(&name) {
        let days = if name == "stale" { 181 } else { 179 };
        names += r#", "taxCheckedAt", "taxRegisteredName", "taxActive""#;
        values += &format!(", now() - interval '{days} days', 'OLD NAME', true");
    }
    format!(r#"INSERT INTO "Seller" ({names}) VALUES ({values})"#)
}

/// The register of the recording: it answers by the last digit.
fn register(code: &str) -> Option<TaxLookup> {
    let found = |name: Option<&str>, active| {
        Some(TaxLookup::Found {
            registered_name: name.map(str::to_owned),
            active,
        })
    };
    match code.chars().next_back() {
        Some('1') => found(Some("CÔNG TY A"), true),
        Some('2') => found(None, false),
        Some('3') => Some(TaxLookup::NotFound),
        _ => None,
    }
}

async fn row(run: &mut Run) -> Value {
    sqlx::query_scalar(r#"SELECT to_jsonb(s) FROM "Seller" s WHERE id = 's1'"#)
        .fetch_one(&mut run.admin)
        .await
        .unwrap()
}

/// The columns that differ; a moment of the last minutes is `NOW`.
async fn changed(run: &mut Run, was: &Value) -> Value {
    let now = row(run).await;
    let clock: String = sqlx::query_scalar(
        "SELECT to_jsonb(now() AT TIME ZONE 'utc' - interval '10 minutes') #>> '{}'",
    )
    .fetch_one(&mut run.admin)
    .await
    .unwrap();
    let mut diff = Map::new();
    for (column, value) in now.as_object().unwrap() {
        // The points that come after the edit move these two; the recording only counted the points.
        if *value == was[column] || ["trustScore", "trustTier"].contains(&column.as_str()) {
            continue;
        }
        let fresh = column.ends_with("At") && value.as_str().is_some_and(|v| *v > *clock);
        let value = if fresh { json!("NOW") } else { value.clone() };
        diff.insert(column.clone(), value);
    }
    Value::Object(diff)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_edits_as_in_typescript() {
    let mut run = Run::start().await;
    let mut cases = lines(include_str!(
        "../tests/fixtures/shared-lib_core-6-seller.jsonl"
    ));
    run.all(&cases.next().unwrap()[1]).await;
    let (mut count, mut points) = (0, 0);
    for case in cases {
        run.sql(r#"DELETE FROM "TrustEvent""#).await;
        run.sql(r#"DELETE FROM "Seller" WHERE id = 's1'"#).await;
        run.sql(&seed(case[0].as_str().unwrap())).await;
        let was = row(&mut run).await;
        let cx = run.cx(&[]);
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let note = Arc::clone(&asked);
        let lookup = |code: String| async move {
            note.lock().unwrap().push(code.clone());
            register(&code)
        };
        let me = "00000000-0000-4000-8000-000000000001";
        let got = update_with(&cx, case[2].as_str().unwrap(), me, &case[1], lookup).await;
        let got = got.unwrap_or_else(|_| "throws".into());
        // Waits for the points, which come after the answer.
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        assert_eq!(got.to_string(), case[3].to_string(), "{case}");
        let diff = changed(&mut run, &was).await;
        assert_eq!(diff, case[4], "{case}");
        assert_eq!(json!(*asked.lock().unwrap()), case[5], "{case}");
        let given: i64 = sqlx::query_scalar(
            r#"SELECT count(*) FROM "TrustEvent" WHERE reason = 'profile_complete'"#,
        )
        .fetch_one(&mut run.admin)
        .await
        .unwrap();
        assert_eq!(given, case[6].as_i64().unwrap(), "{case}");
        count += 1;
        points += given;
    }
    assert!(count > 300 && points > 30, "{count} {points}");

    // A NUL is the body's fault.
    let cx = run.cx(&[]);
    for key in ["bio", "location", "legalName"] {
        let me = "00000000-0000-4000-8000-000000000001";
        let got = update_seller_core(&cx, "s1", me, &json!({ key: "a\0b" })).await;
        assert_eq!(
            got.unwrap(),
            json!({ "ok": false, "code": 400, "error": "Invalid body" })
        );
    }
}

/// The same recording for the shop of the person's own: the answer and the columns of TypeScript, or the save is Next's and nothing has changed.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_own_save_is_as_in_typescript_or_left_to_next() {
    const ME: &str = "00000000-0000-4000-8000-000000000001";
    let mut run = Run::start().await;
    let mut cases = lines(include_str!(
        "../tests/fixtures/shared-lib_core-6-seller.jsonl"
    ));
    run.all(&cases.next().unwrap()[1]).await;
    run.sql(&format!(
        "INSERT INTO auth.users (id) VALUES ('{ME}') ON CONFLICT DO NOTHING"
    ))
    .await;
    run.sql(&format!(
        "INSERT INTO auth.sessions (id, user_id) VALUES ('{ME}', '{ME}') ON CONFLICT DO NOTHING"
    ))
    .await;
    let cx = run.cx(&[]);
    let id = Uuid::parse_str(ME).unwrap();
    let me = Own {
        id,
        session: Some(id),
    };
    let (mut same, mut of_next, mut badges, mut points) = (0, 0, 0, 0);
    for case in cases {
        let (shop, body) = (case[0].as_str().unwrap(), &case[1]);
        // Another shop than the own one, and a body that the route refuses.
        if case[2] != "s1" || body.is_null() {
            continue;
        }
        run.sql(r#"DELETE FROM "TrustEvent""#).await;
        run.sql(r#"DELETE FROM "Seller" WHERE id = 's1'"#).await;
        run.sql(&seed(shop)).await;
        let was = row(&mut run).await;
        let got = save_own_shop(&cx, me, body).await.unwrap();
        let diff = changed(&mut run, &was).await;
        if got == OwnShop::ToNext {
            assert_eq!(diff, json!({}), "{case}");
            let badge = shop.starts_with("badge") && body.get("name").is_some();
            if badge {
                badges += 1;
            } else if case[6] == 1 {
                points += 1;
            } else {
                assert!(OF_NEXT.iter().any(|key| body.get(key).is_some()), "{case}");
            }
            of_next += 1;
        } else {
            assert_eq!(got, OwnShop::Said(case[3].clone()), "{case}");
            assert_eq!(diff, case[4], "{case}");
            assert_eq!((&case[5], &case[6]), (&json!([]), &json!(0)), "{case}");
            same += 1;
        }
    }
    println!(
        "{same} as TypeScript, {of_next} left to Next: {badges} badges, {points} trust events"
    );
    assert!(same > 50 && badges > 0 && points > 0);

    // Once the event is there, a full shop is saved here.
    run.sql(r#"DELETE FROM "Seller" WHERE id = 's1'"#).await;
    run.sql(&seed("full")).await;
    let bio = json!({ "bio": "new" });
    assert_eq!(save_own_shop(&cx, me, &bio).await.unwrap(), OwnShop::ToNext);
    run.sql(&format!(r#"INSERT INTO "TrustEvent" (id, "subjectProfileId", type, delta, reason) VALUES ('t', '{ME}', 'engagement', 0, 'profile_complete')"#)).await;
    let ok = OwnShop::Said(json!({ "ok": true }));
    assert_eq!(save_own_shop(&cx, me, &bio).await.unwrap(), ok);
    assert_eq!(row(&mut run).await["bio"], "new");
    // An ended session, and nobody's shop.
    let over = Own {
        session: Some(Uuid::nil()),
        ..me
    };
    assert_eq!(
        save_own_shop(&cx, over, &bio).await.unwrap(),
        OwnShop::Ended
    );
    run.sql(r#"DELETE FROM "Seller" WHERE id = 's1'"#).await;
    assert_eq!(save_own_shop(&cx, me, &bio).await.unwrap(), OwnShop::None);
}

#[test]
fn a_code_is_sent_by_its_own_name() {
    use SellerUpdateErrorCode as Code;
    for code in [
        Code::NameTooShort,
        Code::BadAvatar,
        Code::BadBanner,
        Code::BadPhone,
        Code::PhoneTaken,
        Code::BadIdNumber,
        Code::BadTaxCode,
        Code::NoPhoneInProfile,
        Code::NoContactInName,
    ] {
        assert_eq!(json!(code), code.as_str());
    }
    assert!(is_tax_code("0123456789-001") && !is_tax_code("0123456789-001-") && !is_tax_code("-"));
}
