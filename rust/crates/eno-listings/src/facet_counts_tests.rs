//! Against `tests/fixtures/shared-lib-16-*`: `facet-counts.ts` with the feed's real `buildFeedFilters` on a real database, recorded by
//! `w/shared-lib-16/oracle/{pure,db}.ts`. `SHARED_LIB_16_FULL` names a folder with the full recordings, unpacked, to read instead.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    borrow::Cow,
    collections::BTreeSet,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use eno_base::edition::{Edition, EditionConfig};
use eno_core::edition_scope::{DeskResolutionError, EditionScope, RequestMemo, SellerFilter};
use js_compat::json;
use serde_json::{Value, json};
use sqlx::Connection;

use super::*;

/// A recording: its fixture, or its file in the full folder.
fn recorded(name: &str, fixture: &'static str) -> Cow<'static, str> {
    std::env::var("SHARED_LIB_16_FULL").map_or(Cow::Borrowed(fixture), |folder| {
        std::fs::read_to_string(format!("{folder}/{name}"))
            .unwrap_or_default()
            .into()
    })
}

macro_rules! recording {
    ($name:literal) => {
        recorded($name, include_str!(concat!("../tests/fixtures/", $name)))
    };
}

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn key_of(name: &str) -> ReleaseKey {
    match name {
        "category" => ReleaseKey::Category,
        "subcategory" => ReleaseKey::Subcategory,
        "brand" => ReleaseKey::Brand,
        "model" => ReleaseKey::Model,
        "condition" => ReleaseKey::Condition,
        "type" => ReleaseKey::Type,
        "year" => ReleaseKey::Year,
        "area" => ReleaseKey::Area,
        "attr" => ReleaseKey::Attr,
        "deal" => ReleaseKey::Deal,
        "posted" => ReleaseKey::Posted,
        other => panic!("{other}"),
    }
}

#[test]
fn the_pure_functions_as_typescript() {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for case in lines(&recording!("shared-lib-16-pure.jsonl")) {
        let (name, a, out) = (case["f"].as_str().unwrap(), &case["a"], &case["out"]);
        let s = |at: usize| a[at].as_str();
        let query = || Query::parse(s(0).unwrap());
        let got = match name {
            "released" => {
                let inferred = (s(2) != Some("ABSENT")).then(|| s(2));
                let key = key_of(s(1).unwrap());
                json!(released_params(&query(), key, inferred, a[3] == true, s(4)).to_string())
            }
            "plan" => json!(subcategory_drop_plan(&query(), s(1).unwrap())),
            "view" => json!(attr_view(&query()).map(|v| {
                let keys: Vec<String> = v.facets.into_iter().map(|f| f.key).collect();
                (v.scope, keys, v.range_columns, v.video)
            })),
            "dims" => {
                let wanted = out.as_array().unwrap().iter();
                let wanted: Vec<ReleaseKey> = wanted.map(|d| key_of(d.as_str().unwrap())).collect();
                assert_eq!(default_dimensions(&query()), wanted, "{case}");
                out.clone()
            }
            "subdim" => {
                let counts: Vec<(String, i64)> = serde_json::from_value(a[2].clone()).unwrap();
                let all = a[1].as_i64().unwrap();
                json!(subcategory_dimension(s(0).unwrap(), all, &counts))
            }
            "bands" => {
                let bands = year_bands(DbTime::from_millis(a[0].as_i64().unwrap()).unwrap());
                let bands = bands.iter().map(|b| (&b.key, b.min, b.max));
                json!(bands.collect::<Vec<_>>())
            }
            "bucket" => json!(condition_bucket(s(0))),
            "districts" => json!(district_slugs_for(s(0), s(1))),
            other => panic!("{other}"),
        };
        // As text: the order of the keys counts.
        let text = |v: &Value| json::stringify(v).unwrap();
        assert_eq!(text(&got), text(out), "{case}");
        *seen.entry(name.to_owned()).or_default() += 1;
    }
    assert!(
        seen.len() == 8 && seen.values().all(|n| *n >= 10),
        "{seen:?}"
    );
}

#[test]
fn the_year_band_starts_where_the_slider_does() {
    let facets = range_facets_for("vehicles", None);
    let mut ranges = facets.iter().filter_map(|f| f.range.as_ref());
    let year = ranges.find(|r| r.column == RangeColumn::Year).unwrap();
    assert!((year.min - f64::from(YEAR_BAND_MIN)).abs() < f64::EPSILON);
}

// ---- the recorded questions

const COLUMNS: [(&str, Column); 25] = [
    ("verified", Column::Verified),
    ("status", Column::Status),
    ("sellerId", Column::SellerId),
    ("categoryId", Column::CategoryId),
    ("subcategorySlug", Column::SubcategorySlug),
    ("listingType", Column::ListingType),
    ("price", Column::Price),
    ("priceUnit", Column::PriceUnit),
    ("condition", Column::Condition),
    ("location", Column::Location),
    ("district", Column::District),
    ("city", Column::City),
    ("brandSlug", Column::BrandSlug),
    ("model", Column::Model),
    ("marketPosition", Column::MarketPosition),
    ("attributes", Column::Attributes),
    ("facetTokens", Column::FacetTokens),
    ("video", Column::Video),
    ("postedAt", Column::PostedAt),
    ("year", Column::Year),
    ("mileageKm", Column::MileageKm),
    ("engineL", Column::EngineL),
    ("engineCc", Column::EngineCc),
    ("areaM2", Column::AreaM2),
    ("salaryM", Column::SalaryM),
];

fn scalar(column: Column, v: &Value) -> Scalar {
    match (column, v) {
        (Column::PostedAt, Value::String(iso)) => {
            let format = &time::format_description::well_known::Rfc3339;
            Scalar::Time(time::OffsetDateTime::parse(iso, format).unwrap().into())
        }
        (_, Value::String(text)) => Scalar::Text(text.clone()),
        (_, Value::Bool(flag)) => Scalar::Flag(*flag),
        (_, Value::Number(n)) => Scalar::Number(n.as_f64().unwrap().into()),
        other => panic!("{other:?}"),
    }
}

/// A filter as Prisma takes it. `Test` has no "ends with" yet: here it is a prefix that starts with NUL, which no real text can.
fn from_prisma(v: &Value) -> ListingWhere {
    let list = |v: &Value| -> Vec<ListingWhere> {
        v.as_array().unwrap().iter().map(from_prisma).collect()
    };
    let mut all: Vec<ListingWhere> = Vec::new();
    for (name, v) in v.as_object().unwrap() {
        match name.as_str() {
            "AND" => all.push(ListingWhere::And(list(v))),
            "OR" => all.push(ListingWhere::Or(list(v))),
            "NOT" => all.push(ListingWhere::Not(Box::new(from_prisma(v)))),
            "category" => {
                let slug = v["slug"].as_str().unwrap().to_owned();
                all.push(ListingWhere::CategorySlug(vec![slug]));
            }
            name => {
                let column = COLUMNS.iter().find(|c| c.0 == name);
                let column = column.unwrap_or_else(|| panic!("{name}")).1;
                let tests = tests_of(column, v).into_iter();
                all.extend(tests.map(|test| ListingWhere::Is(column, test)));
            }
        }
    }
    match <[ListingWhere; 1]>::try_from(all) {
        Ok([only]) => only,
        Err(all) => ListingWhere::And(all),
    }
}

fn tests_of(column: Column, v: &Value) -> Vec<Test> {
    let one = |v: &Value| scalar(column, v);
    let many = |v: &Value| -> Vec<Scalar> { v.as_array().unwrap().iter().map(one).collect() };
    if v.is_null() {
        return vec![Test::Null];
    }
    let Some(tests) = v.as_object() else {
        return vec![Test::Equals(one(v))];
    };
    let any_case = tests.get("mode").is_some_and(|m| m == "insensitive");
    let tests = tests.iter().filter(|(how, _)| *how != "mode");
    tests
        .map(|(how, v)| {
            let text = || v.as_str().unwrap().to_owned();
            match how.as_str() {
                "contains" => Test::Contains {
                    text: text(),
                    any_case,
                },
                "endsWith" => Test::StartsWith {
                    text: format!("\0{}", text()),
                    any_case,
                },
                "in" => Test::In(many(v)),
                "notIn" => Test::NotIn(many(v)),
                "gte" => Test::AtLeast(one(v)),
                "lte" => Test::AtMost(one(v)),
                "not" if v.is_null() => Test::NotNull,
                "not" => Test::Differs(one(v)),
                other => panic!("{other}"),
            }
        })
        .collect()
}

struct Recording {
    clauses: Vec<ListingWhere>,
    cases: Vec<Value>,
}

fn recording() -> Recording {
    let clauses = lines(&recording!("shared-lib-16-clauses.jsonl"));
    let mut cases = lines(&recording!("shared-lib-16-cases-1.jsonl"));
    cases.extend(lines(&recording!("shared-lib-16-cases-2.jsonl")));
    cases.extend(lines(&recording!("shared-lib-16-cases-3.jsonl")));
    cases.extend(lines(&recording!("shared-lib-16-cases-4.jsonl")));
    let clauses = clauses.iter().map(from_prisma).collect();
    Recording { clauses, cases }
}

fn options(case: &Value) -> FacetCountOptions {
    let o = &case["o"];
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let list = |v: &Value| -> Option<Vec<String>> {
        v.as_array()
            .map(|list| list.iter().filter_map(text).collect())
    };
    FacetCountOptions {
        search_params: Query::parse(case["p"].as_str().unwrap()),
        inferred_district: o.get("inferredDistrict").map(text),
        sale_scope_from_words: o["saleScopeFromWords"] == true,
        intent_scope_from_words: text(&o["intentScopeFromWords"]),
        dimensions: list(&o["dimensions"]).map(|d| d.iter().map(|d| key_of(d)).collect()),
        province_values: list(&o["provinceValues"]),
        now: DbTime::from_millis(case["now"].as_i64().unwrap()),
    }
}

/// The filters recorded for one question, taken by the params they were built from.
struct Filters(Mutex<Vec<(String, bool, Vec<ListingWhere>)>>);

impl Filters {
    fn of(case: &Value, clauses: &[ListingWhere]) -> Self {
        let calls = case["calls"].as_array().unwrap().iter().map(|call| {
            let at = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
            let used = call[2].as_array().unwrap().iter();
            (
                call[0].as_str().unwrap().to_owned(),
                call[1] == true,
                used.map(|v| clauses[at(v)].clone()).collect(),
            )
        });
        Self(Mutex::new(calls.collect()))
    }

    fn take(&self, params: &Query, teachers: bool) -> Vec<ListingWhere> {
        let params = params.to_string();
        let mut left = lock(&self.0);
        let at = left.iter().position(|c| c.0 == params && c.1 == teachers);
        let at = at.unwrap_or_else(|| panic!("not asked by TypeScript: {params}"));
        left.remove(at).2
    }
}

/// Answers with the recorded groups; a query that TypeScript did not make panics, one that is left over is seen at the end.
struct Replay {
    filters: Filters,
    case: Value,
    left: Mutex<BTreeSet<String>>,
}

impl Replay {
    fn asked(&self, what: &str) {
        assert!(lock(&self.left).remove(what), "{what}: {}", self.case["p"]);
    }
}

impl FacetSource for Replay {
    fn filters(
        &self,
        p: Query,
        teachers: bool,
        now: DbTime,
    ) -> BoxFuture<'_, Result<Vec<ListingWhere>, ScopeError>> {
        assert_eq!(json!(now.millis()), self.case["now"]);
        let found = self.filters.take(&p, teachers);
        Box::pin(async { Ok(found) })
    }

    fn scope(&self, _: bool) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        let seller = SellerFilter {
            r#in: None,
            not_in: Some(vec!["desk".to_owned()]),
        };
        let scope = ListingScope {
            seller: Some(seller),
            category_not: None,
        };
        Box::pin(async { Ok(scope) })
    }

    fn groups(
        &self,
        _: ListingWhere,
        by: &'static [&'static str],
        present: Vec<&'static str>,
    ) -> BoxFuture<'_, Result<Vec<Group>, ScopeError>> {
        let by = by.join("+");
        self.asked(&by);
        let recorded = &self.case["groups"][&by];
        assert_eq!(json!(present), recorded[0]);
        let groups = recorded[1].as_array().unwrap().iter().map(|g| Group {
            keys: serde_json::from_value(g[0].clone()).unwrap(),
            n: g[1].as_i64().unwrap(),
            present: serde_json::from_value(g[2].clone()).unwrap(),
        });
        let groups = groups.collect();
        Box::pin(async { Ok(groups) })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, ScopeError>> {
        let since = match &where_ {
            ListingWhere::And(parts) => match parts.last() {
                Some(ListingWhere::Is(Column::PostedAt, Test::AtLeast(Scalar::Time(at)))) => {
                    Some(at.to_string())
                }
                _ => None,
            },
            _ => None,
        };
        self.asked(since.as_deref().unwrap_or("total"));
        let n = match since {
            Some(since) => &self.case["windows"][&since],
            None => &self.case["total"],
        };
        let n = n.as_i64().unwrap();
        Box::pin(async move { Ok(n) })
    }

    fn categories(&self) -> BoxFuture<'_, Result<Vec<(String, String)>, ScopeError>> {
        Box::pin(async {
            let rows = recording!("shared-lib-16-rows.jsonl");
            Ok(serde_json::from_str(rows.lines().next().unwrap()).unwrap())
        })
    }
}

/// The same filters asked for, the same queries, and from the same groups the same answer, down to the order of its keys.
#[tokio::test]
async fn the_same_rails_from_the_same_groups() {
    let recording = recording();
    let mut rails = BTreeSet::new();
    for case in &recording.cases {
        let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        let total = (!case["total"].is_null()).then(|| "total".to_owned());
        let left = [keys(&case["groups"]), keys(&case["windows"])].concat();
        let source = Arc::new(Replay {
            filters: Filters::of(case, &recording.clauses),
            case: case.clone(),
            left: Mutex::new(left.into_iter().chain(total).collect()),
        });
        let memory = FacetMemory::new();
        let counts = compute_facet_counts(&memory, &source, options(case));
        let counts = json::stringify(&*counts.await.unwrap()).unwrap();
        assert_eq!(counts, json::stringify(&case["out"]).unwrap(), "{case}");
        assert!(lock(&source.left).is_empty(), "{:?} {case}", source.left);
        assert!(lock(&source.filters.0).is_empty(), "{case}");
        rails.extend(keys(&case["out"]));
    }
    let n = recording.cases.len();
    assert!(n >= 40 && rails.len() == 13, "{n} {rails:?}");
}

// ---- the statements, on a real database

struct Live {
    db: Db,
    scope: EditionScope,
    memo: RequestMemo,
    filters: Filters,
}

fn write(sql: &mut QueryBuilder<Postgres>, where_: &ListingWhere) {
    let (parts, start, between) = match where_ {
        ListingWhere::And(parts) => (parts, "(true", " AND "),
        ListingWhere::Or(parts) => (parts, "(false", " OR "),
        ListingWhere::Not(part) => {
            sql.push("NOT (");
            write(sql, part);
            sql.push(")");
            return;
        }
        ListingWhere::CategorySlug(slugs) => {
            sql.push(r#""categoryId" IN (SELECT id FROM "Category" WHERE slug = ANY("#);
            sql.push_bind(slugs.clone()).push("))");
            return;
        }
        ListingWhere::Is(column, test) => {
            let name = COLUMNS.iter().find(|c| c.1 == *column).unwrap().0;
            sql.push('"').push(name).push('"');
            return write_test(sql, test);
        }
    };
    sql.push(start);
    for part in parts {
        sql.push(between);
        write(sql, part);
    }
    sql.push(")");
}

fn write_test(sql: &mut QueryBuilder<Postgres>, test: &Test) {
    let texts = |values: &[Scalar]| -> Vec<String> {
        let text = |v: &Scalar| match v {
            Scalar::Text(v) => v.clone(),
            other => panic!("{other:?}"),
        };
        values.iter().map(text).collect()
    };
    let (before, value) = match test {
        Test::Null => {
            sql.push(" IS NULL");
            return;
        }
        Test::NotNull => {
            sql.push(" IS NOT NULL");
            return;
        }
        Test::In(values) => {
            sql.push(" = ANY(").push_bind(texts(values)).push(")");
            return;
        }
        Test::NotIn(values) => {
            sql.push(" <> ALL(").push_bind(texts(values)).push(")");
            return;
        }
        Test::Contains { text, any_case } => {
            sql.push(if *any_case { " ILIKE " } else { " LIKE " });
            sql.push_bind(format!("%{text}%"));
            return;
        }
        Test::StartsWith { text, .. } => {
            let end = text.strip_prefix('\0').unwrap();
            sql.push(" LIKE ").push_bind(format!("%{end}"));
            return;
        }
        Test::Equals(v) => (" = ", v),
        Test::Differs(v) => (" <> ", v),
        Test::AtLeast(v) => (" >= ", v),
        Test::AtMost(v) => (" <= ", v),
        other => panic!("{other:?}"),
    };
    sql.push(before);
    match value {
        Scalar::Text(v) => sql.push_bind(v.clone()),
        Scalar::Flag(v) => sql.push_bind(*v),
        Scalar::Whole(v) => sql.push_bind(*v),
        Scalar::Number(v) => sql.push_bind(f64::from(*v)),
        Scalar::Time(v) => sql.push_bind(*v),
    };
}

impl FacetSource for Live {
    fn filters(
        &self,
        p: Query,
        teachers: bool,
        _: DbTime,
    ) -> BoxFuture<'_, Result<Vec<ListingWhere>, ScopeError>> {
        let found = self.filters.take(&p, teachers);
        Box::pin(async { Ok(found) })
    }

    fn scope(&self, teachers: bool) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        Box::pin(self.scope.scoped_listing(Some(&self.memo), teachers))
    }

    fn groups(
        &self,
        where_: ListingWhere,
        by: &'static [&'static str],
        present: Vec<&'static str>,
    ) -> BoxFuture<'_, Result<Vec<Group>, ScopeError>> {
        Box::pin(async move {
            Ok(read_groups(&self.db, by, &present, |sql| write(sql, &where_)).await?)
        })
    }

    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, ScopeError>> {
        Box::pin(async move { Ok(read_count(&self.db, |sql| write(sql, &where_)).await?) })
    }

    fn categories(&self) -> BoxFuture<'_, Result<Vec<(String, String)>, ScopeError>> {
        Box::pin(async { Ok(read_categories(&self.db).await?) })
    }
}

/// `SHARED_LIB_16_DB="$(fleetdb shared-lib-16)"`: it is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_counts_from_the_same_rows() {
    let url = std::env::var("SHARED_LIB_16_DB").unwrap();
    let throwaway = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(throwaway, "not a throwaway database");
    let config = eno_db::DbConfig::new(&url).unwrap();
    let db = Db::open(&config.role_check(eno_db::RoleCheck::Off)).unwrap();
    let mut admin = sqlx::PgConnection::connect(&url).await.unwrap();
    let rows = lines(&recording!("shared-lib-16-rows.jsonl"));
    let (categories, rows) = rows.split_first().unwrap();
    for sql in [
        r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#,
        r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt")
           VALUES ('00000000-0000-0000-0000-000000000001', 'desk@example.test', 't', now())"#,
        r#"INSERT INTO "Seller" (id, name, "ownerId")
           VALUES ('desk', 'n', '00000000-0000-0000-0000-000000000001'), ('shop1', 'n', NULL), ('shop2', 'n', NULL)"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    for (sql, rows) in [
        (
            r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color)
               SELECT c->>0, c->>1, 'n', 'n', 'i', 'c' FROM jsonb_array_elements($1) c"#,
            categories.clone(),
        ),
        (
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", location, district, city, images, video, "categoryId",
                 "sellerId", condition, "subcategorySlug", "listingType", "brandSlug", model, "marketPosition", attributes, "facetTokens",
                 verified, status, "searchText", year, "mileageKm", "engineL", "engineCc", "areaM2", "salaryM", "postedAt", "updatedAt")
               SELECT id, title, 'd', price, "priceUnit", location, district, city, '[]', video, "categoryId",
                 "sellerId", condition, "subcategorySlug", "listingType", "brandSlug", model, "marketPosition", attributes, "facetTokens",
                 verified, status, "searchText", year, "mileageKm", "engineL", "engineCc", "areaM2", "salaryM", "postedAt", now()
               FROM jsonb_populate_recordset(NULL::"Listing", $1)"#,
            json!(rows),
        ),
    ] {
        let insert = sqlx::query(sql).bind(rows);
        insert.execute(&mut admin).await.unwrap();
    }
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let scope = EditionScope::new(db.clone(), &edition);
    let recording = recording();
    for case in &recording.cases {
        let source = Arc::new(Live {
            db: db.clone(),
            scope: scope.clone(),
            memo: RequestMemo::new(),
            filters: Filters::of(case, &recording.clauses),
        });
        let memory = FacetMemory::new();
        let counts = compute_facet_counts(&memory, &source, options(case));
        // Not as text: in TypeScript the order of the groups is Postgres's (decision 5).
        let counts = serde_json::to_value(&*counts.await.unwrap()).unwrap();
        assert_eq!(counts, case["out"], "{case}");
    }
    let groups = read_groups(&db, &["model", "year"], &["video"], |sql| {
        sql.push("true");
    });
    let groups = groups.await.unwrap();
    assert!(groups.is_sorted_by_key(|g| std::cmp::Reverse(g.n)) && groups.len() > 20);
    let all: i64 = groups.iter().map(|g| g.n).sum();
    assert_eq!(all, i64::try_from(rows.len()).unwrap());
}

// ---- the memory

/// One group, "new", after a wait that the test ends.
#[derive(Default)]
struct Slow {
    queries: AtomicUsize,
    running: AtomicUsize,
    most: AtomicUsize,
    held: AtomicBool,
    go: tokio::sync::Notify,
    fails: AtomicBool,
    panics: AtomicBool,
    desk: AtomicBool,
}

impl FacetSource for Slow {
    fn filters(
        &self,
        p: Query,
        _: bool,
        _: DbTime,
    ) -> BoxFuture<'_, Result<Vec<ListingWhere>, ScopeError>> {
        // Like the feed's builder: what it does not know changes nothing.
        let price = p.get("priceMin").map(|v| Scalar::Text(v.to_owned()));
        let price = price.map(|v| ListingWhere::Is(Column::Price, Test::AtLeast(v)));
        Box::pin(async { Ok(price.into_iter().collect()) })
    }

    fn scope(&self, _: bool) -> BoxFuture<'_, Result<ListingScope, ScopeError>> {
        let refused = self.desk.load(Ordering::SeqCst);
        Box::pin(async move {
            if refused {
                return Err(ScopeError::Desk(DeskResolutionError {
                    detail: "nobody".to_owned(),
                    action: "count",
                }));
            }
            Ok(ListingScope {
                seller: None,
                category_not: None,
            })
        })
    }

    fn groups(
        &self,
        _: ListingWhere,
        _: &'static [&'static str],
        _: Vec<&'static str>,
    ) -> BoxFuture<'_, Result<Vec<Group>, ScopeError>> {
        Box::pin(async {
            self.queries.fetch_add(1, Ordering::SeqCst);
            let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(running, Ordering::SeqCst);
            if self.held.load(Ordering::SeqCst) {
                self.go.notified().await;
            }
            tokio::task::yield_now().await;
            self.running.fetch_sub(1, Ordering::SeqCst);
            assert!(!self.panics.load(Ordering::SeqCst), "injected");
            if self.fails.load(Ordering::SeqCst) {
                return Err(DbError::from(sqlx::Error::PoolClosed).into());
            }
            Ok(vec![Group {
                keys: vec![Some("new".to_owned())],
                n: 3,
                present: Vec::new(),
            }])
        })
    }

    fn count(&self, _: ListingWhere) -> BoxFuture<'_, Result<i64, ScopeError>> {
        Box::pin(async { Ok(0) })
    }

    fn categories(&self) -> BoxFuture<'_, Result<Vec<(String, String)>, ScopeError>> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl Slow {
    fn asked(&self) -> usize {
        self.queries.load(Ordering::SeqCst)
    }
}

fn question(params: &str, dimensions: &[ReleaseKey]) -> FacetCountOptions {
    FacetCountOptions {
        search_params: Query::parse(params),
        inferred_district: Some(None),
        sale_scope_from_words: false,
        intent_scope_from_words: None,
        dimensions: Some(dimensions.to_vec()),
        province_values: None,
        now: DbTime::from_millis(1_790_926_800_000),
    }
}

async fn ask(memory: &FacetMemory, source: &Arc<Slow>, params: &str) -> Arc<FacetCounts> {
    let o = question(params, &[ReleaseKey::Condition]);
    compute_facet_counts(memory, source, o).await.unwrap()
}

#[tokio::test]
async fn an_answer_is_kept_for_a_minute() {
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    let first = ask(&memory, &source, "").await;
    assert_eq!(first.condition.as_ref().unwrap().all, 3);
    // Neither the words nor a param nobody reads ask a new question.
    for same in [
        "",
        "utm_source=x",
        "q=iphone",
        "offset=24&sort=price",
        "histogram=1",
    ] {
        let again = ask(&memory, &source, same).await;
        assert!(Arc::ptr_eq(&first, &again), "{same}");
    }
    assert_eq!(source.asked(), 1);
    for other in ["brand=honda", "category=vehicles", "priceMin=5"] {
        ask(&memory, &source, other).await;
    }
    assert_eq!(source.asked(), 4);
    let older = |by: Duration| {
        for (at, _) in lock(&memory.0.answers).kept.values_mut() {
            *at = at.checked_sub(by).unwrap();
        }
    };
    older(FACET_TTL - Duration::from_secs(5));
    ask(&memory, &source, "").await;
    assert_eq!(source.asked(), 4);
    older(Duration::from_secs(5));
    ask(&memory, &source, "").await;
    assert_eq!(source.asked(), 5);
    // The three others are older than their minute, and went with this new one.
    assert_eq!(lock(&memory.0.answers).kept.len(), 1);
}

#[tokio::test]
async fn the_oldest_answer_goes_first() {
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    let price = async |n: usize| {
        ask(&memory, &source, &format!("priceMin={n}")).await;
        source.asked()
    };
    for n in 0..FACET_CACHE_MAX {
        price(n).await;
    }
    assert_eq!(price(0).await, FACET_CACHE_MAX);
    assert_eq!(price(FACET_CACHE_MAX).await, FACET_CACHE_MAX + 1);
    assert_eq!(price(1).await, FACET_CACHE_MAX + 1);
    assert_eq!(price(0).await, FACET_CACHE_MAX + 2);
}

#[tokio::test]
async fn equal_questions_share_one_count_and_a_fifth_gets_none() {
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    source.held.store(true, Ordering::SeqCst);
    let start = |n: usize| {
        let (memory, source) = (memory.clone(), Arc::clone(&source));
        tokio::spawn(async move { ask(&memory, &source, &format!("priceMin={n}")).await })
    };
    let mut waiting: Vec<_> = [0, 0, 0, 1, 2, 3].into_iter().map(start).collect();
    while source.running.load(Ordering::SeqCst) < 4 {
        tokio::task::yield_now().await;
    }
    for n in 4..8 {
        assert_eq!(*start(n).await.unwrap(), FacetCounts::default());
    }
    // A request that goes away does not take the answer of the others with it.
    waiting.remove(0).abort();
    source.held.store(false, Ordering::SeqCst);
    source.go.notify_waiters();
    for answer in waiting {
        assert!(answer.await.unwrap().condition.is_some());
    }
    assert_eq!(source.asked(), 4);
    // There is room again, and what was turned away was not kept.
    assert!(start(4).await.unwrap().condition.is_some());
}

/// A runtime that is closing drops a new task on the spot, while the answers are locked.
#[test]
fn a_question_while_the_server_stops_does_not_hang() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    let asked = question("", &[ReleaseKey::Condition]);
    let plan = runtime.block_on(plan(&*source, &asked)).unwrap();
    let handle = runtime.handle().clone();
    runtime.shutdown_background();
    let (done, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _inside = handle.enter();
        done.send(memory.ask(&source, plan).is_some()).unwrap();
    });
    let answered = answered.recv_timeout(Duration::from_secs(20));
    assert_eq!(answered, Ok(true));
}

#[tokio::test]
async fn a_failure_gives_no_numbers_and_is_not_kept() {
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    for broken in [&source.fails, &source.panics] {
        broken.store(true, Ordering::SeqCst);
        assert_eq!(*ask(&memory, &source, "").await, FacetCounts::default());
        broken.store(false, Ordering::SeqCst);
    }
    source.desk.store(true, Ordering::SeqCst);
    let refused = question("", &[ReleaseKey::Condition]);
    let refused = compute_facet_counts(&memory, &source, refused).await;
    assert!(matches!(refused, Err(ScopeError::Desk(_))));
    source.desk.store(false, Ordering::SeqCst);
    assert!(ask(&memory, &source, "").await.condition.is_some());
    assert!(lock(&memory.0.answers).running.is_empty());
}

#[tokio::test]
async fn four_places_and_one_query_for_type_and_deal() {
    let (memory, source) = (FacetMemory::new(), Arc::new(Slow::default()));
    let all = [
        ReleaseKey::Category,
        ReleaseKey::Subcategory,
        ReleaseKey::Brand,
        ReleaseKey::Condition,
        ReleaseKey::Type,
        ReleaseKey::Year,
        ReleaseKey::Area,
        ReleaseKey::Deal,
    ];
    let counts = compute_facet_counts(&memory, &source, question("", &all)).await;
    assert_eq!(counts.unwrap().deal.as_ref().unwrap().all, 3);
    // Seven groupings and the names of the categories, which are remembered beyond the answer.
    assert_eq!(source.asked(), 8);
    assert_eq!(source.most.load(Ordering::SeqCst), FAN_OUT);
    let again = question("priceMin=1", &[ReleaseKey::Category]);
    let again = compute_facet_counts(&memory, &source, again).await;
    assert!(again.unwrap().category.is_some());
    assert_eq!(source.asked(), 9);
}
