//! `src/lib/llms-txt.ts`; unit `shared:lib#29`, note `shared-lib-29.md`.
//!
//! `/llms.txt`, `/llms-full.txt` and the two section files. The long texts are exported from the TypeScript to
//! `rust/contract/llms-txt.json`; the sentences that carry counts are written here and held to recorded answers. The body of
//! eno.forum is not here (decision 1).

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::guides_registry::{guide_blurb, guide_label, guide_path, live_guides};
use eno_base::i18n_langs::LANGUAGES;
use eno_base::rent_tools_registry::{RentToolSlug, rent_tool, rent_tool_path};
use eno_base::retired_categories::is_retired_nav_category;
use eno_base::site_identity::{DISAMBIGUATING_DESCRIPTION, POSTING_IS_FREE, site_origin};
use eno_base::taxonomy::CATEGORY_BY_SLUG;
use eno_base::teach_guides_registry::{TEACH_BASE, released_guides, teach_clusters, teach_path};
use eno_base::tools_content::{live_tools, tool_path};
use eno_listings::site_facts::{City, SiteFacts, SiteFactsCache};
use indexmap::IndexMap;
use js_compat::date::to_iso_string;
use js_compat::intl::{Locale, format_number};
use serde::Deserialize;

pub use eno_base::site_identity::SiteCfg;

const SITE_NAME: &str = "eno.vn";

/// The section files: guide text only, which changes with a deploy.
pub const LLMS_HEADERS: [(&str, &str); 2] = [
    ("content-type", "text/plain; charset=utf-8"),
    (
        "cache-control",
        "public, max-age=0, s-maxage=86400, stale-while-revalidate=604800",
    ),
];

/// `/llms.txt` and `/llms-full.txt` carry live counts.
pub const LLMS_LIVE_HEADERS: [(&str, &str); 2] = [
    ("content-type", "text/plain; charset=utf-8"),
    ("cache-control", "no-cache"),
];

#[derive(Default, Deserialize)]
struct Category {
    label: String,
    blurb: String,
}

/// `rust/contract/llms-txt.json`. `{origin}` stands for the site's address.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Texts {
    developer_section: String,
    cli_prefix: String,
    key_pages: String,
    data_feeds: String,
    operator_line: String,
    category_copy: IndexMap<String, Category>,
    summary_order: Vec<String>,
    summary_noun: IndexMap<String, String>,
    language_names: Vec<String>,
    every_language_day: String,
    guides_section: String,
}

fn read() -> serde_json::Result<Texts> {
    serde_json::from_str(include_str!("../../../contract/llms-txt.json"))
}

/// The file is compiled in and a test reads it, so the empty texts are never served.
static TEXTS: LazyLock<Texts> = LazyLock::new(|| {
    read().unwrap_or_else(|error| {
        tracing::error!(%error, "llms-txt.json");
        Texts::default()
    })
});

/// A line of the guide library or of the tools.
#[derive(Deserialize)]
struct Link {
    label: String,
    path: String,
    blurb: String,
}

/// One cluster of the teacher guides that has a released guide.
#[derive(Deserialize)]
struct Group {
    title: String,
    rows: Vec<Link>,
}

/// What the registries hold today.
#[derive(Deserialize)]
struct Shelves {
    library: Vec<Link>,
    /// `None` while no teacher guide is released.
    teach: Option<Vec<Group>>,
    tools: Vec<Link>,
}

fn link(label: &str, path: String, blurb: &str) -> Link {
    Link {
        label: label.to_owned(),
        path,
        blurb: blurb.to_owned(),
    }
}

fn library(now_ms: i64) -> Vec<Link> {
    let row = |e: &&eno_base::guides_registry::GuideEntry| {
        link(
            guide_label(e.slug),
            guide_path(e.slug, e.lang),
            guide_blurb(e.slug),
        )
    };
    live_guides(now_ms).iter().map(row).collect()
}

fn teach(now_ms: i64) -> Option<Vec<Group>> {
    let live = released_guides(now_ms);
    if live.is_empty() {
        return None;
    }
    let group = |c: &eno_base::teach_guides_registry::ClusterInfo| {
        let rows: Vec<Link> = live
            .iter()
            .filter(|e| e.cluster == c.id)
            .map(|e| link(e.label, teach_path(e.slug), e.blurb))
            .collect();
        (!rows.is_empty()).then(|| Group {
            title: c.title.to_owned(),
            rows,
        })
    };
    Some(teach_clusters().iter().filter_map(group).collect())
}

fn tools() -> Vec<Link> {
    let english = |spec: &serde_json::Value, field: &str| {
        let text = spec.get(field).and_then(|f| f.get("en"));
        text.and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    live_tools()
        .into_iter()
        .map(|(entry, spec)| Link {
            label: english(spec, "title"),
            path: tool_path(entry.slug, "en"),
            blurb: english(spec, "description"),
        })
        .collect()
}

/// "a", "a or b", "a, b or c".
fn join_with(items: &[&str], word: &str) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} {word} {last}", rest.join(", ")),
        _ => items.concat(),
    }
}

/// `toLocaleString('en-US')` of a count.
#[expect(clippy::cast_precision_loss, reason = "a count of listings")]
fn fmt(n: u64) -> String {
    format_number(n as f64, Locale::En, 0, 3)
}

/// Floored, so a share just under 100% never prints as "100%".
#[expect(clippy::cast_precision_loss, reason = "counts of listings")]
fn pct(part: u64, whole: u64) -> String {
    let floored = (part as f64 / whole as f64 * 1000.0).floor() / 10.0;
    format!("{}%", js_compat::number::to_string(floored))
}

/// `countsStamp`: Vietnam time first, with UTC for everyone else.
#[must_use]
pub fn counts_stamp(ms: i64) -> String {
    // Outside what a JavaScript `Date` holds the TypeScript throws; here the parts are empty.
    #[expect(
        clippy::cast_precision_loss,
        reason = "exact for every instant a Date holds"
    )]
    let iso = |ms: i64| to_iso_string(ms as f64).unwrap_or_default();
    let utc = iso(ms);
    let ict = iso(ms.saturating_add(7 * 3_600_000));
    let part =
        |text: &str, from: usize, to: usize| text.get(from..to).unwrap_or_default().to_owned();
    format!(
        "{} {} ICT ({} UTC)",
        part(&ict, 0, 10),
        part(&ict, 11, 16),
        part(&utc, 11, 16)
    )
}

/// One document: the texts and the registries, for one address and one moment.
struct Page<'a> {
    origin: &'a str,
    texts: &'a Texts,
    shelves: &'a Shelves,
    now_ms: i64,
}

fn count(f: &SiteFacts, slug: &str) -> u64 {
    f.by_category.get(slug).copied().unwrap_or(0)
}

/// Why the home page prints a smaller number than this document, with that number; nothing when the two agree.
fn home_feed_sentence(f: &SiteFacts) -> String {
    if f.home_feed >= f.live {
        return String::new();
    }
    format!(
        "The home page's default feed shows only listings dealt on {SITE_NAME}: it leaves out linked listings and the shops whose items are bought on the shop's own site, so the count it shows is {}, not {}. ",
        fmt(f.home_feed),
        fmt(f.live)
    )
}

impl Page<'_> {
    fn open(&self, text: &str) -> String {
        text.replace("{origin}", self.origin)
    }

    fn links(&self, links: &[Link]) -> Vec<String> {
        let line = |l: &Link| format!("- [{}]({}{}): {}", l.label, self.origin, l.path, l.blurb);
        links.iter().map(line).collect()
    }

    fn summary(&self, f: Option<&SiteFacts>) -> String {
        let t = self.texts;
        let mut cats: Vec<&str> = Vec::new();
        if let Some(f) = f {
            let stocked = t.summary_order.iter().filter(|s| count(f, s) > 0);
            cats.extend(stocked.filter_map(|s| t.summary_noun.get(s).map(String::as_str)));
        }
        let more = f.is_some_and(|f| f.by_category.keys().any(|s| !t.summary_order.contains(s)));
        let scope = if cats.is_empty() {
            String::new()
        } else {
            if more {
                cats.push("more");
            }
            format!(": {}", join_with(&cats, "and"))
        };
        let mut sentences = vec![format!(
            "{SITE_NAME} is a classifieds marketplace for expats, internationals and locals in Vietnam{scope}."
        )];
        if POSTING_IS_FREE {
            sentences.push("Browsing and posting are currently free.".to_owned());
        }
        sentences.push("Listings posted here are answered in in-app chat, and a seller who posts from an account shows a public trust score (an official partner shows a partner badge instead); a listing linked from a source site has a page here that says where it is listed and links to the original posting.".to_owned());
        sentences.push(format!(
            "The interface is available in {all} languages. Listings posted since {day} are machine-translated into all {all} as well.",
            all = LANGUAGES.len(),
            day = t.every_language_day,
        ));
        sentences.join(" ")
    }

    fn when_to_use(&self, f: Option<&SiteFacts>) -> String {
        let o = self.origin;
        let has = |slug: &str| f.is_some_and(|f| count(f, slug) > 0);
        let mut lines: Vec<String> = Vec::new();
        if let Some(f) = f.filter(|_| has("rentals")) {
            let cities: Vec<&str> = City::ALL
                .iter()
                .filter(|&&c| f.in_city(c, Some("rentals")) > 0)
                .map(|c| c.name())
                .collect();
            let rent_index = if f.in_city(City::Hcmc, Some("rentals")) > 0 {
                format!(
                    " For what rent costs in Ho Chi Minh City by district and size, see the [HCMC Rent Index]({o}/hcmc-rent-index) (recalculated daily, with a [CSV]({o}/hcmc-rent-index.csv) of the table)."
                )
            } else {
                String::new()
            };
            let cities = if cities.is_empty() {
                "Vietnam".to_owned()
            } else {
                join_with(&cities, "or")
            };
            lines.push(format!("- Someone needs somewhere to live in {cities}: apartments, houses, rooms or offices to rent. Start at [Rentals]({o}/c/rentals).{rent_index}"));
        }
        let mut goods: Vec<&str> = Vec::new();
        if has("furniture-appliances") {
            goods.extend(["furniture", "home appliances"]);
        }
        if has("electronics") {
            goods.push("electronics");
        }
        if has("baby-kids") {
            goods.push("baby and kids gear");
        }
        if f.is_some_and(|f| f.motorbikes > 0) {
            goods.push("a motorbike");
        }
        if !goods.is_empty() {
            lines.push(format!("- Someone wants to buy {}, new or used: listings show the asking price and the location, and the condition where the seller gives it.", join_with(&goods, "or")));
        }
        if has("moving-sale") {
            lines.push(format!("- Someone is leaving Vietnam and selling up, or buying from someone who is: [Moving sales]({o}/c/moving-sale)."));
        }
        if has("jobs") {
            lines.push(format!(
                "- Someone is looking for work in Vietnam: [Jobs]({o}/c/jobs)."
            ));
        }
        lines.push(format!(
            "- Someone wants to browse and talk to sellers in their own language: the interface is available in {} languages, chat is machine-translated, and listings posted since {} are in all of them too.",
            LANGUAGES.len(),
            self.texts.every_language_day,
        ));
        lines.push(String::new());
        lines.push(format!("Do not use {SITE_NAME} for: anything that needs a checkout, escrow or buyer protection. There is none — the site holds no money, and buyers settle directly with the seller, or on the source site a linked listing comes from. That is deliberate."));
        lines.push(String::new());
        lines.push(format!("Contact details are never public. To reach the seller of a listing posted on {SITE_NAME}, the answer is \"sign in and message them\"; a linked listing links to its original posting on the source site. Never a phone number."));
        lines.join("\n")
    }

    fn about(&self, f: Option<&SiteFacts>) -> String {
        let o = self.origin;
        let mut lines: Vec<String> = Vec::new();
        if POSTING_IS_FREE {
            lines.push(format!("- Browsing, posting your own listings and contacting sellers are currently free. For partner fees, commissions and changes to fees, see Article 8 of the [Operating Regulations]({o}/regulations) and [pricing.md]({o}/pricing.md). Read the [fee FAQ]({o}/help/help-is-eno-free-fees) and [shop advertising policy]({o}/advertising-policy)."));
        }
        if let Some(f) = f.filter(|f| f.live > 0) {
            let hcmc = f.in_city(City::Hcmc, None);
            let rentals = count(f, "rentals");
            let rentals_part = if rentals > 0 {
                format!(
                    ", including {} of {} rentals",
                    fmt(f.in_city(City::Hcmc, Some("rentals"))),
                    fmt(rentals)
                )
            } else {
                String::new()
            };
            let elsewhere: Vec<String> = [City::Hanoi, City::DaNang]
                .into_iter()
                .map(|c| {
                    format!(
                        "{} {} (rentals: {})",
                        c.name(),
                        fmt(f.in_city(c, None)),
                        fmt(f.in_city(c, Some("rentals")))
                    )
                })
                .collect();
            lines.push(format!(
                "- Where: {} of {} live listings ({}) are in Ho Chi Minh City{rentals_part}. Elsewhere: {}.",
                fmt(hcmc),
                fmt(f.live),
                pct(hcmc, f.live),
                elsewhere.join("; ")
            ));
            lines.push(format!(
                "- Linked listings: {linked} of {} live listings are linked from source sites (other listing sites, job boards and shops' online catalogues). Each has a page here that says where it is listed and links to the original posting. {home}Listings posted directly on {SITE_NAME} carry the seller's public trust score (an official partner shows a partner badge instead) and are answered in in-app chat.",
                fmt(f.live),
                linked = fmt(f.linked),
                home = home_feed_sentence(f),
            ));
        }
        let languages: Vec<&str> = self
            .texts
            .language_names
            .iter()
            .map(String::as_str)
            .collect();
        lines.push(format!(
            "- Languages: the interface is available in {}.",
            join_with(&languages, "and")
        ));
        lines.push(self.open(&self.texts.operator_line));
        lines.push("- Listings show their location and, where the seller gives one, an asking price (most job listings have none); listings posted directly here also show the seller’s trust tier, or a partner badge for an official partner.".to_owned());
        lines.push("- Buyers browse and search without an account; messaging, offers, saving and posting require sign-in.".to_owned());
        lines.push(format!("- Guides and data pages are also served as Markdown, tables included: add `.md` to the page's address, as in [the rent index]({o}/hcmc-rent-index.md)."));
        lines.join("\n")
    }

    fn categories(&self, f: Option<&SiteFacts>) -> String {
        let o = self.origin;
        let Some(f) = f.filter(|f| !f.by_category.is_empty()) else {
            return format!("- Browse every category from the [home page]({o}/).");
        };
        let mut shown: Vec<(&str, u64)> = f
            .by_category
            .iter()
            .filter(|(slug, _)| !is_retired_nav_category(Some(slug)))
            .map(|(slug, n)| (slug.as_str(), *n))
            .collect();
        // Stable: equal counts stay in the order the database gave, which is by the category's id.
        shown.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        let row = |(slug, n): (&str, u64)| {
            let copy = self.texts.category_copy.get(slug);
            let label = match copy {
                Some(copy) => copy.label.as_str(),
                None => CATEGORY_BY_SLUG.get(slug).map_or(slug, |c| c.name.as_str()),
            };
            let blurb = copy.map(|c| format!(": {}", c.blurb)).unwrap_or_default();
            let noun = if n == 1 { "listing" } else { "listings" };
            format!("- [{label}]({o}/c/{slug}){blurb} — {} live {noun}.", fmt(n))
        };
        let mut lines = vec![
            format!(
                "Only categories with live listings are listed; counts are as of {}. {SITE_NAME} builds this file on every request from counts at most 10 minutes old; a copy dated earlier than that came from a cache, so fetch it again.",
                counts_stamp(f.read_at_ms.unwrap_or(self.now_ms))
            ),
            String::new(),
        ];
        lines.extend(shown.into_iter().map(row));
        lines.join("\n")
    }

    fn tools_section(&self, full: bool) -> String {
        let rent = |s: RentToolSlug| {
            let tool = rent_tool(s);
            link(tool.label.en, rent_tool_path(s, "en"), tool.blurb.en)
        };
        let mut lines = self.links(&RentToolSlug::ALL.map(rent));
        if full {
            lines.extend(self.links(&self.shelves.tools));
        }
        lines.push(format!(
            "- [All tools]({}/tools): every calculator and checklist on one page.",
            self.origin
        ));
        lines.join("\n")
    }

    fn library_section(&self) -> String {
        if self.shelves.library.is_empty() {
            return String::new();
        }
        let lines = self.links(&self.shelves.library);
        format!("\n\n## Guide library\n\n{}", lines.join("\n"))
    }

    fn teach_section(&self) -> String {
        let Some(groups) = &self.shelves.teach else {
            return String::new();
        };
        let group = |g: &Group| format!("### {}\n\n{}", g.title, self.links(&g.rows).join("\n"));
        let groups: Vec<String> = groups.iter().map(group).collect();
        format!(
            "\n\n## Teaching in Vietnam\n\nGuides for teachers moving to Vietnam, Ho Chi Minh City first; start at the [Teach in Vietnam hub]({}{TEACH_BASE}). Each lists its sources and the date its facts were checked.\n\n{}",
            self.origin,
            groups.join("\n\n")
        )
    }

    fn guides_pointer(&self) -> String {
        let o = self.origin;
        let library = if self.shelves.library.is_empty() {
            ""
        } else {
            ", and the guide library"
        };
        format!(
            "## Guides\n\nLong-form guides have their own index files:\n\n- [Guides index]({o}/guides/llms.txt) — renting, furnishing and buying secondhand, and phones and SIM cards{library}.\n- [Teaching in Vietnam index]({o}{TEACH_BASE}/llms.txt) — guides for teachers moving to Vietnam.\n- [Full llms.txt]({o}/llms-full.txt) — the whole site index with every guide listed inline."
        )
    }

    fn guides_body(&self) -> String {
        format!(
            "# {SITE_NAME} guides\n\n> The long-form guides published on {SITE_NAME}. The site index is [llms.txt]({}/llms.txt).\n\n{}{}\n",
            self.origin,
            self.open(&self.texts.guides_section),
            self.library_section()
        )
    }

    fn teach_body(&self) -> String {
        let o = self.origin;
        let mut section = self.teach_section();
        if section.is_empty() {
            section = format!(
                "\n\nNo teacher guide is published yet; the [Teach in Vietnam hub]({o}{TEACH_BASE}) lists them as they are released."
            );
        }
        format!(
            "# Teaching in Vietnam — {SITE_NAME}\n\n> The teacher guide library on {SITE_NAME}. The site index is [llms.txt]({o}/llms.txt).{section}\n"
        )
    }

    fn developers(&self) -> String {
        let t = self.texts;
        // The command line needs the address only where it is not the one built into the client.
        if self.origin == "https://eno.vn" {
            self.open(&t.developer_section.replacen(&t.cli_prefix, "", 1))
        } else {
            self.open(&t.developer_section)
        }
    }

    fn body(&self, f: Option<&SiteFacts>, full: bool) -> String {
        let guides = if full {
            format!(
                "{}{}{}",
                self.open(&self.texts.guides_section),
                self.library_section(),
                self.teach_section()
            )
        } else {
            self.guides_pointer()
        };
        format!(
            "# {SITE_NAME}\n\n> {summary}\n\n{DISAMBIGUATING_DESCRIPTION}\n\n## When to use this site\n\n{when}\n\n## About\n\n{about}\n\n## Key pages\n\n{key_pages}\n\n## Categories\n\n{categories}\n\n## Tools\n\n{tools}\n\n{guides}\n\n{developers}\n\n## Data feeds\n\n{feeds}",
            summary = self.summary(f),
            when = self.when_to_use(f),
            about = self.about(f),
            key_pages = self.open(&self.texts.key_pages),
            categories = self.categories(f),
            tools = self.tools_section(full),
            developers = self.developers(),
            feeds = self.open(&self.texts.data_feeds),
        )
    }
}

/// `marketplaceBody`. `full` lists every guide and tool inline.
#[must_use]
pub fn marketplace_body(c: &SiteCfg, f: Option<&SiteFacts>, full: bool, now_ms: i64) -> String {
    // The short file needs the library only to say whether there is one; the other two lists only the full file prints.
    let shelves = Shelves {
        library: library(now_ms),
        teach: full.then(|| teach(now_ms)).flatten(),
        tools: if full { tools() } else { Vec::new() },
    };
    let page = Page {
        origin: site_origin(c),
        texts: &TEXTS,
        shelves: &shelves,
        now_ms,
    };
    page.body(f, full)
}

fn now_ms() -> i64 {
    let nanos = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    i64::try_from(nanos.div_euclid(1_000_000)).unwrap_or(0)
}

/// The body of `/llms.txt`, also re-served by `/md/home`, `/md/index` and the docs tools. `facts` is the process's one cache.
pub async fn llms_index_body(c: &SiteCfg, facts: &SiteFactsCache) -> String {
    let f = facts.load().await;
    marketplace_body(c, f.as_deref(), false, now_ms())
}

/// The body of `/llms-full.txt`.
pub async fn llms_full_body(c: &SiteCfg, facts: &SiteFactsCache) -> String {
    let f = facts.load().await;
    marketplace_body(c, f.as_deref(), true, now_ms())
}

/// `marketplaceGuidesBody`: `/guides/llms.txt`.
#[must_use]
pub fn marketplace_guides_body(c: &SiteCfg, now_ms: i64) -> String {
    let shelves = Shelves {
        library: library(now_ms),
        teach: None,
        tools: Vec::new(),
    };
    let page = Page {
        origin: site_origin(c),
        texts: &TEXTS,
        shelves: &shelves,
        now_ms,
    };
    page.guides_body()
}

/// `teachGuidesBody`: `/teach-in-vietnam/llms.txt`.
#[must_use]
pub fn teach_guides_body(c: &SiteCfg, now_ms: i64) -> String {
    let shelves = Shelves {
        library: Vec::new(),
        teach: teach(now_ms),
        tools: Vec::new(),
    };
    let page = Page {
        origin: site_origin(c),
        texts: &TEXTS,
        shelves: &shelves,
        now_ms,
    };
    page.teach_body()
}

#[cfg(test)]
#[path = "llms_txt_tests.rs"]
mod tests;
