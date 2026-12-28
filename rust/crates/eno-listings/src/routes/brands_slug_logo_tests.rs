//! `fixtures/area-brands-1-logo.jsonl`: what the TypeScript GET handed to `sharp` for a brand's columns and a query (`oracle/logo.ts`);
//! `null` is a 404.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex, PoisonError};

use axum::body::to_bytes;
use futures_util::FutureExt;
use serde_json::Value;

use super::*;
use crate::routes::brands::tests::{ONE_AT_A_TIME, empty_database};

const FIXTURE: &str = include_str!("../../tests/fixtures/area-brands-1-logo.jsonl");

/// Every logo of a brand's own, and what no logo is made of.
#[test]
fn draws_own_logos_as_typescript() {
    draws(|case| case["icon"].is_null(), 100);
}

#[test]
#[ignore = "waits for the drawings of eno_base::brand_icons::icon_path_for_slug"]
fn draws_as_typescript() {
    draws(|_| true, 200);
}

fn draws(wanted: impl Fn(&Value) -> bool, at_least: usize) {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for line in FIXTURE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if !wanted(&case) {
            continue;
        }
        let q = case["q"].as_str().unwrap();
        let got = drawing(case["icon"].as_str(), case["logo"].as_str(), Some(q));
        let got = serde_json::to_value(got).unwrap();
        if got != case["out"] {
            wrong.push(format!("{line}\n  got {got}"));
        }
        cases += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(cases > at_least, "{cases}");
}

/// Keeps what it was asked to draw. A side of 7 fails, as sharp can.
#[derive(Default)]
struct Drawn(Mutex<Vec<(String, u32)>>);

impl LogoRenderer for Drawn {
    fn png(&self, svg: String, side: u32) -> BoxFuture<'_, Option<Vec<u8>>> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.push((svg, side));
        async move { (side != 7).then(|| b"png".to_vec()) }.boxed()
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_reads_any_status_and_answers_bare() {
    let _one = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = empty_database().await;
    sqlx::query(
        r#"INSERT INTO "Brand" (id, slug, name, normalized, status, "logoPath") VALUES ('1', 'shy', 'Shy', 'shy', 'hidden', 'M0 0h1z')"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();

    let drawn = Drawn::default();
    for (slug, query, status, cache) in [
        ("shy", "w=40&c=ff0000", 200, Some(CACHE)),
        ("shy", "w=7", 404, None),
        ("shy", "w=-1", 404, None),
        ("SHY", "", 404, None),
        ("none", "", 404, None),
        ("a\0", "", 500, None),
    ] {
        let response = answer(&db, &drawn, slug, Some(query.to_owned())).await;
        assert_eq!(response.status().as_u16(), status, "{slug} {query}");
        let header = |name: &str| {
            let value = response.headers().get(name);
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        assert_eq!(header("cache-control").as_deref(), cache, "{slug} {query}");
        let kind = (status == 200).then_some("image/png");
        assert_eq!(header("content-type").as_deref(), kind, "{slug} {query}");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&body[..], if status == 200 { &b"png"[..] } else { b"" });
    }
    let asked = drawn.0.lock().unwrap_or_else(PoisonError::into_inner);
    let sides: Vec<u32> = asked.iter().map(|(_, side)| *side).collect();
    assert_eq!(sides, [40, 7]);
    assert!(
        asked[0]
            .0
            .contains(r##"<path fill="#ff0000" d="M0 0h1z"/>"##)
    );
    drop(routes(Arc::new(Drawn::default())));
}
