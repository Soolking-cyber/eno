//! The words of a question where all matches are wanted, with the service's own login under row security: the rows are the owner's, and a
//! common word does not have all of its rows collected before a narrower condition is applied.

mod common;

use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::search_match::text_clauses;
use eno_db::{Db, RoleCheck};
use eno_listings::common_words::suited;
use eno_listings::feed_query::words_where;
use sqlx::{Postgres, QueryBuilder, Row};

/// The live jobs with these words in their texts.
fn jobs(words: &str) -> Vec<ListingWhere> {
    let equals = |column, value| ListingWhere::Is(column, Test::Equals(value));
    let mut all = vec![
        equals(Column::Verified, Scalar::Flag(true)),
        equals(Column::Status, Scalar::Text("active".to_owned())),
        equals(Column::ListingType, Scalar::Text("job".to_owned())),
    ];
    let words = text_clauses(&fold(words), Some(words));
    all.extend(words.iter().map(words_where));
    all
}

async fn lines(db: &Db, start: &str, filters: Vec<ListingWhere>) -> Vec<String> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(start);
    q.push(r#"SELECT l.id FROM "Listing" l WHERE "#);
    ListingWhere::And(filters).push_sql(&mut q, "l");
    q.push(" ORDER BY l.id");
    let rows = q.build().fetch_all(db).await.expect("rows");
    rows.iter().map(|row| row.get(0)).collect()
}

#[tokio::test]
async fn a_common_word_does_not_choose_the_rows() {
    let service = common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
        .await
        .expect("service");
    let owner = common::connect_as("postgres", RoleCheck::Off)
        .await
        .expect("owner");
    // "minh" is in the text of every row of `bench/seed.sql`, "warranty" in most, "0a" begins a word of few, "zzqx" is nowhere.
    for (words, common) in [
        ("minh", true),
        ("warranty", true),
        ("0a", false),
        ("zzqx", false),
    ] {
        let filters = suited(&service, jobs(words)).await;
        assert_eq!(filters != jobs(words), common, "{words}");
        let found = lines(&service, "", filters.clone()).await;
        assert_eq!(found, lines(&owner, "", jobs(words)).await, "{words}");
        assert_eq!(found.is_empty(), words == "zzqx", "{words}");
        let plan = lines(&service, "EXPLAIN ", filters).await.join("\n");
        assert_eq!(plan.contains("trgm"), !common, "{words}:\n{plan}");
    }
    let no_words = jobs("").into_iter().take(3).collect::<Vec<_>>();
    assert_eq!(suited(&service, no_words.clone()).await, no_words);
}
