//! `src/lib/schools/page-seo.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! What search engines are told about a school page. A page's content is JSON `{reviews, jobs}`.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;
use serde_json::{Map, Value};
use url::Url;

fn count(c: &Value, name: &str) -> f64 {
    c.get(name).and_then(Value::as_f64).unwrap_or_default()
}

/// The one index rule, for the page's robots and for `pages.xml`.
#[must_use]
pub fn school_page_indexable(c: &Value) -> bool {
    count(c, "reviews") > 0.0 || count(c, "jobs") > 0.0
}

/// A page whose only content is open jobs.
#[must_use]
pub fn school_page_jobs_only(c: &Value) -> bool {
    count(c, "reviews") == 0.0 && count(c, "jobs") > 0.0
}

/// The `<title>` before ` | <site>`.
#[must_use]
pub fn school_page_title(name: &str, c: &Value, lang: &str) -> String {
    let rest = match (school_page_jobs_only(c), lang == "vi") {
        (true, true) => "việc làm giáo viên đang tuyển",
        (true, false) => "open teaching jobs",
        (false, true) => "đánh giá, lương và việc làm",
        (false, false) => "teacher reviews, pay and jobs",
    };
    format!("{name}: {rest}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Website {
    /// The address as it is stored.
    pub href: String,
    pub host: String,
}

/// The school's own website as the page shows it: an http(s) address, or `None`.
#[must_use]
pub fn shown_website(url: Option<&str>) -> Option<Website> {
    let href = url.filter(|url| !url.is_empty())?;
    let parsed = Url::parse(href).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return None;
    }
    let host = parsed.host_str()?;
    Some(Website {
        href: href.to_owned(),
        host: host.strip_prefix("www.").unwrap_or(host).to_owned(),
    })
}

/// The school as structured data, built only from what the page shows. `website` is the shown `href`.
#[must_use]
pub fn school_org_ld(page_url: &str, name: &str, kind: &str, website: Option<&str>) -> Value {
    let organisation = if kind == "agency" {
        "Organization"
    } else {
        "EducationalOrganization"
    };
    let mut ld = Map::new();
    let mut put = |key: &str, value: String| {
        ld.insert(key.to_owned(), Value::from(value));
    };
    put("@context", "https://schema.org".to_owned());
    put("@type", organisation.to_owned());
    put("@id", format!("{page_url}#school"));
    put("name", name.to_owned());
    put("mainEntityOfPage", page_url.to_owned());
    if let Some(website) = website {
        put("url", website.to_owned());
    }
    Value::Object(ld)
}
