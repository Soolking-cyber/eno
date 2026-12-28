//! `src/lib/site-identity.ts`: who the site is, in the shape machines read. Constants, the ids of the two nodes, the Organization nodes
//! and the site's address.
//!
//! Pages stay in Next (decision 9), and with them what only a page's head or `/about` uses: `toE164VN`, `aboutPageJsonLd`, `ogLocaleFor`,
//! `pageOpenGraph`, `pageTwitter`, `pageShare`, `withShare`, `withinResult`, `brandTwice` and `fitMeta`. The site is the marketplace
//! (decision 1), so its name stands in the texts; a test holds them to `rust/contract/site-identity.json`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::trim;
use serde::Serialize;
use serde_json::Value;

use crate::{
    i18n_langs::{LANGS, Language},
    socials::Social,
};

/// The day a fee is announced this turns `false` in TypeScript, and the texts that say "free" with it: there first, here by the export.
pub const POSTING_IS_FREE: bool = true;
pub const MARKETPLACE_DESCRIPTION: &str = "eno.vn is a free classifieds marketplace in Vietnam for expats and locals: homes and rooms for rent, cars and motorbikes, jobs and used goods.";
/// The most specific type of schema.org that is true: the site sells nothing itself.
pub const ORGANIZATION_TYPE: &str = "OnlineBusiness";
/// Profiles eno owns that are not in the footer's row, so not in `SOCIALS`.
pub const ENTITY_PROFILES: [&str; 6] = [
    "https://www.crunchbase.com/organization/eno-vn-9f19",
    "https://www.pinterest.com/enovietnam/",
    "https://apps.apple.com/vn/developer/eno-company-limited/id6819638571",
    "https://play.google.com/store/apps/developer?id=Eno+Company+Limited",
    "https://t.me/enovietnam",
    "https://www.wikidata.org/wiki/Q142299893",
];
pub const DISAMBIGUATING_DESCRIPTION: &str = "eno.vn is an online classifieds marketplace in Vietnam, operated by ENO Company Limited. It is not related to ENO fruit salt, the antacid brand.";
pub const KNOWS_ABOUT: [&str; 6] = [
    "Online classifieds in Vietnam",
    "Second-hand goods in Vietnam",
    "Apartment and room rentals in Vietnam",
    "Car and motorbike rentals in Vietnam",
    "English teaching jobs in Vietnam",
    "Buying phones and electronics in Vietnam",
];

/// The picture of a link preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ShareCard {
    pub url: &'static str,
    pub width: u32,
    pub height: u32,
}

pub const SHARE_CARD: ShareCard = ShareCard {
    url: "/og/share-card.jpg",
    width: 1200,
    height: 630,
};
pub const SHARE_CARD_ALT: &str = "eno.vn — buy, sell, rent and connect in Vietnam";
pub const SHARE_CARD_ALT_VI: &str = "eno.vn — mua bán, cho thuê và kết nối tại Việt Nam";

const SITE_NAME: &str = "eno.vn";

/// Where this deployment answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteCfg {
    origin: String,
}

impl SiteCfg {
    /// `app_url` is `NEXT_PUBLIC_APP_URL`, taken as it is; without one, or with an empty one, the site's own address.
    #[must_use]
    pub fn new(app_url: Option<&str>) -> Self {
        let origin = match app_url {
            Some(url) if !url.is_empty() => url.to_owned(),
            _ => format!("https://{SITE_NAME}"),
        };
        Self { origin }
    }
}

/// `siteOrigin()`.
#[must_use]
pub fn site_origin(cfg: &SiteCfg) -> &str {
    &cfg.origin
}

/// Every page that refers to the organisation writes this very string.
#[must_use]
pub fn organization_id(o: &str) -> String {
    format!("{o}/#organization")
}

#[must_use]
pub fn website_id(o: &str) -> String {
    format!("{o}/#website")
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NodeRef {
    #[serde(rename = "@id")]
    pub id: String,
}

/// `{ '@type': …, name: … }`
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    #[serde(rename = "@type")]
    pub kind: &'static str,
    pub name: &'static str,
}

/// `marketplacePriceOffer`: what using the site costs a buyer or somebody who posts a listing, as data.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceOffer {
    #[serde(rename = "@type")]
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub price: &'static str,
    pub price_currency: &'static str,
    pub url: String,
    pub item_offered: Service,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Service {
    #[serde(rename = "@type")]
    pub kind: &'static str,
    pub name: &'static str,
    pub provider: NodeRef,
}

#[must_use]
pub fn marketplace_price_offer(o: &str) -> PriceOffer {
    PriceOffer {
        kind: "Offer",
        name: "Browsing, posting your own listings and contacting sellers",
        description: "Free for buyers, tenants and anyone posting their own listings (Operating Regulations, Article 8). Fees for signed service partners, and commissions, are listed at the url.",
        price: "0",
        price_currency: "VND",
        url: format!("{o}/pricing.md"),
        item_offered: Service {
            kind: "Service",
            name: "Classified listings on eno.vn",
            provider: NodeRef {
                id: organization_id(o),
            },
        },
    }
}

/// `marketplaceOrganizationFields`: what makes the Organization node an entity and not only a name.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrgFields {
    #[serde(rename = "@id")]
    pub id: String,
    pub same_as: Vec<&'static str>,
    pub area_served: Named,
    pub knows_language: [Language; 23],
    pub knows_about: [&'static str; 6],
    pub publishing_principles: String,
    pub disambiguating_description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub makes_offer: Option<PriceOffer>,
}

/// `socials` is `SOCIALS`: those that are eno itself (`me`) are named, in their order.
#[must_use]
pub fn marketplace_organization_fields(c: &SiteCfg, socials: &[Social]) -> OrgFields {
    let o = site_origin(c);
    let own = socials
        .iter()
        .filter(|social| social.me)
        .map(|social| social.href);
    OrgFields {
        id: organization_id(o),
        same_as: own.chain(ENTITY_PROFILES).collect(),
        area_served: Named {
            kind: "Country",
            name: "Vietnam",
        },
        knows_language: LANGS,
        knows_about: KNOWS_ABOUT,
        publishing_principles: format!("{o}/guides#how"),
        disambiguating_description: DISAMBIGUATING_DESCRIPTION,
        makes_offer: POSTING_IS_FREE.then(|| marketplace_price_offer(o)),
    }
}

/// `organizationBrandFields`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BrandFields {
    pub name: &'static str,
    pub url: String,
    pub logo: String,
}

#[must_use]
pub fn organization_brand_fields(o: &str) -> BrandFields {
    BrandFields {
        name: SITE_NAME,
        url: o.to_owned(),
        logo: format!("{o}/logo.svg"),
    }
}

/// What the alias repeats of the main node. Always written in this order, which is the layout's.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub founding_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_point: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AliasNode {
    #[serde(rename = "@context")]
    pub context: &'static str,
    #[serde(rename = "@type")]
    pub kind: &'static str,
    #[serde(rename = "@id")]
    pub id: String,
    #[serde(flatten)]
    pub brand: BrandFields,
    #[serde(flatten)]
    pub details: AliasDetails,
    #[serde(rename = "sameAs")]
    pub same_as: Vec<&'static str>,
}

/// `organizationAliasNode`: the same entity typed plain `Organization`, for readers that look for that word.
#[must_use]
pub fn organization_alias_node(c: &SiteCfg, socials: &[Social], d: AliasDetails) -> AliasNode {
    let fields = marketplace_organization_fields(c, socials);
    AliasNode {
        context: "https://schema.org",
        kind: "Organization",
        id: fields.id,
        brand: organization_brand_fields(site_origin(c)),
        details: d,
        same_as: fields.same_as,
    }
}

/// `registeredOperatorFields`: empty until the operator has its certificate.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperatorFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<Identifier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub founding_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Identifier {
    #[serde(rename = "@type")]
    pub kind: &'static str,
    #[serde(rename = "propertyID")]
    pub property_id: &'static str,
    pub value: String,
}

/// The four fields are those of `LegalOperator`. The certificate's date is left out, not guessed, when it is not a date.
#[must_use]
pub fn registered_operator_fields(
    registered: bool,
    name: &str,
    erc: &str,
    erc_issued: Option<&str>,
) -> OperatorFields {
    if !registered {
        return OperatorFields::default();
    }
    OperatorFields {
        legal_name: Some(name.to_owned()),
        identifier: Some(Identifier {
            kind: "PropertyValue",
            property_id: "VN business registration number (mã số doanh nghiệp)",
            value: erc.to_owned(),
        }),
        founding_date: erc_issued.and_then(iso_from_certificate_date),
    }
}

/// `14/08/2026` to `2026-08-14`; `None` for anything that is not a day of the calendar written so.
#[must_use]
pub fn iso_from_certificate_date(s: &str) -> Option<String> {
    let mut parts = trim(s).split('/');
    let mut digits = |length: usize| {
        parts
            .next()
            .filter(|part| part.len() == length && part.bytes().all(|b| b.is_ascii_digit()))
    };
    let (day, month, year) = (digits(2)?, digits(2)?, digits(4)?);
    if parts.next().is_some() {
        return None;
    }
    let real = time::Month::try_from(month.parse::<u8>().ok()?).ok()?;
    time::Date::from_calendar_date(year.parse().ok()?, real, day.parse().ok()?).ok()?;
    Some(format!("{year}-{month}-{day}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_constants_are_the_exported_ones() {
        let text = include_str!("../../../contract/site-identity.json");
        let exported: Value = serde_json::from_str(text).unwrap();
        let ours = json!({
            "siteName": SITE_NAME,
            "postingIsFree": POSTING_IS_FREE,
            "marketplaceDescription": MARKETPLACE_DESCRIPTION,
            "organizationType": ORGANIZATION_TYPE,
            "entityProfiles": ENTITY_PROFILES,
            "disambiguatingDescription": DISAMBIGUATING_DESCRIPTION,
            "knowsAbout": KNOWS_ABOUT,
            "shareCard": SHARE_CARD,
            "shareCardAlt": SHARE_CARD_ALT,
            "shareCardAltVi": SHARE_CARD_ALT_VI,
        });
        assert_eq!(ours, exported);
    }

    /// Written by `w/shared-lib-53/oracle/base.ts`, which runs the TypeScript. `out` is the text of `JSON.stringify`, so the order of the
    /// keys counts. The first line holds `SOCIALS`.
    #[test]
    fn answers_as_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib-53-identity.jsonl");
        let mut lines = recorded.lines();
        let socials: Vec<(&'static str, bool)> =
            serde_json::from_str(lines.next().unwrap()).unwrap();
        let socials: Vec<Social> = socials
            .into_iter()
            .map(|(href, me)| Social {
                key: "",
                label: "",
                label_vi: "",
                href,
                followers: None,
                me,
            })
            .collect();
        let mut seen = 0;
        for line in lines {
            let c: Value = serde_json::from_str(line).unwrap();
            let a = &c["a"];
            let text = |v: &Value| v.as_str().map(str::to_owned);
            let cfg = || SiteCfg::new(a.as_str());
            let origin = a.as_str().unwrap_or_default();
            let got = match c["f"].as_str().unwrap() {
                "siteOrigin" => serde_json::to_string(site_origin(&cfg())),
                "organizationId" => serde_json::to_string(&organization_id(origin)),
                "websiteId" => serde_json::to_string(&website_id(origin)),
                "offer" => serde_json::to_string(&marketplace_price_offer(origin)),
                "brand" => serde_json::to_string(&organization_brand_fields(origin)),
                "fields" => {
                    serde_json::to_string(&marketplace_organization_fields(&cfg(), &socials))
                }
                "alias" => serde_json::to_string(&organization_alias_node(
                    &SiteCfg::new(a[0].as_str()),
                    &socials,
                    AliasDetails {
                        description: text(&a[1]["description"]),
                        founding_date: text(&a[1]["foundingDate"]),
                        contact_point: a[1].get("contactPoint").cloned(),
                    },
                )),
                "operator" => serde_json::to_string(&registered_operator_fields(
                    a["registered"] == true,
                    a["name"].as_str().unwrap(),
                    a["erc"].as_str().unwrap(),
                    a["ercIssued"].as_str(),
                )),
                _ => serde_json::to_string(&iso_from_certificate_date(origin)),
            };
            assert_eq!(got.unwrap(), c["out"].as_str().unwrap(), "{line}");
            seen += 1;
        }
        assert!(seen > 200, "{seen}");
    }
}
