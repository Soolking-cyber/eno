//! `src/app/[lang]/moving-sales-vietnam/landing-target.ts`; unit `shared:app/[lang]/moving-sales-vietnam#1`, note `shared-app_lang_moving-sales-vietnam-1.md`.
//!
//! Others also import `LANDING_TARGET`.

pub use eno_imports::wholesale_green_coffee_vietnam_landing_target::SeoLandingTarget;

/// What the page's rail selects by, for pages.xml to date the page by. The other fields narrow nothing.
/// `used` is not a column value: the condition predicate reads it as "has a condition that is not new-ish".
pub const LANDING_TARGET: SeoLandingTarget = SeoLandingTarget {
    category_slug: "furniture-appliances",
    subcategory_slug: None,
    subcategory_in: &[],
    listing_type: None,
    under_vnd: None,
    access_trade_phones: false,
    condition: Some("used"),
    brand_slug: None,
    models: &[],
    model_prefix: None,
    title_has: None,
    attributes: &[],
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, Value};

    /// The TypeScript object leaves out what does not narrow, so only the narrowing fields become keys.
    fn narrowing(target: &SeoLandingTarget) -> Value {
        // No `..`: a field added to the type must be looked at here.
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
        let mut put = |key: &str, value: Value| {
            out.insert(key.to_owned(), value);
        };
        put("categorySlug", (*category_slug).into());
        let texts = [
            ("subcategorySlug", subcategory_slug),
            ("listingType", listing_type),
            ("condition", condition),
            ("brandSlug", brand_slug),
            ("titleHas", title_has),
        ];
        for (key, value) in texts {
            if let Some(value) = value {
                put(key, (*value).into());
            }
        }
        for (key, list) in [("subcategoryIn", subcategory_in), ("models", models)] {
            if !list.is_empty() {
                put(key, list.to_vec().into());
            }
        }
        if let Some(under_vnd) = under_vnd {
            put("underVnd", (*under_vnd).into());
        }
        if *access_trade_phones {
            put("accessTradePhones", true.into());
        }
        if model_prefix.is_some() {
            put("modelPrefix", Value::Object(Map::new()));
        }
        if !attributes.is_empty() {
            put(
                "attributes",
                Value::Object(
                    attributes
                        .iter()
                        .map(|(k, v)| ((*k).to_owned(), (*v).into()))
                        .collect(),
                ),
            );
        }
        Value::Object(out)
    }

    #[test]
    fn landing_target_equals_the_typescript_one() -> Result<(), serde_json::Error> {
        // Exported, not frozen: `export.ts --check` notices a changed `landing-target.ts`, and the new export fails here.
        let exported: Value =
            serde_json::from_str(include_str!("../../../contract/landing-targets.json"))?;
        assert_eq!(narrowing(&LANDING_TARGET), exported["moving-sales-vietnam"]);
        Ok(())
    }
}
