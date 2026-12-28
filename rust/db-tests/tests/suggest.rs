//! The typeahead's two pools of candidates, with the service's own login under row security.

mod common;

use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::search_match::text_clauses;
use eno_base::text_relevance::parse_search_query;
use eno_db::{Db, RoleCheck};
use eno_listings::feed_query::words_where;
use eno_listings::keyword_rank::{RANK_ORDER, RankSource, Rankable, strong_sql};
use eno_listings::routes::search_suggest::{Candidates, SuggestRow, push_sample, push_walk};
use eno_listings::search_suggest_suggest_entities::live_with;
use sqlx::{Postgres, QueryBuilder, Row};

fn asked(words: &str) -> ListingWhere {
    asked_with(words, Vec::new())
}

fn asked_with(words: &str, mut rest: Vec<ListingWhere>) -> ListingWhere {
    rest.extend(
        text_clauses(&fold(words), Some(words))
            .iter()
            .map(words_where),
    );
    live_with(rest)
}

fn ids(rows: &[SuggestRow]) -> Vec<&str> {
    rows.iter().map(Rankable::id).collect()
}

/// The words of `bench/seed.sql`. "minh" is in the text of every row and in no title, "quan 12" in every twelfth text,
/// "0a" begins a word of few rows, "zzqx" is nowhere.
const WORDS: [&str; 8] = [
    "ho",
    "minh",
    "warranty",
    "balcony",
    "clean kitchen",
    "quan 12",
    "0a",
    "zzqx",
];

#[tokio::test]
async fn the_pools_are_the_first_rows_of_the_whole_order() {
    let service = Candidates(
        common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
            .await
            .expect("service"),
    );
    let owner = Candidates(
        common::connect_as("postgres", RoleCheck::Off)
            .await
            .expect("owner"),
    );
    let mut full = [0, 0];
    let mut short = [0, 0];
    for words in WORDS {
        let filter = asked(words);
        let strong = strong_sql(&parse_search_query(words));
        // The second size takes more than the near end of the order has of most words.
        for take in [40, 400] {
            let (a, b) = service
                .rank_pools(&filter, Some(strong.clone()), take, take)
                .await
                .expect("pools");
            let both = ListingWhere::And(vec![filter.clone(), strong.clone()]);
            let all_a = owner
                .rank_rows(filter.clone(), &RANK_ORDER, take)
                .await
                .expect("a");
            let all_b = owner.rank_rows(both, &RANK_ORDER, take).await.expect("b");
            assert_eq!(ids(&a), ids(&all_a), "{words} {take}, pool A");
            assert_eq!(ids(&b), ids(&all_b), "{words} {take}, pool B");
            for (pool, rows) in [a, b].iter().enumerate() {
                *(if rows.len() == take {
                    &mut full[pool]
                } else {
                    &mut short[pool]
                }) += 1;
            }
        }
        let (_, none) = service
            .rank_pools(&filter, None, 40, 40)
            .await
            .expect("pool A alone");
        assert!(none.is_empty(), "{words}");
    }
    assert!(
        full.iter().chain(&short).all(|n| *n > 0),
        "{full:?} {short:?}"
    );
}

/// As with a district and a listing type in the question: the filter reads columns that no answer shows.
#[tokio::test]
async fn a_filter_may_read_other_columns() {
    let service = Candidates(
        common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
            .await
            .expect("service"),
    );
    let text = |column, value: &str| {
        ListingWhere::Is(column, Test::Equals(Scalar::Text(value.to_owned())))
    };
    let filter = asked_with(
        "ho",
        vec![
            ListingWhere::Not(Box::new(text(Column::District, "Quận 7"))),
            ListingWhere::Or(vec![
                text(Column::City, "Hồ Chí Minh"),
                text(Column::City, "Hà Nội"),
            ]),
            ListingWhere::Not(Box::new(ListingWhere::CategorySlug(vec!["jobs".into()]))),
        ],
    );
    let (a, _) = service
        .rank_pools(&filter, None, 40, 40)
        .await
        .expect("pools");
    let all = service
        .rank_rows(filter, &RANK_ORDER, 40)
        .await
        .expect("all");
    assert_eq!((a.len(), ids(&a)), (40, ids(&all)));
}

async fn plan(db: &Db, mut q: QueryBuilder<Postgres>) -> String {
    let rows = q.build().fetch_all(db).await.expect("explain");
    rows.iter()
        .map(|r| r.get::<String, _>(0))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whatever Postgres believes about the word, the walk follows the order and does not collect the word's matches first.
#[tokio::test]
async fn the_walk_reads_in_order() {
    let db = common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
        .await
        .expect("service");
    for words in ["ho", "minh", "zzqx"] {
        let words_alone = asked(words);
        let strong = strong_sql(&parse_search_query(words));
        let in_the_titles = ListingWhere::And(vec![words_alone.clone(), strong]);
        let mut sample = QueryBuilder::new("EXPLAIN ");
        push_sample(&mut sample, &words_alone);
        let mut walk = QueryBuilder::new("EXPLAIN ");
        push_walk(&mut walk, &words_alone, 40, 3_000);
        let mut titles = QueryBuilder::new("EXPLAIN ");
        push_walk(&mut titles, &in_the_titles, 40, 3_000);
        for (name, statement) in [("sample", sample), ("walk", walk), ("titles", titles)] {
            let plan = plan(&db, statement).await;
            assert!(
                plan.contains("Listing_live_rankScore_idx")
                    && !plan.contains("trgm")
                    && !plan.contains("->  Sort "),
                "{name} of {words}:\n{plan}"
            );
        }
    }
}
