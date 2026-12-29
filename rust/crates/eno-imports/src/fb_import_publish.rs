//! `src/lib/fb-import/publish.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! One draft becomes a listing, through the same gates as a post from the form. ⛔ The row is claimed first, by a conditional update: a
//! double click or a retry finds it taken. ⛔ `fb:<id>` on this seller's listings is the second line: a sweep can put a killed publish back
//! to draft after its listing was made.
//!
//! Call it inside `Db::run_to_end`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::http::HeaderMap;
use eno_base::{
    edition::EditionConfig,
    guides_registry::Lang,
    listing_removed::LISTING_REMOVED,
    log::{ErrorInfo, log_error},
    publish_guard::{PublishBlocked, assert_clean_texts},
};
use eno_core::{
    catalogue_seller::DeskScope,
    cx::{Cx, Error},
    edition_scope::EditionScope,
    fb_import_known::FB_EXTERNAL_PREFIX,
    fb_import_shared::FB_IMPORT_MAX_PHOTOS,
    handle::consolidate_seller_handle,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use eno_listings::{
    bulk::{claim_rehosted_images, discard_rehosted_images, rehost_listing_image},
    listings::{
        CreateCategory, CreateError, CreateInput, CreateSeller, Created, Imported,
        create as create_listing,
    },
    resolve_seller::{SellerError, resolve_seller_for_post},
};
use eno_session::admin::Caller;
use eno_trust::enforcement::posting_gate;
use js_compat::{json, text::trim};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::fb_import_sort::{Field, text_problem, translate_text};

/// Where the seller confirmed this whole import is: it replaces each draft's own guess from Facebook.
#[derive(Clone, Debug)]
pub struct ConfirmedPlace {
    pub province: String,
    pub ward: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

impl ConfirmedPlace {
    /// The pin, when it is in Vietnam.
    fn pin(&self) -> Option<(f64, f64)> {
        let (lat, lng) = self.lat.zip(self.lng)?;
        ((8.0..=23.6).contains(&lat) && (102.0..=110.0).contains(&lng)).then_some((lat, lng))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PublishResult {
    Ok {
        listing_id: String,
    },
    Refused {
        code: String,
        detail: Option<String>,
    },
}

/// Who publishes which draft, and how they can be reached.
pub struct PublishAsk {
    pub profile: Uuid,
    pub item: String,
    pub phone: String,
    pub name: String,
    pub caller: Arc<Caller>,
    pub headers: HeaderMap,
    /// The visitor's address as the guard layer found it.
    pub client_ip: String,
    pub place: ConfirmedPlace,
}

/// It holds a phone number, a name and a session.
impl std::fmt::Debug for PublishAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublishAsk")
            .field("item", &self.item)
            .finish_non_exhaustive()
    }
}

/// The models, the photos and the listing itself. A test stands in for them.
pub(crate) trait Outside: Send + Sync + 'static {
    fn translate(
        &self,
        cx: &Cx,
        text: &str,
        field: Field,
        lang: Lang,
    ) -> BoxFuture<'static, Option<String>>;
    fn rehost<'a>(
        &'a self,
        cx: &'a Cx,
        url: &'a str,
        seller: &'a str,
    ) -> BoxFuture<'a, Option<String>>;
    fn claim<'a>(&'a self, cx: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()>;
    fn discard<'a>(&'a self, cx: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()>;
    fn create<'a>(
        &'a self,
        cx: &'a Cx,
        input: CreateInput,
    ) -> BoxFuture<'a, Result<Created, CreateError>>;
}

/// The [`Outside`] of the service.
pub(crate) struct Live;

impl Outside for Live {
    fn translate(
        &self,
        cx: &Cx,
        text: &str,
        field: Field,
        lang: Lang,
    ) -> BoxFuture<'static, Option<String>> {
        let (cx, text) = (cx.clone(), text.to_owned());
        Box::pin(async move { translate_text(&cx, &text, field, lang).await })
    }

    fn rehost<'a>(
        &'a self,
        cx: &'a Cx,
        url: &'a str,
        seller: &'a str,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(rehost_listing_image(cx, url, Some(seller)))
    }

    fn claim<'a>(&'a self, cx: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()> {
        Box::pin(claim_rehosted_images(cx, photos))
    }

    fn discard<'a>(&'a self, cx: &'a Cx, photos: &'a [String]) -> BoxFuture<'a, ()> {
        Box::pin(discard_rehosted_images(cx, photos))
    }

    fn create<'a>(
        &'a self,
        cx: &'a Cx,
        input: CreateInput,
    ) -> BoxFuture<'a, Result<Created, CreateError>> {
        Box::pin(create_listing(cx, input))
    }
}

/// Why a publish ended without an answer of its own.
enum Fault {
    Blocked(PublishBlocked),
    /// For the log.
    Failed(String),
}

impl From<PublishBlocked> for Fault {
    fn from(error: PublishBlocked) -> Self {
        Self::Blocked(error)
    }
}

impl From<DbError> for Fault {
    fn from(error: DbError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<sqlx::Error> for Fault {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<CreateError> for Fault {
    fn from(error: CreateError) -> Self {
        match error {
            CreateError::Blocked(error) => error.into(),
            CreateError::Failed(error) => error.into(),
        }
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Draft {
    fb_item_id: String,
    raw: String,
    category_slug: Option<String>,
    subcategory_slug: Option<String>,
    listing_type: Option<String>,
    title: Option<String>,
    description: Option<String>,
    title_vi: Option<String>,
    description_vi: Option<String>,
    price: Option<f64>,
    condition: Option<String>,
    brand: Option<String>,
    model: Option<String>,
    attributes: Option<String>,
    specs: Option<String>,
    reason: Option<String>,
    fb_name: String,
}

/// The listing's words. The Vietnamese stands beside the English, or alone in the main fields.
#[derive(Debug, PartialEq)]
struct Words {
    title: String,
    description: String,
    title_vi: Option<String>,
    description_vi: Option<String>,
}

fn back(code: impl Into<String>) -> PublishResult {
    PublishResult::Refused {
        code: code.into(),
        detail: None,
    }
}

/// How far a publish came: what is left to do when it fails depends on it.
#[derive(Default)]
struct Progress {
    /// New pictures of ours.
    fresh: Vec<String>,
    /// The listing, once it is live.
    made: Option<String>,
    external_id: String,
}

struct Publish<'a> {
    cx: &'a Cx,
    outside: &'a dyn Outside,
    ask: &'a PublishAsk,
    /// This call's own claim: the sweep may have given a slow one back, and another try may hold or have finished it.
    since: DbTime,
}

/// `publishImportItem`.
///
/// # Errors
/// Only a claim that could not be made, or a refused draft that could not be handed back. Any other failure is `publish_failed`.
pub async fn publish_import_item(cx: &Cx, ask: &PublishAsk) -> Result<PublishResult, DbError> {
    publish_with(cx, &Live, ask).await
}

/// [`publish_import_item`] with the caller's [`Outside`].
pub(crate) async fn publish_with(
    cx: &Cx,
    outside: &dyn Outside,
    ask: &PublishAsk,
) -> Result<PublishResult, DbError> {
    let publish = Publish {
        cx,
        outside,
        ask,
        since: DbTime::now(),
    };
    if !publish.claim().await? {
        return Ok(back("not_available"));
    }
    let mut progress = Progress::default();
    let fault = match publish.attempt(&mut progress).await {
        Ok(result) => return Ok(result),
        Err(fault) => fault,
    };
    if let Some(id) = progress.made {
        return Ok(publish.keep_made(fault, id, &progress.external_id).await);
    }
    // It never fails; what it leaves, the sweep deletes.
    outside.discard(cx, &progress.fresh).await;
    match fault {
        Fault::Blocked(blocked) => {
            let code = blocked.code.as_str();
            publish.release(Some(code)).await?;
            Ok(PublishResult::Refused {
                code: code.to_owned(),
                detail: blocked.detail.filter(|detail| !detail.is_empty()),
            })
        }
        Fault::Failed(message) => {
            log(message, "fb-import.publish", None);
            if let Err(error) = publish.release(None).await {
                log(error.to_string(), "fb-import.publish.release", None);
            }
            Ok(back("publish_failed"))
        }
    }
}

fn log(message: String, op: &str, listing: Option<&str>) {
    let error = ErrorInfo {
        name: None,
        message,
        stack: None,
    };
    let mut context = Map::new();
    context.insert("op".to_owned(), Value::from(op));
    if let Some(listing) = listing {
        context.insert("listingId".to_owned(), Value::from(listing));
    }
    log_error(error, context);
}

impl Publish<'_> {
    async fn claim(&self) -> Result<bool, DbError> {
        let done = sqlx::query(
            r#"UPDATE "FacebookImportItem" i SET status = 'publishing', "publishingSince" = $3, "updatedAt" = $3
               FROM "FacebookImportJob" j
               WHERE i.id = $1 AND i.status = 'draft' AND j.id = i."jobId" AND j."profileId" = $2"#,
        )
        .bind(&self.ask.item)
        .bind(self.ask.profile)
        .bind(self.since)
        .execute(self.cx.db.one_write())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Ends this call's own claim. No row is no error.
    async fn give_back(&self, status: &str, reason: Option<&str>) -> Result<(), DbError> {
        sqlx::query(
            r#"UPDATE "FacebookImportItem" SET status = $3, "publishingSince" = NULL, reason = $4, "updatedAt" = $5
               WHERE id = $1 AND status = 'publishing' AND "publishingSince" = $2"#,
        )
        .bind(&self.ask.item)
        .bind(self.since)
        .bind(status)
        .bind(reason)
        .bind(DbTime::now())
        .execute(self.cx.db.one_write())
        .await?;
        Ok(())
    }

    async fn release(&self, reason: Option<&str>) -> Result<(), DbError> {
        self.give_back("draft", reason).await
    }

    /// The draft goes back with `code` as its reason, and `code` is the answer.
    async fn refuse(&self, code: &str) -> Result<PublishResult, Fault> {
        self.release(Some(code)).await?;
        Ok(back(code))
    }

    /// The draft is this listing now.
    async fn mark(&self, listing: &str) -> Result<(), DbError> {
        let _: String = sqlx::query_scalar(
            r#"UPDATE "FacebookImportItem" SET status = 'published', "listingId" = $2, "publishingSince" = NULL, reason = NULL,
                 "updatedAt" = $3 WHERE id = $1 RETURNING id"#,
        )
        .bind(&self.ask.item)
        .bind(listing)
        .bind(DbTime::now())
        .fetch_one(self.cx.db.one_write())
        .await?;
        Ok(())
    }

    /// ⛔ The listing is live: its photos stay, and the draft must not come back to post it twice.
    async fn keep_made(&self, fault: Fault, id: String, external_id: &str) -> PublishResult {
        let message = match fault {
            Fault::Blocked(blocked) => blocked.to_string(),
            Fault::Failed(message) => message,
        };
        log(message, "fb-import.publish.after-create", Some(&id));
        // Unstamped, it could count as the original of a photo and hide a real owner's later post: one more try.
        if let Err(error) = stamp(&self.cx.db, &id, external_id).await {
            log(error.to_string(), "fb-import.publish.stamp", None);
        }
        if let Err(error) = self.mark(&id).await {
            log(error.to_string(), "fb-import.publish.mark", None);
        }
        PublishResult::Ok { listing_id: id }
    }

    async fn draft(&self) -> Result<Draft, DbError> {
        let draft = sqlx::query_as(
            r#"SELECT i."fbItemId", i.raw::text AS raw, i."categorySlug", i."subcategorySlug", i."listingType", i.title, i.description,
                 i."titleVi", i."descriptionVi", i.price, i.condition, i.brand, i.model, i.attributes::text AS attributes,
                 i.specs::text AS specs, i.reason, j."fbName"
               FROM "FacebookImportItem" i JOIN "FacebookImportJob" j ON j.id = i."jobId" WHERE i.id = $1"#,
        );
        Ok(draft.bind(&self.ask.item).fetch_one(&self.cx.db).await?)
    }

    async fn attempt(&self, progress: &mut Progress) -> Result<PublishResult, Fault> {
        let (cx, ask) = (self.cx, self.ask);
        let item = self.draft().await?;
        let Some(slug) = item.category_slug.as_deref().filter(|s| !s.is_empty()) else {
            return self.refuse("no_category").await;
        };
        let Some(price) = item.price else {
            return self.refuse("price_required").await;
        };
        // The place is the import's, not this draft's fault: the draft keeps the reason it had.
        let (province, ward) = (trim(&ask.place.province), trim(&ask.place.ward));
        if assert_clean_texts(&[Some(province), Some(ward)]).is_err() {
            self.release(item.reason.as_deref()).await?;
            return Ok(back("location_contact"));
        }
        if province.is_empty() || ward.is_empty() {
            self.release(item.reason.as_deref()).await?;
            return Ok(back("location_required"));
        }
        // The seller's own text first: a cleared title is "too short", never "try again".
        let own = |a: &Option<String>, b: &Option<String>| {
            a.clone().or_else(|| b.clone()).unwrap_or_default()
        };
        if let Some(problem) = text_problem(
            &own(&item.title, &item.title_vi),
            &own(&item.description, &item.description_vi),
        ) {
            return self.refuse(problem).await;
        }
        let Some(words) = self.both_languages(&item).await else {
            return self.refuse("translation_failed").await;
        };
        let problem = text_problem(&words.title, &words.description).or_else(|| {
            let vi = words.description_vi.as_ref().unwrap_or(&words.description);
            text_problem(words.title_vi.as_deref()?, vi)
        });
        if let Some(problem) = problem {
            return self.refuse(problem).await;
        }

        // A first-time seller's new shop takes the name they import under.
        let name = if ask.name.is_empty() {
            &item.fb_name
        } else {
            &ask.name
        };
        let found = resolve_seller_for_post(cx, ask.profile, &ask.phone, name, &ask.caller).await;
        let seller = match found {
            Ok(seller) => seller,
            Err(SellerError::Db(error)) => return Err(error.into()),
            Err(error) => {
                let Some(code) = error.code() else {
                    return Err(Fault::Failed("the claimed shop is gone".to_owned()));
                };
                self.release(None).await?;
                return Ok(back(code));
            }
        };
        consolidate_seller_handle(&cx.db, &seller.id, Some(&seller.name), seller.owner_id).await;
        let desks = DeskScope::new(scope_of(cx)?);
        if let Some(gate) = posting_gate(&cx.db, &desks, ask.profile, &seller.id).await? {
            self.release(None).await?;
            return Ok(back(gate.error));
        }

        progress.external_id = format!("{FB_EXTERNAL_PREFIX}{}", item.fb_item_id);
        let existing: Option<(String, String)> = sqlx::query_as(
            r#"SELECT id, status FROM "Listing" WHERE "sellerId" = $1 AND "externalId" = $2 LIMIT 1"#,
        )
        .bind(&seller.id)
        .bind(&progress.external_id)
        .fetch_optional(&cx.db)
        .await?;
        if let Some((id, status)) = existing {
            // Removed by eno: not posted again, so it leaves the drafts.
            if status == LISTING_REMOVED {
                self.give_back("skipped", Some("listing_removed")).await?;
                return Ok(back("listing_removed"));
            }
            // ⚠️ TypeScript means to claim its photos here and never does: it takes the column's text for a list. The sweep finds the
            // listing and drops their tombstones itself.
            self.mark(&id).await?;
            return Ok(PublishResult::Ok { listing_id: id });
        }
        let category: Option<(String, String, String, String)> =
            sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" WHERE slug = $1"#)
                .bind(slug)
                .fetch_optional(&cx.db)
                .await?;
        let Some((id, slug, category_name, name_vi)) = category else {
            return self.refuse("no_category").await;
        };

        // The column is jsonb.
        let raw = json::parse(&item.raw).unwrap_or_default();
        let photos = raw.get("photos").and_then(Value::as_array);
        let photos = photos.map(Vec::as_slice).unwrap_or_default();
        for url in photos.iter().take(FB_IMPORT_MAX_PHOTOS) {
            let url = url.as_str().unwrap_or_default();
            let hosted = self.outside.rehost(cx, url, &seller.id).await;
            progress
                .fresh
                .extend(hosted.filter(|hosted| !hosted.is_empty()));
        }
        if !photos.is_empty() && progress.fresh.is_empty() {
            return self.refuse("photos_expired").await;
        }

        let body = listing_body(
            &item,
            &words,
            price,
            &progress.fresh,
            (province, ward),
            ask.place.pin(),
        );
        let input = CreateInput {
            seller: CreateSeller {
                id: seller.id,
                trust_tier: seller.trust_tier,
                trust_score: seller.trust_score,
                phone: seller.phone,
                owner_id: seller.owner_id,
            },
            guest_create: false,
            category: CreateCategory {
                id,
                slug,
                name: category_name,
                name_vi,
            },
            title: words.title,
            price,
            body,
            headers: ask.headers.clone(),
            client_ip: ask.client_ip.clone(),
            imported: Some(Imported {
                title_vi: words.title_vi,
                description_vi: words.description_vi,
                // With the row, not after it as in TypeScript: there the photo check waits for the answer, here `create` starts it.
                external_id: Some(progress.external_id.clone()),
            }),
            require_apply_by: false,
        };
        let created = self.outside.create(cx, input).await?;
        progress.made = Some(created.id.clone());
        self.outside.claim(cx, &progress.fresh).await;
        // `create` wrote it already. As in TypeScript all the same: a post without it could be imported twice.
        stamp(&cx.db, &created.id, &progress.external_id).await?;
        self.mark(&created.id).await?;
        Ok(PublishResult::Ok {
            listing_id: created.id,
        })
    }

    /// English beside Vietnamese. A gap that a failed call left is filled now, each field from its own other language. With a gap still
    /// there, the language that is whole goes out alone; `None` when neither is.
    async fn both_languages(&self, item: &Draft) -> Option<Words> {
        let trimmed = |text: &Option<String>| trim(text.as_deref().unwrap_or_default()).to_owned();
        let mut title = (trimmed(&item.title), trimmed(&item.title_vi));
        let mut description = (trimmed(&item.description), trimmed(&item.description_vi));
        let described = !description.0.is_empty() || !description.1.is_empty();
        self.fill(&mut title, Field::Title).await;
        // Nothing to do for a pair that is empty on both sides.
        self.fill(&mut description, Field::Description).await;
        let whole = |title: &str, text: &str| !title.is_empty() && (!described || !text.is_empty());
        let (en, vi) = (
            whole(&title.0, &description.0),
            whole(&title.1, &description.1),
        );
        let alone = |title, description| Words {
            title,
            description,
            title_vi: None,
            description_vi: None,
        };
        match (en, vi) {
            (true, true) => Some(Words {
                title: title.0,
                description: description.0,
                title_vi: Some(title.1),
                description_vi: Some(description.1).filter(|text| !text.is_empty()),
            }),
            (true, false) => Some(alone(title.0, description.0)),
            (false, true) => Some(alone(title.1, description.1)),
            (false, false) => None,
        }
    }

    /// `pair`: English, Vietnamese.
    async fn fill(&self, (en, vi): &mut (String, String), field: Field) {
        let translate = |text: &str, lang| self.outside.translate(self.cx, text, field, lang);
        if en.is_empty() && !vi.is_empty() {
            *en = translate(vi, Lang::En).await.unwrap_or_default();
        }
        if vi.is_empty() && !en.is_empty() {
            *vi = translate(en, Lang::Vi).await.unwrap_or_default();
        }
    }
}

async fn stamp(db: &Db, listing: &str, external_id: &str) -> Result<(), DbError> {
    let _: String = sqlx::query_scalar(
        r#"UPDATE "Listing" SET "externalId" = $2, "updatedAt" = $3 WHERE id = $1 RETURNING id"#,
    )
    .bind(listing)
    .bind(external_id)
    .bind(DbTime::now())
    .fetch_one(db.one_write())
    .await?;
    Ok(())
}

fn scope_of(cx: &Cx) -> Result<EditionScope, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(EditionScope::new(cx.db.clone(), &edition))
}

/// The body of a post, as the form sends it. Later keys win: nothing in the draft's details puts another place over the confirmed one.
fn listing_body(
    item: &Draft,
    words: &Words,
    price: f64,
    images: &[String],
    (province, ward): (&str, &str),
    pin: Option<(f64, f64)>,
) -> Map<String, Value> {
    let stored = |text: &Option<String>| text.as_deref().and_then(|text| json::parse(text).ok());
    let mut body = Map::new();
    let mut put = |key: &str, value: Value| {
        body.insert(key.to_owned(), value);
    };
    put("title", Value::from(words.title.as_str()));
    put("description", Value::from(words.description.as_str()));
    put("price", Value::from(price));
    put("images", Value::from(images));
    put(
        "subcategorySlug",
        Value::from(item.subcategory_slug.as_deref()),
    );
    put("listingType", Value::from(item.listing_type.as_deref()));
    put("condition", Value::from(item.condition.as_deref()));
    put("brand", Value::from(item.brand.as_deref()));
    put("model", Value::from(item.model.as_deref()));
    if let Some(attributes) = stored(&item.attributes).filter(|value| !value.is_null()) {
        put("attributes", attributes);
    }
    if let Some(Value::Object(specs)) = stored(&item.specs) {
        for (key, value) in specs {
            put(&key, value);
        }
    }
    put("district", Value::from(ward));
    put("city", Value::from(province));
    put("location", Value::from(ward));
    body.shift_remove("lat");
    body.shift_remove("lng");
    if let Some((lat, lng)) = pin {
        body.insert("lat".to_owned(), Value::from(lat));
        body.insert("lng".to_owned(), Value::from(lng));
    }
    body
}
