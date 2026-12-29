//! `src/lib/digest.ts` and `src/lib/emails/weekly-digest.ts`; unit `area:cron-digest-daily#1`, note `area-cron-digest-daily-1.md`.
//!
//! What the digest shows (the two newest apartments and the two newest teachers of the last seven days), and the email made of it.
//!
//! ⛔ Every byte of the email counts, the spaces of its empty lines too: Resend refuses a repeated key with another payload.
//! ⛔ Deliberately short (owner, 2026-10-15): the four cards and "sell your second-hand items", nothing else.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::district_canonical::{label, link_slug};
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime};
use eno_send::emails_layout::email::{BLUE, BORDER, INK, MUTED};
use eno_send::emails_layout::{BrandEmail, email_cta, esc, render_brand_email};
use js_compat::json;
use js_compat::text::{is_space, trim, trim_end, utf16_len, utf16_slice};
use js_compat::url::Query;
use js_compat::value::{to_number, to_text};
use url::{ParseError, Url};

/// Cards of each kind.
const CARDS: usize = 2;
/// Rows read of each kind: enough that rows without a picture or with a typo leave two cards.
const FETCH: i64 = 50;
/// "This week" is a promise. A teacher counts from the day the listing was made, not from the day it went live.
const WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// VND a month. Outside of it lie typos and warehouses.
const PRICE_MIN: f64 = 2_000_000.0;
const PRICE_MAX: f64 = 80_000_000.0;
const TINT: &str = "#e8f1fb";

#[derive(Clone, Debug, PartialEq)]
pub struct DigestApartment {
    pub id: String,
    /// "Apartment · 2 bed · 1 bath · 64 m²"
    pub heading: String,
    pub price: f64,
    pub currency: String,
    /// As stored; the email shows [`email_thumb`] of it.
    pub image: String,
    /// "Binh Thanh District"
    pub area: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigestTeacher {
    pub id: String,
    pub name: String,
    pub headline: Option<String>,
    pub image: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigestContent {
    pub apartments: Vec<DigestApartment>,
    pub teachers: Vec<DigestTeacher>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Home {
    id: String,
    title: String,
    price: f64,
    currency: String,
    images: String,
    district: Option<String>,
    city: String,
    #[sqlx(rename = "areaM2")]
    area_m2: Option<f64>,
    attributes: Option<String>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Teacher {
    id: String,
    title: String,
    images: String,
    full_name: String,
    headline: String,
    photo_url: Option<String>,
}

/// The first of a JSON list of addresses, whatever it is.
fn first_image(images: &str) -> Option<String> {
    let images = json::parse(images).ok()?;
    let first = images.as_array()?.first()?;
    Some(to_text(Some(first))).filter(|image| !image.is_empty())
}

/// `/\s+for rent\b/i`: where the words begin.
fn for_rent_at(title: &str) -> Option<usize> {
    const WORDS: &[u8] = b"for rent";
    let is_word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    title
        .as_bytes()
        .windows(WORDS.len())
        .enumerate()
        .filter(|(_, words)| words.eq_ignore_ascii_case(WORDS))
        .map(|(at, _)| at)
        .find(|&at| {
            title[..at].ends_with(is_space)
                && !title.as_bytes().get(at + WORDS.len()).is_some_and(is_word)
        })
}

/// `homeHeading`: an importer's title up to " for rent", at most 70 UTF-16 units.
#[must_use]
pub fn home_heading(title: &str) -> String {
    let cut = trim(for_rent_at(title).map_or(title, |at| &title[..at]));
    let heading = if utf16_len(cut) >= 3 {
        cut
    } else {
        trim(title)
    };
    if utf16_len(heading) > 70 {
        let start = utf16_slice(heading, 0, Some(67));
        format!("{}…", trim_end(&start))
    } else {
        heading.to_owned()
    }
}

fn bedrooms_of(attributes: Option<&str>) -> Option<f64> {
    let attributes = json::parse(attributes?).ok()?;
    let bedrooms = to_number(attributes.get("bedrooms"));
    (bedrooms.is_finite() && bedrooms > 0.0).then_some(bedrooms)
}

/// `plausibleHome`: false for a floor area under 12 m², or under 15 m² for each bedroom: that is one room or the width of the plot.
#[must_use]
pub fn plausible_home(area_m2: Option<f64>, attributes: Option<&str>) -> bool {
    let Some(area) = area_m2 else {
        return true;
    };
    area >= 12.0 && bedrooms_of(attributes).is_none_or(|bedrooms| area >= 15.0 * bedrooms)
}

fn apartment(home: Home) -> Option<DigestApartment> {
    let image = first_image(&home.images)?;
    if !plausible_home(home.area_m2, home.attributes.as_deref()) {
        return None;
    }
    let district = home.district.as_deref();
    let slug = district
        .filter(|name| !trim(name).is_empty())
        .map(link_slug)
        .filter(|slug| !slug.is_empty());
    let area = match slug {
        Some(slug) => Some(label(&slug, district).en),
        None => Some(home.city).filter(|city| !city.is_empty()),
    };
    Some(DigestApartment {
        heading: home_heading(&home.title),
        id: home.id,
        price: home.price,
        currency: home.currency,
        image,
        area,
    })
}

/// Trimmed; nothing when nothing is left.
fn words(s: &str) -> Option<String> {
    let s = trim(s);
    (!s.is_empty()).then(|| s.to_owned())
}

fn teacher(row: Teacher) -> Option<DigestTeacher> {
    let photo = row.photo_url.as_deref().and_then(words);
    Some(DigestTeacher {
        image: photo.or_else(|| first_image(&row.images))?,
        id: row.id,
        name: words(&row.full_name).unwrap_or(row.title),
        headline: words(&row.headline),
    })
}

/// The condition both reads share: `scopedListingWhere`, live, and new since `$4`. ⚠️ `createdAt`, never `postedAt`: importers keep the
/// portal's own date there.
macro_rules! newest {
    ($select:literal, $and:literal) => {
        concat!(
            $select,
            r#" WHERE ($1::text[] IS NULL OR l."sellerId" = ANY($1))
             AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2))
             AND ($3::text IS NULL OR l."categoryId" <> $3)
             AND l.verified AND l.status = 'active' AND l."createdAt" >= $4 AND "#,
            $and,
            r#" ORDER BY l."createdAt" DESC, l.id DESC LIMIT $5"#
        )
    };
}

async fn newest_homes(db: &Db, scope: &ListingScope, since: DbTime) -> Result<Vec<Home>, DbError> {
    let sellers = scope.seller.as_ref();
    Ok(sqlx::query_as(newest!(
        r#"SELECT l.id, l.title, l.price, l.currency, l.images, l.district, l.city, l."areaM2", l.attributes
             FROM public."Listing" l JOIN public."Category" c ON c.id = l."categoryId""#,
        r#"c.slug = 'rentals' AND l."subcategorySlug" = 'apartment-rental' AND l.price >= $6 AND l.price <= $7 AND l.images <> '[]'"#
    ))
    .bind(sellers.and_then(|sellers| sellers.r#in.as_deref()))
    .bind(sellers.and_then(|sellers| sellers.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .bind(since)
    .bind(FETCH)
    .bind(PRICE_MIN)
    .bind(PRICE_MAX)
    .fetch_all(db)
    .await?)
}

async fn newest_teachers(
    db: &Db,
    scope: &ListingScope,
    since: DbTime,
) -> Result<Vec<Teacher>, DbError> {
    let sellers = scope.seller.as_ref();
    Ok(sqlx::query_as(newest!(
        r#"SELECT l.id, l.title, l.images, t."fullName", t.headline, t."photoUrl"
             FROM public."Listing" l JOIN public."TeacherProfile" t ON t."listingId" = l.id"#,
        r#"l."listingType" = $6 AND t.status = 'live'"#
    ))
    .bind(sellers.and_then(|sellers| sellers.r#in.as_deref()))
    .bind(sellers.and_then(|sellers| sellers.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .bind(since)
    .bind(FETCH)
    .bind(TEACHER_LISTING_TYPE)
    .fetch_all(db)
    .await?)
}

/// `getDigestContent`: the same for everybody.
///
/// # Errors
/// The database's, and the refusal of [`EditionScope`] when it cannot tell whose listings to leave out.
pub async fn get_digest_content(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    now: DbTime,
) -> Result<DigestContent, ScopeError> {
    let since = DbTime::from_millis(now.millis().saturating_sub(WINDOW_MS)).unwrap_or(now);
    let homes = async {
        let scope = scope.scoped_listing(memo, false).await?;
        Ok::<_, ScopeError>(newest_homes(db, &scope, since).await?)
    };
    let teachers = async {
        let scope = scope.scoped_listing(memo, true).await?;
        Ok::<_, ScopeError>(newest_teachers(db, &scope, since).await?)
    };
    let (homes, teachers) = tokio::try_join!(homes, teachers)?;
    Ok(DigestContent {
        apartments: homes
            .into_iter()
            .filter_map(apartment)
            .take(CARDS)
            .collect(),
        teachers: teachers
            .into_iter()
            .filter_map(teacher)
            .take(CARDS)
            .collect(),
    })
}

/// `track`: our own address, marked so that a click is known to come from this email.
///
/// # Errors
/// When it is no whole address.
pub fn track(url: &str, content: &str) -> Result<String, ParseError> {
    let mut url = Url::parse(url)?;
    // `Query::parse` takes one `?` off the front.
    let mut query = Query::parse(&format!("?{}", url.query().unwrap_or_default()));
    query.set("utm_source", "eno");
    query.set("utm_medium", "email");
    query.set("utm_campaign", "weekly-digest");
    query.set("utm_content", content);
    url.set_query(Some(&query.to_string()));
    Ok(url.into())
}

/// `emailThumb`: a photo of our storage as a 4:3 JPEG. Stored photos are WebP, which Outlook does not show, in every shape. ⚠️ Not
/// larger: the storage never enlarges and would answer in another shape. Any other address stays as it is.
#[must_use]
pub fn email_thumb(url: &str) -> String {
    let ours = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .and_then(|(host, path)| Some((host, path.strip_prefix("storage/v1/object/public/")?)))
        .filter(|(host, path)| !host.is_empty() && !path.is_empty() && !path.contains(['?', '#']));
    match ours {
        Some((host, path)) => format!(
            "https://{host}/storage/v1/render/image/public/{path}?width=300&height=225&resize=cover&quality=80"
        ),
        None => url.to_owned(),
    }
}

/// `shortText`: by character, where [`home_heading`] counts UTF-16.
fn short_text(t: &str) -> String {
    if t.chars().count() > 70 {
        let start: String = t.chars().take(67).collect();
        format!("{}…", trim_end(&start))
    } else {
        t.to_owned()
    }
}

/// `firstName`: none when it does not look like a name to greet.
fn first_name(name: Option<&str>) -> Option<&str> {
    let first = trim(name?).split(is_space).next()?;
    let odd = first.is_empty()
        || utf16_len(first) > 24
        || first.contains(|c: char| c == '@' || c.is_ascii_digit());
    (!odd).then_some(first)
}

fn listing_url(origin: &str, id: &str, kind: &str, i: usize) -> Result<String, ParseError> {
    track(
        &format!("{origin}/listings/{id}"),
        &format!("{kind}-{}", i + 1),
    )
}

fn price_of(a: &DigestApartment) -> String {
    format!(
        "{} / month",
        format_money_full(a.price, &a.currency, MoneyLocale::En)
    )
}

/// An empty text counts as none, as in TypeScript.
fn shown(text: Option<&String>) -> Option<&String> {
    text.filter(|text| !text.is_empty())
}

fn apartment_card(a: &DigestApartment, i: usize, origin: &str) -> Result<String, ParseError> {
    let url = esc(&listing_url(origin, &a.id, "apartment", i)?);
    let (image, heading, price) = (
        esc(&email_thumb(&a.image)),
        esc(&a.heading),
        esc(&price_of(a)),
    );
    let area = shown(a.area.as_ref()).map_or_else(String::new, |area| {
        format!(
            r#"<div style="margin-top:2px;font-size:12px;color:{MUTED};">{}</div>"#,
            esc(area)
        )
    });
    Ok(format!(
        r#"
      <td width="50%" valign="top" style="padding:8px;">
        <a href="{url}" style="text-decoration:none;color:{INK};display:block;">
          <img src="{image}" width="260" height="195" alt="{heading}" style="display:block;width:100%;max-width:260px;height:auto;border-radius:12px;border:1px solid {BORDER};" />
          <div style="margin-top:8px;font-size:16px;font-weight:700;color:{BLUE};">{price}</div>
          <div style="margin-top:2px;font-size:14px;font-weight:600;color:{INK};line-height:1.35;">{heading}</div>
          {area}
          <div style="margin-top:6px;font-size:13px;font-weight:700;color:{BLUE};">View apartment →</div>
        </a>
      </td>"#
    ))
}

fn teacher_card(t: &DigestTeacher, i: usize, origin: &str) -> Result<String, ParseError> {
    let url = esc(&listing_url(origin, &t.id, "teacher", i)?);
    let (image, name) = (esc(&email_thumb(&t.image)), esc(&t.name));
    let headline = shown(t.headline.as_ref()).map_or_else(String::new, |headline| {
        format!(
            r#"<div style="margin-top:2px;font-size:13px;color:{MUTED};line-height:1.4;">{}</div>"#,
            esc(&short_text(headline))
        )
    });
    Ok(format!(
        r#"
      <td width="50%" valign="top" style="padding:8px;">
        <a href="{url}" style="text-decoration:none;color:{INK};display:block;">
          <img src="{image}" width="260" height="195" alt="{name}" style="display:block;width:100%;max-width:260px;height:auto;border-radius:12px;border:1px solid {BORDER};" />
          <div style="margin-top:8px;font-size:15px;font-weight:700;color:{INK};line-height:1.35;">{name}</div>
          {headline}
          <div style="margin-top:6px;font-size:13px;font-weight:700;color:{BLUE};">View profile →</div>
        </a>
      </td>"#
    ))
}

/// Two cells in a row.
fn grid(cells: &[String]) -> String {
    let mut rows = String::new();
    for pair in cells.chunks(2) {
        let second = pair.get(1).map_or(
            r#"<td width="50%" style="padding:8px;"></td>"#,
            String::as_str,
        );
        rows.push_str(&format!("<tr>{}{second}</tr>", pair[0]));
    }
    format!(
        r#"<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="border-collapse:collapse;">{rows}</table>"#
    )
}

/// Nothing without cards.
fn section(title: &str, cells: &[String]) -> String {
    if cells.is_empty() {
        return String::new();
    }
    let (title, grid) = (esc(title), grid(cells));
    format!(
        r#"
      <tr><td style="padding:4px 16px 0;">
        <h2 style="margin:24px 8px 0;font-size:13px;font-weight:800;letter-spacing:0.06em;text-transform:uppercase;color:{MUTED};">{title}</h2>
        {grid}
      </td></tr>"#
    )
}

fn sell_url(origin: &str) -> Result<String, ParseError> {
    track(&format!("{origin}/post"), "sell")
}

fn sell_panel(origin: &str, site_name: &str) -> Result<String, ParseError> {
    let site = esc(site_name);
    let cta = email_cta("Post an item for sale", &sell_url(origin)?);
    Ok(format!(
        r#"
      <tr><td style="padding:24px 16px 0;">
        <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:{TINT};border-radius:14px;">
          <tr><td style="padding:18px 20px;">
            <div style="font-size:16px;font-weight:800;color:{INK};">Have second-hand items to sell?</div>
            <p style="margin:6px 0 14px;font-size:14px;color:{INK};line-height:1.5;">Furniture, appliances, a bike you're leaving behind — list them on {site} in a few minutes. Posting is free.</p>
            {cta}
          </td></tr>
        </table>
      </td></tr>"#
    ))
}

fn text_version(
    c: &DigestContent,
    origin: &str,
    unsubscribe_url: &str,
    site: &str,
    hi: String,
) -> Result<String, ParseError> {
    let mut lines = vec![hi, String::new()];
    if !c.apartments.is_empty() {
        lines.extend(["NEW APARTMENTS THIS WEEK".to_owned(), String::new()]);
        for (i, a) in c.apartments.iter().enumerate() {
            let area = shown(a.area.as_ref()).map_or_else(String::new, |area| format!(", {area}"));
            lines.push(format!("• {} — {}{area}", price_of(a), a.heading));
            lines.push(format!("  {}", listing_url(origin, &a.id, "apartment", i)?));
        }
    }
    if !c.teachers.is_empty() {
        lines.extend(["", "NEW TEACHERS THIS WEEK", ""].map(str::to_owned));
        for (i, t) in c.teachers.iter().enumerate() {
            let headline =
                shown(t.headline.as_ref()).map_or_else(String::new, |line| format!(" — {line}"));
            lines.push(format!("• {}{headline}", t.name));
            lines.push(format!("  {}", listing_url(origin, &t.id, "teacher", i)?));
        }
    }
    let sell = sell_url(origin)?;
    lines.extend([
        String::new(),
        format!("Have second-hand items to sell? List them free on {site}: {sell}"),
        String::new(),
        format!("Unsubscribe: {unsubscribe_url}"),
    ]);
    Ok(lines.join("\n"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub subject: String,
    pub html: String,
    pub text: String,
}

/// `renderWeeklyDigest`: English for everybody.
///
/// # Errors
/// When `origin` is no whole address.
pub fn render_weekly_digest(
    c: &DigestContent,
    origin: &str,
    unsubscribe_url: &str,
    recipient_name: Option<&str>,
    site_name: &str,
) -> Result<Rendered, ParseError> {
    let hi = first_name(recipient_name)
        .map_or_else(|| "Hi there,".to_owned(), |who| format!("Hi {who},"));

    let counted = |count: usize, one: &str| match count {
        0 => None,
        1 => Some(format!("1 new {one}")),
        n => Some(format!("{n} new {one}s")),
    };
    let bits: Vec<String> = [
        counted(c.apartments.len(), "apartment"),
        counted(c.teachers.len(), "teacher"),
    ]
    .into_iter()
    .flatten()
    .collect();
    // Only what is below: a week without teachers does not claim them.
    let (hero_what, homes) = match (c.apartments.is_empty(), c.teachers.is_empty()) {
        (false, false) => ("apartments and teachers", "homes and teachers"),
        (false, true) => ("apartments", "homes"),
        (true, false) => ("teachers", "teachers"),
        (true, true) => ("listings", ""),
    };
    let (subject, preheader) = if bits.is_empty() {
        (
            format!("What's new on {site_name} this week"),
            format!("The newest listings on {site_name} this week."),
        )
    } else {
        (
            format!("{} on {site_name} this week", bits.join(" & ")),
            format!(
                "This week's newest {homes} on {site_name} — and a free way to sell what you're leaving behind."
            ),
        )
    };

    let (hello, site) = (esc(&hi), esc(site_name));
    let mut body_html = format!(
        r#"
      <tr><td style="padding:12px 24px 0;">
        <p style="margin:0;font-size:15px;color:{INK};">{hello}</p>
        <h1 style="margin:8px 0 0;font-size:22px;line-height:1.3;font-weight:800;color:{INK};letter-spacing:-0.02em;">What's new on {site} this week</h1>
        <p style="margin:6px 0 0;font-size:14px;color:{MUTED};line-height:1.5;">The newest {hero_what} added to {site} this week.</p>
      </td></tr>"#
    );
    let cards = c.apartments.iter().enumerate();
    let cards: Result<Vec<_>, _> = cards.map(|(i, a)| apartment_card(a, i, origin)).collect();
    body_html.push_str(&section("New apartments this week", &cards?));
    let cards = c.teachers.iter().enumerate();
    let cards: Result<Vec<_>, _> = cards.map(|(i, t)| teacher_card(t, i, origin)).collect();
    body_html.push_str(&section("New teachers this week", &cards?));
    body_html.push_str(&sell_panel(origin, site_name)?);

    let note =
        format!("You're receiving this weekly email because you have an {site_name} account.");
    let html = render_brand_email(&BrandEmail {
        preheader: &preheader,
        body_html: &body_html,
        origin,
        audience_note: Some(&note),
        unsubscribe_url: Some(unsubscribe_url),
        ..BrandEmail::default()
    });
    let text = text_version(c, origin, unsubscribe_url, site_name, hi)?;
    Ok(Rendered {
        subject,
        html,
        text,
    })
}

#[cfg(test)]
#[path = "digest_tests.rs"]
pub(crate) mod tests;
