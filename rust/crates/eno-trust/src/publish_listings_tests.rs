//! Against what `oracle/publish.ts` recorded: the TypeScript on the same rows, its filters the real ones.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eno_base::edition::EditionConfig;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

/// They answer by the id, as the oracle's did: B = licence blocked, P = photo held, G = gated, R = the second look releases it.
pub(super) mod neighbours {
    use std::collections::HashSet;

    use super::*;

    /// What was called, in order.
    pub static CALLS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    fn call(what: Value) {
        CALLS.lock().unwrap().push(what);
    }

    fn has(id: &str, flag: char) -> bool {
        id.split_once('-').unwrap().1.contains(flag)
    }

    fn with(ids: &[String], flag: char) -> HashSet<String> {
        ids.iter().filter(|id| has(id, flag)).cloned().collect()
    }

    pub async fn licence_blocked_ids(
        _: &Db,
        _: &EditionScope,
        ids: &[String],
        desk: Option<&[String]>,
    ) -> Result<HashSet<String>, LicenceError> {
        call(json!(["blocked", ids.len(), desk.unwrap()]));
        Ok(with(ids, 'B'))
    }

    pub async fn photo_held_ids(_: &Db, ids: &[String]) -> Result<HashSet<String>, DbError> {
        call(json!(["photo", ids.len()]));
        Ok(with(ids, 'P'))
    }

    pub fn photo_pass_soon(_: &Cx, ids: Vec<String>, lane: Lane) {
        assert_eq!(lane, Lane::Sweep);
        call(json!(["soon", ids.len()]));
    }

    pub async fn partition_by_identity_gate(
        _: &Cx,
        ids: &[String],
        _: DbTime,
    ) -> Result<(Vec<String>, Vec<String>), DbError> {
        call(json!(["gate", ids.len()]));
        Ok(ids.iter().cloned().partition(|id| !has(id, 'G')))
    }

    pub async fn settle_holds(ctx: &Cx, ids: &[String], at: Option<DbTime>) -> usize {
        assert_eq!(at, None);
        let mut sorted = ids.to_vec();
        sorted.sort();
        call(json!(["settle", sorted]));
        let freed: Vec<String> = with(ids, 'R').into_iter().collect();
        // sql-lint: a stand-in, the oracle's left `updatedAt` too
        let done = sqlx::query(
            r#"UPDATE "Listing" SET verified = true, "identityHold" = false WHERE id = ANY($1)"#,
        )
        .bind(freed)
        .execute(ctx.db.one_write())
        .await;
        done.unwrap().rows_affected() as usize
    }
}

#[derive(Deserialize)]
struct Head {
    /// Id, owner, the owner's address and state, the tier.
    sellers: Value,
    rows: Value,
    lists: HashMap<String, Vec<String>>,
    open: Vec<String>,
    pulled: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    mode: String,
    desk: Vec<String>,
    list: String,
    got: Value,
    order: Vec<Value>,
    left: Vec<(String, bool, bool, Option<String>)>,
}

/// `SHARED_LIB_CORE_5_DB="$(fleetdb shared-lib_core-5)"`: a throwaway database with the site's tables. It is emptied.
async fn database() -> (Arc<Cx>, EditionScope, PgConnection) {
    let url = std::env::var("SHARED_LIB_CORE_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let edition = EditionConfig::from_env(|key| {
        (key == "NEXT_PUBLIC_ENO_EDITION").then(|| "marketplace".to_owned())
    });
    let scope = EditionScope::new(db.clone(), &edition.unwrap());
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    (
        Arc::new(cx),
        scope,
        PgConnection::connect(&url).await.unwrap(),
    )
}

async fn reset(admin: &mut PgConnection, head: &Head) {
    sqlx::raw_sql(
        r#"TRUNCATE "Report", "Listing", "Seller", "Profile", "Category" CASCADE;
        INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) VALUES ('c', 'c', 'n', 'n', 'i', 'c')"#,
    )
    .execute(&mut *admin)
    .await
    .unwrap();
    for (sql, rows) in [
        (
            r#"INSERT INTO "Profile" (id, email, "enforcementState", "unsubscribeToken", "updatedAt")
               SELECT (r->>1)::uuid, r->>2, r->>3, r->>1, now() FROM jsonb_array_elements($1) r WHERE r->>1 IS NOT NULL"#,
            &head.sellers,
        ),
        (
            r#"INSERT INTO "Seller" (id, name, "ownerId", "trustTier") SELECT r->>0, 'n', (r->>1)::uuid, r->>4 FROM jsonb_array_elements($1) r"#,
            &head.sellers,
        ),
        (
            r#"INSERT INTO "Listing" (id, title, description, price, location, city, "categoryId", "sellerId", status, verified, "identityHold",
                 "verificationNotes", "subcategorySlug", "verificationMethod", images, "updatedAt")
               SELECT r->>0, 't', 'd', 1, 'x', 'x', 'c', r->>1, r->>2, (r->>3)::boolean, (r->>4)::boolean, r->>5, r->>6, r->>7, r->>8, '2026-01-01'
               FROM jsonb_array_elements($1) r"#,
            &head.rows,
        ),
        (
            r#"INSERT INTO "Report" (id, "listingId", reason, status)
               SELECT (r->>0) || s, r->>0, 'other', s FROM jsonb_array_elements($1) r, jsonb_array_elements_text(r->9) s"#,
            &head.rows,
        ),
    ] {
        sqlx::query(sql)
            .bind(rows)
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// One test, because both parts empty the same tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_counts_and_rows_as_typescript() {
    let (cx, scope, mut admin) = database().await;
    let recorded = include_str!("../tests/fixtures/shared-lib_core-5-publish.jsonl");
    let mut lines = recorded.lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(
        (&head.open[..], &head.pulled[..]),
        (
            &OPEN_CASE.map(str::to_owned)[..],
            &OWNER_PULLED.map(str::to_owned)[..]
        )
    );
    let mut count = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        let name = format!("{} {:?} {}", case.mode, case.desk, case.list);
        reset(&mut admin, &head).await;
        neighbours::CALLS.lock().unwrap().clear();
        let mode = match case.mode.as_str() {
            "admin" => PublishMode::Admin,
            "licence" => PublishMode::LicenceApprove,
            checked_images => PublishMode::PhotoRelease { checked_images },
        };
        let got = publish_listings(&cx, &scope, &head.lists[&case.list], &case.desk, mode).await;
        assert_eq!(
            serde_json::to_string(&got.unwrap()).unwrap(),
            case.got.to_string(),
            "{name}"
        );
        assert_eq!(*neighbours::CALLS.lock().unwrap(), case.order, "{name}");
        let left: Vec<(String, bool, bool, Option<String>)> = sqlx::query_as(
            r#"SELECT id, verified, "identityHold", "verificationNotes" FROM "Listing" WHERE "updatedAt" > '2026-01-01' ORDER BY id COLLATE "C""#,
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        assert_eq!(left, case.left, "{name}");
        count += 1;
    }
    assert_eq!(count, 40);

    // A release waits for the hold of an owner that is being written, and then publishes nothing of theirs.
    reset(&mut admin, &head).await;
    sqlx::raw_sql(
        r#"DELETE FROM "Report"; UPDATE "Listing" SET "sellerId" = 'good', status = 'active', verified = false, "verificationNotes" = 'photo:held',
           "subcategorySlug" = NULL, images = 'x' WHERE id IN (SELECT id FROM "Listing" WHERE id LIKE '%-' ORDER BY id LIMIT 1)"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let one: Vec<String> = sqlx::query_scalar(r#"SELECT id FROM "Listing" WHERE images = 'x'"#)
        .fetch_all(&mut admin)
        .await
        .unwrap();
    for (state, published) in [("held", 0), ("warned", 1)] {
        let mut hold = admin.begin().await.unwrap();
        sqlx::query(
            r#"UPDATE "Profile" SET "enforcementState" = $1 WHERE email = 'good@example.test'"#,
        )
        .bind(state)
        .execute(&mut *hold)
        .await
        .unwrap();
        let release = tokio::spawn({
            let (cx, scope, one) = (Arc::clone(&cx), scope.clone(), one.clone());
            async move {
                let mode = PublishMode::PhotoRelease {
                    checked_images: "x",
                };
                publish_listings(&cx, &scope, &one, &[], mode)
                    .await
                    .unwrap()
            }
        });
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!release.is_finished(), "{state}");
        hold.commit().await.unwrap();
        assert_eq!(release.await.unwrap().affected, published, "{state}");
    }
}
