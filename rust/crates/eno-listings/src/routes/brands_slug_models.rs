//! `src/app/api/brands/[slug]/models/route.ts`; unit `area:brands#1`, note `area-brands-1.md`.
//!
//! The models of one brand that are in the live catalogue, for the rail's tap to expand.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Path, RawQuery, State},
    response::Response,
};
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_db::{Db, sqlx};
use eno_guard::only_get;
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder};

use super::brands::{Failed, answer, locale_order, params, push_scope, trimmed};

const CACHE: &str = "public, max-age=60, stale-while-revalidate=300";

/// `scope` is the process's one [`EditionScope`]; [`Cx`] has no place for it.
pub fn routes(scope: EditionScope) -> Router<Cx> {
    Router::new()
        .route("/api/brands/{slug}/models", only_get(get))
        .layer(Extension(scope))
}

#[derive(Serialize)]
struct Models {
    models: Vec<Model>,
}

#[derive(Serialize)]
struct Model {
    model: String,
    count: i64,
}

async fn read(
    db: &Db,
    scope: &EditionScope,
    slug: &str,
    query: Option<&str>,
) -> Result<Models, Failed> {
    let query = params(query);
    let filter = scope.scoped_listing(None, false).await?;
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT model, count(*), coalesce(sum(views), 0), coalesce(sum("contactCount"), 0) FROM "Listing" WHERE verified = true AND status = 'active' AND model IS NOT NULL AND "brandSlug" = "#,
    );
    sql.push_bind(slug.to_owned());
    if let Some(category) = trimmed(&query, "category").filter(|c| *c != "all") {
        sql.push(r#" AND "categoryId" IN (SELECT id FROM "Category" WHERE slug = "#)
            .push_bind(category.to_owned())
            .push(")");
    }
    if let Some(sub) = trimmed(&query, "subcategory").filter(|s| *s != "all") {
        sql.push(r#" AND "subcategorySlug" = "#)
            .push_bind(sub.to_owned());
    }
    if let Some(seller) = trimmed(&query, "seller") {
        sql.push(r#" AND "sellerId" = "#)
            .push_bind(seller.to_owned());
    }
    push_scope(&mut sql, &filter);
    sql.push(" GROUP BY model ORDER BY count(model) DESC, model LIMIT 200");
    let groups: Vec<(String, i64, i64, i64)> = sql.build_query_as().fetch_all(db).await?;
    let order = locale_order()?;
    // (model, count, demand). The empty model counts as none, after it took its place among the 200.
    let mut models: Vec<(String, i64, i64)> = groups
        .into_iter()
        .filter(|(model, ..)| !model.is_empty())
        .map(|(model, count, views, contacts)| (model, count, views + 5 * contacts))
        .collect();
    models.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| order.compare(&a.0, &b.0))
    });
    let models = models.into_iter().take(60);
    Ok(Models {
        models: models
            .map(|(model, count, _)| Model { model, count })
            .collect(),
    })
}

pub(crate) async fn answer_for(
    db: &Db,
    scope: &EditionScope,
    slug: &str,
    query: Option<&str>,
) -> Response {
    let read = read(db, scope, slug, query).await;
    answer("/api/brands/{slug}/models", CACHE, read)
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<EditionScope>,
    Path(slug): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    answer_for(&cx.db, &scope, &slug, query.as_deref()).await
}
