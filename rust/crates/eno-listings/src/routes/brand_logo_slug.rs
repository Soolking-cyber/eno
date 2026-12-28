//! `src/app/api/brand-logo/[slug]/route.ts`; unit `area:brand-logo#1`, note `area-brand-logo-1.md`.
//!
//! Public: a curated brand mark as a cacheable SVG file. No ISR and no memory of its own, on purpose.

use axum::{
    Router,
    body::Body,
    extract::{Path, RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::brand_logo_url::{brand_logo_stamp, sanitize_brand_svg};
use eno_core::cx::Cx;
use eno_db::{Db, sqlx};
use eno_guard::{bare_500, only_get};
use js_compat::url::Query;
use tokio::sync::Semaphore;

/// Logos checked at once. The patterns backtrack, so they run off the request threads, a few at a time.
static CHECKS: Semaphore = Semaphore::const_new(2);

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/brand-logo/{slug}", only_get(get))
}

async fn get(
    State(cx): State<Cx>,
    Path(slug): Path<String>,
    RawQuery(query): RawQuery,
) -> Response {
    answer(&cx.db, &slug, query.as_deref()).await
}

async fn answer(db: &Db, slug: &str, query: Option<&str>) -> Response {
    // A NUL cannot be asked of Postgres. It is the ordinary "no such brand".
    if slug.contains('\0') {
        return not_found();
    }
    let row = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT "logoPath" FROM "Brand" WHERE slug = $1 LIMIT 1"#,
    )
    .bind(slug)
    .fetch_optional(db)
    .await;
    let logo = match row {
        Ok(row) => row.flatten().filter(|logo| !logo.is_empty()),
        Err(error) => {
            tracing::error!(%error, "brand-logo: the brand could not be read");
            return bare_500();
        }
    };
    match logo {
        Some(logo) => reply(logo, query).await,
        None => not_found(),
    }
}

/// `work` on a thread of its own, once there is a place. The place goes with the work, not with the request: when the visitor hangs up,
/// the work runs on and the place stays taken until it ends.
async fn in_turn<T: Send + 'static>(
    places: &'static Semaphore,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Box<dyn std::error::Error + Send + Sync>> {
    let place = places.acquire().await?;
    let done = tokio::task::spawn_blocking(move || {
        let _place = place;
        work()
    });
    Ok(done.await?)
}

/// The answer for what the brand has stored.
async fn reply(logo: String, query: Option<&str>) -> Response {
    let checked = in_turn(&CHECKS, move || {
        sanitize_brand_svg(&logo).map(|svg| svg.map(|svg| (svg, brand_logo_stamp(&logo))))
    });
    let (svg, stamp) = match checked.await {
        Ok(Ok(Some(checked))) => checked,
        Ok(Ok(None)) => return not_found(),
        Ok(Err(_)) => {
            tracing::error!("brand-logo: a numeric entity is out of range");
            return bare_500();
        }
        Err(error) => {
            tracing::error!(%error, "brand-logo: the check did not finish");
            return bare_500();
        }
    };

    // `immutable` only when the URL carries the hash of what is stored now. The first `v` counts.
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let asked = Query::parse(&format!("?{}", query.unwrap_or_default()));
    let cache = if asked.get("v") == Some(stamp.as_str()) {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            // Crawlable, not indexable.
            (header::HeaderName::from_static("x-robots-tag"), "noindex"),
        ],
        svg,
    )
        .into_response()
}

/// No Content-Type: Bun gives none to a text answer that names none, and Next adds none to a route that is not cached.
fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Body::from("Not found")).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::sync::{Arc, mpsc};

    use axum::{body::to_bytes, extract::Request, handler::Handler, routing::any_service};
    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use eno_guard::as_next_sends;
    use serde_json::{Value, json};

    use super::*;

    async fn shown(response: Response) -> Value {
        let status = response.status().as_u16();
        let header = |name: &str| {
            let value = response.headers().get(name);
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        let headers = json!({
            "content-type": header("content-type"),
            "cache-control": header("cache-control"),
            "x-content-type-options": header("x-content-type-options"),
            "x-robots-tag": header("x-robots-tag"),
        });
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        json!({ "status": status, "headers": headers, "body": std::str::from_utf8(&body).unwrap() })
    }

    /// The rows and answers of `w/area-brand-logo-1/oracle/route.ts`, which runs the TypeScript handler.
    fn cases() -> Value {
        let text = include_str!("../../tests/fixtures/area-brand-logo-1.json");
        serde_json::from_str(text).unwrap()
    }

    #[tokio::test]
    async fn a_missing_logo_is_sent_as_next_sends_it() {
        let router = as_next_sends(Router::new().route("/none", only_get(async || not_found())));
        let answer = sent(router, "GET", "/none").await;
        assert_eq!(answer.status(), 404);
        for name in ["content-type", "content-encoding"] {
            assert!(!answer.headers().contains_key(name), "{name}");
        }
        let vary = answer.headers()["vary"].to_str().unwrap();
        assert!(vary.ends_with("next-router-segment-prefetch"), "{vary}");
    }

    /// Everything after the read of the brand.
    #[tokio::test]
    async fn a_stored_logo_is_answered_as_by_typescript() {
        let cases = cases();
        let rows = cases["rows"].as_array().unwrap();
        let mut checked = 0;
        for request in cases["requests"].as_array().unwrap() {
            let row = rows.iter().find(|row| row["slug"] == request["slug"]);
            let logo = row.and_then(|row| row["logoPath"].as_str());
            let Some(logo) = logo.filter(|logo| !logo.is_empty()) else {
                assert_eq!(shown(not_found()).await, request["answer"]);
                continue;
            };
            let got = shown(reply(logo.to_owned(), request["query"].as_str()).await).await;
            assert_eq!(
                got, request["answer"],
                "{} {}",
                request["slug"], request["query"]
            );
            checked += 1;
        }
        assert!(checked > 100);
    }

    #[tokio::test]
    async fn a_check_nobody_waits_for_keeps_its_place() {
        static PLACES: Semaphore = Semaphore::const_new(2);
        let (begun, has_begun) = tokio::sync::oneshot::channel();
        let (end, may_end) = mpsc::channel::<()>();
        let work = in_turn(&PLACES, move || {
            begun.send(()).unwrap();
            let _ = may_end.recv();
        });
        // The visitor hangs up while the check runs.
        tokio::select! {
            _ = work => panic!("the check ended by itself"),
            begun = has_begun => begun.unwrap(),
        }
        assert_eq!(PLACES.available_permits(), 1);
        end.send(()).unwrap();
        // Both places are free again once it ends.
        let _both = PLACES.acquire_many(2).await.unwrap();
    }

    async fn sent(router: Router, method: &str, path: &str) -> Response {
        let request = Request::builder().method(method).uri(path);
        let request = request.header("accept-encoding", "gzip");
        let request = request.body(Body::empty()).unwrap();
        Handler::call(any_service(router), request, ()).await
    }

    /// Nobody listens at the database's address: GET and HEAD show that the handler ran by its 500.
    #[tokio::test]
    async fn the_methods_are_those_of_next() {
        let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        let cx = Cx {
            db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::default()),
        };
        let router = as_next_sends(routes()).with_state(cx);
        for (method, path, status) in [
            ("GET", "/api/brand-logo/acme", 500),
            ("HEAD", "/api/brand-logo/acme", 500),
            ("GET", "/api/brand-logo/a%00", 404),
            // A broken escape never reaches the handler.
            ("GET", "/api/brand-logo/%ff", 400),
            ("OPTIONS", "/api/brand-logo/acme", 204),
            ("POST", "/api/brand-logo/acme", 405),
            ("PUT", "/api/brand-logo/acme", 405),
            ("PATCH", "/api/brand-logo/acme", 405),
            ("DELETE", "/api/brand-logo/acme", 405),
        ] {
            let answer = sent(router.clone(), method, path).await;
            assert_eq!(answer.status().as_u16(), status, "{method} {path}");
            let allow = answer.headers().get("allow");
            let allow = allow.map(|allow| allow.to_str().unwrap());
            assert_eq!(allow, (status == 204).then_some("GET, HEAD, OPTIONS"));
            let vary = answer.headers()["vary"].to_str().unwrap();
            assert!(vary.starts_with("rsc, next-router-state-tree"), "{vary}");
        }
    }

    #[tokio::test]
    async fn a_long_logo_is_compressed() {
        let logo = format!("<svg><title>{}</title></svg>", "a".repeat(2000));
        let get = async move || reply(logo.clone(), None).await;
        let router = as_next_sends(Router::new().route("/logo", only_get(get)));
        for (method, coding) in [("GET", Some("gzip")), ("HEAD", None)] {
            let answer = sent(router.clone(), method, "/logo").await;
            assert_eq!(answer.status(), 200);
            let headers = answer.headers();
            assert_eq!(headers["content-type"], "image/svg+xml; charset=utf-8");
            assert_eq!(headers["cache-control"], "no-store");
            let vary = headers["vary"].to_str().unwrap();
            assert!(vary.ends_with(", Accept-Encoding"), "{vary}");
            let found = headers.get("content-encoding");
            assert_eq!(found.map(|found| found.to_str().unwrap()), coding);
            let body = to_bytes(answer.into_body(), 9999).await.unwrap();
            assert_eq!(body.is_empty(), method == "HEAD");
        }
    }

    /// The whole answer with the read, on a database of `bin/fleetdb`.
    #[tokio::test]
    #[ignore = "needs ENO_BRAND_LOGO_DB, the address of an empty test database"]
    async fn as_the_typescript_route_answers() {
        let url = std::env::var("ENO_BRAND_LOGO_DB").unwrap();
        assert!(url.contains("/eno_gate_u_"), "not a throwaway database");
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::open(&config).unwrap();
        let cases = cases();
        sqlx::query(r#"DELETE FROM "Brand""#)
            .execute(db.one_write())
            .await
            .unwrap();
        for row in cases["rows"].as_array().unwrap() {
            let slug = row["slug"].as_str().unwrap();
            sqlx::query(
                r#"INSERT INTO "Brand" (id, slug, name, normalized, "logoPath", status) VALUES ($1, $1, $1, $1, $2, $3)"#,
            )
            .bind(slug)
            .bind(row["logoPath"].as_str())
            .bind(row["status"].as_str().unwrap())
            .execute(db.one_write())
            .await
            .unwrap();
        }
        let requests = cases["requests"].as_array().unwrap();
        assert!(requests.len() > 100);
        for request in requests {
            let slug = request["slug"].as_str().unwrap();
            let got = shown(answer(&db, slug, request["query"].as_str()).await).await;
            assert_eq!(got, request["answer"], "{slug} {}", request["query"]);
        }
        assert_eq!(shown(answer(&db, "a\0", None).await).await["status"], 404);
    }
}
