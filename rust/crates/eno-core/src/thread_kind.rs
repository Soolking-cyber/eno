//! `src/lib/thread-kind.ts`; unit `shared:lib#59`, note `shared-lib-59.md`.
//!
//! What a thread is about. The anchor listing says it, never the seller: the visa desk and the trip desk are one storefront. Every doubt
//! is [`ThreadKind::Listing`], which only withholds a product surface.
//!
//! Only the marketplace is ported: a service is on when its variable is exactly `true`. Neither look-up has an error to hand on, each
//! logs its own and answers nothing, so TypeScript's `[thread-kind] lookup` cannot happen here.

use std::{collections::HashSet, future::Future};

use eno_db::Db;

use crate::{
    cx::Config,
    trips_dm_thread::{get_trip_assistance_listing_id, trip_desk_owner_emails},
    visa_shop::visa_shop_listings,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadKind {
    Visa,
    Itinerary,
    Listing,
}

impl ThreadKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Visa => "visa",
            Self::Itinerary => "itinerary",
            Self::Listing => "listing",
        }
    }
}

/// Which product threads this deployment shows as such.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadFlags {
    pub visa: bool,
    pub itinerary: bool,
}

impl ThreadFlags {
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        let on = |name| config.get(name) == Some("true");
        Self {
            visa: on("VISA_THREADS_ENABLED"),
            itinerary: on("ITINERARY_THREADS_ENABLED"),
        }
    }

    fn none(self) -> bool {
        !self.visa && !self.itinerary
    }
}

/// The answers for a whole page of threads, from look-ups made once.
#[derive(Clone, Debug, Default)]
pub struct KindResolver {
    trip_anchor: Option<String>,
    visa: HashSet<String>,
}

impl KindResolver {
    #[must_use]
    pub fn kind(&self, listing_id: Option<&str>) -> ThreadKind {
        match listing_id.filter(|id| !id.is_empty()) {
            None => ThreadKind::Listing,
            Some(id) if self.trip_anchor.as_deref() == Some(id) => ThreadKind::Itinerary,
            Some(id) if self.visa.contains(id) => ThreadKind::Visa,
            Some(_) => ThreadKind::Listing,
        }
    }
}

/// Runs the look-ups of the enabled services only, side by side. The others are never polled.
async fn look_up(
    flags: ThreadFlags,
    trip: impl Future<Output = Option<String>>,
    visa: impl Future<Output = Vec<String>>,
) -> KindResolver {
    let (trip_anchor, visa) = tokio::join!(
        async { if flags.itinerary { trip.await } else { None } },
        async { if flags.visa { visa.await } else { Vec::new() } },
    );
    KindResolver {
        trip_anchor,
        visa: visa.into_iter().collect(),
    }
}

async fn resolver(db: &Db, config: &Config, flags: ThreadFlags) -> KindResolver {
    let emails = trip_desk_owner_emails(config.get("TRIP_DESK_OWNER_EMAIL"));
    let trip = get_trip_assistance_listing_id(db, &emails);
    let visa = async {
        let listings = visa_shop_listings(db, config).await;
        listings.into_iter().map(|listing| listing.id).collect()
    };
    look_up(flags, trip, visa).await
}

/// The kind of one thread. It reads on every call: for a page of threads use [`thread_kind_resolver`].
pub async fn thread_kind(db: &Db, config: &Config, listing_id: Option<&str>) -> ThreadKind {
    let flags = ThreadFlags::from_config(config);
    if flags.none() || listing_id.is_none_or(str::is_empty) {
        return ThreadKind::Listing;
    }
    resolver(db, config, flags).await.kind(listing_id)
}

pub async fn thread_kind_resolver(db: &Db, config: &Config) -> KindResolver {
    let flags = ThreadFlags::from_config(config);
    if flags.none() {
        return KindResolver::default();
    }
    resolver(db, config, flags).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde::Deserialize;

    /// Written by the TypeScript with both look-ups stood in for.
    #[derive(Deserialize)]
    struct Case {
        env: Vec<(String, String)>,
        anchor: Option<String>,
        visa: Vec<String>,
        listing: Option<String>,
        one: String,
        page: String,
        /// Which look-ups one call made.
        looked: Vec<String>,
    }

    #[tokio::test]
    async fn as_typescript() {
        let mut compared = 0;
        for line in include_str!("../tests/fixtures/shared-lib-59_thread.jsonl").lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            let flags = ThreadFlags::from_config(&Config::new(case.env.clone()));
            let looked = std::sync::Mutex::new(Vec::new());
            let trip = async {
                looked.lock().unwrap().push("trip".to_owned());
                case.anchor.clone()
            };
            let visa = async {
                looked.lock().unwrap().push("visa".to_owned());
                case.visa.clone()
            };
            let page = look_up(flags, trip, visa).await;
            assert_eq!(
                page.kind(case.listing.as_deref()).as_str(),
                case.page,
                "{line}"
            );
            // `thread_kind` answers from the same resolver, and makes no look-up for no listing.
            assert_eq!(case.one, case.page, "{line}");
            if case.listing.as_deref().is_some_and(|id| !id.is_empty()) {
                assert_eq!(*looked.lock().unwrap(), case.looked, "{line}");
            } else {
                assert!(case.looked.is_empty(), "{line}");
            }
            compared += 1;
        }
        assert!(compared > 100);
    }

    /// Both functions over the real look-ups, on equal rows (`oracle/thread-db.sh`).
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn as_typescript_on_the_same_rows() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            env: Vec<(String, String)>,
            sql: Option<Vec<String>>,
            kinds: Vec<(Option<String>, String, String)>,
        }
        let url = std::env::var("ENO_FLEET_DB_URL").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the fleet's database"
        );
        let config = eno_db::DbConfig::new(&url).unwrap();
        let db = Db::open(&config.role_check(eno_db::RoleCheck::Off)).unwrap();
        // The rows are written outside the pool, which takes no such statements.
        let mut seed = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
            .await
            .unwrap();
        let mut rows = std::collections::HashMap::new();
        let mut compared = 0;
        for line in include_str!("../tests/fixtures/shared-lib-59_thread_db.jsonl").lines() {
            let case: Case = serde_json::from_str(line).unwrap();
            if let Some(sql) = case.sql {
                rows.insert(case.name.clone(), sql);
            }
            for statement in &rows[&case.name] {
                sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
                    .execute(&mut seed)
                    .await
                    .unwrap();
            }
            let config = Config::new(case.env.clone());
            let page = thread_kind_resolver(&db, &config).await;
            for (id, one, on_page) in &case.kinds {
                let id = id.as_deref();
                let at = format!("{} {:?} {id:?}", case.name, case.env);
                assert_eq!(thread_kind(&db, &config, id).await.as_str(), one, "{at}");
                assert_eq!(page.kind(id).as_str(), on_page, "{at}");
                compared += 1;
            }
        }
        assert!(compared > 400, "{compared}");
    }
}
