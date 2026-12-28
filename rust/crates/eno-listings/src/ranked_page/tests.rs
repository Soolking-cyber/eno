#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::keyword_rank::{KeywordArgs, KeywordRanker, RankRow, RankSource};
use crate::semantic_rank::{Engine, ScoreRow, SemanticArgs, SemanticRanker, SemanticSource};
use crate::serialize::{CardSellerRow, CategoryBits};
use eno_base::listing_where::OrderColumn;
use eno_base::text_relevance::{CategoryRef, MatchClass, RelevanceRow};
use eno_core::vertex_search::SearchFilters;
use eno_db::DbTime;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

pub(crate) const NOW: i64 = 1_790_000_000_000;

/// The text of a fixture, or of the full recording where `ENO_ORACLE_FULL` names its directory.
pub(crate) fn recorded(fixture: &str, full: &str, text: &str) -> String {
    match std::env::var("ENO_ORACLE_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/{full}")).unwrap(),
        Err(_) => {
            assert!(!text.is_empty(), "{fixture}");
            text.to_owned()
        }
    }
}

const CATS: [(&str, &str, &str); 4] = [
    ("electronics", "Electronics", "Đồ điện tử"),
    ("home-living", "Home & Living", "Nhà cửa & Đời sống"),
    ("vehicles", "Vehicles", "Xe cộ"),
    ("other", "Other", "Khác"),
];

/// A row packed by `oracle/common.ts`.
pub(crate) fn unpack(i: usize, v: &Value) -> RankRow {
    let text = |k: usize| v[k].as_str().map(str::to_owned);
    let cat = CATS[usize::try_from(v[6].as_u64().unwrap()).unwrap()];
    RankRow {
        id: format!("r{i:04}"),
        seller_id: text(0).unwrap(),
        text: RelevanceRow {
            title: text(1).unwrap(),
            title_vi: text(2),
            model: text(3),
            brand_slug: text(4),
            subcategory_slug: text(5),
            category: CategoryRef {
                slug: cat.0.into(),
                name: cat.1.into(),
                name_vi: cat.2.into(),
            },
        },
        seller_trust_score: i32::try_from(v[7].as_i64().unwrap()).unwrap(),
        posted_at: DbTime::from_millis(NOW - v[8].as_i64().unwrap()).unwrap(),
        rank_score: v[9].as_f64().unwrap(),
    }
}

fn card(id: &str) -> CardRow {
    let at = DbTime::from_millis(NOW).unwrap();
    CardRow {
        seller_id: String::new(),
        id: id.to_owned(),
        title: String::new(),
        title_vi: None,
        price: 0.0,
        price_unit: String::new(),
        currency: String::new(),
        negotiable: false,
        previous_price: None,
        price_drop_at: None,
        urgent_until: None,
        location: String::new(),
        district: None,
        city: String::new(),
        lat: None,
        lng: None,
        images: String::new(),
        video: None,
        building_key: None,
        subcategory_slug: None,
        brand_slug: None,
        model: None,
        condition: None,
        market_position: None,
        verified: true,
        posted_at: at,
        saved_count: 0,
        contact_count: 0,
        created_at: at,
        affiliate_url: None,
        listing_type: String::new(),
        attributes: None,
        identity_mark_notice: None,
        facet_tokens: None,
        area_m2: None,
        category: CategoryBits {
            id: String::new(),
            name: String::new(),
            name_vi: String::new(),
            slug: String::new(),
            icon: String::new(),
            color: String::new(),
        },
        seller: CardSellerRow {
            trust_score: 0,
            official_partner: false,
            owner_id: None,
            owner_account_type: None,
        },
    }
}

fn column(c: Column) -> &'static str {
    match c {
        Column::Id => "id",
        Column::Status => "status",
        Column::Title => "title",
        Column::TitleVi => "titleVi",
        Column::Model => "model",
        Column::BrandSlug => "brandSlug",
        Column::SubcategorySlug => "subcategorySlug",
        other => panic!("{other:?}"),
    }
}

fn scalar(s: &Scalar) -> Value {
    match s {
        Scalar::Text(t) => json!(t),
        other => panic!("{other:?}"),
    }
}

/// The filter as Prisma writes it.
pub(crate) fn where_json(w: &ListingWhere) -> Value {
    let all = |l: &[ListingWhere]| l.iter().map(where_json).collect::<Vec<_>>();
    match w {
        ListingWhere::And(l) => json!({ "AND": all(l) }),
        ListingWhere::Or(l) => json!({ "OR": all(l) }),
        ListingWhere::Is(c, test) => {
            let list = |l: &[Scalar]| l.iter().map(scalar).collect::<Vec<_>>();
            let test = match test {
                Test::Equals(s) => scalar(s),
                Test::In(l) => json!({ "in": list(l) }),
                Test::NotIn(l) => json!({ "notIn": list(l) }),
                Test::Contains { text, any_case } => {
                    assert!(any_case);
                    json!({ "contains": text, "mode": "insensitive" })
                }
                Test::StartsWith { text, any_case } => {
                    assert!(!any_case);
                    json!({ "startsWith": text })
                }
                other => panic!("{other:?}"),
            };
            json!({ column(*c): test })
        }
        other => panic!("{other:?}"),
    }
}

fn order_json(order: &[ListingOrder]) -> Value {
    order
        .iter()
        .map(|o| {
            let name = match o.column {
                OrderColumn::Id => "id",
                OrderColumn::RankScore => "rankScore",
                OrderColumn::Price => "price",
                other => panic!("{other:?}"),
            };
            json!({ name: if o.descending { "desc" } else { "asc" } })
        })
        .collect()
}

fn find(w: &ListingWhere, negated: bool) -> Option<&[Scalar]> {
    match w {
        ListingWhere::And(l) | ListingWhere::Or(l) => l.iter().find_map(|w| find(w, negated)),
        ListingWhere::Is(Column::Id, Test::In(l)) if !negated => Some(l),
        ListingWhere::Is(Column::Id, Test::NotIn(l)) if negated => Some(l),
        _ => None,
    }
}

fn named(list: Option<&[Scalar]>, id: &str) -> bool {
    list.unwrap_or_default()
        .iter()
        .any(|s| matches!(s, Scalar::Text(t) if t == id))
}

/// What one case of the recording tells the database and Vertex to do.
#[derive(Default)]
pub(crate) struct Script {
    pub log: Vec<Value>,
    pub hidden: Vec<String>,
    pub fail: Option<u64>,
    reads: u64,
    pub budget: bool,
    pub configured: bool,
    pub vertex: Value,
}

/// The scripted database of `oracle/flows.ts`, and its Vertex.
#[derive(Clone)]
pub(crate) struct Fake {
    pub world: Arc<Vec<RankRow>>,
    pub script: Arc<Mutex<Script>>,
}

impl Fake {
    pub fn new() -> Self {
        let rows: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/ranked_world.json")).unwrap();
        let script = Script {
            budget: true,
            configured: true,
            ..Script::default()
        };
        Self {
            world: Arc::new(rows.iter().enumerate().map(|(i, v)| unpack(i, v)).collect()),
            script: Arc::new(Mutex::new(script)),
        }
    }

    pub fn ops(&self) -> Vec<String> {
        let script = self.script.lock().unwrap();
        script
            .log
            .iter()
            .map(|v| v["op"].as_str().unwrap().to_owned())
            .collect()
    }

    fn read(&self, entry: Value) -> Result<(), String> {
        let mut s = self.script.lock().unwrap();
        s.log.push(entry);
        let n = s.reads;
        if s.fail.is_some() {
            s.reads += 1;
        }
        if s.fail == Some(n) {
            return Err("read failed".into());
        }
        Ok(())
    }

    /// The world without the hidden rows and those the filter excludes by id.
    fn matching<'a>(&'a self, w: &'a ListingWhere) -> impl Iterator<Item = &'a RankRow> {
        let hidden = self.script.lock().unwrap().hidden.clone();
        let out = find(w, true);
        self.world
            .iter()
            .filter(move |r| !named(out, &r.id) && !hidden.contains(&r.id))
    }
}

impl PageSource for Fake {
    type Error = String;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, String>> {
        let mark = Scalar::Text(format!("scope-{teachers}"));
        let mark = ListingWhere::Is(Column::Status, Test::Equals(mark));
        Box::pin(async { Ok(ListingWhere::And(vec![where_, mark])) })
    }

    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, String>> {
        Box::pin(async move {
            self.read(json!({ "op": "cards", "where": where_json(&where_) }))?;
            let ids = find(&where_, false);
            Ok(self
                .matching(&where_)
                .filter(|r| named(ids, &r.id))
                .map(|r| card(&r.id))
                .collect())
        })
    }

    fn card_page<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        skip: usize,
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<CardRow>, String>> {
        Box::pin(async move {
            self.read(json!({ "op": "tail", "where": where_json(&where_), "orderBy": order_json(order), "skip": skip, "take": take }))?;
            let rows = self.matching(&where_).skip(skip).take(take);
            Ok(rows.map(|r| card(&r.id)).collect())
        })
    }
}

impl RankSource for Fake {
    type Rank = RankRow;

    fn rank_rows<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<RankRow>, String>> {
        Box::pin(async move {
            self.read(json!({ "op": "rank", "where": where_json(&where_), "orderBy": order_json(order), "take": take }))?;
            let rows = self.world.iter();
            Ok(if take == 300 {
                rows.step_by(3).cloned().collect()
            } else {
                rows.take(30).cloned().collect()
            })
        })
    }
}

impl SemanticSource for Fake {
    fn score_rows(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<ScoreRow>, String>> {
        Box::pin(async move {
            self.read(json!({ "op": "score", "where": where_json(&where_) }))?;
            let ids = find(&where_, false);
            let rows = self.matching(&where_).filter(|r| named(ids, &r.id));
            Ok(rows
                .map(|r| ScoreRow {
                    id: r.id.clone(),
                    seller_trust_score: r.seller_trust_score,
                    posted_at: r.posted_at,
                })
                .collect())
        })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, String>> {
        Box::pin(async move {
            self.read(json!({ "op": "count", "where": where_json(&where_) }))?;
            Ok(i64::try_from(self.matching(&where_).count()).unwrap())
        })
    }
}

impl Engine for Fake {
    fn configured(&self) -> bool {
        self.script.lock().unwrap().configured
    }

    fn charge(&self) -> BoxFuture<'_, bool> {
        let mut s = self.script.lock().unwrap();
        s.log.push(json!({ "op": "charge", "args": ["listings-vertex", "global", 5000, "1 d", { "strict": true }] }));
        let ok = s.budget;
        Box::pin(async move { ok })
    }

    fn search(&self, q: String, f: SearchFilters) -> BoxFuture<'static, Option<Vec<String>>> {
        let mut s = self.script.lock().unwrap();
        // The recording is JSON: an infinite price is `null` there.
        s.log.push(json!({ "op": "vertex", "q": q, "filters": {
            "categorySlug": f.category_slug,
            "minPriceVnd": f.min_price_vnd.filter(|p| p.is_finite()).map(|p| p as i64),
            "maxPriceVnd": f.max_price_vnd.filter(|p| p.is_finite()).map(|p| p as i64),
            "take": f.take,
        } }));
        let vertex = s.vertex.clone();
        Box::pin(async move {
            if vertex == json!("hang") {
                std::future::pending::<()>().await;
            }
            serde_json::from_value(vertex).ok()
        })
    }
}

fn status(name: &str) -> ListingWhere {
    ListingWhere::Is(Column::Status, Test::Equals(Scalar::Text(name.to_owned())))
}

fn orders() -> [Vec<ListingOrder>; 2] {
    let by = |column, descending| ListingOrder { column, descending };
    [
        vec![by(OrderColumn::RankScore, true), by(OrderColumn::Id, true)],
        vec![by(OrderColumn::Price, false), by(OrderColumn::Id, true)],
    ]
}

/// Loads the case's script into the fake and returns it.
fn load(fake: &Fake, line: &str) -> (Value, Value, Value) {
    let v: Value = serde_json::from_str(line).unwrap();
    let s = v["s"].clone();
    let mut script = fake.script.lock().unwrap();
    *script = Script {
        hidden: serde_json::from_value(s["hidden"].clone()).unwrap(),
        fail: s["fail"].as_u64(),
        budget: s["budget"].as_bool().unwrap_or(true),
        configured: s["configured"].as_bool().unwrap_or(true),
        vertex: s["vertex"].clone(),
        ..Script::default()
    };
    (s, v["log"].clone(), v["answer"].clone())
}

fn flag(v: &Value) -> bool {
    v.as_bool().unwrap()
}

fn whole(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

#[tokio::test]
async fn keyword_pages_as_type_script() {
    let text = recorded(
        "ranked_keyword",
        "flows_keyword.jsonl",
        include_str!("../../tests/fixtures/ranked_keyword.jsonl"),
    );
    let fake = Fake::new();
    let ranker = KeywordRanker::new(Arc::new(fake.clone()));
    let orders = orders();
    let mut cases = 0;
    for line in text.lines() {
        let (s, log, answer) = load(&fake, line);
        let where_ = status(s["cat"].as_str().unwrap());
        let got = ranker
            .keyword_rank(KeywordArgs {
                q: s["q"].as_str(),
                loose_match: flag(&s["loose"]),
                featured_only: flag(&s["featured"]),
                sort: s["sort"].as_str().unwrap(),
                offset: whole(&s["offset"]),
                limit: whole(&s["limit"]),
                where_: &where_,
                order_by: &orders[usize::try_from(whole(&s["order"])).unwrap()],
                teachers: flag(&s["teachers"]),
            })
            .await;
        let ids = got
            .listings
            .as_ref()
            .map(|l| l.iter().map(|r| r.id.clone()).collect::<Vec<_>>());
        let classes = ids.as_ref().map(|ids| {
            ids.iter()
                .map(|id| match got.match_class_of(id).unwrap() {
                    MatchClass::Title => "title",
                    MatchClass::Aside => "aside",
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(json!({ "ids": ids, "classes": classes }), answer, "{line}");
        assert_eq!(
            Value::Array(fake.script.lock().unwrap().log.clone()),
            log,
            "{line}"
        );
        cases += 1;
    }
    assert!(cases > 100, "{cases}");
}

#[tokio::test(start_paused = true)]
async fn semantic_pages_as_type_script() {
    let text = recorded(
        "ranked_semantic",
        "flows_semantic.jsonl",
        include_str!("../../tests/fixtures/ranked_semantic.jsonl"),
    );
    let fake = Fake::new();
    let ranker = SemanticRanker::new(Arc::new(fake.clone()), fake.clone());
    let orders = orders();
    let mut cases = 0;
    for line in text.lines() {
        let (s, log, answer) = load(&fake, line);
        let and_filters = [
            status(s["cat"].as_str().unwrap()),
            status("text"),
            status("c2"),
        ];
        let structural: Vec<ListingWhere> = if flag(&s["textFilter"]) {
            vec![and_filters[0].clone(), and_filters[2].clone()]
        } else {
            and_filters.to_vec()
        };
        let got = ranker
            .semantic_rank(SemanticArgs {
                q: s["q"].as_str(),
                loose_match: flag(&s["loose"]),
                featured_only: flag(&s["featured"]),
                sort: s["sort"].as_str().unwrap(),
                category: s["category"].as_str(),
                price_min: s["min"].as_f64(),
                price_max: s["max"].as_f64(),
                offset: whole(&s["offset"]),
                limit: whole(&s["limit"]),
                structural: &structural,
                and_filters: &and_filters,
                order_by: &orders[usize::try_from(whole(&s["order"])).unwrap()],
                teachers: flag(&s["teachers"]),
                no_ai: flag(&s["noAi"]),
            })
            .await;
        let got = match got {
            Ok(a) => json!({
                "ids": a.listings.map(|l| l.into_iter().map(|r| r.id).collect::<Vec<_>>()),
                "total": a.total,
                "skipped": a.ai_skipped,
            }),
            Err(_) => json!("error"),
        };
        assert_eq!(got, answer, "{line}");
        assert_eq!(
            Value::Array(fake.script.lock().unwrap().log.clone()),
            log,
            "{line}"
        );
        cases += 1;
    }
    assert!(cases > 80, "{cases}");
}

#[test]
fn the_plan_slices_as_javascript() {
    let p = |len, offset, limit| {
        let p = plan(len, offset, limit);
        (p.head, p.tail_skip, p.tail_take)
    };
    assert_eq!(p(30, 24, 12), ((24, 30), 0, 6));
    assert_eq!(p(30, 36, 12), ((0, 0), 6, 12));
    assert_eq!(p(30, 0, -5), ((0, 25), 0, 0));
    assert_eq!(p(30, 3, -5), ((3, 28), 0, 0));
    assert_eq!(p(30, 40, -5), ((0, 0), 10, -5));
    assert_eq!(p(0, 0, 24), ((0, 0), 0, 24));
    assert_eq!(p(3, i64::MAX, i64::MIN).0, (0, 0));
    assert_eq!(p(3, 1, i64::MIN).0, (1, 1));
}
