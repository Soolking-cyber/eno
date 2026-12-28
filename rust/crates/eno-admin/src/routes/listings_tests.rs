//! Against answers recorded from the TypeScript route (oracle/x.ts) over the same rows, both with the same stand-ins for the
//! neighbours. Real on the Rust side: every statement of the route, the desk lookup, the rules of a licence and the review seats.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use axum::body::to_bytes;
use eno_base::edition::EditionConfig;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

pub(super) const SEED: &str = include_str!("../../tests/fixtures/area-admin-listings-1-seed.sql");
const GETS: &str = include_str!("../../tests/fixtures/area-admin-listings-1-get.jsonl");
const POSTS: &str = include_str!("../../tests/fixtures/area-admin-listings-1-post.jsonl");

/// The other units' functions: they write down what they were asked, in the form the TypeScript stand-ins do.
pub(in super::super) mod neighbours {
    use std::cell::RefCell;

    pub(in super::super) use eno_base::{
        compliance_legal_basis::LegalBasisKey, provider_licence::provider_licence_problems,
    };
    use eno_core::{
        cx::{Cx, Error},
        edition_scope::EditionScope,
    };
    use eno_db::{Db, DbError, DbTime, Tx};
    pub(in super::super) use eno_listings::serialize::serialize_listing_card;
    use eno_trust::{
        compliance_audit::AuditInput,
        dispute::Notice,
        listing_tombstone::{RemovalActor, RemovedRow, TombstoneOptions},
        publish_listings::{PublishCounts, PublishMode},
    };
    pub(in super::super) use eno_trust::{
        licence_check::licence_blocked_ids,
        licence_stamp::{
            licence_stamp_for, licence_state_of, push_licence_cleared, push_licence_whitelist,
        },
        licence_whitelist::is_licence_whitelisted,
    };
    use serde_json::{Value, json};
    use uuid::Uuid;

    #[derive(Default)]
    pub(in super::super) struct World {
        pub(in super::super) case: Value,
        pub(in super::super) calls: Vec<Value>,
    }

    thread_local! {
        pub(in super::super) static WORLD: RefCell<World> = RefCell::default();
    }

    fn called(call: Value) {
        WORLD.with_borrow_mut(|w| w.calls.push(call));
    }

    fn case(name: &str) -> Value {
        WORLD.with_borrow(|w| w.case[name].clone())
    }

    fn sorted(ids: &[String]) -> Vec<String> {
        let mut ids = ids.to_vec();
        ids.sort();
        ids
    }

    pub(in super::super) async fn partition_by_identity_gate(
        _: &Cx,
        ids: &[String],
        _: DbTime,
    ) -> Result<(Vec<String>, Vec<String>), DbError> {
        called(json!(["gate", ids]));
        let gated = case("gated");
        let gated = gated.as_array().expect("ids");
        let (held, allowed) = ids
            .iter()
            .cloned()
            .partition(|id| gated.iter().any(|g| g == id.as_str()));
        Ok((allowed, held))
    }

    pub(in super::super) async fn settle_holds(_: &Cx, ids: &[String], _: Option<DbTime>) -> usize {
        called(json!(["settle", sorted(ids)]));
        (case("released").as_u64().unwrap_or(0) as usize).min(ids.len())
    }

    pub(in super::super) async fn append_audit(
        _: &mut Tx<'_>,
        row: AuditInput<'_>,
    ) -> Result<(), DbError> {
        called(json!([
            "audit",
            "admin",
            row.actor_id,
            row.action,
            "listing",
            row.subject_id,
            row.detail,
            "ecommerceLaw"
        ]));
        Ok(())
    }

    pub(in super::super) async fn tombstone_listings_tx(
        _: &Cx,
        tx: &mut Tx<'_>,
        ids: &[String],
        o: &TombstoneOptions,
    ) -> Result<Vec<RemovedRow>, Error> {
        let RemovalActor::Admin { email } = &o.actor else {
            return Err(Error::Other("not an admin".to_owned()));
        };
        called(json!(["tombstone", ids, "admin", email, "admin_removed"]));
        let mut rows: Vec<(String, Option<String>)> = sqlx::query_as(
            r#"UPDATE "Listing" SET status = 'removed', "updatedAt" = now() WHERE id = ANY($1) AND status <> 'removed'
               RETURNING id, "brandSlug""#,
        )
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
        rows.sort();
        Ok(rows
            .into_iter()
            .map(|(id, brand_slug)| RemovedRow {
                id,
                brand_slug,
                seller_id: String::new(),
                prior_status: String::new(),
                video: None,
                scrubbed_media: None,
            })
            .collect())
    }

    pub(in super::super) async fn bump_brand_count(_: &Db, slug: &str, delta: i32) {
        called(json!(["brand", slug, delta]));
    }

    pub(in super::super) async fn notify(_: &Cx, to: Uuid, report: &str, _: Notice) {
        called(json!(["notify", to, report, "decided_upheld_reporter"]));
    }

    pub(in super::super) async fn withdraw_sale_questions(_: &Db, ids: &[String]) {
        called(json!(["withdraw", sorted(ids)]));
    }

    pub(in super::super) fn refresh_listing_surfaces(
        _: &Cx,
        ids: Vec<String>,
        op: &'static str,
        home: bool,
        teachers: bool,
    ) {
        if home {
            called(json!(["purge", "/"]));
        }
        if teachers {
            called(json!(["purge", "/c/teachers"]));
        }
        called(json!(["surfaces", ids, op]));
    }

    pub(in super::super) async fn publish_listings(
        _: &Cx,
        _: &EditionScope,
        ids: &[String],
        desk: &[String],
        mode: PublishMode<'_>,
    ) -> Result<PublishCounts, Error> {
        let mode = match mode {
            PublishMode::Admin => "admin",
            _ => "approve",
        };
        called(json!(["publish", sorted(ids), desk, mode]));
        let c = case("counts");
        let n = |name: &str| c[name].as_u64().unwrap_or(0);
        let counts = PublishCounts {
            affected: n("affected"),
            held: n("held"),
            already_held: n("alreadyHeld"),
            licence_check: n("licenceCheck"),
            photo_check: n("photoCheck"),
        };
        Ok(counts)
    }
}

async fn read(answer: Response) -> (u16, Value) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[test]
fn the_query_is_read_as_the_route_reads_it() {
    let f = filters("q=%20+&status=all&verified=TRUE&limit=abc&offset=-3&before=x");
    assert!(f.q.is_none() && f.status.is_none() && f.verified.is_none() && f.before.is_none());
    assert_eq!((f.limit, f.offset), (50.0, 0.0));
    assert_eq!(filters("limit=2&limit=9").limit, 2.0);
    assert_eq!(whole(filters("limit=2.5").limit).unwrap(), 2);
    assert!(whole(filters("offset=Infinity").offset).is_err());
    assert!(keyset("2026-01-07T00:00:00.000Z~a~b").is_some_and(|(_, id)| id == "a~b"));
    for bad in [
        "",
        "~a",
        "2026-01-07T00:00:00.000Z~",
        "2026-01-07~a",
        "2026-01-07T00:00:00.000Z~a\n",
    ] {
        assert!(keyset(bad).is_none(), "{bad}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_route_on_the_same_rows() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut raw = PgConnection::connect(&url).await.unwrap();
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    });
    let scope = EditionScope::new(db.clone(), &edition.unwrap());
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(eno_core::cx::Config::default()),
    };
    let seed = async |raw: &mut PgConnection| {
        sqlx::raw_sql(AssertSqlSafe(SEED.to_owned()))
            .execute(raw)
            .await
            .unwrap();
    };

    seed(&mut raw).await;
    let mut wrong = Vec::new();
    let recorded = |text: &str| -> (Value, Vec<Value>) {
        let mut lines = text.lines().map(|l| serde_json::from_str(l).unwrap());
        (lines.next().unwrap(), lines.collect())
    };
    // Each listing is written once, and the answers name them.
    let (shown, gets) = recorded(GETS);
    for case in gets {
        let query = case["q"].as_str().unwrap();
        let (status, body) = read(answered(list(&cx, &scope, query).await)).await;
        let want = if case["status"] == 500 {
            json!({ "error": "internal_error" })
        } else {
            let ids = case["ids"].as_array().unwrap().iter();
            let listings: Vec<&Value> = ids.map(|id| &shown[id.as_str().unwrap()]).collect();
            json!({ "listings": listings, "total": case["total"] })
        };
        // As text: the order of the keys counts.
        let (got, wanted) = (body.to_string(), want.to_string());
        if case["status"] != status || got != wanted {
            wrong.push(format!("GET {query}: {status} {body}\n  want {want}"));
        }
    }

    let dump = r#"SELECT json_build_object(
 'listings', (SELECT json_agg(json_build_array(id,status,verified,"identityHold",featured,"verificationNotes","verificationMethod","verifiedAt" IS NOT NULL,"soldAt" IS NOT NULL,"salePrice","soldChannel","saleBuyerHistory","updatedAt" > '2026-02-01') ORDER BY id) FROM "Listing"),
 'reports', (SELECT json_agg(json_build_array(id,status,"resolvedBy","resolvedAt" IS NOT NULL) ORDER BY id) FROM "Report")
)::text"#;
    // The rows of the tables as they were, and in each case those that changed.
    let (before, posts) = recorded(POSTS);
    for case in posts {
        let name = case["name"].as_str().unwrap().to_owned();
        seed(&mut raw).await;
        neighbours::WORLD.with_borrow_mut(|w| {
            w.case = case.clone();
            w.calls.clear();
        });
        let answer = act(&cx, &scope, "admin@example.test", &case["body"]).await;
        let (status, body) = read(answered(answer)).await;
        let calls = neighbours::WORLD.with_borrow(|w| Value::Array(w.calls.clone()));
        let rows: String = sqlx::query_scalar(dump).fetch_one(&mut raw).await.unwrap();
        let rows: Value = serde_json::from_str(&rows).unwrap();
        let mut wanted_rows = before.clone();
        for table in ["listings", "reports"] {
            for changed in case["rows"][table].as_array().unwrap() {
                let all = wanted_rows[table].as_array_mut().unwrap();
                *all.iter_mut().find(|row| row[0] == changed[0]).unwrap() = changed.clone();
            }
        }
        let (got, wanted) = (body.to_string(), case["answer"].to_string());
        if case["status"] != status || got != wanted {
            wrong.push(format!(
                "{name}: {status} {body}\n  want {}",
                case["answer"]
            ));
        }
        if calls != case["calls"] {
            wrong.push(format!("{name} calls: {calls}\n  want {}", case["calls"]));
        }
        if rows != wanted_rows {
            wrong.push(format!("{name} rows: {rows}\n  want {wanted_rows}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
