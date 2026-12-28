//! Expected values are what src/lib/mt-job.ts answered (`oracle/record.ts`, `oracle/db.ts`).
//!
//! What calls `eno_base::detect_lang` (shared:lib#9) is ignored until that is written; it was run with
//! stand-ins that replay the TypeScript (`oracle/stand-in/`). `MT_CASES=oracle/full/cases.jsonl` replays the whole recording.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
};

use eno_base::edition::EditionConfig;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{Connection, PgConnection},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn lang(v: &Value) -> Lang {
    Lang::from_code(s(v)).unwrap()
}

fn numbers(v: &Value) -> f64 {
    s(v).parse().unwrap()
}

fn same_number(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

fn run(rules: &Rules, case: &Value) {
    let (f, a, o) = (s(&case["f"]), &case["a"], &case["o"]);
    let got: Value = match f {
        "refusal" => json!(refusal(s(&a[0]), Some(&a[1]), lang(&a[2]))),
        "adds" => {
            let target = a[2].as_str().map(|_| lang(&a[2]));
            json!(rules.adds_to_its_source(s(&a[0]), s(&a[1]), target))
        }
        "targets" => json!(targets_for(
            s(&a[0]),
            a[1].as_bool().unwrap(),
            a[2].as_bool().unwrap()
        )),
        "translatable" => json!(rules.translatable(s(&a[0]))),
        "nameLike" => json!(rules.name_like(s(&a[0]))),
        "english" => json!(rules.english_with_vietnamese_names(s(&a[0]))),
        "amounts" => {
            let got = rules.amounts_of(s(&a[0]), None);
            let want = o.as_array().unwrap();
            assert_eq!(got.len(), want.len(), "{case}");
            for (g, w) in got.iter().zip(want) {
                assert!(same_number(g.value, numbers(&w[0])), "{case}: {}", g.value);
                assert_eq!(g.digits, s(&w[1]), "{case}");
                let parts = w[2].as_array().unwrap();
                assert!(
                    g.parts.len() == parts.len()
                        && g.parts
                            .iter()
                            .zip(parts)
                            .all(|(g, w)| same_number(*g, numbers(w))),
                    "{case}: {:?}",
                    g.parts
                );
            }
            return;
        }
        "share" => {
            let got = rules.script_share(s(&a[0]), lang(&a[1]));
            assert!(same_number(got, numbers(o)), "{case}: {got}");
            return;
        }
        "copies" => {
            let (src, out) = (s(&a[0]), s(&a[1]));
            json!([
                rules.copies_every_word(src, out),
                rules.copied_everyday_run(src, out),
                rules.without_copied_names(src, out),
                rules.without_copied_codes(src, out)
            ])
        }
        "hash" => {
            let hash = mt_hash(s(&a[0]));
            let id = mt_row_id(&hash, s(&a[1]));
            json!([hash, id])
        }
        "auth" => json!(mt_job_authorized(a[0].as_str(), s(&a[1]))),
        "token" => json!(mt_job_token(|name| {
            assert_eq!(name, "MT_JOB_TOKEN");
            a[0].as_str().map(str::to_owned)
        })),
        "tidied" => json!(tidied(s(&a[0]), lang(&a[1]))),
        _ => panic!("unknown function {f}"),
    };
    assert_eq!(&got, o, "{case}");
}

/// Runs the cases `keep` accepts; returns how many of each function.
fn replay(text: &str, keep: impl Fn(&Value) -> bool) -> BTreeMap<String, usize> {
    let rules = RULES.as_ref().expect("rust/contract/mt-job.json loads");
    let mut done = BTreeMap::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        if keep(&case) {
            run(rules, &case);
            *done.entry(s(&case["f"]).to_owned()).or_default() += 1;
        }
    }
    done
}

#[test]
fn as_typescript_without_the_unported_neighbours() {
    let done = replay(
        include_str!("../../tests/fixtures/mt-job-live.jsonl"),
        |_| true,
    );
    assert!(done.values().sum::<usize>() >= 300, "{done:?}");
}

#[test]
fn as_typescript_with_the_neighbours() {
    let done = replay(
        include_str!("../../tests/fixtures/mt-job-waiting.jsonl"),
        |_| true,
    );
    assert!(done.values().sum::<usize>() >= 300, "{done:?}");
}

#[test]
#[ignore = "needs the full recording"]
fn the_full_recording() {
    let path = std::env::var("MT_CASES").expect("MT_CASES");
    let text = std::fs::read_to_string(path).unwrap();
    let done = replay(&text, |_| true);
    println!("{done:?}");
}

/// Decision 28: the day's 12,000 texts, and text made to be slow at 10,000 characters with translations of 30,000. `oracle/time.ts` is the
/// same for the TypeScript. Only languages that `mt_job_words` has no part in.
#[test]
#[ignore = "a measurement, with --release; waits for shared:lib#9"]
fn how_long_the_checks_take() {
    let rules = RULES.as_ref().unwrap();
    let texts: Vec<String> = include_str!("../../tests/fixtures/mt-job-waiting.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|c| c["f"] == "refusal")
        .map(|c| s(&c["a"][0]).repeat(4))
        .collect();
    let all: Vec<String> = (0..12_000)
        .map(|i| format!("{} {i}", texts[i % texts.len()]))
        .collect();
    let start = Instant::now();
    let mut pairs = 0;
    for text in all.iter().filter(|t| rules.translatable(t)) {
        std::hint::black_box(mt_hash(text));
        pairs += rules.targets_for(text, false, true).len();
    }
    println!("12000 texts, {pairs} pairs: {:?}", start.elapsed());
    let pieces = [
        "1.",
        "1,",
        "1 ",
        "1 triệu ",
        "+84 ",
        "0901 ",
        "$1 ",
        "visa ",
        "Visa hành ",
        "hành trình ",
        "Ab ",
        "Ab-",
        "a",
        "A",
        " ",
        "\u{3000}",
        "０",
        "@a ",
        "zalo ",
        "https://",
        "a.b",
        "아",
        "ệ ",
        "thẻ tạm ",
        "- ",
        "\n",
        "1 tr",
        "(",
        "e\u{301}",
        "九",
    ];
    for piece in pieces {
        let of = |n: usize| piece.repeat(n / utf16_len(piece));
        let (src, out) = (of(10_000), of(30_000));
        let mut worst = Duration::ZERO;
        for lang in ["ko", "ja", "ru", "th", "fr", "en", "vi"] {
            let lang = Lang::from_code(lang).unwrap();
            for value in [src.clone(), out.clone(), format!("{out}x")] {
                let start = Instant::now();
                std::hint::black_box(rules.refusal(&src, &value, lang));
                worst = worst.max(start.elapsed());
            }
        }
        println!("{piece:?}: {worst:?}");
    }
}

#[test]
fn only_a_string_is_a_translation() {
    for value in [
        None,
        Some(&Value::Null),
        Some(&json!(7)),
        Some(&json!(["x"])),
    ] {
        assert_eq!(refusal("Sofa", value, Lang::Fr), Some("not text"));
    }
}

#[test]
fn rows_the_job_may_write_over() {
    for (id, may) in [
        (format!("c{}", "a1".repeat(12)), true),
        (format!("c{}", "a".repeat(23)), false),
        (format!("c{}", "A".repeat(24)), false),
        ("gemma1_x".to_owned(), true),
        ("gemma1x".to_owned(), false),
        ("haiku1_x".to_owned(), true),
        ("mtfix1113_x".to_owned(), false),
        ("fix_by_hand_1".to_owned(), false),
    ] {
        assert_eq!(redone(&id), may, "{id}");
    }
}

/// Next's purge address on this machine; keeps the bodies.
async fn next() -> (Bridge, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = String::new();
            while !got.ends_with("]}") {
                let mut piece = [0; 65536];
                let Ok(size @ 1..) = stream.read(&mut piece).await else {
                    break;
                };
                got.push_str(std::str::from_utf8(&piece[..size]).unwrap());
            }
            kept.lock().unwrap().push(got);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                .await;
        }
    });
    let bridge = Bridge::new(&base, "0123456789abcdef0123456789abcdef").unwrap();
    (bridge, asked)
}

/// `MT_JOB_DB="$(fleetdb area-mt-2)"`; the tables it uses are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn todo_and_write_leave_what_typescript_leaves() {
    let url = std::env::var("MT_JOB_DB").expect("MT_JOB_DB");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let config = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@x.example".to_owned()),
        _ => None,
    })
    .unwrap();
    let (bridge, asked) = next().await;
    let job = MtJob::new(db.clone(), bridge, EditionScope::new(db.clone(), &config));
    let mut seen: HashSet<String> = HashSet::new();
    let (mut todos, mut writes) = (0, 0);
    for line in include_str!("../../tests/fixtures/mt-job-db.jsonl")
        .lines()
        .filter(|l| !l.is_empty())
    {
        let step: Value = serde_json::from_str(line).unwrap();
        if let Some(sql) = step["sql"].as_str() {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
                .execute(&mut admin)
                .await
                .unwrap();
        } else if step["age"].is_number() {
            let mut cache = job.cache();
            let (at, _) = cache.as_mut().unwrap();
            *at = at.checked_sub(Duration::from_secs(61)).unwrap();
        } else if let Some(want) = step.get("todo") {
            let got = job.todo().await.unwrap();
            let mut got = serde_json::to_value(got).unwrap();
            for source in got["sources"].as_array_mut().unwrap() {
                let targets: Vec<&str> = source["targets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(s)
                    .collect();
                source["targets"] = json!(targets.join(" "));
            }
            assert_eq!(&got, want, "todo {todos}");
            todos += 1;
        } else {
            let pages_before = asked.lock().unwrap().len();
            let got = job.write(step["write"].as_array().unwrap()).await.unwrap();
            let out = &step["out"];
            assert_eq!(json!(got.written), out["written"], "write {writes}");
            assert_eq!(json!(got.listing_ids), out["listingIds"], "write {writes}");
            // TypeScript reads the rows it must keep in no order; Rust reads them by id, so these compare as a set.
            let by_key = |v: Value| {
                let mut all = v.as_array().unwrap().clone();
                let first = all
                    .iter()
                    .position(|r| r["why"] == "a hand-written translation is kept")
                    .unwrap_or(all.len());
                all[first..].sort_by_key(Value::to_string);
                all
            };
            assert_eq!(
                by_key(json!(got.rejected)),
                by_key(out["rejected"].clone()),
                "write {writes}"
            );
            let rows: Vec<(String, String, String, String)> = sqlx::query_as(
                r#"SELECT id, hash, target, value FROM "Translation" ORDER BY hash COLLATE "C", target COLLATE "C""#,
            )
            .fetch_all(&mut admin)
            .await
            .unwrap();
            let tags: Vec<String> =
                sqlx::query_scalar(r#"SELECT tag FROM next_cache_tag ORDER BY tag COLLATE "C""#)
                    .fetch_all(&mut admin)
                    .await
                    .unwrap();
            let left = &step["left"];
            assert_eq!(json!(rows.len()), left["count"], "write {writes}");
            assert_eq!(json!(tags.len()), left["tagCount"], "write {writes}");
            let fresh: Vec<Value> = rows
                .into_iter()
                .map(|r| json!([r.0, r.1, r.2, r.3]))
                .filter(|r| seen.insert(r.to_string()))
                .collect();
            assert_eq!(json!(fresh), left["rows"], "write {writes}");
            let fresh: Vec<Value> = tags
                .into_iter()
                .map(Value::from)
                .filter(|t| seen.insert(t.to_string()))
                .collect();
            assert_eq!(json!(fresh), left["tags"], "write {writes}");
            // Every page written to is purged, once, after the commit.
            let asked = asked.lock().unwrap();
            assert_eq!(asked.len() - pages_before, usize::from(got.written > 0));
            if got.written > 0 {
                let body = asked.last().unwrap();
                for id in &got.listing_ids {
                    assert!(body.contains(&format!("\"/listings/{id}\"")), "{body}");
                }
            }
            writes += 1;
        }
    }
    assert!(todos == 3 && writes == 7, "{todos} {writes}");
}
