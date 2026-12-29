//! `src/app/api/fb-import/items/[id]/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! The seller's edits to a draft, checked as an import is: only a draft of their own, a shelf import offers, and chips the taxonomy has.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_base::{
    guides_registry::Lang,
    taxonomy::{askable_facets_for, postable_subcategories_for, range_facets_for, types_for},
};
use eno_core::{cx::Cx, fb_import_area::area_from_typed};
use eno_db::{DbError, DbTime, sqlx};
use eno_guard::{ApiError, Limit, code, exports, read_json_within};
use js_compat::text::trim;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::fb_import::{
    Door, MOST_READ, Refusal, Visit, characters, invalid_body, item_id, unkept,
};
use crate::{
    fb_import_publish::{Live, Outside},
    fb_import_sort::{Field, import_categories, text_problem, valid_chips, valid_shelf},
};

const PATH: &str = "/api/fb-import/items/{id}";
const LIMIT: Limit = Limit {
    bucket: "fb-import-edit",
    max: 600,
    window_sec: 3600,
    strict: false,
};
/// For each translation: the seller's words are saved already, and what comes later is left for Publish.
const TRANSLATION: Duration = Duration::from_secs(12);

pub fn routes() -> Router<Cx> {
    routes_with(Arc::new(Live))
}

pub(super) fn routes_with(outside: Arc<dyn Outside>) -> Router<Cx> {
    let door = Arc::new(Door::default());
    let patch = async move |State(cx): State<Cx>, request: Request| {
        let work = |visit, request| edit(cx.clone(), outside, visit, request);
        door.person(&cx, Some(&LIMIT), request, work).await
    };
    Router::new().route(PATH, exports().patch(patch).done())
}

/// What was sent. The outer `None` is a key that was not there; the inner one a `null` that clears.
#[derive(Debug, Default, PartialEq)]
struct Edit {
    title: Option<String>,
    description: Option<String>,
    price: Option<Option<f64>>,
    district: Option<Option<String>>,
    category: Option<String>,
    subcategory: Option<Option<String>>,
    attributes: Option<Value>,
    skip: Option<bool>,
    vi: bool,
}

/// A key that is there must hold; the outer `None` refuses the body.
fn sent<'a, T>(
    body: &'a Map<String, Value>,
    key: &str,
    read: impl Fn(&'a Value) -> Option<T>,
) -> Option<Option<T>> {
    match body.get(key) {
        None => Some(None),
        Some(value) => read(value).map(Some),
    }
}

fn text(value: &Value, most: usize) -> Option<String> {
    let text = value.as_str().filter(|text| characters(text) <= most)?;
    Some(text.to_owned())
}

fn or_null<T>(value: &Value, read: impl Fn(&Value) -> Option<T>) -> Option<Option<T>> {
    if value.is_null() {
        Some(None)
    } else {
        read(value).map(Some)
    }
}

impl Edit {
    fn read(body: &Value) -> Option<Self> {
        let body = body.as_object()?;
        let price = |v: &Value| {
            v.as_f64()
                .filter(|n| n.fract() == 0.0 && (0.0..=1e12).contains(n))
        };
        let district = |v: &Value| {
            let name = trim(v.as_str()?);
            (characters(name) <= 80).then(|| name.to_owned())
        };
        let lang = |v: &Value| match v.as_str()? {
            "vi" => Some(true),
            "en" => Some(false),
            _ => None,
        };
        Some(Self {
            title: sent(body, "title", |v| text(v, 140))?,
            description: sent(body, "description", |v| text(v, 5000))?,
            price: sent(body, "price", |v| or_null(v, price))?,
            district: sent(body, "district", |v| or_null(v, district))?,
            category: sent(body, "categorySlug", |v| text(v, 60))?,
            subcategory: sent(body, "subcategorySlug", |v| or_null(v, |v| text(v, 60)))?,
            attributes: sent(body, "attributes", |v| v.is_object().then(|| v.clone()))?,
            skip: sent(body, "skip", Value::as_bool)?,
            vi: sent(body, "lang", lang)? == Some(true),
        })
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Item {
    id: String,
    status: String,
    category_slug: Option<String>,
    subcategory_slug: Option<String>,
    listing_type: Option<String>,
    title: Option<String>,
    description: Option<String>,
    title_vi: Option<String>,
    description_vi: Option<String>,
    city: Option<String>,
}

async fn find(cx: &Cx, id: &str, me: Uuid) -> Result<Option<Item>, DbError> {
    let item = sqlx::query_as(
        r#"SELECT i.id, i.status, i."categorySlug", i."subcategorySlug", i."listingType", i.title, i.description, i."titleVi",
             i."descriptionVi", i.city
           FROM "FacebookImportItem" i JOIN "FacebookImportJob" j ON j.id = i."jobId"
           WHERE i.id = $1 AND j."profileId" = $2 AND i.status IN ('draft', 'skipped')"#,
    );
    Ok(item.bind(id).bind(me).fetch_optional(&cx.db).await?)
}

fn not_found() -> Refusal {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into()
}

async fn edit(
    cx: Cx,
    outside: Arc<dyn Outside>,
    visit: Visit,
    request: Request,
) -> Result<Response, Refusal> {
    let id = item_id(&request, "");
    let body = read_json_within(request, MOST_READ).await.ok();
    let asked = body.as_ref().and_then(Edit::read).ok_or(invalid_body())?;
    let id = id.ok_or_else(not_found)?;
    let db = cx.db.clone();
    // A closed page does not stop a save half way.
    db.run_to_end(async move { save(&cx, &*outside, visit.me, &id, asked).await })
        .await
}

async fn save(
    cx: &Cx,
    outside: &dyn Outside,
    me: Uuid,
    id: &str,
    asked: Edit,
) -> Result<Response, Refusal> {
    let item = find(cx, id, me).await?.ok_or_else(not_found)?;
    let category = asked.category.as_ref().or(item.category_slug.as_ref());
    let filed = category.map(String::as_str).filter(|slug| !slug.is_empty());
    if filed.is_some_and(|slug| !import_categories().contains(&slug)) {
        return Err(invalid_body().into());
    }
    let moved = asked.category.is_some() && asked.category != item.category_slug;
    let mut subcategory = match &asked.subcategory {
        Some(picked) => picked.as_deref(),
        None if moved => None,
        None => item.subcategory_slug.as_deref(),
    };
    if let (Some(slug), Some(sub)) = (filed, subcategory)
        && !sub.is_empty()
        && !postable_subcategories_for(slug, None, true)
            .iter()
            .any(|s| s.slug == sub)
    {
        subcategory = None;
    }
    // A licence-checked aisle or a visa slot can't be reached by an edit either.
    if let Some(slug) = filed
        && valid_shelf(&json!({
            "category": slug,
            "subcategory": subcategory.unwrap_or_default(),
            "listingType": item.listing_type.as_deref().filter(|_| !moved),
        }))
        .is_none()
    {
        return Err(invalid_body().into());
    }
    // Postgres keeps no NUL: TypeScript answers 500 to one (decision 27).
    let district = asked.district.as_ref().map(Option::as_deref);
    let texts = [asked.title.as_deref(), asked.description.as_deref()];
    let texts = texts.into_iter().chain([district.flatten(), subcategory]);
    if texts.flatten().any(|text| text.contains('\0')) {
        return Err(invalid_body().into());
    }
    let chips = match (&asked.attributes, filed) {
        (Some(attributes), Some(slug)) => {
            let facets = askable_facets_for(slug, subcategory);
            let ranges = range_facets_for(slug, subcategory);
            Some(valid_chips(attributes, &facets, &ranges).attributes)
        }
        (Some(_), None) => Some(Map::new()),
        (None, _) => moved.then(Map::new),
    };
    // The text is checked in the language the seller saw.
    let seen = |sent: &Option<String>, en: &Option<String>, vi: &Option<String>| {
        let (first, second) = if asked.vi { (vi, en) } else { (en, vi) };
        let found = sent.as_ref().or(first.as_ref()).or(second.as_ref());
        found.cloned().unwrap_or_default()
    };
    let title = seen(&asked.title, &item.title, &item.title_vi);
    let description = seen(&asked.description, &item.description, &item.description_vi);
    let reason = if filed.is_some() {
        text_problem(&title, &description)
    } else {
        Some("no_category")
    };
    let status = asked
        .skip
        .map(|skip| if skip { "skipped" } else { "draft" });

    let owned = |text: Option<&str>| text.map(str::to_owned);
    let mut sql =
        QueryBuilder::<Postgres>::new(r#"UPDATE "FacebookImportItem" SET "updatedAt" = "#);
    sql.push_bind(DbTime::now());
    sql.push(", reason = ").push_bind(reason);
    // ⛔ Only what this edit changes: two fields saved at once each read the same row.
    let words = [
        (Field::Title, asked.title.as_deref()),
        (Field::Description, asked.description.as_deref()),
    ];
    for (field, text) in words {
        if let Some(text) = text {
            // The other language's words are stale: the translation below fills them.
            let sql = match (field, asked.vi) {
                (Field::Title, false) => sql.push(r#", "titleVi" = NULL, title = "#),
                (Field::Title, true) => sql.push(r#", title = NULL, "titleVi" = "#),
                (Field::Description, false) => {
                    sql.push(r#", "descriptionVi" = NULL, description = "#)
                }
                (Field::Description, true) => {
                    sql.push(r#", description = NULL, "descriptionVi" = "#)
                }
            };
            sql.push_bind(text.to_owned());
        }
    }
    if asked.category.is_some() || asked.subcategory.is_some() {
        sql.push(r#", "categorySlug" = "#)
            .push_bind(category.cloned());
        sql.push(r#", "subcategorySlug" = "#)
            .push_bind(owned(subcategory));
    }
    if let Some(slug) = filed.filter(|_| moved) {
        let first = types_for(slug).first().map(|kind| kind.as_str());
        sql.push(r#", "listingType" = "#).push_bind(owned(first));
    }
    if let Some(chips) = chips {
        sql.push(", attributes = ")
            .push_bind(Value::Object(chips).to_string())
            .push("::jsonb");
    }
    if moved {
        sql.push(", specs = '{}'::jsonb");
    }
    if let Some(price) = asked.price {
        sql.push(", price = ").push_bind(price);
    }
    if let Some(district) = district {
        let area = area_from_typed(district, item.city.as_deref());
        sql.push(", district = ").push_bind(area.district);
        sql.push(", city = ").push_bind(area.city);
    }
    if status.is_some() {
        sql.push(", status = ").push_bind(status);
    }
    // ⛔ Still unclaimed: a publish can take the row between the read above and here.
    sql.push(" WHERE id = ").push_bind(&item.id);
    sql.push(" AND status IN ('draft', 'skipped')");
    let done = sql.build().execute(cx.db.one_write()).await;
    if done.map_err(DbError::from)?.rows_affected() != 1 {
        return Err(not_found());
    }
    for (field, text) in words {
        if let Some(text) = text {
            translate(cx, outside, &item.id, field, text, asked.vi).await?;
        }
    }
    let status = status.unwrap_or(&item.status);
    Ok(unkept(
        StatusCode::OK,
        json!({ "id": item.id, "status": status, "reason": reason }),
    ))
}

/// Puts the translation of what the seller typed into the other language. ⛔ Only over the words it came from: a later edit, saved while
/// this one waited, is never overwritten.
async fn translate(
    cx: &Cx,
    outside: &dyn Outside,
    id: &str,
    field: Field,
    text: &str,
    vi: bool,
) -> Result<(), DbError> {
    let into = if vi { Lang::En } else { Lang::Vi };
    // In a task of its own: past the time it runs on and its answer is thrown away, as in TypeScript.
    let answer = tokio::spawn(outside.translate(cx, text, field, into));
    let answer = tokio::time::timeout(TRANSLATION, answer).await;
    let answer = answer.ok().and_then(Result::ok).flatten();
    let Some(translated) = answer.filter(|answer| !answer.is_empty()) else {
        return Ok(());
    };
    let sql = match (field, vi) {
        (Field::Title, false) => {
            r#"UPDATE "FacebookImportItem" SET "titleVi" = $3, "updatedAt" = $4
               WHERE id = $1 AND status IN ('draft', 'skipped') AND title = $2"#
        }
        (Field::Title, true) => {
            r#"UPDATE "FacebookImportItem" SET title = $3, "updatedAt" = $4
               WHERE id = $1 AND status IN ('draft', 'skipped') AND "titleVi" = $2"#
        }
        (Field::Description, false) => {
            r#"UPDATE "FacebookImportItem" SET "descriptionVi" = $3, "updatedAt" = $4
               WHERE id = $1 AND status IN ('draft', 'skipped') AND description = $2"#
        }
        (Field::Description, true) => {
            r#"UPDATE "FacebookImportItem" SET description = $3, "updatedAt" = $4
               WHERE id = $1 AND status IN ('draft', 'skipped') AND "descriptionVi" = $2"#
        }
    };
    let done = sqlx::query(sql).bind(id).bind(text).bind(translated);
    done.bind(DbTime::now()).execute(cx.db.one_write()).await?;
    Ok(())
}
