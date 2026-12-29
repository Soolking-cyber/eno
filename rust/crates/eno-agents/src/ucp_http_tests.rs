//! Against `oracle/doors.ts`: the TypeScript door around a stand-in search.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::body::to_bytes;
use eno_ads::serve::AdPick;
use eno_base::{edition::EditionConfig, listing_where::ListingWhere};
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Feeds, Neighbours};
use eno_core::{cx::Config, edition_scope::EditionScope};
use eno_db::{
    BoxFuture, DbConfig, DbTime, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;

use super::*;
use crate::ucp_catalog::{Catalog, UcpRequestError};

/// The site as `oracle/e2e.ts` sets it. The database is opened only when something asks it.
pub(crate) fn cx(url: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.com"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// No row of the recording has an ad or a rail.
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
        Box::pin(async {
            AdPick {
                listing: None,
                creative: None,
            }
        })
    }
}

pub(crate) fn catalog(cx: &Cx) -> Arc<Catalog> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let scope = EditionScope::new(cx.db.clone(), &edition.unwrap());
    let feeds = FeedPayloads::new(cx, Feeds::new(cx, scope.clone()), Arc::new(NoNeighbours));
    Arc::new(Catalog::new(cx, scope, feeds))
}

/// The throwaway database of this unit, and nothing else.
pub(crate) fn throwaway() -> Cx {
    let url = std::env::var("AREA_UCP_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    cx(&url)
}

pub(crate) async fn sql(_: &Cx, text: &str) {
    // The pool takes reads only.
    let url = std::env::var("AREA_UCP_1_DB").unwrap();
    let mut db = PgConnection::connect(&url).await.unwrap();
    let query = sqlx::raw_sql(AssertSqlSafe(text.to_owned()));
    query.execute(&mut db).await.unwrap();
    db.close().await.unwrap();
}

pub(crate) fn rows(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// One byte for each character, or so many `x`.
pub(crate) fn bytes(body: &Value) -> Vec<u8> {
    match body.as_str() {
        Some(text) => text.chars().map(|c| u8::try_from(c).unwrap()).collect(),
        None => vec![b'x'; usize::try_from(body["len"].as_u64().unwrap()).unwrap()],
    }
}

/// As the recording has an answer: `common` is what all of them carry.
pub(crate) async fn assert_answer(got: Response, wanted: &Value, common: &Value, about: &str) {
    let status = got.status().as_u16();
    let mut headers: BTreeMap<String, Value> = got
        .headers()
        .iter()
        .filter(|(name, _)| **name != header::CONTENT_LENGTH)
        .map(|(name, value)| {
            let text: String = value.as_bytes().iter().map(|b| char::from(*b)).collect();
            (name.to_string(), text.into())
        })
        .collect();
    let mut expected: BTreeMap<String, Value> =
        serde_json::from_value(common.clone()).unwrap_or_default();
    let own: BTreeMap<String, Value> = serde_json::from_value(wanted["headers"].clone()).unwrap();
    expected.extend(own);
    if expected.get("retry-after").is_some_and(|v| v == "{sec}") {
        let wait: i32 = headers["retry-after"].as_str().unwrap().parse().unwrap();
        assert!((1..=60).contains(&wait), "{about}");
        headers.insert("retry-after".into(), "{sec}".into());
    }
    let body = to_bytes(got.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    assert_eq!(body, wanted["body"].as_str().unwrap(), "{about}");
    assert_eq!(status, wanted["status"], "{about}");
    assert_eq!(headers, expected, "{about}");
}

async fn replay(refusals: bool) {
    let cx = throwaway();
    let recorded = rows(include_str!("../tests/fixtures/ucp-catalog-door.jsonl"));
    let common = &recorded[0]["common"];
    let mut seen = 0;
    for row in &recorded[2..] {
        if (row["res"]["status"] != 200) != refusals {
            continue;
        }
        sql(&cx, "TRUNCATE rl_window").await;
        if let Some(text) = row["sql"].as_str() {
            sql(&cx, text).await;
        }
        let asked = Arc::new(Mutex::new(false));
        let was_asked = Arc::clone(&asked);
        let fails = row["fails"].as_str().map(str::to_owned);
        let capability = if fails.is_some() {
            "dev.ucp.shopping.catalog.lookup"
        } else {
            "dev.ucp.shopping.catalog.search"
        };
        let run = move |body: Value| async move {
            *was_asked.lock().unwrap() = true;
            match fails.as_deref() {
                None => Ok(json!({ "ucp": { "version": "x" }, "products": [], "echo": body })),
                Some("request") => Err(CatalogError::Request(UcpRequestError {
                    code: "invalid_cursor",
                    message: "Not a cursor of ours.".to_owned(),
                })),
                Some(_) => Err(CatalogError::Internal(eno_core::cx::Error::Other(
                    "boom".to_owned(),
                ))),
            }
        };
        let body = Body::from(bytes(&row["body"]));
        let got = ucp_post(&cx, "off-edge", &HeaderMap::new(), body, capability, run).await;
        let about = format!("{row:.200}");
        assert_eq!(*asked.lock().unwrap(), row["asked"], "{about}");
        assert_answer(got, &row["res"], common, &about).await;
        seen += 1;
    }
    assert!(seen > 6);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_catalog_door_as_typescript() {
    replay(false).await;
}

/// ⚠️ Needs `ucp_error` (`shared:lib/ucp#1`).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_refusals_of_the_catalog_door_as_typescript() {
    replay(true).await;
}
