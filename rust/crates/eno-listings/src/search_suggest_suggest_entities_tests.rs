//! Expected values are the TypeScript's: `oracle/record.ts`.

use super::*;
use crate::keyword_rank::RankRow;
use eno_base::text_relevance::{CategoryRef, RelevanceRow, parse_search_query};
use serde_json::{Value, json};

const CASES: [&str; 2] = [
    include_str!("../tests/fixtures/area-search-1-pure-1.jsonl"),
    include_str!("../tests/fixtures/area-search-1-pure-2.jsonl"),
];

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn row(v: &Value) -> RankRow {
    RankRow {
        id: String::new(),
        seller_id: String::new(),
        text: RelevanceRow {
            title: text(&v["title"]).unwrap(),
            title_vi: text(&v["titleVi"]),
            model: None,
            brand_slug: None,
            subcategory_slug: text(&v["subcategorySlug"]),
            category: CategoryRef {
                slug: text(&v["category"]["slug"]).unwrap(),
                name: String::new(),
                name_vi: String::new(),
            },
        },
        seller_trust_score: 0,
        posted_at: DbTime::now(),
        rank_score: 0.0,
    }
}

fn evidence_of(v: &Value) -> IndexMap<String, u32> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|e| (text(&e[0]).unwrap(), e[1].as_u64().unwrap() as u32))
        .collect()
}

#[test]
fn the_entity_rows_are_the_typescripts() {
    let categories: HashMap<String, Cat> = [
        ("c1", "electronics"),
        ("c2", "furniture-appliances"),
        ("c3", "rentals"),
        ("c4", "services"),
        ("c5", "vehicles"),
    ]
    .into_iter()
    .map(|(id, slug)| {
        let cat = Cat {
            slug: slug.to_owned(),
            name: format!("N {slug}"),
            name_vi: format!("V {slug}"),
        };
        (id.to_owned(), cat)
    })
    .collect();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let (kind, input, out): (String, Value, Value) = serde_json::from_str(line).unwrap();
        *seen.entry(kind.clone()).or_default() += 1;
        let word = || input.as_str().unwrap();
        let ours = match kind.as_str() {
            "key" => json!(line_key(word())),
            "lines" => json!(line_candidates(word(), 3)),
            "ready" => json!(scope_query_ready(word())),
            "marks" => json!(has_marks(word())),
            "evidence" => {
                let rows: Vec<RankRow> = input[1].as_array().unwrap().iter().map(row).collect();
                let query = parse_search_query(input[0].as_str().unwrap());
                let hits = aisle_evidence(&rows, &query);
                json!(hits.into_iter().collect::<Vec<_>>())
            }
            "scope" => {
                let groups: Vec<ScopeGroup> = input[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|g| ScopeGroup {
                        category_id: text(&g[0]).unwrap(),
                        subcategory_slug: text(&g[1]),
                        count: g[2].as_i64().unwrap(),
                    })
                    .collect();
                let evidence = (!input[2].is_null()).then(|| evidence_of(&input[2]));
                let top: Vec<&str> = input[4]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect();
                let opts = PickOpts {
                    q: input[1].as_str(),
                    evidence: evidence.as_ref(),
                    marked: input[3].as_bool().unwrap(),
                    top_categories: &top,
                };
                json!(pick_scope(&groups, &categories, &opts))
            }
            other => panic!("{other}"),
        };
        assert_eq!(ours, out, "{line}");
    }
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert!(seen["scope"] >= 260 && seen["evidence"] >= 90, "{seen:?}");
}

#[test]
fn prefix_first_then_live_count_and_two() {
    struct B(&'static str, &'static str);
    impl BrandKeyed for B {
        fn slug(&self) -> &str {
            self.0
        }
        fn normalized(&self) -> &str {
            self.1
        }
    }
    let live = HashMap::from([
        ("louis".to_owned(), 900),
        ("vuitton".to_owned(), 40),
        ("vintage".to_owned(), 3),
    ]);
    let rows = vec![
        B("louis", "louisvuitton"),
        B("vintage", "vuittonvintage"),
        B("vuitton", "vuitton"),
    ];
    let ranked: Vec<&str> = brand_rank(rows, "vuitton", &live)
        .iter()
        .map(|b| b.0)
        .collect();
    assert_eq!(ranked, ["vuitton", "vintage"]);
}

#[tokio::test(start_paused = true)]
async fn an_old_scope_goes_with_the_next_new_one() {
    let entities = Entities::default();
    let put = |word: &str| {
        let key = Mark::of(&word);
        entities.scopes.put(key, oneshot::channel().1.shared());
    };
    let kept = || lock(&entities.scopes.entries).len();
    put("a");
    put("b");
    assert_eq!(kept(), 2);
    tokio::time::advance(SCOPE_TTL).await;
    put("c");
    assert_eq!(kept(), 1);
}
