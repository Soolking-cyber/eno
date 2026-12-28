//! `src/app/api/categories/route.ts`; unit `area:categories#1`, note `area-categories-1.md`.
//!
//! Public reference data for the clients that do not get it with a page: the categories the database has, each with the subcategories,
//! listing types and post fields that the code's taxonomy gives it. The route reads nothing of the request.
#![warn(clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::taxonomy::{
    CategoryDef, FacetDef, LISTING_TYPES, NON_POSTING_CATEGORIES, RangeColumn, TAXONOMY,
    category_has_brand, is_licence_check_slot,
};
use eno_core::cx::Cx;
use eno_db::{Db, sqlx};
use eno_guard::{ApiError, JSON_CONTENT_TYPE, only_get};
use serde::Serialize;

/// The header is the contract: it is what makes the route cheap.
const CACHE: &str = "public, max-age=3600, stale-while-revalidate=86400";

/// `CONDITION_CHOICES` of `src/lib/listing-condition.ts` as (value, label, labelVi): the post form's three words, where browse has two.
const CONDITION_CHOICES: [(&str, &str, &str); 3] = [
    ("new", "New", "Mới"),
    ("like_new", "Like new", "Như mới"),
    ("used", "Used", "Đã dùng"),
];

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/categories", only_get(get))
}

async fn get(State(cx): State<Cx>) -> Response {
    answer(&cx.db).await
}

/// A row of `Category`: slug, name, nameVi.
type Row = (String, String, String);

async fn answer(db: &Db) -> Response {
    // A category nobody posts into must not reach the clients that post from this list. The order is the database's collation; `id`
    // only settles equal names.
    let rows = sqlx::query_as::<_, Row>(
        r#"SELECT slug, name, "nameVi" FROM "Category" WHERE slug <> ALL($1) ORDER BY name, id"#,
    )
    .bind(&NON_POSTING_CATEGORIES[..])
    .fetch_all(db)
    .await;
    match rows {
        Ok(rows) => reply(&rows),
        Err(error) => failed(&error),
    }
}

fn failed(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = "/api/categories");
    ApiError::internal().into_response()
}

/// The answer for the rows read.
fn reply(rows: &[Row]) -> Response {
    match body(rows) {
        Ok(body) => (
            [
                (header::CONTENT_TYPE, JSON_CONTENT_TYPE),
                (header::CACHE_CONTROL, CACHE),
            ],
            body,
        )
            .into_response(),
        Err(error) => failed(&error),
    }
}

/// The fields of each struct are in the order they are sent in.
#[derive(Serialize)]
struct Body<'a> {
    categories: Vec<CategoryOut<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CategoryOut<'a> {
    slug: &'a str,
    name: &'a str,
    name_vi: &'a str,
    subcategories: &'static [SubOut],
    types: &'static [TypeOut],
    brandable: bool,
    facets: &'static [FacetOut],
}

/// What the code's taxonomy adds to a row. A row it does not know gets the empty one.
#[derive(Default)]
struct Meta {
    subcategories: Vec<SubOut>,
    types: Vec<TypeOut>,
    brandable: bool,
    facets: Vec<FacetOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SubOut {
    slug: &'static str,
    name: &'static str,
    name_vi: &'static str,
    icon: &'static str,
    licence_check: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TypeOut {
    value: &'static str,
    label: &'static str,
    label_vi: &'static str,
}

/// Every key is always sent: `null` where the taxonomy has nothing.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FacetOut {
    key: &'static str,
    label: &'static str,
    label_vi: &'static str,
    kind: &'static str,
    subcats: Option<&'static [String]>,
    optional: bool,
    multi: bool,
    options: Vec<OptionOut>,
    range: Option<RangeOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OptionOut {
    value: &'static str,
    label: &'static str,
    label_vi: &'static str,
}

#[derive(Serialize)]
struct RangeOut {
    min: f64,
    max: f64,
    step: f64,
    unit: Option<&'static str>,
    column: RangeColumn,
}

fn meta(category: &'static CategoryDef) -> Meta {
    let subcategories = category.subcategories.iter().map(|s| SubOut {
        slug: &s.slug,
        name: &s.name,
        name_vi: &s.name_vi,
        icon: &s.icon,
        licence_check: is_licence_check_slot(&category.slug, Some(&s.slug)),
    });
    let types = category.types.iter().map(|&value| {
        let known = LISTING_TYPES.iter().find(|t| t.value == value);
        TypeOut {
            value: value.as_str(),
            label: known.map_or(value.as_str(), |t| &t.label),
            label_vi: known.map_or(value.as_str(), |t| &t.label_vi),
        }
    });
    // A filter-only facet (Posted) is a browse filter, not a field of a post.
    let facets = category.facets.iter();
    let facets = facets.filter(|f| f.filter_only != Some(true));
    Meta {
        subcategories: subcategories.collect(),
        types: types.collect(),
        brandable: category_has_brand(Some(&category.slug)),
        facets: facets.map(facet).collect(),
    }
}

fn facet(f: &'static FacetDef) -> FacetOut {
    let options = if f.key == "condition" {
        let choice =
            |&(value, label, label_vi): &(&'static str, &'static str, &'static str)| OptionOut {
                value,
                label,
                label_vi,
            };
        CONDITION_CHOICES.iter().map(choice).collect()
    } else {
        let option = f.options.iter().map(|o| OptionOut {
            value: &o.value,
            label: &o.label,
            label_vi: &o.label_vi,
        });
        option.collect()
    };
    FacetOut {
        key: &f.key,
        label: &f.label,
        label_vi: &f.label_vi,
        kind: f.kind.as_deref().unwrap_or("select"),
        subcats: f.subcats.as_deref(),
        optional: f.optional == Some(true),
        multi: f.multi == Some(true),
        options,
        range: f.range.as_ref().map(|r| RangeOut {
            min: r.min,
            max: r.max,
            step: r.step,
            unit: r.unit.as_deref(),
            column: r.column,
        }),
    }
}

/// By slug. The taxonomy is fixed for the life of the process, so this is built once.
static META: LazyLock<HashMap<&'static str, Meta>> = LazyLock::new(|| {
    TAXONOMY
        .iter()
        .map(|c| (c.slug.as_str(), meta(c)))
        .collect()
});

static UNKNOWN: LazyLock<Meta> = LazyLock::new(Meta::default);

/// The text of `JSON.stringify`: a range bound of 6.0 prints as 6.
fn body(rows: &[Row]) -> serde_json::Result<String> {
    let categories = rows.iter().map(|(slug, name, name_vi)| {
        let meta = META.get(slug.as_str()).unwrap_or(&UNKNOWN);
        CategoryOut {
            slug,
            name,
            name_vi,
            subcategories: &meta.subcategories,
            types: &meta.types,
            brandable: meta.brandable,
            facets: &meta.facets,
        }
    });
    js_compat::json::stringify(&Body {
        categories: categories.collect(),
    })
}

#[cfg(test)]
#[path = "categories_tests.rs"]
mod tests;
