//! `src/lib/new-apple.ts`; unit `shared:lib#33`, note `shared-lib-33.md`.
//!
//! New iPhone 18, current Macs, Samsung phones, TVs and headphones from the partner shops. A row of these lines lives under
//! `externalId` "new:<shop id>" and nowhere else. `isNewAppleExternalId` has no production caller and is not ported (decision 2).
//! Others also import `NEW_APPLE_IPHONE_MODELS`.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;
use std::sync::LazyLock;

use eno_base::feed_text::decode_entities;
use eno_base::new_home_lines::{HEADPHONE_LINES, TV_LINES, headphone_test, home_line_of, tv_test};
use eno_base::used_signal::is_used_title;
use eno_db::DbTime;
use eno_db::sqlx::Postgres;
use eno_db::sqlx::QueryBuilder;
use js_compat::text::{is_space, nfc};
use regress::Regex;

/// A TV or headphone line whose model is not on the list has no brand: the TypeScript throws here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownBrand {
    pub kind: LineKind,
    pub model: &'static str,
}

impl fmt::Display for UnknownBrand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no brand for {} {}", self.kind.as_str(), self.model)
    }
}

impl std::error::Error for UnknownBrand {}

pub const NEW_APPLE_PREFIX: &str = "new:";

pub const NEW_APPLE_FRESH_MS: i64 = 259_200_000;

pub const NEW_APPLE_STALE_MS: i64 = 604_800_000;

/// SQL NOT of a NULL is NULL: this also drops every row whose `externalId` is NULL, as Prisma's filter does.
pub const NOT_NEW_APPLE_SQL: &str = r#"NOT ("externalId" LIKE 'new:%')"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Iphone,
    Mac,
    Galaxy,
    Tv,
    Headphones,
}

impl LineKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Iphone => "iphone",
            Self::Mac => "mac",
            Self::Galaxy => "galaxy",
            Self::Tv => "tv",
            Self::Headphones => "headphones",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAppleLine {
    pub model: &'static str,
    pub kind: LineKind,
}

struct Line {
    model: &'static str,
    kind: LineKind,
    test: Option<Regex>,
}

/// An optional "Apple " lead: the title must START with the device.
const LEAD: &str = r"^(?:apple\s+)?";

/// iPhone and Mac: the model, its kind, what follows the lead. A generation token is required for a Mac.
const APPLE_LINES: [(&str, LineKind, &str); 13] = [
    (
        "iPhone 18 Pro Max",
        LineKind::Iphone,
        r"iphone\s*18\s*pro\s*max(?![\p{L}])",
    ),
    (
        "iPhone 18 Pro",
        LineKind::Iphone,
        r"iphone\s*18\s*pro(?!\s*max)(?![\p{L}])",
    ),
    ("iPhone Duo", LineKind::Iphone, r"iphone\s*duo(?![\p{L}])"),
    ("MacBook Neo", LineKind::Mac, r"macbook\s*neo(?![\p{L}])"),
    (
        "MacBook Air M5",
        LineKind::Mac,
        r"macbook\s*air(?![\p{L}]).*?(?<![\p{L}\p{N}])m5(?![\p{L}\p{N}])",
    ),
    (
        "MacBook Pro M5 Max",
        LineKind::Mac,
        r"macbook\s*pro(?![\p{L}]).*?(?<![\p{L}\p{N}])m5\s*max(?![\p{L}\p{N}])",
    ),
    (
        "MacBook Pro M5 Pro",
        LineKind::Mac,
        r"macbook\s*pro(?![\p{L}]).*?(?<![\p{L}\p{N}])m5\s*pro(?![\p{L}\p{N}])",
    ),
    (
        "MacBook Pro M6",
        LineKind::Mac,
        r"macbook\s*pro(?![\p{L}]).*?(?<![\p{L}\p{N}])m6(?![\p{L}\p{N}])(?!\s*(?:pro|max))",
    ),
    (
        "iMac M6",
        LineKind::Mac,
        r"imac(?![\p{L}]).*?(?<![\p{L}\p{N}])m6(?![\p{L}\p{N}])",
    ),
    (
        "Mac mini M5 Pro",
        LineKind::Mac,
        r"mac\s*mini(?![\p{L}]).*?(?<![\p{L}\p{N}])m5\s*pro(?![\p{L}\p{N}])",
    ),
    (
        "Mac mini M6",
        LineKind::Mac,
        r"mac\s*mini(?![\p{L}]).*?(?<![\p{L}\p{N}])m6(?![\p{L}\p{N}])",
    ),
    (
        "Mac Studio M5 Ultra",
        LineKind::Mac,
        r"mac\s*studio(?![\p{L}]).*?(?<![\p{L}\p{N}])m5\s*ultra(?![\p{L}\p{N}])",
    ),
    (
        "Mac Studio M5 Max",
        LineKind::Mac,
        r"mac\s*studio(?![\p{L}]).*?(?<![\p{L}\p{N}])m5\s*max(?![\p{L}\p{N}])",
    ),
];

/// Samsung's current phones as CellphoneS titles them. The name must END at the model: only "5G" and the memory may follow.
const GALAXY_MODELS: [&str; 14] = [
    "Galaxy S26 Ultra",
    "Galaxy S26 Plus",
    "Galaxy S26 FE",
    "Galaxy S26",
    "Galaxy S25 Ultra",
    "Galaxy S25 Plus",
    "Galaxy S25 FE",
    "Galaxy Z Fold8 Ultra",
    "Galaxy Z Fold8",
    "Galaxy Z Fold7",
    "Galaxy Z Flip8",
    "Galaxy A57",
    "Galaxy A27",
    "Galaxy A17",
];

/// "Fold8" may be written "Fold 8"; every space is any run of spaces.
fn galaxy_source(model: &str) -> String {
    let mut spaced = model.to_owned();
    for fold in ["Fold", "Flip"] {
        if let Some(at) = model.find(fold) {
            let digit = at + fold.len();
            if model[digit..].starts_with(|c: char| c.is_ascii_digit()) {
                spaced.insert_str(digit, r"\s*");
            }
        }
    }
    let spaced = spaced.replace(' ', r"\s+");
    format!(r"^(?:điện thoại\s+)?samsung\s+{spaced}(?:\s+5G)?\s+\d+\s*(?:GB|TB)")
}

fn compile(source: &str) -> Option<Regex> {
    Regex::with_flags(source, "iu").ok()
}

fn hit(re: Option<&Regex>, s: &str) -> bool {
    re.is_some_and(|re| re.find(s).is_some())
}

/// Every line, in the order in which the first match wins. TVs and headphones are named in full, so no storage tier is asked of them.
static ALL_LINES: LazyLock<Vec<Line>> = LazyLock::new(|| {
    let apple = APPLE_LINES.iter().map(|&(model, kind, rest)| Line {
        model,
        kind,
        test: compile(&format!("{LEAD}{rest}")),
    });
    let galaxy = GALAXY_MODELS.iter().map(|&model| Line {
        model,
        kind: LineKind::Galaxy,
        test: compile(&galaxy_source(model)),
    });
    let tvs = TV_LINES.iter().map(|l| Line {
        model: l.model,
        kind: LineKind::Tv,
        test: tv_test(l),
    });
    let phones = HEADPHONE_LINES.iter().map(|l| Line {
        model: l.model,
        kind: LineKind::Headphones,
        test: headphone_test(l),
    });
    apple.chain(galaxy).chain(tvs).chain(phones).collect()
});

/// Words that make a device-led title something else: a service, an accessory, a deposit, a trade-in offer, an opened unit.
/// NOT "sạc": a device row names its bundled charger.
static NOT_THE_DEVICE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(
        r"(?<![\p{L}\p{N}])(?:applecare|care\s*\+|bảo hành mở rộng|đặt cọc|đặt trước|pre-?order|thu\s*cũ|đổi\s*cũ|thu\s*đổi|buyback|đã\s*kích\s*hoạt|đổi\s*bảo\s*hành|trầy|xước|trả góp 0đ|vỏ|ốp|bao da|dán|kính|cường lực|cáp|adapter|hub|đế|giá đỡ|phụ kiện|combo)(?![\p{L}\p{N}])",
    )
});

/// A storage or memory figure.
static HAS_TIER: LazyLock<Option<Regex>> =
    LazyLock::new(|| compile(r"(?<![\p{L}\p{N}])\d+\s*(?:GB|TB)(?![\p{L}])"));

/// The line a shop's product title belongs to, or `None` when it is not one of them, not the device itself, or second-hand.
/// `url` is the shop's product page: a used slug disqualifies the row.
#[must_use]
pub fn new_apple_line(raw_title: Option<&str>, url: Option<&str>) -> Option<NewAppleLine> {
    line_with(raw_title, url, decode_entities, |title, url| {
        is_used_title(Some(title), None, url)
    })
}

/// The body of [`new_apple_line`], with the two calls into other files handed in.
fn line_with(
    raw_title: Option<&str>,
    url: Option<&str>,
    decode: impl Fn(&str) -> String,
    used: impl Fn(&str, Option<&str>) -> bool,
) -> Option<NewAppleLine> {
    let decoded = nfc(&decode(raw_title.unwrap_or("")));
    let title = decoded
        .split(is_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if title.is_empty() {
        return None;
    }
    // A pattern that did not compile must refuse the row, not let an accessory through.
    if NOT_THE_DEVICE
        .as_ref()
        .is_none_or(|re| re.find(&title).is_some())
        || used(&title, url)
    {
        return None;
    }
    let tier = hit(HAS_TIER.as_ref(), &title);
    ALL_LINES
        .iter()
        .find(|l| {
            (tier || matches!(l.kind, LineKind::Tv | LineKind::Headphones))
                && hit(l.test.as_ref(), &title)
        })
        .map(|l| NewAppleLine {
            model: l.model,
            kind: l.kind,
        })
}

/// The line a stored `Listing.model` names (exact), or `None`.
#[must_use]
pub fn line_of_model(model: Option<&str>) -> Option<NewAppleLine> {
    let model = model?;
    ALL_LINES
        .iter()
        .find(|l| l.model == model)
        .map(|l| NewAppleLine {
            model: l.model,
            kind: l.kind,
        })
}

/// The models of the three iPhone lines, for the pages that read them.
pub const NEW_APPLE_IPHONE_MODELS: [&str; 3] =
    [APPLE_LINES[0].0, APPLE_LINES[1].0, APPLE_LINES[2].0];

pub fn brand_of_line(l: &NewAppleLine) -> Result<&'static str, UnknownBrand> {
    let brand = match l.kind {
        LineKind::Galaxy => Some("samsung"),
        LineKind::Iphone | LineKind::Mac => Some("apple"),
        LineKind::Tv => home_line_of(l.model).tv.map(|t| t.brand),
        LineKind::Headphones => home_line_of(l.model).headphones.map(|h| h.brand),
    };
    brand.ok_or(UnknownBrand {
        kind: l.kind,
        model: l.model,
    })
}

/// The shelves a line's rows may be filed on.
#[must_use]
pub fn shelves_of_kind(k: LineKind) -> &'static [&'static str] {
    match k {
        LineKind::Iphone | LineKind::Mac => &["phones-tablets", "laptops-pcs"],
        LineKind::Galaxy => &["phones-tablets"],
        LineKind::Tv => &["tv-monitors"],
        LineKind::Headphones => &["audio"],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Campaign {
    ShopdunkWeb,
    CellphonesCps,
    Hoanghamobile,
}

impl Campaign {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ShopdunkWeb => "shopdunk_web",
            Self::CellphonesCps => "cellphones_cps",
            Self::Hoanghamobile => "hoanghamobile",
        }
    }
}

/// New Samsung phones, TVs and headphones come from CellphoneS only.
#[must_use]
pub fn shop_carries_line(c: Campaign, k: LineKind) -> bool {
    matches!(k, LineKind::Iphone | LineKind::Mac) || c == Campaign::CellphonesCps
}

/// `campaign` is [`Campaign::as_str`] of one of the three.
#[derive(Clone, Debug)]
pub struct NewAppleShop {
    pub campaign: &'static str,
    pub seller_id: &'static str,
    pub campaign_id: &'static str,
    pub name: &'static str,
    pub host: &'static str,
    pub city: &'static str,
}

/// The three shops: the pinned storefronts.
pub const NEW_APPLE_SHOPS: [NewAppleShop; 3] = [
    NewAppleShop {
        campaign: "shopdunk_web",
        seller_id: "cmwgyb5sl0001rjq4yuj9b2sq",
        campaign_id: "6800497735607325103",
        name: "ShopDunk",
        host: "shopdunk.com",
        city: "Hà Nội",
    },
    NewAppleShop {
        campaign: "cellphones_cps",
        seller_id: "cmt78nvif0000gpq48kvzmxjw",
        campaign_id: "6259155740535091857",
        name: "CellphoneS",
        host: "cellphones.com.vn",
        city: "Hồ Chí Minh",
    },
    NewAppleShop {
        campaign: "hoanghamobile",
        seller_id: "cmwgyb5m10000rjq4xxjkwwaz",
        campaign_id: "5229340396064683522",
        name: "Hoàng Hà Mobile",
        host: "hoanghamobile.com",
        city: "Hà Nội",
    },
];

pub const NEW_APPLE_SELLER_IDS: [&str; 3] = [
    NEW_APPLE_SHOPS[0].seller_id,
    NEW_APPLE_SHOPS[1].seller_id,
    NEW_APPLE_SHOPS[2].seller_id,
];

/// The sellers by the shop's NAME (Vietnamese collation: CellphoneS, Hoàng Hà, ShopDunk), never by what a shop pays.
const TIE_ORDER: [&str; 3] = [
    NEW_APPLE_SHOPS[1].seller_id,
    NEW_APPLE_SHOPS[2].seller_id,
    NEW_APPLE_SHOPS[0].seller_id,
];

/// Tie-break rank of a seller id (lower first); an unknown id sorts last.
#[must_use]
pub fn new_apple_shop_rank(seller_id: &str) -> usize {
    TIE_ORDER
        .iter()
        .position(|id| *id == seller_id)
        .unwrap_or(TIE_ORDER.len())
}

/// THE ONE PREDICATE FOR "A LIVE NEW iPHONE 18 / MAC OF THIS LINE" on a public page (`newAppleOfferWhere`): one parenthesised
/// condition over the table `"Listing"`, which the caller must select from under that name. A row whose staff link was not
/// stamped for 3 days is not quoted.
/// Binds: the cutoff (`now` less 72 hours), the models, the namespace, the sellers.
pub fn push_new_apple_offer_where(q: &mut QueryBuilder<Postgres>, models: &[&str], now: DbTime) {
    // `None` only outside the years a date can hold; `now` itself then quotes less, never more.
    let cutoff = DbTime::from_millis(now.millis() - NEW_APPLE_FRESH_MS).unwrap_or(now);
    q.push(r#"(EXISTS (SELECT 1 FROM "PartnerPurchaseLink" WHERE "PartnerPurchaseLink"."listingId" = "Listing"."id" AND "PartnerPurchaseLink"."updatedAt" >= "#);
    q.push_bind(cutoff);
    q.push(
        r#") AND "Listing"."status" = 'active' AND "Listing"."verified" = TRUE AND "Listing"."listingType" = 'sell' AND "Listing"."condition" = 'new' AND "Listing"."brandSlug" = 'apple' AND "Listing"."currency" = '₫' AND "Listing"."model" = ANY("#,
    );
    q.push_bind(
        models
            .iter()
            .map(|m| (*m).to_owned())
            .collect::<Vec<String>>(),
    );
    q.push(r#") AND "Listing"."externalId" LIKE "#);
    q.push_bind(format!("{NEW_APPLE_PREFIX}%"));
    q.push(r#" AND "Listing"."sellerId" = ANY("#);
    q.push_bind(NEW_APPLE_SELLER_IDS.map(str::to_owned).to_vec());
    q.push("))");
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_db::sqlx;
    use serde_json::{Value, json};

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-33.json")).unwrap()
    }

    fn line(l: Option<NewAppleLine>) -> Value {
        l.map_or(
            Value::Null,
            |l| json!({"model": l.model, "kind": l.kind.as_str()}),
        )
    }

    #[test]
    fn every_pattern_compiles() {
        assert!(ALL_LINES.iter().all(|l| l.test.is_some()));
        assert_eq!(ALL_LINES.len(), 13 + 14 + 42 + 29);
        assert!(NOT_THE_DEVICE.is_some() && HAS_TIER.is_some());
    }

    /// `decode_entities` and `is_used_title` belong to other units, so their answers are the recorded ones; the recorded answer of
    /// `isUsedTitle` is tied to the exact title the TypeScript handed it.
    #[test]
    fn titles() {
        let f = fixture();
        let cases = f["titles"].as_array().unwrap();
        for c in cases {
            let raw = c["raw"].as_str();
            let url = c["url"].as_str();
            let got = line_with(
                raw,
                url,
                |s| {
                    assert_eq!(s, raw.unwrap_or(""));
                    c["decoded"].as_str().unwrap().to_owned()
                },
                |title, u| {
                    assert_eq!(Some(title), c["title"].as_str(), "{raw:?}");
                    assert_eq!(u, url);
                    c["used"].as_bool().unwrap()
                },
            );
            assert_eq!(line(got), c["line"], "{raw:?} {url:?}");
        }
        assert!(cases.len() > 200);
    }

    /// The same titles through the real functions of the other units.
    #[test]
    fn titles_through_the_real_functions() {
        for c in fixture()["titles"].as_array().unwrap() {
            let got = new_apple_line(c["raw"].as_str(), c["url"].as_str());
            assert_eq!(line(got), c["line"], "{} {}", c["raw"], c["url"]);
        }
    }

    #[test]
    fn models_brands_shelves_shops() {
        let f = fixture();
        for c in f["models"].as_array().unwrap() {
            let got = line_of_model(c[0].as_str());
            assert_eq!(line(got.clone()), c[1], "{}", c[0]);
            if let Some(l) = got {
                assert_eq!(brand_of_line(&l).unwrap(), c[2].as_str().unwrap());
                assert_eq!(json!(shelves_of_kind(l.kind)), c[3]);
                for (campaign, want) in [
                    Campaign::ShopdunkWeb,
                    Campaign::CellphonesCps,
                    Campaign::Hoanghamobile,
                ]
                .into_iter()
                .zip(c[4].as_array().unwrap())
                {
                    assert_eq!(Some(shop_carries_line(campaign, l.kind)), want.as_bool());
                }
            }
        }
        for c in f["ranks"].as_array().unwrap() {
            assert_eq!(json!(new_apple_shop_rank(c[0].as_str().unwrap())), c[1]);
        }
        assert_eq!(json!(NEW_APPLE_IPHONE_MODELS), f["iphones"]);
        assert_eq!(json!(NEW_APPLE_SELLER_IDS), f["sellers"]);
        let shops: Vec<Value> = NEW_APPLE_SHOPS
            .iter()
            .map(|s| json!({"campaign": s.campaign, "sellerId": s.seller_id, "campaignId": s.campaign_id, "name": s.name, "host": s.host, "city": s.city}))
            .collect();
        assert_eq!(Value::Array(shops), f["shops"]);
        assert_eq!(
            json!([NEW_APPLE_PREFIX, NEW_APPLE_FRESH_MS, NEW_APPLE_STALE_MS]),
            f["constants"]
        );
        for c in [
            Campaign::ShopdunkWeb,
            Campaign::CellphonesCps,
            Campaign::Hoanghamobile,
        ] {
            assert!(NEW_APPLE_SHOPS.iter().any(|s| s.campaign == c.as_str()));
        }
        let unknown = brand_of_line(&NewAppleLine {
            model: "x",
            kind: LineKind::Tv,
        })
        .unwrap_err();
        assert_eq!(unknown.to_string(), "no brand for tv x");
    }

    /// Needs `SHARED_LIB_33_DB` (a `fleetdb` URL) holding the rows `oracle/db.ts` wrote; the answers are Prisma's on those rows.
    #[tokio::test]
    #[ignore = "needs a database filled by oracle/db.ts"]
    async fn offer_where_selects_what_prisma_selects() {
        let url = std::env::var("SHARED_LIB_33_DB").expect("SHARED_LIB_33_DB");
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let f: Value =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-33-db.json")).unwrap();
        for c in f["offers"].as_array().unwrap() {
            let models: Vec<&str> = c["models"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_str().unwrap())
                .collect();
            let mut q =
                QueryBuilder::<Postgres>::new(r#"SELECT "Listing"."id" FROM "Listing" WHERE "#);
            push_new_apple_offer_where(
                &mut q,
                &models,
                DbTime::from_millis(c["now"].as_i64().unwrap()).unwrap(),
            );
            q.push(r#" ORDER BY "Listing"."id""#);
            let mut got: Vec<String> = q.build_query_scalar().fetch_all(&pool).await.unwrap();
            got.sort();
            assert_eq!(json!(got), c["ids"], "{}", c["models"]);
        }
        let mut q = QueryBuilder::<Postgres>::new(r#"SELECT "Listing"."id" FROM "Listing" WHERE "#);
        q.push(NOT_NEW_APPLE_SQL);
        let mut got: Vec<String> = q.build_query_scalar().fetch_all(&pool).await.unwrap();
        got.sort();
        assert_eq!(json!(got), f["notNewApple"]);
        pool.close().await;
    }
}
