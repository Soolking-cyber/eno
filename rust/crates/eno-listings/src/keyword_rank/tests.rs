#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::ranked_page::tests::{Fake, NOW, recorded, unpack, where_json};
use serde_json::{Value, json};

#[test]
fn the_title_clause_as_type_script() {
    let text = recorded(
        "keyword_rank_sql",
        "sql.jsonl",
        include_str!("../../tests/fixtures/keyword_rank_sql.jsonl"),
    );
    for line in text.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let q = parse_search_query(v[0].as_str().unwrap());
        assert_eq!(where_json(&strong_sql(&q)), v[1], "{line}");
    }
}

#[test]
fn the_order_as_type_script() {
    let text = recorded(
        "keyword_rank_order",
        "order.jsonl",
        concat!(
            include_str!("../../tests/fixtures/keyword_rank_order_1.jsonl"),
            include_str!("../../tests/fixtures/keyword_rank_order_2.jsonl"),
            include_str!("../../tests/fixtures/keyword_rank_order_3.jsonl"),
        ),
    );
    for line in text.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let rows: Vec<RankRow> = v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, r)| unpack(i, r))
            .collect();
        let got = relevance_order(&rows, &parse_search_query(v["q"].as_str().unwrap()), NOW);
        let ids = |rows: &[RankRow]| json!(rows.iter().map(|r| &r.id).collect::<Vec<_>>());
        assert_eq!(ids(&got.strong), v["strong"], "{line}");
        assert_eq!(ids(&got.weak), v["weak"], "{line}");
        assert_eq!(json!(got.title_count), v["titles"], "{line}");
    }
}

fn args<'a>(q: &'a str, where_: &'a ListingWhere) -> KeywordArgs<'a> {
    KeywordArgs {
        q: Some(q),
        loose_match: false,
        featured_only: false,
        sort: "newest",
        offset: 0,
        limit: 4,
        where_,
        order_by: &RANK_ORDER,
        teachers: false,
    }
}

fn rank_reads(fake: &Fake) -> usize {
    fake.ops().iter().filter(|op| *op == "rank").count()
}

#[tokio::test(start_paused = true)]
async fn one_ranking_serves_a_search_for_fifteen_minutes() {
    let fake = Fake::new();
    let ranker = KeywordRanker::new(Arc::new(fake.clone()));
    let where_ = ListingWhere::And(Vec::new());
    let (a, b) = join(
        ranker.keyword_rank(args("iphone", &where_)),
        ranker.keyword_rank(args("iphone", &where_)),
    )
    .await;
    assert!(a.listings.is_some() && b.listings.is_some());
    assert_eq!(rank_reads(&fake), 2, "one computation, two pools");
    tokio::time::advance(RANKED_SET_TTL - std::time::Duration::from_millis(1)).await;
    ranker.keyword_rank(args("iphone", &where_)).await;
    assert_eq!(rank_reads(&fake), 2);
    tokio::time::advance(std::time::Duration::from_millis(1)).await;
    ranker.keyword_rank(args("iphone", &where_)).await;
    assert_eq!(rank_reads(&fake), 4);
    // What is older than that goes with the next new one.
    ranker.keyword_rank(args("honda", &where_)).await;
    assert_eq!(ranker.memo.lock().unwrap().cache.len(), 2);
    tokio::time::advance(RANKED_SET_TTL).await;
    ranker.keyword_rank(args("vespa", &where_)).await;
    assert_eq!(ranker.memo.lock().unwrap().cache.len(), 1);
}

#[tokio::test]
async fn the_memo_holds_two_hundred_and_drops_the_longest_unused() {
    let fake = Fake::new();
    let ranker = KeywordRanker::new(Arc::new(fake.clone()));
    let where_ = ListingWhere::And(Vec::new());
    let queries: Vec<String> = (0..201).map(|i| format!("iphone {i}")).collect();
    for q in &queries[..200] {
        ranker.keyword_rank(args(q, &where_)).await;
    }
    // Used again, so the second is now the oldest.
    ranker.keyword_rank(args(&queries[0], &where_)).await;
    ranker.keyword_rank(args(&queries[200], &where_)).await;
    let before = rank_reads(&fake);
    ranker.keyword_rank(args(&queries[0], &where_)).await;
    assert_eq!(rank_reads(&fake), before);
    ranker.keyword_rank(args(&queries[1], &where_)).await;
    assert_eq!(rank_reads(&fake), before + 2);
}

#[tokio::test]
async fn a_failed_ranking_is_answered_with_nothing_and_not_kept() {
    let fake = Fake::new();
    let ranker = KeywordRanker::new(Arc::new(fake.clone()));
    let where_ = ListingWhere::And(Vec::new());
    fake.script.lock().unwrap().fail = Some(0);
    let (a, b) = join(
        ranker.keyword_rank(args("iphone", &where_)),
        ranker.keyword_rank(args("iphone", &where_)),
    )
    .await;
    assert!(a.listings.is_none() && a.title_ids.is_none() && b.listings.is_none());
    assert_eq!(rank_reads(&fake), 2);
    assert!(
        ranker
            .keyword_rank(args("iphone", &where_))
            .await
            .listings
            .is_some()
    );
    assert_eq!(rank_reads(&fake), 4);
}
