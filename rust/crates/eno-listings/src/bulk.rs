//! `src/lib/core/bulk.ts`; unit `shared:lib/core#1`, note `shared-lib_core-1.md`.
//!
//! Many listings of one shop at once: a CSV file, the partner API, the MCP tool, the new rows of a catalogue sync. The caller has checked who
//! asks, how often, and that there are at most [`BULK_MAX_ROWS`]; it also tells the webhooks. Rows go one by one, and a bad one never stops
//! the others.
//!
//! ⛔ A picture fetched from elsewhere is stored before the listing that will hold it, so its tombstone is written before the picture. The
//! row then claims its pictures, or discards them when it is refused; what neither reaches, the sweep deletes.
//!
//! ⛔ Without the photo process ([`NoPhotoProcess`]) every picture from elsewhere counts as one that could not be fetched. No route that
//! imports is mounted then.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use eno_ai::claude_first::AiEnv;
use eno_ai::gemini::GeminiClients;
use eno_ai::translate::Translator;
use eno_base::feed_text::cut_text;
use eno_base::fold::{build_search_text, fold};
use eno_base::image_hash::Grey;
use eno_base::image_hash_url::{SAME_ANGLE_THRESHOLD, count_distinct_angles};
use eno_base::listing_condition::canonical_condition;
use eno_base::listing_image::{is_listing_image_url, is_listing_video_url};
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::{
    IdentityBlockCode, PublishBlockCode, contains_contact_info, find_banned_word, min_photos_for,
};
use eno_base::ranking_formula::{BrowseInput, browse_rank_score};
use eno_base::read_capped::read_capped;
use eno_base::review_seat_accounts::REVIEW_SEAT_HELD_NOTE;
use eno_base::taxonomy::{
    LICENCE_CHECK_SUBCATEGORIES, VISA_CATEGORY_SLUG, filed_subcategory, is_postable_category,
    pays_salary, resolve_listing_type, salary_m_from_price, salary_price_for, stores_condition,
    subcategory_matches_text,
};
use eno_base::vnd::parse_vnd;
use eno_core::catalogue_seller::DeskScope;
use eno_core::cx::{Cx, Error};
use eno_core::job_listing::{
    FieldKind, JobTextField, is_hiring_post, job_text_problem, job_text_refusal,
};
use eno_core::listing_index::reindex_listing;
use eno_core::review_seat_listings::owner_is_review_seat;
use eno_core::supabase_admin::{LISTINGS_BUCKET, admin_storage};
use eno_db::{BoxFuture, DbError, DbTime, Window, cuid, sqlx};
use eno_fetch::{Bounds, Call, Redirects};
use eno_photos::{PhotoError, Photos};
use eno_trust::ai_guard::PhotoCheckLane;
use eno_trust::ai_moderation::{self, moderate_listing_by_id};
use eno_trust::compliance_seller_publish_gate::{Decision, seller_publish_decision};
use eno_trust::duplicate_guard::{DuplicateInput, find_duplicate_listing};
use eno_trust::enforcement::bulk_posting_budget;
use eno_trust::image_provenance::index_and_check_provenance;
use eno_trust::listing_guard::{GuardRow, listing_guard_problems};
use eno_trust::listing_guard_copy::ListingGuardCode;
use eno_trust::listing_photo_pass::{PhotoPassOptions, photo_pass_by_id};
use eno_trust::media::{self, BeforeUpload, IMG_MAX_BYTES, PutOptions, store_listing_image};
use eno_trust::released_charge_gate::released_charge_gate;
use eno_trust::storage_tombstones::{
    TombstoneReason, TombstoneRef, clear_tombstones, write_tombstones,
};
use futures_util::{StreamExt, stream};
use js_compat::text::{trim, utf16_len, utf16_slice};
use js_compat::value::{to_text, truthy};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use uuid::Uuid;

/// Rows a call may bring. The callers hold it.
pub const BULK_MAX_ROWS: usize = 200;

/// Pictures from elsewhere that one shop may have fetched in an hour, by whatever way. Past it a picture is left out.
pub const REHOST_IMAGES_PER_HOUR: i32 = 2000;

/// The same for one import.
const FETCHES_PER_IMPORT: usize = 120;
const IMAGES_A_ROW: usize = 8;
/// UTF-16 units.
const EXTERNAL_ID_MAX: isize = 128;
const HIGHEST_PRICE: f64 = 1e12;
const CITY: &str = "Ho Chi Minh City";

/// `safeFetch(url, { timeoutMs: 8000 })`, here for all addresses of one picture together.
const PICTURE: Bounds = Bounds::new(Duration::from_secs(8), IMG_MAX_BYTES);
const REDIRECTS: usize = 3;

/// After the answer. Two texts of 200 listings in every language.
const TRANSLATIONS_LIMIT: Duration = Duration::from_secs(600);
const ONE_REINDEX: Duration = Duration::from_secs(15);
/// Four listings: a model reads each, then its photos are looked at.
const FOUR_LISTINGS: Duration = Duration::from_secs(240);
const AT_ONCE: usize = 4;

#[derive(Clone, Debug)]
pub struct BulkSeller {
    pub id: String,
    pub owner_id: Option<Uuid>,
    pub trust_tier: String,
    pub trust_score: i32,
}

/// A row as it was sent: `category_slug`, `title`, `description`, `price`, `district`, `condition`, `image_urls`, `video_url`, `external_id`.
/// Any of them may have any type.
#[derive(Clone, Debug)]
pub struct BulkRow(pub Value);

impl BulkRow {
    /// `r[name] ? String(r[name]) : …`
    fn text(&self, name: &str) -> Option<String> {
        let value = self.0.get(name);
        truthy(value).then(|| to_text(value))
    }

    /// The partner's own id, as every answer names it.
    fn external_id(&self) -> Option<String> {
        self.text("external_id").map(|id| trim(&id).to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BulkRowResult {
    /// Counted from 1.
    pub row: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkOutcome {
    pub created: usize,
    pub failed: usize,
    pub results: Vec<BulkRowResult>,
    /// Some pictures were left out, because the import had fetched its share.
    pub image_budget_reached: bool,
    /// The whole import was refused, for the seller's identity.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "identity_code"
    )]
    pub blocked: Option<IdentityBlockCode>,
}

fn identity_code<S: Serializer>(
    code: &Option<IdentityBlockCode>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    code.map(IdentityBlockCode::as_str).serialize(serializer)
}

/// What an import does outside the database. The tests stand in for it.
trait Outside: Sync {
    /// The bytes behind an address a stranger wrote.
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>>;
    /// Stores a picture under `bulk/`, with our mark. `before` hears the name first, and its error stores nothing.
    fn store<'a>(
        &'a self,
        photo: Vec<u8>,
        before: BeforeUpload<'a>,
    ) -> BoxFuture<'a, Result<Option<String>, Error>>;
    /// The names that are really gone. ⛔ The storage does not call it an error when its login may not delete a file: it leaves the name out.
    fn remove<'a>(&'a self, paths: &'a [String]) -> BoxFuture<'a, Result<Vec<String>, Error>>;
    fn guard<'a>(
        &'a self,
        seller: &'a str,
        rows: &'a [Option<GuardRow>],
    ) -> BoxFuture<'a, Vec<Option<ListingGuardCode>>>;
    /// The work after the answer: translations of these texts, the search index and the checks of these listings.
    fn after(&self, texts: Vec<String>, ids: Vec<String>);
}

/// Where the photo process is not installed: on a developer's machine, and in a test.
#[derive(Clone, Copy, Debug)]
struct NoPhotoProcess;

impl NoPhotoProcess {
    fn none<T>() -> Result<T, PhotoError> {
        tracing::error!(op = "bulk.photo-process", "there is no photo process");
        Err(PhotoError::Unavailable(
            "there is no photo process".to_owned(),
        ))
    }
}

impl Grey for NoPhotoProcess {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Self::none()
    }
}

impl media::Pixels for NoPhotoProcess {
    async fn on_white(&self, _: &[u8], _: u32) -> Result<media::Normalized, PhotoError> {
        Self::none()
    }
    async fn grey(&self, _: &[u8], _: media::Region) -> Result<Vec<u8>, PhotoError> {
        Self::none()
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Self::none()
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Self::none()
    }
}

impl ai_moderation::Pixels for NoPhotoProcess {
    async fn thumbnail(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Self::none()
    }
}

struct Live<'c, P> {
    cx: &'c Cx,
    pixels: P,
    /// The same process for the checks after the answer.
    later: P,
}

/// `$work` with what an import does outside the database, by the photo process of the site or without one.
macro_rules! with_live {
    ($cx:expr, |$live:ident| $work:expr) => {
        match Photos::installed() {
            Some(photos) => {
                let $live = Live {
                    cx: $cx,
                    pixels: photos.clone(),
                    later: photos.for_timers(),
                };
                $work
            }
            None => {
                let $live = without_photos($cx);
                $work
            }
        }
    };
}

fn without_photos(cx: &Cx) -> Live<'_, NoPhotoProcess> {
    Live {
        cx,
        pixels: NoPhotoProcess,
        later: NoPhotoProcess,
    }
}

impl<P: media::Pixels + ai_moderation::Pixels + Clone + Send + 'static> Outside for Live<'_, P> {
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            let call = Call::get(url).redirects(Redirects::Follow(REDIRECTS));
            let reply = self.cx.fetch.send(call, PICTURE).await.ok()?;
            if !reply.ok() {
                return None;
            }
            let photo = read_capped(reply, IMG_MAX_BYTES).await.ok()??;
            (!photo.is_empty()).then(|| photo.to_vec())
        })
    }

    fn store<'a>(
        &'a self,
        photo: Vec<u8>,
        before: BeforeUpload<'a>,
    ) -> BoxFuture<'a, Result<Option<String>, Error>> {
        Box::pin(async move {
            let options = PutOptions {
                path_prefix: "bulk/",
                before_upload: Some(before),
            };
            store_listing_image(self.cx, &self.pixels, &photo, true, options).await
        })
    }

    fn remove<'a>(&'a self, paths: &'a [String]) -> BoxFuture<'a, Result<Vec<String>, Error>> {
        Box::pin(async move {
            let bucket = admin_storage(self.cx.storage.as_ref())?.bucket(LISTINGS_BUCKET);
            let mut gone = Vec::new();
            bucket.remove(paths, &mut gone).await?;
            Ok(gone)
        })
    }

    fn guard<'a>(
        &'a self,
        seller: &'a str,
        rows: &'a [Option<GuardRow>],
    ) -> BoxFuture<'a, Vec<Option<ListingGuardCode>>> {
        Box::pin(listing_guard_problems(self.cx, seller, rows))
    }

    fn after(&self, texts: Vec<String>, ids: Vec<String>) {
        let db = &self.cx.db;
        let clients = GeminiClients::new(AiEnv::new(self.cx.config.clone()));
        if !texts.is_empty() {
            let translator = Translator::shared(db.clone(), &self.cx.config);
            db.spawn_tracked("bulk.translations", TRANSLATIONS_LIMIT, async move {
                translator.warm_translations(&texts).await;
            });
        }
        if ids.is_empty() {
            return;
        }
        let rounds = u32::try_from(ids.len().div_ceil(AT_ONCE)).unwrap_or(u32::MAX);
        let (cx, new) = (self.cx.clone(), ids.clone());
        db.spawn_tracked(
            "bulk.reindex",
            ONE_REINDEX.saturating_mul(rounds),
            async move {
                let cx = &cx;
                stream::iter(new)
                    .for_each_concurrent(
                        AT_ONCE,
                        |id| async move { reindex_listing(cx, &id).await },
                    )
                    .await;
            },
        );
        let (cx, pixels) = (self.cx.clone(), self.later.clone());
        db.spawn_tracked(
            "bulk.checks",
            FOUR_LISTINGS.saturating_mul(rounds),
            async move {
                let (cx, pixels, ai) = (&cx, &pixels, clients.get_gemini());
                for four in ids.chunks(AT_ONCE) {
                    stream::iter(four)
                        .for_each_concurrent(AT_ONCE, |id| async move {
                            moderate_listing_by_id(cx, ai, pixels, id).await;
                            index_and_check_provenance(cx, id).await;
                            let options = PhotoPassOptions::default();
                            photo_pass_by_id(cx, id, PhotoCheckLane::Sweep, &options).await;
                        })
                        .await;
                }
            },
        );
    }
}

/// Our own copy of a picture, checked and marked; an address of ours stays as it is and costs nothing. `None` for whatever reason it could
/// not be had. With `seller` it counts against [`REHOST_IMAGES_PER_HOUR`].
///
/// The caller settles what is new: [`claim_rehosted_images`] once a listing holds it, else [`discard_rehosted_images`].
pub async fn rehost_listing_image(cx: &Cx, url: &str, seller: Option<&str>) -> Option<String> {
    with_live!(cx, |live| rehost(cx, &live, url, seller).await)
}

fn storage_address(cx: &Cx) -> &str {
    cx.config
        .get("NEXT_PUBLIC_SUPABASE_URL")
        .unwrap_or_default()
}

async fn rehost(
    cx: &Cx,
    outside: &impl Outside,
    url: &str,
    seller: Option<&str>,
) -> Option<String> {
    if is_listing_image_url(&Value::from(url), storage_address(cx)) {
        return Some(url.to_owned());
    }
    if let Some(seller) = seller.filter(|seller| !seller.is_empty()) {
        // Strict: without the counter nothing is fetched.
        let budget = cx.db.rate_limit_strict(
            "rehost-images",
            seller,
            REHOST_IMAGES_PER_HOUR,
            Window::hours(1),
        );
        if !budget.await.success {
            return None;
        }
    }
    let photo = outside.fetch(url).await?;
    let pending: Mutex<Option<TombstoneRef>> = Mutex::new(None);
    let before: BeforeUpload<'_> = Box::new(|path| {
        Box::pin(async {
            let file = TombstoneRef {
                bucket: LISTINGS_BUCKET.to_owned(),
                path,
            };
            write_pending(cx, file.clone()).await?;
            *pending.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
            Ok(())
        })
    });
    let stored = outside.store(photo, before).await.ok()?;
    if stored.is_none() {
        let written = pending.into_inner().unwrap_or_else(PoisonError::into_inner);
        // Nothing was stored, so there is nothing to guard.
        if let Some(file) = written
            && let Err(error) = clear_tombstones(cx, &[file]).await
        {
            tracing::error!(op = "bulk.rehost.untombstone", %error);
        }
    }
    stored
}

async fn write_pending(cx: &Cx, file: TombstoneRef) -> Result<(), Error> {
    let own = cx.clone();
    cx.db
        .transaction(move |tx| {
            Box::pin(async move {
                let reason = TombstoneReason::ListingImageRehostPending;
                let now = DbTime::now();
                write_tombstones(&own, tx, &[file], &reason, now, &Value::Null).await
            })
        })
        .await
        .map(drop)
}

/// The files behind addresses of [`rehost_listing_image`]. ⛔ Only names under `bulk/`, whatever the address.
fn rehosted(urls: &[String]) -> Vec<String> {
    let marker = format!("/storage/v1/object/public/{LISTINGS_BUCKET}/");
    urls.iter()
        .filter_map(|url| url.split_once(&marker))
        .filter(|(_, path)| path.starts_with("bulk/"))
        .map(|(_, path)| path.to_owned())
        .collect()
}

fn refs(paths: &[String]) -> Vec<TombstoneRef> {
    let file = |path: &String| TombstoneRef {
        bucket: LISTINGS_BUCKET.to_owned(),
        path: path.clone(),
    };
    paths.iter().map(file).collect()
}

/// A listing holds these new pictures: their tombstones go. If that fails, the sweep finds the listing and clears them itself.
pub async fn claim_rehosted_images(cx: &Cx, fresh: &[String]) {
    let paths = rehosted(fresh);
    if paths.is_empty() {
        return;
    }
    if let Err(error) = clear_tombstones(cx, &refs(&paths)).await {
        tracing::error!(op = "bulk.rehost.claim", %error);
    }
}

/// No listing will hold these new pictures: they are deleted at once. What the storage does not name as deleted keeps its tombstone, and the
/// sweep deletes it.
///
/// ⛔ Only what this very call stored: any other address may be the photo of a live listing.
pub async fn discard_rehosted_images(cx: &Cx, fresh: &[String]) {
    discard(cx, &without_photos(cx), fresh).await;
}

async fn discard(cx: &Cx, outside: &impl Outside, fresh: &[String]) {
    let paths = rehosted(fresh);
    if paths.is_empty() {
        return;
    }
    let done = async {
        let gone = outside.remove(&paths).await?;
        let (gone, left): (Vec<String>, Vec<String>) =
            paths.into_iter().partition(|path| gone.contains(path));
        if !left.is_empty() {
            tracing::info!(
                op = "bulk.rehost.discard",
                files = left.len(),
                "left to the sweep"
            );
        }
        if gone.is_empty() {
            return Ok(());
        }
        clear_tombstones(cx, &refs(&gone)).await.map(drop)
    };
    if let Err(error) = done.await {
        tracing::error!(op = "bulk.rehost.discard", %error);
    }
}

/// A row as it is screened and stored.
struct Values {
    category_slug: String,
    title: String,
    description: String,
    /// May be empty.
    district: Option<String>,
    condition: Option<String>,
    /// NaN or infinite when the row brought such a number.
    price: f64,
}

impl Values {
    fn of(row: &BulkRow) -> Self {
        let text = |name| trim(&row.text(name).unwrap_or_default()).to_owned();
        let price = row.0.get("price");
        Self {
            category_slug: text("category_slug"),
            title: cut_text(&text("title"), 140.0),
            description: cut_text(&text("description"), 5000.0),
            district: row.text("district").map(|d| cut_text(trim(&d), 80.0)),
            condition: row
                .text("condition")
                .map(|c| cut_text(&canonical_condition(&c), 60.0)),
            // A CSV brings text, where `9.500` is 9500.
            price: match price {
                Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
                None | Some(Value::Null) => 0.0,
                other => parse_vnd(&to_text(other)),
            },
        }
    }

    /// All a visitor will read.
    fn printed(&self) -> impl Iterator<Item = &str> {
        let more = [&self.district, &self.condition];
        [self.title.as_str(), self.description.as_str()]
            .into_iter()
            .chain(more.into_iter().filter_map(Option::as_deref))
    }

    fn names_a_contact(&self) -> bool {
        self.printed()
            .any(|text| contains_phone_number(text) || contains_contact_info(text))
    }

    fn banned_word(&self) -> Option<&'static str> {
        let printed: Vec<&str> = self.printed().filter(|text| !text.is_empty()).collect();
        find_banned_word(&printed.join(" "))
    }

    fn has_a_title(&self) -> bool {
        utf16_len(&self.title) >= 3
    }

    fn has_a_price(&self) -> bool {
        (0.0..=HIGHEST_PRICE).contains(&self.price)
    }

    fn search_text(&self, category: &Category) -> String {
        build_search_text(&[
            Some(&self.title),
            Some(&self.description),
            self.district.as_deref(),
            Some(&category.name),
            Some(&category.name_vi),
        ])
    }
}

#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Category {
    id: String,
    slug: String,
    name: String,
    name_vi: String,
}

/// Whether a row of this category is a job, whose price is a monthly salary.
fn is_salaried(category: &str) -> bool {
    let kind = resolve_listing_type(category, &json!("job"));
    pays_salary(Some(kind.as_str()))
}

/// What the listing guard is asked about a row. `None` for one that is refused without it: each question may cost money.
fn guard_row(row: &BulkRow, categories: &HashMap<String, Category>) -> Option<GuardRow> {
    let values = Values::of(row);
    let category = categories.get(&values.category_slug)?;
    let fits = is_postable_category(Some(&category.slug))
        && values.has_a_title()
        && values.has_a_price()
        && !values.names_a_contact()
        && values.banned_word().is_none();
    fits.then(|| GuardRow {
        category: category.slug.clone(),
        subcategory: None,
        listing_type: if is_salaried(&category.slug) {
            "job"
        } else {
            "sell"
        }
        .to_owned(),
        title: values.title,
        description: Some(values.description),
        price: values.price,
        district: values.district,
        home_filed_before: None,
    })
}

/// Creates a listing for each row that passes. Call it inside `Db::run_to_end`.
///
/// `decision`: whether this seller may publish, if the caller has asked already.
///
/// # Errors
/// The database's before the first row; nothing is created then. A failure in a row is that row's answer.
pub async fn bulk_import_core(
    cx: &Cx,
    s: &BulkSeller,
    rows: &[BulkRow],
    decision: Option<Decision>,
) -> Result<BulkOutcome, Error> {
    with_live!(cx, |live| import(cx, &live, s, rows, decision).await)
}

/// The answer when no row is looked at.
fn all_refused(
    rows: &[BulkRow],
    error: &str,
    external_ids: bool,
    blocked: Option<IdentityBlockCode>,
) -> BulkOutcome {
    let result = |(at, row): (usize, &BulkRow)| BulkRowResult {
        row: at + 1,
        id: None,
        external_id: external_ids.then(|| row.external_id()).flatten(),
        error: Some(error.to_owned()),
    };
    BulkOutcome {
        created: 0,
        failed: rows.len(),
        results: rows.iter().enumerate().map(result).collect(),
        image_budget_reached: false,
        blocked,
    }
}

async fn import(
    cx: &Cx,
    outside: &impl Outside,
    seller: &BulkSeller,
    rows: &[BulkRow],
    decision: Option<Decision>,
) -> Result<BulkOutcome, Error> {
    // ⛔ Here and not only in the routes: an account that is held may not post through any caller.
    let desks = DeskScope::new(crate::categories::scope_of(cx)?);
    let mut room = None;
    if let Some(owner) = seller.owner_id {
        let budget = bulk_posting_budget(&cx.db, &desks, owner, &seller.id).await?;
        if let Some(shut) = budget.blocked {
            return Ok(all_refused(rows, shut.error, false, None));
        }
        room = budget.max_new_active;
    }
    let decision = match decision {
        Some(decision) => decision,
        None => seller_publish_decision(cx, seller.owner_id, false, None).await?,
    };
    if let Decision::Refused(code) = decision {
        return Ok(all_refused(rows, code.as_str(), true, Some(code)));
    }
    let released = released_charge_gate(&cx.db, seller.owner_id, &seller.id).await?;
    // ⛔ What a review seat imports is never public.
    let seat = owner_is_review_seat(&cx.db, seller.owner_id).await?;

    // Postgres knows no text with a NUL, so no category has one (DECISIONS-2 27).
    let slugs: HashSet<String> = rows
        .iter()
        .map(|row| Values::of(row).category_slug)
        .filter(|slug| !slug.is_empty() && !slug.contains('\0'))
        .collect();
    let categories: Vec<Category> =
        sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" WHERE slug = ANY($1)"#)
            .bind(slugs.into_iter().collect::<Vec<_>>())
            .fetch_all(&cx.db)
            .await
            .map_err(DbError::from)?;
    let categories: HashMap<String, Category> = categories
        .into_iter()
        .map(|category| (category.slug.clone(), category))
        .collect();

    let restricted =
        seller.trust_tier == "restricted" && !released.is_some_and(|gate| gate.waives_restricted);
    // Before the loop, because it asks for several rows at once. All rows of a restricted account are refused anyway.
    let guard = if restricted {
        vec![None; rows.len()]
    } else {
        let asked: Vec<Option<GuardRow>> =
            rows.iter().map(|row| guard_row(row, &categories)).collect();
        outside.guard(&seller.id, &asked).await
    };

    let mut import = Import {
        cx,
        outside,
        seller,
        desks,
        categories,
        restricted,
        seat,
        room,
        released_room: released.map(|gate| gate.remaining),
        created: 0,
        fetched: 0,
        image_budget_reached: false,
        titles: HashMap::new(),
        external_ids: HashMap::new(),
        texts: Vec::new(),
    };
    let mut results = Vec::with_capacity(rows.len());
    for (at, row) in rows.iter().enumerate() {
        let problem = guard.get(at).copied().flatten();
        results.push(import.row(at + 1, row, problem).await);
    }
    let Import {
        texts,
        image_budget_reached,
        ..
    } = import;
    let ids: Vec<String> = results.iter().filter_map(|r| r.id.clone()).collect();
    let created = ids.len();
    outside.after(texts, ids);
    Ok(BulkOutcome {
        created,
        failed: results.len() - created,
        results,
        image_budget_reached,
        blocked: None,
    })
}

/// Why a row was not created.
enum Stop {
    Refused(String),
    /// About the partner's own id, which the answer names then.
    ExternalId(String, String),
    Failed(DbError),
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Failed(error)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(error.into())
    }
}

fn refuse<T>(why: impl Into<String>) -> Result<T, Stop> {
    Err(Stop::Refused(why.into()))
}

/// Whether the database said no to the insert, so that no listing can hold the row's pictures. Without its answer the row may be there: the
/// pictures are left to the sweep then, which looks. The four codes are those Prisma does not name `P2…`.
fn was_refused(error: &DbError) -> bool {
    error
        .sqlstate()
        .is_some_and(|code| !matches!(code.as_str(), "3D000" | "28000" | "28P01" | "42P04"))
}

/// One import on its way through the rows.
struct Import<'a, O> {
    cx: &'a Cx,
    outside: &'a O,
    seller: &'a BulkSeller,
    desks: DeskScope,
    categories: HashMap<String, Category>,
    restricted: bool,
    seat: bool,
    /// How many a new account may still have active. `None`: no cap.
    room: Option<i64>,
    /// The same after a charge that was released.
    released_room: Option<i64>,
    created: i64,
    /// Pictures from elsewhere, also those that failed.
    fetched: usize,
    image_budget_reached: bool,
    /// Category and folded title, with the row that had them first.
    titles: HashMap<(String, String), usize>,
    external_ids: HashMap<String, usize>,
    /// To be translated.
    texts: Vec<String>,
}

impl<O: Outside> Import<'_, O> {
    async fn row(
        &mut self,
        number: usize,
        row: &BulkRow,
        problem: Option<ListingGuardCode>,
    ) -> BulkRowResult {
        // The pictures this row stored.
        let mut fresh: Vec<String> = Vec::new();
        let (id, external_id, error) = match self.create(number, row, problem, &mut fresh).await {
            Ok(id) => {
                claim_rehosted_images(self.cx, &fresh).await;
                (Some(id), row.external_id(), None)
            }
            Err(Stop::Refused(why)) => {
                discard(self.cx, self.outside, &fresh).await;
                (None, None, Some(why))
            }
            Err(Stop::ExternalId(id, why)) => (None, Some(id), Some(why)),
            Err(Stop::Failed(error)) => {
                tracing::error!(op = "bulk.create", row = number, %error);
                if was_refused(&error) {
                    discard(self.cx, self.outside, &fresh).await;
                }
                (None, None, Some("Failed to create".to_owned()))
            }
        };
        BulkRowResult {
            row: number,
            id,
            external_id,
            error,
        }
    }

    /// The id of the new listing.
    async fn create(
        &mut self,
        number: usize,
        row: &BulkRow,
        problem: Option<ListingGuardCode>,
        fresh: &mut Vec<String>,
    ) -> Result<String, Stop> {
        let values = Values::of(row);
        let Some(category) = self.categories.get(&values.category_slug).cloned() else {
            return refuse(format!("Unknown category \"{}\"", values.category_slug));
        };
        self.screen(&values, &category, problem)?;
        if row.text("external_id").is_none() {
            self.no_duplicate(number, &values, &category).await?;
        }
        // Before any picture is fetched, as the partner's id below.
        if self.room.is_some_and(|room| self.created >= room) {
            return refuse("probation_listing_cap");
        }
        if self.released_room.is_some_and(|room| self.created >= room) {
            return refuse("released_charge_listing_cap");
        }
        let external_id = self.new_external_id(number, row).await?;

        let images = self.images(row, fresh).await;
        // Without a subcategory, so the words say which shelf's minimum it is.
        let description = row.text("description").unwrap_or_default();
        let shelf = filed_subcategory(&category.slug, None, &values.title, &description, true);
        let least = min_photos_for(Some(&category.slug), shelf.as_deref(), Some(&values.title));
        if count_distinct_angles(&images, SAME_ANGLE_THRESHOLD) < usize::from(least) {
            return refuse(if least == 1 {
                "Needs at least 1 photo".to_owned()
            } else {
                format!("Needs at least {least} photos from different angles")
            });
        }
        let video = row.0.get("video_url");
        let video = video.filter(|video| is_listing_video_url(video, storage_address(self.cx)));
        let video = video.and_then(Value::as_str);
        let id = self
            .insert(&values, &category, &images, video, external_id.as_deref())
            .await?;
        self.created += 1;
        let texts = [values.title, values.description];
        self.texts
            .extend(texts.into_iter().filter(|text| !text.is_empty()));
        Ok(id)
    }

    /// Everything that is refused by its words alone.
    fn screen(
        &self,
        values: &Values,
        category: &Category,
        problem: Option<ListingGuardCode>,
    ) -> Result<(), Stop> {
        let slug = category.slug.as_str();
        if !is_postable_category(Some(slug)) {
            return refuse(PublishBlockCode::CategoryNotPostable.as_str());
        }
        if !values.has_a_title() {
            return refuse("Title too short (min 3 chars)");
        }
        if !values.has_a_price() {
            return refuse("Invalid price");
        }
        if values.names_a_contact() {
            return refuse(
                "Remove phone / contact info / address from the title, description, district and condition",
            );
        }
        if let Some(word) = values.banned_word() {
            return refuse(format!("Contains a banned word (\"{word}\")"));
        }
        // ⛔ A row has no place for the provider's licence, and nobody here would check it. By the title only, as for a single post.
        let needs_a_licence = slug == VISA_CATEGORY_SLUG
            && LICENCE_CHECK_SUBCATEGORIES
                .iter()
                .any(|shelf| subcategory_matches_text(slug, shelf, &values.title));
        if needs_a_licence {
            return refuse(
                "e-Visa and legal or permit services are posted one at a time, so eno can check the provider’s licence before they go live",
            );
        }
        let kind = resolve_listing_type(slug, &json!("job"));
        if is_hiring_post(Some(slug), Some(kind.as_str()))
            && let Some(problem) = job_text_problem(&job_fields(values))
        {
            let rule = job_text_refusal(problem.code).map_or("", |rule| rule.en.as_str());
            return refuse(format!(
                "In the {}, “{}”: {rule}",
                problem.field, problem.snippet
            ));
        }
        if self.restricted {
            return refuse(
                "Account restricted — wait for your trust score to recover before posting",
            );
        }
        match problem {
            Some(code) => refuse(code.refusal().en),
            None => Ok(()),
        }
    }

    /// Neither twice in this file nor beside the same live listing. A partner's rows are told apart by their ids instead.
    async fn no_duplicate(
        &mut self,
        number: usize,
        values: &Values,
        category: &Category,
    ) -> Result<(), Stop> {
        let key = (category.id.clone(), fold(&values.title));
        if let Some(earlier) = self.titles.get(&key) {
            return refuse(format!("Duplicate of row {earlier} in this file"));
        }
        self.titles.insert(key, number);
        let input = DuplicateInput {
            seller_id: &self.seller.id,
            category_id: &category.id,
            title: &values.title,
            search_text: &values.search_text(category),
            price: values.price,
            // They are fetched later.
            images: &[],
            attributes: None,
            exclude_id: None,
        };
        match find_duplicate_listing(&self.cx.db, &self.desks, input).await {
            None => Ok(()),
            Some(same) => refuse(format!(
                "Duplicate of your live listing \"{}\" — edit or bump that one instead",
                same.title
            )),
        }
    }

    /// The partner's id as it is stored; it is unique in a shop.
    async fn new_external_id(
        &mut self,
        number: usize,
        row: &BulkRow,
    ) -> Result<Option<String>, Stop> {
        let Some(sent) = row.external_id() else {
            return Ok(None);
        };
        let id = utf16_slice(&sent, 0, Some(EXTERNAL_ID_MAX));
        if id.is_empty() {
            return Ok(None);
        }
        if let Some(earlier) = self.external_ids.get(&id) {
            let why = format!("Duplicate external_id of row {earlier} in this file");
            return Err(Stop::ExternalId(sent, why));
        }
        self.external_ids.insert(id.clone(), number);
        let taken: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE "sellerId" = $1 AND "externalId" = $2)"#,
        )
        .bind(&self.seller.id)
        .bind(&id)
        .fetch_one(&self.cx.db)
        .await?;
        if taken {
            let why =
                "external_id is already used by one of your listings — update it with sync instead";
            return Err(Stop::ExternalId(sent, why.to_owned()));
        }
        Ok(Some(id))
    }

    /// The addresses of the row's pictures in our storage. Those that are new are also in `fresh`.
    async fn images(&mut self, row: &BulkRow, fresh: &mut Vec<String>) -> Vec<String> {
        let sent = row.text("image_urls").unwrap_or_default();
        let urls = sent.split(['|', ',', '\n']).map(trim);
        let mut images = Vec::new();
        for url in urls.filter(|url| !url.is_empty()).take(IMAGES_A_ROW) {
            if is_listing_image_url(&Value::from(url), storage_address(self.cx)) {
                images.push(url.to_owned());
                continue;
            }
            if self.fetched >= FETCHES_PER_IMPORT {
                self.image_budget_reached = true;
                continue;
            }
            self.fetched += 1;
            if let Some(ours) = rehost(self.cx, self.outside, url, Some(&self.seller.id)).await {
                images.push(ours.clone());
                fresh.push(ours);
            }
        }
        images
    }

    async fn insert(
        &self,
        values: &Values,
        category: &Category,
        images: &[String],
        video: Option<&str>,
        external_id: Option<&str>,
    ) -> Result<String, Stop> {
        let now = DbTime::now();
        let salaried = is_salaried(&category.slug);
        // In whole millions, rounded down: the filter for salaries and a later edit read the same number.
        let salary = salaried
            .then(|| salary_m_from_price(&json!(values.price), &category.slug))
            .flatten();
        let (price, unit, kind) = if salaried {
            (salary_price_for(salary), "VND/month", "job")
        } else {
            (values.price, "VND", "sell")
        };
        let district = values.district.as_deref();
        let location = district.filter(|d| !d.is_empty()).unwrap_or(CITY);
        let condition = values.condition.as_deref();
        let condition = condition.filter(|_| stores_condition(Some(&category.slug)));
        let rank = BrowseInput {
            trust: f64::from(self.seller.trust_score),
            posted_ms: now.millis(),
            featured: false,
            views: 0,
            contacts: 0,
        };
        let id = cuid();
        // What is a plain value here is the default of `schema.prisma`.
        sqlx::query(
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, negotiable, "listingType", "salaryM", location,
                   district, city, condition, images, video, "searchText", "categoryId", "sellerId", "sellerTrustScore", verified,
                   "verificationNotes", "rankScore", "externalId", "createdAt", "postedAt", "updatedAt",
                   status, "complianceStatus", "identityHold", views, "savedCount", "contactCount", featured)
               VALUES ($1, $2, $3, $4, $5, '₫', false, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21,
                   $22, $22, $22, 'active', 'clear', false, 0, 0, 0, false)"#,
        )
        .bind(&id)
        .bind(&values.title)
        .bind(&values.description)
        .bind(price)
        .bind(unit)
        .bind(kind)
        // At most the end of the salary filter, 100.
        .bind(salary.map(|millions| millions as i32))
        .bind(location)
        .bind(district)
        .bind(CITY)
        .bind(condition)
        .bind(json!(images).to_string())
        .bind(video)
        .bind(values.search_text(category))
        .bind(&category.id)
        .bind(&self.seller.id)
        .bind(self.seller.trust_score)
        .bind(!self.seat)
        .bind(self.seat.then_some(REVIEW_SEAT_HELD_NOTE))
        .bind(browse_rank_score(&rank, now.millis()))
        .bind(external_id)
        .bind(now)
        .execute(self.cx.db.one_write())
        .await?;
        Ok(id)
    }
}

/// A hiring post as its page prints it: the title, the description in blocks, the district.
fn job_fields(values: &Values) -> [JobTextField<'_>; 3] {
    let field = |name: &'static str, text: Option<&'_ str>, kind| JobTextField {
        field: name.into(),
        text: text.map(|text| text.to_owned().into()),
        kind,
        key: None,
    };
    [
        field("title", Some(&values.title), FieldKind::Line),
        field("description", Some(&values.description), FieldKind::Rich),
        field("district", values.district.as_deref(), FieldKind::Line),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "bulk_tests.rs"]
mod tests;
