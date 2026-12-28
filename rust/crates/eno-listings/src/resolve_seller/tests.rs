#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use crate::keyword_rank::{RANK_COLUMNS, RANK_FROM, RankRow};
use crate::semantic_rank::{SCORE_COLUMNS, ScoreRow};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use std::sync::Mutex;

const ME: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001);
const OTHER: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0002);

fn db() -> Db {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The other units' answers, scripted as `oracle/resolve.ts` scripts them.
struct Scripted<'a> {
    db: &'a Db,
    case: &'a Value,
    calls: Mutex<Vec<String>>,
}

impl Scripted<'_> {
    fn call(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

async fn run(db: &Db, sql: &'static str, binds: &[Option<&str>]) {
    let mut q = sqlx::query(sql);
    for b in binds {
        q = q.bind(*b);
    }
    q.execute(db.one_write()).await.unwrap();
}

const SEED: &str =
    r#"INSERT INTO "Seller" (id, name, phone, "ownerId") VALUES ($1, $2, $3, $4::uuid)"#;

impl World for Scripted<'_> {
    async fn phone_taken(&self, phone: &str, me: Uuid) -> Result<bool, DbError> {
        self.call(format!("taken {phone} {me}"));
        Ok(self.case["taken"].as_bool().unwrap())
    }

    async fn verified_phone(&self) -> Option<String> {
        self.call("verified".into());
        self.case["verified"].as_str().map(str::to_owned)
    }

    async fn claim(&self, seller: &str, me: Uuid) -> Result<bool, DbError> {
        self.call(format!("claim {seller} {me}"));
        let me = me.to_string();
        match self.case["claim"].as_str().unwrap() {
            "win" => {
                let sql = r#"UPDATE "Seller" SET "ownerId" = $2::uuid WHERE id = $1 AND "ownerId" IS NULL"#;
                run(self.db, sql, &[Some(seller), Some(&me)]).await;
                Ok(true)
            }
            "loseOwn" => {
                run(self.db, SEED, &[Some("won"), Some("mine"), None, Some(&me)]).await;
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    async fn trust(&self, me: Uuid) -> Result<SellerTrust, DbError> {
        self.call(format!("trust {me}"));
        Ok(SellerTrust {
            trust_score: 61,
            trust_tier: "standard".into(),
        })
    }
}

/// The row as the recording writes it: no times, a new id as `NEW`, a NULL left out but for three columns.
fn row(s: &Seller, seeded: &[&str]) -> Value {
    let id = if seeded.contains(&s.id.as_str()) || s.id == "won" {
        s.id.clone()
    } else {
        assert_eq!(s.id.len(), 25, "a cuid");
        "NEW".into()
    };
    let all = json!({
        "id": id, "ownerId": s.owner_id, "avatarUrl": s.avatar_url, "name": s.name, "avatarColor": s.avatar_color,
        "rating": s.rating as i64, "reviewCount": s.review_count, "verified": s.verified, "verifiedSeller": s.verified_seller,
        "officialPartner": s.official_partner, "bannerUrl": s.banner_url, "trustScore": s.trust_score,
        "trustTier": s.trust_tier, "responseRate": s.response_rate, "responseTime": s.response_time, "phone": s.phone,
    });
    let mut all = all.as_object().unwrap().clone();
    all.retain(|k, v| !v.is_null() || ["verified", "phone", "ownerId"].contains(&k.as_str()));
    Value::Object(all)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn resolves_and_leaves_rows_as_type_script() {
    let db = db();
    for (n, id) in [(1, ME), (2, OTHER)] {
        let sql = r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ($1::uuid, $2, now()) ON CONFLICT DO NOTHING"#;
        run(&db, sql, &[Some(&id.to_string()), Some(&format!("t{n}"))]).await;
    }
    let text = crate::ranked_page::tests::recorded(
        "resolve_seller",
        "resolve.jsonl",
        include_str!("../../tests/fixtures/resolve_seller.jsonl"),
    );
    let mut cases = 0;
    for line in text.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        run(&db, r#"DELETE FROM "Seller""#, &[]).await;
        let mut seeded = Vec::new();
        for s in v["seeds"].as_array().unwrap() {
            seeded.push(s[0].as_str().unwrap());
            let binds = [s[0].as_str(), s[1].as_str(), s[2].as_str(), s[3].as_str()];
            run(&db, SEED, &binds).await;
        }
        let case = &v["c"];
        let world = Scripted {
            db: &db,
            case,
            calls: Mutex::default(),
        };
        let got = resolve(
            &db,
            &world,
            ME,
            case["phone"].as_str().unwrap(),
            case["name"].as_str().unwrap(),
        )
        .await;
        let got = match got {
            Ok(s) => row(&s, &seeded),
            Err(e) => match e.code() {
                Some(code) => json!({ "status": 409, "error": code }),
                None => json!("error"),
            },
        };
        assert_eq!(got, v["answer"], "{line}");
        assert_eq!(json!(*world.calls.lock().unwrap()), v["calls"], "{line}");
        let sql = concat!("SELECT ", columns!(), r#" FROM "Seller""#);
        let rows: Vec<Seller> = sqlx::query_as(sql).fetch_all(&db).await.unwrap();
        let mut rows: Vec<Value> = rows.iter().map(|s| row(s, &seeded)).collect();
        rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        assert_eq!(json!(rows), v["rows"], "{line}");
        cases += 1;
    }
    assert!(cases > 50, "{cases}");
    run(&db, r#"DELETE FROM "Seller""#, &[]).await;
}

/// The column lists this unit hands to the writer of the filters name real columns.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_ranking_columns_read_from_the_real_tables() {
    let db = db();
    let sql = format!("SELECT {RANK_COLUMNS} FROM {RANK_FROM} LIMIT 1");
    let rows: Vec<RankRow> = sqlx::query_as(AssertSqlSafe(sql))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(rows.len() <= 1);
    let sql = format!(r#"SELECT {SCORE_COLUMNS} FROM "Listing" l LIMIT 1"#);
    let rows: Vec<ScoreRow> = sqlx::query_as(AssertSqlSafe(sql))
        .fetch_all(&db)
        .await
        .unwrap();
    assert!(rows.len() <= 1);
}
