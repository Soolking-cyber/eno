//! Unit `shared:lib/compliance#2` against what TypeScript answered (`oracle/pure.ts`, `oracle/db.ts`). `COMPLIANCE_2_FULL` names the folder
//! with the whole recordings.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;

use eno_base::compliance_account_state::VerificationStatus;
use eno_base::compliance_legal_basis::{
    ADVERTISING_LAW, LegalBasisKey, is_legal_basis_key, vneid_link_deadline_for,
};
use eno_base::publish_guard::{IdentityBlockCode, PublishBlockCode};
use eno_base::trust_math::{ReportWindow, TierInputs, TrustTier};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{BoxFuture, Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Map, Value, json};

use super::*;
use crate::compliance_identity_effects::{CardSync, IdentitySideEffects};
use crate::compliance_legal_archive::{LegalDoc, archive, archived_path, superseded};
use crate::compliance_publish_block_response::{
    PUBLISH_BLOCKED_STATUS, publish_blocked_body, publish_blocked_json, publish_blocked_v1,
};
use crate::compliance_recompute_verification::recompute_verification;
use crate::compliance_subject_hash::{
    hmac_subject, identity_hashing_available, subject_hash_equals,
};
use crate::trust::{Cached, Recomputed, TrustBreakdown, TrustInputs};

fn recording(name: &str, kept: &str) -> String {
    match std::env::var("COMPLIANCE_2_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
        Err(_) => kept.to_owned(),
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn config(values: &[(&str, Option<&str>)]) -> Config {
    let set = values
        .iter()
        .filter_map(|(k, v)| Some(((*k).to_owned(), (*v)?.to_owned())));
    Config::new(set)
}

fn said(d: Decision) -> Value {
    match d {
        Decision::Allowed => json!({ "ok": true }),
        Decision::Refused(code) => json!({ "ok": false, "code": code.as_str() }),
    }
}

fn block_code(name: &Value) -> Option<PublishBlockCode> {
    serde_json::from_value(name.clone()).ok()
}

fn archived(doc: &Value, version: &str) -> Value {
    let doc = match text(doc) {
        "terms" => LegalDoc::Terms,
        _ => LegalDoc::Regulations,
    };
    superseded(doc, version).map_or(Value::Null, |old| {
        let dates = old.dates().unwrap();
        json!([
            archived_path(doc, version),
            { "version": old.by, "published": old.published, "inForce": old.in_force },
            { "publishedVi": dates.published_vi, "publishedEn": dates.published_en, "inForceVi": dates.in_force_vi, "inForceEn": dates.in_force_en },
        ])
    })
}

fn pure(kind: &str, a: &Value) -> Value {
    let body = |body| json!(serde_json::to_string(&body).unwrap());
    let identity = |code: &Value| IdentityBlockCode::parse(text(code));
    match kind {
        "body" => {
            let status = a[1].as_str().and_then(VerificationStatus::parse);
            body(publish_blocked_body(
                block_code(&a[0]).unwrap(),
                status,
                a[2] == true,
            ))
        }
        "json" => body(publish_blocked_json(identity(a).unwrap())),
        "v1" => body(publish_blocked_v1(identity(a).unwrap())),
        "isIdentity" => {
            let of_block = block_code(a).and_then(PublishBlockCode::identity);
            assert_eq!(of_block, identity(a));
            json!(of_block.is_some())
        }
        "status" => json!(PUBLISH_BLOCKED_STATUS),
        "key" => {
            let key = LegalBasisKey::parse(text(a));
            assert!(key.is_none_or(|key| key.as_str() == text(a)));
            json!([
                is_legal_basis_key(text(a)),
                key.map(LegalBasisKey::instrument)
            ])
        }
        "ads" => json!(ADVERTISING_LAW),
        "deadline" => json!(vneid_link_deadline_for(a.as_i64().unwrap())),
        "archive" => archived(&a[0], text(&a[1])),
        "path" => {
            let doc = match text(&a[0]) {
                "terms" => LegalDoc::Terms,
                _ => LegalDoc::Regulations,
            };
            json!(archived_path(doc, text(&a[1])))
        }
        "byStatus" => said(decision_for_status(text(a))),
        "owned" => said(decide_owned(
            text(&a[0]),
            a[1].as_i64(),
            a[2].as_i64().unwrap(),
        )),
        "before" => {
            json!(decide_before_status(a[0] == true, a[1].as_str(), a[2] == true).map(said))
        }
        "hmac" => {
            let config = config(&[("IDENTITY_HASH_PEPPER", a[0].as_str())]);
            let hash = match hmac_subject(&config, text(&a[1]), a[2].as_str()) {
                Ok(hash) => json!(hash),
                Err(error) => json!({ "error": error.to_string() }),
            };
            json!([identity_hashing_available(&config), hash])
        }
        "equals" => json!(subject_hash_equals(text(&a[0]), text(&a[1]))),
        _ => panic!("{kind}"),
    }
}

#[test]
fn without_a_database_as_typescript() {
    let kept = include_str!("../tests/fixtures/compliance-2-pure.jsonl");
    let mut seen = BTreeMap::new();
    for line in recording("pure", kept).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = text(&case["f"]);
        // `timingSafeEqual` throws for two buffers of different size; here they are not equal.
        let want = match &case["out"] {
            out if kind == "equals" && *out == "throws" => &Value::Bool(false),
            out => out,
        };
        let got = pure(kind, &case["a"]);
        assert_eq!(got, *want, "{}", line.chars().take(400).collect::<String>());
        *seen.entry(kind.to_owned()).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 15, "{seen:?}");
    // The recording walks through every version there is, for both documents.
    let listed = archive(LegalDoc::Regulations).len();
    assert_eq!(seen["archive"], 2 * listed, "{seen:?}");
}

/// The parts of other units, as the scenario says they answer.
struct Effects(Value);

fn part(answer: &Value) -> Result<(), Error> {
    if answer == "throws" {
        return Err(Error::Other("a part fails".to_owned()));
    }
    Ok(())
}

impl IdentitySideEffects for Effects {
    fn sync_card(&self, _: Uuid, _: DbTime) -> BoxFuture<'_, Result<Option<CardSync>, Error>> {
        let card = &self.0["card"];
        Box::pin(async move {
            part(card)?;
            Ok(card.is_object().then(|| CardSync {
                listing_id: text(&card["listingId"]).to_owned(),
                districts: Vec::new(),
                changed: card["changed"] == true,
                hidden: card["hidden"] == true,
            }))
        })
    }
    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>> {
        Box::pin(async { Ok(0) })
    }
    /// The score is the number of listings still held when trust is asked: it shows that the release came first.
    fn trust<'a>(
        &'a self,
        ctx: &'a Cx,
        _: Uuid,
    ) -> BoxFuture<'a, Result<Option<Recomputed>, Error>> {
        Box::pin(async {
            part(&self.0["trust"])?;
            if self.0["trust"].is_null() {
                return Ok(None);
            }
            let held: i64 =
                sqlx::query_scalar(r#"SELECT count(*) FROM "Listing" WHERE "identityHold""#)
                    .fetch_one(&ctx.db)
                    .await
                    .map_err(DbError::from)?;
            Ok(Some(recomputed(i32::try_from(held).unwrap())))
        })
    }
    fn enforcement<'a>(
        &'a self,
        _: &'a Cx,
        _: Uuid,
        _: &'a TrustBreakdown,
        _: i32,
    ) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async { part(&self.0["enforcement"]) })
    }
    fn purge<'a>(
        &'a self,
        _: &'a Cx,
        _: Option<&'a str>,
        _: &'a [Option<String>],
    ) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(async { part(&self.0["purge"]) })
    }
}

/// The score before was 0.
fn recomputed(score: i32) -> Recomputed {
    let inputs = TrustInputs {
        tier: TierInputs {
            score,
            transactions365: 0,
            account_age_days: 0.0,
            distinct_buyer_reviews: 0,
            response_wilson: 0.0,
            reports90: ReportWindow::default(),
            reports180: ReportWindow::default(),
            has_scam_hold: false,
        },
        phone_verified: false,
        kyc_verified: false,
        score_without_identity: score,
        identity_worth: 0,
        verified_review_count: 0,
        scam_charges: Vec::new(),
        score_without_released_scams: score,
        has_released_scam: false,
        conversations90: 0,
        active_listings: 0,
        fresh_active_listings: 0,
        velocity: eno_base::enforcement_machine::VelocityInputs {
            reviews24h: 0.0,
            reviews30d: 0.0,
            tx24h: 0.0,
            tx30d: 0.0,
        },
    };
    Recomputed {
        score,
        tier: TrustTier::Standard,
        breakdown: TrustBreakdown {
            score,
            v: 0.0,
            q: 0.0,
            t: 0.0,
            c: 0.0,
            m: 0.0,
            inputs,
            cached: Cached {
                score: 0,
                tier: "standard".to_owned(),
                identity_counted: false,
            },
        },
    }
}

const TABLES: [&str; 6] = [
    "Listing",
    "TeacherProfile",
    "identity_verifications",
    "Seller",
    "Profile",
    "Category",
];
const LEFT: [(&str, &[&str]); 3] = [
    (
        "Profile",
        &[
            "id",
            "verificationStatus",
            "verificationTier",
            "verificationMethod",
            "verifiedAt",
            "updatedAt",
        ],
    ),
    (
        "Seller",
        &[
            "id",
            "name",
            "phone",
            "ownerId",
            "claimedAt",
            "legalName",
            "legalAddress",
            "idNumber",
            "identityUpdatedAt",
        ],
    ),
    (
        "Listing",
        &[
            "id",
            "sellerId",
            "status",
            "verified",
            "identityHold",
            "verificationNotes",
            "updatedAt",
        ],
    ),
];

async fn seed(admin: &mut PgConnection, rows: &Value, defaults: &Value) {
    for table in TABLES {
        let sql = format!(r#"DELETE FROM "{table}""#);
        let sql = sqlx::query(AssertSqlSafe(sql));
        sql.execute(&mut *admin).await.unwrap();
    }
    for row in rows.as_array().unwrap() {
        let table = text(&row[0]);
        let mut cells: Map<String, Value> =
            defaults[table].as_object().cloned().unwrap_or_default();
        cells.extend(row[1].as_object().unwrap().clone());
        let columns: Vec<String> = cells.keys().map(|c| format!("\"{c}\"")).collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        );
        let sql = sqlx::query(AssertSqlSafe(sql)).bind(Value::Object(cells).to_string());
        sql.execute(&mut *admin).await.unwrap();
    }
}

fn moment(value: &Value) -> Option<DbTime> {
    let format = &time::format_description::well_known::Rfc3339;
    let value = value.as_str().filter(|text| text.contains('T'))?;
    let read = |text: &str| time::OffsetDateTime::parse(text, format).ok();
    read(value)
        .or_else(|| read(&format!("{value}Z")))
        .map(DbTime::from)
}

/// A moment of this run is `now`, as in the recording.
fn plain(value: &Value) -> Value {
    match moment(value) {
        Some(at) if (at.millis() - DbTime::now().millis()).abs() < 86_400_000 => json!("now"),
        Some(at) => json!(at.to_string()),
        None => value.clone(),
    }
}

async fn left(admin: &mut PgConnection) -> Value {
    let mut out = Map::new();
    for (table, columns) in LEFT {
        let sql =
            format!(r#"SELECT to_jsonb(t)::text FROM "{table}" t ORDER BY id::text COLLATE "C""#);
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_all(&mut *admin)
            .await
            .unwrap();
        let rows = rows.iter().map(|row| {
            let row: Value = serde_json::from_str(row).unwrap();
            let cells: Vec<Value> = columns.iter().map(|c| plain(&row[*c])).collect();
            Value::Array(cells)
        });
        out.insert(table.to_owned(), rows.collect());
    }
    Value::Object(out)
}

fn answered<T, E>(result: Result<T, E>, answer: impl FnOnce(T) -> Value) -> Value {
    result.map_or_else(|_| json!("error"), answer)
}

fn claim_data(data: &Value) -> SellerClaimData {
    let cell = |name: &str| data[name].as_str().map(str::to_owned);
    SellerClaimData {
        name: cell("name"),
        legal_name: cell("legalName"),
        legal_address: cell("legalAddress"),
        id_number: cell("idNumber"),
        identity_updated_at: moment(&data["identityUpdatedAt"]),
    }
}

async fn answer(cx: &Cx, admin: &mut PgConnection, op: &str, a: &Value) -> Value {
    if op == "rename" {
        let sql = format!(
            r#"ALTER TABLE "{}" RENAME TO "{}""#,
            text(&a["from"]),
            text(&a["to"])
        );
        let sql = sqlx::query(AssertSqlSafe(sql));
        sql.execute(admin).await.unwrap();
        return Value::Null;
    }
    let now = moment(&a["now"]).unwrap();
    let id = a["id"].as_str().map(|id| Uuid::parse_str(id).unwrap());
    let guest = a["guest"] == true;
    let ids: Vec<String> = serde_json::from_value(a["ids"].clone()).unwrap_or_default();
    match op {
        "status" => answered(
            verification_status_for_decision(&cx.db, id.unwrap(), now).await,
            |status| json!(status.as_str()),
        ),
        "recompute" => {
            let fx = Effects(a["fx"].clone());
            let done = recompute_verification(cx, &fx, id.unwrap(), now).await;
            answered(done, |r| {
                let mut out = json!({ "status": r.status.as_str(), "sourceId": r.source_id, "changed": r.changed });
                if let Some(step) = r.illegal_transition {
                    out["illegalTransition"] =
                        json!({ "from": step.from.as_str(), "to": step.to.as_str() });
                }
                if let Some(effects) = r.effects {
                    out["effects"] = json!(effects);
                }
                out
            })
        }
        "decision" => answered(
            seller_publish_decision(cx, id, guest, Some(now)).await,
            said,
        ),
        "assert" => match assert_seller_may_publish(cx, id, guest, Some(now)).await {
            Ok(()) => json!("ok"),
            Err(PublishError::Blocked(blocked)) => json!([blocked.code.as_str(), blocked.detail]),
            Err(PublishError::Db(_)) => json!("error"),
        },
        "partition" => answered(
            partition_by_identity_gate(cx, &ids, now).await,
            |(allowed, held)| json!({ "allowed": allowed, "held": held }),
        ),
        "settle" => json!(settle_holds(cx, &ids, Some(now)).await),
        "claim" => {
            let wanted = match a["match"]["id"].as_str() {
                Some(id) => Match::Id(id),
                None => Match::Phone(text(&a["match"]["phone"])),
            };
            let data = claim_data(&a["data"]);
            answered(
                claim_guest_storefront(cx, wanted, id.unwrap(), data, Some(now)).await,
                |done| json!({ "claimed": done.claimed, "held": done.held }),
            )
        }
        _ => panic!("{op}"),
    }
}

/// Runs every scenario of a recording; answers how often each call was compared.
async fn scenarios(name: &str, kept: &str) -> BTreeMap<String, usize> {
    let url = std::env::var("COMPLIANCE_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let all = recording(name, kept);
    let mut lines = all.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let words: Vec<String> = serde_json::from_value(head["words"].clone()).unwrap();
    let mut seen = BTreeMap::new();
    let mut wrong = Vec::new();
    for (at, line) in lines.enumerate() {
        let long = ('a'..)
            .zip(&words)
            .fold(line.to_owned(), |l, (c, w)| l.replace(&format!("~{c}"), w));
        let case: Value = serde_json::from_str(&long).unwrap();
        seed(&mut admin, &case["seed"], &head["defaults"]).await;
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(config(&[
                ("NEXT_PUBLIC_ENO_EDITION", Some("marketplace")),
                ("HIDDEN_DESK_OWNER_EMAILS", Some("desk@example.test")),
                ("IDENTITY_GATE_ENFORCED", case["gate"].as_str()),
            ])),
        };
        let calls = case["calls"].as_array().unwrap().iter();
        for (call, want) in calls.zip(case["out"].as_array().unwrap()) {
            let op = text(&call[0]);
            let got = answer(&cx, &mut admin, op, &call[1]).await;
            if got != *want {
                wrong.push(format!(
                    "{at} {op} {}\n   got {got}\n  want {want}",
                    call[1]
                ));
            }
            *seen.entry(op.to_owned()).or_insert(0) += 1;
        }
        let got = left(&mut admin).await;
        if got != case["left"] {
            wrong.push(format!(
                "{at} left after {}\n   got {got}\n  want {}",
                case["calls"], case["left"]
            ));
        }
    }
    let count = wrong.len();
    wrong.truncate(8);
    assert!(wrong.is_empty(), "{count} differ:\n{}", wrong.join("\n"));
    seen
}

/// `COMPLIANCE_2_DB="$(fleetdb shared-lib_compliance-2)"`: a throwaway database with the site's tables, which are emptied. One test for both
/// recordings, since they share it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_typescript() {
    let kept = include_str!("../tests/fixtures/compliance-2-recompute.jsonl");
    let seen = scenarios("recompute", kept).await;
    assert!(seen["recompute"] > 50, "{seen:?}");
    let kept = include_str!("../tests/fixtures/compliance-2-gate.jsonl");
    let seen = scenarios("gate", kept).await;
    assert!(seen["claim"] > 30 && seen["settle"] > 15, "{seen:?}");
}
