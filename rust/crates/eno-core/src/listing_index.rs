//! `src/lib/listing-index.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! Keeps the search index at Google in step with a listing that was written. Nothing here fails: it runs after the answer.
//!
//! ⛔ The desk's listings are never indexed, on either site: both write into one index, and the licensed marketplace reads it. No filter
//! could take them out later. If the desk cannot be found, a listing counts as the desk's: it leaves the index rather than enter it.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::edition::EditionConfig;
use eno_db::{DbError, DbTime, sqlx};

use crate::cx::{Cx, Error};
use crate::edition_scope::EditionScope;
use crate::vertex_search::{
    ListingDoc, ListingWithCategorySeller, VertexCfg, delete_listing_document, listing_to_doc,
    upsert_listing_document, vertex_configured,
};

/// Indexes the listing if it is public and not the desk's, else takes it out.
pub async fn reindex_listing(ctx: &Cx, id: &str) {
    if !vertex_configured(&VertexCfg::new(&ctx.config)) {
        return;
    }
    if let Err(error) = reindex(ctx, id).await {
        tracing::error!(%error, "[listing-index] reindex {id}");
    }
}

async fn reindex(ctx: &Cx, id: &str) -> Result<(), Error> {
    match document(ctx, id).await? {
        Some(doc) => upsert_listing_document(ctx, &doc).await,
        None => delete_listing_document(ctx, id).await,
    }
}

/// Takes the listing out. Nothing is asked first: taking one out can show nobody anything.
pub async fn remove_from_index(ctx: &Cx, id: &str) {
    if !vertex_configured(&VertexCfg::new(&ctx.config)) {
        return;
    }
    if let Err(error) = delete_listing_document(ctx, id).await {
        tracing::error!(%error, "[listing-index] remove {id}");
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    title: String,
    title_vi: Option<String>,
    description: String,
    category_slug: String,
    category_name: String,
    brand_slug: Option<String>,
    model: Option<String>,
    price: f64,
    currency: String,
    district: Option<String>,
    condition: Option<String>,
    listing_type: String,
    trust_score: i32,
    featured: bool,
    posted_at: DbTime,
    seller_id: String,
}

/// What the index should hold for this listing; `None`: nothing.
async fn document(ctx: &Cx, id: &str) -> Result<Option<ListingDoc>, DbError> {
    let row = sqlx::query_as::<_, Row>(
        r#"SELECT l.id, l.title, l."titleVi", l.description, c.slug AS "categorySlug", c.name AS "categoryName", l."brandSlug", l.model,
                  l.price, l.currency, l.district, l.condition, l."listingType", s."trustScore", l.featured,
                  l."postedAt", l."sellerId"
           FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
           WHERE l.id = $1 AND l.verified AND l.status = 'active'"#,
    )
    .bind(id)
    .fetch_optional(&ctx.db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    if is_excluded(ctx, &row).await {
        return Ok(None);
    }
    Ok(Some(listing_to_doc(&ListingWithCategorySeller {
        id: row.id,
        title: row.title,
        title_vi: row.title_vi,
        description: Some(row.description),
        category_slug: Some(row.category_slug),
        category_name: Some(row.category_name),
        brand_slug: row.brand_slug,
        model: row.model,
        price: Some(row.price),
        currency: Some(row.currency),
        district: row.district,
        // No columns of a listing: null in TypeScript too.
        province: None,
        ward: None,
        condition: row.condition,
        listing_type: Some(row.listing_type),
        trust_score: Some(row.trust_score.into()),
        featured: row.featured,
        posted_at_ms: Some(row.posted_at.millis() as f64),
    })))
}

async fn is_excluded(ctx: &Cx, row: &Row) -> bool {
    let answer = match EditionConfig::from_env(|name| ctx.config.get(name).map(str::to_owned)) {
        Ok(config) => EditionScope::new(ctx.db.clone(), &config)
            .is_services_desk_listing(Some(&row.seller_id))
            .await
            .map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    };
    answer.unwrap_or_else(|error| {
        tracing::error!(
            %error,
            "[listing-index] desk unresolved — removing {} from the index rather than indexing it",
            row.id
        );
        true
    })
}

#[cfg(test)]
#[path = "listing_index_tests.rs"]
mod tests;
