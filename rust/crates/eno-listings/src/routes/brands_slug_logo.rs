//! `src/app/api/brands/[slug]/logo/route.ts`; unit `area:brands#1`, note `area-brands-1.md`.
//!
//! A brand mark as a tinted PNG, for the native apps. Everything up to the SVG is here; drawing it is [`LogoRenderer`], the work of the
//! photo process (crate `eno-photos`).

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock};

use axum::{
    Extension, Router,
    extract::{Path, RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::brand_icons::brand_icon_path;
use eno_core::cx::Cx;
use eno_db::{Db, sqlx};
use eno_guard::{bare_500, only_get};
use eno_photos::{PhotoError, Photos};
use futures_util::future::BoxFuture;
use js_compat::{number, text::trim};
use regress::Regex;
use tokio::sync::Semaphore;

use super::brands::params;

const CACHE: &str = "public, max-age=86400, s-maxage=604800, stale-while-revalidate=604800";

/// Logos checked at once. The patterns backtrack, so they run off the request threads, a few at a time.
static CHECKS: Semaphore = Semaphore::const_new(2);

/// `sharp(Buffer.from(svg), { density: 384 }).resize(side, side, { fit: 'contain', background: transparent }).png()`, an error where
/// that throws. ⚠️ The SVG is admin text: the implementation loads no file and nothing from the network, and limits pixels and time.
pub trait LogoRenderer: Send + Sync {
    /// `side` is 1 to 256.
    fn png(&self, svg: String, side: u32) -> BoxFuture<'_, Result<Vec<u8>, PhotoError>>;
}

impl LogoRenderer for Photos {
    fn png(&self, svg: String, side: u32) -> BoxFuture<'_, Result<Vec<u8>, PhotoError>> {
        Box::pin(async move { self.logo(&svg, side).await })
    }
}

pub fn routes(renderer: Arc<dyn LogoRenderer>) -> Router<Cx> {
    Router::new()
        .route("/api/brands/{slug}/logo", only_get(get))
        .layer(Extension(renderer))
}

/// The patterns are written in lower case and run on a copy with ASCII lowered: that is `/i` without `u`, which folds nothing else
/// onto ASCII (`regress` would fold ſ and K). Byte places in the copy are places in the text.
static REFUSED: LazyLock<Option<Vec<Regex>>> = LazyLock::new(|| {
    [
        r"<\s*(!doctype|!entity|script|foreignobject|image|use)\b",
        r"\son\w+\s*=",
        r"(?:xlink:href|href|src)\s*=",
        r"<\s*style\b",
        r"<\?xml-stylesheet",
        r"@import",
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).ok())
    .collect()
});
static URL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"url\(([^)]*)\)").ok());
static SVG_START: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"<svg[\s>]").ok());
static FILL: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r#"fill="[^"]*""#).ok());
static SVG_TAG: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"<svg\b").ok());

/// What a logo is made of. The last three are an editor's own notes and draw nothing.
const ELEMENTS: [&str; 22] = [
    "svg",
    "g",
    "defs",
    "symbol",
    "title",
    "desc",
    "metadata",
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polygon",
    "polyline",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "sfw",
    "slices",
    "sliceSourceBounds",
];
static ELEMENT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"<\s*\/?\s*([^\s>/]+)").ok());
static NOTE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(?:rdf|cc|dc|inkscape|sodipodi):[A-Za-z]+$").ok());
/// On the copy in lower case, like [`REFUSED`]: a prefix that is declared to be the drawing's own language.
static DRAWING_PREFIX: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"xmlns:(?!svg\b)[\w.-]+\s*=\s*["']http:\/\/www\.w3\.org\/2000\/svg"#).ok()
});

/// Only drawing elements, and the notes of an editor, whose prefix the renderer passes over.
fn draws_only(path: &str, low: &str) -> bool {
    let (Some(element), Some(note), Some(prefix)) =
        (ELEMENT.as_ref(), NOTE.as_ref(), DRAWING_PREFIX.as_ref())
    else {
        return false;
    };
    prefix.find(low).is_none()
        && element.find_iter(path).all(|found| {
            let name = found.group(1).and_then(|range| path.get(range));
            name.is_some_and(|name| ELEMENTS.contains(&name) || note.find(name).is_some())
        })
}

/// The blocklist: nothing that could make the renderer read something else. A pattern that did not compile refuses all.
fn allowed(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    let (Some(refused), Some(url)) = (REFUSED.as_ref(), URL.as_ref()) else {
        return false;
    };
    if refused.iter().any(|pattern| pattern.find(&low).is_some()) || low.contains("&#") {
        return false;
    }
    if !draws_only(path, &low) {
        return false;
    }
    url.find_iter(&low).all(|found| {
        let Some(inside) = found.group(1).and_then(|range| path.get(range)) else {
            return false;
        };
        let inside = trim(inside);
        let inside = inside.strip_prefix(['\'', '"']).unwrap_or(inside);
        let inside = inside.strip_suffix(['\'', '"']).unwrap_or(inside);
        inside.starts_with('#')
    })
}

/// The SVG to draw for what a brand is drawn with, or `None` for the 404.
fn logo_svg(path: &str, color: &str) -> Option<String> {
    if !allowed(path) {
        return None;
    }
    let raw = trim(path);
    if !raw.contains("<svg") {
        // Simple-icons path data. A quote or a bracket would leave the attribute.
        let data = |c: char| "MmLlHhVvCcSsQqTtAaZz \t\n\r,.-+eE".contains(c) || c.is_ascii_digit();
        return (!raw.is_empty() && raw.chars().all(data)).then(|| {
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="{color}" d="{raw}"/></svg>"#
            )
        });
    }
    // No `<svg ` or `<svg>` (only `<svg/`): TypeScript slices the last character off, which never draws.
    let at = SVG_START.as_ref()?.find(&raw.to_ascii_lowercase())?.start();
    let svg = raw.get(at..)?;
    let tint = format!(r#"fill="{color}""#);
    let mut tinted = String::with_capacity(svg.len());
    let mut done = 0;
    for found in FILL.as_ref()?.find_iter(&svg.to_ascii_lowercase()) {
        tinted.push_str(svg.get(done..found.start())?);
        tinted.push_str(&tint);
        done = found.end();
    }
    tinted.push_str(svg.get(done..)?);
    if !tinted.contains("fill=") {
        let tag = SVG_TAG.as_ref()?.find(&tinted.to_ascii_lowercase());
        if let Some(tag) = tag {
            tinted.replace_range(tag.range, &format!("<svg {tint}"));
        }
    }
    Some(tinted)
}

/// `w` and `c`, and the stored columns: what is drawn at which side, or `None` for the 404.
fn drawing(
    icon_slug: Option<&str>,
    logo_path: Option<&str>,
    query: Option<&str>,
) -> Option<(String, u32)> {
    let query = params(query);
    let present = |name| query.get(name).filter(|value| !value.is_empty());
    let asked = number::parse_int(present("w").unwrap_or("96"), Some(10));
    let asked = if asked == 0.0 || asked.is_nan() {
        96.0
    } else {
        asked.min(256.0)
    };
    let hex: String = present("c")
        .unwrap_or("111827")
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(6)
        .collect();

    // An odd `iconSlug` refuses only when it is the source.
    let own = logo_path.map(trim).is_some_and(|path| !path.is_empty());
    let odd = |slug: &str| {
        !slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    };
    if !own && icon_slug.is_some_and(odd) {
        return None;
    }
    let path = brand_icon_path(logo_path, icon_slug)?;
    let svg = logo_svg(&path, &format!("#{hex}"))?;
    // sharp refuses a side that is not positive.
    (asked >= 1.0).then_some((svg, asked as u32))
}

fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

/// Any status: a hidden brand's logo is served.
async fn answer(
    db: &Db,
    renderer: &dyn LogoRenderer,
    slug: &str,
    query: Option<String>,
) -> Response {
    let row = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        r#"SELECT "iconSlug", "logoPath" FROM "Brand" WHERE slug = $1"#,
    )
    .bind(slug)
    .fetch_optional(db)
    .await;
    let (icon_slug, logo_path) = match row {
        Ok(Some(row)) => row,
        Ok(None) => return not_found(),
        // TypeScript does not catch this one: Next's bare 500, not the JSON envelope.
        Err(error) => {
            tracing::error!(%error, "brand logo: the brand could not be read");
            return bare_500();
        }
    };
    let Ok(place) = CHECKS.acquire().await else {
        return bare_500();
    };
    // The place goes with the work, so a visitor who hangs up does not free it early.
    let checked = tokio::task::spawn_blocking(move || {
        let _place = place;
        drawing(icon_slug.as_deref(), logo_path.as_deref(), query.as_deref())
    });
    let (svg, side) = match checked.await {
        Ok(Some(drawing)) => drawing,
        Ok(None) => return not_found(),
        Err(error) => {
            tracing::error!(%error, "brand logo: the check did not finish");
            return bare_500();
        }
    };
    match eno_photos::for_one_request(renderer.png(svg, side)).await {
        Ok(png) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, CACHE),
            ],
            png,
        )
            .into_response(),
        Err(PhotoError::Refused(_)) => not_found(),
        // The log has the cause. No 404: an app may keep that one.
        Err(PhotoError::Unavailable(_)) => bare_500(),
    }
}

async fn get(
    State(cx): State<Cx>,
    Extension(renderer): Extension<Arc<dyn LogoRenderer>>,
    Path(slug): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    answer(&cx.db, renderer.as_ref(), &slug, query).await
}

#[cfg(test)]
#[path = "brands_slug_logo_tests.rs"]
mod tests;
