#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::Ordering;

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

const FILES: [&str; 2] = [
    include_str!("../tests/fixtures/shared-lib-12-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib-12-2.jsonl"),
];

fn texts(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn the_scope_is_added_after_the_callers_filter() {
    let own = ListingWhere::Is(Column::SellerId, Test::Equals(Scalar::Text("a".into())));
    let nothing = ListingScope {
        seller: None,
        category_not: None,
    };
    assert_eq!(nothing.and_onto(own.clone()), own);

    let seller = SellerFilter {
        r#in: Some(texts(&["b"])),
        not_in: Some(Vec::new()),
    };
    let both = ListingScope {
        seller: Some(seller),
        category_not: Some("c".into()),
    };
    let sellers = ListingWhere::And(vec![
        ListingWhere::Is(Column::SellerId, Test::In(vec![Scalar::Text("b".into())])),
        ListingWhere::Is(Column::SellerId, Test::NotIn(Vec::new())),
    ]);
    let category = ListingWhere::Is(Column::CategoryId, Test::Differs(Scalar::Text("c".into())));
    assert_eq!(
        both.and_onto(own.clone()),
        ListingWhere::And(vec![own, sellers, category])
    );
    let one = SellerFilter {
        r#in: None,
        not_in: Some(texts(&["d"])),
    };
    assert_eq!(
        one.to_where(),
        ListingWhere::Is(
            Column::SellerId,
            Test::NotIn(vec![Scalar::Text("d".into())])
        )
    );
}

fn filter(seller: &SellerFilter) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(ids) = &seller.r#in {
        out.insert("in".into(), json!(ids));
    }
    if let Some(ids) = &seller.not_in {
        out.insert("notIn".into(), json!(ids));
    }
    json!({ "sellerId": out })
}

fn optional(seller: Option<SellerFilter>) -> Value {
    seller.as_ref().map_or_else(|| json!({}), filter)
}

/// The shape of what `scopedListingWhere` returns for `{ status: 'active' }`.
fn scoped(scope: &ListingScope) -> Value {
    let own = json!({ "status": "active" });
    let mut parts = Vec::new();
    if let Some(seller) = &scope.seller {
        parts.push(filter(seller));
    }
    if let Some(id) = &scope.category_not {
        parts.push(json!({ "categoryId": { "not": id } }));
    }
    if parts.is_empty() {
        return own;
    }
    parts.insert(0, own);
    json!({ "AND": parts })
}

fn failure(error: &ScopeError) -> Value {
    match error {
        ScopeError::Desk(error) => json!({ "error": error.to_string() }),
        ScopeError::Db(_) => json!({ "error": "db" }),
    }
}

async fn answer(
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    call: &str,
    arg: &Value,
) -> Value {
    let id = arg.as_str();
    let flag = arg.as_bool().unwrap_or(false);
    let answer: Result<Value, ScopeError> = match call {
        "hidden" => scope.hidden_seller_ids(memo).await.map(|v| json!(v)),
        "allowed" => scope.allowed_seller_ids(memo).await.map(|v| json!(v)),
        "sellerScope" => scope.seller_scope(memo).await.map(optional),
        "isHidden" => scope
            .is_seller_hidden_here(memo, id)
            .await
            .map(|v| json!(v)),
        "desk" => scope.desk_seller_ids().await.map(|v| json!(v)),
        "isDesk" => scope.is_services_desk_listing(id).await.map(|v| json!(v)),
        "deskExcluded" => scope.desk_excluded().await.map(
            |ids| json!({ "AND": [{ "status": "active" }, { "sellerId": { "notIn": ids } }] }),
        ),
        "listing" => scope.marketplace_listing_scope(memo).await.map(optional),
        "scoped" => scope.scoped_listing(memo, flag).await.map(|v| scoped(&v)),
        "teacher" => scope
            .teacher_exclusion(flag)
            .await
            .map(|id| id.map_or(Value::Null, |id| json!({ "categoryId": { "not": id } }))),
        "category" => scope.teachers_category_id().await.map(|v| json!(v)),
        "many" => {
            let mut running = tokio::task::JoinSet::new();
            for _ in 0..arg.as_u64().unwrap() {
                let (scope, memo) = (scope.clone(), memo.cloned());
                running.spawn(async move {
                    scope
                        .marketplace_listing_scope(memo.as_ref())
                        .await
                        .map_or_else(|error| failure(&error), optional)
                });
            }
            Ok(Value::Array(running.join_all().await))
        }
        other => panic!("{other}"),
    };
    answer.unwrap_or_else(|error| failure(&error))
}

std::thread_local! {
    pub(super) static STOPPED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

async fn run(db: &Db, admin: &mut PgConnection, sqls: &[String], case: &Value) -> usize {
    let name = case["name"].as_str().unwrap();
    let env = case["env"].as_object().unwrap();
    let config = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        _ => env.get(key).and_then(Value::as_str).map(str::to_owned),
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &config);
    let mut memos = HashMap::new();
    let mut calls = 0;
    let mut clock = Instant::now();
    STOPPED.set(Some(clock));
    for (number, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        if let Some(sql) = step["sql"].as_u64() {
            let sql = sqlx::AssertSqlSafe(sqls[usize::try_from(sql).unwrap()].clone());
            sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
            continue;
        }
        if let Some(ms) = step["advance"].as_u64() {
            clock += Duration::from_millis(ms);
            STOPPED.set(Some(clock));
            continue;
        }
        let memo = step["memo"].as_str().map(|key| {
            memos
                .entry(key.to_owned())
                .or_insert_with(RequestMemo::new)
                .clone()
        });
        let call = step["call"].as_str().unwrap();
        scope.queries.store(0, Ordering::Relaxed);
        let got = answer(&scope, memo.as_ref(), call, &step["arg"]).await;
        assert_eq!(got, step["out"], "{name}, step {number}: {call}");
        assert_eq!(
            scope.queries.load(Ordering::Relaxed) as u64,
            step["q"].as_u64().unwrap(),
            "{name}, step {number}: {call}, queries"
        );
        calls += 1;
    }
    calls
}

/// `EDITION_SCOPE_DB="$(fleetdb shared-lib-12)"`; the tables it uses are emptied. `EDITION_SCOPE_CASES` names a file of
/// its own, such as the full recording.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_queries_as_typescript() {
    let url = std::env::var("EDITION_SCOPE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let files = match std::env::var("EDITION_SCOPE_CASES") {
        Ok(path) => vec![std::fs::read_to_string(path).unwrap()],
        Err(_) => FILES.map(str::to_owned).to_vec(),
    };
    let (mut cases, mut calls) = (0, 0);
    for file in files {
        let mut lines = file.lines().filter(|line| !line.is_empty()).peekable();
        // A fixture lists its SQL once in the first line; the full recording has it in each step.
        let listed: Option<Vec<String>> = lines
            .peek()
            .and_then(|line| serde_json::from_str(line).ok());
        if listed.is_some() {
            lines.next();
        }
        for line in lines {
            let mut case: Value = serde_json::from_str(line).unwrap();
            let mut sqls = listed.clone().unwrap_or_default();
            if listed.is_none() {
                for step in case["steps"].as_array_mut().unwrap() {
                    if let Some(sql) = step["sql"].as_str() {
                        sqls.push(sql.to_owned());
                        step["sql"] = json!(sqls.len() - 1);
                    }
                }
            }
            calls += run(&db, &mut admin, &sqls, &case).await;
            cases += 1;
        }
    }
    eprintln!("{cases} cases, {calls} calls compared");
}
