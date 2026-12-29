//! `src/app/api/fb-import/items/[id]/publish/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! One draft, one request: the screen walks the seller's selection.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_base::phone::normalize_phone;
use eno_core::cx::Cx;
use eno_guard::{ApiError, ClientIp, Limit, code, exports, read_json_within};
use js_compat::text::trim;
use serde_json::{Map, Value, json};

use super::fb_import::{
    Door, MOST_READ, Refusal, Visit, characters, invalid_body, item_id, unkept,
};
use crate::fb_import_publish::{
    ConfirmedPlace, Live, Outside, PublishAsk, PublishResult, publish_with,
};

const PATH: &str = "/api/fb-import/items/{id}/publish";
/// Fails closed: each one fetches photos and runs moderation.
const LIMIT: Limit = Limit {
    bucket: "fb-import-publish",
    max: 120,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    routes_with(Arc::new(Live))
}

pub(super) fn routes_with(outside: Arc<dyn Outside>) -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let work = |visit, request| publish(cx.clone(), outside, visit, request);
        door.person(&cx, Some(&LIMIT), request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

/// What the seller sent, checked.
struct Sent {
    phone: String,
    name: String,
    place: ConfirmedPlace,
}

fn text_within(value: Option<&Value>, most: usize) -> Option<&str> {
    value?.as_str().filter(|text| characters(text) <= most)
}

/// `z.string().trim().min(1).max(80)`
fn place_name(value: Option<&Value>) -> Option<String> {
    let name = trim(value?.as_str()?);
    (1..=80)
        .contains(&characters(name))
        .then(|| name.to_owned())
}

/// `z.number().min(-most).max(most).nullable().optional()`. The outer `None` refuses.
#[allow(clippy::option_option)]
fn degrees(value: Option<&Value>, most: f64) -> Option<Option<f64>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_f64().filter(|n| n.abs() <= most).map(Some),
    }
}

fn read(body: &Value) -> Option<Sent> {
    let name = match body.get("contactName") {
        None => "",
        name => text_within(name, 80)?,
    };
    let phone = text_within(body.get("contactPhone"), 40)?;
    let place: &Map<String, Value> = body.get("place")?.as_object()?;
    Some(Sent {
        phone: normalize_phone(phone),
        name: trim(name).to_owned(),
        place: ConfirmedPlace {
            province: place_name(place.get("province"))?,
            ward: place_name(place.get("ward"))?,
            lat: degrees(place.get("lat"), 90.0)?,
            lng: degrees(place.get("lng"), 180.0)?,
        },
    })
}

fn answer(result: PublishResult) -> Response {
    match result {
        PublishResult::Ok { listing_id } => unkept(
            StatusCode::CREATED,
            json!({ "ok": true, "listingId": listing_id }),
        ),
        PublishResult::Refused { code, detail } => {
            let mut body = json!({ "ok": false, "code": code });
            if let Some(detail) = detail {
                body["detail"] = Value::from(detail);
            }
            unkept(StatusCode::BAD_REQUEST, body)
        }
    }
}

async fn publish(
    cx: Cx,
    outside: Arc<dyn Outside>,
    visit: Visit,
    request: Request,
) -> Result<Response, Refusal> {
    let item = item_id(&request, "/publish");
    let headers = request.headers().clone();
    let client_ip = request.extensions().get::<ClientIp>();
    let client_ip = client_ip.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string());
    let body = read_json_within(request, MOST_READ).await.ok();
    let sent = body.as_ref().and_then(read).ok_or(invalid_body())?;
    if sent.phone.bytes().filter(u8::is_ascii_digit).count() < 9 {
        return Err(ApiError::new(code!("phone_required"), StatusCode::BAD_REQUEST).into());
    }
    // An address no row can have.
    let Some(item) = item else {
        return Ok(answer(PublishResult::Refused {
            code: "not_available".to_owned(),
            detail: None,
        }));
    };
    let ask = PublishAsk {
        profile: visit.me,
        item,
        phone: sent.phone,
        name: sent.name,
        caller: visit.caller,
        headers,
        client_ip,
        place: sent.place,
    };
    let db = cx.db.clone();
    let done = db.run_to_end(async move { publish_with(&cx, &*outside, &ask).await });
    Ok(answer(done.await?))
}
