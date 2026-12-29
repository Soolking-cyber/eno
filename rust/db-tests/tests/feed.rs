//! The feed's reads by words, with the service's own login under row security: the rows are the owner's, and the index of the texts is asked
//! only where it leaves few rows.

mod common;

use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test, push_order};
use eno_base::search_match::text_clauses;
use eno_db::{Db, RoleCheck};
use eno_listings::common_words::WordReads;
use eno_listings::feed_query::words_where;
use eno_listings::keyword_rank::RANK_ORDER;
use sqlx::{Postgres, QueryBuilder, Row};

fn equals(column: Column, value: Scalar) -> ListingWhere {
    ListingWhere::Is(column, Test::Equals(value))
}

/// The live listings with these words in their texts, or without them.
fn live(words: &str, without: &str, category: Option<&str>) -> ListingWhere {
    let mut all = vec![
        equals(Column::Verified, Scalar::Flag(true)),
        equals(Column::Status, Scalar::Text("active".to_owned())),
    ];
    let clauses = |words: &str| text_clauses(&fold(words), Some(words));
    all.extend(clauses(words).iter().map(words_where));
    let none = clauses(without);
    all.extend(
        none.iter()
            .map(|w| ListingWhere::Not(Box::new(words_where(w)))),
    );
    all.extend(category.map(|id| equals(Column::CategoryId, Scalar::Text(id.to_owned()))));
    ListingWhere::And(all)
}

/// The first ids by rank, or how many there are, or what `start` makes of that statement.
async fn answer(db: &Db, start: &str, filter: &ListingWhere, first: Option<usize>) -> Vec<String> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(start);
    q.push(if first.is_some() {
        "SELECT l.id"
    } else {
        "SELECT count(*)::text"
    });
    q.push(r#" FROM "Listing" l WHERE "#);
    filter.push_sql(&mut q, "l");
    if let Some(first) = first {
        push_order(&mut q, "l", &RANK_ORDER);
        q.push(" LIMIT ")
            .push_bind(i64::try_from(first).expect("a page"));
    }
    let rows = q.build().fetch_all(db).await.expect("rows");
    rows.iter().map(|row| row.get(0)).collect()
}

#[tokio::test]
async fn words_are_read_the_way_that_suits_them_and_find_the_same() {
    let connect = |user, check| common::connect_as(user, check);
    let service = connect("eno_rust", RoleCheck::LeastPrivilege).await;
    let service = service.expect("service");
    let owner = connect("postgres", RoleCheck::Off).await.expect("owner");
    let words = WordReads::new(service.clone());
    let smallest: String = sqlx::query_scalar(
        r#"SELECT "categoryId" FROM "Listing" WHERE verified AND status = 'active' GROUP BY 1 HAVING count(*) > 200 ORDER BY count(*), 1 LIMIT 1"#,
    )
    .fetch_one(&owner)
    .await
    .expect("category");
    let smallest = Some(smallest.as_str());
    // "minh" is in the text of every row of `bench/seed.sql`, "warranty" in many, "0a" begins a word of few, "zzqx" is nowhere.
    for (asked, without, category, first, from_rows) in [
        ("minh", "", None, Some(24), true),
        ("minh", "", None, None, true),
        ("minh", "0a", None, Some(24), true),
        ("warranty", "", None, Some(24), true),
        ("0a", "", None, Some(24), false),
        ("0a", "", smallest, None, false),
        ("zzqx", "", None, Some(24), false),
        ("minh", "", smallest, None, true),
    ] {
        let plain = live(asked, without, category);
        let suited = words.suited(plain.clone(), first).await;
        let case = format!("{asked} -{without} {category:?} {first:?}");
        assert_eq!(suited != plain, from_rows, "{case}");
        let found = answer(&service, "", &suited, first).await;
        assert_eq!(found, answer(&owner, "", &plain, first).await, "{case}");
        let none = found.first().is_none_or(|n| n == "0");
        assert!(category.is_some() || none == (asked == "zzqx"), "{case}");
        let plan = answer(&service, "EXPLAIN ", &suited, first)
            .await
            .join("\n");
        // The names of its two indexes.
        assert!(
            !from_rows || !plan.contains("searchText_"),
            "{case}: {plan}"
        );
    }
    let no_words = live("", "", smallest);
    assert_eq!(words.suited(no_words.clone(), Some(24)).await, no_words);
}
