//! `src/lib/district-slug.ts`; unit `shared:lib#11`, note `shared-lib-11.md`.
//!
//! What `?district=` and `/c/<category>/<district>` mean: a key of the picker's list with its spellings, or else the names stored in
//! listings that have this slug. ⛔ A slug that names nothing matches nothing; it is never "no filter".

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

#[cfg(not(test))]
use eno_base::district_match::match_where;
use eno_base::{
    district_canonical::{longer_spellings, prefixed_twin},
    district_match::search_widened,
    district_query::district,
    listing_where::{Column, ListingWhere, Scalar, Test},
    slug::slugify,
};
use eno_db::{Db, DbError};
use js_compat::text::trim;
use serde::Deserialize;
#[cfg(test)]
use tests::match_where;

use crate::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};

/// "Listings in this district", as every page, feed and alert filters them.
pub type DistrictScope = ListingWhere;

const TTL: Duration = Duration::from_millis(300_000);
const MAX_DISTRICTS: usize = 2000;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    /// The urban districts of Hanoi and Da Nang until 2025: their old address leads on, whatever rows there are.
    former_quan: Vec<String>,
}

static WORDS: LazyLock<Words> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/district-words.json"))
        .inspect_err(|error| tracing::error!(%error, "district-words.json"))
        .unwrap_or_default()
});

/// An answer that is used for five minutes. Failures are not kept.
#[derive(Debug)]
struct Kept<T>(Mutex<Option<(Instant, Arc<T>)>>);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> Kept<T> {
    fn get(&self) -> Option<Arc<T>> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, value) = kept.as_ref()?;
        (now().saturating_duration_since(*at) < TTL).then(|| Arc::clone(value))
    }

    fn put(&self, value: T) -> Arc<T> {
        let value = Arc::new(value);
        let new = (now(), Arc::clone(&value));
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(new);
        value
    }
}

/// `Instant::now`; the tests stop it, as the recorded TypeScript did with `Date.now`.
fn now() -> Instant {
    #[cfg(test)]
    if let Some(at) = tests::STOPPED.get() {
        return at;
    }
    Instant::now()
}

/// The district names in listings, remembered. One for the process.
#[derive(Clone, Debug)]
pub struct DistrictDirectory {
    db: Db,
    edition: EditionScope,
    names: Arc<Kept<Vec<String>>>,
    /// The old slug with a prefix to the slug without it.
    prefixed: Arc<Kept<HashMap<String, String>>>,
}

impl DistrictDirectory {
    #[must_use]
    pub fn new(db: Db, edition: EditionScope) -> Self {
        Self {
            db,
            edition,
            names: Arc::default(),
            prefixed: Arc::default(),
        }
    }

    /// `allDistrictNames`: every district that a public listing names, in the database's order.
    ///
    /// # Errors
    /// Those of the edition's scope and the database's.
    pub async fn all_names(
        &self,
        memo: Option<&RequestMemo>,
    ) -> Result<Arc<Vec<String>>, ScopeError> {
        if let Some(names) = self.names.get() {
            return Ok(names);
        }
        let scope = self.edition.scoped_listing(memo, false).await?;
        let mut names = self
            .read(
                r#"SELECT district FROM "Listing"
                   WHERE verified AND status = 'active' AND district IS NOT NULL
                     AND ($1::text[] IS NULL OR "sellerId" = ANY($1))
                     AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
                     AND ($3::text IS NULL OR "categoryId" <> $3)
                   GROUP BY district ORDER BY district LIMIT $4"#,
                &scope,
            )
            .await?;
        if names.len() >= MAX_DISTRICTS {
            tracing::error!(
                "[district-slug] district vocabulary hit the {MAX_DISTRICTS} cap — names past it are unresolvable; raise MAX_DISTRICTS"
            );
        }
        names.retain(|name| !name.is_empty());
        Ok(self.names.put(names))
    }

    async fn read(&self, sql: &'static str, scope: &ListingScope) -> Result<Vec<String>, DbError> {
        let seller = scope.seller.as_ref();
        let names = sqlx::query_scalar(sql)
            .bind(seller.and_then(|seller| seller.r#in.as_deref()))
            .bind(seller.and_then(|seller| seller.not_in.as_deref()))
            .bind(scope.category_not.as_deref())
            .bind(MAX_DISTRICTS as i64)
            .fetch_all(&self.db)
            .await?;
        Ok(names)
    }

    /// `districtNamesForSlug`: the stored names of one place, "Quận Tây Hồ" beside "Tây Hồ". None of them means that there is no such
    /// district.
    ///
    /// # Errors
    /// As [`DistrictDirectory::all_names`].
    pub async fn names_for_slug(
        &self,
        memo: Option<&RequestMemo>,
        slug: &str,
    ) -> Result<Vec<String>, ScopeError> {
        let wanted = trim(slug);
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let names = self.all_names(memo).await?;
        let of_slug = |name: &&String| {
            slugify(name) == wanted || prefixed_twin(name).as_deref() == Some(wanted)
        };
        Ok(names.iter().filter(of_slug).cloned().collect())
    }

    /// `adminPrefixTarget`: `quan-tay-ho` is `tay-ho` now. Also from the names of listings that are gone, because the old address is still
    /// asked for.
    ///
    /// # Errors
    /// As [`DistrictDirectory::all_names`].
    pub async fn admin_prefix_target(
        &self,
        memo: Option<&RequestMemo>,
        slug: &str,
    ) -> Result<Option<String>, ScopeError> {
        if let Some(name) = slug.strip_prefix("quan-")
            && WORDS.former_quan.iter().any(|quan| quan == name)
        {
            return Ok(Some(name.to_owned()));
        }
        if let Some(prefixed) = self.prefixed.get() {
            return Ok(prefixed.get(slug).cloned());
        }
        let scope = self.edition.scoped_listing(memo, false).await?;
        let names = self
            .read(
                r#"SELECT district FROM "Listing"
                   WHERE (district LIKE 'Quận %' OR district LIKE 'Huyện %')
                     AND ($1::text[] IS NULL OR "sellerId" = ANY($1))
                     AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
                     AND ($3::text IS NULL OR "categoryId" <> $3)
                   GROUP BY district ORDER BY district LIMIT $4"#,
                &scope,
            )
            .await?;
        if names.len() >= MAX_DISTRICTS {
            tracing::error!(
                "[district-slug] prefixed district names hit the {MAX_DISTRICTS} cap — some old quan-/huyen- URLs 404; raise MAX_DISTRICTS"
            );
        }
        let twins = names
            .iter()
            .filter_map(|name| Some((slugify(name), prefixed_twin(name)?)));
        Ok(self.prefixed.put(twins.collect()).get(slug).cloned())
    }

    /// `districtScopeForSlug`, the strict one: landing pages, the sitemap, the rent index. None is "no district asked for" (`all`).
    ///
    /// # Errors
    /// As [`DistrictDirectory::all_names`]; a key of the picker's list asks nothing.
    pub async fn scope(
        &self,
        memo: Option<&RequestMemo>,
        slug: &str,
    ) -> Result<Option<DistrictScope>, ScopeError> {
        let value = trim(slug);
        if value.is_empty() || value == "all" {
            return Ok(None);
        }
        if let Some(scope) = curated_scope(value) {
            return Ok(Some(scope));
        }
        let names = self.names_for_slug(memo, value).await?;
        let names = names.into_iter().map(Scalar::Text).collect();
        Ok(Some(ListingWhere::Is(Column::District, Test::In(names))))
    }

    /// `searchDistrictScopeForSlug`, for the feed and its suggestions: District 2 and District 9 take in all of Thủ Đức.
    ///
    /// # Errors
    /// As [`DistrictDirectory::scope`].
    pub async fn search_scope(
        &self,
        memo: Option<&RequestMemo>,
        slug: &str,
    ) -> Result<Option<DistrictScope>, ScopeError> {
        let own = self.scope(memo, slug).await?;
        let Some(wider) = search_widened(trim(slug)) else {
            return Ok(own);
        };
        let umbrella = self.scope(memo, wider).await?;
        Ok(match (own, umbrella) {
            (Some(own), Some(umbrella)) => Some(ListingWhere::Or(vec![own, umbrella])),
            (own, umbrella) => own.or(umbrella),
        })
    }
}

/// The scope of a key of the picker's list. A listing whose `district` is a longer name is out ("Quận 12" for District 1), also when its
/// `location` mentions this one; `location` is free text and excludes nothing. A listing without a district stays in.
fn curated_scope(slug: &str) -> Option<DistrictScope> {
    let spellings = &district(slug)?.spellings;
    if spellings.is_empty() {
        return None;
    }
    let spellings: Vec<&str> = spellings.iter().map(String::as_str).collect();
    let scope = match_where(&spellings);
    let longer = longer_spellings(slug);
    if longer.is_empty() {
        return Some(scope);
    }
    let contains = |name: &str| {
        let text = name.to_owned();
        let any_case = false;
        ListingWhere::Is(Column::District, Test::Contains { text, any_case })
    };
    let longer = longer.into_iter().map(contains).collect();
    Some(ListingWhere::And(vec![
        scope,
        ListingWhere::Or(vec![
            ListingWhere::Is(Column::District, Test::Null),
            ListingWhere::Not(Box::new(ListingWhere::Or(longer))),
        ]),
    ]))
}

#[cfg(test)]
#[path = "district_slug_tests.rs"]
mod tests;
