//! `src/app/api/native/widget/route.ts`; unit `area:native#1`, note `area-native-1.md`.
//!
//! The tiles of the iOS Home Screen widget, "New on eno". Public: no cookie is read. Installed widgets ask this very address.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_listings::native_surfaces::{WidgetFeed, WidgetItem, widget_feed};
use js_compat::url::Query;
use serde::Serialize;

#[derive(Serialize)]
struct Tiles<'a> {
    items: &'a [WidgetItem],
}

pub fn routes() -> Router<Cx> {
    routes_with(async |cx| widget_feed(&cx).await)
}

/// Apart from [`routes`] so that a test brings a feed of its own.
fn routes_with<F, R>(feed: F) -> Router<Cx>
where
    F: Fn(Cx) -> R + Clone + Send + Sync + 'static,
    R: Future<Output = Option<Arc<WidgetFeed>>> + Send,
{
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery| {
        answer(feed(cx).await.as_deref(), query.as_deref())
    };
    Router::new().route("/api/native/widget", only_get(get))
}

/// Without a feed 503, never kept: the widget holds on to its last tiles. An empty feed is an answer like any other.
fn answer(feed: Option<&WidgetFeed>, query: Option<&str>) -> Response {
    let Some(feed) = feed else {
        let headers = [
            (header::CACHE_CONTROL, "no-store"),
            (header::RETRY_AFTER, "60"),
        ];
        let none = Json(Tiles { items: &[] });
        return (StatusCode::SERVICE_UNAVAILABLE, headers, none).into_response();
    };
    // The `?` is put back because `URLSearchParams` drops one, and the address's own is already gone.
    let query = Query::parse(&format!("?{}", query.unwrap_or_default()));
    let items = if query.get("lang") == Some("vi") {
        &feed.vi
    } else {
        &feed.en
    };
    let cache = "public, s-maxage=600, stale-while-revalidate=60";
    ([(header::CACHE_CONTROL, cache)], Json(Tiles { items })).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(super) mod tests {
    use std::{
        collections::{BTreeMap, HashMap},
        sync::atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        body::{Body, to_bytes},
        extract::Request,
        handler::Handler,
        http::Method,
        routing::any_service,
    };
    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, PartialEq, Deserialize)]
    pub struct Answer {
        pub status: u16,
        pub headers: BTreeMap<String, String>,
        pub body: String,
    }

    pub async fn read(answer: Response) -> Answer {
        let headers = answer.headers().iter();
        let headers = headers.map(|(name, v)| (name.to_string(), v.to_str().unwrap().to_owned()));
        let (status, headers) = (answer.status().as_u16(), headers.collect());
        let body = to_bytes(answer.into_body(), 100_000).await.unwrap();
        Answer {
            status,
            headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    /// Nothing listens at its addresses.
    pub fn cx() -> Cx {
        let database = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        Cx {
            db: Db::open(&database.role_check(RoleCheck::Off)).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::default()),
        }
    }

    /// Without the body's length, which the TypeScript recording cannot have.
    pub async fn ask(routes: Router<Cx>, cx: &Cx, method: Method, uri: &str) -> Answer {
        let request: Request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .unwrap();
        let service = any_service(routes.with_state(cx.clone()));
        let mut answer = read(Handler::call(service, request, ()).await).await;
        answer.headers.remove("content-length");
        answer
    }

    #[derive(Deserialize)]
    struct Tile {
        id: String,
        title: String,
        price: String,
        image: String,
    }

    #[derive(Deserialize)]
    struct Recorded {
        en: Vec<Tile>,
        vi: Vec<Tile>,
    }

    #[derive(Deserialize)]
    struct Feeds {
        feeds: HashMap<String, Option<Recorded>>,
    }

    #[derive(Deserialize)]
    struct Case {
        feed: String,
        query: Option<String>,
        #[serde(flatten)]
        answer: Answer,
    }

    /// Each case through the route, over a feed of the recording (`w/area-native-1/oracle/x.ts`): the first line has the feeds.
    async fn compare(recording: &str) -> usize {
        let mut lines = recording.lines();
        let feeds: Feeds = serde_json::from_str(lines.next().unwrap()).unwrap();
        let items = |tiles: Vec<Tile>| {
            let tiles = tiles.into_iter().map(|t| WidgetItem {
                id: t.id,
                title: t.title,
                price: t.price,
                image: t.image,
            });
            tiles.collect()
        };
        let feeds = feeds.feeds.into_iter().map(|(name, feed)| {
            let feed = feed.map(|f| WidgetFeed {
                en: items(f.en),
                vi: items(f.vi),
            });
            (name, feed.map(Arc::new))
        });
        let feeds: HashMap<_, _> = feeds.collect();
        let cx = cx();
        let mut compared = 0;
        for line in lines {
            let case: Case = serde_json::from_str(line).unwrap();
            let feed = feeds[&case.feed].clone();
            let query = case.query.map(|q| format!("?{q}")).unwrap_or_default();
            let routes = routes_with(move |_| std::future::ready(feed.clone()));
            let uri = format!("/api/native/widget{query}");
            let got = ask(routes, &cx, Method::GET, &uri).await;
            assert_eq!(got, case.answer, "{} {query:?}", case.feed);
            compared += 1;
        }
        compared
    }

    #[tokio::test]
    async fn every_query_and_feed_as_in_typescript() {
        let recording = include_str!("../../tests/fixtures/area-native-1-widget.jsonl");
        assert_eq!(compare(recording).await, 66);
    }

    /// `ENO_NATIVE_WIDGET_CASES=<file>` with a far larger recording of the same script.
    #[tokio::test]
    #[ignore = "needs the full recording"]
    async fn the_full_recording() {
        let file = std::env::var("ENO_NATIVE_WIDGET_CASES").unwrap();
        let compared = compare(&std::fs::read_to_string(file).unwrap()).await;
        assert!(compared > 10_000, "{compared}");
    }

    #[tokio::test]
    async fn only_get_and_head_ask_for_the_feed() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let with_count = routes_with(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Some(Arc::default()))
        });
        let uri = "/api/native/widget";
        let cx = cx();
        for (method, status, body, so_far) in [
            (Method::OPTIONS, 204, "", 0),
            (Method::POST, 405, "", 0),
            (Method::PUT, 405, "", 0),
            (Method::PATCH, 405, "", 0),
            (Method::DELETE, 405, "", 0),
            (Method::HEAD, 200, "", 1),
            (Method::GET, 200, r#"{"items":[]}"#, 2),
        ] {
            let got = ask(with_count.clone(), &cx, method.clone(), uri).await;
            assert_eq!((got.status, got.body.as_str()), (status, body), "{method}");
            assert_eq!(asked.load(Ordering::SeqCst), so_far, "{method}");
        }
        let options = ask(routes(), &cx, Method::OPTIONS, uri).await;
        assert_eq!(options.headers["allow"], "GET, HEAD, OPTIONS");
    }
}
