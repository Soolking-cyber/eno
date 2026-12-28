//! Every expected answer was recorded from the TypeScript (`oracle/cases.ts` of this unit). `TAXONOMY_FULL=<file>` replays
//! the whole recording as well.

// Test code: a broken fixture should stop the run.
#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

const FIXTURES: [&str; 8] = [
    include_str!("../tests/fixtures/taxonomy-slots.jsonl"),
    include_str!("../tests/fixtures/taxonomy-params.jsonl"),
    include_str!("../tests/fixtures/taxonomy-money.jsonl"),
    include_str!("../tests/fixtures/taxonomy-labels.jsonl"),
    include_str!("../tests/fixtures/taxonomy-bags.jsonl"),
    include_str!("../tests/fixtures/taxonomy-values.jsonl"),
    include_str!("../tests/fixtures/taxonomy-match.jsonl"),
    // The few that are true, which a thinned recording can lose, and the constants.
    include_str!("../tests/fixtures/taxonomy-licence.jsonl"),
];

fn sig(f: &FacetDef) -> String {
    let first = f.options.first().map_or("", |o| o.value.as_str());
    format!("{}|{first}|{}", f.key, f.options.len())
}

fn sigs(facets: &[FacetDef]) -> Value {
    json!(facets.iter().map(sig).collect::<Vec<_>>())
}

fn slugs(subs: &[&SubcatDef]) -> Value {
    json!(subs.iter().map(|s| &s.slug).collect::<Vec<_>>())
}

/// A serialized value as JavaScript would print and read it (`1.0` is `1`).
fn js<T: Serialize>(v: &T) -> Value {
    json::parse(&json::stringify(v).unwrap()).unwrap()
}

fn number_arg(v: &Value) -> Option<f64> {
    v.as_str().map(|s| s.parse().unwrap())
}

fn answer(op: &str, a: &[Value]) -> Value {
    let s = |i: usize| a[i].as_str();
    let c = || a[0].as_str().unwrap();
    let flag = |i: usize| a[i].as_bool().unwrap();
    let period = |i: usize| serde_json::from_value::<Option<RentalPeriod>>(a[i].clone()).unwrap();
    let basis =
        |i: usize| serde_json::from_value::<Option<ServicePriceBasis>>(a[i].clone()).unwrap();
    match op {
        "subcategories_for" => json!(
            subcategories_for(c())
                .iter()
                .map(|x| &x.slug)
                .collect::<Vec<_>>()
        ),
        "types_for" => js(&types_for(c())),
        "category_has_brand" => json!(category_has_brand(s(0))),
        "is_postable_category" => json!(is_postable_category(s(0))),
        "stores_condition" => json!(stores_condition(s(0))),
        "category_description_for" => json!(category_description_for(c(), s(1), flag(2))),
        "facets_for" => sigs(&facets_for(c(), s(1))),
        "askable_facets_for" => sigs(&askable_facets_for(c(), s(1))),
        "range_facets_for" => sigs(&range_facets_for(c(), s(1))),
        "required" => json!(
            facets_for(c(), s(1))
                .iter()
                .map(is_required_facet)
                .collect::<Vec<_>>()
        ),
        "service_price_basis_applies" => json!(service_price_basis_applies(c(), s(1))),
        "is_visa_product_slot" => json!(is_visa_product_slot(c(), s(1))),
        "is_licence_check_slot" => json!(is_licence_check_slot(c(), s(1))),
        "licence_check_hold" => json!(licence_check_hold(c(), s(1), flag(2))),
        "is_postable_subcategory" => json!(is_postable_subcategory(c(), s(1), flag(2))),
        "postable_subcategories_for" => slugs(&postable_subcategories_for(c(), s(1), flag(2))),
        "free_text_attributes_for" => json!(free_text_attributes_for(c(), s(1))),
        "is_teacher_seeking_post" => json!(is_teacher_seeking_post(c(), s(1), s(2))),
        "facet_param_name" => json!(facet_param_name(c(), s(1), s(2))),
        "listing_money_for" => js(&listing_money_for(MoneyInput {
            category_slug: c(),
            subcategory_slug: s(1),
            listing_type: s(2),
            rental_period: period(3),
            price_basis: basis(4),
        })),
        "detail_row_label" => {
            let r = detail_row_label(
                c(),
                DetailRowPlace {
                    category_slug: s(1).unwrap(),
                    subcategory_slug: s(2),
                    listing_type: s(3),
                },
            );
            json!([r.job_text, r.facet.as_ref().map(sig), r.raw_key, r.en])
        }
        "attribute_bag" => {
            attribute_bag(&a[0]).map_or(Value::Null, |bag| js(&bag.into_iter().collect::<Vec<_>>()))
        }
        "rental_period_of" => js(&rental_period_of(&a[0])),
        "service_price_basis_of" => js(&service_price_basis_of(&a[0])),
        "with_price_basis" => json!(with_price_basis(&a[0], basis(1))),
        "without_inapplicable_price_basis" => {
            json!(without_inapplicable_price_basis(s(0), s(1).unwrap(), s(2)))
        }
        "rental_period_of_unit" => js(&rental_period_of_unit(s(0))),
        "service_price_basis_of_unit" => js(&service_price_basis_of_unit(s(0))),
        "room_count_value" => json!(room_count_value(&a[0])),
        "room_attributes" => json!(room_attributes(&a[0], &a[1])),
        "salary_m_from_price" => js(&salary_m_from_price(&a[0], s(1).unwrap())),
        "resolve_listing_type" => js(&resolve_listing_type(c(), &a[1])),
        "salary_price_for" => json!(number::to_string(salary_price_for(number_arg(&a[0])))),
        "pays_salary" => json!(pays_salary(s(0))),
        "offerless_type" => json!(offerless_type(s(0))),
        "takes_offers" => json!(takes_offers(flag(0), s(1))),
        "is_range_column" => json!(is_range_column(c())),
        "migrate_legacy_category_params" => {
            let pairs: Vec<(String, String)> = serde_json::from_value(a[0].clone()).unwrap();
            json!(
                migrate_legacy_category_params(&pairs)
                    .iter()
                    .collect::<Vec<_>>()
            )
        }
        "suggest_subcategory" => json!(suggest_subcategory(c(), s(1).unwrap())),
        "subcategory_matches_text" => {
            json!(subcategory_matches_text(c(), s(1).unwrap(), s(2).unwrap()))
        }
        "filed_subcategory" => json!(filed_subcategory(
            c(),
            s(1),
            s(2).unwrap(),
            s(3).unwrap(),
            flag(4)
        )),
        "data" => match c() {
            "taxonomy" => js(&*TAXONOMY),
            "listingTypes" => js(&*LISTING_TYPES),
            "listingTypeLabel" => js(&LISTING_TYPE_LABEL
                .iter()
                .map(|(t, w)| (t.as_str(), w))
                .collect::<IndexMap<_, _>>()),
            "intentShortcuts" => js(&*INTENT_SHORTCUTS),
            "conditionFacet" => js(&*CONDITION_FACET),
            "jobTextAttributes" => js(&*JOB_TEXT_ATTRIBUTES),
            "teacherProfileRefusal" => js(&*TEACHER_PROFILE_REFUSAL),
            "marketplaceCategoryDescriptions" => js(&*MARKETPLACE_CATEGORY_DESCRIPTIONS),
            _ => json!([
                LICENCE_CHECK_SUBCATEGORIES,
                NON_POSTING_CATEGORIES,
                BRAND_CATEGORY_SLUGS,
                POST_HIDDEN_ON_MARKETPLACE,
                SUBCATEGORY_FALLBACK,
                [
                    TEACHER_SEEKING_POST.category,
                    TEACHER_SEEKING_POST.subcategory,
                    TEACHER_SEEKING_POST.listing_type.as_str()
                ],
                RANGE_COLUMNS,
                FREE_TEXT_ATTRIBUTES,
                BOOK_SUBCATEGORIES,
                ROOM_COUNT_TOP,
                VISA_CATEGORY_SLUG,
                VISA_SUBCATEGORY_SLUG
            ]),
        },
        "word_ranges" => {
            let word = Regex::with_flags(r"[\p{L}\p{M}]", "u").unwrap();
            let mut ranges: Vec<(u32, u32)> = Vec::new();
            let mut buffer = [0; 4];
            for c in '\0'..=char::MAX {
                if word.find(c.encode_utf8(&mut buffer)).is_none() {
                    continue;
                }
                let cp = u32::from(c);
                match ranges.last_mut() {
                    Some(last) if last.1 + 1 == cp => last.1 = cp,
                    _ => ranges.push((cp, cp)),
                }
            }
            json!(ranges)
        }
        _ => json!(format!("unknown op {op}")),
    }
}

/// Returns how many cases ran and the first few that differ.
fn replay(lines: &str, failures: &mut Vec<String>) -> usize {
    let mut count = 0;
    for line in lines.lines().filter(|l| !l.is_empty()) {
        let (op, args, expected): (String, Vec<Value>, Value) = serde_json::from_str(line).unwrap();
        // The recording holds object arguments and answers in JavaScript's key order.
        // Beyond 2^53 both sides are compared as the double JavaScript holds.
        let got = json::as_javascript(answer(&op, &args));
        let expected = json::as_javascript(expected);
        count += 1;
        if got != expected && failures.len() < 40 {
            let mut shown = format!("{op} {args:?}: got {got}, TypeScript {expected}");
            shown.truncate(shown.floor_char_boundary(600));
            failures.push(shown);
        }
    }
    count
}

#[test]
fn answers_as_typescript() {
    let mut failures = Vec::new();
    let mut count: usize = FIXTURES.iter().map(|f| replay(f, &mut failures)).sum();
    if let Ok(path) = std::env::var("TAXONOMY_FULL") {
        count += replay(&std::fs::read_to_string(path).unwrap(), &mut failures);
    }
    println!("{count} cases");
    assert!(count > 1000);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_table_is_read_whole_and_the_year_put_back() {
    let table = read_table(2031).unwrap();
    assert_eq!(table.taxonomy.len(), 18);
    let years: Vec<f64> = table
        .taxonomy
        .iter()
        .flat_map(|c| &c.facets)
        .filter_map(|f| f.range.as_ref())
        .filter(|r| r.column == RangeColumn::Year)
        .map(|r| r.max)
        .collect();
    assert!(!years.is_empty() && years.iter().all(|y| *y == 2031.0));

    // The structs drop nothing of the file.
    let file: Value =
        serde_json::from_str(include_str!("../../../contract/taxonomy.json")).unwrap();
    let mut read = read_table(0).unwrap();
    read.taxonomy.truncate(18);
    assert_eq!(js(&read.taxonomy), file["taxonomy"]);
}

#[test]
fn every_keyword_has_its_pattern() {
    assert!(KEYWORDS.len() > 300);
    assert!(
        KEYWORDS
            .values()
            .all(|k| k.pattern.is_some() && k.length > 0)
    );
}
