//! `publish.rs` against `publish.ts`: the fixtures are recorded by `oracle/db.ts` of this unit.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use serde_json::{Map, json};

use super::*;
use crate::photo_check::Jpeg;
use crate::photo_check::tests::{Asked, client, serve};

/// The calls the TypeScript recording took instead of running.
static CALLS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn record(call: Value) {
    CALLS.lock().unwrap().push(call);
}

/// The neighbours below are the real ones.
static REAL: AtomicBool = AtomicBool::new(false);

fn real() -> bool {
    REAL.load(Ordering::Relaxed)
}

/// The same mocks as `oracle/db.ts`: they only note the call.
pub(super) mod neighbours {
    use eno_core::cx::{Cx, Error};
    use eno_db::{DbTime, Tx};
    use eno_trust::storage_tombstones::{self as tombstones, TombstoneReason, TombstoneRef};
    use serde_json::{Value, json};

    use super::{real, record};

    pub async fn write_tombstones(
        cx: &Cx,
        tx: &mut Tx<'_>,
        refs: &[TombstoneRef],
        reason: &TombstoneReason,
        now: DbTime,
        options: &Value,
    ) -> Result<f64, Error> {
        if real() {
            return tombstones::write_tombstones(cx, tx, refs, reason, now, options).await;
        }
        record(json!(["tombstones", reason, refs]));
        Ok(0.0)
    }

    pub async fn clear_tombstones(cx: &Cx, refs: &[TombstoneRef]) -> Result<f64, Error> {
        if real() {
            return tombstones::clear_tombstones(cx, refs).await;
        }
        record(json!(["clearTombstones", refs]));
        Ok(0.0)
    }

    pub async fn revalidate_teacher_pages(_: &Cx, id: Option<&str>, districts: &[Option<String>]) {
        let named: Vec<&String> = districts
            .iter()
            .flatten()
            .filter(|d| !d.is_empty())
            .collect();
        record(json!(["revalidate", id, named]));
    }

    pub async fn delete_listing_core(cx: &Cx, id: &str) -> Result<Value, Error> {
        if real() {
            return eno_listings::listings::delete_listing_core(cx, id).await;
        }
        record(json!(["deleteListing", id]));
        Ok(Value::Null)
    }
}

struct NoPixels;

impl Pixels for NoPixels {
    async fn for_check(&self, _: &[u8]) -> Result<Jpeg, eno_photos::PhotoError> {
        Err(eno_photos::PhotoError::refused("no pixels in this test"))
    }
}

// ── The exported pure rules ──────────────────────────────────────────────────────────────────────────────────────

const PURE: &str = include_str!("../tests/fixtures/publish_pure.jsonl");

fn time(v: &Value) -> Option<DbTime> {
    v.as_str()
        .and_then(|s| DbTime::from_millis(js_compat::date::parse(s).unwrap() as i64))
}

fn opt_in_of(v: &Value) -> Option<OptIn> {
    v.as_object().map(|o| OptIn {
        on: o["on"] == true,
        at: time(&o["at"]),
        version: o["version"].as_str().map(str::to_owned),
        withdrawn_at: time(&o["withdrawnAt"]),
    })
}

#[test]
fn the_pure_rules_as_typescript() {
    let now = time(&json!("2027-03-04T05:06:07.008Z")).unwrap();
    let old = time(&json!("2020-01-01T00:00:00.000Z")).unwrap();
    let mut body = Map::new();
    let mut seen = HashMap::new();
    for line in PURE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = case[0].as_str().unwrap().to_owned();
        match kind.as_str() {
            "body" => body = case[1].as_object().unwrap().clone(),
            "optin" => {
                let got = opt_in_writes(case[1] == true, opt_in_of(&case[2]).as_ref(), now);
                assert_eq!(Some(got), opt_in_of(&case[3]), "{line}");
            }
            "part" => {
                let part = match cover_part_of(&case[1]) {
                    CoverPart::None => "none",
                    CoverPart::All => "all",
                    CoverPart::Partial => "partial",
                };
                assert_eq!(case[2], part, "{line}");
                assert_eq!(case[3], is_legacy_cover_body(&case[1]), "{line}");
            }
            "cover" => {
                let mut input = body.clone();
                input.extend(case[1].as_object().unwrap().clone());
                let t = normalize_teacher_input(&Value::Object(input));
                let stored = case[2].as_array().map(|s| StoredCover {
                    cover_open: s[0] == true,
                    cover_slots: vec!["mon-am".to_owned(), "mon-eve".to_owned()],
                    cover_areas: vec!["ha-noi".to_owned()],
                    cover_rate_vnd: Some(300_000),
                    cover_consent_at: Some(old),
                    cover_consent_version: s[1].as_str().map(str::to_owned),
                    cover_confirmed_at: Some(old),
                    cover_withdrawn_at: None,
                });
                let got = cover_writes(&t, stored.as_ref(), now, case[3] == true);
                let want = &case[4];
                let want = CoverColumns {
                    cover_open: want["coverOpen"] == true,
                    cover_slots: serde_json::from_value(want["coverSlots"].clone()).unwrap(),
                    cover_areas: serde_json::from_value(want["coverAreas"].clone()).unwrap(),
                    cover_rate_vnd: want["coverRateVnd"].as_f64(),
                    cover_confirmed_at: time(&want["coverConfirmedAt"]),
                    cover_consent_at: time(&want["coverConsentAt"]),
                    cover_consent_version: want["coverConsentVersion"].as_str().map(str::to_owned),
                    cover_withdrawn_at: time(&want["coverWithdrawnAt"]),
                };
                assert_eq!(got, want, "{line}");
            }
            other => panic!("unknown case {other}"),
        }
        *seen.entry(kind).or_insert(0) += 1;
    }
    assert_eq!((seen["optin"], seen["part"], seen["cover"]), (26, 10, 70));
}

#[test]
fn the_rules_typescript_does_not_export() {
    let of = |v: Value| opt_in_defaults_of(&json!({ "optInDefaults": v }));
    let both = |reported, match_email, staff_call| OptInDefaults {
        reported,
        match_email,
        staff_call,
    };
    for none in [Value::Null, json!(1), json!("x"), json!(true)] {
        assert_eq!(of(none), both(false, true, true));
    }
    assert_eq!(
        of(json!({ "matchEmail": false, "staffCall": 0 })),
        both(true, false, true)
    );
    assert_eq!(of(json!([])), both(true, true, true));
    for (raw, hidden) in [
        (json!(true), true),
        (json!("true"), false),
        (json!(1), false),
    ] {
        assert_eq!(
            hidden_at_publish(&json!({ "identityMarkHidden": raw })),
            hidden
        );
    }
    let token = "11111111-1111-4111-8111-111111111111";
    assert_eq!(cv_upload_of(&json!({ "cvUpload": token })), Some(token));
    for (raw, unnamed) in [
        (json!({}), false),
        (json!({ "cvUpload": null }), false),
        (json!({ "cvUpload": "abc" }), true),
    ] {
        assert_eq!(cv_upload_unnamed(&raw), unnamed);
    }
    let at = DbTime::from_millis(1_600_000_000_123);
    assert!(same_stamp(None, None) && same_stamp(Some("2020-09-13T12:26:40.123Z"), at));
    assert!(same_stamp(Some("2020-09-13T19:26:40.123+07:00"), at));
    assert!(
        !same_stamp(None, at) && !same_stamp(Some("junk"), at) && !same_stamp(Some("junk"), None)
    );
}

// ── The whole writer on a throwaway database ─────────────────────────────────────────────────────────────────────

const TABLES: [(&str, &str); 9] = [
    ("Profile", "id"),
    ("Seller", r#""ownerId""#),
    ("Listing", r#""createdAt", id"#),
    ("TeacherProfile", r#""profileId""#),
    ("TeacherPrivate", r#""teacherProfileId""#),
    ("TeacherDraft", r#""profileId""#),
    ("StorageTombstone", r#"bucket, "notBefore""#),
    ("TeacherVideoShare", "id"),
    ("identity_verifications", "id"),
];

async fn dump(admin: &mut PgConnection) -> Map<String, Value> {
    let mut out = Map::new();
    for (table, order) in TABLES {
        let sql = format!(r#"SELECT to_jsonb(x)::text FROM "{table}" x ORDER BY {order}"#);
        out.insert(table.to_owned(), rows(admin, sql).await);
    }
    let audit = r#"SELECT to_jsonb(x)::text FROM (SELECT "actorType", "actorId", action, "subjectType", "subjectId", detail
                   FROM compliance_audit ORDER BY id) x"#;
    out.insert("audit".to_owned(), rows(admin, audit.to_owned()).await);
    out
}

async fn rows(admin: &mut PgConnection, sql: String) -> Value {
    let found: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(admin)
        .await
        .unwrap();
    found
        .iter()
        .map(|r| serde_json::from_str::<Value>(r).unwrap())
        .collect()
}

/// Where a name drawn in this run begins: `{uuid}.mp4` or `{millis}-{hex}.mp4`. The recording's own clips are `17000000000…`.
fn random_name(s: &str) -> Option<usize> {
    let from = s.rfind('/').map_or(0, |slash| slash + 1);
    let stem = s[from..].strip_suffix(".mp4")?;
    let drawn = Uuid::parse_str(stem).is_ok()
        || stem.split_once('-').is_some_and(|(millis, hex)| {
            millis.len() == 13 && !millis.starts_with("17000000000") && hex.len() == 8
        });
    drawn.then_some(from)
}

/// One side of the comparison: its ids by order of appearance, and its last rows to say whether a time moved.
#[derive(Clone, Default)]
struct Side {
    ids: HashMap<String, usize>,
    last: Value,
}

fn is_time(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T'
}

impl Side {
    fn walk(&mut self, v: &Value, before: Option<&Value>, key: &str) -> Value {
        match v {
            Value::String(s) if is_time(s) => match before {
                Some(b) if b == v => json!("<kept>"),
                _ => json!("<new>"),
            },
            // A copy's destination: each side draws its own name.
            Value::String(s) if random_name(s).is_some() => {
                json!(format!("{}<name>", &s[..random_name(s).unwrap()]))
            }
            Value::String(s)
                if s.len() == 25
                    && s.starts_with('c')
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) =>
            {
                let next = self.ids.len();
                json!(format!(
                    "<id {}>",
                    self.ids.entry(s.clone()).or_insert(next)
                ))
            }
            Value::Number(n) if key == "rankScore" => {
                json!((n.as_f64().unwrap() * 100.0).round())
            }
            // TypeScript and jsonb write a whole float without its point.
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .map(|(i, x)| self.walk(x, before.and_then(|b| b.get(i)), key))
                .collect(),
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, x)| (k.clone(), self.walk(x, before.and_then(|b| b.get(k)), k)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn rows(&mut self, now: Value) -> Value {
        let before = std::mem::take(&mut self.last);
        let out = self.walk(&now, Some(&before), "");
        self.last = now;
        out
    }
}

fn failure(e: SaveError) -> Value {
    match e {
        SaveError::Validation(errors) => {
            let entries: Vec<Value> = errors.0.iter().map(|(k, c)| json!([k, c])).collect();
            json!(["invalid_teacher_profile", entries])
        }
        SaveError::ProfileChanged => json!(["profile_changed", null]),
        SaveError::NoticeChanged(notice) => json!(["notice_changed", notice]),
        SaveError::CoverConflict => json!(["cover_changed", null]),
        SaveError::VideoConflict => json!(["video_changed", null]),
        SaveError::VideoStore => json!(["video_store_failed", null]),
        SaveError::PhotoCheckUnavailable(why) => {
            json!([format!("photo_check_unavailable:{why}"), null])
        }
        SaveError::NoGoal => json!(["no_teaching_goal", null]),
        SaveError::IdentityMarkConflict => json!(["identity_mark_changed", null]),
        SaveError::Blocked(b) => json!([b.code.as_str(), [b.code.as_str(), b.detail]]),
        other => json!([format!("{other:?}"), null]),
    }
}

/// What the steps name by a word: the profile, its cover's stamp, the stamps of its mark, the version of its video.
struct Known {
    tp: String,
    stamp: String,
    stamps: Value,
    ver: i32,
}

impl Known {
    fn fill(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => match s.as_str() {
                "$tp" => json!(self.tp),
                "$stamp" => json!(self.stamp),
                "$stamps" => self.stamps.clone(),
                "$ver" => json!(self.ver),
                _ => v.clone(),
            },
            Value::Array(a) => a.iter().map(|x| self.fill(x)).collect(),
            Value::Object(o) => o.iter().map(|(k, x)| (k.clone(), self.fill(x))).collect(),
            other => other.clone(),
        }
    }
}

fn uuid(v: &Value) -> Uuid {
    Uuid::parse_str(v.as_str().unwrap()).unwrap()
}

/// A line holds the tables that changed; `{ set: [[row, columns]] }` when only columns did.
fn follow(recorded: &mut Map<String, Value>, changed: &Value) {
    for (table, value) in changed.as_object().unwrap() {
        let Some(sets) = value.get("set") else {
            recorded.insert(table.clone(), value.clone());
            continue;
        };
        for set in sets.as_array().unwrap() {
            let row = usize::try_from(set[0].as_u64().unwrap()).unwrap();
            for (column, value) in set[1].as_object().unwrap() {
                recorded[table][row][column] = value.clone();
            }
        }
    }
}

type Files = Arc<Mutex<HashMap<String, Value>>>;

/// The storage of `oracle/db.ts`: a file's text is a JSON string.
fn storage(files: &Files) -> String {
    let files = Arc::clone(files);
    serve(move |asked: Asked| {
        let mut files = files.lock().unwrap();
        let line = asked.line.trim_end_matches(" http/1.1");
        let (method, path) = line.split_once(" /storage/v1/object/").unwrap();
        let says = |status, body: Value| (0, status, body.to_string().into_bytes());
        match method {
            "get" => match files.get(path) {
                Some(text) => (0, 200, text.to_string().into_bytes()),
                None => says(
                    400,
                    json!({ "statusCode": "404", "message": "Object not found" }),
                ),
            },
            "delete" => {
                // The server says which files were there.
                let mut gone = asked.body["prefixes"].as_array().unwrap().clone();
                gone.retain(|name| {
                    let name = format!("{path}/{}", name.as_str().unwrap());
                    files.remove(&name).is_some()
                });
                let gone: Value = gone.iter().map(|name| json!({ "name": name })).collect();
                says(200, gone)
            }
            _ if asked.body.as_str().unwrap().contains("refuse") => {
                says(500, json!({ "statusCode": "500", "message": "x" }))
            }
            _ => {
                files.insert(path.to_owned(), asked.body);
                says(200, json!({ "Key": "k", "Id": "i" }))
            }
        }
    })
}

/// The mocks and the rows are those of one test at a time.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Every step of a recording of `oracle/db.ts` on a throwaway database: the answer, the calls, the rows and the files left. With
/// `with_files` the storage, the verdicts on photos and the neighbours are real. How many steps.
/// `TEACHERS_9_DB="$(fleetdb shared-lib_teachers-9)"`.
async fn replay(recording: &[&str], with_files: bool) -> usize {
    let _one = ONE.lock().await;
    REAL.store(with_files, Ordering::Relaxed);
    let url = std::env::var("TEACHERS_9_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let files = Files::default();
    let host = with_files.then(|| storage(&files));
    let ai = host.as_ref().map(|host| client(host));
    let shown = host.as_deref().unwrap_or("https://st.example.test");
    let cx = Cx {
        db,
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: host
            .as_ref()
            .map(|host| Storage::new(host, Some(host), "a-login-for-files").unwrap()),
        config: Arc::new(eno_core::cx::Config::new([(
            "NEXT_PUBLIC_SUPABASE_URL".to_owned(),
            shown.to_owned(),
        )])),
    };
    let after = AfterSave {
        moderate: Arc::new(|_| record(json!(["moderate"]))),
        warm: Arc::new(|texts| record(json!(["warm", texts]))),
    };

    let recording = recording.concat().replace("{host}", shown);
    let mut lines = recording.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    for statement in head["seed"].as_array().unwrap() {
        run_sql(&mut admin, statement).await;
    }

    let mut known = Known {
        tp: String::new(),
        stamp: "0|||".to_owned(),
        stamps: Value::Null,
        ver: 0,
    };
    let mut recorded = Map::new();
    let (mut ts, mut rs) = (Side::default(), Side::default());
    let mut n = 0;
    for text in lines {
        let line: Value = serde_json::from_str(text).unwrap();
        let op = line["op"].as_str().unwrap();
        let args = known.fill(&line["args"]);
        n += 1;
        CALLS.lock().unwrap().clear();
        let out: Result<Value, SaveError> = match op {
            "save" => {
                let who = Account {
                    id: uuid(&args[0]["id"]),
                    email: args[0]["email"].as_str().map(str::to_owned),
                };
                let expect = match args[2].get("expect") {
                    None => Expect::Unchecked,
                    Some(Value::Null) => Expect::CreateOnly,
                    Some(id) => Expect::Profile(id.as_str().unwrap().to_owned()),
                };
                let onboard = args[2].get("onboard").map(|o| Onboard {
                    tos_accepted_at: None,
                    tos_version: o["data"]["tosVersion"].as_str().map(str::to_owned),
                    name_if_none: o["nameIfNone"] == true,
                });
                let ai = ai.as_ref();
                let saving = save_teacher_profile(
                    &cx, ai, &NoPixels, &after, &who, &args[1], expect, onboard,
                );
                saving.await.map(|saved| {
                    known.tp.clone_from(&saved.teacher_profile_id);
                    json!(saved)
                })
            }
            "cover" => save_teacher_cover(&cx, uuid(&args[0]), &args[1])
                .await
                .map(|c| json!(c)),
            "mark" => {
                let req = MarkRequest {
                    on: args[1]["on"] == true,
                    base: serde_json::from_value(args[1]["base"].clone()).unwrap(),
                };
                let saving = save_teacher_identity_mark(&cx, uuid(&args[0]), req);
                saving.await.map(|m| {
                    if let Some(m) = &m {
                        known.stamps = json!(m.stamps);
                    }
                    json!(m)
                })
            }
            "video" => {
                let (base, expect) = (args[1].as_f64(), args[2].as_str().unwrap());
                delete_teacher_video(&cx, uuid(&args[0]), base, expect)
                    .await
                    .map(|v| json!(v))
            }
            "status" => {
                let status = if args[1] == "live" {
                    TeacherStatus::Live
                } else {
                    TeacherStatus::Hidden
                };
                set_teacher_status(&cx, uuid(&args[0]), status)
                    .await
                    .map(|b| json!(b))
            }
            "delete" => delete_teacher_profile(&cx, uuid(&args[0]))
                .await
                .map(|b| json!(b)),
            "sql" => {
                run_sql(&mut admin, &args[0]).await;
                Ok(Value::Null)
            }
            "file" => {
                let text = serde_json::from_str(args[1].as_str().unwrap()).unwrap();
                let name = args[0].as_str().unwrap().to_owned();
                files.lock().unwrap().insert(name, text);
                Ok(Value::Null)
            }
            other => panic!("unknown op {other}"),
        };
        match out {
            Ok(value) => {
                assert_eq!(line.get("error"), None, "step {n} {op}: TypeScript refused");
                let want = ts.walk(&line["out"], None, "");
                assert_eq!(rs.walk(&value, None, ""), want, "step {n} {op}");
            }
            Err(e) => assert_eq!(failure(e), line["error"], "step {n} {op}"),
        }

        let of_line = line["calls"].as_array().unwrap().iter();
        let mut wanted: Vec<Value> = of_line.filter(|c| c[0] != "path").cloned().collect();
        follow(&mut recorded, &line["db"]);
        let want_db = ts.rows(Value::Object(recorded.clone()));
        // The work after the answer: 60 ms for what should not come, 10 s for what should.
        let (mut calls, mut got_db);
        let mut left = 100;
        loop {
            tokio::time::sleep(Duration::from_millis(60)).await;
            calls = CALLS.lock().unwrap().clone();
            let mut now = dump(&mut admin).await;
            if with_files {
                now.insert("files".to_owned(), listed(&files));
            }
            // On a copy: the ids and the last rows are kept only once.
            let mut side = rs.clone();
            got_db = side.rows(Value::Object(now));
            left -= 1;
            if left == 0 || (got_db == want_db && calls.len() == wanted.len()) {
                rs = side;
                break;
            }
        }
        for (table, want) in want_db.as_object().unwrap() {
            assert_eq!(&got_db[table], want, "step {n} {op}: {table}");
        }
        if with_files {
            // Bun ran what comes after the answer last.
            wanted.sort_by_key(ToString::to_string);
            calls.sort_by_key(ToString::to_string);
        }
        // The same calls; their ids are each side's own.
        let calls = rs.walk(&Value::Array(calls), None, "");
        let wanted = ts.walk(&Value::Array(wanted), None, "");
        assert_eq!(calls, wanted, "step {n} {op}: calls");

        let cover: Option<CoverRow> = sqlx::query_as(
            r#"SELECT "coverOpen", "coverSlots", "coverAreas", "coverRateVnd", "videoVersion" FROM "TeacherProfile" WHERE "profileId" = $1"#,
        )
        .bind(Uuid::from_u128(0x4000_8000_0000_0000_0001))
        .fetch_optional(&mut admin)
        .await
        .unwrap();
        if let Some((open, slots, areas, rate, ver)) = cover {
            known.stamp = cover_stamp(open, &slots, &areas, rate);
            known.ver = ver;
        }
    }
    n
}

type CoverRow = (bool, Vec<String>, Vec<String>, Option<i32>, i32);

async fn run_sql(admin: &mut PgConnection, sql: &Value) {
    let sql = sql.as_str().unwrap().to_owned();
    let ran = sqlx::raw_sql(AssertSqlSafe(sql)).execute(admin).await;
    ran.unwrap();
}

/// By their texts: no two files have the same.
fn listed(files: &Files) -> Value {
    let files = files.lock().unwrap();
    let mut files: Vec<_> = files
        .iter()
        .map(|(path, text)| json!([text.to_string(), path]))
        .collect();
    files.sort_by_key(|file| file[0].to_string());
    Value::Array(files)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_writer_as_typescript() {
    let main = [
        include_str!("../tests/fixtures/publish_main_1.jsonl"),
        include_str!("../tests/fixtures/publish_main_2.jsonl"),
    ];
    assert_eq!(replay(&main, false).await, 74);
}

/// Who loses a private video, the tick on the card, the Zalo number when cover goes off, rows as older versions left them.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn grants_the_tick_and_older_rows_as_typescript() {
    let more = [
        include_str!("../tests/fixtures/publish_more_1.jsonl"),
        include_str!("../tests/fixtures/publish_more_2.jsonl"),
        include_str!("../tests/fixtures/publish_more_3.jsonl"),
    ];
    assert_eq!(replay(&more, false).await, 121);
}

/// The log's lines go to the stderr of the process, so the test starts itself again and reads their names there.
async fn with_the_log(name: &str, recording: &str) -> Option<usize> {
    const CHILD: &str = "ENO_TEACHERS_9_CHILD";
    if std::env::var(CHILD).is_ok_and(|child| child == name) {
        return Some(replay(&[recording], true).await);
    }
    let _one = ONE.lock().await;
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            &format!("publish::tests::{name}"),
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, name)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&child.stderr);
    let said = String::from_utf8_lossy(&child.stdout);
    assert!(said.contains("1 passed"), "{said}{log}");
    let lines = |text: &str| -> Vec<Value> {
        let lines = text.lines().filter(|l| l.starts_with('{'));
        lines.map(|l| serde_json::from_str(l).unwrap()).collect()
    };
    let named = lines(&log).into_iter().map(|line| line["op"].clone());
    let named: Vec<Value> = named.collect();
    let recorded = lines(recording).into_iter().skip(1);
    let recorded: Vec<Value> = recorded
        .flat_map(|line| line["ops"].as_array().unwrap().clone())
        .collect();
    assert_eq!(named, recorded);
    None
}

/// Videos between the two stores and the photo's verdict, on a storage server of this test.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn videos_and_photos_as_typescript() {
    let files = include_str!("../tests/fixtures/publish_files_1.jsonl");
    let steps = with_the_log("videos_and_photos_as_typescript", files).await;
    assert!(steps.is_none_or(|n| n == 37));
}

/// With the real `delete_listing_core`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_whole_delete_as_typescript() {
    let delete = include_str!("../tests/fixtures/publish_delete_1.jsonl");
    let steps = with_the_log("a_whole_delete_as_typescript", delete).await;
    assert!(steps.is_none_or(|n| n == 11));
}
