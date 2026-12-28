//! `oracle/challenge.ts`: what TypeScript answered, and what it left in the store.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

const P: Uuid = Uuid::from_u128(0x00000000_0000_4000_8000_00000000abcd);
const NOW: i64 = 1_800_000_000_000;

#[test]
fn codes_are_drawn_from_the_alphabet() {
    let codes: Vec<String> = (0..4000).map(|_| generate_code().unwrap()).collect();
    let mut seen = [0_u32; 128];
    for code in &codes {
        assert_eq!(code.len(), CODE_LENGTH);
        code.bytes().for_each(|b| seen[usize::from(b)] += 1);
    }
    for (letter, count) in (0..128_u8).zip(seen) {
        // 1,200 each; five times the usual spread is 170.
        let expected = if ALPHABET.contains(&letter) {
            1030..=1370
        } else {
            0..=0
        };
        assert!(expected.contains(&count), "{}: {count}", char::from(letter));
    }
    assert!(codes.iter().collect::<BTreeSet<_>>().len() > 3980);
}

/// Next reads these records and writes them: one byte more and nobody could hand in.
#[test]
fn the_keys_and_the_hash() {
    assert_eq!(key(P), "idv:challenge:00000000-0000-4000-8000-00000000abcd");
    assert_eq!(
        cooldown_key(P),
        "idv:challenge:cool:00000000-0000-4000-8000-00000000abcd"
    );
    let person = Uuid::from_u128(0x00000000_0000_4000_8000_000000000001);
    assert_eq!(
        hash_code(person, "K7M3XA"),
        "5ebcfad6be75e0a7f6a0711d664d94cba94df51aa665dcfd76ff04f7e24c8de7"
    );
}

#[test]
fn nothing_secret_is_printed() {
    let issued = Issued::Ok {
        code: "ACD349".to_owned(),
        expires_at: DbTime::now(),
    };
    let spent = Spent {
        code: "ACD349".to_owned(),
        declaration: None,
    };
    assert_eq!(
        format!("{issued:?} {spent:?}"),
        "Issued { .. } Spent { .. }"
    );
}

fn answer(done: Result<Spent, ChallengeRefusal>) -> Value {
    match done {
        Ok(Spent { code, declaration }) => {
            let declaration = declaration.map(|d| {
                json!({ "version": d.version, "hash": d.hash, "declaredAt": d.declared_at, "ip": d.ip })
            });
            json!({ "ok": true, "code": code, "declaration": declaration })
        }
        Err(refusal) => {
            let reason = match refusal {
                ChallengeRefusal::NoChallenge => "no_challenge",
                ChallengeRefusal::Expired => "expired",
                ChallengeRefusal::Mismatch => "mismatch",
            };
            json!({ "ok": false, "reason": reason })
        }
    }
}

/// `AREA_SELLER_1_DB` is `W/bin/fleetdb area-seller-1`. `AREA_SELLER_1_CHALLENGE=<file>`: the whole recording instead of the kept part.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_store_as_typescript() {
    let url = std::env::var("AREA_SELLER_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let recorded = std::env::var("AREA_SELLER_1_CHALLENGE").map_or_else(
        |_| include_str!("../tests/fixtures/area-seller-1-challenge.jsonl").to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = recorded.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let now = DbTime::from_millis(NOW).unwrap();
    let mut count = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        sqlx::query("DELETE FROM kv_store")
            .execute(&mut admin)
            .await
            .unwrap();
        for (name, key) in [("rec", key(P)), ("cool", cooldown_key(P))] {
            let Some(value) = case.get(name) else {
                continue;
            };
            let value = if value == "usual" {
                &head["usual"]
            } else {
                value
            };
            let dead = case["dead"] == true && name == "rec";
            sqlx::query("INSERT INTO kv_store (key, value, expires_at) VALUES ($1, $2::text::jsonb, now() + make_interval(secs => $3))")
                .bind(key)
                .bind(value.to_string())
                .bind(if dead { -1.0 } else { 500.0 })
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let mut made = None;
        let got = match case["do"].as_str().unwrap() {
            "live" => json!(has_live_challenge(&db, P, now).await.unwrap()),
            "consume" => {
                let code = case["code"].as_str().unwrap();
                answer(consume_challenge(&db, P, code, now).await.unwrap())
            }
            _ => {
                let affirmed = Affirmed {
                    version: "identity-v2".to_owned(),
                    hash: "cd".to_owned(),
                    declared_at: DbTime::from_millis(NOW - 7).unwrap(),
                    ip: case["ip"].as_str().map(str::to_owned),
                };
                match issue_challenge(&db, P, &affirmed, now).await.unwrap() {
                    Issued::Ok { code, expires_at } => {
                        made = Some(hash_code(P, &code));
                        json!({ "ok": true, "code": "#", "expiresAt": expires_at })
                    }
                    Issued::Cooldown { retry_after_sec } => {
                        json!({ "ok": false, "reason": "cooldown", "retryAfterSeconds": retry_after_sec })
                    }
                }
            }
        };
        assert_eq!(got, case["got"], "{line}");
        let rows: Vec<(String, Value, i32)> = sqlx::query_as(
            "SELECT key, value, round(extract(epoch FROM expires_at - now()))::int FROM kv_store ORDER BY key",
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let left = rows.into_iter().map(|(key, mut value, ttl)| {
            if let Some(hash) = &made
                && value.get("h").is_some_and(|h| h == hash)
            {
                value["h"] = json!("#");
            }
            json!({ "key": key.replace(&P.to_string(), "#"), "value": value, "ttl": ttl })
        });
        let left: Value = left.collect();
        assert_eq!(left, case["left"], "{line}");
        count += 1;
    }
    println!("{count} cases");
    assert!(count > 200);
}
