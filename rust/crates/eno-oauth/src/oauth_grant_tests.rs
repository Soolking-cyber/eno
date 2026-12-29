//! Every expected value here was written by the TypeScript.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{collections::HashMap, sync::Mutex};

use eno_db::{DbConfig, RoleCheck};
use eno_fetch::HangUp;
use sqlx::{Connection, PgConnection, Row};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

/// A moment given in seconds.
fn at(seconds: i64) -> DbTime {
    DbTime::from_millis(seconds * 1000).unwrap()
}

const APP: &str = "https://app.example.com/oauth/client.json";
const BACK: &str = "https://app.example.com/callback";

fn oauth() -> OAuth {
    OAuth::new("https://eno.vn", Some(b"test-secret-for-oauth-grant"))
}

/// `[function, input, answer]`
fn cases(lines: &str) -> impl Iterator<Item = (String, Value, Value, &str)> {
    lines.lines().map(|line| {
        let Value::Array(mut case) = json::parse(line).unwrap() else {
            panic!("{line}")
        };
        let (answer, input) = (case.pop().unwrap(), case.pop().unwrap());
        (case[0].as_str().unwrap().to_owned(), input, answer, line)
    })
}

fn read<T: DeserializeOwned>(input: Value) -> T {
    serde_json::from_value(input).unwrap()
}

fn text(input: &Value) -> &str {
    input.as_str().unwrap()
}

const NIL_V4: &str = "00000000-0000-4000-8000-000000000000";

fn answer(oauth: &OAuth, name: &str, input: Value) -> Value {
    match name {
        "constants" => json!({
            "mcp": oauth.mcp_resource(), "chatgpt": oauth.mcp_chatgpt_resource(), "ads": oauth.mcp_ads_resource(), "pilot": oauth.mcp_pilot_resource(),
            "code": CODE_TTL_SECONDS, "consent": CONSENT_TTL_SECONDS, "prefix": GRANT_PREFIX, "refresh": REFRESH_PREFIX,
            "pending": pending_at().millis(), "age": GRANT_MAX_AGE_SECONDS, "family": AGENT_GRANT_FAMILY, "agent": oauth.agent_grant_prefix(),
            "live": 3, "scopes": DEFAULT_SIGN_IN_SCOPES,
        }),
        "hash" => json!(labelled_hash(text(&input[0]), text(&input[1]))),
        "binding" => json!(oauth.client_binding(text(&input))),
        "resource" => json!(oauth.is_mcp_resource(text(&input))),
        "readOnly" => json!(read_only_scopes(&read::<Vec<String>>(input))),
        "pkce" => json!(pkce_ok(text(&input[0]), text(&input[1]))),
        "redirectAllowed" => json!(redirect_uri_allowed(text(&input))),
        "clientId" => json!(client_id_shape_ok(text(&input))),
        "redirectMatches" => {
            let (registered, sent): (Vec<String>, String) = read(input);
            json!(redirect_matches(&registered, &sent))
        }
        "issueConsent" => {
            let consent = Consent {
                request: read(input.clone()),
                profile_id: read(input["pid"].clone()),
                sellers: read(input["sellers"].clone()),
                exp: expiry(input["now"].as_i64().unwrap(), CONSENT_TTL_SECONDS),
                nonce: NIL_V4.to_owned(),
            };
            json!(oauth.seal("consent", &consent))
        }
        "issueAgent" => {
            let ticket = AgentTicket {
                reg: read(input["reg"].clone()),
                n: read(input["n"].clone()),
                profile_id: read(input["pid"].clone()),
                seller_id: read(input["sid"].clone()),
                iss: oauth.issuer().to_owned(),
                exp: expiry(
                    input["now"].as_i64().unwrap(),
                    input["ttl"].as_i64().unwrap(),
                ),
                nonce: NIL_V4.to_owned(),
            };
            json!(oauth.seal("agent", &ticket))
        }
        "openConsent" => {
            let (ticket, now): (String, i64) = read(input);
            without(
                oauth.open_consent_ticket(&ticket, now).map(|t| json!(t)),
                &["exp"],
            )
        }
        "openAgent" => {
            let (ticket, now): (String, i64) = read(input);
            without(
                oauth.open_agent_ticket(&ticket, now).map(|t| json!(t)),
                &["exp", "iss"],
            )
        }
        "person" => {
            let Some(user) = input.as_object() else {
                return Value::Null;
            };
            let field = |name: &str| user.get(name)?.as_str().map(str::to_owned);
            let person = person(&AuthUser {
                id: read(user["id"].clone()),
                email: field("email"),
                email_confirmed_at: field("email_confirmed_at"),
                phone: None,
                phone_confirmed_at: None,
                app_metadata: Value::Null,
                user_metadata: Value::Null,
            });
            json!({ "profileId": person.profile_id, "email": person.email })
        }
        other => panic!("{other}"),
    }
}

fn without(value: Option<Value>, names: &[&str]) -> Value {
    let mut value = value.unwrap_or_default();
    if let Some(map) = value.as_object_mut() {
        map.retain(|name, _| !names.contains(&name.as_str()));
    }
    value
}

#[test]
fn the_same_answers_as_typescript() {
    let oauth = oauth();
    let tickets = cases(include_str!("../tests/fixtures/oauth-grant-tickets.jsonl"));
    let others = cases(include_str!("../tests/fixtures/oauth-grant.jsonl"));
    for (name, input, expected, line) in tickets.chain(others) {
        assert_eq!(answer(&oauth, &name, input), expected, "{line}");
    }
}

#[test]
fn a_ticket_of_ours_opens_and_nothing_is_signed_without_a_key() {
    let (oauth, bare) = (oauth(), OAuth::new("https://eno.vn", None));
    let request = AuthRequest {
        client_id: APP.to_owned(),
        redirect_uri: BACK.to_owned(),
        state: String::new(),
        code_challenge: String::new(),
        scopes: vec![],
        resource: oauth.mcp_resource().to_owned(),
    };
    let who = Uuid::from_u128(1);
    let consent = |oauth: &OAuth| oauth.issue_consent_ticket(request.clone(), who, vec![], 1000);
    let agent = |oauth: &OAuth| oauth.issue_agent_ticket("r", 1, who, "s", 1000, 60);
    let (one, two) = (consent(&oauth).unwrap(), consent(&oauth).unwrap());
    let opened = oauth.open_consent_ticket(&one, 1599).unwrap();
    assert_eq!((&opened.request, opened.profile_id), (&request, who));
    assert_ne!(
        opened.nonce,
        oauth.open_consent_ticket(&two, 1599).unwrap().nonce
    );
    assert_eq!(oauth.open_consent_ticket(&one, 1600), None);
    let ticket = agent(&oauth).unwrap();
    assert_eq!(oauth.open_agent_ticket(&ticket, 1059).unwrap().reg, "r");
    assert_eq!(oauth.open_agent_ticket(&ticket, 1060), None);
    assert_eq!((consent(&bare), agent(&bare)), (None, None));
    assert_eq!(bare.open_consent_ticket(&one, 1000), None);
}

#[test]
fn the_same_requests_as_typescript() {
    let client = ClientInfo {
        client_id: "https://app.example.com:8443/oauth/client.json".to_owned(),
        name: "Example App".to_owned(),
        host: "app.example.com:8443".to_owned(),
        redirect_uris: vec![BACK.to_owned(), "http://localhost/cb".to_owned()],
    };
    for (_, input, expected, line) in
        cases(include_str!("../tests/fixtures/oauth-grant-requests.jsonl"))
    {
        let got = match oauth().auth_request(&Query::parse(text(&input)), &client) {
            Ok(request) => json!({ "ok": true, "req": request, "client": client }),
            Err(r) => json!({ "ok": false, "error": r.error, "description": r.description }),
        };
        assert_eq!(got, expected, "{line}");
    }
}

/// A web server that knows `/0`, `/1`, … and gives the first answer everywhere else.
async fn serve(answers: Vec<(u64, Vec<u8>)>) -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(String::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = vec![0; 8192];
            let size = stream.read(&mut got).await.unwrap();
            let got = String::from_utf8_lossy(&got[..size]).into_owned();
            let path = got.split(['/', ' ']).nth(2).unwrap();
            let (status, body) = &answers[path.parse().unwrap_or(0)];
            // Without its size, so that only the bytes that come can tell.
            let head = format!("HTTP/1.1 {status} x\r\nLocation: /0\r\nConnection: close\r\n\r\n");
            *kept.lock().unwrap() = got;
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(body).await;
        }
    });
    (base, asked)
}

#[tokio::test]
async fn the_same_clients_as_typescript() {
    let cases: Vec<_> = cases(include_str!(
        "../tests/fixtures/oauth-grant-documents.jsonl"
    ))
    .collect();
    let answers = cases.iter().map(|(_, input, ..)| {
        let body = text(&input["body"]).chars();
        let body = body.map(|c| u8::try_from(c).unwrap()).collect();
        (input["status"].as_u64().unwrap(), body)
    });
    let (base, asked) = serve(answers.collect()).await;
    let fetch = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
    for (at, (_, input, expected, _)) in cases.iter().enumerate() {
        let body = client_document(&fetch, &format!("{base}/{at}")).await;
        let client = body.and_then(|body| {
            read_client_document("https://app.example.com:8443/oauth/client.json", &body)
        });
        assert_eq!(json!(client), *expected, "{}", input["name"]);
    }
    let asked = asked.lock().unwrap().to_lowercase();
    for header in [
        "accept: application/json",
        "user-agent: undici",
        "accept-language: *",
        "sec-fetch-mode: cors",
    ] {
        assert!(asked.contains(&format!("\r\n{header}\r\n")), "{asked}");
    }
}

/// The auth server's answer decides, never the cookie, which names another person here.
#[tokio::test]
async fn a_person_is_who_the_auth_server_says() {
    let user = json!({ "id": Uuid::from_u128(7), "email": " Word@Example.test ", "email_confirmed_at": "2026-01-01T00:00:00Z" });
    let body = |value: Value| value.to_string().into_bytes();
    let answers = [
        (200, body(user)),
        (
            200,
            body(json!({ "id": Uuid::from_u128(7), "email": "word@example.test" })),
        ),
        (403, body(json!({ "code": "session_not_found" }))),
        (500, Vec::new()),
    ];
    let person = |email: Option<&str>| {
        Verified::Person(Person {
            profile_id: Uuid::from_u128(7),
            email: email.map(str::to_owned),
        })
    };
    let expected = [
        person(Some("word@example.test")),
        person(None),
        Verified::Nobody,
        Verified::Nobody,
    ];
    let cookie = |left: i64| {
        let session = json!({
            "access_token": "at.x.y",
            "refresh_token": "r",
            "expires_at": DbTime::now().millis() / 1000 + left,
            "user": { "id": Uuid::from_u128(8), "email": "other@example.test" },
        });
        let value = encode_url(session.to_string().as_bytes());
        let mut headers = HeaderMap::new();
        let cookie = format!("sb-127-auth-token=base64-{value}");
        headers.insert("cookie", cookie.parse().unwrap());
        headers
    };
    let signed_in = |base: &str| {
        let config = eno_core::cx::Config::new([
            ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), base.to_owned()),
            (
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
                "k".to_owned(),
            ),
        ]);
        SupabaseHttp::new(&config).unwrap().unwrap()
    };
    for (answer, expected) in answers.into_iter().zip(expected) {
        let (base, asked) = serve(vec![answer]).await;
        let supabase = signed_in(&base);
        let status = format!("{expected:?}");
        assert!(
            supabase.verified_person(&cookie(3600)).await == expected,
            "{status}"
        );
        let sent = std::mem::take(&mut *asked.lock().unwrap());
        assert!(sent.starts_with("GET /auth/v1/user HTTP/1.1"), "{sent}");
        assert!(sent.contains("Bearer at.x.y"), "{sent}");
        // Without a session, or with one that is over, nobody is asked.
        let none = supabase.verified_person(&HeaderMap::new()).await;
        assert!(none == Verified::Nobody);
        let over = supabase.verified_person(&cookie(-1)).await;
        assert!(over == Verified::Expired);
        assert_eq!(*asked.lock().unwrap(), "");
    }
}

// ── On a real database: the scenarios of `oracle/db.ts` ──

#[derive(Deserialize)]
struct Scenario {
    name: String,
    steps: Vec<Step>,
    left: Vec<String>,
}

/// What a step does not say has the value the TypeScript side takes for it.
#[derive(Deserialize)]
#[serde(default)]
struct Step {
    r#do: String,
    /// Seconds after the start of the scenario.
    at: i64,
    /// The name the new code or token gets.
    r#as: String,
    /// What another connection has written, and commits once this step waits for it.
    hold: Option<String>,
    sql: Vec<String>,
    who: Uuid,
    shop: Option<String>,
    client: String,
    scopes: Vec<String>,
    name: String,
    verifier: String,
    redirect: String,
    code: String,
    token: String,
    scope: Option<String>,
    resource: Option<String>,
    asked: Vec<String>,
    nonce: String,
    id: String,
    query: String,
    answer: Value,
}

impl Default for Step {
    fn default() -> Self {
        let none = String::new;
        Self {
            r#do: none(),
            at: 0,
            r#as: none(),
            hold: None,
            sql: vec![],
            who: Uuid::from_u128(0x4000_8000_0000_0000_0001),
            shop: Some("s1".to_owned()),
            client: APP.to_owned(),
            scopes: DEFAULT_SIGN_IN_SCOPES.map(str::to_owned).into(),
            name: "App".to_owned(),
            verifier: "v".repeat(50),
            redirect: BACK.to_owned(),
            code: none(),
            token: none(),
            scope: None,
            resource: None,
            asked: vec![],
            nonce: none(),
            id: none(),
            query: none(),
            answer: Value::Null,
        }
    }
}

struct World {
    grants: Grants,
    /// The start of the scenario, in seconds.
    base: i64,
    /// The codes and tokens by their names.
    made: HashMap<String, String>,
    /// The names of the codes by the rows they belong to.
    rows: HashMap<String, String>,
}

impl World {
    /// `{T-600}` is a moment of this scenario, `{H:t1}` the hash of a token.
    fn sql(&self, sql: &str) -> sqlx::AssertSqlSafe<String> {
        let mut out = String::new();
        let mut rest = sql;
        while let Some(start) = rest.find("{T").into_iter().chain(rest.find("{H:")).min() {
            let end = start + rest[start..].find('}').unwrap();
            out.push_str(&rest[..start]);
            let mark = &rest[start + 1..end];
            if let Some(name) = mark.strip_prefix("H:") {
                out.push_str(&refresh_hash(&self.made[name]));
            } else {
                let moment = at(self.base + mark[1..].parse::<i64>().unwrap());
                out.push_str(moment.to_string().trim_end_matches('Z'));
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        sqlx::AssertSqlSafe(out)
    }

    fn value(&self, name: &str) -> String {
        if let Some(made) = self.made.get(name) {
            return made.clone();
        }
        self.made
            .get("c1")
            .map_or(name.to_owned(), |code| name.replace("$c1", code))
    }

    fn row<'a>(&'a self, id: &'a str) -> &'a str {
        self.rows.get(id).map_or(id, String::as_str)
    }

    fn tokens(&mut self, step: &Step, result: Result<GrantTokens, Refusal>) -> Value {
        match result {
            Err(refusal) => json!([refusal.error, refusal.description]),
            Ok(grant) => {
                assert_eq!(
                    refresh_token_row(&grant.refresh_token),
                    Some(&*grant.key_id)
                );
                self.made.insert(step.r#as.clone(), grant.refresh_token);
                json!({ "keyId": self.row(&grant.key_id), "sellerId": grant.seller_id, "profileId": grant.profile_id, "scopes": grant.scopes })
            }
        }
    }

    async fn run(&mut self, step: &Step) -> Result<Value, DbError> {
        let grants = self.grants.clone();
        let now = self.base + step.at;
        let shop = step.shop.as_deref();
        let shop_value = |shop: Shop| json!({ "id": shop.id, "name": shop.name });
        let reason = |reason| {
            json!(match reason {
                NotEligible::NoShop => "no_shop",
                NotEligible::NotBusiness => "not_business",
                NotEligible::Restricted => "restricted",
            })
        };
        Ok(match step.r#do.as_str() {
            "shop" => grants
                .eligible_shop(step.who)
                .await?
                .map_or_else(reason, shop_value),
            "connect" => grants.connect_target(step.who, &step.asked).await?.map_or_else(reason, |t| {
                json!({ "shop": t.shop.map(shop_value), "scopes": t.scopes, "narrowed": t.narrowed })
            }),
            "grantEligible" => json!(grants.grant_eligible(step.who, shop).await?),
            // Asked by the consent page alone, which is Next's.
            "already" => step.answer.clone(),
            "hasWrite" => json!(grants.has_write_grant(step.who, &step.client).await?),
            "approve" => {
                let consent = Consent {
                    request: AuthRequest {
                        client_id: step.client.clone(),
                        redirect_uri: BACK.to_owned(),
                        state: "s".to_owned(),
                        code_challenge: encode_url(&Sha256::digest("v".repeat(50))),
                        scopes: step.scopes.clone(),
                        resource: grants.oauth.mcp_resource().to_owned(),
                    },
                    profile_id: step.who,
                    sellers: vec![],
                    exp: 0.0,
                    nonce: "n".to_owned(),
                };
                let code = grants.approve(consent, step.shop.clone(), &step.name, now);
                let Some(code) = code.await? else {
                    // A shop that is not there: a broken reference for the TypeScript, a refusal here.
                    return Ok(json!("throws"));
                };
                let mut claims = read_claims(code.split_once('.').unwrap().0).unwrap();
                let id = text(&claims["kid"]).to_owned();
                self.rows.insert(id, step.r#as.clone());
                self.made.insert(step.r#as.clone(), code);
                claims["kid"] = json!(step.r#as);
                claims["exp"] = json!(claims["exp"].as_i64().unwrap() - self.base);
                json!(json::stringify(&claims).unwrap())
            }
            "redeem" => {
                let ask = Redeem {
                    code: self.value(&step.code),
                    verifier: step.verifier.clone(),
                    redirect_uri: step.redirect.clone(),
                    client_id: step.client.clone(),
                    resource: step.resource.clone(),
                };
                let result = grants.redeem_code(ask, now).await?;
                self.tokens(step, result)
            }
            "rotate" => {
                let ask = Rotate {
                    refresh_token: self.value(&step.token),
                    client_id: step.client.clone(),
                    scope: step.scope.clone(),
                    resource: step.resource.clone(),
                };
                let result = grants.rotate_refresh(ask).await?;
                self.tokens(step, result)
            }
            "revoke" => {
                let token = self.value(&step.token);
                json!(
                    match grants.revoke_refresh(&token, &step.client).await? {
                        Revoked::Revoked => "revoked",
                        Revoked::Unknown => "unknown",
                        Revoked::WrongClient => "wrong_client",
                    }
                )
            }
            "consumeConsent" => json!(grants.consume_consent(&step.nonce).await?),
            "consumeAgent" => json!(grants.consume_agent_ticket(&step.nonce).await?),
            "releaseConsent" => {
                grants.release_consent(&step.nonce).await;
                Value::Null
            }
            "releaseAgent" => {
                grants.release_agent_ticket(&step.nonce).await;
                Value::Null
            }
            "load" => json!(grants.load_client(&step.id).await),
            "check" => match grants.check_auth_request(&Query::parse(&step.query)).await {
                Ok((request, client)) => json!({ "req": request, "client": client }),
                Err(refusal) => json!([refusal.error, refusal.description]),
            },
            other => panic!("{other}"),
        })
    }

    /// The rows left, written as `oracle/db.ts` writes them.
    async fn left(&self, admin: &mut PgConnection) -> Vec<String> {
        let names: HashMap<String, &String> = self
            .made
            .iter()
            .filter(|(_, value)| value.starts_with(REFRESH_PREFIX))
            .map(|(name, value)| (refresh_hash(value), name))
            .collect();
        let when = |moment: Option<DbTime>| match moment {
            None => "-".to_owned(),
            Some(moment) if moment == pending_at() => "epoch".to_owned(),
            Some(moment) => {
                #[allow(clippy::cast_precision_loss)]
                let after = (moment.millis() - self.base * 1000) as f64 / 1000.0;
                after.to_string()
            }
        };
        let is_hex = |text: &str, size: usize| {
            text.len() == size
                && text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        let mut rows = Vec::new();
        for row in sqlx::query(r#"SELECT id, "profileId", "sellerId", name, prefix, "hashedKey", scopes, "lastUsedAt", "revokedAt", "createdAt" FROM "ApiKey""#)
            .fetch_all(&mut *admin)
            .await
            .unwrap()
        {
            let id: String = row.get("id");
            let ours = self.rows.contains_key(&id);
            let (mut prefix, hash): (String, String) = (row.get("prefix"), row.get("hashedKey"));
            if ours
                && let Some(start) = prefix.len().checked_sub(12)
                && is_hex(&prefix[start..], 12)
            {
                prefix.replace_range(start.., "#12");
            }
            let hash = match names.get(&hash) {
                Some(name) => (*name).clone(),
                None if is_hex(&hash, 64) => "hex".to_owned(),
                None => hash,
            };
            let made: DbTime = row.get("createdAt");
            let made = if !ours {
                when(Some(made))
            } else if (made.millis() / 1000 - self.base).abs() < 60 {
                "new".to_owned()
            } else {
                "odd".to_owned()
            };
            let mut name: String = row.get("name");
            for day in 0..2 {
                let date = at(self.base + day * 86400).to_string()[..10].to_owned();
                name = name.replace(&date, &format!("day{day}"));
            }
            let who = row.get::<Uuid, _>("profileId").to_string();
            rows.push(
                [
                    self.row(&id),
                    row.get::<Option<&str>, _>("sellerId").unwrap_or("-"),
                    &who[35..],
                    &name,
                    &prefix,
                    &hash,
                    row.get("scopes"),
                    &when(row.get("lastUsedAt")),
                    &when(row.get("revokedAt")),
                    &made,
                ]
                .join("|"),
            );
        }
        rows.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let mut kept = Vec::new();
        for row in sqlx::query("SELECT key, value, (round(extract(epoch FROM expires_at - now()) / 20) * 20)::int AS ttl FROM kv_store")
            .fetch_all(admin)
            .await
            .unwrap()
        {
            let mut key: String = row.get("key");
            for (hash, name) in &names {
                key = key.replace(hash, name);
            }
            let mut value: Value = row.get("value");
            if let Some(map) = value.as_object_mut() {
                if let Some(id) = map.get("keyId").and_then(Value::as_str) {
                    let named = json!(self.row(id));
                    map.insert("keyId".to_owned(), named);
                }
                if let Some(at) = map.get("at").and_then(Value::as_i64) {
                    map.insert("at".to_owned(), json!(at - self.base));
                }
            }
            let ttl = row.get::<Option<i32>, _>("ttl");
            let ttl = ttl.map_or("-".to_owned(), |ttl| ttl.to_string());
            kept.push(format!("{key}|{}|{ttl}", json::stringify(&value).unwrap()));
        }
        kept.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        rows.extend(kept);
        rows
    }
}

/// `scripts/rust-login-grants.sql` with a clock that the test sets: a recording jumps by days.
pub(crate) async fn install_functions(admin: &mut PgConnection) {
    let functions = include_str!("../../../../scripts/rust-login-grants.sql");
    let clock = "CREATE TABLE IF NOT EXISTS public.test_clock (at timestamptz);
        CREATE OR REPLACE FUNCTION public.test_now() RETURNS timestamptz LANGUAGE sql STABLE AS 'SELECT coalesce((SELECT at FROM public.test_clock), now())';";
    let functions = functions.replace("now()", "public.test_now()");
    let sql = sqlx::AssertSqlSafe(format!("{clock}{functions}"));
    sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    set_clock(admin, None).await;
}

/// In seconds; `None` for the real time.
pub(crate) async fn set_clock(admin: &mut PgConnection, at: Option<i64>) {
    let to = at.map_or("DELETE FROM public.test_clock".to_owned(), |at| {
        format!("DELETE FROM public.test_clock; INSERT INTO public.test_clock VALUES (to_timestamp({at}))")
    });
    let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(to));
    sql.execute(admin).await.unwrap();
}

/// The two tests share the database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn admin_and_grants() -> (PgConnection, Grants, String) {
    let url = std::env::var("ENO_OAUTH_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let grants = Grants {
        db: Db::connect(&config).await.unwrap(),
        fetch: Fetch::public().unwrap(),
        oauth: Arc::new(oauth()),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    install_functions(&mut admin).await;
    (admin, grants, url)
}

async fn start(admin: &mut PgConnection) {
    let start = include_str!("../tests/fixtures/oauth-grant-db-start.json");
    for sql in serde_json::from_str::<Vec<String>>(start).unwrap() {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

async fn waiting(admin: &mut PgConnection) -> bool {
    let waits = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
    sqlx::query_scalar::<_, i64>(waits)
        .fetch_one(admin)
        .await
        .unwrap()
        > 0
}

/// `ENO_OAUTH_DB="$(fleetdb <name>)"`: it is emptied. Not as recorded, because each step is one function of the database:
/// - a shop that is gone is a refusal and no error;
/// - the clearing leaves the key of a program alone (`k9`), which the TypeScript takes along if it looks like a grant nobody redeemed;
/// - what a replaced token was is read with the grant, so it cannot fail alone;
/// - a refresh that waited for a disconnect says "revoked", as every later one does.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_grants_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, grants, url) = admin_and_grants().await;
    let fixtures = [
        include_str!("../tests/fixtures/oauth-grant-db-1.jsonl"),
        include_str!("../tests/fixtures/oauth-grant-db-2.jsonl"),
    ];
    let mut count = 0;
    for line in fixtures.iter().flat_map(|fixture| fixture.lines()) {
        let scenario: Scenario = serde_json::from_str(line).unwrap();
        start(&mut admin).await;
        let mut world = World {
            grants: grants.clone(),
            base: DbTime::now().millis() / 1000,
            made: HashMap::new(),
            rows: HashMap::new(),
        };
        for (n, step) in scenario.steps.iter().enumerate() {
            let place = format!("{}, step {n} {}", scenario.name, step.r#do);
            if step.r#do == "sql" {
                for sql in &step.sql {
                    let sql = sqlx::raw_sql(world.sql(sql));
                    sql.execute(&mut admin).await.unwrap();
                }
                continue;
            }
            set_clock(&mut admin, Some(world.base + step.at)).await;
            let got = if let Some(hold) = &step.hold {
                let mut other = PgConnection::connect(&url).await.unwrap();
                sqlx::raw_sql("BEGIN").execute(&mut other).await.unwrap();
                let hold = sqlx::raw_sql(world.sql(hold));
                hold.execute(&mut other).await.unwrap();
                let release = async {
                    let mut tries = 0;
                    while !waiting(&mut admin).await {
                        tries += 1;
                        assert!(tries < 1000, "{place}: never waited");
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    sqlx::raw_sql("COMMIT").execute(&mut other).await.unwrap();
                };
                tokio::join!(world.run(step), release).0
            } else {
                world.run(step).await
            };
            assert_eq!(got.unwrap_or(json!("throws")), step.answer, "{place}");
            count += 1;
        }
        assert_eq!(
            world.left(&mut admin).await,
            scenario.left,
            "{}",
            scenario.name
        );
    }
    assert!(count > 300, "{count}");
}

/// What the TypeScript could not show in one step after another: many with the same token at once, and a visitor who leaves.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_of_many_wins_and_nobody_stops_half_way() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, grants, _) = admin_and_grants().await;
    set_clock(&mut admin, None).await;
    let mut world = World {
        grants: grants.clone(),
        base: DbTime::now().millis() / 1000,
        made: HashMap::new(),
        rows: HashMap::new(),
    };
    let step = |what: &str, code: &str, name: &str| Step {
        r#do: what.to_owned(),
        code: code.to_owned(),
        r#as: name.to_owned(),
        ..Step::default()
    };
    for round in 0..20 {
        start(&mut admin).await;
        world.run(&step("approve", "", "c1")).await.unwrap();
        world.run(&step("redeem", "c1", "t1")).await.unwrap();
        let token = world.value("t1");
        let ask = || Rotate {
            refresh_token: token.clone(),
            client_id: APP.to_owned(),
            scope: None,
            resource: None,
        };
        if round % 2 == 0 {
            let (a, b, c, d) = tokio::join!(
                grants.rotate_refresh(ask()),
                grants.rotate_refresh(ask()),
                grants.rotate_refresh(ask()),
                grants.rotate_refresh(ask())
            );
            let won = [a, b, c, d]
                .into_iter()
                .filter(|r| r.as_ref().unwrap().is_ok())
                .count();
            assert_eq!(won, 1);
            let living: i64 =
                sqlx::query_scalar(r#"SELECT count(*) FROM "ApiKey" WHERE "revokedAt" IS NULL"#)
                    .fetch_one(&mut admin)
                    .await
                    .unwrap();
            assert_eq!(living, 0, "the replay ended the grant");
        } else {
            let leaves =
                tokio::time::timeout(Duration::from_micros(200), grants.rotate_refresh(ask()));
            let _ = leaves.await;
            let mut kept = 0_i64;
            for _ in 0..400 {
                kept = sqlx::query_scalar(
                    "SELECT count(*) FROM kv_store WHERE key LIKE 'oauth:rt-prev:%'",
                )
                .fetch_one(&mut admin)
                .await
                .unwrap();
                if kept == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(kept, 1, "the refresh went on without its visitor");
        }
    }
}
