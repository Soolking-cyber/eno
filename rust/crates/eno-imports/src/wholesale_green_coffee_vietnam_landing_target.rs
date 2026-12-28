//! `src/app/[lang]/wholesale-green-coffee-vietnam/landing-target.ts`; unit `shared:app/[lang]/wholesale-green-coffee-vietnam#1`, note `shared-app_lang_wholesale-green-coffee-vietnam-1.md`.

/// The model starts with `is` and not with `not`.
#[derive(Clone, Debug)]
pub struct ModelPrefix {
    pub is: &'static str,
    pub not: Option<&'static str>,
}

/// The narrowing fields of `SeoContent` (`seo-landing-where.ts`). An absent optional field is `None`,
/// `false` or an empty slice.
#[derive(Clone, Debug)]
pub struct SeoLandingTarget {
    pub category_slug: &'static str,
    pub subcategory_slug: Option<&'static str>,
    pub subcategory_in: &'static [&'static str],
    pub listing_type: Option<&'static str>,
    pub under_vnd: Option<i64>,
    pub access_trade_phones: bool,
    pub condition: Option<&'static str>,
    pub brand_slug: Option<&'static str>,
    pub models: &'static [&'static str],
    pub model_prefix: Option<ModelPrefix>,
    pub title_has: Option<&'static str>,
    pub attributes: &'static [(&'static str, &'static str)],
}

pub const LANDING_TARGET: SeoLandingTarget = SeoLandingTarget {
    category_slug: "food-drink",
    subcategory_slug: Some("coffee-tea"),
    listing_type: Some("wholesale"),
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

    /// The TypeScript object's shape: absent fields have no key. The destructuring is exhaustive, so a
    /// new field cannot be left out of the comparison.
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
        let mut put = |key: &str, value: Value| {
            out.insert(key.to_owned(), value);
        };
        put("categorySlug", json!(category_slug));
        if let Some(v) = subcategory_slug {
            put("subcategorySlug", json!(v));
        }
        if !subcategory_in.is_empty() {
            put("subcategoryIn", json!(subcategory_in));
        }
        if let Some(v) = listing_type {
            put("listingType", json!(v));
        }
        if let Some(v) = under_vnd {
            put("underVnd", json!(v));
        }
        if *access_trade_phones {
            put("accessTradePhones", json!(true));
        }
        if let Some(v) = condition {
            put("condition", json!(v));
        }
        if let Some(v) = brand_slug {
            put("brandSlug", json!(v));
        }
        if !models.is_empty() {
            put("models", json!(models));
        }
        if let Some(ModelPrefix { is, not }) = model_prefix {
            let mut prefix = json!({ "is": is });
            if let Some(not) = not {
                prefix["not"] = json!(not);
            }
            put("modelPrefix", prefix);
        }
        if let Some(v) = title_has {
            put("titleHas", json!(v));
        }
        if !attributes.is_empty() {
            let map: Map<String, Value> = attributes
                .iter()
                .map(|(k, v)| ((*k).to_owned(), json!(v)))
                .collect();
            put("attributes", Value::Object(map));
        }
        Value::Object(out)
    }

    #[test]
    fn equals_the_typescript_constant() -> Result<(), serde_json::Error> {
        // Exported, not frozen: `export.ts --check` notices a changed `landing-target.ts`, and the new export fails here.
        let exported: Value =
            serde_json::from_str(include_str!("../../../contract/landing-targets.json"))?;
        assert_eq!(
            as_typescript(&LANDING_TARGET),
            exported["wholesale-green-coffee-vietnam"]
        );
        Ok(())
    }
}
