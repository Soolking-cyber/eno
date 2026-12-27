//! `src/app/api/native/promo-slides/route.ts`; unit `area:native#1`, note `area-native-1.md`.
//!
//! The home banner for the apps: the slides that are pictures, with the cut for phones. The same answer for everybody.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::promo_slides::{PROMO_SLIDES, PromoSlide};
use eno_guard::{Json, only_get};
use serde::Serialize;

#[derive(Serialize)]
struct Slides<'a> {
    slides: Vec<Slide<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Slide<'a> {
    key: &'a str,
    image: &'a str,
    href: &'a str,
    alt: &'a str,
    alt_vi: &'a str,
    partner: Option<&'a str>,
}

pub fn routes() -> Router {
    let get = async || answer(&PROMO_SLIDES);
    Router::new().route("/api/native/promo-slides", only_get(get))
}

/// A slide without a picture is left out: the apps have nothing to draw it with.
fn answer(slides: &[PromoSlide]) -> Response {
    let pictures = slides.iter().filter_map(|slide| {
        let art = slide.art.as_ref().filter(|art| !art.mobile.is_empty())?;
        Some(Slide {
            key: &slide.key,
            image: &art.mobile,
            href: &slide.href,
            alt: &art.alt,
            alt_vi: &art.alt_vi,
            partner: art.partner.as_deref(),
        })
    });
    let slides = pictures.collect();
    let cache = [(header::CACHE_CONTROL, "public, max-age=600, s-maxage=600")];
    (cache, Json(Slides { slides })).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
    };
    use serde::Deserialize;
    use tower::ServiceExt;

    use super::*;

    #[derive(Debug, PartialEq, Deserialize)]
    struct Answer {
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

    #[derive(Deserialize)]
    struct Case {
        slides: Vec<PromoSlide>,
        #[serde(flatten)]
        answer: Answer,
    }

    async fn read(response: Response) -> Answer {
        let status = response.status().as_u16();
        let headers = response.headers().iter();
        // The router adds the length; the handler is asked about the rest.
        let headers = headers
            .filter(|(name, _)| *name != "content-length")
            .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
            .collect();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        Answer {
            status,
            headers,
            body,
        }
    }

    async fn ask(method: Method, uri: &str) -> Answer {
        let request = Request::builder().method(method).uri(uri);
        let request = request.body(Body::empty()).unwrap();
        read(routes().oneshot(request).await.unwrap()).await
    }

    /// Slides of every shape, and what the TypeScript `GET` made of them (`w/area-native-1/oracle/x.ts`).
    #[tokio::test]
    async fn slides_are_answered_as_in_typescript() {
        let lines = include_str!("../../tests/fixtures/area-native-1-promo.jsonl").lines();
        let cases: Vec<Case> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(cases.len(), 3);
        for case in cases {
            assert_eq!(read(answer(&case.slides)).await, case.answer);
        }
    }

    #[tokio::test]
    async fn the_route_serves_the_contract_and_reads_nothing() {
        let expected = read(answer(&PROMO_SLIDES)).await;
        assert!(expected.body.len() > 100);
        let uri = "/api/native/promo-slides";
        for query in ["", "?lang=vi", "?%ZZ"] {
            let asked = format!("{uri}{query}");
            assert_eq!(ask(Method::GET, &asked).await, expected);
        }
        let head = ask(Method::HEAD, uri).await;
        assert_eq!((head.status, head.body.as_str()), (200, ""));
        assert_eq!(
            head.headers["cache-control"],
            expected.headers["cache-control"]
        );
        let options = ask(Method::OPTIONS, uri).await;
        assert_eq!(options.status, 204);
        assert_eq!(options.headers["allow"], "GET, HEAD, OPTIONS");
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let refused = ask(method, uri).await;
            assert_eq!((refused.status, refused.body.as_str()), (405, ""));
        }
    }
}
