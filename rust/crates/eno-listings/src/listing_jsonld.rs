//! `src/lib/listing-jsonld.ts`; unit `shared:lib#27`, note `shared-lib-27.md`.
//!
//! A listing as schema.org sees it. `None` where a page would say something about itself that is not so.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::home_rental_title::home_filed_as_goods;
use eno_base::price_unit::{UNIT_CODES, price_unit_suffix};
use eno_base::strip_md::plain_snippet;
use js_compat::text::{is_space, nfc, to_lower_case, trim};
use js_compat::{number, value};
use regress::Regex;
use serde_json::{Map, Value, json};
use url::Url;

use crate::apply_by::{is_iso_day, valid_through_of};
use crate::rent_index::is_monthly_rent;

/// `ListingLdKind`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LdKind {
    Rental,
    Goods,
    Service,
    Job,
}

#[derive(Clone, Debug)]
pub struct ListingLdInput {
    pub id: String,
    pub url: String,
    pub title: String,
    pub description: String,
    pub images: Vec<String>,
    pub price: f64,
    pub currency: String,
    pub price_unit: Option<String>,
    pub listing_type: String,
    pub category_slug: String,
    pub category_name: String,
    pub subcategory_slug: Option<String>,
    pub condition: Option<String>,
    pub status: String,
    pub seller_id: String,
    pub seller_name: String,
    pub seller_has_owner: bool,
    pub seller_is_business: bool,
    pub seller_official_partner: bool,
    pub imported: bool,
    pub is_booking: bool,
    pub brand_name: Option<String>,
    pub gtin: Option<String>,
    pub mpn: Option<String>,
    pub area_m2: Option<f64>,
    /// A vehicle's model year and odometer.
    pub year: Option<i32>,
    pub mileage_km: Option<i32>,
    pub attributes: Option<Map<String, Value>>,
    pub district: Option<String>,
    pub city: Option<String>,
    pub posted_at: String,
    /// Today in Vietnam, `YYYY-MM-DD`.
    pub today: String,
}

type Ld = Map<String, Value>;

const LEASE_OUT: &str = "http://purl.org/goodrelations/v1#LeaseOut";

#[must_use]
pub fn listing_ld_kind(listing_type: &str, category_slug: &str) -> Option<LdKind> {
    match listing_type {
        "job" => Some(LdKind::Job),
        "wanted" | "event" => None,
        _ if listing_type == "rent" || category_slug == "rentals" => Some(LdKind::Rental),
        "service" => Some(LdKind::Service),
        "sell" | "wholesale" | "free" => Some(LdKind::Goods),
        _ => None,
    }
}

/// An empty value counts as none.
fn set(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// `{ '@type': kind }` and what is added to it.
fn node(kind: &str) -> Ld {
    Ld::from_iter([("@type".to_owned(), kind.into())])
}

fn page(kind: Value) -> Ld {
    let mut out = Ld::new();
    put(&mut out, "@context", "https://schema.org");
    put(&mut out, "@type", kind);
    out
}

fn put(out: &mut Ld, key: &str, value: impl Into<Value>) {
    out.insert(key.to_owned(), value.into());
}

fn put_some(out: &mut Ld, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        put(out, key, value);
    }
}

fn positive(n: f64) -> bool {
    n.is_finite() && n > 0.0
}

/// The code of the unit a price is for: empty for none, `None` for one that has no code.
fn unit_code_of(price_unit: Option<&str>) -> Option<&'static str> {
    let Some(suffix) = price_unit_suffix(price_unit) else {
        return Some("");
    };
    let code = UNIT_CODES.iter().find(|(unit, _)| *unit == suffix);
    code.map(|(_, code)| *code)
}

fn rent_unit_code(price_unit: Option<&str>, seller_id: &str) -> Option<&'static str> {
    match unit_code_of(price_unit)? {
        "" => is_monthly_rent(price_unit, seller_id).then_some("MON"),
        code => Some(code),
    }
}

fn price_fields(out: &mut Ld, l: &ListingLdInput, unit_code: &str) {
    // A price for a kilogram stands twice: shops read the plain one.
    if unit_code.is_empty() || (unit_code == "KGM" && is_goods(l)) {
        put(out, "price", l.price);
    }
    put(out, "priceCurrency", l.currency.as_str());
    if !unit_code.is_empty() {
        let price = json!({
            "@type": "UnitPriceSpecification",
            "price": l.price,
            "priceCurrency": l.currency,
            "referenceQuantity": { "@type": "QuantitativeValue", "value": 1, "unitCode": unit_code },
        });
        put(out, "priceSpecification", price);
    }
}

fn is_goods(l: &ListingLdInput) -> bool {
    listing_ld_kind(&l.listing_type, &l.category_slug) == Some(LdKind::Goods)
}

fn offer(l: &ListingLdInput, unit_code: &str, lease: bool) -> Ld {
    let mut out = node("Offer");
    if lease {
        put(&mut out, "businessFunction", LEASE_OUT);
    }
    put(&mut out, "url", l.url.as_str());
    price_fields(&mut out, l, unit_code);
    out
}

fn seller(l: &ListingLdInput) -> Value {
    let organization = !l.seller_has_owner || l.seller_is_business || l.seller_official_partner;
    let kind = if organization {
        "Organization"
    } else {
        "Person"
    };
    json!({ "@type": kind, "name": l.seller_name })
}

fn condition_of(condition: Option<&str>) -> Option<&'static str> {
    let condition = to_lower_case(condition?);
    if condition == "new" || condition.contains("mới") {
        Some("https://schema.org/NewCondition")
    } else if condition.contains("refurb") {
        Some("https://schema.org/RefurbishedCondition")
    } else if condition == "used" || condition == "like_new" {
        Some("https://schema.org/UsedCondition")
    } else {
        None
    }
}

fn absolute_images(images: &[String], page_url: &str) -> Vec<String> {
    let origin = Url::parse(page_url)
        .ok()
        .map(|url| url.origin().ascii_serialization());
    let starts = |src: &str, scheme: &str| {
        let start = src.get(..scheme.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    };
    let absolute = |src: &String| {
        if starts(src, "https://") || starts(src, "http://") {
            return Some(src.clone());
        }
        let own = src.starts_with('/') && !src.starts_with("//");
        Some(format!("{}{src}", origin.as_ref().filter(|_| own)?))
    };
    images.iter().filter_map(absolute).collect()
}

fn common(out: &mut Ld, l: &ListingLdInput) {
    put(out, "name", l.title.as_str());
    let description = plain_snippet(&l.description);
    put_some(
        out,
        "description",
        Some(description).filter(|d| !d.is_empty()),
    );
    let images = absolute_images(&l.images, &l.url);
    put_some(
        out,
        "image",
        Some(images).filter(|images| !images.is_empty()),
    );
}

/// A number of rooms in one or two digits. Six is six or more.
fn room_count(l: &ListingLdInput, key: &str) -> Option<u8> {
    let text = match l.attributes.as_ref()?.get(key)? {
        Value::String(text) => text.clone(),
        Value::Number(n) => number::to_string(n.as_f64()?),
        _ => return None,
    };
    let text = trim(&text);
    let digits = (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|_| digits)
}

const MANY_ROOMS: u8 = 6;

fn room_fields(out: &mut Ld, l: &ListingLdInput) {
    match room_count(l, "bedrooms") {
        Some(MANY_ROOMS..) => {
            let many = json!({ "@type": "QuantitativeValue", "minValue": MANY_ROOMS });
            put(out, "numberOfBedrooms", many);
        }
        beds => put_some(out, "numberOfBedrooms", beds),
    }
    let baths = room_count(l, "bathrooms").filter(|baths| *baths < MANY_ROOMS);
    put_some(out, "numberOfBathroomsTotal", baths);
}

fn floor_size(out: &mut Ld, l: &ListingLdInput) {
    let size = l.area_m2.filter(|area| positive(*area));
    let size =
        size.map(|area| json!({ "@type": "QuantitativeValue", "value": area, "unitCode": "MTK" }));
    put_some(out, "floorSize", size);
}

fn address(l: &ListingLdInput) -> Ld {
    let mut out = node("PostalAddress");
    put_some(&mut out, "addressLocality", set(l.district.as_deref()));
    put_some(&mut out, "addressRegion", set(l.city.as_deref()));
    put(&mut out, "addressCountry", "VN");
    out
}

/// `None` only if one does not compile; a test says they do.
static RENT_TO_OWN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(r"rent[\s-]*to[\s-]*own|lease[\s-]*to[\s-]*own|thuê\s+(?:để\s+)?(?:mua|sở hữu)|thuê\s+trả\s+góp", "iu").ok()
});
static MILLION_RANGE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::with_flags(r"^(\d{1,3})\s*[–-]\s*(\d{1,3})\s*(?:million|triệu|tr)\.?(?:\s*(?:VND|VNĐ|đ|₫))?(?:\s*\/\s*|\s+(?:a|per|mỗi|một)\s+)(?:month|tháng)$", "iu").ok()
});

/// A vehicle for hire is a service.
fn hire_ld(l: &ListingLdInput, service: &str) -> Option<Ld> {
    let unit_code = unit_code_of(l.price_unit.as_deref())?;
    if !matches!(unit_code, "HUR" | "DAY" | "WEE" | "MON") || !positive(l.price) {
        return None;
    }
    let to_own = RENT_TO_OWN.as_ref()?;
    if to_own.find(&l.title).is_some() || to_own.find(&l.description).is_some() {
        return None;
    }
    let mut out = page("Service".into());
    put(&mut out, "url", l.url.as_str());
    common(&mut out, l);
    put(&mut out, "serviceType", service);
    if !l.imported || l.seller_official_partner {
        put(&mut out, "provider", seller(l));
    }
    put(&mut out, "category", l.category_name.as_str());
    put(&mut out, "offers", offer(l, unit_code, true));
    Some(out)
}

fn rental_ld(l: &ListingLdInput) -> Option<Ld> {
    let entity = match set(l.subcategory_slug.as_deref()) {
        Some("car-rental") => return hire_ld(l, "Car rental"),
        Some("motorbike-rental") => return hire_ld(l, "Motorbike rental"),
        Some("bicycle-rental") => return hire_ld(l, "Bicycle rental"),
        Some("ebike-rental") => return hire_ld(l, "Electric bike rental"),
        Some("apartment-rental") => "Apartment",
        Some("house-rental") => "House",
        Some("room-rental") => "Room",
        Some("office-rental") | None => "Place",
        Some(_) => return None,
    };
    let mut entity_ld = node(entity);
    if entity != "Place" {
        floor_size(&mut entity_ld, l);
        room_fields(&mut entity_ld, l);
    }
    put(&mut entity_ld, "address", address(l));
    let mut out = page("RealEstateListing".into());
    put(&mut out, "url", l.url.as_str());
    common(&mut out, l);
    if !l.imported {
        put(&mut out, "datePosted", l.posted_at.as_str());
    }
    put(&mut out, "mainEntity", entity_ld);
    let unit_code = rent_unit_code(l.price_unit.as_deref(), &l.seller_id);
    let unit_code = unit_code.filter(|_| positive(l.price));
    put_some(
        &mut out,
        "offers",
        unit_code.map(|code| offer(l, code, true)),
    );
    Some(out)
}

/// What the thing for sale is besides a product, and its facts.
fn thing(l: &ListingLdInput) -> Option<(&'static str, Ld)> {
    let mut facts = Ld::new();
    let sub = l.subcategory_slug.as_deref()?;
    let home = match (l.category_slug.as_str(), sub) {
        ("vehicles", "car") => return Some(("Car", vehicle(l))),
        ("vehicles", "motorbike") => return Some(("Motorcycle", vehicle(l))),
        ("property", "apartment") => "Apartment",
        ("property", "house") => "House",
        ("property", "land" | "office-retail") => "Place",
        _ => return None,
    };
    if home == "Apartment" {
        floor_size(&mut facts, l);
    }
    if home != "Place" {
        room_fields(&mut facts, l);
    }
    put(&mut facts, "address", address(l));
    Some((home, facts))
}

fn vehicle(l: &ListingLdInput) -> Ld {
    let mut facts = Ld::new();
    let own = |key: &str| {
        // `String(…)`: a list with one word is that word.
        value::to_text(l.attributes.as_ref().and_then(|a| a.get(key)))
    };
    let year = l.year.filter(|year| *year > 0);
    put_some(
        &mut facts,
        "vehicleModelDate",
        year.map(|year| year.to_string()),
    );
    let mileage = l.mileage_km.filter(|km| *km > 0);
    let mileage =
        mileage.map(|km| json!({ "@type": "QuantitativeValue", "value": km, "unitCode": "KMT" }));
    put_some(&mut facts, "mileageFromOdometer", mileage);
    let fuel = match own("fuel").as_str() {
        "petrol" => Some("Petrol"),
        "diesel" => Some("Diesel"),
        "hybrid" => Some("Hybrid"),
        "electric" => Some("Electric"),
        _ => None,
    };
    put_some(&mut facts, "fuelType", fuel);
    let transmission = match own("transmission").as_str() {
        "automatic" => Some("Automatic"),
        "manual" => Some("Manual"),
        _ => None,
    };
    put_some(&mut facts, "vehicleTransmission", transmission);
    facts
}

fn goods_ld(l: &ListingLdInput) -> Option<Ld> {
    let unit_code = unit_code_of(l.price_unit.as_deref())?;
    let free = l.price == 0.0 && l.listing_type == "free";
    if !(positive(l.price) || free) || (l.is_booking && !unit_code.is_empty()) {
        return None;
    }
    let mut offers;
    if l.is_booking {
        offers = node("AggregateOffer");
        put(&mut offers, "url", l.url.as_str());
        put(&mut offers, "lowPrice", l.price);
        put(&mut offers, "priceCurrency", l.currency.as_str());
    } else {
        offers = offer(l, unit_code, false);
        let sold = l.status == "sold";
        let stock = if sold { "SoldOut" } else { "InStock" };
        put(
            &mut offers,
            "availability",
            format!("https://schema.org/{stock}"),
        );
        put_some(
            &mut offers,
            "itemCondition",
            condition_of(l.condition.as_deref()),
        );
        put(&mut offers, "seller", seller(l));
    }
    let thing = thing(l).filter(|_| !l.is_booking);
    let kind = match &thing {
        Some((kind, _)) => json!(["Product", kind]),
        None => "Product".into(),
    };
    let mut out = page(kind);
    common(&mut out, l);
    out.extend(thing.into_iter().flat_map(|(_, facts)| facts));
    put(&mut out, "sku", l.id.as_str());
    let brand = set(l.brand_name.as_deref());
    put_some(
        &mut out,
        "brand",
        brand.map(|name| json!({ "@type": "Brand", "name": name })),
    );
    put_some(&mut out, "gtin", set(l.gtin.as_deref()));
    put_some(&mut out, "mpn", set(l.mpn.as_deref()));
    put(&mut out, "category", l.category_name.as_str());
    put(&mut out, "offers", offers);
    Some(out)
}

fn service_ld(l: &ListingLdInput) -> Ld {
    let mut out = page("Service".into());
    put(&mut out, "url", l.url.as_str());
    common(&mut out, l);
    put(&mut out, "provider", seller(l));
    put(&mut out, "category", l.category_name.as_str());
    let unit_code = unit_code_of(l.price_unit.as_deref()).filter(|_| positive(l.price));
    put_some(
        &mut out,
        "offers",
        unit_code.map(|code| offer(l, code, false)),
    );
    out
}

fn employment_type(job_type: &str) -> Option<&'static str> {
    match job_type {
        "fulltime" => Some("FULL_TIME"),
        "parttime" => Some("PART_TIME"),
        "contract" | "freelance" => Some("CONTRACTOR"),
        "temporary" => Some("TEMPORARY"),
        _ => None,
    }
}

const SALARY_TOP: f64 = 100_000_000.0;

/// "15 - 20 triệu/tháng", when its lower end is the stored price.
fn stated_monthly_range(text: &str, price: f64) -> Option<(f64, f64)> {
    if !positive(price) {
        return None;
    }
    let text = nfc(text);
    let words: Vec<&str> = text
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    let text = words.join(" ");
    let m = MILLION_RANGE.as_ref()?.find(&text)?;
    let end = |at: usize| Some(number::from_text(&text[m.group(at)?]) * 1_000_000.0);
    let (min, max) = (end(1)?, end(2)?);
    let fits = max > min && max <= SALARY_TOP && min.total_cmp(&price).is_eq();
    fits.then_some((min, max))
}

/// The words of an attribute that is one text or a list, in lower case.
fn words(l: &ListingLdInput, key: &str) -> Vec<String> {
    let texts = match l.attributes.as_ref().and_then(|a| a.get(key)) {
        Some(Value::String(text)) => vec![text.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let texts = texts.into_iter().map(|text| to_lower_case(trim(text)));
    texts.filter(|text| !text.is_empty()).collect()
}

/// Only a live job that was posted here, by a shop or a business.
#[must_use]
pub fn publishes_job_posting(
    imported: bool,
    status: &str,
    has_owner: bool,
    business: bool,
    partner: bool,
) -> bool {
    !imported && status == "active" && (!has_owner || business || partner)
}

fn job_ld(l: &ListingLdInput) -> Option<Ld> {
    let (owner, business) = (l.seller_has_owner, l.seller_is_business);
    let partner = l.seller_official_partner;
    if !publishes_job_posting(l.imported, &l.status, owner, business, partner) {
        return None;
    }
    let own = |key: &str| l.attributes.as_ref().and_then(|a| a.get(key));
    let stated = own("applyBy").and_then(Value::as_str);
    let apply_by = stated.filter(|day| is_iso_day(day));
    if apply_by.is_some_and(|day| day < l.today.as_str()) {
        return None;
    }
    let sub = l.subcategory_slug.as_deref();
    let types = words(l, "jobtype");
    let mut employment: Vec<&str> = Vec::new();
    let intern = (sub == Some("internship")).then_some("INTERN");
    for kind in types
        .iter()
        .filter_map(|t| employment_type(t))
        .chain(intern)
    {
        if !employment.contains(&kind) {
            employment.push(kind);
        }
    }
    let modes = words(l, "workMode");
    let is_remote = |word: &String| word == "remote";
    if modes.is_empty() && (types.iter().any(is_remote) || sub == Some("remote-freelance")) {
        return None;
    }
    let remote = !modes.is_empty() && modes.iter().all(is_remote);

    let description = plain_snippet(&l.description);
    let description = Some(description).filter(|description| !description.is_empty());
    let mut out = page("JobPosting".into());
    put(&mut out, "url", l.url.as_str());
    put(&mut out, "title", l.title.as_str());
    put(
        &mut out,
        "description",
        description.as_deref().unwrap_or(&l.title),
    );
    put(&mut out, "datePosted", l.posted_at.as_str());
    let employer = json!({ "@type": "Organization", "name": l.seller_name });
    put(&mut out, "hiringOrganization", employer);
    let employment = match employment.as_slice() {
        [] => None,
        [one] => Some(json!(one)),
        more => Some(json!(more)),
    };
    put_some(&mut out, "employmentType", employment);
    let has_place = set(l.district.as_deref())
        .or(set(l.city.as_deref()))
        .is_some();
    if has_place || !remote {
        let mut place = node("Place");
        put(&mut place, "address", address(l));
        put(&mut out, "jobLocation", place);
    }
    if remote {
        put(&mut out, "jobLocationType", "TELECOMMUTE");
        let country = json!({ "@type": "Country", "name": "Vietnam" });
        put(&mut out, "applicantLocationRequirements", country);
    }
    put_some(&mut out, "baseSalary", salary(l));
    let through = apply_by.and_then(|_| valid_through_of(own("applyBy")));
    put_some(&mut out, "validThrough", through);
    Some(out)
}

fn salary(l: &ListingLdInput) -> Option<Value> {
    let period = match unit_code_of(l.price_unit.as_deref())? {
        "" | "MON" => "MONTH",
        "HUR" => "HOUR",
        "DAY" => "DAY",
        "WEE" => "WEEK",
        _ => return None,
    };
    let stated = l
        .attributes
        .as_ref()
        .and_then(|a| a.get("salaryText")?.as_str());
    let value = match stated.filter(|text| !trim(text).is_empty()) {
        // What the text says goes before the number, and is said only when both agree.
        Some(text) => {
            let monthly = period == "MONTH" && l.currency == "VND";
            let range = stated_monthly_range(text, l.price).filter(|_| monthly);
            let (min, max) = range?;
            json!({ "@type": "QuantitativeValue", "minValue": min, "maxValue": max, "unitText": period })
        }
        None if positive(l.price) => {
            json!({ "@type": "QuantitativeValue", "value": l.price, "unitText": period })
        }
        None => return None,
    };
    Some(json!({ "@type": "MonetaryAmount", "currency": l.currency, "value": value }))
}

#[must_use]
pub fn listing_json_ld(l: &ListingLdInput) -> Option<Map<String, Value>> {
    if home_filed_as_goods(&l.category_slug, &l.listing_type, &l.title, None) {
        return None;
    }
    match listing_ld_kind(&l.listing_type, &l.category_slug)? {
        LdKind::Rental => rental_ld(l),
        LdKind::Goods => goods_ld(l),
        LdKind::Service => Some(service_ld(l)),
        LdKind::Job => job_ld(l),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;

    /// The kept cases, or all of them when `SHARED_LIB_3_FULL` names the folder with the whole recording.
    pub(crate) fn cases(name: &str, kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_3_FULL").ok();
        let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
        let text = full.as_deref().unwrap_or(kept);
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// With JavaScript's numbers.
    pub(crate) fn plain(value: &Value) -> Value {
        serde_json::from_str(&js_compat::json::stringify(value).unwrap()).unwrap()
    }

    fn input(v: &Value) -> ListingLdInput {
        let text = |key: &str| v[key].as_str().map(str::to_owned);
        let must = |key: &str| text(key).unwrap();
        let flag = |key: &str| v[key] == true;
        let whole = |key: &str| v[key].as_i64().map(|n| n.try_into().unwrap());
        ListingLdInput {
            id: must("id"),
            url: must("url"),
            title: must("title"),
            description: must("description"),
            images: serde_json::from_value(v["images"].clone()).unwrap(),
            price: v["price"].as_f64().unwrap(),
            currency: must("currency"),
            price_unit: text("priceUnit"),
            listing_type: must("listingType"),
            category_slug: must("categorySlug"),
            category_name: must("categoryName"),
            subcategory_slug: text("subcategorySlug"),
            condition: text("condition"),
            status: must("status"),
            seller_id: must("sellerId"),
            seller_name: must("sellerName"),
            seller_has_owner: flag("sellerHasOwner"),
            seller_is_business: flag("sellerIsBusiness"),
            seller_official_partner: flag("sellerOfficialPartner"),
            imported: flag("imported"),
            is_booking: flag("isBooking"),
            brand_name: text("brandName"),
            gtin: text("gtin"),
            mpn: text("mpn"),
            area_m2: v["areaM2"].as_f64(),
            year: whole("year"),
            mileage_km: whole("mileageKm"),
            attributes: v["attributes"].as_object().cloned(),
            district: text("district"),
            city: text("city"),
            posted_at: must("postedAt"),
            today: must("today"),
        }
    }

    /// Key by key in one order.
    fn compare(jobs: bool) {
        let kept = if jobs {
            include_str!("../tests/fixtures/shared-lib-3-jsonld-jobs.jsonl")
        } else {
            include_str!("../tests/fixtures/shared-lib-3-jsonld.jsonl")
        };
        let (mut some, mut none) = (0, 0);
        for case in cases("jsonld", kept) {
            let l = input(&case["l"]);
            if (l.listing_type == "job") != jobs {
                continue;
            }
            let got = listing_json_ld(&l).map_or(Value::Null, Value::Object);
            let text = |v: &Value| js_compat::json::stringify(v).unwrap();
            assert_eq!(text(&got), text(&case["out"]), "{}", case["l"]);
            *(if got.is_null() { &mut none } else { &mut some }) += 1;
        }
        assert!(some > 5 && none > 5, "{some} {none}");
    }

    #[test]
    fn as_typescript() {
        compare(false);
    }

    #[test]
    fn jobs_as_typescript() {
        compare(true);
    }
}

#[cfg(test)]
#[path = "listing_jsonld_tests.rs"]
mod recorded_again;
