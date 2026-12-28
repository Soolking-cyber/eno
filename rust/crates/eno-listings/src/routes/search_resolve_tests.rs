use super::*;

fn row(model: &str, brand: &str, views: i32, category: &str) -> ModelRow {
    ModelRow {
        model: Some(model.to_owned()),
        brand_slug: Some(brand.to_owned()),
        views,
        contact_count: 0,
        category: category.to_owned(),
    }
}

#[test]
fn an_exact_model_beats_demand_and_the_first_category_wins_a_tie() {
    let rows = vec![
        row("Watch GT 4 Pro", "huawei", 500, "electronics"),
        row("Watch GT", "huawei", 0, "sports"),
        row("Watch GT", "huawei", 0, "electronics"),
        row("", "huawei", 9, "electronics"),
    ];
    let found = best_model(rows, &["watch", "gt"]).unwrap();
    assert_eq!(found.model.as_deref(), Some("Watch GT"));
    assert_eq!(found.category.as_deref(), Some("sports"));
    assert_eq!(best_model(Vec::new(), &["watch"]), None);
}
