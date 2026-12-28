use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json;
use regress::Regex;

use super::*;
use crate::creative_gate::{CREATIVE_ADS_TESTING_NOTE, creative_ads_open};
use crate::x402_config::{testing::Server, x402_config};

/// The log, and what other units have not written yet. ⚠️ Take out `ad_currency` and `review_counts_here`, and their `cfg`s in `book.rs`,
/// when `currency.rs` and `review_jev.rs` have their bodies. `in_feed` stays: most scenarios were recorded with a filter this simple.
pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    pub(super) static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    pub(crate) fn log_error(error: ErrorInfo, context: Map<String, Value>) {
        let own = error.message.starts_with("ads:");
        let said = if own { error.message } else { String::new() };
        LOG.lock().unwrap().push(json!(["error", said, context]));
    }

    pub(crate) fn log_warn(said: &str, context: Map<String, Value>) {
        LOG.lock().unwrap().push(json!(["warn", said, context]));
    }

    pub(crate) fn ad_currency(asset: &str) -> AdCurrency {
        match asset {
            "VND" => AdCurrency::Vnd,
            _ => AdCurrency::Usdc,
        }
    }

    pub(crate) fn review_counts_here(model: &str, allow_provisional: bool) -> bool {
        !model.contains("@provisional") || allow_provisional
    }

    /// The row alone decides, unless the scenario names a desk: then the feed's own filter does.
    pub(crate) async fn in_feed(cx: &Cx, category: &str, id: &str) -> Result<bool, AdError> {
        if cx.config.get("NEXT_PUBLIC_ENO_EDITION").is_some() {
            return shown_in_feed(cx, category, id).await;
        }
        let shown = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
               WHERE l.id = $1 AND c.slug = $2 AND l.verified AND l.status = 'active')"#,
        );
        Ok(shown.bind(id).bind(category).fetch_one(&cx.db).await?)
    }
}

#[test]
fn small_rules() {
    // Calculated by the TypeScript: `paymentIdOf` and `settledBeforeBroadcast`, oracle/small.ts.
    let small: Value = json::parse(include_str!(
        "../tests/fixtures/shared-lib_ads-2-small.json"
    ))
    .unwrap();
    for case in small["ids"].as_array().unwrap() {
        let of = |i: usize| case[0][i].as_str().unwrap();
        let id = payment_id_of(of(0), of(1), of(2), of(3));
        assert_eq!(id, case[1], "{case}");
    }
    for case in small["reasons"].as_array().unwrap() {
        let reason = case[0].as_str().unwrap();
        assert_eq!(settled_before_broadcast(reason), case[1], "{case}");
    }
    for case in small["open"].as_array().unwrap() {
        let set = case[0].as_str().map(str::to_owned);
        let config = Config::new(set.map(|value| ("ADS_CREATIVE_OPEN".to_owned(), value)));
        assert_eq!(creative_ads_open(&config), case[1], "{case}");
    }
    let key = |listing: &str, creative: &str| {
        let target = AdTarget::of(Some(listing.to_owned()), Some(creative.to_owned()));
        target.map(|target| ad_lock_key(&target))
    };
    for case in small["locks"].as_array().unwrap() {
        let lock = key(case[0].as_str().unwrap(), case[1].as_str().unwrap());
        assert_eq!(lock, case[2].as_str().map(LockKey::text), "{case}");
    }
    let c = &small["constants"];
    assert_eq!(json!(AD_EXCLUDED_SUBCATEGORIES), c["excluded"]);
    assert_eq!(json!(AD_CREATIVE_MAX_HOURS), c["maxHours"]);
    assert_eq!(json!(APPROVAL_VALID_MS), c["approval"]);
    assert_eq!(json!(CREATIVE_ADS_TESTING_NOTE), c["note"]);
    let Refusal {
        status,
        code,
        message,
    } = CREATIVE_ADS_NOT_OPEN;
    let not_open = json!({ "status": status, "code": code, "message": message });
    assert_eq!(not_open, c["notOpen"]);
}

/// Times against the start of a scenario, in the fixture's words: `{s240}` a time in seconds, `{t240}` one as text.
#[derive(Clone, Copy)]
struct Clock(i64);

fn replace(text: &str, pattern: &str, with: impl Fn(&str, &str) -> String) -> String {
    let mut out = String::new();
    let mut end = 0;
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        out.push_str(&text[end..found.start()]);
        let part = found.captures.first().cloned().flatten();
        let part = part.map_or("", |range| &text[range]);
        out.push_str(&with(&text[found.range()], part));
        end = found.end();
    }
    out + &text[end..]
}

impl Clock {
    fn put(self, text: &str) -> String {
        replace(text, r"\{[st](-?\d+)\}", |whole, n| {
            let at = self.0 + n.parse::<i64>().unwrap();
            match whole.as_bytes()[1] {
                b's' => at.to_string(),
                _ => DbTime::from_millis(at * 1000).unwrap().to_string(),
            }
        })
    }

    fn put_all(self, value: &Value) -> Value {
        json::parse(&self.put(&json::stringify(value).unwrap())).unwrap()
    }

    fn norm(self, text: &str) -> String {
        let text = replace(text, r"\bc[a-z0-9]{24}\b", |_, _| "{id}".to_owned());
        let time = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z";
        let text = replace(&text, time, |t, _| {
            let since = at(t).millis() - self.0 * 1000;
            format!("{{t{}}}", (since + 60_000).div_euclid(120_000) * 120)
        });
        replace(&text, r"\b\d{10}\b", |n, _| {
            let since = n.parse::<i64>().unwrap() - self.0;
            if since.abs() < 20_000_000 {
                format!("{{s{since}}}")
            } else {
                n.to_owned()
            }
        })
    }

    fn norm_all(self, value: &Value) -> Value {
        json::parse(&self.norm(&json::stringify(value).unwrap())).unwrap()
    }
}

/// `toISOString()` read back.
fn at(text: &str) -> DbTime {
    let part = |from: usize, to: usize| text[from..to].parse::<i64>().unwrap();
    let month = time::Month::try_from(part(5, 7) as u8).unwrap();
    let day = time::Date::from_calendar_date(part(0, 4) as i32, month, part(8, 10) as u8).unwrap();
    let time = day.midnight().assume_utc()
        + time::Duration::seconds(part(11, 13) * 3600 + part(14, 16) * 60 + part(17, 19))
        + time::Duration::milliseconds(part(20, 23));
    DbTime::from(time)
}

fn sha(text: &str) -> String {
    let hash = digest(&SHA256, text.as_bytes());
    let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    hex[..12].to_owned()
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

struct Stage {
    db: Db,
    url: String,
    admin: PgConnection,
    server: Server,
    head: Value,
}

/// The database of `fleetdb shared-lib_ads-2` in `ENO_ADS_BOOK_DB`. It is emptied. One test at a time: the lock goes with the connection.
async fn stage(head: Value) -> Stage {
    let url = std::env::var("ENO_ADS_BOOK_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, "SELECT pg_advisory_lock(1)").await;
    for sql in head["seed"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
    Stage {
        db: Db::connect(&config).await.unwrap(),
        url,
        admin,
        server: Server::start(),
        head,
    }
}

impl Stage {
    /// Empty tables, and the settings `env` of a scenario.
    async fn reset(&mut self, env: &Value) -> (Cx, X402Config) {
        for sql in self.head["reset"].as_array().unwrap() {
            run(&mut self.admin, sql.as_str().unwrap()).await;
        }
        stand_in::LOG.lock().unwrap().clear();
        let to = |path: &str| format!("http://{}/{path}", self.server.at);
        let mut set = vec![
            ("X402_RPC_URL".to_owned(), to("rpc")),
            (
                "X402_PAY_TO".to_owned(),
                self.head["payload"]["accepted"]["payTo"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            ),
            ("X402_NETWORK".to_owned(), "eip155:84532".to_owned()),
            ("X402_FACILITATOR_URL".to_owned(), to("f")),
        ];
        for (name, value) in env.as_object().into_iter().flatten() {
            set.push((name.clone(), value.as_str().unwrap().to_owned()));
        }
        let config = Config::new(set);
        let env = |name: &str| config.get(name).map(str::to_owned);
        let cfg = x402_config(&env).unwrap().unwrap();
        let cx = Cx {
            db: self.db.clone(),
            fetch: self.server.http.clone(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(config),
        };
        (cx, cfg)
    }

    fn answers(&self, names: &Value) -> Vec<(u64, String)> {
        let answer = |name: &Value| {
            let answer = &self.head["answers"][name.as_str().unwrap()];
            let body = answer[1].as_str().unwrap().to_owned();
            (answer[0].as_u64().unwrap(), body)
        };
        names.as_array().into_iter().flatten().map(answer).collect()
    }

    fn payload(&self, clock: Clock, set: &Value) -> Value {
        let mut payload = clock.put_all(&self.head["payload"]);
        for change in set.as_array().into_iter().flatten() {
            let (parent, key) = change[0].as_str().unwrap().rsplit_once('/').unwrap();
            let parent = payload.pointer_mut(parent).unwrap();
            let parent = parent.as_object_mut().unwrap();
            if change[1] == "-" {
                parent.shift_remove(key);
            } else {
                parent.insert(key.to_owned(), change[1].clone());
            }
        }
        payload
    }

    fn request(&self, clock: Clock, cfg: &X402Config, o: &Value) -> BookRequest {
        let o = &clock.put_all(o);
        let text = |name: &str| o[name].as_str().map(str::to_owned);
        let listing = o.get("listing").is_some() || o.get("creative").is_some();
        BookRequest {
            cfg: cfg.clone(),
            key_id: "k1".to_owned(),
            seller_id: text("seller").unwrap_or_else(|| "s1".to_owned()),
            profile_id: text("profile"),
            listing_id: text("listing").or_else(|| (!listing).then(|| "l1".to_owned())),
            creative_id: text("creative"),
            raw_payload: o
                .get("raw")
                .cloned()
                .unwrap_or_else(|| self.payload(clock, &o["set"])),
            via: if o["via"] == "mcp" {
                Via::Mcp
            } else {
                Via::Http
            },
            hours: o["hours"].as_u64().map(|h| h as u32),
        }
    }

    async fn rows(&mut self, clock: Clock) -> Value {
        let sql = sqlx::AssertSqlSafe(self.head["state"].as_str().unwrap().to_owned());
        let rows: Vec<(String, String)> = sqlx::query_as(sql)
            .fetch_all(&mut self.admin)
            .await
            .unwrap();
        rows.iter()
            .map(|(a, c)| format!("{} {}", clock.norm(a), sha(&clock.norm(c))))
            .collect()
    }

    async fn act(&self, cx: &Cx, cfg: &X402Config, clock: Clock, step: &Value) -> Option<Value> {
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        if let Some(o) = step.get("book") {
            let request = self.request(clock, cfg, o);
            return book_ad(cx, request).await.ok().map(told);
        }
        if let Some(o) = step.get("reconcile") {
            let o = clock.put_all(o);
            let mut ad = ad_by_id(&cx.db, o[0].as_str().unwrap()).await.unwrap();
            if let Some(old) = o.get(3) {
                (ad.status, ad.updated_at) = (text(&old[0]), at(&text(&old[1])));
            }
            let now = at(o[1].as_str().unwrap());
            let after = reconcile_ad(cx, cfg, ad, now, o[2] == true).await;
            return after.ok().map(|ad| show(&ad));
        }
        if let Some(o) = step.get("sweep") {
            let usual = ReconcileOptions::default();
            let options = ReconcileOptions {
                seller_id: o["sellerId"].as_str().map(str::to_owned),
                limit: o["limit"].as_i64().unwrap_or(usual.limit),
                resettle: o["resettle"].as_bool().unwrap_or(usual.resettle),
            };
            let swept = reconcile_open_ads(cx, cfg, options).await.ok()?;
            return Some(json!(swept));
        }
        if let Some(o) = step.get("ads") {
            let own = (o[2] == true).then_some(cfg);
            let ads = shop_ads(cx, &text(&o[0]), o[1].as_i64().unwrap(), own).await;
            return Some(json::stringify(&ads.ok()?).unwrap().into());
        }
        if let Some(o) = step.get("listing") {
            let checked = check_ad_listing(cx, &text(&o[0]), &text(&o[1]))
                .await
                .ok()?;
            return Some(checked.map_or_else(|r| refusal("ok", false.into(), &r), |l| {
                json!({ "ok": true, "listing": { "id": l.id, "title": l.title, "categorySlug": l.category_slug, "subcategorySlug": l.subcategory_slug } })
            }));
        }
        if let Some(o) = step.get("creative") {
            let checked = check_ad_creative(cx, &text(&o[0]), &text(&o[1]))
                .await
                .ok()?;
            return Some(checked.map_or_else(
                |r| refusal("ok", false.into(), &r),
                |c| json!({ "ok": true, "creative": { "id": c.id, "contentHash": c.content_hash } }),
            ));
        }
        if let Some(o) = step.get("allowed") {
            return creative_ads_allowed(cx, o.as_str())
                .await
                .ok()
                .map(Value::from);
        }
        if let Some(o) = step.get("activate") {
            let o = clock.put_all(o);
            let from = match o[1].as_str() {
                Some("bank") => From::Bank {
                    payable_cancelled: &["expired", "cancelled_by_shop"],
                },
                _ => From::OpenX402,
            };
            let given = o[2].clone();
            let paid = move |payload: &Value| Paid {
                tx_hash: given["tx"].as_str().map(str::to_owned),
                settlement: None,
                payload: given.get("by").map(|by| {
                    let mut payload = payload.clone();
                    payload["confirmedBy"] = by.clone();
                    payload
                }),
            };
            let done = activate_row(cx, &text(&o[0]), from, paid, o[3].as_str().map(at)).await;
            return done.ok().map(|(ad, won)| json!([show(&ad), won]));
        }
        Some(Value::Null)
    }
}

fn show(ad: &AdRow) -> Value {
    json!([
        ad.id,
        ad.status,
        ad.fail_reason,
        ad.tx_hash,
        ad.starts_at,
        ad.ends_at
    ])
}

fn refusal(key: &str, value: Value, r: &Refusal) -> Value {
    json!({ key: value, "status": r.status, "code": r.code, "message": r.message })
}

/// As TypeScript's `BookResult`, with the settlement as text, because the order of its keys is shown.
fn told(result: BookResult) -> Value {
    let text = |s: Settlement| json::stringify(&s).unwrap();
    match result {
        BookResult::Booked {
            ad,
            settlement,
            replay,
        } => {
            json!({ "kind": "booked", "ad": show(&ad), "settlement": text(settlement), "replay": replay })
        }
        BookResult::Pending { ad } => json!({ "kind": "pending", "ad": show(&ad) }),
        BookResult::PaymentInvalid { reason } => {
            json!({ "kind": "payment_invalid", "reason": reason })
        }
        BookResult::PaymentFailed { reason, settlement } => {
            json!({ "kind": "payment_failed", "reason": reason, "settlement": settlement.map(text) })
        }
        BookResult::Refused(r) => refusal("kind", "refused".into(), &r),
        BookResult::Unavailable { message } => {
            json!({ "kind": "unavailable", "message": message })
        }
    }
}

/// The recording of `oracle/run.ts`; `ENO_ADS_BOOK_FULL` names another one, unpacked.
fn recording() -> Vec<Value> {
    match std::env::var("ENO_ADS_BOOK_FULL") {
        Ok(path) => read(&std::fs::read_to_string(path).unwrap()),
        Err(_) => read(concat!(
            include_str!("../tests/fixtures/shared-lib_ads-2.jsonl"),
            include_str!("../tests/fixtures/shared-lib_ads-2-2.jsonl")
        )),
    }
}

/// `‹n›` stands for a text of the first line.
fn read(text: &str) -> Vec<Value> {
    let (long, rest) = text.split_once('\n').unwrap();
    let long: Vec<String> = serde_json::from_str(long).unwrap();
    let whole = |line: &str| {
        // The last one was put in last.
        let line = long
            .iter()
            .enumerate()
            .rev()
            .fold(line.to_owned(), |line, (i, long)| {
                line.replace(&format!("‹{i}›"), long)
            });
        json::parse(&line).unwrap_or_else(|e| panic!("{e}: {line}"))
    };
    rest.lines().map(whole).collect()
}

/// Bookings, look-ups, sweeps, activations and figures: the answer, the questions to the facilitator and the chain, the log and the rows
/// are those of the TypeScript over Prisma.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_step_is_that_of_typescript() {
    let steps = play(recording()).await;
    assert!(steps > 200, "{steps}");
}

/// The same with the feed's own filter: hidden desks, the teachers, the edition, a desk that cannot be found.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_feed_decides_what_is_public() {
    let recorded = read(include_str!(
        "../tests/fixtures/shared-lib_ads-2-feed.jsonl"
    ));
    let steps = play(recorded).await;
    assert!(steps > 10, "{steps}");
}

async fn play(recorded: Vec<Value>) -> usize {
    let mut lines = recorded.into_iter();
    let mut stage = stage(lines.next().unwrap()).await;
    let mut steps = 0;
    for scenario in lines {
        let (cx, cfg) = stage.reset(&scenario["env"]).await;
        let clock = Clock(DbTime::now().millis().div_euclid(1000));
        let mut rows = json!([]);
        for step in scenario["steps"].as_array().unwrap() {
            steps += 1;
            let why = format!("{}: {step}", scenario["name"]);
            for sql in step["sql"].as_array().into_iter().flatten() {
                run(&mut stage.admin, &clock.put(sql.as_str().unwrap())).await;
            }
            let answers = stage.answers(&step["http"]);
            let given = answers.len();
            stage.server.give(answers);
            let answer = if let Some(during) = step["during"].as_array() {
                let mut other = PgConnection::connect(&stage.url).await.unwrap();
                run(&mut other, "BEGIN").await;
                for sql in during {
                    run(&mut other, &clock.put(sql.as_str().unwrap())).await;
                }
                let later = async {
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    run(&mut other, "COMMIT").await;
                };
                tokio::join!(stage.act(&cx, &cfg, clock, step), later).0
            } else {
                stage.act(&cx, &cfg, clock, step).await
            };
            let answer = answer.unwrap_or_else(|| "throws".into());
            assert_eq!(clock.norm_all(&answer), step["out"], "{why}");
            let asked = stage.server.asked();
            let left = given.saturating_sub(asked.len());
            assert_eq!(json!(left), step["left"], "{why}");
            let asked: Vec<String> = asked
                .iter()
                .map(|(head, body)| {
                    let at = head.split(' ').nth(1).unwrap().rsplit('/').next().unwrap();
                    let body = if at == "rpc" {
                        let mut call = json::parse(body).unwrap();
                        let range = call.pointer_mut("/params/0");
                        if let Some(range) = range.and_then(Value::as_object_mut) {
                            range.shift_remove("fromBlock");
                            range.shift_remove("toBlock");
                        }
                        json::stringify(&call).unwrap()
                    } else {
                        body.clone()
                    };
                    format!("{at} {}", sha(&clock.norm(&body)))
                })
                .collect();
            assert_eq!(json!(asked), step["asked"], "{why}");
            let logs = std::mem::take(&mut *stand_in::LOG.lock().unwrap());
            assert_eq!(clock.norm_all(&json!(logs)), step["logs"], "{why}");
            if let Some(changed) = step.get("rows") {
                rows = changed.clone();
            }
            assert_eq!(stage.rows(clock).await, rows, "{why}");
        }
    }
    steps
}

/// Only in Rust: each column lands in its own field; and a buyer who hangs up does not stop the booking.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn columns_and_a_buyer_who_leaves() {
    let mut stage = stage(recording().remove(0)).await;
    let (cx, cfg) = stage.reset(&Value::Null).await;
    let clock = Clock(DbTime::now().millis().div_euclid(1000));
    run(
        &mut stage.admin,
        r#"SELECT t_ad('{"id":"a","sellerId":"b","bookedByKeyId":"c","via":"d","status":"active","startsAt":"2026-01-01T00:00:00.001","endsAt":"2026-01-02T00:00:00.002","amount":"e","asset":"f","network":"g","payTo":"h","paymentId":"i","authFrom":"j","authNonce":"k","authValidBefore":"1","signature":"m","txHash":"n","settlementJson":{"o":1},"failReason":"p","impressions":1,"clicks":2,"createdAt":"2026-01-03","updatedAt":"2026-01-04","durationSec":3}'); SELECT t_listing('{"id":"l1"}')"#,
    )
    .await;
    let ad = ad_by_id(&cx.db, "a").await.unwrap();
    assert_eq!(
        format!("{ad:?}"),
        r#"AdRow { id: "a", status: "active", .. }"#
    );
    let texts = [
        &ad.seller_id,
        &ad.booked_by_key_id,
        &ad.via,
        &ad.amount,
        &ad.asset,
        &ad.network,
        &ad.pay_to,
        &ad.payment_id,
        &ad.auth_from,
        &ad.auth_nonce,
        &ad.auth_valid_before,
        &ad.signature,
    ];
    assert_eq!(texts.map(String::as_str).concat(), "bcdefghijk1m");
    let some = [
        &ad.listing_id,
        &ad.creative_id,
        &ad.tx_hash,
        &ad.fail_reason,
    ];
    assert_eq!(
        some.map(Option::as_deref),
        [Some("l1"), None, Some("n"), Some("p")]
    );
    assert_eq!([ad.impressions, ad.clicks, ad.duration_sec], [1, 2, 3]);
    let times = [
        ad.starts_at,
        ad.ends_at,
        Some(ad.created_at),
        Some(ad.updated_at),
    ];
    let first = at("2026-01-01T00:00:00.000Z").millis();
    let days = times.map(|t| t.unwrap().millis() - first);
    assert_eq!(days, [1, DAY_MS + 2, 2 * DAY_MS, 3 * DAY_MS]);
    assert_eq!(ad.settlement_json, Some(json!({ "o": 1 })));
    assert_eq!(ad.payload_json["x402Version"], 2);

    stage.server.give(stage.answers(&json!(["v", "s"])));
    // The activation waits for the lock when the buyer leaves.
    let mut other = PgConnection::connect(&stage.url).await.unwrap();
    run(
        &mut other,
        "BEGIN; SELECT pg_advisory_xact_lock(hashtext('listing-ad:l1'))",
    )
    .await;
    let request = stage.request(clock, &cfg, &json!({}));
    let left = tokio::time::timeout(Duration::from_millis(1200), book_ad(&cx, request)).await;
    assert!(left.is_err());
    run(&mut other, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(5)).await);
    let status: String =
        sqlx::query_scalar(r#"SELECT status FROM "ListingAd" WHERE "sellerId" = 's1'"#)
            .fetch_one(&mut stage.admin)
            .await
            .unwrap();
    assert_eq!(status, ACTIVE);
}

/// Only in Rust (decision 27). The target is judged first, and a payment
/// that has its row finds it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_nul_is_a_payment_of_the_wrong_shape() {
    let mut stage = stage(recording().remove(0)).await;
    let (cx, cfg) = stage.reset(&Value::Null).await;
    let clock = Clock(DbTime::now().millis().div_euclid(1000));
    run(&mut stage.admin, r#"SELECT t_listing('{"id":"l1"}')"#).await;
    let hidden = [
        json!(["/accepted/extra", { "name": "a\u{0}" }]),
        json!(["/resource", { "url": "\u{0}" }]),
        json!(["/extensions", { "a": { "b": [1, { "c\u{0}": null }] } }]),
        json!(["/payload/note", ["", "\u{0}"]]),
    ];
    let book = async |stage: &Stage, o: Value| {
        stage.server.give(stage.answers(&json!(["v", "s"])));
        let told = told(book_ad(&cx, stage.request(clock, &cfg, &o)).await.unwrap());
        (told, stage.server.asked().len())
    };
    for set in &hidden {
        let (told, asked) = book(&stage, json!({ "set": [set] })).await;
        let expected = json!({ "kind": "payment_invalid", "reason": "invalid_payload" });
        assert_eq!((told, asked), (expected, 0), "{set}");
    }
    let (told, asked) = book(&stage, json!({ "set": [&hidden[0]], "seller": "s2" })).await;
    assert_eq!((&told["code"], asked), (&json!("not_found"), 0));
    assert_eq!(stage.rows(clock).await, json!([]));

    let (told, asked) = book(&stage, json!({})).await;
    assert_eq!((&told["kind"], asked), (&json!("booked"), 2));
    let (told, asked) = book(&stage, json!({ "set": [&hidden[0]] })).await;
    let again = (&told["kind"], &told["replay"], asked);
    assert_eq!(again, (&json!("booked"), &json!(true), 0));
}
