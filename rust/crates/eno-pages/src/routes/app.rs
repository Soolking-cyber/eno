//! `src/app/app/route.ts`; unit `area:page-app#1`, note `area-page-app-1.md`.
//!
//! `/app` sends a phone to its own store and shows every other device a page with both. Nothing of it may be kept by a shared cache
//! or indexed: the answer depends on the `User-Agent`.

use std::sync::LazyLock;

use axum::{
    Router,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    app_store_links::{IOS_APP_URL, android_app_url},
    i18n_langs::match_language_tag,
};
use eno_guard::{bare_500, only_get};
use js_compat::{
    text::{is_space, to_lower_case, trim, trim_end},
    url::decode_component,
};
use serde::Deserialize;

const NOINDEX: &str = "noindex, nofollow";
const NO_STORE: &str = "private, no-store";
const ROBOTS: HeaderName = HeaderName::from_static("x-robots-tag");

/// One language of the page's `COPY` table.
#[derive(Deserialize)]
struct Copy {
    code: String,
    title: String,
    body: String,
}

struct Words {
    copy: Vec<Copy>,
    right_to_left: Vec<String>,
}

#[derive(Deserialize)]
struct Languages {
    #[serde(rename = "rightToLeft")]
    right_to_left: Vec<String>,
}

/// Both files are cut out of the TypeScript; a test reads them, so a broken one does not ship.
static WORDS: LazyLock<Words> = LazyLock::new(|| {
    let copy = include_str!("../../../../contract/app-page.json");
    let languages = include_str!("../../../../contract/languages.json");
    Words {
        copy: serde_json::from_str(copy).unwrap_or_default(),
        right_to_left: serde_json::from_str::<Languages>(languages)
            .map(|languages| languages.right_to_left)
            .unwrap_or_default(),
    }
});

/// `NEXT_PUBLIC_ANDROID_APP_URL`, read once; Next has it from its build.
pub fn routes() -> Router {
    static CONFIGURED: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var_os("NEXT_PUBLIC_ANDROID_APP_URL")
            .map(|value| value.to_string_lossy().into_owned())
    });
    group(android_app_url(CONFIGURED.as_deref()))
}

/// Apart from [`routes`] so that a test names the store address itself.
fn group(android: &'static str) -> Router {
    let get = move |headers: HeaderMap| async move {
        answer(&headers, android, |tag, known| {
            match_language_tag(Some(tag), known)
        })
    };
    Router::new().route("/app", only_get(get))
}

/// `GET`. `match_tag` is `matchLanguageTag`, a value here so that the tests of this file need nothing but its recorded answers.
fn answer(
    headers: &HeaderMap,
    android: &str,
    match_tag: impl Fn(&str, &[&'static str]) -> Option<&'static str>,
) -> Response {
    let agent = headers.get(header::USER_AGENT);
    let agent = agent.map(HeaderValue::as_bytes).unwrap_or_default();
    if has_word(agent, "android") {
        return send_to(android);
    }
    if ["iphone", "ipad", "ipod"]
        .iter()
        .any(|word| has_word(agent, word))
    {
        return send_to(IOS_APP_URL);
    }
    // TypeScript picks the language first; a redirect does not show it.
    let cookie = lang_cookie(&joined(headers, &header::COOKIE, "; "));
    let accept = joined(headers, &header::ACCEPT_LANGUAGE, ", ");
    let copy = page_lang(cookie.as_deref(), &accept, match_tag);
    copy.map_or_else(bare_500, |copy| page(copy, android))
}

/// `/word/i` for an ASCII word, on the bytes: a header that is not ASCII is still read.
fn has_word(text: &[u8], word: &str) -> bool {
    text.windows(word.len())
        .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
}

/// A header as Node gives it: every byte one character, and a repeated header joined.
fn joined(headers: &HeaderMap, name: &HeaderName, with: &str) -> String {
    let values: Vec<String> = headers
        .get_all(name)
        .iter()
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    values.join(with)
}

/// `req.cookies.get('lang')?.value` as `@edge-runtime/cookies` reads it: split on `; *`, the value percent-decoded, a value that
/// does not decode dropped, the last one wins.
fn lang_cookie(cookies: &str) -> Option<String> {
    let mut found = None;
    for (at, pair) in cookies.split(';').enumerate() {
        let pair = if at == 0 {
            pair
        } else {
            pair.trim_start_matches(' ')
        };
        match pair.split_once('=') {
            Some(("lang", value)) => found = decode_component(value).or(found),
            None if pair == "lang" => found = Some("true".to_owned()),
            _ => {}
        }
    }
    found
}

/// `pageLang`: the `lang` cookie if the page speaks it, else the best `Accept-Language` tag, else English.
fn page_lang(
    cookie: Option<&str>,
    accept_language: &str,
    match_tag: impl Fn(&str, &[&'static str]) -> Option<&'static str>,
) -> Option<&'static Copy> {
    let copy = &WORDS.copy;
    let speaks = |code: &str| copy.iter().find(|row| row.code == code);
    if let Some(row) = cookie.and_then(speaks) {
        return Some(row);
    }
    let mut ranked: Vec<(String, f64)> = accept_language
        .split(',')
        .map(|part| {
            let mut params = part.split(';');
            let tag = to_lower_case(trim(params.next().unwrap_or_default()));
            (tag, params.find_map(weight).unwrap_or(1.0))
        })
        .filter(|(tag, q)| !tag.is_empty() && *q > 0.0)
        .collect();
    // Stable, so the listed order breaks a tie.
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let known: Vec<&'static str> = copy.iter().map(|row| row.code.as_str()).collect();
    ranked
        .iter()
        .find_map(|(tag, _)| match_tag(tag, &known))
        .or(Some("en"))
        .and_then(speaks)
}

/// The weight of a parameter that is a `q` (`/^\s*q\s*=/i`); 0 where it is no weight between 0 and 1 with at most three decimals.
fn weight(param: &str) -> Option<f64> {
    let rest = param
        .trim_start_matches(is_space)
        .strip_prefix(['q', 'Q'])?;
    rest.trim_start_matches(is_space).strip_prefix('=')?;
    // `split('=')[1]`: what stands between the first and the second `=`.
    let value = trim(param.split('=').nth(1).unwrap_or_default());
    let (whole, decimals) = value.split_at_checked(1).unwrap_or((value, ""));
    let digits = match decimals.strip_prefix('.') {
        Some(digits) => Some(digits),
        None => decimals.is_empty().then_some(""),
    };
    let valid = digits.is_some_and(|digits| {
        digits.len() <= 3
            && match whole {
                "0" => digits.bytes().all(|b| b.is_ascii_digit()),
                "1" => digits.bytes().all(|b| b == b'0'),
                _ => false,
            }
    });
    Some(if valid {
        value.parse().unwrap_or(0.0)
    } else {
        0.0
    })
}

/// The description: the body without the colon it ends on, either width, and the white space behind it.
fn without_colon(body: &str) -> &str {
    trim_end(body).strip_suffix([':', '：']).unwrap_or(body)
}

fn page(copy: &Copy, android: &str) -> Response {
    let Copy { code, title, body } = copy;
    let dir = if WORDS.right_to_left.contains(code) {
        " dir=\"rtl\""
    } else {
        ""
    };
    let lead = without_colon(body);
    let html = format!(
        r#"<!doctype html><html lang="{code}"{dir}><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="{NOINDEX}"><title>{title}</title>
<meta name="description" content="{title}: {lead} (Google Play, App Store).">
<style>body{{margin:0;min-height:100dvh;display:grid;place-items:center;padding:24px;
font:400 17px/1.55 system-ui,-apple-system,sans-serif;color:#0f172a;background:#f8fafc;text-align:center}}
h1{{font-size:20px;margin:0 0 8px}}p{{margin:8px 0}}a{{color:#0e65bc;font-weight:700}}
.row{{display:flex;gap:12px;justify-content:center;flex-wrap:wrap;margin-top:16px}}
.btn{{display:inline-block;padding:10px 18px;border-radius:12px;background:#0e65bc;color:#fff;text-decoration:none}}</style></head><body><div><h1>{title}</h1>
<p>{body}</p>
<div class="row"><a class="btn" href="{android}">Google Play</a><a class="btn" href="{IOS_APP_URL}">App Store</a></div></div></body></html>"#
    );
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, NO_STORE),
        (ROBOTS, NOINDEX),
    ];
    (headers, html).into_response()
}

/// A redirect that cannot be cached for the next device. `NextResponse.redirect` writes the address as `new URL` does, and throws
/// for what is none: a 500.
fn send_to(address: &str) -> Response {
    let location = url::Url::parse(address)
        .ok()
        .and_then(|url| HeaderValue::try_from(String::from(url)).ok());
    let Some(location) = location else {
        tracing::error!("the store address is no URL");
        return bare_500();
    };
    let headers = [
        (header::LOCATION, location),
        (header::CACHE_CONTROL, HeaderValue::from_static(NO_STORE)),
        (ROBOTS, HeaderValue::from_static(NOINDEX)),
    ];
    (StatusCode::FOUND, headers).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::collections::HashMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
    };
    use tower::ServiceExt;

    use super::*;

    /// Made by `fleet` oracle `gen.ts`: what `GET` of the TypeScript answered.
    #[derive(Deserialize)]
    struct Fixture {
        links: Links,
        /// What `matchLanguageTag` said for every tag the requests below hold.
        matcher: HashMap<String, Option<String>>,
        pages: Vec<Case>,
        cases: Vec<Case>,
        env: Vec<Env>,
        bodies: Vec<String>,
    }

    #[derive(Deserialize)]
    struct Links {
        ios: String,
        android: String,
    }

    #[derive(Deserialize)]
    struct Case {
        ua: Option<String>,
        cookie: Option<String>,
        al: Option<String>,
        status: u16,
        headers: HashMap<String, String>,
        body: usize,
    }

    #[derive(Deserialize)]
    struct Env {
        value: String,
        android: Seen,
        desktop: Seen,
    }

    #[derive(Deserialize)]
    struct Seen {
        status: u16,
        location: Option<String>,
        body: String,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../../tests/fixtures/area-page-app-1.json")).unwrap()
    }

    /// The fixture's strings are latin1, as Node holds a header.
    fn latin1(text: &str) -> HeaderValue {
        let bytes: Vec<u8> = text.chars().map(|c| u8::try_from(c).unwrap()).collect();
        HeaderValue::from_bytes(&bytes).unwrap()
    }

    fn request(headers: &[(HeaderName, Option<&str>)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            if let Some(value) = value {
                map.append(name, latin1(value));
            }
        }
        map
    }

    fn recorded<'a>(
        fixture: &'a Fixture,
    ) -> impl Fn(&str, &[&'static str]) -> Option<&'static str> + 'a {
        |tag, known| {
            let code = fixture.matcher.get(tag);
            let code = code.unwrap_or_else(|| panic!("no recorded answer for {tag:?}"));
            let code = code.as_deref()?;
            known.iter().copied().find(|known| *known == code)
        }
    }

    async fn text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn every_recorded_request_gets_the_answer_of_the_typescript() {
        let fixture = fixture();
        assert_eq!(fixture.links.ios, IOS_APP_URL);
        assert_eq!(fixture.links.android, android_app_url(None));
        assert_eq!(fixture.pages.len(), WORDS.copy.len());
        for case in fixture.pages.iter().chain(&fixture.cases) {
            let headers = request(&[
                (header::USER_AGENT, case.ua.as_deref()),
                (header::COOKIE, case.cookie.as_deref()),
                (header::ACCEPT_LANGUAGE, case.al.as_deref()),
            ]);
            let what = format!("{:?} {:?} {:?}", case.ua, case.cookie, case.al);
            let got = answer(&headers, android_app_url(None), recorded(&fixture));
            assert_eq!(got.status().as_u16(), case.status, "{what}");
            let sent: HashMap<String, String> = got
                .headers()
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
                .collect();
            assert_eq!(sent, case.headers, "{what}");
            assert_eq!(text(got).await, fixture.bodies[case.body], "{what}");
        }
    }

    #[tokio::test]
    async fn a_configured_store_address_is_sent_as_next_sends_it() {
        for env in fixture().env {
            let android = android_app_url(Some(&env.value));
            for (agent, seen) in [("Android", env.android), ("x", env.desktop)] {
                let headers = request(&[(header::USER_AGENT, Some(agent))]);
                let got = answer(&headers, android, |_, _| None);
                assert_eq!(got.status().as_u16(), seen.status, "{:?}", env.value);
                let location = got.headers().get(header::LOCATION);
                let location = location.map(|value| value.to_str().unwrap().to_owned());
                assert_eq!(location, seen.location, "{:?}", env.value);
                if seen.status != 500 {
                    assert_eq!(text(got).await, seen.body, "{:?}", env.value);
                }
            }
        }
    }

    #[tokio::test]
    async fn repeated_headers_are_read_as_node_joins_them() {
        let lang = async |headers: &HeaderMap| {
            let fixture = fixture();
            let got = text(answer(
                headers,
                ANDROID,
                |tag: &str, known: &[&'static str]| {
                    let tag = fixture.matcher.get(tag)?.as_deref()?;
                    known.iter().copied().find(|known| *known == tag)
                },
            ))
            .await;
            got.split('"').nth(1).unwrap().to_owned()
        };
        const ANDROID: &str = "market://x";
        let mut headers = request(&[
            (header::COOKIE, Some("a=1")),
            (header::COOKIE, Some("lang=ja")),
        ]);
        assert_eq!(lang(&headers).await, "ja");
        headers = request(&[
            (header::ACCEPT_LANGUAGE, Some("fr;q=0.1")),
            (header::ACCEPT_LANGUAGE, Some("ja")),
        ]);
        assert_eq!(lang(&headers).await, "ja");
        // Only the first User-Agent counts.
        headers = request(&[
            (header::USER_AGENT, Some("x")),
            (header::USER_AGENT, Some("Android")),
        ]);
        assert_eq!(lang(&headers).await, "en");
    }

    #[test]
    fn the_real_matcher_answers_as_the_recorded_one() {
        let fixture = fixture();
        let known: Vec<&'static str> = WORDS.copy.iter().map(|row| row.code.as_str()).collect();
        for (tag, code) in &fixture.matcher {
            assert_eq!(
                match_language_tag(Some(tag), &known),
                code.as_deref(),
                "{tag:?}"
            );
        }
    }

    /// Through the router: the path and the methods.
    #[tokio::test]
    async fn the_route_answers_the_methods_of_next() {
        const ANDROID: &str = "https://play.google.com/store/apps/details?id=other";
        let app = group(ANDROID);
        let ask = async |method: Method, agent: &str| {
            let request = Request::builder()
                .method(method)
                .uri("/app")
                .header(header::USER_AGENT, agent)
                .body(Body::empty())
                .unwrap();
            let got = app.clone().oneshot(request).await.unwrap();
            let named = |name: HeaderName| {
                let value = got.headers().get(name);
                value.map(|value| value.to_str().unwrap().to_owned())
            };
            let (location, allow) = (named(header::LOCATION), named(header::ALLOW));
            (got.status().as_u16(), location, allow, text(got).await)
        };
        let to = |address: &str| (302, Some(address.to_owned()), None, String::new());
        assert_eq!(ask(Method::GET, "Android").await, to(ANDROID));
        assert_eq!(ask(Method::HEAD, "Android").await, to(ANDROID));
        assert_eq!(ask(Method::GET, "iPhone").await, to(IOS_APP_URL));

        let env = fixture().env;
        let desktop = env.into_iter().find(|env| env.value == ANDROID).unwrap();
        let shown = (200, None, None, desktop.desktop.body);
        assert_eq!(ask(Method::GET, "x").await, shown);
        assert_eq!(
            ask(Method::HEAD, "x").await,
            (200, None, None, String::new())
        );

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let (status, _, _, body) = ask(method, "Android").await;
            assert_eq!((status, body), (405, String::new()));
        }
        let allow = Some("GET, HEAD, OPTIONS".to_owned());
        assert_eq!(
            ask(Method::OPTIONS, "Android").await,
            (204, None, allow, String::new())
        );
    }
}
