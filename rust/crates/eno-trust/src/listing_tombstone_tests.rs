//! What `oracle/db.ts` recorded of both files of this unit, replayed: the same rows, the same call, then the answer, the calls that follow it
//! and everything that changed in the database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::licence_check::{LicenceError, SweepOptions, licence_blocked_ids, sweep_licence_holds};

const HOST: &str = "http://127.0.0.1:9";
const FIXTURES: [&str; 3] = [
    include_str!("../tests/fixtures/shared-lib_core-3-0.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-3-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-3-2.jsonl"),
];

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| serde_json::from_str(line).unwrap())
}

/// The three writers do what TypeScript's do, without the hash chain: a tombstone's and the refresh have no body yet (shared:lib/core#6,
/// shared:lib#28), and the audit's lets the stop signal come at the right moment.
pub(crate) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    pub(crate) static REFRESHED: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    /// The stop signal comes while the next audit row is written.
    pub(crate) static STOPS: Mutex<Option<Db>> = Mutex::new(None);

    pub(crate) fn refresh_listing_surfaces(
        _: &Cx,
        ids: Vec<String>,
        op: &'static str,
        home: bool,
        teachers: bool,
    ) {
        let call = json!([ids, op, home, teachers]);
        REFRESHED.lock().unwrap().push(call);
    }

    pub(crate) async fn append_audit(tx: &mut Tx<'_>, row: AuditInput<'_>) -> Result<(), DbError> {
        assert_eq!(row.subject_type, SubjectType::Listing);
        assert_eq!(row.legal_basis, Some(LegalBasisKey::EcommerceLaw));
        sqlx::query(
            r#"INSERT INTO compliance_audit ("occurredAt", "actorType", "actorId", "actorIp", action, "subjectType", "subjectId", detail,
                   "legalBasis", "rowHash")
               VALUES (now(), $1, $2, $3, $4, 'listing', $5, $6, 'ecommerceLaw', '')"#,
        )
        .bind(match row.actor_type {
            ActorType::User => "user",
            ActorType::Admin => "admin",
            ActorType::Authority => "authority",
            ActorType::System => "system",
        })
        .bind(row.actor_id)
        .bind(row.actor_ip)
        .bind(row.action)
        .bind(row.subject_id)
        .bind(row.detail)
        .execute(&mut **tx)
        .await?;
        if let Some(db) = STOPS.lock().unwrap().take() {
            db.stop_jobs();
        }
        Ok(())
    }

    pub(crate) async fn write_tombstones(
        _: &Cx,
        tx: &mut Tx<'_>,
        refs: &[TombstoneRef],
        reason: &TombstoneReason,
        now: DbTime,
        opts: &Value,
    ) -> Result<f64, Error> {
        assert_eq!(opts, &json!({}));
        let due = DbTime::from_millis(now.millis() + 3_600_000).unwrap();
        for r in refs {
            sqlx::query(
                r#"INSERT INTO "StorageTombstone" (id, bucket, path, reason, "notBefore") VALUES ($1, $2, $3, $4, $5)
                   ON CONFLICT (bucket, path) DO UPDATE SET reason = excluded.reason, "notBefore" = excluded."notBefore", "lastError" = NULL,
                       attempts = 0"#,
            )
            .bind(eno_db::cuid())
            .bind(&r.bucket)
            .bind(&r.path)
            .bind(serde_json::to_value(reason).unwrap().as_str())
            .bind(due)
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
        }
        Ok(0.0)
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().filter_map(text).collect()
}

fn check_media(line: &Value) {
    let (images, video) = (line["args"][0].as_str(), line["args"][1].as_str());
    let got = json::stringify(&media_urls_of(images, video, &format!("{HOST}//"))).unwrap();
    assert_eq!(got, line["answer"].as_str().unwrap(), "{line}");
}

#[test]
fn our_own_files_as_in_typescript() {
    let media = FIXTURES.iter().flat_map(|part| lines(part));
    let cases: Vec<Value> = media.filter(|line| line["op"] == "media").collect();
    cases.iter().for_each(check_media);
    assert_eq!(cases.len(), 60);
}

fn removal(a: &Value) -> TombstoneOptions {
    let actor = &a["actor"];
    let email = text(&actor["email"]).unwrap_or_default();
    TombstoneOptions {
        actor: match actor["kind"].as_str().unwrap() {
            "seller" => RemovalActor::Seller {
                profile_id: text(&actor["profileId"]),
                seller_id: text(&actor["sellerId"]).unwrap(),
            },
            "moderator" => RemovalActor::Moderator { email },
            _ => RemovalActor::Admin { email },
        },
        reason: [
            RemovalReason::SellerDeleted,
            RemovalReason::ModerationRejected,
            RemovalReason::AdminRemoved,
        ]
        .into_iter()
        .find(|reason| a["reason"] == reason.as_str())
        .unwrap(),
        note: text(&a["note"]),
        release_external_id: a["release"] == true,
        guard: (a["guard"] == true).then_some(RemovalGuard::NoOpenReport),
        scrub: (a["scrub"] == true).then_some(TombstoneReason::TeacherProfileDeleted),
    }
}

fn removed_json(row: &RemovedRow) -> Value {
    let mut out = json!({ "id": row.id, "sellerId": row.seller_id, "brandSlug": row.brand_slug, "priorStatus": row.prior_status,
        "video": row.video });
    if let Some(media) = &row.scrubbed_media {
        out["scrubbedMedia"] = json!(media);
    }
    out
}

async fn answer(cx: &Cx, scope: &EditionScope, op: &str, a: &Value) -> String {
    let failed = |error: &str| json!({ "error": error });
    let refused = |error: LicenceError| match error {
        LicenceError::DeskUnresolved => failed(&error.to_string()),
        _ => failed("database"),
    };
    let answer = match op {
        "blocked" => {
            let desk = a["desk"].is_array().then(|| texts(&a["desk"]));
            licence_blocked_ids(&cx.db, scope, &texts(&a["ids"]), desk.as_deref())
                .await
                .map(|ids| {
                    let mut ids: Vec<String> = ids.into_iter().collect();
                    ids.sort();
                    json::stringify(&ids).unwrap()
                })
                .map_err(refused)
        }
        "sweep" => {
            let options = SweepOptions {
                dry_run: a["dry"] == true,
                max_pull: usize::try_from(a["max"].as_u64().unwrap()).unwrap(),
            };
            let swept = sweep_licence_holds(cx, scope, options).await;
            swept
                .map(|result| json::stringify(&result).unwrap())
                .map_err(refused)
        }
        _ => {
            let (own, ids, options) = (cx.clone(), texts(&a["ids"]), removal(a));
            let removed: Result<Vec<RemovedRow>, Error> = cx
                .db
                .transaction(move |tx| {
                    Box::pin(async move { tombstone_listings_tx(&own, tx, &ids, &options).await })
                })
                .await;
            removed
                .map(|rows| {
                    json::stringify(&rows.iter().map(removed_json).collect::<Vec<_>>()).unwrap()
                })
                .map_err(|_| failed("database"))
        }
    };
    answer.unwrap_or_else(|error| error.to_string())
}

async fn run(admin: &mut PgConnection, sql: String) {
    let done = sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await;
    done.unwrap();
}

/// The tests share one database and the stand-ins' lists.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `SHARED_LIB_CORE_3_DB`: the owner of the throwaway database, who seeds and looks. `SHARED_LIB_CORE_3_APP`: the login of the service with the
/// rights of `oracle/grants.patch` and no more (`oracle/role.sh`), for the calls; without it the owner makes them.
async fn open() -> (PgConnection, Cx, EditionScope) {
    let url = std::env::var("SHARED_LIB_CORE_3_DB").unwrap();
    let app = std::env::var("SHARED_LIB_CORE_3_APP");
    let check = app
        .as_ref()
        .map_or(RoleCheck::Off, |_| RoleCheck::LeastPrivilege);
    let app = app.unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
    }
    let db = Db::open(&DbConfig::new(&app).unwrap().role_check(check)).unwrap();
    let settings = [("NEXT_PUBLIC_SUPABASE_URL".to_owned(), HOST.to_owned())];
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let edition = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    });
    let scope = EditionScope::new(db, &edition.unwrap());
    (PgConnection::connect(&url).await.unwrap(), cx, scope)
}

/// What stands before a scenario. Its triggers are the act of somebody else, so not with the rights of the login that is tested.
fn seed_of(seed: &str, rows: &Value, more: &str) -> String {
    let rows = rows.to_string().replace('\'', "''");
    let more = more.replace(
        "language plpgsql as",
        "language plpgsql security definer set search_path = public as",
    );
    seed.replace("$ROWS", &rows).replace("$MORE", &more)
}

/// The service is told to stop while the first of two rows is taken down: that one is finished and leaves the pages, the other waits for the
/// next run.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_sweep_ends_between_two_rows_when_the_service_stops() {
    let _one = DATABASE.lock().await;
    let (mut admin, cx, scope) = open().await;
    let sql = lines(FIXTURES[0]).next().unwrap();
    run(&mut admin, text(&sql["base"]).unwrap()).await;
    let row = |id| json!({ "id": id, "sellerId": "s1", "subcategorySlug": "visa-legal" });
    let rows = json!([row("L1"), row("L2")]);
    run(
        &mut admin,
        seed_of(sql["seed"].as_str().unwrap(), &rows, ""),
    )
    .await;
    stand_in::REFRESHED.lock().unwrap().clear();
    *stand_in::STOPS.lock().unwrap() = Some(cx.db.clone());

    let swept = sweep_licence_holds(&cx, &scope, SweepOptions::default()).await;
    let swept = swept.unwrap();
    assert_eq!((swept.checked, swept.pulled), (2, 1));
    assert_eq!(swept.pulled_ids, ["L1"]);
    let live: Vec<String> = sqlx::query_scalar(r#"SELECT id FROM "Listing" WHERE verified"#)
        .fetch_all(&mut admin)
        .await
        .unwrap();
    assert_eq!(live, ["L2"]);
    let refreshed = json!(*stand_in::REFRESHED.lock().unwrap());
    assert_eq!(refreshed, json!([[["L1"], "licence.sweep", true, false]]));
}

/// Every scenario of the fixtures, and of `oracle/full/all.jsonl` unpacked, if `SHARED_LIB_CORE_3_FULL` names it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_in_typescript() {
    let _one = DATABASE.lock().await;
    let (mut admin, cx, scope) = open().await;

    let full =
        std::env::var("SHARED_LIB_CORE_3_FULL").map(|path| std::fs::read_to_string(path).unwrap());
    let full = full.unwrap_or_default();
    let all: Vec<Value> = FIXTURES
        .iter()
        .flat_map(|part| lines(part))
        .chain(lines(&full))
        .collect();
    let sql = &all[0];
    run(&mut admin, text(&sql["base"]).unwrap()).await;
    let (seed, dump) = (text(&sql["seed"]).unwrap(), text(&sql["dump"]).unwrap());

    let (mut ran, mut wrong) = (0, Vec::new());
    for line in &all {
        if line["op"] == "media" {
            check_media(line);
        }
        if line["rows"].is_null() {
            continue;
        }
        let more = line["more"].as_str().unwrap();
        run(&mut admin, seed_of(&seed, &line["rows"], more)).await;
        let desk = if line["noDesk"] == true {
            "gone"
        } else {
            "desk"
        };
        run(
            &mut admin,
            format!(r#"UPDATE "Profile" SET email = '{desk}@example.test'"#),
        )
        .await;
        stand_in::REFRESHED.lock().unwrap().clear();
        let got = answer(&cx, &scope, line["op"].as_str().unwrap(), &line["args"]).await;
        let left: String = sqlx::query_scalar(AssertSqlSafe(dump.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        let refreshed = json!(*stand_in::REFRESHED.lock().unwrap());
        ran += 1;
        if line["answer"] != got || line["left"] != left || line["refreshed"] != refreshed {
            wrong.push(format!(
                "{line}\n   got {got}\n  left {left}\n   and {refreshed}"
            ));
        }
    }
    println!("{ran} scenarios");
    assert!(ran >= 45);
    let first = wrong.first();
    assert!(
        wrong.is_empty(),
        "{} of {ran} differ: {first:?}",
        wrong.len()
    );
}
