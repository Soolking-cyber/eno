//! Expected values are the TypeScript's: `oracle/pure.ts` and `oracle/db.ts`.

use super::*;
use eno_base::edition::Edition;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;

pub(crate) fn config(desk: &[&str]) -> EditionConfig {
    EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: desk.iter().map(|d| (*d).to_owned()).collect(),
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    }
}

/// A database that is not there: every statement fails.
pub(crate) async fn no_database() -> Db {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:5571/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    Db::open(&config).unwrap()
}

/// What the server hands a handler, with these settings.
/// The database as one group of routes sees it: with `GROUP_LOGINS`, by the login of that name and the group's. Without it by the owner's.
pub(crate) fn as_login(url: &str, group: &str) -> String {
    match std::env::var("GROUP_LOGINS") {
        Ok(logins) => url.replace("//postgres@", &format!("//{logins}{group}@")),
        Err(_) => url.to_owned(),
    }
}

pub(crate) fn cx(db: Db, settings: &[(&str, &str)]) -> Cx {
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

#[tokio::test]
async fn the_settings_name_the_edition_and_the_desks() {
    // The other edition is an error, never an unscoped list.
    let other = cx(no_database().await, &[]);
    assert!(get_categories_by_demand(&other).await.is_err());
    // The desks are asked for before the process's cache is looked at.
    let none = cx(
        no_database().await,
        &[
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", ","),
        ],
    );
    assert!(get_categories_by_demand(&none).await.is_err());
}

#[test]
fn names_sort_as_local_compare_sorts_them() {
    let expected: Vec<String> =
        serde_json::from_str(include_str!("../tests/fixtures/search-names.json")).unwrap();
    let order = LocaleOrder::new(Collation::Default).unwrap();
    let mut names = expected.clone();
    names.sort();
    names.sort_by(|a, b| by_name(Some(&order), a, b));
    assert_eq!(names, expected);
}

#[tokio::test]
async fn an_unresolved_desk_gets_out_and_a_dead_database_gives_nothing() {
    let db = no_database().await;
    let demand = CategoryDemand::default();
    let none = EditionScope::new(db.clone(), &config(&[]));
    assert!(matches!(
        demand.categories_by_demand(&db, &none, None).await,
        Err(CategoriesError::Desk(ScopeError::Desk(_)))
    ));
    let desk = EditionScope::new(db.clone(), &config(&["desk@example.test"]));
    let answer = demand.categories_by_demand(&db, &desk, None).await;
    assert_eq!(answer.unwrap(), Vec::new());
    // The failed read is not kept: the next caller reads again.
    assert!(demand.rows(&db, None).await.is_none());
    assert!(demand.rows(&db, None).await.is_none());
}

fn rows_read_at(at: Instant) -> Read {
    let rows = Rows {
        categories: Vec::new(),
        demand: HashMap::new(),
    };
    let read = Read::default();
    read.set(Some((at, Arc::new(rows)))).unwrap();
    read
}

#[tokio::test]
async fn a_read_is_used_for_five_minutes() {
    let db = no_database().await;
    let demand = CategoryDemand::default();
    let now = Instant::now();
    let young = now.checked_sub(Duration::from_secs(299)).unwrap();
    demand.reads().insert(None, rows_read_at(young));
    assert!(demand.rows(&db, None).await.is_some());
    // At five minutes it is read again, and the database is not there.
    let old = now.checked_sub(DEMAND_TTL).unwrap();
    demand.reads().insert(None, rows_read_at(old));
    assert!(demand.rows(&db, None).await.is_none());
}

#[test]
fn the_json_has_the_keys_of_the_typescript() {
    let c = SerializedCategory {
        id: "i".into(),
        name: "n".into(),
        name_vi: "v".into(),
        slug: "s".into(),
        icon: "c".into(),
        color: "o".into(),
        description: None,
        verified_count: 2,
    };
    assert_eq!(
        serde_json::to_string(&c).unwrap(),
        r#"{"id":"i","name":"n","nameVi":"v","slug":"s","icon":"c","color":"o","description":null,"verifiedCount":2}"#
    );
}
