//! `src/lib/goods-surface.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.

/// The categories with a redesign of their own: never the goods look.
const NOT_GOODS: [&str; 4] = ["rentals", "jobs", "teachers", "services"];

/// Is this category slug one that sells things? `None` and `""` are not.
#[must_use]
pub fn is_goods_category(s: Option<&str>) -> bool {
    s.is_some_and(|slug| !slug.is_empty() && slug != "all" && !NOT_GOODS.contains(&slug))
}

/// Does a results surface scoped to `category` take the goods look?
#[must_use]
pub fn goods_scope(c: &str) -> bool {
    c == "all" || is_goods_category(Some(c))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn as_typescript() {
        let cases: Vec<(Option<String>, bool, Option<bool>)> =
            include_str!("../tests/fixtures/shared-lib-19-goods.jsonl")
                .lines()
                .map(|l| {
                    let v: Value = serde_json::from_str(l).unwrap();
                    (
                        v["in"].as_str().map(str::to_owned),
                        v["goods"].as_bool().unwrap(),
                        v["scope"].as_bool(),
                    )
                })
                .collect();
        assert!(cases.len() > 20);
        for (input, goods, scope) in cases {
            assert_eq!(is_goods_category(input.as_deref()), goods, "{input:?}");
            if let (Some(i), Some(scope)) = (input.as_deref(), scope) {
                assert_eq!(goods_scope(i), scope, "{i:?}");
            }
        }
    }
}
