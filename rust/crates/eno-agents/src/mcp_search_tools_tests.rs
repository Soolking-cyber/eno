//! Expected values from TypeScript: `oracle/pure.ts` (the schemas, the descriptors, the handler over a stand-in feed) and `oracle/db.ts` (both
//! handlers over the real feed and rows of a throwaway database).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use eno_ads::serve::AdPick;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, Neighbours};
use eno_core::cx::Config;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::feed_query::Feeds;
use serde_json::json;
use sqlx::{Connection, PgConnection};

use super::*;

const PURE: [&str; 5] = [
    include_str!("../tests/fixtures/mcp_search-1.jsonl"),
    include_str!("../tests/fixtures/mcp_search-2.jsonl"),
    include_str!("../tests/fixtures/mcp_search-3.jsonl"),
    include_str!("../tests/fixtures/mcp_search-4.jsonl"),
    include_str!("../tests/fixtures/mcp_search-5.jsonl"),
];

/// As JavaScript prints it.
fn printed<T: Serialize>(value: &T) -> String {
    js_compat::json::stringify(value).unwrap()
}

fn outcome<T: Serialize>(result: Result<T, SearchToolError>) -> Value {
    match result {
        Ok(out) => json!({ "ok": serde_json::from_str::<Value>(&printed(&out)).unwrap() }),
        Err(e) => json!({ "err": [e.code, e.message] }),
    }
}

#[test]
fn the_same_as_typescript_without_a_database() {
    let issuer = "https://eno.vn";
    let (mut parsed, mut searched, mut categories) = (0, 0, 0);
    let mut wrong = Vec::new();
    for line in PURE.iter().flat_map(|text| text.lines()) {
        let case = js_compat::json::parse(line).unwrap();
        match case[0].as_str().unwrap() {
            "categories" => {
                categories += 1;
                assert_eq!(printed(&list_categories()), printed(&case[1]));
            }
            "parse" => {
                parsed += 1;
                let tool = case[1].as_str().unwrap();
                let got = match parse_args(tool, &case[2]) {
                    Ok(map) => json!({ "ok": map }),
                    Err(err) => json!({ "err": err }),
                };
                if printed(&got) != printed(&case[3]) {
                    wrong.push(format!("{tool} {} {got} {}", case[2], case[3]));
                }
            }
            "search" => {
                searched += 1;
                let args = case[1].as_object().unwrap();
                let surface = if case[2] == true {
                    Surface::Organic
                } else {
                    Surface::Site
                };
                let cards = case[3]["listings"].as_array().unwrap();
                let total = case[3]["total"].as_i64().unwrap();
                let (mut asked, mut warns) = (Value::Null, json!([]));
                let got = match feed_request(args) {
                    Err(SearchError::Tool(e)) => outcome::<SearchOut>(Err(e)),
                    Err(e) => panic!("{e}"),
                    Ok(request) => {
                        let mut options = json!({ "noAi": true });
                        if surface == Surface::Organic {
                            options["noCommission"] = json!(true);
                        }
                        asked = json!([request.params.to_string(), options]);
                        let (out, dropped) = search_answer(
                            cards,
                            total,
                            request.limit,
                            request.offset,
                            surface,
                            issuer,
                        );
                        if dropped > 0 {
                            warns = json!([[
                                "[mcp-search] rows dropped: card lacks a promised field",
                                { "op": "mcp.search.row_incomplete", "dropped": dropped }
                            ]]);
                        }
                        outcome(Ok(out))
                    }
                };
                // TypeScript hands the site's surface `noCommission: undefined`, which JSON leaves out.
                if printed(&asked) != printed(&case[4])
                    || printed(&got) != printed(&case[5])
                    || warns != case[6]
                {
                    wrong.push(format!(
                        "{} {surface:?}\n got {asked} {got} {warns}\n want {} {} {}",
                        case[1], case[4], case[5], case[6]
                    ));
                }
            }
            other => panic!("{other}"),
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
    assert_eq!((categories, parsed + searched), (1, 558));
}

#[test]
fn the_descriptors_are_the_exported_ones() {
    let rows = search_tool_descriptors().as_array().unwrap();
    let names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["search_listings", "get_listing_details", "list_categories"]
    );
    for row in rows {
        // The parser knows the same keys as the printed schema, in the same order.
        let printed: Vec<&String> = row["inputSchema"]["properties"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        let schema = input_schema(row["name"].as_str().unwrap()).unwrap();
        let known: Vec<&str> = schema.iter().map(|field| field.0).collect();
        assert_eq!(printed, known);
    }
    assert!(CONTRACT.tenant_note.starts_with("Vietnamese tenants only."));
}

#[test]
fn a_refusal_stays_a_refusal_for_the_signed_in_server() {
    let failure = ToolFailure::from(SearchError::from(SearchToolError::not_found()));
    assert!(
        matches!(failure, ToolFailure::Tool(e) if e.code == "not_found" && e.message == NOT_FOUND)
    );
}

/// The feed of a search asks neither.
struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        unreachable!("no ads are asked")
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_as_typescript_on_rows() {
    let url = std::env::var("MCP_SEARCH_TEST_DATABASE_URL").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"), "{url}");
    let lines: Vec<Value> = [
        include_str!("../tests/fixtures/mcp_search-db-1.jsonl"),
        include_str!("../tests/fixtures/mcp_search-db-2.jsonl"),
        include_str!("../tests/fixtures/mcp_search-db-3.jsonl"),
    ]
    .iter()
    .flat_map(|text| text.lines())
    .map(|line| js_compat::json::parse(line).unwrap())
    .collect();

    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query(r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    for sql in lines[0][1].as_array().unwrap() {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([(
            "NEXT_PUBLIC_APP_URL".to_owned(),
            "https://eno.vn".to_owned(),
        )])),
    };
    let edition = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db, &edition);
    let feeds = FeedPayloads::new(&cx, Feeds::new(&cx, scope.clone()), Arc::new(NoNeighbours));
    let deps = SearchDeps::new(&cx, scope, feeds);

    let mut wrong = Vec::new();
    for case in &lines[1..] {
        let name = case[0].as_str().unwrap();
        let args = case[1].as_object().unwrap();
        let surface = if case[2] == true {
            Surface::Organic
        } else {
            Surface::Site
        };
        let result = match name {
            "search_listings" => search_listings(&deps, args, surface)
                .await
                .map(|out| printed(&out)),
            _ => get_listing_details(&deps, args, surface)
                .await
                .map(|out| printed(&out)),
        };
        let got = match result {
            Ok(out) => format!(r#"{{"ok":{out}}}"#),
            Err(SearchError::Tool(e)) => printed(&json!({ "err": [e.code, e.message] })),
            Err(SearchError::Internal(_)) => "internal".to_owned(),
        };
        // Any failure that is no tool error has a code of Prisma's own, or none.
        let code = case[3]["err"][0].as_str();
        let want = match code {
            Some(code) if !matches!(code, "not_found" | "invalid_input" | "not_available") => {
                "internal".to_owned()
            }
            _ => printed(&case[3]),
        };
        if got != want {
            wrong.push(format!(
                "{name} {} {surface:?}\n got {got}\n want {want}",
                case[1]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
    assert_eq!(lines.len(), 121);
}
