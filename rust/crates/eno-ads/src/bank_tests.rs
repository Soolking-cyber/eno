use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{cx::Config, edition_scope::EditionScope};
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_listings::feed_query::Feeds;
use js_compat::json;
use regress::Regex;

use super::*;
use crate::{
    bank_config::tests::sha,
    dashboard::{Owner, open_orders},
    x402_config::testing::Server,
};

/// The log, the pushes and the mails are caught here.
pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    pub(super) static LOG: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    pub(super) static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    pub(crate) fn log_error(error: ErrorInfo, context: Map<String, Value>) {
        let own = error.message.starts_with("ads:");
        let said = if own { error.message } else { String::new() };
        LOG.lock().unwrap().push(json!(["error", said, context]));
    }

    pub(crate) fn log_info(said: &str, context: Map<String, Value>) {
        LOG.lock().unwrap().push(json!(["info", said, context]));
    }

    pub(crate) async fn send_push_to_profile(
        _: &Cx,
        id: Uuid,
        input: PushInput,
        delivery: &PushDelivery,
    ) -> Result<u32, DbError> {
        let plain = |text| match text {
            PushText::Plain(text) => text,
            PushText::Pair { .. } => panic!("one language"),
        };
        assert_eq!(*delivery, PushDelivery::default());
        assert_eq!((input.badge, input.silent, input.ring), (None, None, None));
        let (title, body) = (plain(input.title), input.body.map(plain));
        let push = json!(["push", id, title, body, input.url, input.tag]);
        SENT.lock().unwrap().push(push);
        if id.to_string().ends_with("dead") {
            return Err(sqlx::Error::RowNotFound.into());
        }
        Ok(1)
    }

    pub(crate) async fn send_mail(_: &Cx, mail: &MailMessage) -> bool {
        assert!(mail.headers.is_empty() && mail.attachments.is_empty() && mail.from_name.is_none());
        let mail = json!(["mail", mail.to, mail.subject, mail.text, mail.html]);
        SENT.lock().unwrap().push(mail);
        true
    }
}

/// What the recording had for the feed: the row itself, and a title that hides it.
struct Feed(Db);

impl CategoryFeed for Feed {
    async fn shown(&self, category: &str, ids: &[String]) -> Result<Vec<String>, AdError> {
        Ok(sqlx::query_scalar(
            r#"SELECT l.id FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
               WHERE l.verified AND l.status = 'active' AND c.slug = $1 AND NOT l.title LIKE 'hidden%' AND l.id = ANY($2)"#,
        )
        .bind(category)
        .bind(ids)
        .fetch_all(&self.0)
        .await?)
    }
}

const SHOP: &str = "00000000-0000-4000-8000-000000000001";

fn at(text: &Value) -> DbTime {
    DbTime::from_millis(date::parse(text.as_str().unwrap()).unwrap() as i64).unwrap()
}

fn replace(text: &str, pattern: &str, with: impl Fn(&str) -> Option<&'static str>) -> String {
    let mut out = String::new();
    let mut end = 0;
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        let whole = &text[found.range()];
        out.push_str(&text[end..found.start()]);
        out.push_str(with(whole).unwrap_or(whole));
        end = found.end();
    }
    out + &text[end..]
}

/// A reference that the recording chose, not chance.
fn seeded(reference: &str) -> bool {
    reference.starts_with("ENOAD SEED")
}

/// What is new in each run by its name.
fn norm(text: &str) -> String {
    let text = replace(text, r"\bc[a-z0-9]{24}\b", |_| Some("{id}"));
    let text = replace(&text, "ENOAD [A-Z2-9]{6}", |r| {
        (!seeded(r)).then_some("{ref}")
    });
    let now = DbTime::now().millis();
    let time = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z";
    replace(&text, time, |t| {
        let away = at(&t.into()).millis().abs_diff(now);
        (away < 3_600_000).then_some("{now}")
    })
}

fn norm_all(value: &Value) -> Value {
    json::parse(&norm(&json::stringify(value).unwrap())).unwrap()
}

fn short(text: &str) -> String {
    sha(text)[..12].to_owned()
}

/// Long answers as their hash, as `brief` in `oracle/run.ts`.
fn brief(value: Value) -> Value {
    let text = json::stringify(&value).unwrap();
    let length = js_compat::text::utf16_len(&text);
    if length > 900 {
        format!("{length} {}", short(&text)).into()
    } else {
        value
    }
}

fn digest(row: &str) -> Value {
    let v: Value = json::parse(row).unwrap();
    let word = |i: usize| v[i].as_str().unwrap_or("null").to_owned();
    format!("{} {} {} {}", word(0), word(6), word(7), short(row)).into()
}

fn bag(values: &[Value]) -> Value {
    let texts = values
        .iter()
        .map(|v| json::stringify(&norm_all(v)).unwrap());
    let mut texts: Vec<String> = texts.collect();
    texts.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    texts.iter().map(|t| json::parse(t).unwrap()).collect()
}

/// The code of a random reference is only known to be its own.
fn shown(cx: &Cx, view: &BankOrderView) -> Value {
    let mut v = json!(view);
    assert_eq!(
        serde_json::to_string(view).unwrap(),
        json::stringify(&v).unwrap()
    );
    if let Some(pay) = &view.pay {
        let order = &view.order;
        let own = bank_qr(
            &account(cx).unwrap(),
            order.amount_vnd as i64,
            &order.reference,
        );
        v["pay"]["qr_svg"] = if seeded(&order.reference) {
            short(&pay.qr_svg).into()
        } else {
            (own.unwrap().svg == pay.qr_svg).into()
        };
    }
    v
}

fn closed(why: Closed) -> Value {
    json!({ "ok": false, "status": why.status(), "code": why })
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

async fn rows(admin: &mut PgConnection, sql: &Value) -> Vec<String> {
    let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
    let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(admin).await.unwrap();
    let mut rows: Vec<String> = rows.iter().map(|row| norm(row)).collect();
    rows.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    rows
}

fn admin_row(o: AdminBankOrder) -> Value {
    json!({
        "id": o.id, "reference": o.reference, "status": o.status, "kind": o.kind, "target": o.target, "targetId": o.target_id,
        "sellerId": o.seller_id, "shop": o.shop, "period": o.period, "amountVnd": whole(o.amount_vnd).map_or(json!(o.amount_vnd), Value::from),
        "createdAt": o.created_at, "expiresAt": o.expires_at, "payerPaidAt": o.payer_paid_at,
    })
}

/// `None`: it failed.
async fn act(cx: &Cx, call: &Value, last: &mut String) -> Option<Value> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let words = |i: usize| text(&call[i]).unwrap_or_default();
    let id = match words(1).as_str() {
        "$last" => last.clone(),
        id => id.to_owned(),
    };
    let who = words(2);
    Some(match words(0).as_str() {
        "create" => {
            let o = &call[1];
            let made = create_bank_order(
                cx,
                NewOrder {
                    seller_id: o.get("seller").map_or_else(|| Some("s1".to_owned()), text),
                    profile_id: text(&o["profile"])
                        .unwrap_or(SHOP.to_owned())
                        .parse()
                        .unwrap(),
                    kind: Some(text(&o["kind"]).unwrap_or("listing".to_owned())),
                    listing_id: text(&o["listing"]),
                    creative_id: text(&o["creative"]),
                    period: text(&o["period"]),
                    ucp_checkout: text(&o["ucp"]),
                    now: at(&call[2]),
                },
            );
            match made.await.ok()? {
                Ok(view) => {
                    last.clone_from(&view.order.id);
                    json!({ "ok": true, "order": shown(cx, &view) })
                }
                Err(refusal) => {
                    let mut v =
                        json!({ "ok": false, "status": refusal.status, "code": refusal.code });
                    if let Some(reason) = refusal.reason {
                        v["reason"] = reason.into();
                    }
                    v
                }
            }
        }
        "get" => {
            let view = get_bank_order(cx, &id, &who, at(&call[3])).await.ok()?;
            view.map_or(Value::Null, |view| shown(cx, &view))
        }
        "shop" => {
            let orders = json!(shop_bank_orders(cx, &id, at(&call[2])).await.ok()?);
            assert_eq!(orders, read_with_a_session(cx, &id, at(&call[2])).await);
            orders
        }
        // The feed's own filter where the scenario names an edition, as `in_feed` in `book_tests.rs`.
        "eligible" => json!(if cx.config.get("NEXT_PUBLIC_ENO_EDITION").is_some() {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
            let edition = EditionScope::new(cx.db.clone(), &edition.unwrap());
            let feeds = Feeds::new(cx, edition);
            ad_eligible_listings(cx, &feeds, &id).await.ok()?
        } else {
            let feed = Feed(cx.db.clone());
            ad_eligible_listings(cx, &feed, &id).await.ok()?
        }),
        "cancel" => match cancel_bank_order(cx, &id, &who, at(&call[3])).await.ok()? {
            Ok(view) => json!({ "ok": true, "order": shown(cx, &view) }),
            Err(why) => closed(why),
        },
        "payer" => match mark_payer_paid(cx, &id, &who, at(&call[3])).await.ok()? {
            Ok((view, already)) => {
                json!({ "ok": true, "order": shown(cx, &view), "already": already })
            }
            Err(why) => closed(why),
        },
        "admin" => {
            let all = admin_bank_orders(cx, at(&call[1])).await.ok()?;
            all.into_iter().map(admin_row).collect()
        }
        "adminIds" => {
            let all = admin_bank_orders(cx, at(&call[1])).await.ok()?;
            let ids: Vec<String> = all.into_iter().map(|o| o.id).collect();
            ids.join(" ").into()
        }
        "paid" => {
            let started = || {
                let mut sent = stand_in::SENT.lock().unwrap();
                sent.push(json!(["invalidate"]));
            };
            let marked = mark_bank_order_paid(cx, &id, &who, at(&call[3]), started);
            match marked.await.ok()? {
                Ok(marked) => json!(marked),
                Err(why) => closed(why),
            }
        }
        "close" => match admin_cancel_bank_order(cx, &id, &who).await.ok()? {
            Ok(already) => json!({ "ok": true, "already": already }),
            Err(why) => closed(why),
        },
        "cover" => {
            let images = call[1].as_array().unwrap().iter();
            images.map(|v| json!(cover_photo(v.as_str()))).collect()
        }
        other => panic!("{other}"),
    })
}

/// The same list by the function that wants the owner's session.
async fn read_with_a_session(cx: &Cx, seller_id: &str, now: DbTime) -> Value {
    let owner = sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#);
    let owner: Option<Uuid> = owner.bind(seller_id).fetch_one(&cx.db).await.unwrap();
    let owner = owner.unwrap();
    for sql in [
        "INSERT INTO auth.users (id) VALUES ($1) ON CONFLICT DO NOTHING",
        "INSERT INTO auth.sessions (id, user_id) VALUES ($1, $1) ON CONFLICT DO NOTHING",
    ] {
        let done = sqlx::query(sql).bind(owner);
        done.execute(cx.db.one_write()).await.unwrap();
    }
    let owner = Owner {
        person: owner,
        session: Some(owner),
    };
    json!(open_orders(&cx.db, owner, now).await.unwrap())
}

/// What `oracle/run.ts` recorded with the real TypeScript over Prisma, a scenario a line: every answer, what was sent and logged, and all
/// rows after each step. `ENO_ADS_BANK_DB` is the database of `fleetdb shared-lib_ads-1`; it is emptied. `ENO_ADS_BANK_FULL`: a longer
/// recording instead of the kept one. `shared-lib_ads-1-feed.jsonl` was recorded with the feed's own filter.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn orders_as_in_typescript() {
    let url = std::env::var("ENO_ADS_BANK_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let kept = [
        include_str!("../tests/fixtures/shared-lib_ads-1.jsonl"),
        include_str!("../tests/fixtures/shared-lib_ads-1-2.jsonl"),
        include_str!("../tests/fixtures/shared-lib_ads-1-feed.jsonl"),
    ];
    let files: Vec<String> = match std::env::var("ENO_ADS_BANK_FULL") {
        Ok(path) => vec![std::fs::read_to_string(path).unwrap()],
        Err(_) => kept.map(str::to_owned).into(),
    };
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let server = Server::start();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // One test at a time: the lock goes with the connection.
    run(&mut admin, "SELECT pg_advisory_lock(1)").await;
    let mut steps = 0;
    for file in files {
        let mut lines = file.lines().map(|line| json::parse(line).unwrap());
        let head = lines.next().unwrap();
        for sql in head["seed"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
        for scenario in lines {
            for sql in head["reset"].as_array().unwrap() {
                run(&mut admin, sql.as_str().unwrap()).await;
            }
            let mut env = head["env"].as_object().unwrap().clone();
            env.extend(scenario["env"].as_object().cloned().unwrap_or_default());
            let set = env
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()));
            let set = Arc::new(Config::new(set));
            let (mut before, mut rung) = (Vec::new(), Vec::new());
            let mut last = "no".to_owned();
            for step in scenario["steps"].as_array().unwrap() {
                stand_in::LOG.lock().unwrap().clear();
                stand_in::SENT.lock().unwrap().clear();
                let put = |sql: &Value| sql.as_str().unwrap().replace("$last", &last);
                for sql in step["sql"].as_array().into_iter().flatten() {
                    run(&mut admin, &put(sql)).await;
                }
                // Its end waits for all work after the answer.
                let db = Db::connect(&config).await.unwrap();
                let cx = Cx {
                    db: db.clone(),
                    fetch: server.http.clone(),
                    bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
                    storage: None,
                    config: set.clone(),
                };
                let during = step["during"].as_array();
                let mut other = None;
                if let Some(sqls) = during {
                    let mut held = PgConnection::connect(&url).await.unwrap();
                    run(&mut held, "BEGIN").await;
                    for sql in sqls {
                        run(&mut held, &put(sql)).await;
                    }
                    other = Some(held);
                }
                let commit = async {
                    if let Some(held) = &mut other {
                        tokio::time::sleep(Duration::from_millis(1200)).await;
                        run(held, "COMMIT").await;
                    }
                };
                let call = &step["call"];
                let out = if step["twice"] == true {
                    let (mut one, mut two) = (last.clone(), last.clone());
                    let (one, two) =
                        tokio::join!(act(&cx, call, &mut one), act(&cx, call, &mut two));
                    Some(bag(&[one.unwrap(), two.unwrap()]))
                } else {
                    tokio::join!(act(&cx, call, &mut last), commit).0
                };
                assert!(db.shutdown(Duration::from_secs(20)).await);

                let name = format!("{} {call}", scenario["name"]);
                let out = out.map_or("throws".into(), |out| brief(norm_all(&out)));
                assert_eq!(out.to_string(), step["out"].to_string(), "{name}");
                let none = json!([]);
                let sent = bag(&stand_in::SENT.lock().unwrap());
                assert_eq!(sent, *step.get("sent").unwrap_or(&none), "{name}");
                let logs = bag(&stand_in::LOG.lock().unwrap());
                // `activate_row` writes a line of its own, which its tests look at.
                let mut said = step.get("logs").unwrap_or(&none).clone();
                let own = |line: &Value| line[2]["op"] != "ads.creative-removed-paid";
                said.as_array_mut().unwrap().retain(own);
                assert_eq!(logs, said, "{name}");

                let state = rows(&mut admin, &head["state"]).await;
                if state != before && step["quiet"] != true {
                    let state: Value = state.iter().map(|row| digest(row)).collect();
                    let raw = rows(&mut admin, &head["state"]).await;
                    assert_eq!(Some(&state), step.get("rows"), "{name} {raw:#?}");
                } else if step["quiet"] != true {
                    assert_eq!(step.get("rows"), None, "{name}");
                }
                before = state;
                let bells = rows(&mut admin, &head["bells"]).await;
                if bells == rung {
                    assert_eq!(step.get("bells"), None, "{name}");
                } else {
                    let now: Value = bells.iter().map(|row| short(row)).collect();
                    assert_eq!(Some(&now), step.get("bells"), "{name} {bells:#?}");
                }
                rung = bells;
                steps += 1;
            }
        }
        for sql in head["reset"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
    }
    assert!(steps > 150, "{steps}");
}

/// A shop that closes the page does not stop its order half way.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves_stops_nothing() {
    let url = std::env::var("ENO_ADS_BANK_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"));
    let file = include_str!("../tests/fixtures/shared-lib_ads-1.jsonl");
    let head = json::parse(file.lines().next().unwrap()).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // One test at a time: the lock goes with the connection.
    run(&mut admin, "SELECT pg_advisory_lock(1)").await;
    for sql in ["seed", "reset"].map(|part| head[part].as_array().unwrap()) {
        for sql in sql {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
    }
    run(&mut admin, r#"SELECT t_ad('{"id":"a1"}')"#).await;
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let set = [("ADMIN_EMAILS".to_owned(), "owner@example.com".to_owned())];
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: Server::start().http.clone(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(set)),
    };
    let mut held = PgConnection::connect(&url).await.unwrap();
    run(
        &mut held,
        r#"BEGIN; SELECT 1 FROM "ListingAd" WHERE id = 'a1' FOR UPDATE"#,
    )
    .await;
    let now = at(&"2026-11-26T03:00:00Z".into());
    let press = mark_payer_paid(&cx, "a1", "s1", now);
    let left = tokio::time::timeout(Duration::from_millis(700), press).await;
    assert!(left.is_err());
    run(&mut held, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let said: Option<String> =
        sqlx::query_scalar(r#"SELECT "payloadJson"->>'payerPaidAt' FROM "ListingAd""#)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(said, Some(now.to_string()));
    let bells: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Notification""#)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(bells, 1);
}
