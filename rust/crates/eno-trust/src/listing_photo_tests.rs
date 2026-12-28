//! `oracle/photos.ts` ran the TypeScript on these rows: the answers and the rows left must be equal. The model, the picture library, the
//! storage and the parts of the publish that are other units' answer here as they did there.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

use axum::body::Bytes;
use eno_ai::claude_first::{
    Ai, AiEnv, CallOpts, Effort, GeminiApi, GeminiError, GenRequest, GenResponse,
};
use eno_ai::gemini::GeminiClients;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_fetch::storage::Storage;
use eno_photos::{PhotoError, Photos};
use futures_util::stream::BoxStream;

use super::*;
use crate::ai_guard::charge_account_photo_check;
use crate::listing_photo_queue::enqueue_photo_checks as queue_from_a_script;
use crate::listing_photo_refusal::{Screened, assert_no_refused_photos, photo_refusals_for};
use crate::listing_photo_verdict::{
    PhotoTools, clear_photo_content, photo_clearances, tools_of, verdict_with,
};

const P1: &str = "00000000-0000-4000-8000-000000000001";
const ADMIN: &str = "admin@example.test";

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(owned)
        .collect()
}

/// `{"$ago": seconds}` as a moment, wherever it stands.
fn real(value: &Value, start: i64) -> Value {
    if let Some(ago) = value.get("$ago").and_then(Value::as_f64) {
        return json!(js_compat::date::to_iso_string(start as f64 - ago * 1000.0));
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

/// A moment as minutes from the start, a day in a name as `DAY`, names in order, every number a float: as `plain` of the recording.
fn plain(value: &Value, start: i64) -> Value {
    match value {
        Value::String(text) => match (moment(text), text.rsplit_once(':')) {
            (Some(at), _) => {
                let minutes = ((at - start) as f64 / 60_000.0 + 0.5).floor();
                json!(format!("T{minutes}"))
            }
            (None, Some((name, day))) if day.len() == 10 && day.starts_with("20") => {
                json!(format!("{name}:DAY"))
            }
            _ => value.clone(),
        },
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(|item| plain(item, start)).collect(),
        Value::Object(map) => {
            let names: BTreeMap<&String, &Value> = map.iter().collect();
            let item = |(k, v): (&String, &Value)| (k.clone(), plain(v, start));
            names.into_iter().map(item).collect()
        }
        other => other.clone(),
    }
}

fn moment(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if text.len() < 16 || bytes.get(4) != Some(&b'-') || bytes.get(10) != Some(&b'T') {
        return None;
    }
    let format = time::format_description::well_known::Rfc3339;
    let read = |text: &str| time::OffsetDateTime::parse(text, &format).ok();
    let at = read(text).or_else(|| read(&format!("{text}Z")))?;
    Some(DbTime::from(at).millis())
}

const CLEAR: [&str; 10] = [
    "Report",
    "Listing",
    "Notification",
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
        let sql = format!(r#"DELETE FROM "{table}""#);
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
    let sql = "TRUNCATE compliance_audit";
    sqlx::query(sql).execute(&mut *admin).await.unwrap();
    for row in rows.as_array().unwrap() {
        let (table, row) = (row[0].as_str().unwrap(), real(&row[1], start));
        let names = row.as_object().unwrap().keys();
        let columns = names
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
        );
        let done = sqlx::query(AssertSqlSafe(sql)).bind(row.to_string());
        done.execute(&mut *admin).await.unwrap();
    }
}

async fn left(admin: &mut PgConnection, table: &str, start: i64) -> Vec<String> {
    let sql = format!(r#"SELECT to_jsonb(t)::text FROM "{table}" t"#);
    let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(admin)
        .await
        .unwrap();
    let one = |row: &String| {
        let mut row = plain(&serde_json::from_str(row).unwrap(), start);
        if table == "Listing" {
            let kept = [
                "id",
                "images",
                "status",
                "verified",
                "identityHold",
                "verificationNotes",
                "updatedAt",
            ];
            return json!(kept.map(|column| row[column].clone())).to_string();
        }
        row.as_object_mut()
            .unwrap()
            .retain(|column, _| match column.as_str() {
                "id" => matches!(table, "kv_store"),
                "rowHash" | "prevHash" => false,
                _ => true,
            });
        row.to_string()
    };
    let mut rows: Vec<String> = rows.iter().map(one).collect();
    rows.sort();
    rows
}

/// What was asked of the models and of the storage, and what each says.
#[derive(Default)]
struct Outside {
    script: Mutex<Value>,
    files: Mutex<Value>,
    asked: Mutex<Vec<String>>,
}

struct Model(Arc<Outside>);

fn no(message: &str) -> GeminiError {
    GeminiError {
        name: "Error".into(),
        status: None,
        message: message.into(),
    }
}

impl GeminiApi for Model {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            self.0.asked.lock().unwrap().push(req.model.clone());
            let says = self.0.script.lock().unwrap()[&req.model].clone();
            tokio::time::sleep(Duration::from_millis(says["ms"].as_u64().unwrap_or(0))).await;
            let text = match says.as_str() {
                Some("junk") => "no json".to_owned(),
                Some(_) => return Err(no("model")),
                None => says["facts"].to_string(),
            };
            Ok(GenResponse {
                text,
                ..GenResponse::default()
            })
        })
    }
    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        Box::pin(async { Err(no("not asked")) })
    }
    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async { Err(no("not asked")) })
    }
}

struct Tools(Option<Ai>);

impl PhotoTools for Tools {
    fn ai(&self) -> Option<Ai> {
        self.0.clone()
    }
    fn for_check<'a>(&'a self, photo: &'a [u8]) -> BoxFuture<'a, Result<Vec<u8>, PhotoError>> {
        Box::pin(async move {
            if photo == b"broken" {
                Err(PhotoError::refused("not a picture"))
            } else if photo == b"no place" {
                Err(PhotoError::Unavailable("no free place".to_owned()))
            } else {
                Ok(photo.to_vec())
            }
        })
    }
}

/// A storage on this machine with the files of the scenario.
fn storage(outside: Arc<Outside>) -> Storage {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut byte) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let Some((_, key)) = head
                .split(' ')
                .nth(1)
                .and_then(|path| path.split_once("/object/listings/"))
            else {
                continue;
            };
            outside.asked.lock().unwrap().push(format!("file {key}"));
            let file = outside.files.lock().unwrap().get(key).and_then(owned);
            let (status, body) =
                file.map_or(("404 Not Found", "{}".to_owned()), |file| ("200 OK", file));
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    Storage::new("http://127.0.0.1:9", Some(&at), "a-login-of-the-test").unwrap()
}

/// The verdicts of a scenario by the name of the photo. The first question is when somebody else changes the row.
struct Said {
    verdicts: Value,
    during: Mutex<Vec<String>>,
    judged: Mutex<Vec<String>>,
}

impl Judge for Said {
    fn judge<'a>(&'a self, ctx: &'a Cx, key: String, o: VerdictOptions) -> BoxFuture<'a, Verdict> {
        let confirm = match o.confirm {
            Some(Confirm::After) => json!("after"),
            Some(Confirm::Both) => json!("both"),
            other => json!(format!("{other:?}")),
        };
        let asked = json!([key, o.lane.as_str(), o.flyer_rule, o.listing_id, confirm]);
        self.judged.lock().unwrap().push(asked.to_string());
        let changes = std::mem::take(&mut *self.during.lock().unwrap());
        let said = &self.verdicts[&key];
        let refused = |rule| Verdict::Refused {
            rule,
            confirmed: said["confirmed"] == true,
            sha: None,
        };
        let verdict = match (said.as_str(), said["rule"].as_str()) {
            (Some("budget"), _) => Verdict::Budget,
            (_, Some("ok")) => Verdict::Ok {
                sha: None,
                overridden: false,
            },
            (_, Some("flyer")) => refused(Refused::Flyer),
            (_, Some("contact")) => refused(Refused::Contact),
            _ => Verdict::Unavailable,
        };
        Box::pin(async move {
            for sql in changes {
                sqlx::query(AssertSqlSafe(sql))
                    .execute(ctx.db.one_write())
                    .await
                    .unwrap();
            }
            verdict
        })
    }
}

struct RunMay(Value);

impl MayWrite for RunMay {
    fn may_write<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a PhotoPlan,
    ) -> BoxFuture<'a, Result<bool, Error>> {
        Box::pin(async { self.0.as_bool().ok_or_else(|| Error::Other("may".into())) })
    }
}

fn lane_of(value: &Value) -> PhotoCheckLane {
    let wanted = value.as_str().unwrap_or("pass");
    PhotoCheckLane::ALL
        .into_iter()
        .find(|lane| lane.as_str() == wanted)
        .unwrap()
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

async fn verdict(cx: &Cx, outside: &Arc<Outside>, a: &Value) -> Value {
    let (src, o) = (&a["src"], &a["o"]);
    *outside.script.lock().unwrap() = a["script"].clone();
    *outside.files.lock().unwrap() = a["files"].clone();
    outside.asked.lock().unwrap().clear();
    let source = Source {
        sha: owned(&src["sha"]),
        key: owned(&src["key"]),
        bytes: src["bytes"]
            .as_str()
            .map(|bytes| Bytes::copy_from_slice(bytes.as_bytes())),
    };
    let options = VerdictOptions {
        listing_id: owned(&o["listingId"]),
        cache_only: o["cacheOnly"] == true,
        deadline: o["deadlineMs"].as_u64().map(Duration::from_millis),
        charge_account: (o["account"] == true).then(|| P1.to_owned()),
        confirm: match o["confirm"].as_str() {
            Some("after") => Some(Confirm::After),
            Some("parallel") => Some(Confirm::Parallel),
            Some("both") => Some(Confirm::Both),
            _ => None,
        },
        ..VerdictOptions::new(lane_of(&o["lane"]), o["flyerRule"] == true)
    };
    let ai = (a["noAi"] != true).then(|| Ai {
        claude: None,
        gemini: Some(Arc::new(Model(outside.clone()))),
        model: "none",
        unasked: Effort::Medium,
    });
    let late = options.deadline.is_some_and(|deadline| !deadline.is_zero());
    let said = verdict_with(cx, Arc::new(Tools(ai)), source, options).await;
    if late {
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    let mut asked = outside.asked.lock().unwrap().clone();
    asked.sort();
    json!([verdict_of(said), asked])
}

async fn answer(cx: &Cx, outside: &Arc<Outside>, op: &str, a: &Value) -> Value {
    let db = &cx.db;
    match op {
        "lane" => {
            let day = js_compat::date::to_iso_string(DbTime::now().millis() as f64).unwrap();
            let key = format!(
                "ai-global-listing-photos-{}:{}",
                lane_of(&a["lane"]).as_str(),
                &day[..10]
            );
            db.kv()
                .set(&key, &a["n"], Some(Duration::from_secs(1000)))
                .await
                .unwrap();
            Value::Null
        }
        "spend" => {
            for _ in 0..40 {
                charge_account_photo_check(db, P1).await;
            }
            Value::Null
        }
        "verdict" => verdict(cx, outside, a).await,
        "clear" => {
            let rules: Vec<Refused> = serde_json::from_value(a["rules"].clone()).unwrap();
            let cleared = photo_clearances(db, a["key"].as_str().unwrap(), &rules).await;
            let said = cleared
                .iter()
                .map(|c| json!({ "key": c.key, "sha": c.sha, "rule": c.rule }));
            let said: Vec<Value> = said.collect();
            json!([said, clear_photo_content(db, &cleared, ADMIN).await])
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
            let refused = refused
                .iter()
                .map(|r| json!({ "url": r.url, "rule": r.rule }));
            let refused: Vec<Value> = refused.collect();
            let said = match assert_no_refused_photos(cx, &images, &screened).await {
                Ok(()) => Value::Null,
                Err(blocked) => json!([blocked.code, blocked.detail]),
            };
            json!([refused, said])
        }
        "pass" => {
            let may = a
                .get("may")
                .map(|may| Arc::new(RunMay(may.clone())) as Arc<dyn MayWrite>);
            let options = PhotoPassOptions {
                dry_run: a["dry"].as_bool(),
                allow: texts(&a["allow"]).into_iter().collect(),
                may_write: may,
            };
            let judge = Said {
                verdicts: a["verdicts"].clone(),
                during: Mutex::new(texts(&a["during"])),
                judged: Mutex::default(),
            };
            let id = a["id"].as_str().unwrap();
            let done = pass_with(cx, &judge, id, lane_of(&a["lane"]), &options).await;
            let mut judged = judge.judged.into_inner().unwrap();
            judged.sort();
            json!([done, judged])
        }
        "restore" => {
            let clearance = |c: &Value| PhotoClearance {
                key: owned(&c["key"]).unwrap(),
                sha: owned(&c["sha"]).unwrap(),
                rule: serde_json::from_value(c["rule"].clone()).unwrap(),
            };
            let clearances: Vec<_> = a["clearances"]
                .as_array()
                .unwrap()
                .iter()
                .map(clearance)
                .collect();
            let (id, keys) = (a["id"].as_str().unwrap(), texts(&a["keys"]));
            json!(
                restore_stripped_photos(cx, id, &keys, ADMIN, &clearances)
                    .await
                    .unwrap()
            )
        }
        "queue" => json!(queue_from_a_script(db, &texts(&a["ids"])).await),
        _ => panic!("{op}"),
    }
}

/// The recorded lines that differ, `[]` when none does.
async fn differences(name: &str, kept: &str) -> Vec<String> {
    let url = std::env::var("ENO_SHARED_LIB_28_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_28_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let outside = Arc::new(Outside::default());
    let mut cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: Some(storage(outside.clone())),
        config: Arc::new(Config::default()),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut wrong = Vec::new();
    let mut count = 0;
    for (at, line) in full.as_deref().unwrap_or(kept).lines().enumerate() {
        let case: Value = js_json::parse(line).unwrap();
        let start = DbTime::now().millis();
        seed(&mut admin, &case["seed"], start).await;
        crate::listing_photo_desk::forget().await;
        let calls = case["calls"].as_array().unwrap().iter();
        for (call, want) in calls.zip(case["out"].as_array().unwrap()) {
            let (op, a) = (call[0].as_str().unwrap(), &call[1]);
            let live = a["live"].as_str().unwrap_or("1");
            let settings = [
                ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9"),
                ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
                ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
                ("PHOTO_RULES_WRITE", live),
            ];
            cx.config = Arc::new(Config::new(
                settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
            ));
            let got = plain(&answer(&cx, &outside, op, a).await, start);
            let want = plain(want, start);
            count += 1;
            if got != want {
                wrong.push(format!("line {at} {op} {a}\n   got {got}\n  want {want}"));
            }
        }
        for (table, want) in case["left"].as_object().unwrap() {
            let want = texts(want).into_iter();
            let mut want: Vec<String> = want
                .map(|row| plain(&serde_json::from_str(&row).unwrap(), start).to_string())
                .collect();
            want.sort();
            let got: Vec<String> = left(&mut admin, table, start).await;
            if got != want {
                wrong.push(format!(
                    "line {at} left in {table} after {}\n   got {got:?}\n  want {want:?}",
                    case["calls"]
                ));
            }
        }
    }
    assert!(count > 10, "{count}");
    println!("{name}: {count} calls, {} differ", wrong.len());
    wrong
}

/// `ENO_SHARED_LIB_28_DB="$(fleetdb shared-lib-28)"`: a throwaway database with the site's tables, which are emptied. One test, because all
/// parts use the same tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let mut wrong = differences(
        "verdict",
        include_str!("../tests/fixtures/shared-lib-28-verdict.jsonl"),
    )
    .await;
    wrong.extend(
        differences(
            "pass",
            include_str!("../tests/fixtures/shared-lib-28-pass.jsonl"),
        )
        .await,
    );
    wrong.extend(
        differences(
            "rest",
            include_str!("../tests/fixtures/shared-lib-28-rest.jsonl"),
        )
        .await,
    );
    let first = wrong
        .iter()
        .take(12)
        .map(|w| w.chars().take(1800).collect::<String>());
    assert!(
        wrong.is_empty(),
        "{} differ: {:#?}",
        wrong.len(),
        first.collect::<Vec<_>>()
    );
}

const OK: PhotoVerdict = PhotoVerdict::Ok;
const BAD: PhotoVerdict = PhotoVerdict::Bad(Refused::Flyer);
const DUNNO: PhotoVerdict = PhotoVerdict::Unknown { budget: false };

/// The table of `listing-photo-pass.test.ts`.
#[test]
fn plans_as_typescript() {
    for (verdicts, held, want) in [
        (&[OK, OK][..], false, "{}"),
        (&[OK, OK], true, r#"{"release":true}"#),
        (&[], true, "{}"),
        (&[BAD, BAD], false, r#"{"hold":true}"#),
        (&[BAD], true, "{}"),
        (&[BAD, OK, BAD], false, r#"{"strip":[0,2]}"#),
        (&[OK, BAD], true, r#"{"strip":[1],"release":true}"#),
        (&[OK, DUNNO], true, r#"{"pending":true}"#),
        (&[BAD, DUNNO], false, r#"{"pending":true}"#),
        (&[BAD, OK, DUNNO], true, r#"{"strip":[0],"pending":true}"#),
    ] {
        let plan = plan_photo_pass(verdicts, held);
        assert_eq!(serde_json::to_string(&plan).unwrap(), want);
    }
}

/// None of the texts a seller reads is missing.
#[test]
fn the_bells_have_their_texts() {
    let bells = &TEXTS.as_ref().unwrap().bells;
    for bell in [&bells.held, &bells.stripped, &bells.released] {
        for text in [&bell.title, &bell.body] {
            assert!(text.for_locale(Some("vi")) != text.for_locale(None));
            assert!(text.for_locale(Some("VI")) == text.for_locale(None));
        }
    }
}

/// What the site itself uses, with a login for the models.
fn tools_of_the_site(photos: Option<Photos>) -> Arc<dyn PhotoTools> {
    let settings = [("GEMINI_API_KEY".to_owned(), "a-key-of-the-test".to_owned())];
    let clients = GeminiClients::new(AiEnv::new(Arc::new(Config::new(settings))));
    assert!(clients.get_gemini().is_some(), "the settings give a client");
    tools_of(&clients, photos)
}

/// A white picture of 1 x 1.
fn picture() -> Vec<u8> {
    let gif = "R0lGODlhAQABAIAAAP///wAAACwAAAAAAQABAAACAkQBADs=";
    js_compat::base64::decode_lenient(gif)
}

/// A model is offered only by tools that can prepare a photo for it: otherwise each check costs the account one of its 40 an hour, for nothing.
#[tokio::test]
async fn no_model_without_the_photo_process() {
    let tools = tools_of_the_site(None);
    let prepared = tools.for_check(&picture()).await;
    assert!(tools.ai().is_none() && prepared.is_err(), "{prepared:?}");
}

/// What the pass makes of a listing whose photo nobody could look at.
#[test]
fn a_photo_nobody_could_prepare_leaves_its_listing_as_it_is() {
    let unknown = PhotoVerdict::Unknown { budget: false };
    for held in [true, false] {
        for photos in [vec![unknown], vec![PhotoVerdict::Ok, unknown]] {
            let plan = plan_photo_pass(&photos, held);
            assert_eq!(plan.pending, Some(true));
            assert_eq!((plan.hold, plan.release, plan.strip), (None, None, None));
        }
    }
}

/// Runs in the `photo` job of rust.yml, which has the program.
#[tokio::test]
async fn the_site_can_read_a_new_photo() {
    if std::env::var_os("ENO_PHOTO_HELPER").is_none() {
        eprintln!("ENO_PHOTO_HELPER is not set: nothing was tested");
        return;
    }
    let tools = tools_of_the_site(Some(Photos::installed().unwrap()));
    let jpeg = tools.for_check(&picture()).await.unwrap();
    assert!(jpeg.starts_with(&[0xff, 0xd8, 0xff]));
    assert!(tools.ai().is_some());
}

/// Neither a good nor a bad photo is made of one that the photo process had no place for, whoever asks; and no verdict is kept.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_photo_without_a_place_has_no_verdict() {
    let url = std::env::var("ENO_SHARED_LIB_28_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    seed(&mut admin, &json!([]), 0).await;
    let ai = Ai {
        claude: None,
        gemini: Some(Arc::new(Model(Arc::default()))),
        model: "none",
        unasked: Effort::Medium,
    };
    for lane in PhotoCheckLane::ALL {
        for confirm in [Confirm::After, Confirm::Parallel, Confirm::Both] {
            let source = Source {
                bytes: Some(Bytes::from_static(b"no place")),
                ..Source::default()
            };
            let options = VerdictOptions {
                confirm: Some(confirm),
                ..VerdictOptions::new(lane, true)
            };
            let tools = Arc::new(Tools(Some(ai.clone())));
            let said = verdict_with(&cx, tools, source, options).await;
            assert_eq!(said, Verdict::Unavailable, "{lane:?} {confirm:?}");
        }
    }
    let kept = left(&mut admin, "kv_store", 0).await;
    assert!(kept.is_empty(), "{kept:?}");
}

/// The same with the rows: the account has paid nothing after the check of a photo nobody has read.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_account_pays_only_for_reads() {
    let url = std::env::var("ENO_SHARED_LIB_28_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    seed(&mut admin, &json!([]), 0).await;
    let source = Source {
        bytes: Some(picture().into()),
        ..Source::default()
    };
    let options = VerdictOptions {
        confirm: Some(Confirm::Parallel),
        charge_account: Some(P1.to_owned()),
        ..VerdictOptions::new(PhotoCheckLane::ALL[0], true)
    };
    let said = verdict_with(&cx, tools_of_the_site(None), source, options).await;
    assert_eq!(said, Verdict::Unavailable);
    let paid = left(&mut admin, "rl_window", 0).await;
    assert!(paid.is_empty(), "{paid:?}");
}
