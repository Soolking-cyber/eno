//! The files of unit `shared:lib/compliance#1` against what TypeScript answered (`w/shared-lib_compliance-1/oracle`). `COMPLIANCE_1_FULL`
//! names a folder with the whole recordings.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use eno_base::{
    compliance_legal_basis::LegalBasisKey,
    enforcement_machine::VelocityInputs,
    trust_math::{ReportWindow, TierInputs, TrustTier},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    BoxFuture, DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex as Turn, MutexGuard as Held};

use super::*;
use crate::{
    compliance_audit::{
        ActorType, AuditInput, SubjectType, append_audit, canonical_json, compute_row_hash,
    },
    compliance_declaration_text::{CURRENT_DECLARATION, declaration, declarations},
    compliance_derive_verification::start_of_ict_day,
    compliance_identity_effects::{CardSync, SiteEffects, apply_identity_effects},
    compliance_identity_holds::release_identity_holds,
    teachers_identity_mark_card::load_functions,
    trust::{Cached, Recomputed, TrustBreakdown, TrustInputs},
};

fn recording(name: &str, kept: &str) -> String {
    match std::env::var("COMPLIANCE_1_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
        Err(_) => kept.to_owned(),
    }
}

fn hex(text: &str) -> String {
    let digest = Sha256::digest(text);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn at(v: &Value) -> Option<DbTime> {
    DbTime::from_millis(v.as_i64()?)
}

fn row(v: &Value) -> AuditInput<'_> {
    AuditInput {
        actor_type: match v["actorType"].as_str().unwrap() {
            "user" => ActorType::User,
            "admin" => ActorType::Admin,
            "authority" => ActorType::Authority,
            "system" => ActorType::System,
            other => panic!("{other}"),
        },
        actor_id: v["actorId"].as_str(),
        actor_ip: v["actorIp"].as_str(),
        action: v["action"].as_str().unwrap(),
        subject_type: match v["subjectType"].as_str().unwrap() {
            "profile" => SubjectType::Profile,
            "listing" => SubjectType::Listing,
            "seller" => SubjectType::Seller,
            "consent" => SubjectType::Consent,
            other => panic!("{other}"),
        },
        subject_id: v["subjectId"].as_str().unwrap(),
        detail: &v["detail"],
        legal_basis: v["legalBasis"]
            .as_str()
            .map(|key| LegalBasisKey::parse(key).unwrap()),
    }
}

#[test]
fn hashes_and_verdicts_of_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib_compliance-1-pure.jsonl");
    let mut seen = BTreeMap::new();
    for line in recording("pure", kept).lines() {
        let case: Value = js_compat::json::parse(line).unwrap();
        let a = &case["a"];
        let kind = case["f"].as_str().unwrap().to_owned();
        let got = match kind.as_str() {
            "audit" => {
                let row = row(&a["row"]);
                let hash = compute_row_hash(a["prev"].as_str(), &row, at(&a["time"]).unwrap());
                json!([canonical_json(row.detail), hash])
            }
            "derive" => {
                let rows = a["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| VerificationRow {
                        id: r[0].as_str().unwrap().to_owned(),
                        tier: "A".to_owned(),
                        method: "vneid".to_owned(),
                        status: r[1].as_str().unwrap().to_owned(),
                        decided_at: at(&r[2]),
                        document_expires_at: at(&r[3]),
                        assurance_level: None,
                    });
                let (rows, now): (Vec<_>, _) = (rows.collect(), at(&a["time"]).unwrap());
                let (status, source) = derive_verification(&rows, now);
                json!([
                    status.as_str(),
                    source.map(|r| &r.id),
                    start_of_ict_day(now).millis()
                ])
            }
            "status" => json!(as_status(a.as_str().unwrap()).map(VerificationStatus::as_str)),
            "day" => json!(start_of_ict_day(at(a).unwrap()).millis()),
            "texts" => {
                let texts = declarations().iter().map(|d| {
                    assert_eq!(declaration(&d.id), Some(d));
                    let hash = hex(&format!("{}\0{}\0{}", d.id, d.vi, d.en));
                    json!([d.id, d.id, d.effective, hash])
                });
                json!([texts.collect::<Vec<_>>(), CURRENT_DECLARATION])
            }
            other => panic!("{other}"),
        };
        assert_eq!(got, case["out"], "{line}");
        *seen.entry(kind).or_insert(0) += 1;
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
}

/// Numbers as Rust code makes them, not as a text of JavaScript brings them.
#[test]
fn numbers_of_rust_in_a_detail() {
    let detail = json!([
        12_000_000.0,
        -0.0,
        5,
        -5,
        u64::MAX,
        i64::MIN,
        0.1,
        1e21,
        f64::NAN
    ]);
    // `JSON.stringify([12000000.0, -0, 5, -5, 18446744073709551615, -9223372036854775808, 0.1, 1e21, NaN])`
    let want = "[12000000,0,5,-5,18446744073709552000,-9223372036854776000,0.1,1e+21,null]";
    assert_eq!(canonical_json(&detail), want);
}

/// Trust, enforcement and page refreshes as the scenario says; the marks are the site's own. It writes down what it was asked, in order.
struct Scripted {
    script: Value,
    calls: Mutex<Vec<Value>>,
    site: SiteEffects,
}

impl Scripted {
    fn note(&self, call: Value) {
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.push(call);
    }

    fn names(&self, list: &str, id: &str) -> bool {
        self.script[list]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|x| x == id))
    }
}

fn boom<T>(why: &str) -> Result<T, Error> {
    Err(Error::Other(why.to_owned()))
}

impl IdentitySideEffects for Scripted {
    fn sync_card(
        &self,
        profile: Uuid,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Option<CardSync>, Error>> {
        self.note(json!(["sync", profile, now.millis()]));
        if self.names("sync", &profile.to_string()) {
            return Box::pin(async { boom("sync") });
        }
        self.site.sync_card(profile, now)
    }

    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        self.note(json!(["clear"]));
        Box::pin(async {
            if self.script["orphans"] == "throws" {
                return boom("orphans");
            }
            let mut ids = self.site.clear_orphans().await?;
            ids.sort();
            Ok(ids)
        })
    }

    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>> {
        self.note(json!(["count"]));
        if self.script["orphans"] == "throws" {
            return Box::pin(async { boom("orphans") });
        }
        self.site.count_orphans()
    }

    fn trust<'a>(
        &'a self,
        _: &'a Cx,
        profile: Uuid,
    ) -> BoxFuture<'a, Result<Option<Recomputed>, Error>> {
        self.note(json!(["trust", profile]));
        let trust = &self.script["trust"][profile.to_string()];
        Box::pin(async move {
            if trust == "throws" {
                return boom("trust");
            }
            Ok(trust
                .as_i64()
                .map(|score| recomputed(i32::try_from(score).unwrap())))
        })
    }

    fn enforcement<'a>(
        &'a self,
        _: &'a Cx,
        profile: Uuid,
        breakdown: &'a TrustBreakdown,
        persisted: i32,
    ) -> BoxFuture<'a, Result<(), Error>> {
        self.note(json!(["enforcement", profile, breakdown.score, persisted]));
        let fails = self.script["enforcement"] == "throws";
        Box::pin(async move { if fails { boom("enforcement") } else { Ok(()) } })
    }

    fn purge<'a>(
        &'a self,
        _: &'a Cx,
        listing: Option<&'a str>,
        districts: &'a [Option<String>],
    ) -> BoxFuture<'a, Result<(), Error>> {
        self.note(json!(["purge", listing, districts]));
        let fails = self.names("purge", listing.unwrap_or("null"));
        Box::pin(async move { if fails { boom("purge") } else { Ok(()) } })
    }
}

/// Stored: `score`. The breakdown says forty more, and it was 100 before.
fn recomputed(score: i32) -> Recomputed {
    Recomputed {
        score,
        tier: TrustTier::Standard,
        breakdown: TrustBreakdown {
            score: score + 40,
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
                velocity: VelocityInputs {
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

/// The tests with a database share its tables.
static TURN: Turn<()> = Turn::const_new(());

type Pages = Arc<Mutex<BTreeSet<String>>>;

/// Next, which only writes down which pages it is asked to refresh.
fn next(pages: Pages) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, mut read) = (stream.unwrap(), Vec::new());
            let body: Value = loop {
                let mut piece = [0; 65536];
                let size = stream.read(&mut piece).unwrap();
                assert!(size > 0, "a request without an end");
                read.extend_from_slice(&piece[..size]);
                let text = String::from_utf8_lossy(&read);
                let body = text.split_once("\r\n\r\n").map(|(_, body)| body);
                if let Some(Ok(body)) = body.map(serde_json::from_str) {
                    break body;
                }
            };
            let paths = body["paths"].as_array().unwrap().iter();
            let mut pages = pages.lock().unwrap_or_else(PoisonError::into_inner);
            pages.extend(paths.map(|path| path.as_str().unwrap().to_owned()));
            drop(pages);
            let answer = "HTTP/1.1 200 X\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// `COMPLIANCE_1_DB="$(fleetdb shared-lib_compliance-1)"`: a throwaway database with the site's tables, which are emptied.
async fn site() -> (Held<'static, ()>, Cx, PgConnection, Pages) {
    let turn = TURN.lock().await;
    let url = std::env::var("COMPLIANCE_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let pages = Pages::default();
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(&next(Arc::clone(&pages)), &"b".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    load_functions(&mut admin).await;
    (turn, cx, admin, pages)
}

async fn seed(admin: &mut PgConnection, rows: &Value, defaults: &Value) {
    for table in [
        "Listing",
        "TeacherProfile",
        "identity_verifications",
        "Seller",
        "Profile",
        "Category",
    ] {
        let sql = AssertSqlSafe(format!(r#"DELETE FROM "{table}""#));
        sqlx::query(sql).execute(&mut *admin).await.unwrap();
    }
    for own in rows.as_array().unwrap() {
        let table = own[0].as_str().unwrap();
        let mut row = defaults[table].as_object().unwrap().clone();
        row.extend(own[1].as_object().unwrap().clone());
        let columns: Vec<String> = row.keys().map(|c| format!("\"{c}\"")).collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(Value::Object(row).to_string())
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

async fn left(admin: &mut PgConnection) -> Value {
    let mut out = json!({});
    for (table, columns) in [
        (
            "Profile",
            r#"id, "verificationStatus", "verificationTier", "verificationMethod", "verifiedAt""#,
        ),
        (
            "Listing",
            r#"id, status, verified, "identityHold", "verificationNotes", "verificationMethod", "identityMarkNotice""#,
        ),
    ] {
        let sql = format!(
            r#"SELECT json_build_array({columns}, "updatedAt" > '2026-12-01')::text FROM "{table}" ORDER BY id"#
        );
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_all(&mut *admin)
            .await
            .unwrap();
        let rows = rows
            .iter()
            .map(|row| serde_json::from_str::<Value>(row).unwrap());
        out[table] = rows.collect();
    }
    out
}

/// The answer as the job writes it, names in their order, then what others were asked.
async fn answer(cx: &Cx, op: &str, a: &Value) -> (String, Vec<Value>) {
    let fx = Scripted {
        script: a["fx"].clone(),
        calls: Mutex::default(),
        site: SiteEffects(cx.db.clone()),
    };
    // 2026-10-16T02:05Z
    let now = at(&a["now"])
        .or_else(|| DbTime::from_millis(1_792_116_300_000))
        .unwrap();
    let id = || a["id"].as_str().unwrap().parse::<Uuid>().unwrap();
    let dry = a["dry"] == true;
    let said = match op {
        "effects" => {
            let derived = VerificationStatus::Verified;
            serde_json::to_string(&apply_identity_effects(cx, &fx, id(), derived, now).await)
        }
        "release" => serde_json::to_string(&release_identity_holds(cx, id()).await.unwrap()),
        "reconcile" => {
            serde_json::to_string(&reconcile_identities(cx, &fx, now, dry).await.unwrap())
        }
        "marks" => serde_json::to_string(&reconcile_identity_marks(cx, &fx, now, dry).await),
        other => panic!("{other}"),
    };
    (said.unwrap(), fx.calls.into_inner().unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_and_calls_of_typescript() {
    let (_turn, cx, mut admin, pages) = site().await;
    let kept = include_str!("../tests/fixtures/shared-lib_compliance-1-db.jsonl");
    let text = recording("db", kept).replace("@@", "00000000-0000-4000-8000-00000000000");
    let mut lines = text.lines();
    let defaults: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut seen, mut refreshed) = (BTreeMap::new(), 0);
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        seed(&mut admin, &case["rows"], &defaults).await;
        pages.lock().unwrap().clear();
        let mut want_pages = BTreeSet::new();
        let ops = case["ops"].as_array().unwrap().iter();
        for (op, want) in ops.zip(case["out"].as_array().unwrap()) {
            let name = op[0].as_str().unwrap();
            let (said, calls) = answer(&cx, name, &op[1]).await;
            assert_eq!(said, want[0].as_str().unwrap(), "{op}\n{line}");
            // What went public is seen in the pages asked of Next; the photo pass gets the same list.
            let (public, others): (Vec<_>, Vec<_>) = want[1]
                .as_array()
                .unwrap()
                .iter()
                .cloned()
                .partition(|call| call[0] == "refresh" || call[0] == "photos");
            assert_eq!(calls, others, "{op}\n{line}");
            for call in public.iter().filter(|call| call[0] == "refresh") {
                let ids = call[1].as_array().unwrap().iter();
                want_pages.extend(ids.map(|id| format!("/listings/{}", id.as_str().unwrap())));
            }
            *seen.entry(name.to_owned()).or_insert(0) += 1;
        }
        assert_eq!(left(&mut admin).await, case["left"], "{line}");
        for _ in 0..300 {
            if *pages.lock().unwrap() == want_pages {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(*pages.lock().unwrap(), want_pages, "{line}");
        refreshed += want_pages.len();
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert!(refreshed > 5, "{refreshed}");
}

async fn append(cx: &Cx, input: Value, keep: bool) -> Result<(), DbError> {
    let work = cx.db.transaction(move |tx| {
        Box::pin(async move {
            append_audit(tx, row(&input)).await?;
            if keep {
                Ok(())
            } else {
                Err(sqlx::Error::RowNotFound.into())
            }
        })
    });
    work.await
}

type Link = (DbTime, String, Option<String>, String);

/// The rows as TypeScript left them, every hash worked out again, and no fork when many write at once.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_chain_of_typescript() {
    let (_turn, cx, mut admin, _) = site().await;
    let recorded = include_str!("../tests/fixtures/shared-lib_compliance-1-chain.json");
    let recorded: Value = js_compat::json::parse(recorded).unwrap();
    let inputs = recorded["chain"].as_array().unwrap();
    sqlx::query("TRUNCATE compliance_audit")
        .execute(&mut admin)
        .await
        .unwrap();
    for (n, input) in inputs.iter().enumerate() {
        // An act that fails takes its record with it.
        if n % 5 == 0 {
            assert!(append(&cx, input.clone(), false).await.is_err());
        }
        append(&cx, input.clone(), true).await.unwrap();
    }
    let stored: Vec<String> = sqlx::query_scalar(
        r#"SELECT json_build_array("actorType", "actorId", "actorIp", action, "subjectType", "subjectId", detail::text, "legalBasis")::text
           FROM compliance_audit ORDER BY id"#,
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    let stored: Value = stored
        .iter()
        .map(|row| serde_json::from_str::<Value>(row).unwrap())
        .collect();
    assert_eq!(stored, recorded["stored"]);

    let at_once = inputs.iter().map(|input| append(&cx, input.clone(), true));
    for done in futures_util::future::join_all(at_once).await {
        done.unwrap();
    }
    let links: Vec<Link> = sqlx::query_as(
        r#"SELECT "occurredAt", "subjectId", "prevHash", "rowHash" FROM compliance_audit ORDER BY id"#,
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(links.len(), 2 * inputs.len());
    let mut prev: Option<String> = None;
    for (at, subject, before, hash) in links {
        assert_eq!(before, prev);
        let input = inputs
            .iter()
            .find(|input| input["subjectId"] == subject.as_str());
        let again = compute_row_hash(prev.as_deref(), &row(input.unwrap()), at);
        assert_eq!(again, hash, "{subject}");
        prev = Some(hash);
    }
    // Emptied for the next one: rules keep a DELETE from doing anything here.
    sqlx::query("TRUNCATE compliance_audit")
        .execute(&mut admin)
        .await
        .unwrap();
}
