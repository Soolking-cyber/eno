//! The TypeScript components on the same rows (`w/gap-pages-4/oracle/x.ts`), `tests/fixtures/admin_queues`. Every test with a database
//! asks the public functions themselves, first on a few rows of each kind and then with rows beyond every limit.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::json;
use sqlx::Connection;

const ANSWERS: [&str; 3] = [
    include_str!("../tests/fixtures/admin_queues/answers_1.jsonl"),
    include_str!("../tests/fixtures/admin_queues/answers_2.jsonl"),
    include_str!("../tests/fixtures/admin_queues/answers_3.jsonl"),
];
const SEED: [&str; 3] = [
    include_str!("../tests/fixtures/admin_queues/seed_1.sql"),
    include_str!("../tests/fixtures/admin_queues/seed_2.sql"),
    include_str!("../tests/fixtures/admin_queues/seed_3.sql"),
];

/// Every recorded value under a name, one for each line.
fn recorded(name: &str) -> Vec<Value> {
    ANSWERS
        .iter()
        .flat_map(|f| f.lines())
        .map(|l| serde_json::from_str::<(String, Value)>(l).unwrap())
        .filter(|l| l.0 == name)
        .map(|l| l.1)
        .collect()
}

fn one(name: &str) -> Value {
    recorded(name).remove(0)
}

fn now() -> DbTime {
    DbTime::from_millis(one("now").as_i64().unwrap()).unwrap()
}

/// One database for all: the tests take turns.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn url() -> String {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    url
}

/// Plain statements, which the pool refuses: they go over a connection of their own.
async fn write(statements: impl Iterator<Item = String>) {
    let mut writer = sqlx::PgConnection::connect(&url()).await.unwrap();
    for line in statements {
        sqlx::raw_sql(sqlx::AssertSqlSafe(line.clone()))
            .execute(&mut writer)
            .await
            .unwrap_or_else(|e| panic!("{e}: {line}"));
    }
}

async fn seeded() -> Db {
    let db = Db::open(&DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off)).unwrap();
    write(SEED.iter().flat_map(|f| f.lines()).map(str::to_owned)).await;
    db
}

/// The rows that go beyond the limits.
async fn seed_more() {
    write(recorded("moreSql").iter().filter_map(text)).await;
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

async fn content(db: &Db) {
    let ids: Vec<String> = sqlx::query_scalar(r#"SELECT id FROM "Report""#)
        .fetch_all(db)
        .await
        .unwrap();
    let got: serde_json::Map<String, Value> = reported_content_for(db, &ids)
        .await
        .unwrap()
        .into_iter()
        .map(|(id, c)| {
            let v = json!({"kind": c.kind, "id": c.id, "description": c.description, "href": c.href,
                "present": c.present, "authorProfileId": c.author_profile_id});
            (id, v)
        })
        .collect();
    assert_eq!(Value::Object(got), one("content"));
    assert!(reported_content_for(db, &[]).await.unwrap().is_empty());
}

async fn reports(db: &Db) {
    let queue = admin_reports(db, now()).await.unwrap();
    for (name, got) in [("cases", queue.cases), ("resolved", queue.resolved)] {
        let want = recorded(name);
        assert_eq!(got.len(), want.len(), "{name}");
        for (got, want) in got.iter().zip(want) {
            assert_eq!(serde_json::to_value(got).unwrap(), want, "{name}");
        }
    }
}

/// The badges and lines the page draws for a case, without the time that is left.
fn dispute_line(c: &DisputeCase) -> Value {
    let mut badges = Vec::new();
    if c.stage == "decided" {
        let withdrawn = c.resolved_by.as_deref() == Some("withdrawn-by-reporter");
        badges.push(if withdrawn { "withdrawn" } else { &c.status });
    } else if c.appealed_at.is_some() {
        badges.push("appeal");
    }
    if c.target.as_ref().is_some_and(|t| t.is_guest) {
        badges.push("respondent unreachable");
    }
    let by = c.reporter.as_ref().map_or("by unknown".to_owned(), |r| {
        let strikes = match r.strikes {
            0 => String::new(),
            n => format!(", {n} strikes"),
        };
        format!("by {} (trust {}{strikes})", r.name, r.trust_score)
    });
    let about = c.target.as_ref().map_or("unknown target".to_owned(), |t| {
        let trust = t.trust_score.map(|n| format!(" (trust {n})"));
        let title = t.listing_title.as_ref().map(|l| format!(" · {l}"));
        t.name.clone() + &trust.unwrap_or_default() + &title.unwrap_or_default()
    });
    let day = c.last_activity_at.to_string();
    let day = format!("{}/{}/{}", &day[8..10], &day[5..7], &day[..4]);
    json!({"id": c.id, "stage": c.stage, "badges": badges,
        "lines": [by + &about, format!("{} msg", c.message_count), day]})
}

async fn disputes(db: &Db) {
    let queue = admin_disputes(db, now()).await.unwrap();
    assert!(queue.open.iter().all(|c| c.status == "open"));
    assert!(queue.closed.iter().all(|c| c.status != "open"));
    let got = queue.open.iter().chain(&queue.closed).map(dispute_line);
    assert_eq!(got.collect::<Vec<_>>(), recorded("disputes"));
}

fn card(c: &PhotoCheck, teacher: bool) -> Value {
    let mut badges = Vec::new();
    badges.push(match (teacher, c.action.as_str()) {
        (false, "listing.photo.held") => "Listing held",
        (false, _) => "Removed from the listing",
        (true, "teacher.photo.ask") => "Asked to change",
        (true, _) => "Refused at upload",
    });
    badges.push(&c.reason);
    if c.still_held {
        badges.push("Still held");
    }
    if c.current && teacher {
        badges.push("Current photo");
    }
    if c.current && c.action == "listing.photo.stripped" {
        badges.push("Back on the listing");
    }
    if c.approved {
        badges.push("Approved");
    }
    let fallback = if teacher {
        "A teacher (no profile yet)"
    } else {
        "A listing (since removed)"
    };
    let name = c
        .name
        .as_deref()
        .filter(|n| !n.is_empty())
        .unwrap_or(fallback);
    let at = c.at.to_string();
    json!({
        "id": format!("{}:{}", c.subject_id, c.key),
        "name": name,
        "badges": badges,
        "date": format!("{} UTC", at[..16].replace('T', " ")),
        "button": !c.approved && (teacher || c.subject_exists),
    })
}

async fn photo_checks(db: &Db) {
    let listings = admin_listing_photo_checks(db, now()).await.unwrap();
    let got: Vec<Value> = listings.iter().map(|c| card(c, false)).collect();
    assert_eq!(got, recorded("listingCards"));
    let teachers = admin_teacher_photo_checks(db, now()).await.unwrap();
    let got: Vec<Value> = teachers.iter().map(|c| card(c, true)).collect();
    assert_eq!(got, recorded("teacherCards"));
}

async fn feedback_and_funnel(db: &Db) {
    let feedback = admin_feedback(db).await;
    assert_eq!(
        serde_json::to_value(feedback).unwrap(),
        json!(recorded("feedback"))
    );
    // Equal totals may come in either order in TypeScript.
    let by_total = |mut rows: Vec<Value>| {
        rows.sort_by_key(|r| (-r["total"].as_i64().unwrap(), text(&r["outcome"])));
        rows
    };
    let funnel = admin_publish_funnel(db).await.unwrap();
    let funnel = funnel
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert_eq!(by_total(funnel), by_total(recorded("funnel")));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn database_photos_feedback_and_content_match() {
    let _turn = TURN.lock().await;
    let db = seeded().await;
    content(&db).await;
    photo_checks(&db).await;
    feedback_and_funnel(&db).await;
    seed_more().await;
    let more = one("more");
    let feedback = admin_feedback(&db).await;
    assert_eq!(feedback.len(), 300);
    let feedback: Value = feedback.into_iter().map(|f| f.id).collect();
    assert_eq!(feedback, more["feedback"]);
    let ids = |cards: Vec<PhotoCheck>| -> Value {
        let id = |c: &PhotoCheck| format!("{}:{}", c.subject_id, c.key);
        cards.iter().map(id).collect()
    };
    let listings = admin_listing_photo_checks(&db, now()).await.unwrap();
    assert_eq!(ids(listings), more["listingCards"]);
    let teachers = admin_teacher_photo_checks(&db, now()).await.unwrap();
    assert_eq!(ids(teachers), more["teacherCards"]);
}

#[tokio::test]
#[ignore = "needs a throwaway database; waits for eno_messages::admin_reports (area:admin-ai-review#1)"]
async fn database_reports_and_disputes_match() {
    let _turn = TURN.lock().await;
    let db = seeded().await;
    reports(&db).await;
    disputes(&db).await;
    seed_more().await;
    let more = one("more");
    let ids = |cases: &[ModCase]| -> Value { cases.iter().map(|c| c.id.clone()).collect() };
    let queue = admin_reports(&db, now()).await.unwrap();
    assert_eq!((queue.cases.len(), queue.resolved.len()), (500, 60));
    assert_eq!(ids(&queue.cases), more["cases"]);
    assert_eq!(ids(&queue.resolved), more["resolved"]);
    let queue = admin_disputes(&db, now()).await.unwrap();
    assert_eq!(queue.closed.len(), 40);
    let got = queue.open.iter().chain(&queue.closed);
    let got: Value = got.map(|c| c.id.clone()).collect();
    assert_eq!(got, more["disputes"]);
}

fn scope(db: &Db) -> EditionScope {
    let edition = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("p8@example.test".to_owned()),
        _ => None,
    });
    EditionScope::new(db.clone(), &edition.unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn database_licence_tab_matches() {
    let _turn = TURN.lock().await;
    let db = seeded().await;
    let scope = scope(&db);
    #[allow(clippy::cast_precision_loss)]
    let now_ms = now().millis() as f64;
    let counts = licence_queue_counts(&db, &scope, now_ms).await.unwrap();
    assert_eq!(serde_json::to_value(counts).unwrap(), one("counts"));
    let tab = admin_licence_checks(&db, &scope, now()).await.unwrap();
    assert!(!tab.capped && !tab.window_open && !tab.desk_unresolved);
    assert_eq!(json!(tab.breach), one("counts")["breach"]);
    let mut got = serde_json::to_value(tab.sections).unwrap();
    let mut listed = Vec::new();
    for groups in got.as_object_mut().unwrap().values_mut() {
        for g in groups.as_array_mut().unwrap() {
            let g = g.as_object_mut().unwrap();
            let Some(Value::Array(rows)) = g.remove("rows") else {
                panic!("a group without rows")
            };
            let ids: Value = rows.iter().map(|r| r["id"].clone()).collect();
            g.insert("ids".to_owned(), ids);
            listed.extend(rows);
        }
    }
    assert_eq!(got, one("licence"));
    assert_eq!(listed, recorded("licenceRows"));

    seed_more().await;
    let more = one("more");
    let counts = licence_queue_counts(&db, &scope, now_ms).await.unwrap();
    assert_eq!(serde_json::to_value(counts).unwrap(), more["counts"]);
    let tab = admin_licence_checks(&db, &scope, now()).await.unwrap();
    assert_eq!(json!(tab.capped), more["capped"]);
    assert_eq!(json!(tab.breach), more["breach"]);
    let s = tab.sections;
    // Counted without the cap: more than the tab lists.
    assert!(s.breach.iter().map(|g| g.rows.len()).sum::<usize>() < tab.breach);
    let sections = [
        s.pending,
        s.missing,
        s.unpublished,
        s.live,
        s.grandfathered,
        s.breach,
    ];
    let rows = sections.iter().flatten().flat_map(|g| &g.rows);
    let ids: Value = rows.map(|r| r.id.clone()).collect();
    assert_eq!(ids, more["listed"]);
}

#[test]
fn every_licence_state_has_its_section() {
    for case in recorded("sections") {
        let state: LicenceState = serde_json::from_value(case["state"].clone()).unwrap();
        let got = licence_section_of(
            state,
            case["verified"].as_bool().unwrap(),
            case["status"].as_str().unwrap(),
        )
        .map(|s| format!("{s:?}").to_lowercase());
        assert_eq!(json!(got), case["section"], "{case}");
    }
}

#[test]
fn excerpts_and_first_pictures() {
    let cases = one("textCases");
    for c in cases["excerpt"].as_array().unwrap() {
        assert_eq!(json!(excerpt(c[0].as_str().unwrap())), c[1], "{}", c[0]);
    }
    for c in cases["image"].as_array().unwrap() {
        assert_eq!(json!(first_image(c[0].as_str().unwrap())), c[1], "{}", c[0]);
    }
}

/// Rows of known answers, so the ranking is held without a database too.
#[test]
fn the_most_urgent_case_comes_first() {
    let at = |hours: i64| DbTime::from_millis(now().millis() - hours * 3_600_000).unwrap();
    let row = |id: &str, severity: Option<&str>, hours: i64| ReportRow {
        id: id.to_owned(),
        reason: "scam".to_owned(),
        detail: None,
        severity: severity.map(str::to_owned),
        status: "open".to_owned(),
        created_at: at(hours),
        resolved_by: None,
        resolved_at: None,
        internal_note: None,
        appeal_note: None,
        appeal_images: None,
        appealed_at: None,
        seller_response: None,
        seller_responded_at: None,
        reporter_profile_id: None,
        listing_id: None,
        conversation_id: None,
        target_seller_id: None,
        target_profile_id: None,
        evidence_until: None,
        last_message_at: None,
        message_count: 0,
    };
    let mut appeal = row("appeal", Some("minor"), 1);
    appeal.appealed_at = Some(at(1));
    let rows = [
        row("screened", Some("severe"), 60),
        row("minor", Some("minor"), 1),
        row("new", None, 1),
        row("old", None, 49),
        row("pile 1", None, 1),
        row("pile 2", None, 2),
        row("pile 3", None, 3),
        appeal,
    ];
    let mut ctx = CaseContext::default();
    for r in &rows {
        let key = r.id.split(' ').next().unwrap().to_owned();
        ctx.target_key_by_report_id.insert(r.id.clone(), key);
    }
    ctx.pre_screened.insert("screened".to_owned());
    let got = rank_cases(&rows, &ctx, now());
    let got: Vec<_> = got.iter().map(|c| (c.id.as_str(), c.bucket)).collect();
    let want = [
        ("appeal", Bucket::Critical),
        ("pile 1", Bucket::Critical),
        ("pile 2", Bucket::Critical),
        ("pile 3", Bucket::Critical),
        ("old", Bucket::Standard),
        ("new", Bucket::Standard),
        ("minor", Bucket::Standard),
        // 3 * 0.6 + 1 = 2.8, which is high, and still the last.
        ("screened", Bucket::High),
    ];
    assert_eq!(got, want);
}

/// `credibility` is private in `reports-inbox.tsx`; the recorded cases run it through the ranking.
#[test]
fn a_reporter_weighs() {
    let mut r = Reporter {
        id: Uuid::nil(),
        name: String::new(),
        email: None,
        trust_score: 140,
        strikes: 1,
        seller_id: None,
    };
    assert!((credibility(Some(&r)) - 0.4).abs() < f64::EPSILON);
    r.strikes = 0;
    for (score, weight) in [(110, 1.4), (109, 1.2), (85, 1.2), (84, 1.0)] {
        r.trust_score = score;
        assert!((credibility(Some(&r)) - weight).abs() < f64::EPSILON);
    }
    assert!((credibility(None) - 0.6).abs() < f64::EPSILON);
}
