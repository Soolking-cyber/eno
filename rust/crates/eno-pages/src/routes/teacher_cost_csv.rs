//! `src/app/hcmc-teacher-cost-pay-index.csv/route.ts`: every edition of the HCMC Teacher Cost & Pay Index as one table. The editions are
//! files of rust/contract, so the download says what the page of the same release says.
#![warn(clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use eno_base::data_licence::DATA_LICENCE_URL;
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use eno_listings::{
    teacher_cost_index::{
        TEACHER_COST_INDEX_CSV_PATH, TEACHER_COST_INDEX_PATH, teacher_cost_index_csv,
    },
    teacher_cost_index_editions::{EDITIONS, ERRATA},
};

pub fn routes() -> Router<Cx> {
    Router::new().route(TEACHER_COST_INDEX_CSV_PATH, only_get(get))
}

async fn get(State(cx): State<Cx>) -> Response {
    answer(cx.config.get("NEXT_PUBLIC_APP_URL"))
}

/// Nothing of the request is read. Files that cannot be read are a 500, not an empty table.
fn answer(app_url: Option<&str>) -> Response {
    let origin = app_url.unwrap_or("https://eno.vn");
    let link = format!(
        r#"<{origin}{TEACHER_COST_INDEX_PATH}#cite>; rel="describedby", <{DATA_LICENCE_URL}>; rel="license""#
    );
    let Ok(link) = HeaderValue::from_str(&link) else {
        return bare_500();
    };
    if EDITIONS.is_empty() {
        return bare_500();
    }
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static(r#"inline; filename="hcmc-teacher-cost-pay-index.csv""#),
            ),
            // Cloudflare keeps a `.csv` by its name, and a file one release behind the page would disagree with it.
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
            (header::LINK, link),
        ],
        teacher_cost_index_csv(&EDITIONS, &ERRATA),
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    /// The headers are those the TypeScript route answered. The table is compared where it is written, in eno-listings.
    #[tokio::test]
    async fn answers_as_the_typescript_route() {
        let got = answer(None);
        assert_eq!(got.status(), 200);
        let headers: Vec<(&str, &str)> = got
            .headers()
            .iter()
            .filter(|(name, _)| *name != header::CONTENT_LENGTH)
            .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
            .collect();
        assert_eq!(
            headers,
            [
                ("content-type", "text/csv; charset=utf-8"),
                (
                    "content-disposition",
                    r#"inline; filename="hcmc-teacher-cost-pay-index.csv""#
                ),
                ("cache-control", "no-cache"),
                (
                    "link",
                    r#"<https://eno.vn/hcmc-teacher-cost-pay-index#cite>; rel="describedby", <https://creativecommons.org/licenses/by/4.0/>; rel="license""#
                ),
            ]
        );
        let body = to_bytes(got.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body, teacher_cost_index_csv(&EDITIONS, &ERRATA));
        assert!(body.starts_with(b"edition,") && body.ends_with(b"\r\n"));
    }

    #[test]
    fn an_address_that_is_no_header_is_an_error() {
        assert_eq!(answer(Some("https://eno.vn\n")).status(), 500);
    }
}
