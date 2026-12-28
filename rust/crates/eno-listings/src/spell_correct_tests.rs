//! Expected values are TypeScript's: `w/shared-lib-54/oracle/pure.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};

use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// The brands of the recording: `(slug, normalized)`; `casio` has no live listing.
const BRANDS: [(&str, &str); 6] = [
    ("louis-vuitton", "louisvuitton"),
    ("samyang", "samyang"),
    ("casio", "casio"),
    ("dr-martens", "drmartens"),
    ("ab", "ab"),
    ("iphone", "iphone"),
];

fn live() -> Vec<String> {
    let live = BRANDS.iter().filter(|(slug, _)| *slug != "casio");
    live.map(|(_, name)| (*name).to_owned()).collect()
}

#[tokio::test]
async fn the_vocabulary_is_the_typescripts() {
    let cache = VocabCache::default();
    let vocab = cache.vocab(|| async { Ok(live()) }).await;
    let mut got: Vec<String> = vocab.iter().map(|(w, p)| format!("{w}:{p}")).collect();
    // `:` sorts after the digits, so by the word alone.
    got.sort_by(|a, b| a.split(':').next().cmp(&b.split(':').next()));
    let recorded: Vec<String> = include_str!("../tests/fixtures/shared-lib-54-vocab.jsonl")
        .lines()
        .flat_map(|line| serde_json::from_str::<Vec<String>>(line).unwrap())
        .collect();
    assert_eq!(got, recorded);
    assert_eq!(vocab["iphone"], 3);
    assert_eq!(vocab["samsung"], 3);
    assert!(vocab.contains_key("motorbike"));
    assert!(!vocab.contains_key("casio"));
}

#[tokio::test]
async fn queries_are_corrected_as_the_typescript_corrects_them() {
    let cache = VocabCache::default();
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-54-correct.jsonl").lines() {
        let (input, out): (String, Option<String>) = serde_json::from_str(line).unwrap();
        let got = correct_with(&cache, &input, || async { Ok(live()) }).await;
        assert_eq!(got, out, "{input:?}");
        n += 1;
    }
    assert!(n > 1200, "{n}");
}

#[test]
fn distances_and_ties_are_the_typescripts() {
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let (mut ties, mut distances) = (0, 0);
    for line in include_str!("../tests/fixtures/shared-lib-54-tokens.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if c[0] == "d" {
            let max = usize::try_from(c[3].as_u64().unwrap()).unwrap();
            let got = osa_distance(&text(&c[1]), &text(&c[2]), max);
            assert_eq!(got as u64, c[4].as_u64().unwrap(), "{c}");
            distances += 1;
        } else {
            let vocab: Vec<(String, u8)> = serde_json::from_value(c[1].clone()).unwrap();
            let tokens: Vec<String> = serde_json::from_value(c[2].clone()).unwrap();
            let out: Option<Vec<String>> = serde_json::from_value(c[3].clone()).unwrap();
            // A Map keeps the last value of a repeated key, as `collect` does.
            assert_eq!(
                correct_tokens(&tokens, &vocab.into_iter().collect()),
                out,
                "{c}"
            );
            ties += 1;
        }
    }
    assert_eq!((ties, distances), (400, 900));
}

#[tokio::test]
async fn the_brands_are_read_once_in_ten_minutes_and_a_failure_is_not_kept() {
    let cache = VocabCache::default();
    let reads = AtomicUsize::new(0);
    let counted = &reads;
    let ask = |fail: bool| {
        cache.vocab(move || async move {
            counted.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            if fail {
                Err("down".to_owned())
            } else {
                Ok(vec!["zzzbrand".to_owned()])
            }
        })
    };
    let failed = ask(true).await;
    assert!(!failed.contains_key("zzzbrand") && failed.contains_key("iphone"));
    let (a, b) = tokio::join!(ask(false), ask(false));
    assert!(a.contains_key("zzzbrand") && Arc::ptr_eq(&a, &b));
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    // No paused clock (the crate has no `tokio/test-util`): the entry is made older by hand.
    let age = |by: Duration| {
        let mut held = cache.held();
        let kept = held.as_mut().unwrap();
        kept.at = kept.at.checked_sub(by).unwrap();
    };
    age(VOCAB_TTL - Duration::from_secs(60));
    ask(false).await;
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    age(Duration::from_secs(60));
    ask(false).await;
    assert_eq!(reads.load(Ordering::SeqCst), 3);
}

/// No candidate, no read.
#[tokio::test]
async fn a_query_without_a_candidate_reads_nothing() {
    let cache = VocabCache::default();
    for raw in ["", "  ", "s24", "iphnoe,", "cũ", "second hand", "abc"] {
        let got = correct_with(
            &cache,
            raw,
            move || async move { panic!("read for {raw:?}") },
        )
        .await;
        assert_eq!(got, None, "{raw:?}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_active_brands_with_live_listings_are_read() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut seed = String::new();
    for (i, (slug, name)) in BRANDS.iter().enumerate() {
        let status = if *slug == "ab" { "hidden" } else { "active" };
        seed.push_str(&format!(
            r#"INSERT INTO "Brand" (id, slug, name, normalized, status) VALUES ('b{i}', '{slug}', 'n', '{name}', '{status}') ON CONFLICT DO NOTHING;"#
        ));
    }
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let slugs = ["louis-vuitton", "ab", "samyang", "none"].map(str::to_owned);
    let mut got = brand_names(&db, slugs.to_vec()).await.unwrap();
    got.sort();
    assert_eq!(got, ["louisvuitton", "samyang"]);
    assert!(brand_names(&db, Vec::new()).await.unwrap().is_empty());
}

/// A route can await the correction. Never run: it has to compile.
#[allow(dead_code)]
fn a_correction_can_be_sent_between_threads(db: &Db, live: &LiveBrands, cache: &VocabCache) {
    fn send<T: Send>(_: T) {}
    send(correct_query(db, live, cache, "x"));
}
