//! The scenarios of `oracle/db.ts`, also those of `auth.rs`, on a real database. What the TypeScript answered, and the rows it left, are in
//! the fixtures.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;

use axum::http::{HeaderMap, HeaderValue, header};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RateLimit, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::ClientIp;
use sqlx::{Connection, PgConnection, Row as _};

use super::*;
use crate::{
    auth::{listing_owned_by, resolve_api_key},
    oauth::AccessClaims,
    oauth_grant::{
        pending_at,
        tests::{install_functions, set_clock},
    },
};

#[test]
fn an_agent_has_a_strict_budget_of_its_own() {
    let id = Uuid::from_u128(7);
    let agent = Caller::Agent(AgentActor {
        profile_id: id,
        key_id: "k".to_owned(),
    });
    let person = Caller::Person(id);
    assert_eq!((person.id(), agent.id()), (id, id));
    assert_eq!(person.limit_key(), id.to_string());
    assert_eq!(agent.limit_key(), format!("agent:{id}"));
    assert_eq!([person.strict(false), person.strict(true)], [false, true]);
    assert_eq!([agent.strict(false), agent.strict(true)], [true, true]);
}

#[test]
fn every_code_has_six_digits() {
    let codes: Vec<String> = (0..2000).map(|_| user_code()).collect();
    assert!(
        codes
            .iter()
            .all(|code| code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()))
    );
    assert!(codes.iter().any(|code| code.starts_with('0')));
    assert!(codes.iter().any(|code| code.starts_with('9')));
}

#[derive(Deserialize)]
struct Scenario {
    name: String,
    steps: Vec<Value>,
    left: Vec<String>,
}

struct World {
    cx: Cx,
    grants: Grants,
    base: i64,
    /// Tokens and row ids by the step that made them, as it named them.
    made: HashMap<String, String>,
    regs: HashMap<String, String>,
    codes: HashMap<String, String>,
    /// Every random text, and its name.
    names: HashMap<String, String>,
}

const ME: &str = "owner@example.com";
const BIZ: &str = "00000000-0000-4000-8000-000000000001";

fn live_key(letter: &str) -> String {
    format!("eno_live_{}", letter.repeat(32))
}

impl World {
    /// `{T-600}`, `{K:x}`, `{L:x}`, `{T:x}` and `$t1`, as `fill` of `oracle/db.ts`.
    fn fill(&self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest
            .find("{T")
            .into_iter()
            .chain(rest.find("{K:"))
            .chain(rest.find("{L:"))
            .min()
        {
            let end = start + rest[start..].find('}').unwrap();
            out.push_str(&rest[..start]);
            let mark = &rest[start + 1..end];
            out.push_str(&if let Some(x) = mark.strip_prefix("K:") {
                hash_api_key(&live_key(x))
            } else if let Some(x) = mark.strip_prefix("L:") {
                live_key(x)
            } else if let Some(x) = mark.strip_prefix("T:") {
                format!("eno_test_{}", x.repeat(32))
            } else {
                let moment = at(self.base + mark[1..].parse::<i64>().unwrap());
                moment.to_string().trim_end_matches('Z').to_owned()
            });
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        for (name, value) in &self.made {
            out = out.replace(&format!("${name}"), value);
        }
        out
    }

    fn named(&self, text: &str) -> String {
        let mut names: Vec<_> = self.names.iter().collect();
        names.sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
        names
            .into_iter()
            .fold(text.to_owned(), |text, (value, name)| {
                text.replace(value, &format!("<{name}>"))
            })
    }

    fn name(&mut self, value: impl Into<String>, name: impl Into<String>) {
        self.names.insert(value.into(), name.into());
    }

    fn since(&self, iso: &mut Value) {
        let moment = js_compat::date::parse(iso.as_str().unwrap()).unwrap();
        *iso = json!(moment as i64 / 1000 - self.base);
    }

    fn code(&mut self, of: &str, claim: &mut Value) {
        let code = claim["user_code"].as_str().unwrap().to_owned();
        self.name(hash_of_code(&code), format!("code {of}"));
        self.codes.insert(of.to_owned(), code);
        claim["user_code"] = json!(format!("<{of}>"));
    }

    fn tokens(&self, grant: AgentTokens) -> Value {
        let mut grant = serde_json::to_value(grant).unwrap();
        grant["keyId"] = json!(self.named(grant["keyId"].as_str().unwrap()));
        grant
    }

    /// Where the TypeScript answer is an object with a fixed order, it is compared as text.
    async fn run(&mut self, step: &Value, admin: &mut PgConnection) -> Result<Value, Error> {
        let text = |name: &str, usual: &str| {
            step.get(name)
                .map_or(Some(usual), Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let cx = self.cx.clone();
        let now = self.base + step.get("at").and_then(Value::as_i64).unwrap_or(0);
        let (email, shop, who) = (text("email", ME), text("shop", "s1"), text("who", BIZ));
        let hash = hash_of_email(&email);
        let of = text("as", "");
        let nobody = "nobody".to_owned();
        let reg = self.regs.get(&text("reg", "")).unwrap_or(&nobody).clone();
        let attempt = json!({ "regId": reg, "n": 1, "requestedAt": 0 });
        let raw = step.get("raw");
        let claim = match raw {
            Some(Value::String(raw)) => json!(self.fill(raw)),
            Some(raw) => raw.clone(),
            None => json!(self.made.get(&text("reg", ""))),
        };
        let open = |world: &Self, open: Option<Value>| {
            open.map_or(Value::Null, |mut open| {
                open["regId"] = json!(world.named(open["regId"].as_str().unwrap()));
                open["requestedAt"] = json!(open["requestedAt"].as_i64().unwrap() - world.base);
                json!(open.to_string())
            })
        };
        Ok(match step["do"].as_str().unwrap() {
            "register" => {
                let Some(mut made) = register_service_auth(&cx, &email, now as f64).await? else {
                    return Ok(Value::Null);
                };
                let token = made["claim_token"].as_str().unwrap().to_owned();
                let id = claimed_registration(&token).unwrap().to_owned();
                self.name(&id, &of);
                self.name(hash_of_claim(&token), format!("claim {of}"));
                self.regs.insert(of.clone(), id);
                self.made.insert(of.clone(), token);
                self.code(&of, &mut made["claim"]);
                made["claim_token"] = json!("token");
                self.since(&mut made["claim_token_expires"]);
                json!(self.named(&made.to_string()))
            }
            "reissue" => {
                let email = step.get("rawEmail").cloned().unwrap_or(json!(email));
                let mut made = reissue_attempt(&cx, &claim, &email, now as f64).await?;
                if made["ok"] == true {
                    self.code(&of, &mut made["body"]["claim_attempt"]);
                    self.since(&mut made["body"]["expires_at"]);
                }
                json!(self.named(&made.to_string()))
            }
            "lookup" => {
                let code = json!(self.codes.get(&text("code", "")));
                let code = raw.unwrap_or(&code);
                open(self, lookup_by_code(&cx, &hash, code, now as f64).await?)
            }
            "open" => {
                let n = step.get("n").and_then(Value::as_f64).unwrap_or(1.0);
                open(self, open_attempt(&cx, &reg, n, &hash, now as f64).await?)
            }
            "allow" => {
                let ids = r#"SELECT id FROM "ApiKey""#;
                let before: Vec<String> = sqlx::query_scalar(ids)
                    .fetch_all(&mut *admin)
                    .await
                    .unwrap();
                let done = complete_claim(&cx, &attempt, &who, &shop).await;
                let after: Vec<String> = sqlx::query_scalar(ids)
                    .fetch_all(&mut *admin)
                    .await
                    .unwrap();
                for id in after.into_iter().filter(|id| !before.contains(id)) {
                    self.name(&id, &of);
                    self.made.insert(of.clone(), id);
                }
                json!(done?)
            }
            "deny" => json!(deny_claim(&cx, &attempt).await?),
            "answer" => json!(answer_of(&cx, &reg).await?),
            "poll" => match poll_claim(&cx, claim.as_str().unwrap_or_default(), now).await? {
                Err(refusal) => json!([refusal.error, refusal.description]),
                Ok(got) => {
                    assert_eq!(
                        asserted_row(&got.identity_assertion),
                        Some(&*got.grant.key_id)
                    );
                    self.name(hash_of_assertion(&got.identity_assertion), &of);
                    self.made.insert(of, got.identity_assertion);
                    let mut grant = self.tokens(got.grant);
                    let made = got.assertion_expires - GRANT_MAX_AGE_SECONDS - self.base;
                    grant["expires"] = json!(made.abs() < 60);
                    grant
                }
            },
            "exchange" => {
                let assertion = raw.map(|raw| raw.as_str().unwrap_or_default().to_owned());
                let assertion = assertion.unwrap_or_else(|| self.made[&text("token", "")].clone());
                match exchange_assertion(&cx, &assertion, &text("scope", "")).await? {
                    Ok(grant) => self.tokens(grant),
                    Err(refusal) => json!([refusal.error, refusal.description]),
                }
            }
            "token" => {
                let id = text("id", "");
                let usual = json!(["listings:read", "listings:write"]);
                let scopes = step.get("scopes").unwrap_or(&usual).clone();
                let claims = AccessClaims {
                    key_id: self.made.get(&id).unwrap_or(&id).clone(),
                    seller_id: shop,
                    profile_id: who,
                    scopes: serde_json::from_value(scopes)?,
                    aud: step.get("aud").and_then(Value::as_str).map(str::to_owned),
                };
                let token = self.grants.oauth.issue_access_token(&claims, now).unwrap();
                self.made.insert(of, token);
                Value::Null
            }
            "call" => self.call(step, &text("ip", "203.0.113.7")).await,
            "owned" => json!(listing_owned_by(&cx.db, &text("id", ""), &shop).await),
            other => panic!("{other}"),
        })
    }

    async fn call(&self, step: &Value, ip: &str) -> Value {
        let mut headers = HeaderMap::new();
        if let Some(credential) = step["auth"].as_str() {
            // Every character is a byte.
            let bytes: Vec<u8> = self
                .fill(credential)
                .chars()
                .map(|c| u8::try_from(c).unwrap())
                .collect();
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_bytes(&bytes).unwrap(),
            );
        }
        let option = |name: &str| step.get(name).and_then(Value::as_str);
        let (scope, resource) = (option("need"), option("resource"));
        let ip = ClientIp(Arc::from(ip));
        let rate = |rate: RateLimit| {
            json!({ "limit": rate.limit, "remaining": rate.remaining, "windowSec": rate.window_sec,
                "reset": (1..=60).contains(&rate.reset_sec) })
        };
        match resolve_api_key(&self.grants, &headers, &ip, scope, resource).await {
            Ok((auth, left)) => json!({
                "keyId": self.named(&auth.key_id), "sellerId": auth.seller_id, "profileId": auth.profile_id, "scopes": auth.scopes,
                "rate": rate(left),
            }),
            Err(refusal) => {
                let challenge = refusal.challenge.clone().unwrap_or_default();
                json!({
                    "status": refusal.status.as_u16(), "code": refusal.code, "message": refusal.message, "rate": refusal.rate.map(rate),
                    "error": challenge.error.map(|error| error.as_str()), "scope": challenge.scope,
                    "challenge": refusal.challenge.is_some(),
                })
            }
        }
    }

    fn when(&self, moment: Option<DbTime>) -> String {
        let Some(moment) = moment else {
            return "-".to_owned();
        };
        let after = moment.millis() - self.base * 1000;
        if moment == pending_at() {
            "epoch".to_owned()
        } else if after % 1000 == 0 {
            (after / 1000).to_string()
        } else if after.abs() < 60_000 {
            "now".to_owned()
        } else {
            "odd".to_owned()
        }
    }

    /// When a row was made. The database's own clock may stop on a whole second: that is "now" too, no moment of the scenario's.
    /// Those are all before its start.
    fn made(&self, moment: DbTime) -> String {
        let after = moment.millis() - self.base * 1000;
        if (0..60_000).contains(&after) {
            return "now".to_owned();
        }
        self.when(Some(moment))
    }

    /// The rows left, written as `oracle/db.ts` writes them.
    async fn left(&mut self, admin: &mut PgConnection) -> Vec<String> {
        // A registration nobody got an answer for.
        let kept = sqlx::query("SELECT key, value FROM kv_store WHERE key LIKE '%:reg:%'");
        for row in kept.fetch_all(&mut *admin).await.unwrap() {
            let (key, value): (String, Value) = (row.get("key"), row.get("value"));
            let id = key.rsplit(':').next().unwrap();
            if !self.names.contains_key(id) {
                self.name(id, "?");
                self.name(value["claimHash"].as_str().unwrap(), "claim ?");
            }
        }
        let is_hex = |text: &str, size: usize| {
            text.len() == size && text.bytes().all(|b| b.is_ascii_hexdigit())
        };
        let mut all = Vec::new();
        let keys = sqlx::query(
            r#"SELECT id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "lastUsedAt", "revokedAt", "createdAt" FROM "ApiKey""#,
        );
        for row in keys.fetch_all(&mut *admin).await.unwrap() {
            let id: String = row.get("id");
            let (mut prefix, hash): (String, &str) = (row.get("prefix"), row.get("hashedKey"));
            let start = prefix.len().saturating_sub(8);
            if self.names.contains_key(&id) && is_hex(&prefix[start..], 8) {
                prefix.replace_range(start.., "#8");
            }
            let mut name: String = row.get("name");
            for day in 0..2 {
                let date = at(self.base + day * 86400).to_string()[..10].to_owned();
                name = name.replace(&date, &format!("day{day}"));
            }
            let known = self.names.contains_key(hash) || !is_hex(hash, 64);
            let who = row.get::<Uuid, _>("profileId").to_string();
            all.push(
                [
                    &*id,
                    row.get::<Option<&str>, _>("sellerId").unwrap_or("-"),
                    &who[35..],
                    &name,
                    &prefix,
                    if known { hash } else { "hex" },
                    row.get("scopes"),
                    &self.when(row.get("lastUsedAt")),
                    &self.when(row.get("revokedAt")),
                    &self.made(row.get("createdAt")),
                ]
                .join("|"),
            );
        }
        let bell = sqlx::query(
            r#"SELECT id, "recipientId", type, title, body, "actorName", "conversationId", "listingId", url, read, "createdAt" FROM "Notification""#,
        );
        for row in bell.fetch_all(&mut *admin).await.unwrap() {
            let text = |name: &str| row.get::<Option<String>, _>(name).unwrap_or_default();
            let who = row.get::<Uuid, _>("recipientId").to_string();
            assert_eq!(text("id").len(), 25);
            all.push(
                [
                    "bell",
                    "true",
                    &who[35..],
                    &text("type"),
                    &text("title"),
                    &text("body"),
                    &text("actorName"),
                    &text("conversationId"),
                    &text("listingId"),
                    &text("url"),
                    &row.get::<bool, _>("read").to_string(),
                    &self.made(row.get("createdAt")),
                ]
                .join("|"),
            );
        }
        let kept = sqlx::query(
            "SELECT key, value, (round(extract(epoch FROM expires_at - now()) / 20) * 20)::int AS ttl FROM kv_store",
        );
        for row in kept.fetch_all(&mut *admin).await.unwrap() {
            let mut value: Value = row.get("value");
            for name in ["createdAt", "exp"] {
                if let Some(time) = value.get_mut(name) {
                    *time = json!(time.as_i64().unwrap() - self.base);
                }
            }
            let key: String = row.get("key");
            all.push(format!("{key}|{value}|{}", row.get::<i32, _>("ttl")));
        }
        let counted = sqlx::query("SELECT name, key, count FROM rl_window");
        for row in counted.fetch_all(&mut *admin).await.unwrap() {
            let (name, key): (String, String) = (row.get("name"), row.get("key"));
            all.push(format!("{name}|{key}|{}", row.get::<i32, _>("count")));
        }
        let mut all: Vec<String> = all.iter().map(|line| self.named(line)).collect();
        all.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        all
    }
}

/// The tests share the database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn database() -> (PgConnection, Cx, Grants) {
    let url = std::env::var("ENO_AGENT_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let names = [("NEXT_PUBLIC_APP_URL", "https://eno.vn/")];
    let names = names.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(names)),
    };
    let grants = Grants {
        db: cx.db.clone(),
        fetch: cx.fetch.clone(),
        oauth: Arc::new(OAuth::new(
            "https://eno.vn",
            Some(b"test-secret-for-oauth-grant"),
        )),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    install_functions(&mut admin).await;
    let keys = include_str!("../../../../scripts/rust-login-partner-keys.sql");
    let keys = sqlx::raw_sql(sqlx::AssertSqlSafe(keys));
    keys.execute(&mut admin).await.unwrap();
    (admin, cx, grants)
}

async fn new_world(admin: &mut PgConnection, cx: &Cx, grants: &Grants) -> World {
    let start = include_str!("../tests/fixtures/agent-auth-db-start.json");
    for sql in serde_json::from_str::<Vec<String>>(start).unwrap() {
        let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
        sql.execute(&mut *admin).await.unwrap();
    }
    let mut world = World {
        cx: cx.clone(),
        grants: grants.clone(),
        base: DbTime::now().millis() / 1000,
        made: HashMap::new(),
        regs: HashMap::new(),
        codes: HashMap::new(),
        names: HashMap::new(),
    };
    world.name(hash_of_email(ME), "me");
    world.name(hash_of_email("other@example.com"), "you");
    world
}

/// `ENO_AGENT_DB="$(fleetdb <name>)"`: it is emptied. One thing is stricter here and not in the recordings: Allow for a person or a shop that is gone
/// by then makes no grant, where the TypeScript makes one and refuses it when the agent comes for it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_ceremony_and_callers_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, cx, grants) = database().await;
    let fixtures = [
        include_str!("../tests/fixtures/agent-auth-db-1.jsonl"),
        include_str!("../tests/fixtures/agent-auth-db-2.jsonl"),
        include_str!("../tests/fixtures/agent-auth-db-3.jsonl"),
    ];
    let mut count = 0;
    let mut wrong = Vec::new();
    for line in fixtures.iter().flat_map(|fixture| fixture.lines()) {
        let scenario: Scenario = serde_json::from_str(line).unwrap();
        // One window of the limiter for all of a scenario.
        while DbTime::now().millis() / 1000 % 60 > 50 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let mut world = new_world(&mut admin, &cx, &grants).await;
        for (n, step) in scenario.steps.iter().enumerate() {
            if step["do"] == "sql" {
                for sql in step["sql"].as_array().unwrap() {
                    let sql = world.fill(sql.as_str().unwrap());
                    let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
                    sql.execute(&mut admin).await.unwrap();
                }
                continue;
            }
            let at = step.get("at").and_then(Value::as_i64).unwrap_or(0);
            set_clock(&mut admin, Some(world.base + at)).await;
            let got = world.run(step, &mut admin).await;
            let got = got.unwrap_or(json!("throws"));
            if got != step["answer"] {
                wrong.push(format!("{}, step {n}: {step}\n  got {got}", scenario.name));
            }
            if step["do"] == "call" || step["do"] == "exchange" {
                // What nobody waits for.
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            count += 1;
        }
        let left = world.left(&mut admin).await;
        if left != scenario.left {
            wrong.push(format!(
                "{}\n  got {left:#?}\n  not {:#?}",
                scenario.name, scenario.left
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(count > 400, "{count}");
}

/// What one step after another cannot show.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn of_many_at_once_one_wins_and_nobody_stops_half_way() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, cx, grants) = database().await;
    for round in 0..15 {
        let mut world = new_world(&mut admin, &cx, &grants).await;
        world
            .run(&json!({ "do": "register", "as": "r1" }), &mut admin)
            .await
            .unwrap();
        let (now, token) = (world.base, world.made["r1"].clone());
        let me = json!(ME);
        // No number is given twice, so of three more codes at once only two are given.
        let ask = || async {
            reissue_attempt(&cx, &json!(token), &me, now as f64)
                .await
                .unwrap()
        };
        let (a, b, c) = tokio::join!(ask(), ask(), ask());
        let made = [&a, &b, &c]
            .iter()
            .filter(|made| made["ok"] == true)
            .count();
        assert_eq!(made, 2);
        // Allow and Cancel, from two tabs each.
        let open = json!({ "regId": world.regs["r1"], "n": 1, "requestedAt": 0 });
        let yes = || async { complete_claim(&cx, &open, BIZ, "s1").await.unwrap() };
        let no = || async { deny_claim(&cx, &open).await.unwrap() };
        let (a, b, c, d) = tokio::join!(yes(), no(), yes(), no());
        assert_eq!([a, b, c, d].iter().filter(|won| **won).count(), 1);
        let rows = || sqlx::query_scalar::<_, i64>(r#"SELECT count(*) FROM "ApiKey""#);
        let allowed = answer_of(&cx, &world.regs["r1"]).await.unwrap().unwrap() == "allowed";
        assert_eq!(allowed, a || c);
        assert_eq!(
            rows().fetch_one(&mut admin).await.unwrap(),
            i64::from(allowed)
        );

        // A second registration, allowed by a visitor who leaves at once.
        let step = json!({ "do": "register", "as": "r2" });
        world.run(&step, &mut admin).await.unwrap();
        let open = json!({ "regId": world.regs["r2"], "n": 1, "requestedAt": 0 });
        let allow = complete_claim(&cx, &open, BIZ, "s1");
        let _ = tokio::time::timeout(Duration::from_micros(100 * round), allow).await;
        let mut bells = 0;
        let expected = if allowed { 2 } else { 1 };
        for _ in 0..400 {
            let count = sqlx::query_scalar::<_, i64>(r#"SELECT count(*) FROM "Notification""#);
            bells = count.fetch_one(&mut admin).await.unwrap();
            if bells == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(bells, expected, "the Allow went on without its visitor");
        // Two agents with the same claim token: at most one collects.
        let token = world.made["r2"].clone();
        let ask = || async { poll_claim(&cx, &token, now).await.unwrap() };
        let (a, b) = tokio::join!(ask(), ask());
        assert_eq!([a, b].iter().filter(|got| got.is_ok()).count(), 1);
    }
}
