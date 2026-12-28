//! `src/app/[lang]/housing-vietnam-expats/landing-target.ts`; unit `shared:app/[lang]/housing-vietnam-expats#1`, note `shared-app_lang_housing-vietnam-expats-1.md`.
//!
//! THE NARROWING THIS PAGE'S RAIL SELECTS BY, for the sitemap to date the page by.

pub use eno_imports::wholesale_green_coffee_vietnam_landing_target::SeoLandingTarget;

pub const HOUSING_LANDING_PATH: &str = "housing-vietnam-expats";

/// No subcategory list, unlike the page itself (homes only): the sitemap dates the URL by the newest of all rentals, as the TypeScript does.
pub const LANDING_TARGET: SeoLandingTarget = SeoLandingTarget {
    category_slug: "rentals",
    subcategory_slug: None,
    subcategory_in: &[],
    listing_type: None,
    under_vnd: None,
    access_trade_phones: false,
    condition: None,
    brand_slug: None,
    models: &[],
    model_prefix: None,
    title_has: None,
    attributes: &[],
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value, json};

    /// The TypeScript object's shape: an absent field is no key. A new field of the struct stops this from compiling.
    fn as_typescript(target: &SeoLandingTarget) -> Value {
        let SeoLandingTarget {
            category_slug,
            subcategory_slug,
            subcategory_in,
            listing_type,
            under_vnd,
            access_trade_phones,
            condition,
            brand_slug,
            models,
            model_prefix,
            title_has,
            attributes,
        } = target;
        let mut out = Map::new();
        out.insert("categorySlug".into(), json!(category_slug));
        let optional = [
            ("subcategorySlug", subcategory_slug.map(|v| json!(v))),
            (
                "subcategoryIn",
                (!subcategory_in.is_empty()).then(|| json!(subcategory_in)),
            ),
            ("listingType", listing_type.map(|v| json!(v))),
            ("underVnd", under_vnd.map(|v| json!(v))),
            (
                "accessTradePhones",
                access_trade_phones.then(|| json!(true)),
            ),
            ("condition", condition.map(|v| json!(v))),
            ("brandSlug", brand_slug.map(|v| json!(v))),
            ("models", (!models.is_empty()).then(|| json!(models))),
            // `ModelPrefix` is another unit's: only its presence is compared.
            ("modelPrefix", model_prefix.as_ref().map(|_| json!({}))),
            ("titleHas", title_has.map(|v| json!(v))),
            (
                "attributes",
                (!attributes.is_empty()).then(|| json!(attributes)),
            ),
        ];
        out.extend(
            optional
                .into_iter()
                .filter_map(|(key, value)| value.map(|v| (key.to_owned(), v))),
        );
        Value::Object(out)
    }

    /// Both values are what `fleet/w/<slug>/oracle/x.ts` printed from the TypeScript.
    #[test]
    fn housing_landing_target_equals_typescript() {
        assert_eq!(
            as_typescript(&LANDING_TARGET),
            json!({ "categorySlug": "rentals" })
        );
        assert_eq!(HOUSING_LANDING_PATH, "housing-vietnam-expats");
    }
}
