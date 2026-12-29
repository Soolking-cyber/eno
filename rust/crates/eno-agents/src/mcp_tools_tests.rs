//! Against what `oracle/zod.ts` and `oracle/handlers.ts` recorded from the TypeScript.

use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::bulk::BulkRowResult;
use eno_listings::sync::{SyncAction, SyncRowResult};
use js_compat::json::{parse, stringify};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

use super::*;

const ISSUER: &str = "https://eno.vn";
const P1: &str = "11111111-1111-4111-8111-111111111111";

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../tests/fixtures/shared-lib_mcp-5-", $name))
    };
}

/// `{"$repeat": [n, x]}` stands for n times x.
fn expand(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(expand).collect()),
        Value::Object(mut map) => match map.shift_remove("$repeat") {
            Some(Value::Array(pair)) => {
                let n = pair[0].as_u64().unwrap();
                Value::Array((0..n).map(|_| expand(pair[1].clone())).collect())
            }
            _ => Value::Object(map.into_iter().map(|(k, v)| (k, expand(v))).collect()),
        },
        other => other,
    }
}

#[test]
fn the_contract_reads() {
    let names: Vec<&str> = SHOP.tools.iter().map(|tool| tool.def.name).collect();
    assert_eq!(names.len(), 15);
    assert_eq!(names[0], "get_shop");
    assert_eq!(names[14], "delete_webhook");
    assert_eq!(SHOP.listed.len(), 15);
    assert!(SHOP.provider_licence_required.starts_with("This reads as"));
    assert_eq!(SHOP.delete_hold_messages.len(), 3);
    let def = shop_tool("register_webhook").unwrap();
    assert_eq!(def.scope, ToolScope::ListingsWrite);
    assert!(def.annotations.destructive_hint && !def.title.is_empty());
    assert_eq!(
        shop_tool("analytics_summary").unwrap().scope,
        ToolScope::AnalyticsRead
    );
    assert!(shop_tool("send_message").is_none());
    let meta: Vec<&str> = SHOP
        .listed
        .iter()
        .filter(|tool| tool.get("_meta").is_some())
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(meta, ["list_listings", "get_listing"]);
    assert!(SHOP.listed.iter().all(|tool| tool.get("scope").is_none()));
}

#[test]
fn arguments_are_read_as_zod_reads_them() {
    let recorded = [fixture!("zod-1.jsonl"), fixture!("zod-2.jsonl")];
    let mut seen = 0;
    for line in recorded.iter().flat_map(|part| part.lines()) {
        let case = parse(line).unwrap();
        let tool = case["tool"].as_str().unwrap();
        let ours = validate(tool, expand(case["args"].clone()));
        let text = |issues: &[Issue]| {
            let each: Vec<String> = issues
                .iter()
                .map(|i| format!("{}: {}", i.path, i.message))
                .collect();
            each.join("; ")
        };
        if let Some(ok) = case.get("ok") {
            let args = Value::Object(ours.unwrap_or_else(|e| panic!("{line}: {}", text(&e))).args);
            if let Some(rows) = ok.get("$rows") {
                let list = args["listings"].as_array().unwrap();
                assert_eq!(list.len() as u64, rows.as_u64().unwrap(), "{line}");
                assert_eq!(
                    stringify(&list[0]).unwrap(),
                    stringify(&ok["$first"]).unwrap()
                );
            } else {
                assert_eq!(stringify(&args).unwrap(), stringify(ok).unwrap(), "{line}");
            }
        } else {
            let issues = ours.err().unwrap_or_else(|| panic!("accepted: {line}"));
            let said = text(&issues);
            if let Some(err) = case.get("err") {
                assert_eq!(said, err.as_str().unwrap(), "{line}");
            } else {
                assert_eq!(issues.len() as u64, case["n"].as_u64().unwrap(), "{line}");
                assert!(said.starts_with(case["head"].as_str().unwrap()), "{line}");
                assert!(said.ends_with(case["tail"].as_str().unwrap()), "{line}");
            }
        }
        seen += 1;
    }
    assert!(seen > 900, "{seen}");
}

#[test]
fn limits_and_addresses() {
    // What `pageLimitArg` and `absoluteAssetUrl` answered.
    let limits = [
        (None, None),
        (Some(0.0), Some("1")),
        (Some(1.0), Some("1")),
        (Some(-5.0), Some("1")),
        (Some(20.9), Some("20")),
        (Some(1e21), Some("1000")),
        (Some(1e-7), Some("1")),
        (Some(1001.0), Some("1000")),
        (Some(2.5), Some("2")),
        (Some(-0.5), Some("1")),
        (Some(-1e300), Some("1")),
        (Some(f64::NAN), None),
    ];
    for (asked, want) in limits {
        assert_eq!(page_limit_arg(asked).as_deref(), want, "{asked:?}");
    }
    let urls = [
        ("", ""),
        ("/", "https://eno.vn/"),
        ("//", "https://"),
        ("/listings/a.png", "https://eno.vn/listings/a.png"),
        ("//cdn.example/c.png", "https://cdn.example/c.png"),
        ("https://x.test/a", "https://x.test/a"),
        ("relative.png", "relative.png"),
        ("data:image/png;base64,AA", "data:image/png;base64,AA"),
        (" /a", " /a"),
        ("\\a", "\\a"),
    ];
    for (url, want) in urls {
        assert_eq!(absolute_asset_url(ISSUER, url), want, "{url}");
    }
    let args = validate("get_listing", json!({ "id": "someone" })).unwrap();
    assert_eq!(
        format!("{args:?}"),
        "ShopArgs { tool: \"get_listing\", .. }"
    );
}

/// The names of `toolDescriptors()`, in its order.
#[test]
fn every_tool_is_listed_in_the_order_of_typescript() {
    let names: Vec<&str> = tool_descriptors()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let recorded = parse(fixture!("names.json")).unwrap();
    assert_eq!(json!(names), recorded);
    assert_eq!(tool_descriptors()[..15], SHOP.listed[..]);
}

// ── Replay ───────────────────────────────────────────────────────────────────────

/// The writes of other units, answering what the scenario says and noting what they got.
struct Fake {
    spec: Value,
    calls: Arc<Mutex<Vec<Value>>>,
}

impl Fake {
    fn note(&self, call: Value) {
        self.calls.lock().unwrap().push(call);
    }

    fn answer(&self, key: &str) -> Result<Value, Error> {
        let answer = self.spec.get(key).cloned().unwrap_or(Value::Null);
        if answer.get("fault").is_some() {
            return Err(Error::Other("boom".to_owned()));
        }
        Ok(answer)
    }
}

fn seller_json(seller: &BulkSeller) -> Value {
    json!({ "id": seller.id, "ownerId": seller.owner_id, "trustTier": seller.trust_tier, "trustScore": seller.trust_score })
}

impl Cores for Fake {
    async fn create(&self, input: NewListing) -> Result<CreatedListing, CreateFail> {
        let mut seller = seller_json(&input.seller);
        seller["phone"] = json!(input.seller_phone);
        let c = &input.category;
        let category = json!({ "id": c.id, "slug": c.slug, "name": c.name, "nameVi": c.name_vi });
        self.note(json!(["create", {
            "seller": seller, "guestCreate": false, "category": category,
            "title": input.title, "price": input.price, "body": input.body,
        }]));
        let answer = self.answer("create").map_err(CreateFail::Fault)?;
        if let Some(publish) = answer.get("publish") {
            let code: PublishBlockCode = serde_json::from_value(publish[0].clone()).unwrap();
            return Err(CreateFail::Publish(PublishBlocked {
                code,
                detail: publish[1].as_str().map(str::to_owned),
            }));
        }
        Ok(CreatedListing {
            id: string_of(&answer, "id"),
            verified: answer["verified"] == true,
            held: answer["held"] == true,
        })
    }

    async fn update(&self, id: &str, body: &Map<String, Value>) -> Result<Edited, Error> {
        self.note(json!(["update", id, body]));
        Ok(edited_from(&self.answer("update")?))
    }

    async fn set_status(&self, id: &str, status: &str) -> Result<StatusSet, Error> {
        self.note(json!(["status", id, status]));
        let answer = self.answer("status")?;
        Ok(if answer["ok"] == true {
            StatusSet::Now(string_of(&answer, "status"))
        } else {
            StatusSet::Refused {
                error: string_of(&answer, "error"),
                detail: answer["detail"].as_str().map(str::to_owned),
            }
        })
    }

    async fn delete(&self, id: &str) -> Result<Removed, Error> {
        self.note(json!(["delete", id]));
        Ok(removed_from(&self.answer("delete")?))
    }

    async fn import(&self, seller: &BulkSeller, rows: &[BulkRow]) -> Result<BulkOutcome, Error> {
        let rows: Vec<&Value> = rows.iter().map(|row| &row.0).collect();
        self.note(json!(["import", seller_json(seller), rows]));
        let answer = self.answer("import")?;
        let owned = |v: &Value| v.as_str().map(str::to_owned);
        let count = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
        Ok(BulkOutcome {
            created: count(&answer["created"]),
            failed: count(&answer["failed"]),
            results: answer["results"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| BulkRowResult {
                    row: count(&r["row"]),
                    id: owned(&r["id"]),
                    external_id: owned(&r["external_id"]),
                    error: owned(&r["error"]),
                })
                .collect(),
            image_budget_reached: false,
            blocked: answer["blocked"]
                .as_str()
                .and_then(IdentityBlockCode::parse),
        })
    }

    async fn sync(
        &self,
        seller: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> Result<SyncOutcome, Error> {
        let rows: Vec<&Value> = rows.iter().map(|row| &row.0).collect();
        let mode = match mode {
            SyncMode::Full => "full",
            SyncMode::Partial => "partial",
        };
        self.note(json!(["sync", seller_json(seller), rows, mode]));
        let answer = self.answer("sync")?;
        let owned = |v: &Value| v.as_str().map(str::to_owned);
        let count = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
        Ok(SyncOutcome {
            created: count(&answer["created"]),
            updated: count(&answer["updated"]),
            retired: answer["retired"].as_u64().unwrap(),
            failed: count(&answer["failed"]),
            results: answer["results"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| SyncRowResult {
                    external_id: owned(&r["external_id"]),
                    id: owned(&r["id"]),
                    action: match r["action"].as_str().unwrap() {
                        "created" => SyncAction::Created,
                        "updated" => SyncAction::Updated,
                        _ => SyncAction::Failed,
                    },
                    error: owned(&r["error"]),
                    detail: owned(&r["detail"]),
                })
                .collect(),
            blocked: answer["blocked"]
                .as_str()
                .and_then(IdentityBlockCode::parse),
        })
    }

    async fn rehost(&self, url: &str, _seller: &str) -> Option<String> {
        self.note(json!(["rehost", url]));
        match self.spec.get("rehost").and_then(|map| map.get(url)) {
            Some(stored) => stored.as_str().map(str::to_owned),
            None => Some(url.to_owned()),
        }
    }

    async fn claim(&self, fresh: &[String]) {
        self.note(json!(["claim", fresh]));
    }

    async fn discard(&self, fresh: &[String]) {
        self.note(json!(["discard", fresh]));
    }

    fn created(&self, ids: Vec<String>, seller: &str) {
        self.note(json!(["created", "listing.created", ids, seller]));
    }
}

fn outcome(result: Result<Value, ToolFailure>) -> Value {
    match result {
        Ok(value) => json!({ "ok": value }),
        Err(ToolFailure::Tool(e)) => {
            let detail = e.detail.filter(|d| !d.is_empty());
            json!({ "err": [e.code, e.message, detail] })
        }
        Err(ToolFailure::Publish(blocked)) => {
            json!({ "publish": [blocked.code.as_str(), blocked.detail] })
        }
        Err(ToolFailure::Internal(_) | ToolFailure::PaymentRequired(_)) => {
            json!({ "internal": true })
        }
    }
}

/// A webhook made now has a random id and the time of now.
fn scrub(value: &mut Value, ids: &[String]) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| scrub(item, ids)),
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                let now =
                    key == "created_at" && inner.as_str().is_some_and(|s| !s.starts_with("2026-0"));
                if now {
                    *inner = json!("<now>");
                } else {
                    scrub(inner, ids);
                }
            }
        }
        Value::String(s) if ids.contains(s) => *value = json!("<id>"),
        _ => {}
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn calls_answer_as_typescript_on_the_same_rows() {
    let url = std::env::var("SHARED_LIB_MCP5_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut sql = PgConnection::connect(&url).await.unwrap();
    for statement in fixture!("seed.sql")
        .split(";\n")
        .filter(|s| !s.trim().is_empty())
    {
        sqlx::query(AssertSqlSafe(statement.to_owned()))
            .execute(&mut sql)
            .await
            .unwrap();
    }
    // The shop and the webhooks are found by the key.
    let keys = format!(
        r#"INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes)
           SELECT 'k-' || id, id, '{P1}', 'n', 'k-' || id, 'k-' || id, '' FROM "Seller""#
    );
    let keys = sqlx::query(AssertSqlSafe(keys)).execute(&mut sql).await;
    assert!(keys.unwrap().rows_affected() > 5);
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let settings = [
        ("NEXT_PUBLIC_APP_URL", ISSUER),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ];
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let recorded = [fixture!("calls-1.jsonl"), fixture!("calls-2.jsonl")];
    let (mut seen, mut ids) = (0, Vec::new());
    for line in recorded.iter().flat_map(|part| part.lines()) {
        let case = parse(line).unwrap();
        if let Some(hooks) = case.get("hooks") {
            let rows = sqlx::query(r#"SELECT "sellerId", url, events, enabled FROM "WebhookEndpoint" ORDER BY "sellerId", url, events"#)
                .fetch_all(&mut sql)
                .await
                .unwrap();
            let ours: Vec<Value> = rows
                .iter()
                .map(|r| json!({ "s": r.get::<String, _>(0), "url": r.get::<String, _>(1), "events": r.get::<String, _>(2), "enabled": r.get::<bool, _>(3) }))
                .collect();
            assert_eq!(&json!(ours), hooks);
            continue;
        }
        if let Some(sellers) = case.get("sellers") {
            let rows = sqlx::query(
                r#"SELECT id, name, bio, location, "avatarUrl", phone FROM "Seller" ORDER BY id"#,
            )
            .fetch_all(&mut sql)
            .await
            .unwrap();
            let ours: Vec<Value> = rows
                .iter()
                .map(|r| json!({ "id": r.get::<String, _>(0), "name": r.get::<String, _>(1), "bio": r.get::<Option<String>, _>(2), "location": r.get::<Option<String>, _>(3), "avatarUrl": r.get::<Option<String>, _>(4), "phone": r.get::<Option<String>, _>(5) }))
                .collect();
            assert_eq!(&json!(ours), sellers);
            continue;
        }
        let tool = case["tool"].as_str().unwrap();
        let args = match case.get("repeat") {
            Some(repeat) => expand(json!({ "listings": { "$repeat": repeat } })),
            None => case["args"].clone(),
        };
        let parsed = validate(tool, args).unwrap_or_else(|e| panic!("{line}: {e:?}"));
        let auth = ApiAuth {
            key_id: format!("k-{}", case["seller"].as_str().unwrap_or("s1")),
            seller_id: case["seller"].as_str().unwrap_or("s1").to_owned(),
            profile_id: Uuid::parse_str(case["profile"].as_str().unwrap_or(P1)).unwrap(),
            scopes: Default::default(),
        };
        let calls = Arc::new(Mutex::new(Vec::new()));
        let fake = Fake {
            spec: case["spec"].clone(),
            calls: calls.clone(),
        };
        let mut result = outcome(call_with(&cx, fake, &auth, parsed).await);
        if tool == "register_webhook"
            && let Some(id) = result["ok"]["webhook"]["id"].as_str()
        {
            ids.push(id.to_owned());
        }
        let mut made = Value::Array(calls.lock().unwrap().clone());
        scrub(&mut result, &ids);
        scrub(&mut made, &ids);
        assert_eq!(
            stringify(&result).unwrap(),
            stringify(&case["res"]).unwrap(),
            "{line}"
        );
        assert_eq!(
            stringify(&made).unwrap(),
            stringify(&case["calls"]).unwrap(),
            "{line}"
        );
        seen += 1;
    }
    assert!(seen > 200, "{seen}");

    // DECISIONS-2 27: TypeScript answers `internal_error` here, from the database. Ours goes through the real core of the shop.
    let shop = r#"SELECT to_jsonb(s)::text FROM "Seller" s WHERE id = 's1'"#;
    let before: String = sqlx::query_scalar(shop).fetch_one(&mut sql).await.unwrap();
    let auth = ApiAuth {
        key_id: "k".to_owned(),
        seller_id: "s1".to_owned(),
        profile_id: Uuid::parse_str(P1).unwrap(),
        scopes: Default::default(),
    };
    for args in [
        json!({ "bio": "x\0y" }),
        json!({ "name": "Shop\0one", "location": "D1" }),
        json!({ "location": "a\0" }),
    ] {
        let refused = outcome(call(&cx, &auth, validate("update_shop", args).unwrap()).await);
        let said = "A text has a NUL character, which cannot be stored. Nothing was changed.";
        assert_eq!(refused, json!({ "err": ["invalid_input", said, null] }));
    }
    let after: String = sqlx::query_scalar(shop).fetch_one(&mut sql).await.unwrap();
    assert_eq!(before, after);
}
