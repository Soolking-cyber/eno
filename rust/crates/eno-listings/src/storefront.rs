//! `src/lib/storefront.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! Whose shop a handle or a host's label is. Every shop with a handle has a page, and a host unless its label is a brand's name: a host
//! would hand out eno's own certificate for that name. Nothing is remembered between requests, so that a new brand or handle counts at once.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::storefront_host::{storefront_label_url, storefront_subdomain_label, subdomain_key};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError};
use indexmap::{IndexMap, IndexSet};

#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct Storefront {
    pub seller_id: String,
    pub handle: String,
    pub name: String,
    pub banner_url: Option<String>,
    pub banner_mobile_url: Option<String>,
}

/// The shop of a handle. `None` for a person's handle, an unknown one, and one that is a brand's name.
///
/// # Errors
/// The database's.
pub async fn storefront_by_handle(db: &Db, handle: &str) -> Result<Option<Storefront>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT s.id AS "sellerId", h.handle, s.name, s."bannerUrl", s."bannerMobileUrl"
           FROM "Handle" h JOIN "Seller" s ON s.id = h."sellerId"
           WHERE h.handle = $1 AND NOT EXISTS (SELECT 1 FROM "Brand" b WHERE b.slug = h.handle)"#,
    )
    .bind(handle)
    .fetch_optional(db)
    .await?)
}

/// The shop a host's label serves: that of the very same handle, whoever holds it; else that of the one handle which is the label with
/// underscores. Two such handles serve nobody. A handle may be given too.
///
/// # Errors
/// The database's.
pub async fn storefront_by_label(db: &Db, label: &str) -> Result<Option<Storefront>, DbError> {
    let handles: Vec<String> = sqlx::query_scalar(
        r#"SELECT handle FROM "Handle" WHERE handle = $1 OR replace(handle, '_', '') = $1"#,
    )
    .bind(label)
    .fetch_all(db)
    .await?;
    if handles.iter().any(|handle| handle == label) {
        return storefront_by_handle(db, label).await;
    }
    let [handle] = handles.as_slice() else {
        return Ok(None);
    };
    if storefront_subdomain_label(handle).as_deref() != Some(label) {
        return Ok(None);
    }
    let brand: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Brand" WHERE slug = $1)"#)
            .bind(label)
            .fetch_one(db)
            .await?;
    if brand {
        return Ok(None);
    }
    storefront_by_handle(db, handle).await
}

/// The one address of a shop's page, for every place that names it: its host when that serves this very shop, else `<origin>/<handle>`.
///
/// # Errors
/// The database's; [`Error::Other`] when the shop has a host and `origin` is no address.
pub async fn storefront_canonical(db: &Db, handle: &str, origin: &str) -> Result<String, Error> {
    let label = storefront_subdomain_label(handle);
    let served = match &label {
        Some(label) => storefront_by_label(db, label)
            .await?
            .is_some_and(|shop| shop.handle == handle),
        None => false,
    };
    canonical_for(handle, label.as_deref().filter(|_| served), origin)
}

/// `label`: only when its host serves the shop.
fn canonical_for(handle: &str, label: Option<&str>, origin: &str) -> Result<String, Error> {
    match label {
        Some(label) => storefront_label_url(label, origin)
            .map_err(|error| Error::Other(format!("the site's own address: {error}"))),
        None => Ok(format!(
            "{}/{handle}",
            origin.strip_suffix('/').unwrap_or(origin)
        )),
    }
}

/// [`storefront_canonical`] of many handles with two queries, for the sitemap. Each handle once, in the order given.
///
/// # Errors
/// As [`storefront_canonical`].
pub async fn storefront_canonicals(
    db: &Db,
    handles: &[String],
    origin: &str,
) -> Result<IndexMap<String, String>, Error> {
    let handles: IndexSet<&str> = handles.iter().map(String::as_str).collect();
    if handles.is_empty() {
        return Ok(IndexMap::new());
    }
    let labelled: Vec<(&str, Option<String>)> = handles
        .into_iter()
        .map(|handle| (handle, storefront_subdomain_label(handle)))
        .collect();
    let labels: IndexSet<&str> = labelled.iter().filter_map(|(_, l)| l.as_deref()).collect();
    let labels: Vec<&str> = labels.into_iter().collect();
    let names: Vec<&str> = labelled
        .iter()
        .map(|(handle, _)| *handle)
        .chain(labels.iter().copied())
        .collect();
    // A label has no underscore, so its own handle is found here too.
    let rows = async {
        if labels.is_empty() {
            return Ok(Vec::new());
        }
        sqlx::query_as::<_, (String, Option<String>)>(
            r#"SELECT handle, "sellerId" FROM "Handle" WHERE replace(handle, '_', '') = ANY($1)"#,
        )
        .bind(&labels)
        .fetch_all(db)
        .await
    };
    let brands =
        sqlx::query_scalar::<_, String>(r#"SELECT slug FROM "Brand" WHERE slug = ANY($1)"#)
            .bind(&names)
            .fetch_all(db);
    let (rows, brands) = tokio::try_join!(rows, brands).map_err(DbError::from)?;
    let brands: HashSet<String> = brands.into_iter().collect();
    let mut by_label: IndexMap<String, Vec<&(String, Option<String>)>> = IndexMap::new();
    for row in &rows {
        by_label.entry(subdomain_key(&row.0)).or_default().push(row);
    }
    // The row a label serves, by the rule of `storefront_by_label`.
    let served_by = |label: &str| {
        let rows = by_label.get(label)?;
        if let Some(exact) = rows.iter().find(|row| row.0 == label) {
            return Some(*exact);
        }
        match rows.as_slice() {
            [row] if !brands.contains(label) => Some(*row),
            _ => None,
        }
    };
    labelled
        .iter()
        .map(|(handle, label)| {
            let served = label.as_deref().filter(|label| {
                served_by(label).is_some_and(|(of, seller)| {
                    of == handle && seller.is_some() && !brands.contains(*handle)
                })
            });
            let address = canonical_for(handle, served, origin)?;
            Ok(((*handle).to_owned(), address))
        })
        .collect()
}

/// The address to hand out for a shop's handle. Never for a person's: only shops have a host.
///
/// # Errors
/// As [`storefront_canonical`].
pub async fn shop_share_url(cx: &Cx, handle: &str) -> Result<String, Error> {
    let origin = cx.config.get("NEXT_PUBLIC_APP_URL");
    storefront_canonical(&cx.db, handle, origin.unwrap_or("https://eno.vn")).await
}

#[cfg(test)]
#[path = "storefront_tests.rs"]
pub(crate) mod tests;
