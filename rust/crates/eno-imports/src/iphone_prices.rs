//! `src/lib/iphone-prices.ts`; unit `area:page-iphone_prices_vietnam_csv#1`, note `area-page-iphone_prices_vietnam_csv-1.md`.
//!
//! One row for each iPhone price page the sitemap has, computed once an hour. ⛔ The pages that show the same table stay in Next, and two
//! processes must not hold two copies of one snapshot: the CSV route stays there with them (lead item 4).

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Ordering,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use eno_base::{calendar_day::vn_iso_day, data_licence::DATA_LICENCE_URL};
use eno_core::edition_scope::ScopeError;
pub use eno_listings::model_pages::ModelPages;
use eno_listings::{
    model_pages::{ModelPageLang, model_page_path},
    rent_index::{CsvValue, csv_field},
};
use js_compat::{
    date,
    order::{Collation, LocaleOrder, compare_utf16},
    text,
};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

pub const IPHONE_PRICES_HOME: &str = "/buying-a-used-iphone-vietnam";
pub const IPHONE_PRICES_CSV: &str = "/iphone-prices-vietnam.csv";
pub const IPHONE_PRICES_NAME: &str = "iPhone Asking Prices in Vietnam";
pub const IPHONE_CSV_COLUMNS: [&str; 7] = [
    "computed_utc",
    "model",
    "listings",
    "sellers",
    "typical_asking_low_vnd",
    "typical_asking_high_vnd",
    "page_url",
];
const TTL_MS: i64 = 3_600_000;

#[derive(Clone, Debug, PartialEq)]
pub struct IphonePriceRow {
    pub slug: String,
    pub name: String,
    pub n: u32,
    pub sellers: u32,
    pub p25: f64,
    pub p75: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IphonePrices {
    pub rows: Vec<IphonePriceRow>,
    pub computed_at: String,
}

type Loaded = Result<Arc<IphonePrices>, ScopeError>;

#[derive(Debug)]
struct Memo {
    at_ms: i64,
    value: Arc<OnceCell<Loaded>>,
}

/// The snapshot of the process. Cheap to clone; all clones are one memory.
#[derive(Clone, Debug, Default)]
pub struct IphoneSnapshot {
    memo: Arc<Mutex<Option<Memo>>>,
}

fn lock(memo: &Mutex<Option<Memo>>) -> MutexGuard<'_, Option<Memo>> {
    memo.lock().unwrap_or_else(PoisonError::into_inner)
}

impl IphoneSnapshot {
    /// `loadIphonePrices`: an hour old at most, counted from the start of the read. Callers at the same time share one read, and its
    /// failure; a failure is not kept, a table without a row is.
    ///
    /// # Errors
    /// When the edition's scope cannot be resolved, or the database fails.
    pub async fn load(&self, models: &ModelPages, now_ms: i64) -> Loaded {
        let (at_ms, value) = {
            let mut memo = lock(&self.memo);
            match &*memo {
                Some(kept) if now_ms.saturating_sub(kept.at_ms) < TTL_MS => {
                    (kept.at_ms, Arc::clone(&kept.value))
                }
                _ => {
                    let value = Arc::default();
                    *memo = Some(Memo {
                        at_ms: now_ms,
                        value: Arc::clone(&value),
                    });
                    (now_ms, value)
                }
            }
        };
        let fill = {
            let (memo, models) = (Arc::clone(&self.memo), models.clone());
            move || fill(memo, value, models, at_ms)
        };
        // A task of its own: a caller that goes away does not stop the read the others wait for.
        match tokio::spawn(fill.clone()()).await {
            Ok(loaded) => loaded,
            // The task was lost with its runtime or in a panic: read here.
            Err(_) => fill().await,
        }
    }
}

async fn fill(
    memo: Arc<Mutex<Option<Memo>>>,
    value: Arc<OnceCell<Loaded>>,
    models: ModelPages,
    at_ms: i64,
) -> Loaded {
    let loaded = value.get_or_init(|| compute(&models, at_ms)).await.clone();
    if loaded.is_err() {
        let mut memo = lock(&memo);
        if memo
            .as_ref()
            .is_some_and(|kept| Arc::ptr_eq(&kept.value, &value))
        {
            *memo = None;
        }
    }
    loaded
}

/// `/^iphone\b/i`
fn is_iphone(model: &str) -> bool {
    model.split_at_checked(6).is_some_and(|(word, rest)| {
        word.eq_ignore_ascii_case("iphone")
            && !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
    })
}

async fn compute(models: &ModelPages, at_ms: i64) -> Loaded {
    let index = models.model_page_index().await?;
    let pages = index.submittable().into_iter().filter(|page| {
        page.brand_slug == "apple"
            && page.subcategory_slug == "phones-tablets"
            && is_iphone(&page.model)
    });
    let mut rows = Vec::new();
    // One query each, in turn: never ten at once against the pool.
    for page in pages {
        let Some(band) = models
            .load_model_band(page)
            .await?
            .filter(|band| band.claim)
        else {
            continue;
        };
        rows.push(IphonePriceRow {
            slug: page.slug.clone(),
            name: page.name.clone(),
            n: u32::try_from(band.n).unwrap_or(u32::MAX),
            sellers: u32::try_from(band.sellers).unwrap_or(u32::MAX),
            p25: band.p25,
            p75: band.p75,
        });
    }
    sort_iphone_rows(&mut rows);
    // The process clock is always inside the range of a date.
    #[expect(clippy::cast_precision_loss, reason = "milliseconds of this century")]
    let computed_at = date::to_iso_string(at_ms as f64).unwrap_or_default();
    Ok(Arc::new(IphonePrices { rows, computed_at }))
}

/// `name.match(/iPhone (\d+)(.*)$/i)`: the generation, and what follows it, trimmed and in small letters.
fn parts(name: &str) -> (f64, String) {
    let found = name.char_indices().find_map(|(at, _)| {
        let (word, after) = name.get(at..)?.split_at_checked(7)?;
        if !word.eq_ignore_ascii_case("iphone ") {
            return None;
        }
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        let (digits, rest) = after.split_at_checked(end)?;
        // `.` stops at a line end, and `$` is the end of the text.
        if rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
            return None;
        }
        // No digit, no number.
        let generation: f64 = digits.parse().ok()?;
        Some((generation, text::to_lower_case(text::trim(rest))))
    });
    found.unwrap_or_default()
}

fn tier(rest: &str) -> u8 {
    match rest {
        "pro max" => 0,
        "pro" => 1,
        "plus" => 2,
        "air" => 3,
        "" => 4,
        "mini" => 5,
        "e" => 6,
        _ => 7,
    }
}

/// `sortIphoneRows`, in place: newest first, then the order of the line-up, then the name.
pub fn sort_iphone_rows(rows: &mut [IphonePriceRow]) {
    let names = LocaleOrder::new(Collation::Default);
    rows.sort_by(|a, b| {
        let ((a_gen, a_rest), (b_gen, b_rest)) = (parts(&a.name), parts(&b.name));
        b_gen
            .partial_cmp(&a_gen)
            .unwrap_or(Ordering::Equal)
            .then_with(|| tier(&a_rest).cmp(&tier(&b_rest)))
            .then_with(|| {
                // The tables are compiled in; `js_compat` tests that they are there.
                names.as_ref().map_or_else(
                    || compare_utf16(&a.name, &b.name),
                    |names| names.compare(&a.name, &b.name),
                )
            })
    });
}

/// `iphonePricesCsv`
#[must_use]
pub fn iphone_prices_csv(p: &IphonePrices, origin: &str) -> String {
    let mut out = IPHONE_CSV_COLUMNS.join(",");
    for row in &p.rows {
        let url = format!("{origin}{}", model_page_path(&row.slug, ModelPageLang::En));
        let fields = [
            CsvValue::Text(&p.computed_at),
            CsvValue::Text(&row.name),
            CsvValue::Num(f64::from(row.n)),
            CsvValue::Num(f64::from(row.sellers)),
            CsvValue::Num(row.p25),
            CsvValue::Num(row.p75),
            CsvValue::Text(&url),
        ];
        out.push_str("\r\n");
        out.push_str(&fields.map(csv_field).join(","));
    }
    out.push_str("\r\n");
    out
}

/// `iphonePricesDataset`: the JSON-LD of the page that is the home of the list.
#[must_use]
pub fn iphone_prices_dataset(p: &IphonePrices, origin: &str, url: &str, site_name: &str) -> Value {
    let day = date::parse(&p.computed_at).ok().and_then(vn_iso_day);
    let mut dataset = json!({
        "@context": "https://schema.org",
        "@type": "Dataset",
        "name": IPHONE_PRICES_NAME,
        "description": format!("The typical asking price (25th to 75th percentile) in Vietnamese đồng of each iPhone model with enough live listings on {site_name}, new and used together and every storage size, with the number of listings and of different sellers; computed hourly. A model is published only with at least 5 listings from at least 3 sellers. Asking prices, not sale prices."),
        "url": url,
        "creator": { "@type": "Organization", "name": site_name, "url": origin },
        "license": DATA_LICENCE_URL,
        "usageInfo": format!("{url}#cite"),
        "isAccessibleForFree": true,
        "dateModified": p.computed_at,
    });
    if let Some(object) = dataset.as_object_mut() {
        if let Some(day) = day {
            object.insert("temporalCoverage".to_owned(), Value::String(day));
        }
        object.insert(
            "spatialCoverage".to_owned(),
            json!({ "@type": "Place", "name": "Vietnam" }),
        );
        object.insert(
            "distribution".to_owned(),
            json!([{ "@type": "DataDownload", "encodingFormat": "text/csv", "contentUrl": format!("{origin}{IPHONE_PRICES_CSV}") }]),
        );
    }
    dataset
}

#[cfg(test)]
#[path = "iphone_prices_tests.rs"]
mod tests;
