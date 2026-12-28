//! `src/app/[lang]/jobs-vietnam-expats/landing-target.ts`; unit `shared:app/[lang]/jobs-vietnam-expats#1`, note `shared-app_lang_jobs-vietnam-expats-1.md`.
//!
//! Others also import `LANDING_TARGET`.

pub use eno_imports::wholesale_green_coffee_vietnam_landing_target::SeoLandingTarget;

/// The one narrowing of the English teaching jobs board: its robots tag, its sitemap entry and the board read these rows. Jobs › Teaching,
/// job posts only (a Wanted ad filed there is left out).
pub const LANDING_TARGET: SeoLandingTarget = SeoLandingTarget {
    category_slug: "jobs",
    subcategory_slug: Some("teaching"),
    listing_type: Some("job"),
    subcategory_in: &[],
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

    /// The fixture is what `w/<unit>/oracle/x.ts` read from the TypeScript module.
    #[test]
    fn equals_the_typescript_constant() -> Result<(), serde_json::Error> {
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-app_lang_jobs-vietnam-expats-1.json"
        ))?;
        // No `..`: a field added to the type has to be answered for here.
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
        } = LANDING_TARGET;

        // A field that narrows nothing is absent from the TypeScript object, so it must add no key here.
        let mut target = Map::new();
        target.insert("categorySlug".into(), json!(category_slug));
        let optional = [
            ("subcategorySlug", subcategory_slug),
            ("listingType", listing_type),
            ("condition", condition),
            ("brandSlug", brand_slug),
            ("titleHas", title_has),
        ];
        for (key, value) in optional {
            if let Some(value) = value {
                target.insert(key.into(), json!(value));
            }
        }
        if let Some(value) = under_vnd {
            target.insert("underVnd".into(), json!(value));
        }

        assert_eq!(Value::Object(target), fixture["target"]);
        assert_eq!(fixture["exports"], json!(["LANDING_TARGET"]));
        assert!(subcategory_in.is_empty() && models.is_empty() && attributes.is_empty());
        assert!(model_prefix.is_none() && !access_trade_phones);
        Ok(())
    }
}
