//! `src/app/api/classroom/seats/[id]/qr/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The QR code of a seat's invitation, for its teacher, while nobody has taken it. One that has run out still gets its picture; the join
//! refuses it.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::qr_svg::qr_svg;
use eno_core::cx::Cx;
use eno_guard::{code, only_get};

use super::{
    me::{Asked, Door, Refusal, never_kept, not_found},
    seats_id::own_seat,
};
use crate::{
    guards::{Open, require_teacher},
    host::classroom_address,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/seats/{id}/qr");
    let get = door.profile(None, draw);
    Router::new().route(door.path, only_get(get))
}

async fn draw(mut asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let id = asked.param().await;
    let seat = own_seat(&asked.cx.db, id, &teacher.id).await?;
    let unknown = not_found(code!("seat_not_found"));
    let invited = seat.status == "invited";
    let code = seat.invite_code.filter(|code| invited && !code.is_empty());
    let code = code.ok_or(unknown)?;
    let address = classroom_address(asked.cx.config.get("NEXT_PUBLIC_APP_URL"));
    let link = format!("{address}/join/{code}");
    let picture = qr_svg(&link, Some(176), Some("Invite QR code"), false).ok_or(unknown)?;
    let head = [
        (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok(never_kept((head, picture).into_response()))
}
