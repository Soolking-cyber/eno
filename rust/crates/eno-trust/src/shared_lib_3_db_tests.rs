//! `oracle/db.ts` ran the TypeScript on these rows: the answers and the rows left must be equal. Every scenario starts from its own rows.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use eno_base::trust_math::{ReportWindow, TierInputs, TrustTier};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::ClientIp;

use super::*;
use crate::ai_guard::{
    ai_guard, ai_guard_or_guest, charge_account_photo_check, charge_ai_photo_check, photo_lane_open,
};
use crate::compliance_audit::SubjectType as Subject;
use crate::compliance_identity_effects::{CardSync, IdentitySideEffects};
use crate::compliance_identity_reconcile::{reconcile_identities, reconcile_identity_marks};
use crate::compliance_recompute_verification::{
    recompute_verification, verification_status_for_decision,
};
use crate::compliance_seller_publish_gate::{
    Decision, Match, SellerClaimData, claim_guest_storefront, partition_by_identity_gate,
    seller_publish_decision, settle_holds,
};
use crate::listing_photo_hooks::photo_held_ids;
use crate::listing_photo_refusal::{
    Screened, assert_no_refused_photos, owns_storefront, photo_refusals_for,
};
use crate::listing_photo_verdict::{clear_photo_content, photo_clearances};
use crate::trust::{Cached, Recomputed, TrustBreakdown, TrustInputs};
use crate::unread::{badge_count_for, unread_totals};
use crate::user_blocks::{
    BlockContext, BlockHandles, BlockState, BlockSurface, block_state_between,
    blocked_conversation_ids, hidden_seller_ids_for, is_blocked_between, is_shop_only_block,
    is_staff_profile, profiles_blocked_by, set_seller_block, set_user_block, unblock_by_handle,
};

const SETTINGS: [(&str, &str); 9] = [
    ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9"),
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ("ADMIN_EMAILS", "admin@example.test"),
    ("IDENTITY_GATE_ENFORCED", "1"),
    ("PHOTO_RULES_WRITE", "1"),
    ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
    ("SUPABASE_SECRET_KEY", "a-secret-for-tests"),
    ("IDENTITY_HASH_PEPPER", "a-pepper-for-tests"),
];

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().map(text).collect()
}

fn id(value: &Value) -> Option<Uuid> {
    value.as_str().map(|id| Uuid::parse_str(id).unwrap())
}

/// `{"$ago": seconds}` as a moment, wherever it stands.
fn real(value: &Value, start: i64) -> Value {
    if let Some(ago) = value.get("$ago").and_then(Value::as_i64) {
        return json!(js_compat::date::to_iso_string((start - ago * 1000) as f64));
    }
    match value {
        Value::Array(items) => items.iter().map(|item| real(item, start)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| (k.clone(), real(v, start)))
            .collect(),
        other => other.clone(),
    }
}

/// A moment as minutes from the start, names in order, every number a float: as `plain` of the recording.
fn plain(value: &Value, start: i64) -> Value {
    match value {
        Value::String(text) => match moment(text) {
            Some(at) => json!(format!(
                "T{}",
                ((at - start) as f64 / 60_000.0 + 0.5).floor()
            )),
            None => value.clone(),
        },
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(|item| plain(item, start)).collect(),
        Value::Object(map) => {
            let names: BTreeMap<&String, &Value> = map.iter().collect();
            names
                .into_iter()
                .map(|(k, v)| (k.clone(), plain(v, start)))
                .collect()
        }
        other => other.clone(),
    }
}

fn moment(text: &str) -> Option<i64> {
    let shape = text.len() >= 16
        && text.as_bytes().get(4) == Some(&b'-')
        && text.as_bytes().get(10) == Some(&b'T');
    if !shape {
        return None;
    }
    let format = time::format_description::well_known::Rfc3339;
    let read = |text: &str| time::OffsetDateTime::parse(text, &format).ok();
    let at = read(text).or_else(|| read(&format!("{text}Z")))?;
    Some(DbTime::from(at).millis())
}

const CLEAR: [&str; 15] = [
    "Listing",
    "Conversation",
    "Notification",
    "TeacherProfile",
    "identity_verifications",
    "ForumUserBlock",
    "SellerBlock",
    "Feedback",
    "Handle",
    "Seller",
    "Profile",
    "Category",
    "StorageTombstone",
    "kv_store",
    "rl_window",
];

async fn seed(admin: &mut PgConnection, rows: &Value, start: i64) {
    for table in CLEAR {
        sqlx::query(AssertSqlSafe(format!(r#"DELETE FROM "{table}""#)))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
    sqlx::query("TRUNCATE compliance_audit")
        .execute(&mut *admin)
        .await
        .unwrap();
    for row in rows.as_array().unwrap() {
        let (table, row) = (text(&row[0]), real(&row[1], start));
        let columns: Vec<String> = row
            .as_object()
            .unwrap()
            .keys()
            .map(|c| format!("\"{c}\""))
            .collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(row.to_string())
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

fn dropped(table: &str, column: &str) -> bool {
    match column {
        "id" => matches!(
            table,
            "Feedback" | "Notification" | "StorageTombstone" | "compliance_audit"
        ),
        "rowHash" | "prevHash" => table == "compliance_audit",
        _ => false,
    }
}

async fn left(admin: &mut PgConnection, table: &str, start: i64) -> Vec<String> {
    let sql = format!(r#"SELECT to_jsonb(t)::text FROM "{table}" t"#);
    let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(admin)
        .await
        .unwrap();
    let mut rows: Vec<String> = rows
        .iter()
        .map(|row| {
            let mut row: Value = serde_json::from_str(row).unwrap();
            row.as_object_mut()
                .unwrap()
                .retain(|column, _| !dropped(table, column));
            plain(&row, start).to_string()
        })
        .collect();
    rows.sort();
    rows
}

fn failure(why: &str) -> Error {
    Error::Other(why.to_owned())
}

/// The parts of other units, as the scenario says they answer.
struct Effects(Value);

impl IdentitySideEffects for Effects {
    fn sync_card(&self, _: Uuid, _: DbTime) -> BoxFuture<'_, Result<Option<CardSync>, Error>> {
        Box::pin(async {
            let card = &self.0["card"];
            if card == "throws" {
                return Err(failure("card"));
            }
            Ok(card.is_object().then(|| CardSync {
                listing_id: text(&card["listingId"]),
                districts: card["districts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(owned)
                    .collect(),
                changed: card["changed"] == true,
                hidden: card["hidden"] == true,
            }))
        })
    }
    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        let orphans = &self.0["orphans"];
        Box::pin(async move {
            if orphans == "throws" {
                Err(failure("orphans"))
            } else {
                Ok(texts(orphans))
            }
        })
    }
    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>> {
        Box::pin(async { Ok(self.clear_orphans().await?.len() as u64) })
    }
    fn trust<'a>(&'a self, _: &'a Cx, _: Uuid) -> BoxFuture<'a, Result<Option<Recomputed>, Error>> {
        Box::pin(async {
            let trust = &self.0["trust"];
            if trust == "throws" {
                return Err(failure("trust"));
            }
            Ok(trust
                .as_i64()
                .map(|score| recomputed(i32::try_from(score).unwrap())))
        })
    }
    fn enforcement<'a>(
        &'a self,
        _: &'a Cx,
        _: Uuid,
        _: &'a TrustBreakdown,
        _: i32,
    ) -> BoxFuture<'a, Result<(), Error>> {
        let fails = self.0["enforcement"] == "throws";
        Box::pin(async move {
            if fails {
                Err(failure("enforcement"))
            } else {
                Ok(())
            }
        })
    }
    fn purge<'a>(
        &'a self,
        _: &'a Cx,
        _: Option<&'a str>,
        _: &'a [Option<String>],
    ) -> BoxFuture<'a, Result<(), Error>> {
        let fails = self.0["purge"] == "throws";
        Box::pin(async move { if fails { Err(failure("purge")) } else { Ok(()) } })
    }
}

/// The score before was 100.
fn recomputed(score: i32) -> Recomputed {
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
            inputs: TrustInputs {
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
            },
            cached: Cached {
                score: 100,
                tier: "standard".to_owned(),
                identity_counted: false,
            },
        },
    }
}

/// The verdicts of a scenario, by the name of the photo.
struct Said(Value);

impl Judge for Said {
    fn judge<'a>(&'a self, _: &'a Cx, key: String, _: VerdictOptions) -> BoxFuture<'a, Verdict> {
        let said = &self.0[&key];
        let refused = |rule| Verdict::Refused {
            rule,
            confirmed: said["confirmed"] == true,
            sha: Some("S".to_owned()),
        };
        let verdict = match (said.as_str(), said["rule"].as_str()) {
            (Some("budget"), _) => Verdict::Budget,
            (_, Some("ok")) => Verdict::Ok {
                sha: Some("S".to_owned()),
                overridden: false,
            },
            (_, Some("flyer")) => refused(Refused::Flyer),
            (_, Some("contact")) => refused(Refused::Contact),
            _ => Verdict::Unavailable,
        };
        Box::pin(async move { verdict })
    }
}

struct RunMay(bool);

impl MayWrite for RunMay {
    fn may_write<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a PhotoPlan,
    ) -> BoxFuture<'a, Result<bool, Error>> {
        Box::pin(async { Ok(self.0) })
    }
}

fn verdict_of(verdict: Verdict) -> Value {
    match verdict {
        Verdict::Ok {
            sha,
            overridden: true,
        } => json!({ "rule": "ok", "sha": sha, "overridden": true }),
        Verdict::Ok { sha, .. } => json!({ "rule": "ok", "sha": sha }),
        Verdict::Refused {
            rule,
            confirmed,
            sha,
        } => json!({ "rule": rule, "confirmed": confirmed, "sha": sha }),
        Verdict::Unavailable => json!("unavailable"),
        Verdict::Budget => json!("budget"),
    }
}

fn verdict_options(o: &Value) -> VerdictOptions {
    VerdictOptions {
        listing_id: owned(&o["listingId"]),
        cache_only: o["cacheOnly"] == true,
        confirm: match o["confirm"].as_str() {
            Some("after") => Some(Confirm::After),
            Some("parallel") => Some(Confirm::Parallel),
            Some("both") => Some(Confirm::Both),
            _ => None,
        },
        ..VerdictOptions::new(PhotoCheckLane::Pass, o["flyerRule"] == true)
    }
}

fn rule_of(value: &Value) -> Refused {
    serde_json::from_value(value.clone()).unwrap()
}

fn block_context(c: &Value) -> BlockContext {
    BlockContext {
        surface: match c["surface"].as_str() {
            Some("chat") => BlockSurface::Chat,
            Some("listing") => BlockSurface::Listing,
            Some("storefront") => BlockSurface::Storefront,
            _ => BlockSurface::Settings,
        },
        conversation_id: owned(&c["conversationId"]),
        seller_id: owned(&c["sellerId"]),
        listing_id: owned(&c["listingId"]),
    }
}

async fn refusal(done: Result<(), Box<axum::response::Response>>) -> Value {
    let Err(response) = done else {
        return Value::Null;
    };
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), 10_000)
        .await
        .unwrap();
    json!([status, serde_json::from_slice::<Value>(&body).unwrap()])
}

fn decided(decision: Decision) -> Value {
    match decision {
        Decision::Allowed => json!({ "ok": true }),
        Decision::Refused(code) => json!({ "ok": false, "code": code.as_str() }),
    }
}

async fn append(cx: &Cx, row: &Value) {
    let row = row.clone();
    let done: Result<(), DbError> = cx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                let input = AuditInput {
                    actor_type: match row["actorType"].as_str() {
                        Some("admin") => ActorType::Admin,
                        Some("user") => ActorType::User,
                        _ => ActorType::System,
                    },
                    actor_id: row["actorId"].as_str(),
                    actor_ip: row["actorIp"].as_str(),
                    action: row["action"].as_str().unwrap(),
                    subject_type: if row["subjectType"] == "listing" {
                        Subject::Listing
                    } else {
                        Subject::Profile
                    },
                    subject_id: row["subjectId"].as_str().unwrap(),
                    detail: &row["detail"],
                    legal_basis: row["legalBasis"]
                        .as_str()
                        .map(|_| LegalBasisKey::EcommerceLaw),
                };
                append_audit(tx, input).await
            })
        })
        .await;
    done.unwrap();
}

async fn people(cx: &Cx, op: &str, a: &Value, now: DbTime) -> Value {
    match op {
        "recompute" => {
            let fx = Effects(a["fx"].clone());
            let Ok(done) = recompute_verification(cx, &fx, id(&a["id"]).unwrap(), now).await else {
                return json!("error");
            };
            let mut out = json!({ "status": done.status.as_str(), "sourceId": done.source_id, "changed": done.changed, "effects": done.effects });
            if let Some(step) = done.illegal_transition {
                out["illegalTransition"] =
                    json!({ "from": step.from.as_str(), "to": step.to.as_str() });
            }
            out
        }
        "status" => json!(
            verification_status_for_decision(&cx.db, id(&a["id"]).unwrap(), now)
                .await
                .unwrap()
                .as_str()
        ),
        "reconcile" => json!(
            reconcile_identities(cx, &Effects(a["fx"].clone()), now, a["dry"] == true)
                .await
                .unwrap()
        ),
        "marks" => json!(reconcile_identity_marks(cx, &Effects(a["fx"].clone()), now, false).await),
        "decision" => decided(
            seller_publish_decision(cx, id(&a["id"]), a["guest"] == true, Some(now))
                .await
                .unwrap(),
        ),
        "partition" => {
            let (allowed, held) = partition_by_identity_gate(cx, &texts(&a["ids"]), now)
                .await
                .unwrap();
            json!({ "allowed": allowed, "held": held })
        }
        "settle" => json!(settle_holds(cx, &texts(&a["ids"]), Some(now)).await),
        "claim" => {
            let (by_id, phone) = (owned(&a["match"]["id"]), text(&a["match"]["phone"]));
            let wanted = by_id.as_deref().map_or(Match::Phone(&phone), Match::Id);
            let data = SellerClaimData {
                name: owned(&a["data"]["name"]),
                legal_name: owned(&a["data"]["legalName"]),
                id_number: owned(&a["data"]["idNumber"]),
                ..SellerClaimData::default()
            };
            let done = claim_guest_storefront(cx, wanted, id(&a["id"]).unwrap(), data, Some(now))
                .await
                .unwrap();
            json!({ "claimed": done.claimed, "held": done.held })
        }
        "unread" => {
            let me = id(&a["id"]).unwrap();
            let totals = unread_totals(cx, None, me, a["desk"] == true)
                .await
                .unwrap();
            json!([totals, badge_count_for(cx, me).await])
        }
        _ => blocks(cx, op, a).await,
    }
}

async fn blocks(cx: &Cx, op: &str, a: &Value) -> Value {
    let Some(me) = id(&a["a"]) else {
        return photos(cx, op, a).await;
    };
    let (other, on) = (id(&a["b"]), a["on"] == true);
    match op {
        "block" => {
            set_user_block(cx, me, other.unwrap(), on, &block_context(&a["context"]))
                .await
                .unwrap();
            Value::Null
        }
        "shopBlock" => {
            let (shop, context) = (text(&a["shop"]), block_context(&a["context"]));
            set_seller_block(cx, me, &shop, on, &context, a["note"] != false)
                .await
                .unwrap();
            Value::Null
        }
        "unblock" => {
            let handles = BlockHandles::from_config(&cx.config).unwrap();
            let handle = match (id(&a["person"]), a["shop"].as_str()) {
                (Some(person), _) => handles.person(me, person),
                (_, Some(shop)) => handles.shop(me, shop),
                _ => text(&a["handle"]),
            };
            json!(unblock_by_handle(cx, me, &handle).await.unwrap())
        }
        "blocks" => {
            let state = match block_state_between(cx, Some(me), other).await.unwrap() {
                BlockState::None => "none",
                BlockState::Mine => "mine",
                BlockState::Theirs => "theirs",
            };
            json!({
                "between": is_blocked_between(cx, Some(me), other).await.unwrap(),
                "state": state,
                "by": profiles_blocked_by(cx, me).await.unwrap(),
                "threads": blocked_conversation_ids(cx, me).await.unwrap(),
                "hidden": hidden_seller_ids_for(cx, eno_session::admin::Own { id: me, session: Some(me) }).await.unwrap(),
                "staff": is_staff_profile(cx, me).await.unwrap(),
                "shopOnly": is_shop_only_block(cx, other).await.unwrap(),
            })
        }
        _ => panic!("{op}"),
    }
}

async fn photos(cx: &Cx, op: &str, a: &Value) -> Value {
    let db = &cx.db;
    match op {
        "queue" => {
            let ids = texts(&a["ids"]);
            enqueue_photo_checks(db, &ids).await;
            photo_check_done(db, a["done"].as_str().unwrap()).await;
            let mut held: Vec<String> = photo_held_ids(db, &ids)
                .await
                .unwrap()
                .into_iter()
                .collect();
            held.sort();
            json!(held)
        }
        "verdict" => {
            let source = Source {
                sha: owned(&a["src"]["sha"]),
                key: owned(&a["src"]["key"]),
                bytes: None,
            };
            verdict_of(listing_photo_verdict(cx, source, verdict_options(&a["o"])).await)
        }
        "clear" => {
            let rules: Vec<Refused> = a["rules"].as_array().unwrap().iter().map(rule_of).collect();
            let cleared = photo_clearances(db, a["key"].as_str().unwrap(), &rules).await;
            let said = cleared
                .iter()
                .map(|c| json!({ "key": c.key, "sha": c.sha, "rule": c.rule }));
            let said: Vec<Value> = said.collect();
            json!([
                said,
                clear_photo_content(db, &cleared, "admin@example.test").await
            ])
        }
        "refusals" => {
            let (images, l) = (texts(&a["images"]), &a["l"]);
            let screened = Screened {
                category: l["category"].as_str().unwrap(),
                subcategory: l["subcategory"].as_str(),
                seller_id: l["sellerId"].as_str().unwrap(),
                listing_id: l["listingId"].as_str(),
                existing: l["existing"].as_str(),
            };
            let refused = photo_refusals_for(cx, &images, &screened).await;
            let refused: Vec<Value> = refused
                .iter()
                .map(|r| json!({ "url": r.url, "rule": r.rule }))
                .collect();
            let said = assert_no_refused_photos(cx, &images, &screened).await;
            let said = said.map_or_else(
                |blocked| json!([blocked.code, blocked.detail]),
                |()| Value::Null,
            );
            json!([refused, said])
        }
        "owns" => json!(owns_storefront(db, id(&a["id"]), a["shop"].as_str().unwrap()).await),
        "pass" => {
            let options = PhotoPassOptions {
                dry_run: a["dry"].as_bool(),
                allow: texts(&a["allow"]).into_iter().collect(),
                may_write: a["may"]
                    .as_bool()
                    .map(|may| Arc::new(RunMay(may)) as Arc<dyn MayWrite>),
            };
            let judge = Said(a["verdicts"].clone());
            json!(
                pass_with(
                    cx,
                    &judge,
                    a["id"].as_str().unwrap(),
                    PhotoCheckLane::Pass,
                    &options
                )
                .await
            )
        }
        "restore" => {
            let clearance = |c: &Value| PhotoClearance {
                key: text(&c["key"]),
                sha: text(&c["sha"]),
                rule: rule_of(&c["rule"]),
            };
            let clearances: Vec<PhotoClearance> = a["clearances"]
                .as_array()
                .unwrap()
                .iter()
                .map(clearance)
                .collect();
            let (id, keys) = (a["id"].as_str().unwrap(), texts(&a["keys"]));
            json!(
                restore_stripped_photos(cx, id, &keys, "admin@example.test", &clearances)
                    .await
                    .unwrap()
            )
        }
        _ => panic!("{op}"),
    }
}

async fn budgets(cx: &Cx, op: &str, a: &Value) -> Value {
    let (db, mut out) = (&cx.db, Vec::new());
    if op == "lanes" {
        for lane in PhotoCheckLane::ALL {
            let day = DbTime::now().to_string();
            let key = format!("ai-global-listing-photos-{}:{}", lane.as_str(), &day[..10]);
            db.kv()
                .set(&key, a, Some(Duration::from_secs(1000)))
                .await
                .unwrap();
            out.push(json!([
                photo_lane_open(db, lane).await,
                charge_ai_photo_check(db, lane).await,
                photo_lane_open(db, lane).await
            ]));
        }
        let mut paid = 0;
        for _ in 0..42 {
            paid += i32::from(
                charge_account_photo_check(db, "00000000-0000-4000-8000-000000000001").await,
            );
        }
        return json!([out, paid]);
    }
    for round in a.as_array().unwrap() {
        let guest = op == "guest";
        let times = round[if guest { 2 } else { 4 }].as_i64().unwrap();
        let ip = ClientIp(round[1].as_str().unwrap_or("anon").into());
        let (mut free, mut last) = (0, Ok(()));
        for _ in 0..times {
            last = if guest {
                ai_guard_or_guest(db, round[0].as_str(), &ip, "g", 5).await
            } else {
                let hourly = i32::try_from(round[2].as_i64().unwrap()).unwrap();
                ai_guard(
                    db,
                    round[0].as_str(),
                    round[1].as_str().unwrap(),
                    hourly,
                    round[3] == true,
                )
                .await
            };
            free += i32::from(last.is_ok());
        }
        out.push(json!([free, refusal(last).await]));
    }
    json!(out)
}

/// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/db.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-3-db.jsonl");
    let settings = SETTINGS.map(|(k, v)| (k.to_owned(), v.to_owned()));
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(crate::user_blocks::tests::ALL_SIGNED_IN)
        .execute(&mut admin)
        .await
        .unwrap();
    let mut seen = BTreeMap::new();
    let mut wrong = Vec::new();
    for (at, line) in full.as_deref().unwrap_or(kept).lines().enumerate() {
        let case: Value = js_json::parse(line).unwrap();
        let start = DbTime::now().millis();
        seed(&mut admin, &case["seed"], start).await;
        crate::listing_photo_desk::forget().await;
        for (call, want) in case["calls"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["out"].as_array().unwrap())
        {
            let (op, a) = (call[0].as_str().unwrap(), &call[1]);
            *seen.entry(op.to_owned()).or_insert(0) += 1;
            let now = DbTime::from_millis(start).unwrap();
            let got = match op {
                "audit" => {
                    for row in a.as_array().unwrap() {
                        append(&cx, row).await;
                    }
                    Value::Null
                }
                "guard" | "guest" | "lanes" => budgets(&cx, op, a).await,
                _ => people(&cx, op, a, now).await,
            };
            let (got, want) = (plain(&got, start), plain(want, start));
            if got != want {
                wrong.push(format!("line {at} {op} {a}\n   got {got}\n  want {want}"));
            }
        }
        for (table, want) in case["left"].as_object().unwrap() {
            let mut want: Vec<String> = texts(want)
                .iter()
                .map(|row| plain(&serde_json::from_str(row).unwrap(), start).to_string())
                .collect();
            want.sort();
            let got = left(&mut admin, table, start).await;
            if got != want {
                wrong.push(format!(
                    "line {at} left in {table} after {}\n   got {got:?}\n  want {want:?}",
                    case["calls"]
                ));
            }
        }
    }
    let first: Vec<String> = wrong
        .iter()
        .take(20)
        .map(|w| w.chars().take(1500).collect())
        .collect();
    assert!(wrong.is_empty(), "{} differ: {first:#?}", wrong.len());
    assert!(seen.len() > 20, "{seen:?}");
}
