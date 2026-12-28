//! `w/shared-lib-14/oracle/db.ts` ran the TypeScript on the same rows: the answers, the pages, the pushes and the rows left must be equal.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::BTreeSet,
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use eno_base::trust_math::{ReportWindow, TierInputs};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::trust::{Cached, TrustInputs};

const HAND: &str = include_str!("../tests/fixtures/shared-lib-14-hand.jsonl");
const GATES: &str = include_str!("../tests/fixtures/shared-lib-14-gates.jsonl");
const CHANCE: &str = include_str!("../tests/fixtures/shared-lib-14-chance.jsonl");

static PAGES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
static PUSHES: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static PHOTOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// What somebody else does between the decision and the transaction.
static BETWEEN: Mutex<Option<String>> = Mutex::new(None);

fn held<T>(list: &Mutex<T>) -> MutexGuard<'_, T> {
    list.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What units `shared:lib#7`, `#26`, `#27`, `#43`, `shared:lib/compliance#2` and `shared:lib/core#3` have not written yet, with the answers
/// that the recording gave: a listing's id says them. ⚠️ Remove it and the `cfg` lines above the `use` lines when they have.
pub(super) mod stand_in {
    use super::*;

    pub async fn is_verified_catalogue_seller(
        _: &Db,
        _: &DeskScope,
        seller: &str,
    ) -> Result<bool, DbError> {
        Ok(seller == "s2")
    }

    pub async fn licence_blocked_ids(
        _: &Db,
        _: &EditionScope,
        ids: &[String],
        desk: Option<&[String]>,
    ) -> Result<HashSet<String>, LicenceError> {
        assert_eq!(desk, Some(&["s9".to_owned()][..]));
        Ok(ids
            .iter()
            .filter(|id| id.starts_with('v'))
            .cloned()
            .collect())
    }

    pub async fn partition_by_identity_gate(
        _: &Cx,
        ids: &[String],
        _: DbTime,
    ) -> Result<(Vec<String>, Vec<String>), DbError> {
        let between = held(&BETWEEN).clone();
        if let Some(sql) = between {
            let mut other = PgConnection::connect(&database()).await?;
            sqlx::raw_sql(AssertSqlSafe(sql))
                .execute(&mut other)
                .await?;
        }
        Ok(ids.iter().cloned().partition(|id| !id.starts_with('h')))
    }

    pub async fn settle_holds(_: &Cx, ids: &[String], _: Option<DbTime>) -> usize {
        ids.iter().filter(|id| id.starts_with("hr")).count()
    }

    pub fn photo_pass_soon(_: &Cx, ids: Vec<String>, lane: Lane) {
        assert!(matches!(lane, Lane::Sweep));
        held(&PHOTOS).extend(ids);
    }

    pub async fn send_push_to_profile(
        _: &Cx,
        to: Uuid,
        push: PushInput,
        delivery: &PushDelivery,
    ) -> Result<u32, DbError> {
        let plain = |text| match text {
            Some(PushText::Plain(text)) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!((push.badge, push.silent, push.ring), (None, None, None));
        assert_eq!(*delivery, PushDelivery::default());
        let words = words(&plain(Some(push.title)), &plain(push.body));
        held(&PUSHES).push(json!([to, words, push.url, push.tag]));
        Ok(1)
    }
}

/// `SHARED_LIB_14_DB="$(fleetdb shared-lib-14)"`: the owner of the throwaway database.
fn database() -> String {
    let url = std::env::var("SHARED_LIB_14_DB").unwrap();
    throwaway(&url);
    url
}

fn throwaway(url: &str) {
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
}

/// The notice and its language, by its text.
fn words(title: &str, body: &str) -> String {
    let raw: Value =
        serde_json::from_str(include_str!("../../../contract/enforcement-notices.json")).unwrap();
    let of = |(key, notice): (&String, &Value)| {
        let said = |lang: &&str| notice["title"][lang] == title && notice["body"][lang] == body;
        let lang = ["en", "vi"].into_iter().find(said)?;
        Some(format!("{key}.{lang}"))
    };
    raw.as_object().unwrap().iter().find_map(of).unwrap()
}

#[test]
fn every_notice_has_its_words() {
    assert_eq!(WORDS.len(), 12);
    for words in WORDS.values() {
        for text in [
            &words.title.en,
            &words.title.vi,
            &words.body.en,
            &words.body.vi,
        ] {
            assert!(!text.is_empty() && !text.contains("${"));
        }
    }
}

#[test]
fn a_shut_gate_as_the_routes_send_it() {
    let capped = GateError {
        error: "probation_listing_cap",
        limit: Some(30),
    };
    assert_eq!(json!(HELD).to_string(), r#"{"error":"account_held"}"#);
    assert_eq!(
        serde_json::to_string(&capped).unwrap(),
        r#"{"error":"probation_listing_cap","limit":30}"#
    );
}

/// "@1" is the account 1, "~60" a minute ago.
fn wide(v: &Value, start: i64) -> Value {
    match v {
        Value::String(text) => {
            let number = |sign| text.strip_prefix(sign)?.parse::<i64>().ok();
            if let Some(n) = number('@') {
                json!(format!("00000000-0000-4000-8000-{n:0>12}"))
            } else if let Some(s) = number('~') {
                json!(DbTime::from_millis(start - s * 1000).unwrap())
            } else {
                v.clone()
            }
        }
        Value::Array(items) => items.iter().map(|item| wide(item, start)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.clone(), wide(item, start)))
            .collect(),
        other => other.clone(),
    }
}

/// Back again; a moment in whole minutes.
fn narrow(v: &Value, start: i64) -> Value {
    match v {
        Value::String(text) => match moment(text) {
            Some(at) => json!(format!(
                "~{}m",
                ((start - at) as f64 / 60_000.0 + 0.5).floor() as i64
            )),
            None => {
                let pattern = regress::Regex::new("00000000-0000-4000-8000-0*([0-9]+)").unwrap();
                json!(pattern.replace_all(text, "@$1"))
            }
        },
        Value::Array(items) => items.iter().map(|item| narrow(item, start)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.clone(), narrow(item, start)))
            .collect(),
        other => other.clone(),
    }
}

fn moment(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if text.len() < 16 || bytes[4] != b'-' || bytes[10] != b'T' {
        return None;
    }
    let format = time::format_description::well_known::Rfc3339;
    let text = format!("{}Z", text.trim_end_matches('Z'));
    let at = time::OffsetDateTime::parse(&text, &format).ok()?;
    Some(DbTime::from(at).millis())
}

/// Next, which only writes down what it is asked to refresh.
fn next() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut read = Vec::new();
            let body: Value = loop {
                let mut piece = [0; 65536];
                let size = stream.read(&mut piece).unwrap();
                assert!(size > 0, "a request without an end");
                read.extend_from_slice(&piece[..size]);
                let text = String::from_utf8_lossy(&read);
                if let Some((_, body)) = text.split_once("\r\n\r\n")
                    && let Ok(body) = serde_json::from_str(body)
                {
                    break body;
                }
            };
            let paths = body["paths"].as_array().unwrap().iter();
            held(&PAGES).extend(paths.map(|path| path.as_str().unwrap().to_owned()));
            write!(
                stream,
                "HTTP/1.1 200 X\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
            )
            .unwrap();
        }
    });
    base
}

fn context(app: &str, next: &str) -> Cx {
    let config = DbConfig::new(app).unwrap().role_check(RoleCheck::Off);
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn text<'a>(args: &'a Value, name: &str) -> Option<&'a str> {
    args[name].as_str()
}

fn id(args: &Value) -> Uuid {
    text(args, "id").unwrap().parse().unwrap()
}

fn state(v: &Value) -> EnforcementState {
    serde_json::from_value(v.clone()).unwrap()
}

fn notice(args: &Value) -> Option<Notice> {
    serde_json::from_value(args["notice"].clone()).unwrap()
}

/// Only what the sync reads means anything.
fn breakdown(args: &Value) -> TrustBreakdown {
    let int = |v: &Value| i32::try_from(v.as_i64().unwrap()).unwrap();
    let count = |v: &Value| u32::try_from(v.as_u64().unwrap()).unwrap();
    let yes = |name: &str| args[name].as_bool().unwrap_or_default();
    let window = |v: &Value| ReportWindow {
        count: count(&v[0]),
        distinct_reporters: count(&v[1]),
        scams: count(&v[2]),
    };
    TrustBreakdown {
        score: int(&args["score"]),
        v: 0.0,
        q: 0.0,
        t: 0.0,
        c: args["C"].as_f64().unwrap(),
        m: 0.0,
        inputs: TrustInputs {
            tier: TierInputs {
                score: 0,
                transactions365: count(&args["tx"]),
                account_age_days: 0.0,
                distinct_buyer_reviews: 0,
                response_wilson: 0.0,
                reports90: window(&args["r90"]),
                reports180: ReportWindow::default(),
                has_scam_hold: yes("scam"),
            },
            phone_verified: false,
            kyc_verified: yes("kyc"),
            score_without_identity: 0,
            identity_worth: 10,
            verified_review_count: 0,
            scam_charges: Vec::new(),
            score_without_released_scams: 0,
            has_released_scam: yes("released"),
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
            score: 0,
            tier: "standard".to_owned(),
            identity_counted: false,
        },
    }
}

fn applied(done: Result<Applied, EnfError>) -> Value {
    match done {
        Ok(done) => json!([done.changed, done.parked]),
        Err(EnfError::Failed(_)) => json!({ "error": "db" }),
        Err(error) => json!({ "error": error.to_string() }),
    }
}

struct Run {
    admin: PgConnection,
    /// The login the calls use.
    app: String,
    next: String,
    head: Value,
}

impl Run {
    async fn sql(&mut self, sql: &str) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
        sql.execute(&mut self.admin).await.unwrap();
    }

    async fn put(&mut self, table: &str, given: &Value, start: i64) {
        let mut row = self.head["common"][table].as_object().unwrap().clone();
        if table == "Profile" {
            row.insert("unsubscribeToken".to_owned(), given["id"].clone());
        }
        row.extend(given.as_object().unwrap().clone());
        let columns: Vec<String> = row.keys().map(|key| format!(r#""{key}""#)).collect();
        let columns = columns.join(", ");
        sqlx::query(AssertSqlSafe(format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        )))
        .bind(wide(&Value::Object(row), start).to_string())
        .execute(&mut self.admin)
        .await
        .unwrap();
    }

    async fn left(&mut self, start: i64) -> Value {
        let mut left = json!({});
        for (table, sql) in self.head["left"].as_object().unwrap().clone() {
            let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
            let rows: Vec<String> = sqlx::query_scalar(sql)
                .fetch_all(&mut self.admin)
                .await
                .unwrap();
            let row = |row: &String| {
                let mut row = narrow(&serde_json::from_str(row).unwrap(), start);
                if table == "Notification" {
                    let cells = row.as_array_mut().unwrap();
                    let body = cells.remove(2);
                    cells[1] = json!(words(cells[1].as_str().unwrap(), body.as_str().unwrap()));
                }
                row
            };
            let mut rows: Vec<Value> = rows.iter().map(row).collect();
            if rows.len() > 100 {
                rows = vec![json!([rows.len()])];
            }
            if !rows.is_empty() {
                left[table] = in_order(rows);
            }
        }
        left
    }

    async fn action_id(&mut self, args: &Value) -> String {
        let id = text(args, "id").unwrap();
        let Some(n) = id.strip_prefix('$') else {
            return id.to_owned();
        };
        let newest: Option<String> = sqlx::query_scalar(
            r#"SELECT id FROM "EnforcementAction" WHERE "profileId" = $1::uuid AND status = 'active' ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
        )
        .bind(format!("00000000-0000-4000-8000-{n:0>12}"))
        .fetch_optional(&mut self.admin)
        .await
        .unwrap();
        newest.unwrap_or_else(|| "none".to_owned())
    }

    async fn answer(&mut self, cx: &Cx, op: &str, args: &Value) -> Value {
        match op {
            "apply" => {
                let at = |time: time::OffsetDateTime| DbTime::from(time).millis();
                let expires = text(args, "expires").map(|text| {
                    let format = time::format_description::well_known::Rfc3339;
                    at(time::OffsetDateTime::parse(text, &format).unwrap())
                });
                let next = EnforcementDecision {
                    state: state(&args["state"]),
                    reason: text(args, "reason").unwrap().to_owned(),
                    expires_at: expires,
                };
                let expect = args["expect"].as_array();
                let ctx = ApplyCtx {
                    decided_by: text(args, "by").unwrap(),
                    trigger_report_id: text(args, "report"),
                    admin_note: text(args, "note"),
                    expect: expect.map(|e| (state(&e[0]), e[1].as_str().map(str::to_owned))),
                    reinstates_floor: args["floor"] == true,
                    notice: notice(args),
                };
                applied(apply_enforcement(cx, id(args), &next, ctx).await)
            }
            "sync" => {
                let opts = SyncOpts {
                    persisted_score: args["persisted"]
                        .as_i64()
                        .map(|n| i32::try_from(n).unwrap()),
                    trigger_report_id: text(args, "report"),
                    notice: notice(args),
                };
                let done = sync_enforcement(cx, id(args), &breakdown(args), opts).await;
                json!([done.ok, done.parked])
            }
            "lift" => {
                let to = match text(args, "to").unwrap() {
                    "lifted" => LiftTo::Lifted,
                    _ => LiftTo::Overturned,
                };
                let id = self.action_id(args).await;
                applied(lift_action(cx, &id, to).await)
            }
            "expire" => json!(expire_enforcement(cx).await),
            "uphold" => {
                let id = self.action_id(args).await;
                json!(uphold_appeal(cx, &id).await)
            }
            "flag" => {
                let all = [
                    FlagReason::VelocityReview,
                    FlagReason::BanEvasionEmail,
                    FlagReason::DealDeclines,
                ];
                let named = |flag: &FlagReason| args["reason"] == flag.as_str();
                let reason = all.into_iter().find(named).unwrap();
                json!(flag_for_review(&cx.db, id(args), reason, args["once"] == true).await)
            }
            "dismiss" => json!(dismiss_flag(&cx.db, text(args, "id").unwrap()).await),
            "ban" => {
                check_ban_evasion(cx, id(args), text(args, "phone"), text(args, "email")).await;
                Value::Null
            }
            "forget" => {
                let ids = args["ids"].as_array().unwrap().iter().map(Value::as_str);
                let ids: Vec<Option<&str>> = ids.collect();
                match forget_pulled_listings(&cx.db, &ids).await {
                    Ok(gone) => json!(gone),
                    Err(error) => applied(Err(error)),
                }
            }
            "get" => json!(get_enforcement(&cx.db, id(args)).await.unwrap()),
            "gates" => {
                let scope = crate::compliance_identity_holds::edition_scope(cx).unwrap();
                let (db, desks, id) = (&cx.db, DeskScope::new(scope), id(args));
                let seller = text(args, "seller").unwrap();
                json!([
                    posting_gate(db, &desks, id, seller).await.unwrap(),
                    bulk_posting_budget(db, &desks, id, seller).await.unwrap(),
                    conversation_gate(db, id).await.unwrap(),
                    messaging_gate(db, id).await.unwrap(),
                ])
            }
            "sql" => {
                self.sql(text(args, "sql").unwrap()).await;
                Value::Null
            }
            "ask" => {
                let sql = AssertSqlSafe(text(args, "sql").unwrap().to_owned());
                let got: String = sqlx::query_scalar(sql)
                    .fetch_one(&mut self.admin)
                    .await
                    .unwrap();
                json!(got)
            }
            other => panic!("{other}"),
        }
    }

    async fn scenario(&mut self, case: &Value) {
        let clear = self.head["clear"].as_str().unwrap().to_owned();
        self.sql(&clear).await;
        let start = DbTime::now().millis();
        for row in case[0].as_array().unwrap() {
            self.put(row[0].as_str().unwrap(), &row[1], start).await;
        }
        let before = self.left(start).await;
        for (call, want) in case[1]
            .as_array()
            .unwrap()
            .iter()
            .zip(case[2].as_array().unwrap())
        {
            held(&PAGES).clear();
            held(&PUSHES).clear();
            held(&PHOTOS).clear();
            *held(&BETWEEN) = text(&call[1], "between").map(str::to_owned);
            let cx = context(&self.app, &self.next);
            let args = wide(&call[1], start);
            let got = self.answer(&cx, call[0].as_str().unwrap(), &args).await;
            // What goes on after the answer is waited for.
            assert!(cx.db.shutdown(Duration::from_secs(20)).await);
            let pages = held(&PAGES).iter().cloned().collect();
            let mut photos = held(&PHOTOS).clone();
            photos.sort();
            let pushes = json!(*held(&PUSHES));
            let got = json!([
                narrow(&got, start),
                short(pages),
                narrow(&pushes, start),
                short(photos)
            ]);
            assert_eq!(got, *want, "{call} of {case}");
        }
        let after = self.left(start).await;
        assert_eq!(changes(&before, &after), case[3], "{case}");
    }
}

fn in_order(mut rows: Vec<Value>) -> Value {
    rows.sort_by_key(Value::to_string);
    Value::Array(rows)
}

/// Of each table how many rows are gone, and the rows that are new or another now.
fn changes(before: &Value, after: &Value) -> Value {
    let mut out = json!({});
    for table in [
        "Profile",
        "Listing",
        "EnforcementAction",
        "BannedIdentity",
        "Notification",
    ] {
        let rows = |left: &Value| left[table].as_array().cloned().unwrap_or_default();
        let (was, is) = (rows(before), rows(after));
        let gone = was.iter().filter(|row| !is.contains(row)).count();
        let fresh: Vec<Value> = is.into_iter().filter(|row| !was.contains(row)).collect();
        if gone > 0 || !fresh.is_empty() {
            out[table] = std::iter::once(json!(gone)).chain(fresh).collect();
        }
    }
    out
}

fn short(list: Vec<String>) -> Value {
    if list.len() <= 100 {
        return json!(list);
    }
    json!([list.len().to_string(), list[0], list[list.len() - 1]])
}

/// The tests share one database and the stand-ins' lists.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn open() -> Run {
    let admin = database();
    let app = std::env::var("SHARED_LIB_14_APP").unwrap_or_else(|_| admin.clone());
    throwaway(&app);
    Run {
        admin: PgConnection::connect(&admin).await.unwrap(),
        app,
        next: next(),
        head: Value::Null,
    }
}

/// Two admins decide on the same account at the same moment. Somebody holds the account's row until both have decided and wait for it; then
/// one move is written and the other hears that it was not.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn of_two_moves_at_once_one_is_written() {
    let _one = DATABASE.lock().await;
    let mut run = open().await;
    run.head = json::parse(HAND.lines().next().unwrap()).unwrap();
    let clear = run.head["clear"].as_str().unwrap().to_owned();
    run.sql(&clear).await;
    *held(&BETWEEN) = None;
    let start = DbTime::now().millis();
    let account = json!({ "id": "@1", "email": "p1@example.test" });
    run.put("Profile", &account, start).await;
    let profile = id(&wide(&json!({ "id": "@1" }), start));

    let mut holder = PgConnection::connect(&database()).await.unwrap();
    let hold = r#"BEGIN; SELECT 1 FROM "Profile" FOR UPDATE"#;
    sqlx::raw_sql(hold).execute(&mut holder).await.unwrap();
    let moves = ["mod-1", "mod-2"].map(|by| {
        let cx = context(&run.app, &run.next);
        tokio::spawn(async move {
            let next = EnforcementDecision {
                state: EnforcementState::Throttled,
                reason: "admin_manual".to_owned(),
                expires_at: None,
            };
            let ctx = ApplyCtx {
                decided_by: by,
                trigger_report_id: None,
                admin_note: None,
                expect: None,
                reinstates_floor: false,
                notice: None,
            };
            let done = applied(apply_enforcement(&cx, profile, &next, ctx).await);
            assert!(cx.db.shutdown(Duration::from_secs(20)).await);
            done
        })
    });
    let mut waiting = 0;
    for _ in 0..100 {
        waiting = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&mut run.admin)
        .await
        .unwrap();
        if waiting == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(waiting, 2, "both have decided");
    sqlx::raw_sql("COMMIT").execute(&mut holder).await.unwrap();

    let mut done = Vec::new();
    for one in moves {
        done.push(one.await.unwrap());
    }
    let conflict = json!({ "error": EnfError::Conflict(profile).to_string() });
    assert_eq!(in_order(done), in_order(vec![json!([true, 0]), conflict]));
    let actions: Vec<String> = sqlx::query_scalar(r#"SELECT status FROM "EnforcementAction""#)
        .fetch_all(&mut run.admin)
        .await
        .unwrap();
    assert_eq!(actions, ["active"]);
}

/// `SHARED_LIB_14_APP`: the login of the service with the rights of `oracle/grants.patch` and no more. `SHARED_LIB_14_FULL`: the unpacked
/// `oracle/full/enforcement.jsonl.gz`, to run instead.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_as_typescript_on_the_same_rows() {
    let _one = DATABASE.lock().await;
    let recordings = std::env::var("SHARED_LIB_14_FULL").map_or_else(
        |_| [HAND, GATES, CHANCE].map(str::to_owned).to_vec(),
        |path| vec![std::fs::read_to_string(path).unwrap()],
    );
    let mut run = open().await;
    let mut cases = 0;
    for recording in recordings {
        let mut lines = recording.lines().map(|line| json::parse(line).unwrap());
        run.head = lines.next().unwrap();
        for sql in run.head["setup"].as_array().unwrap().clone() {
            run.sql(sql.as_str().unwrap()).await;
        }
        for case in lines {
            run.scenario(&case).await;
            cases += 1;
        }
    }
    run.sql(r#"DROP TRIGGER lib14_boom ON "Listing""#).await;
    eprintln!("{cases} scenarios");
    assert!(cases > 100);
}
