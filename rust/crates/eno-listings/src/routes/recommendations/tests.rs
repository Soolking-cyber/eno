//! `oracle/x.ts` of the unit ran the TypeScript route with the same stand-ins and wrote down what it asked and answered.

use std::sync::{Mutex, PoisonError};

use axum::body::to_bytes;
use axum::http::HeaderValue;
use serde_json::{Map, json};

use super::*;

const RECORDED: [&str; 2] = [
    include_str!("../../../tests/fixtures/area-recommendations-1-1.jsonl"),
    include_str!("../../../tests/fixtures/area-recommendations-1-2.jsonl"),
];

#[derive(Default)]
struct Fake {
    refused: bool,
    fails: bool,
    asked: Mutex<Map<String, Value>>,
}

impl Fake {
    fn note(&self, key: &str, value: Value) {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.insert(key.to_owned(), value);
    }
}

impl Units for Fake {
    async fn within_limit(&self, _ip: &str) -> bool {
        !self.refused
    }

    async fn scoped(&self, base: ListingWhere) -> Result<ListingWhere, String> {
        self.note("base", prisma(&base));
        Ok(marker())
    }

    async fn diverse(
        &self,
        r#where: &ListingWhere,
        order: &[ListingOrder],
        pool: usize,
        take: usize,
    ) -> Result<Value, String> {
        let order: Vec<Value> = order
            .iter()
            .map(|o| {
                let column = match o.column {
                    OrderColumn::RankScore => "rankScore",
                    OrderColumn::Views => "views",
                    OrderColumn::Id => "id",
                    _ => "other",
                };
                json!({ column: if o.descending { "desc" } else { "asc" } })
            })
            .collect();
        let opts = json!({ "pool": pool, "take": take });
        self.note(
            "diverse",
            json!({ "where": prisma(r#where), "order": order, "opts": opts }),
        );
        if self.fails {
            return Err("refused by the database".to_owned());
        }
        Ok(
            json!([{ "id": "p1", "title": "Xe", "price": 12000000.0 }, { "id": "p2", "title": "Nhà", "price": 1.5 }]),
        )
    }

    async fn trending(&self) -> Result<Value, String> {
        Ok((0..16).map(|i| json!({ "id": format!("t{i}") })).collect())
    }

    async fn localize(&self, rows: Vec<Value>, lang: Option<&str>) -> Vec<Value> {
        self.note("lang", json!(lang));
        rows
    }
}

/// What the stand-in scope answers, `'SCOPED'` of the script.
fn marker() -> ListingWhere {
    is(Column::Id, Test::Equals(text("SCOPED")))
}

/// The filter as Prisma writes it.
fn prisma(w: &ListingWhere) -> Value {
    let scalar = |s: &Scalar| match s {
        Scalar::Flag(b) => json!(b),
        Scalar::Text(t) => json!(t),
        other => json!(format!("{other:?}")),
    };
    let all = |parts: &[ListingWhere]| parts.iter().map(prisma).collect::<Vec<_>>();
    match w {
        ListingWhere::And(parts) => json!({ "AND": all(parts) }),
        ListingWhere::Or(parts) => json!({ "OR": all(parts) }),
        ListingWhere::Not(part) => json!({ "NOT": prisma(part) }),
        ListingWhere::CategorySlug(slugs) => json!({ "category": { "slug": { "in": slugs } } }),
        ListingWhere::Is(Column::Id, Test::Equals(Scalar::Text(t))) if t == "SCOPED" => json!(t),
        ListingWhere::Is(column, test) => {
            let name = match column {
                Column::Verified => "verified",
                Column::Status => "status",
                Column::BrandSlug => "brandSlug",
                Column::SearchText => "searchText",
                Column::AffiliateUrl => "affiliateUrl",
                Column::SellerId => "sellerId",
                _ => "other",
            };
            let many = |v: &[Scalar]| v.iter().map(scalar).collect::<Vec<_>>();
            let test = match test {
                Test::Null => Value::Null,
                Test::Equals(s) => scalar(s),
                Test::In(v) => json!({ "in": many(v) }),
                Test::NotIn(v) => json!({ "notIn": many(v) }),
                Test::Contains {
                    text,
                    any_case: false,
                } => json!({ "contains": text }),
                other => json!(format!("{other:?}")),
            };
            json!({ name: test })
        }
    }
}

async fn read(response: Response) -> (u16, Option<String>, Option<String>, String) {
    let header = |name| {
        let value = response.headers().get(name);
        value.and_then(|v| v.to_str().ok()).map(str::to_owned)
    };
    let status = response.status().as_u16();
    let (kind, cache) = (header(header::CONTENT_TYPE), header(header::CACHE_CONTROL));
    let body = to_bytes(response.into_body(), usize::MAX).await;
    let body = String::from_utf8_lossy(&body.unwrap_or_default()).into_owned();
    (status, kind, cache, body)
}

fn cookie(values: &[&[u8]]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for value in values {
        if let Ok(value) = HeaderValue::from_bytes(value) {
            headers.append(header::COOKIE, value);
        }
    }
    headers
}

#[tokio::test]
async fn answers_and_asks_as_the_typescript_does() {
    let (mut cases, mut nul) = (0, 0);
    for line in RECORDED.iter().flat_map(|part| part.lines()) {
        let want: Value = serde_json::from_str(line).unwrap_or_default();
        if want["q"].as_str().is_some_and(|q| q.contains("%00")) {
            // Decision 27, tested below: Postgres refuses the NUL.
            nul += 1;
            continue;
        }
        let fake = Fake {
            refused: want["ok"] == false,
            ..Fake::default()
        };
        // The script's header is the string as JavaScript holds it: a byte a character.
        let sent: Option<Vec<u8>> = want["cookie"]
            .as_str()
            .map(|c| c.chars().map(|c| c as u8).collect());
        let headers = cookie(&sent.as_deref().into_iter().collect::<Vec<_>>());
        // As the server gets a query: the TypeScript's URL parser has percent-encoded what is not plain.
        let query = want["q"].as_str();
        let (status, kind, cache, body) =
            read(serve(&fake, "203.0.113.7", query, &headers).await).await;
        assert_eq!(json!(status), want["status"], "{line}");
        assert_eq!(json!(kind), want["type"], "{line}");
        assert_eq!(json!(cache), want["cache"], "{line}");
        assert_eq!(json!(body), want["body"], "{line}");
        let asked = fake.asked.into_inner().unwrap_or_default();
        for key in ["base", "lang"] {
            let got = asked.get(key).cloned().unwrap_or_default();
            let got = if key == "base" && !got.is_null() {
                // `{ verified: true, status: 'active' }` is one object there and two tests here.
                assert_eq!(
                    got,
                    json!({ "AND": [{ "verified": true }, { "status": "active" }] })
                );
                json!({ "verified": true, "status": "active" })
            } else {
                got
            };
            assert_eq!(got, want[key], "{key}: {line}");
        }
        let got = asked.get("diverse").cloned().unwrap_or_default();
        assert_eq!(got, want["diverse"], "diverse: {line}");
        if want["ok"] == true {
            assert_eq!(
                want["limit"],
                json!([LIMIT_NAME, "203.0.113.7", PER_MINUTE, "1 m"])
            );
        }
        cases += 1;
    }
    assert_eq!((cases, nul), (156, 2));
}

/// Decision 27: no row holds a NUL, so such an item matches nothing; it still counts as a signal and as one of the six.
#[tokio::test]
async fn an_item_with_a_nul_matches_nothing() {
    let none = r#"{"listings":[],"personalized":true}"#;
    for query in [
        "cats=%00",
        "brands=a%00b",
        "terms=a%00",
        "cats=%00&brands=%00&terms=%00%00",
    ] {
        let fake = Fake::default();
        let response = serve(&fake, "ip", Some(query), &HeaderMap::new()).await;
        let (status, kind, cache, body) = read(response).await;
        assert_eq!((status, body.as_str()), (200, none), "{query}");
        assert_eq!(kind.as_deref(), Some("application/json;charset=utf-8"));
        assert_eq!(cache.as_deref(), Some("private, max-age=30"));
        let asked = fake.asked.into_inner().unwrap_or_default();
        assert!(!asked.contains_key("diverse"), "{query}");
    }
    // The other items are asked for as if the one with the NUL were not there.
    for (query, clean) in [
        ("cats=a,%00,b", "cats=a,b"),
        ("brands=%00&cats=a", "cats=a"),
        ("terms=honda,a%00&brands=b%00,c", "terms=honda&brands=c"),
        ("cats=1,2,3,4,5,%00,7", "cats=1,2,3,4,5"),
    ] {
        let mut asked = Vec::new();
        for query in [query, clean] {
            let fake = Fake::default();
            serve(&fake, "ip", Some(query), &HeaderMap::new()).await;
            let mut notes = fake.asked.into_inner().unwrap_or_default();
            asked.push(notes.remove("diverse"));
        }
        assert!(asked[0].is_some(), "{query}");
        assert_eq!(asked[0], asked[1], "{query}");
    }
    // A single NUL is too short for a term, so it is no signal: Trending.
    let fake = Fake::default();
    let response = serve(&fake, "ip", Some("terms=%00"), &HeaderMap::new()).await;
    let (status, _, _, body) = read(response).await;
    assert_eq!(status, 200);
    assert!(body.ends_with(r#""personalized":false}"#), "{body}");
}

#[tokio::test]
async fn a_failed_read_is_an_empty_500() {
    let fake = Fake {
        fails: true,
        ..Fake::default()
    };
    let response = serve(&fake, "ip", Some("cats=a"), &HeaderMap::new()).await;
    let (status, _, cache, body) = read(response).await;
    assert_eq!((status, cache, body), (500, None, String::new()));
}

#[test]
fn several_cookie_headers_are_one() {
    let headers = cookie(&[b"lang=ko", b"a=1", b"lang=vi"]);
    assert_eq!(lang_cookie(&headers).as_deref(), Some("vi"));
    // A byte above 0x7F is a latin-1 letter.
    assert_eq!(lang_cookie(&cookie(&[b"lang=\xe9"])).as_deref(), Some("é"));
}
