//! `POST /api/search/understand` (`src/app/api/search/understand/route.ts`): what a signed-out visitor told the mascot, as the
//! results page to open. Plain rules, no AI. A POST although it only reads: a sentence somebody said belongs in no address. It
//! is not kept, nor logged here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::lang_pinned::{VI_PILOT, live_folder_of};
use eno_core::cx::Cx;
use eno_db::Window;
use eno_guard::{ApiError, ClientIp, Json, code, exports, rate_key_for_ip, read_json_within};
use futures_util::future::join_all;
use js_compat::text::{trim, utf16_len};
use serde_json::{Value, json};

use crate::{
    converse::{self, Answer, Counts, HREF_MAX, Look, QUESTIONS, Question, Talk},
    page_state::{PageOpts, PageReader},
    shelf_names::ShelfNames,
    understand::{Names, SENTENCE_MAX, understand_search},
};

const PATH: &str = "/api/search/understand";
const BODY_MAX: usize = 4_096;
const PICK_MAX: usize = 80;
const LANG_MAX: usize = 12;
/// The names are a help, never a wait.
const NAMES_WAIT: Duration = Duration::from_millis(400);

/// `pages` is the process's reader for visitors without an account.
pub fn routes(pages: PageReader) -> Router<Cx> {
    let names = ShelfNames::default();
    let post =
        async move |State(cx): State<Cx>, Extension(ip): Extension<ClientIp>, request: Request| {
            answered(cx, &pages, &names, &ip.0, request).await
        };
    Router::new().route(PATH, exports().post(post).done())
}

#[derive(Debug, PartialEq)]
struct Body {
    text: Option<String>,
    pick: Option<String>,
    talk: Option<Talk>,
    lang: Option<String>,
}

/// A key that may be absent, and if it is there must pass `read`: `null` does not.
fn optional<T>(v: Option<&Value>, read: impl FnOnce(&Value) -> Option<T>) -> Result<Option<T>, ()> {
    v.map(|v| read(v).ok_or(())).transpose()
}

fn question(v: &Value) -> Option<Question> {
    v.is_string()
        .then(|| serde_json::from_value(v.clone()).ok())
        .flatten()
}

fn talk_of(v: &Value) -> Option<Talk> {
    let v = v.as_object()?;
    let href = optional(v.get("href"), |h| {
        h.as_str()
            .filter(|h| utf16_len(h) <= HREF_MAX)
            .map(str::to_owned)
    })
    .ok()?;
    let asked = optional(v.get("asked"), |a| {
        let a = a.as_array().filter(|a| a.len() <= QUESTIONS)?;
        a.iter().map(question).collect::<Option<Vec<_>>>()
    })
    .ok()?;
    let asking = optional(v.get("asking"), |q| match q {
        Value::Null => Some(None),
        q => question(q).map(Some),
    })
    .ok()?;
    Some(Talk {
        href,
        asked,
        asking,
    })
}

/// The zod schema of the route.
fn body_of(v: &Value) -> Option<Body> {
    let v = v.as_object()?;
    let within = |s: &str, max: usize| !s.is_empty() && utf16_len(s) <= max;
    let text = optional(v.get("text"), |t| {
        let t = trim(t.as_str()?);
        within(t, SENTENCE_MAX).then(|| t.to_owned())
    })
    .ok()?;
    let pick = optional(v.get("pick"), |p| {
        p.as_str()
            .filter(|p| within(p, PICK_MAX))
            .map(str::to_owned)
    })
    .ok()?;
    let talk = optional(v.get("talk"), talk_of).ok()?;
    let lang = optional(v.get("lang"), |l| {
        l.as_str()
            .filter(|l| utf16_len(l) <= LANG_MAX)
            .map(str::to_owned)
    })
    .ok()?;
    let ok = match talk {
        Some(_) => text.is_none() != pick.is_none(),
        None => text.is_some() && pick.is_none(),
    };
    ok.then_some(Body {
        text,
        pick,
        talk,
        lang,
    })
}

/// The site's own names of the shelves in a language that has a folder of its own.
async fn names_in(cx: &Cx, kept: &ShelfNames, lang: &str) -> Arc<Names> {
    let Some(folder) = live_folder_of(lang, &VI_PILOT) else {
        return Arc::default();
    };
    let names = kept.of(&cx.db, folder.language().as_str());
    let names = tokio::time::timeout(NAMES_WAIT, names).await;
    names.ok().flatten().unwrap_or_default()
}

struct Pages<'a> {
    pages: &'a PageReader,
    lang: &'a str,
}

impl Look for Pages<'_> {
    async fn total(&self, href: String) -> Option<i64> {
        let opts = PageOpts {
            lang: self.lang,
            timeout_ms: None,
            cards: Some(1),
            rate_max: None,
            hidden: &[],
        };
        self.pages.page_state_for(&href, opts).await.total
    }

    async fn counts(&self, href: String, prices: bool) -> Option<Counts> {
        self.pages.view_counts(&href, self.lang, prices).await
    }
}

async fn answered(
    cx: Cx,
    pages: &PageReader,
    names: &ShelfNames,
    ip: &str,
    request: Request,
) -> Response {
    let value = match read_json_within(request, BODY_MAX).await {
        Ok(value) => value,
        Err(fault) => return fault.or(code!("bad_request")).into_response(),
    };
    let Some(body) = body_of(&value) else {
        return ApiError::bad_request().into_response();
    };
    // By network (an IPv6 /64), not by the whole address.
    let key = rate_key_for_ip(ip);
    let limit = cx
        .db
        .rate_limit("search-understand", &key, 20, Window::minutes(1));
    if !limit.await.success {
        return ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS).into_response();
    }
    let lang = body.lang.as_deref().unwrap_or("en");
    let names = names_in(&cx, names, lang).await;
    let answer = step_of(pages, &names, &body, lang).await;
    let private = HeaderValue::from_static("private, no-store");
    ([(header::CACHE_CONTROL, private)], answer).into_response()
}

async fn step_of(pages: &PageReader, names: &Names, body: &Body, lang: &str) -> Response {
    let look = Pages { pages, lang };
    if let Some(talk) = &body.talk {
        let answer = match (&body.pick, &body.text) {
            (Some(pick), _) => Answer::Pick(pick),
            (None, text) => Answer::Text(text.as_deref().unwrap_or_default()),
        };
        return Json(converse::converse(talk, answer, lang, names, &look).await).into_response();
    }
    let text = body.text.as_deref().unwrap_or_default();
    let Some(found) = understand_search(text, lang, names) else {
        return Json(json!({ "href": null })).into_response();
    };
    let total = look.total(found.href.clone()).await;
    let mut wider = Value::Null;
    if total == Some(0) {
        let counts = join_all(found.wider.iter().map(|v| look.total(v.href.clone()))).await;
        let some = found.wider.iter().zip(counts).find_map(|(v, n)| {
            let n = n.filter(|n| *n > 0)?;
            Some(json!({ "href": v.href, "said": v.said, "total": n }))
        });
        wider = some.unwrap_or(Value::Null);
    }
    Json(json!({ "href": found.href, "said": found.said, "total": total, "wider": wider }))
        .into_response()
}

#[cfg(test)]
#[path = "search_understand_tests.rs"]
mod tests;
