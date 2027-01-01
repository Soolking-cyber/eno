//! `src/app/api/seller/identity/documents/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! One photo for the identity check: the document, or the face of the person who holds it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, BodyFault, Limit, code, exports};
use eno_trust::{
    identity_challenge::has_live_challenge,
    kyc_image::{KYC_MAX_INTAKE_BYTES, KycImageError, KycImageKind},
    kyc_store::{StoredKycImage, store_kyc_image},
    storage_tombstones::TombstoneReason,
    visa_image_normalization::Pixels,
};
use serde_json::json;
use uuid::Uuid;

use super::seller::{Door, Refusal, invalid_body, large_body, tombstone, try_again, unkept};

const PATH: &str = "/api/seller/identity/documents";
const LIMIT: Limit = Limit {
    bucket: "identity-documents",
    max: 30,
    window_sec: 3600,
    strict: true,
};
/// With the hour every tombstone waits this makes a day, so that nobody loses a photo while they still fill in the form.
const GRACE_MS: i64 = 23 * 3_600_000;

/// `pixels`: the photo process, `eno_photos::Photos`.
pub fn routes(pixels: impl Pixels + Send + 'static) -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let pixels = Arc::new(pixels);
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let take = |me, request| take(own, pixels, me, request);
        door.person(&cx, Some(&LIMIT), request, take).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn take(
    cx: Cx,
    pixels: Arc<impl Pixels + Send + 'static>,
    me: Uuid,
    request: Request,
) -> Result<Response, Refusal> {
    // ⛔ First, before a byte is read: only who has affirmed the declaration has a challenge, and consent comes before collection.
    if !has_live_challenge(&cx.db, me, DbTime::now()).await? {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    let query = request.uri().query().unwrap_or_default();
    let mut query = url::form_urlencoded::parse(query.as_bytes());
    let kind = query.find(|(name, _)| name == "kind");
    let kind = kind.and_then(|(_, kind)| KycImageKind::parse(&kind));
    let kind = kind.ok_or_else(invalid_body)?;
    let too_large = ApiError::new(code!("file_too_large"), StatusCode::PAYLOAD_TOO_LARGE);
    let (photo, taken) = large_body(me, request, KYC_MAX_INTAKE_BYTES).await?;
    let photo = match photo {
        Ok(photo) if !photo.is_empty() => photo,
        Ok(_) | Err(BodyFault::TooLarge) => return Err(too_large.into()),
        Err(_) => return Err(invalid_body()),
    };
    // It goes on if the visitor leaves: a stored photo must not stay without its note for the sweep.
    let db = cx.db.clone();
    let stored = db
        .run_to_end(async move {
            // Declared before the photo, so let go after it.
            let _taken = taken;
            let photo = photo;
            eno_photos::for_one_request(store(&cx, &*pixels, me, kind, &photo)).await
        })
        .await?;
    told(stored)
}

fn told(stored: Result<Option<StoredKycImage>, KycImageError>) -> Result<Response, Refusal> {
    match stored {
        // The path and never a link: the bucket is private.
        Ok(Some(photo)) => Ok(unkept(
            StatusCode::CREATED,
            json!({ "path": photo.path, "width": photo.width, "height": photo.height, "sha256": photo.sha256 }),
        )),
        // The storage, or the photo process: try again.
        Ok(None) | Err(KycImageError::Unavailable(_)) => Err(try_again()),
        Err(refused) => Err(retake(&refused).into()),
    }
}

async fn store(
    cx: &Cx,
    pixels: &impl Pixels,
    me: Uuid,
    kind: KycImageKind,
    photo: &Bytes,
) -> Result<Result<Option<StoredKycImage>, KycImageError>, Error> {
    let storage = cx.storage.as_ref();
    let storage = storage.ok_or_else(|| Error::Other("no login for files".to_owned()))?;
    let stored = store_kyc_image(pixels, storage, me, kind, photo).await;
    if let Ok(Some(photo)) = &stored {
        // The case that names the photo is filed two steps later. Whoever stops before that leaves this note, and the sweep takes the photo.
        let now = DbTime::now();
        let from = DbTime::from_millis(now.millis() + GRACE_MS).unwrap_or(now);
        let noted = tombstone(cx, &photo.path, TombstoneReason::KycCaptureIntent, from).await;
        // Our trouble, not the seller's: the upload stands.
        if let Err(error) = noted {
            tracing::error!(op = "kyc.capture-intent", %error, "a photo without its tombstone");
        }
    }
    Ok(stored)
}

/// What the seller must do better. Anything else the photo process says is no use to them.
fn retake(error: &KycImageError) -> ApiError {
    let code = match error.message() {
        "image_size_invalid" => code!("image_size_invalid"),
        "image_decode_failed" => code!("image_decode_failed"),
        "image_dimensions_invalid" => code!("image_dimensions_invalid"),
        "image_too_small_to_review" => code!("image_too_small_to_review"),
        "image_official_limit_failed" => code!("image_official_limit_failed"),
        _ => code!("invalid_body"),
    };
    ApiError::new(code, StatusCode::UNPROCESSABLE_ENTITY)
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::*;

    /// Whoever sent a good photo is not told to take another.
    #[test]
    fn without_the_photo_process_the_answer_is_try_again() {
        let status = |error| match told(Err(error)) {
            Err(Refusal::Code(error)) => Some(error.into_response().status()),
            Ok(_) | Err(Refusal::ToNext | Refusal::Fault(_)) => None,
        };
        let gone = KycImageError::Unavailable("no free place".to_owned());
        assert_eq!(status(gone), Some(StatusCode::SERVICE_UNAVAILABLE));
        let bad = KycImageError::Refused("image_decode_failed");
        assert_eq!(status(bad), Some(StatusCode::UNPROCESSABLE_ENTITY));
    }
}
