//! Against what `oracle/pure.ts` and `oracle/run.ts` recorded with the real TypeScript.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;
use js_compat::json;
use regress::Regex;
use sha2::{Digest, Sha256};

use super::*;

pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;
    use crate::ucp_ad_item::AdTarget;

    pub(super) static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
        LOG.lock().unwrap().push(context.into());
    }

    /// The setting of [`context`]: the target of an ad is the listing's row itself, as in `oracle/mocks.ts`. Every other test has the real one.
    pub(super) const ROW_IS_TARGET: &str = "TEST_ROW_IS_TARGET";

    pub(crate) async fn ad_target(cx: &Cx, id: &str) -> Result<Option<AdTarget>, cx::Error> {
        if cx.config.get(ROW_IS_TARGET).is_none() {
            return crate::ucp_ad_item::ad_target(cx, id).await;
        }
        let row: Option<(String, String, String)> = sqlx::query_as(
            r#"SELECT id, title, images FROM "Listing" WHERE id = $1 AND status = 'active' AND verified"#,
        )
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(row.map(|(listing_id, title, images)| AdTarget {
            listing_id,
            title,
            image: serde_json::from_str::<Vec<String>>(&images)
                .unwrap()
                .into_iter()
                .next(),
            url: String::new(),
        }))
    }
}

const P: &str = "https://agent.example/.well-known/ucp";
/// `T0` in `oracle/scenarios.ts`: 2026-11-28T03:00:00Z.
const T0: i64 = 1_795_834_800_000;

fn at(ms: i64) -> DbTime {
    DbTime::from_millis(T0 + ms).unwrap()
}

fn sha(text: &str) -> String {
    let digest = Sha256::digest(text);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn row(of: &Value) -> AdRow {
    let text = |name: &str| of[name].as_str().map(str::to_owned);
    let created_at = moment(of["createdAt"].as_str().unwrap()).unwrap();
    AdRow {
        id: text("id").unwrap(),
        listing_id: None,
        creative_id: None,
        seller_id: "s1".to_owned(),
        booked_by_key_id: String::new(),
        via: "bank".to_owned(),
        status: text("status").unwrap(),
        starts_at: None,
        ends_at: None,
        duration_sec: 0,
        amount: text("amount").unwrap(),
        asset: String::new(),
        network: String::new(),
        pay_to: String::new(),
        payment_id: String::new(),
        auth_from: String::new(),
        auth_nonce: String::new(),
        auth_valid_before: String::new(),
        signature: String::new(),
        payload_json: Value::Null,
        tx_hash: None,
        settlement_json: None,
        fail_reason: text("failReason"),
        impressions: 0,
        clicks: 0,
        created_at,
        updated_at: created_at,
    }
}

/// `ENO_UCP_PURE_FULL`: a longer recording of views, with the whole answers.
#[test]
fn views_as_in_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib_ucp-2-pure.jsonl");
    let full = std::env::var("ENO_UCP_PURE_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let site = Site::from_config(&Config::default());
    let mut seen = 0;
    for line in full.as_deref().unwrap_or(kept).lines() {
        let case: Value = json::parse(line).unwrap();
        let (of, want) = (&case[1], &case[2]);
        match case[0].as_str().unwrap() {
            "view" => {
                let s: Session = serde_json::from_value(of["s"].clone()).unwrap();
                let link: Option<Link> = serde_json::from_value(of["link"].clone()).unwrap();
                // What is stored for the other app has the same keys.
                assert_eq!(json!(s), of["s"]);
                assert_eq!(json!(link), of["link"]);
                let order = (!of["order"].is_null()).then(|| row(&of["order"]));
                let now = moment(of["now"].as_str().unwrap()).unwrap();
                let cfg = of["cfg"] == true;
                let got = checkout_view(&site, &s, link.as_ref(), order.as_ref(), now, cfg);
                let got = json::stringify(&got).unwrap();
                let short = sha(&got)[..16].to_owned();
                assert!(*want == got || *want == short, "{line}\n{got}");
            }
            "id" => {
                let parsed = parse_ad_id(of.as_str().unwrap());
                let parsed = parsed.map_or(Value::Null, |(id, period)| json!([id, period]));
                assert_eq!(parsed, *want, "{of}");
            }
            "words" => {
                let period = BankPeriod::parse(of[0].as_str().unwrap()).unwrap();
                let lang = if of[1] == "vi" { Lang::Vi } else { Lang::En };
                let got = json!([
                    ad_variant_id("L1", period),
                    ad_title("Căn hộ \"A\"", lang),
                    period_title(period, lang)
                ]);
                assert_eq!(got, *want, "{of}");
            }
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 80, "{seen}");
}

#[test]
fn ids_and_dates() {
    let id = format!("chk_{}", random::<16>());
    assert!(is_id(&id), "{id}");
    assert_ne!(id, format!("chk_{}", random::<16>()));
    assert_eq!(random::<9>().len(), 12);
    for no in [
        "",
        "chk_",
        "chk_nope",
        &id[1..],
        &format!("{id}\n"),
        &format!("{id}A"),
        &id.replace("chk", "CHK"),
        "chk_AAAAAAAAAAAAAAAAAAAAA+",
    ] {
        assert!(!is_id(no), "{no:?}");
    }
    let s = |expires_at: &str| Session {
        v: 1,
        id: id.clone(),
        profile: P.to_owned(),
        listing_id: "l1".to_owned(),
        period: BankPeriod::Week,
        title: String::new(),
        image: None,
        lang: Lang::En,
        created_at: at(0).to_string(),
        expires_at: expires_at.to_owned(),
    };
    // Math.max(1, Math.floor(ms / 1000))
    for (ms, left) in [
        (-5000, 1),
        (-1, 1),
        (0, 1),
        (999, 1),
        (1999, 1),
        (2000, 2),
        (86_399_999, 86_399),
    ] {
        let left_now = remaining(&s(&at(ms).to_string()), at(0)).unwrap();
        assert_eq!(left_now.as_secs(), left, "{ms}");
    }
    assert!(remaining(&s("soon"), at(0)).is_err());
    assert_eq!(LINKED_TTL_SEC, 11_577_600);
    assert_eq!(MATCH_WINDOW_MS, 3_196_800_000);
}

/// What is new in each run by its name, as `norm` in `oracle/run.ts`.
struct Norm(Vec<(Regex, &'static str)>);

impl Norm {
    fn new() -> Self {
        let rules = [
            (r"chk_(?!A{22}|nope|other)[\w-]{22}", "{chk}"),
            (r"\bc[a-z0-9]{24}\b", "{ad}"),
            (r"ENOAD [A-Z2-9]{6}", "{ref}"),
            (r#""token": ?"[\w-]{12}""#, r#""token":"{token}""#),
            (r"<svg .*?</svg>", "{svg}"),
        ];
        Self(
            rules
                .map(|(rule, name)| (Regex::new(rule).unwrap(), name))
                .into(),
        )
    }

    fn of(&self, text: &str) -> String {
        self.0.iter().fold(text.to_owned(), |text, (rule, name)| {
            let mut out = String::new();
            let mut end = 0;
            for found in rule.find_iter(&text) {
                out.push_str(&text[end..found.start()]);
                out.push_str(name);
                end = found.end();
            }
            out + &text[end..]
        })
    }
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

async fn rows(admin: &mut PgConnection, state: &Value, norm: &Norm) -> Vec<String> {
    let mut all = Vec::new();
    for sql in state.as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        let some: Vec<String> = sqlx::query_scalar(sql)
            .fetch_all(&mut *admin)
            .await
            .unwrap();
        all.extend(some.iter().map(|row| norm.of(row)));
    }
    all.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    all
}

fn said(result: Result<Option<Reply>, CheckoutFailure>) -> Value {
    match result {
        Ok(reply) => json!(reply),
        Err(CheckoutFailure::Refused(r)) => json!({ "refused": [r.code, r.message, r.path] }),
        Err(CheckoutFailure::Internal(_)) => "throws".into(),
    }
}

fn paid(result: Result<PayResult, AdError>) -> String {
    match result {
        // The view as text: its fields keep their order.
        Ok(Ok(order)) => format!(
            r#"{{"ok":true,"order":{}}}"#,
            json::stringify(&order).unwrap()
        ),
        Ok(Err(refusal)) => {
            let mut v = json!({ "ok": false, "status": refusal.status, "code": refusal.code });
            if let Some(reason) = refusal.reason {
                v["reason"] = reason.into();
            }
            v.to_string()
        }
        Err(_) => r#""throws""#.to_owned(),
    }
}

const SHOP: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001);

async fn act(
    cx: &Cx,
    call: &Value,
    now: DbTime,
    last: &mut String,
    shown: &(String, String),
) -> String {
    let word = |i: usize| call[i].as_str();
    let id = word(1).unwrap_or_default().replace("$c", last);
    let none = Value::Null;
    let body = |i: usize| call.get(i).unwrap_or(&none);
    let out = match word(0).unwrap() {
        "create" => {
            let made = create_checkout(cx, body(1), P, now).await;
            if let Ok(view) = &made {
                view["id"].as_str().unwrap().clone_into(last);
            }
            said(made.map(Some))
        }
        "get" => said(get_checkout(cx, &id, word(2).unwrap_or(P), now).await),
        "update" => said(update_checkout(cx, &id, body(2), word(3).unwrap_or(P), now).await),
        "complete" => {
            let body = Some(body(2)).filter(|body| *body != "$none");
            said(complete_checkout(cx, &id, body, word(3).unwrap_or(P), now).await)
        }
        "cancel" => said(cancel_checkout(cx, &id, word(2).unwrap_or(P), now).await),
        "summary" => {
            let summary = pay_summary(cx, &id, word(2), now).await;
            return summary.map_or(r#""throws""#.to_owned(), |s| json::stringify(&s).unwrap());
        }
        "pay" => {
            let listing = word(3).map(|l| if l == "$shown" { &shown.0 } else { l });
            let period = word(4).map(|p| if p == "$shown" { &shown.1 } else { p });
            let period = BankPeriod::parse(period.unwrap()).unwrap();
            return paid(pay_checkout(cx, &id, word(2), SHOP, listing.unwrap(), period, now).await);
        }
        other => panic!("{other}"),
    };
    json::stringify(&out).unwrap()
}

/// As `scripts/rust-login-reads.sql` has them; the recording's stand-ins would run with the rights of the caller.
const AS_THEIR_OWNER: &str = "ALTER FUNCTION public.desk_seller_ids(text[]) SECURITY DEFINER; ALTER FUNCTION public.teacher_shop_ids() SECURITY DEFINER";

fn database() -> String {
    let url = std::env::var("ENO_UCP_CHECKOUT_DB").unwrap();
    let own = url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_");
    assert!(own, "not a throwaway database");
    url
}

/// One test at a time: the lock goes with the connection.
async fn admin(url: &str) -> PgConnection {
    let mut admin = PgConnection::connect(url).await.unwrap();
    run(&mut admin, "SELECT pg_advisory_lock(1)").await;
    admin
}

fn owner(url: &str) -> DbConfig {
    DbConfig::new(url).unwrap().role_check(RoleCheck::Off)
}

/// The database as the platforms' calls have it. With `ENO_UCP_CHECKOUT_LOGIN` (`name:password`, a login made by `role.mjs`) it has the
/// rights that `grants.toml` gives and no more; else it is the owner.
fn service(url: &str) -> DbConfig {
    let Ok(login) = std::env::var("ENO_UCP_CHECKOUT_LOGIN") else {
        return owner(url);
    };
    let (name, _) = login.split_once(':').unwrap();
    eprintln!("as {name}");
    DbConfig::new(&url.replacen("//postgres@", &format!("//{login}@"), 1)).unwrap()
}

async fn context(db: DbConfig, env: &Map<String, Value>) -> Cx {
    let env = env
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .chain([(stand_in::ROW_IS_TARGET.to_owned(), "on".to_owned())]);
    Cx {
        db: Db::connect(&db).await.unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(env)),
    }
}

/// A scenario a line: every answer, what was logged, and all rows after each step, real bank orders among them. `ENO_UCP_CHECKOUT_DB` is
/// the database of `fleetdb shared-lib_ucp-2`; it is emptied. `ENO_UCP_CHECKOUT_FULL`: a longer recording instead of the kept one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn checkouts_as_in_typescript() {
    let url = database();
    let mut admin = admin(&url).await;
    let norm = Norm::new();
    let kept = include_str!("../tests/fixtures/shared-lib_ucp-2.jsonl");
    let full = std::env::var("ENO_UCP_CHECKOUT_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut lines = full.as_deref().unwrap_or(kept).lines();
    let head = json::parse(lines.next().unwrap()).unwrap();
    let brief = |text: &str| {
        let length = js_compat::text::utf16_len(text);
        if head["full"] == true || length < 200 {
            text.to_owned()
        } else {
            format!("{length} {}", &sha(text)[..12])
        }
    };
    for sql in head["seed"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
    run(&mut admin, AS_THEIR_OWNER).await;
    let (mut scenarios, mut steps) = (0, 0);
    for line in lines {
        let scenario = json::parse(line).unwrap();
        for sql in head["reset"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
        let mut env = head["env"].as_object().unwrap().clone();
        env.extend(scenario["env"].as_object().cloned().unwrap_or_default());
        let cx = context(service(&url), &env).await;
        // The pay page, which makes orders, is not among the calls of a platform.
        let page = context(owner(&url), &env).await;
        let mut before = Vec::new();
        let mut last = "chk_no".to_owned();
        for step in scenario["steps"].as_array().unwrap() {
            stand_in::LOG.lock().unwrap().clear();
            for sql in step["sql"].as_array().into_iter().flatten() {
                run(&mut admin, &sql.as_str().unwrap().replace("$c", &last)).await;
            }
            let shown: Option<(String, String)> = sqlx::query_as(
                "SELECT value->>'listingId', value->>'period' FROM kv_store WHERE key = $1",
            )
            .bind(session_key(&last))
            .fetch_optional(&mut admin)
            .await
            .unwrap();
            let shown = shown.unwrap_or((String::new(), "week".to_owned()));
            let now = at(step["ms"].as_i64().unwrap_or(0));
            let name = format!("{} {}", scenario["name"], step["call"]);
            let pays = step["call"][0] == "pay" || step["call"][0] == "summary";
            let cx = if pays { &page } else { &cx };
            let out = norm.of(&act(cx, &step["call"], now, &mut last, &shown).await);
            assert_eq!(brief(&out), step["out"], "{name}\n{out}");
            let logs = std::mem::take(&mut *stand_in::LOG.lock().unwrap());
            let none = json!([]);
            assert_eq!(json!(logs), *step.get("logs").unwrap_or(&none), "{name}");
            run(&mut admin, head["settle"].as_str().unwrap()).await;
            let state = rows(&mut admin, &head["state"], &norm).await;
            if state == before {
                assert_eq!(step.get("rows"), None, "{name}");
            } else {
                let short: Value = state.iter().map(|row| brief(row)).collect();
                assert_eq!(Some(&short), step.get("rows"), "{name} {state:#?}");
            }
            before = state;
            steps += 1;
        }
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        assert!(page.db.shutdown(Duration::from_secs(20)).await);
        scenarios += 1;
    }
    for sql in head["reset"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
    eprintln!("{scenarios} scenarios, {steps} steps");
    assert!(steps > 180, "{steps}");
}

/// Many at once on one checkout: one order at most, and Cancel and Pay never both win. Then a visitor who leaves while Pay works.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_slot_one_winner() {
    let url = database();
    let mut admin = admin(&url).await;
    let file = include_str!("../tests/fixtures/shared-lib_ucp-2.jsonl");
    let head = json::parse(file.lines().next().unwrap()).unwrap();
    for part in ["seed", "reset"] {
        for sql in head[part].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
    }
    run(&mut admin, AS_THEIR_OWNER).await;
    let cx = context(owner(&url), head["env"].as_object().unwrap()).await;
    let now = at(0);
    let body = json!({ "line_items": [{ "item": { "id": "ad:l1:week" } }] });
    let orders = r#"SELECT count(*) FROM "ListingAd" WHERE "payloadJson"->>'ucpCheckout' = $1"#;
    let press = |id: String| {
        let cx = cx.clone();
        async move { pay_checkout(&cx, &id, Some("s1"), SHOP, "l1", BankPeriod::Week, now).await }
    };
    let (mut canceled, mut bought) = (0, 0);
    for round in 0..24 {
        // The shop's hourly budget is not what is looked at.
        run(&mut admin, "DELETE FROM rl_window").await;
        let made = create_checkout(&cx, &body, P, now).await.unwrap();
        let id = made["id"].as_str().unwrap().to_owned();
        let stop = {
            let (cx, id) = (cx.clone(), id.clone());
            tokio::spawn(async move {
                if round % 3 == 0 {
                    return false;
                }
                let view = cancel_checkout(&cx, &id, P, now).await.unwrap().unwrap();
                view["status"] == "canceled"
            })
        };
        // From a press that is first to one that comes when the Cancel is done.
        let wait = if round % 3 == 0 { 0 } else { round * 3 };
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let presses = [0; 4].map(|_| tokio::spawn(press(id.clone())));
        let mut won = 0;
        for press in presses {
            match press.await.unwrap().unwrap() {
                Ok(_) => won += 1,
                Err(refusal) => {
                    assert!(["busy", "canceled"].contains(&refusal.code), "{refusal:?}")
                }
            }
        }
        let stopped = stop.await.unwrap();
        assert_eq!(stopped, won == 0, "round {round}");
        let made: i64 = sqlx::query_scalar(orders)
            .bind(&id)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(made, i64::from(!stopped), "round {round}");
        canceled += i32::from(stopped);
        bought += i32::from(!stopped);
    }
    eprintln!("{canceled} canceled, {bought} bought");
    assert!(canceled > 0 && bought > 0);

    run(&mut admin, "DELETE FROM rl_window").await;
    let made = create_checkout(&cx, &body, P, now).await.unwrap();
    let id = made["id"].as_str().unwrap().to_owned();
    let mut held = PgConnection::connect(&url).await.unwrap();
    run(
        &mut held,
        r#"BEGIN; LOCK TABLE "ListingAd" IN EXCLUSIVE MODE"#,
    )
    .await;
    let left = tokio::time::timeout(Duration::from_millis(900), press(id.clone())).await;
    assert!(left.is_err());
    run(&mut held, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    let linked: Option<String> =
        sqlx::query_scalar("SELECT value->>'orderId' FROM kv_store WHERE key = $1")
            .bind(link_key(&id))
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert!(linked.is_some());
    for sql in head["reset"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
}
