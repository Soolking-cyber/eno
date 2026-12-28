//! `src/lib/live-brands.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Reverse,
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use eno_base::edition::EditionConfig;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::sqlx::QueryBuilder;
use eno_db::{Db, DbError};
use js_compat::order::{Collation, LocaleOrder};
use tokio::sync::OnceCell;

use crate::c_category_category_data::push_scope;
use crate::vehicle_hub_stats::compare;

/// How many live listings a brand has, by its slug. A brand without any is not in it.
pub type LiveBrandCounts = HashMap<String, i64>;

const TTL: Duration = Duration::from_secs(60);

type Loaded = Result<Arc<LiveBrandCounts>, ScopeError>;

#[derive(Debug)]
struct Memo {
    started: Instant,
    counts: Arc<OnceCell<Loaded>>,
}

/// Cheap to clone; all clones are one memory.
#[derive(Clone, Debug)]
pub struct LiveBrands {
    db: Db,
    scope: EditionScope,
    memo: Arc<Mutex<Option<Memo>>>,
}

impl LiveBrands {
    #[must_use]
    pub fn new(db: Db, scope: EditionScope) -> Self {
        Self {
            db,
            scope,
            memo: Arc::default(),
        }
    }

    fn memo(&self) -> MutexGuard<'_, Option<Memo>> {
        self.memo.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `liveBrandCounts`: a minute old at most, counted from the start of the read. Callers at the same time share one read, and its
    /// failure; a failure is not kept.
    ///
    /// # Errors
    /// When the edition's scope cannot be resolved, or the database fails.
    pub async fn live_brand_counts(&self) -> Loaded {
        let cell = {
            let mut memo = self.memo();
            match &*memo {
                Some(kept) if kept.started.elapsed() < TTL => Arc::clone(&kept.counts),
                _ => {
                    let counts = Arc::default();
                    *memo = Some(Memo {
                        started: Instant::now(),
                        counts: Arc::clone(&counts),
                    });
                    counts
                }
            }
        };
        let loaded = cell.get_or_init(|| self.load()).await.clone();
        if loaded.is_err() {
            let mut memo = self.memo();
            if memo
                .as_ref()
                .is_some_and(|kept| Arc::ptr_eq(&kept.counts, &cell))
            {
                *memo = None;
            }
        }
        loaded
    }

    /// The filter is the feed's without any parameter: live, in the edition's scope, no teachers.
    async fn load(&self) -> Loaded {
        let scope = self.scope.scoped_listing(None, false).await?;
        let mut q = QueryBuilder::new(
            r#"SELECT l."brandSlug", count(*) FROM "Listing" l WHERE l.verified AND l.status = 'active' AND l."brandSlug" <> ''"#,
        );
        push_scope(&mut q, &scope);
        q.push(r#" GROUP BY l."brandSlug""#);
        let rows: Vec<(String, i64)> = q
            .build_query_as()
            .fetch_all(&self.db)
            .await
            .map_err(DbError::from)?;
        Ok(Arc::new(rows.into_iter().collect()))
    }
}

/// [`LiveBrands`] of this process, for everybody who has a [`Cx`]: one minute of memory for all of them. It keeps the database and the
/// settings of the first caller, so a test with a database of its own takes a [`LiveBrands`] of its own.
///
/// # Errors
/// As [`LiveBrands::live_brand_counts`].
pub async fn live_brand_counts(ctx: &Cx) -> Result<Arc<LiveBrandCounts>, Error> {
    static KEPT: OnceLock<LiveBrands> = OnceLock::new();
    let kept = match KEPT.get() {
        Some(kept) => kept,
        None => {
            let config = EditionConfig::from_env(|name| ctx.config.get(name).map(str::to_owned));
            let scope = EditionScope::new(ctx.db.clone(), &config.map_err(Error::Other)?);
            KEPT.get_or_init(|| LiveBrands::new(ctx.db.clone(), scope))
        }
    };
    kept.live_brand_counts().await.map_err(|error| match error {
        // Shared only with callers who waited for the same read.
        ScopeError::Db(error) => match Arc::try_unwrap(error) {
            Ok(error) => Error::Db(error),
            Err(shared) => Error::Other(shared.to_string()),
        },
        desk @ ScopeError::Desk(_) => Error::Other(desk.to_string()),
    })
}

/// A brand as a list has it.
pub trait HasSlugName {
    fn slug(&self) -> &str;
    fn name(&self) -> &str;
}

/// The brands with live listings and how many, the fullest first.
pub fn listed_brands<'b, B: HasSlugName>(
    brands: &'b [B],
    live: &LiveBrandCounts,
) -> Vec<(&'b B, i64)> {
    let listed = |brand: &'b B| {
        let count = live.get(brand.slug()).copied().unwrap_or(0);
        (count > 0).then_some((brand, count))
    };
    let mut listed: Vec<_> = brands.iter().filter_map(listed).collect();
    let order = LocaleOrder::new(Collation::Default);
    listed.sort_by(|(a, m), (b, n)| {
        let by_name = || compare(order.as_ref(), a.name(), b.name());
        Reverse(m).cmp(&Reverse(n)).then_with(by_name)
    });
    listed
}

#[cfg(test)]
#[path = "live_brands_tests.rs"]
mod tests;
