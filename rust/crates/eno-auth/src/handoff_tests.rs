#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::collections::HashMap;

use eno_db::sqlx::PgConnection;
use serde_json::json;

use super::*;
use crate::facebook_connect::tests::{
    ONE_AT_A_TIME, Step, cases, config, config_of, database, read_rows, run_sql, threw,
};

#[test]
fn names_hashes_and_pairs_are_those_of_typescript() {
    let names = [
        "isNonce",
        "nonceHash",
        "browserCookie",
        "browserHash",
        "normalizePair",
    ];
    for (name, _, args, answer) in cases(&names) {
        let text = args[0].as_str().unwrap();
        let got = match name.as_str() {
            "isNonce" => json!(is_nonce(text)),
            "nonceHash" => json!(nonce_hash(text)),
            "browserCookie" => json!(browser_cookie_name(text)),
            "browserHash" => json!(browser_hash(text)),
            _ => json!(normalize_pair(text)),
        };
        assert_eq!(got, answer, "{name} {text:?}");
    }
}

#[test]
fn every_letter_of_a_pair_is_as_likely() {
    let mut seen = HashMap::<char, u32>::new();
    for _ in 0..20_000 {
        let pair = new_pair().unwrap();
        assert_eq!(pair.len(), 6);
        assert_eq!(
            normalize_pair(&pair),
            pair,
            "a letter that is read as another"
        );
        for letter in pair.chars() {
            *seen.entry(letter).or_default() += 1;
        }
    }
    // 5000 of each on average.
    assert!(
        seen.len() == 24 && seen.values().all(|n| (4600..5400).contains(n)),
        "{seen:?}"
    );
    assert!(is_nonce(&new_browser_secret().unwrap()));
}

/// The rows as `db.ts` reads them: without hashes that depend on chance, times in minutes from now.
const ROWS: &str = "SELECT coalesce(json_agg(json_build_array(left(nonce_hash, 6), auth_url, code, pair_hmac IS NOT NULL, left(browser_hash, 6), round(extract(epoch FROM pair_expires - now()) / 60)::int, attempts, state, round(extract(epoch FROM created_at - now()) / 60)::int, round(extract(epoch FROM expires_at - now()) / 60)::int) ORDER BY nonce_hash), '[]')::text AS t FROM auth_handoff";

/// `ENO_AUTH_2_DB="$(fleetdb shared-lib_auth-2)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_hand_offs_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, db) = database().await;
    let (mut scenario, mut before, mut count) = (String::new(), json!([]), 0);
    let mut pairs = HashMap::<String, String>::new();
    for line in include_str!("../tests/fixtures/auth-2-handoff.jsonl").lines() {
        let Step(name, settings, what, args, answer, after) = serde_json::from_str(line).unwrap();
        if name != scenario {
            run_sql(&mut admin, "TRUNCATE auth_handoff").await;
            (scenario, before) = (name, json!([]));
        }
        let it = Handoff::new(db.clone(), &config_of(&settings));
        let text = |at: usize| args[at].as_str().unwrap();
        let got = match what.as_str() {
            "sql" => {
                run_sql(&mut admin, text(0)).await;
                Ok(Value::Null)
            }
            "open" => it.open(text(0), text(1)).await.map(|()| Value::Null),
            "url" => it.auth_url(text(0)).await.map(|url| json!(url)),
            "park" => it
                .park(text(0), text(1), text(2))
                .await
                .map(|done| json!(done)),
            "void" => it.void(text(0), text(1)).await.map(|()| Value::Null),
            "state" => it.state(text(0)).await.map(|state| json!(state)),
            "consent" => it.consent(text(0), text(1)).await.map(|pair| {
                json!(pair.map(|pair| {
                    pairs.insert(text(2).to_owned(), pair);
                    "a pair"
                }))
            }),
            "redeem" => {
                let typed = match text(1).strip_prefix('$') {
                    None => text(1).to_owned(),
                    Some(named) => {
                        let pair = &pairs[&named[..1]];
                        match &named[1..] {
                            " lower" => pair.to_lowercase(),
                            rest => format!("{pair}{rest}"),
                        }
                    }
                };
                it.redeem(text(0), &typed).await.map(|answer| match answer {
                    Redeem::Code(code) => json!({ "code": code }),
                    other => json!(format!("{other:?}").to_lowercase()),
                })
            }
            other => panic!("{other}"),
        };
        let got = got.unwrap_or_else(|error| threw(&error));
        assert_eq!(got, answer, "{line}");
        // The first line of a scenario writes its rows out, also when there are none.
        let expected = if after == "=" { before } else { after };
        before = read_rows(&mut admin, ROWS).await;
        assert_eq!(before, expected, "{line}");
        count += 1;
    }
    assert_eq!(count, 191);
}

async fn attempts(admin: &mut PgConnection) -> Value {
    let sql = "SELECT json_agg(json_build_array(attempts, state, pair_hmac IS NULL))::text FROM auth_handoff";
    read_rows(admin, sql).await
}

/// `ENO_AUTH_2_DB="$(fleetdb shared-lib_auth-2)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn guesses_at_once_are_five_and_nobody_stops_half_way() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, db) = database().await;
    run_sql(&mut admin, "TRUNCATE auth_handoff").await;
    let it = Handoff::new(db, &config(&[("IDENTITY_HASH_PEPPER", "a-pepper")]));
    assert_eq!(format!("{it:?}"), "Handoff { .. }");
    let (nonce, secret) = ("n".repeat(43), "s".repeat(43));
    it.open(&nonce, "https://a.example/").await.unwrap();
    assert!(it.park(&nonce, "CODE", &secret).await.unwrap());
    let pair = it.consent(&nonce, &secret).await.unwrap().unwrap();

    let mut guesses = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let (it, nonce) = (it.clone(), nonce.clone());
        guesses.spawn(async move { it.redeem(&nonce, "BBBBBB").await.unwrap() });
    }
    let answers = guesses.join_all().await;
    let wrong = answers
        .iter()
        .filter(|answer| **answer == Redeem::Wrong)
        .count();
    let exhausted = answers
        .iter()
        .filter(|answer| **answer == Redeem::Exhausted)
        .count();
    // As in TypeScript, a wrong guess may read the count after the last one was taken.
    assert!(wrong <= 4 && wrong + exhausted == 20, "{answers:?}");
    assert_eq!(
        attempts(&mut admin).await,
        json!([[5, "awaiting_consent", true]])
    );
    assert_eq!(it.redeem(&nonce, &pair).await.unwrap(), Redeem::Exhausted);

    // The visitor leaves while the right pair is on its way: the count still goes back to zero.
    let pair = it.consent(&nonce, &secret).await.unwrap().unwrap();
    assert_eq!(it.redeem(&nonce, "BBBBBB").await.unwrap(), Redeem::Wrong);
    {
        let mut gone = std::pin::pin!(it.redeem(&nonce, &pair));
        std::future::poll_fn(|cx| {
            let _ = gone.as_mut().poll(cx);
            std::task::Poll::Ready(())
        })
        .await;
    }
    for _ in 0..200 {
        if attempts(&mut admin).await == json!([[0, "awaiting_pair", false]]) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the count was not set back");
}
