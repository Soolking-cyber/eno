//! `src/app/api/notifications/[id]/route.ts`; unit `area:notifications#1`, note `area-notifications-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, State, rejection::PathRejection},
    http::request::Parts,
};
use eno_core::cx::Cx;
use eno_guard::exports;

use super::notifications::{Auth, Target, remove};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let delete = async move |State(cx): State<Cx>,
                             id: Result<Path<String>, PathRejection>,
                             request: Parts| {
        let id = id.ok().map(|Path(id)| id);
        remove(cx, &auth, request, Target::One(id)).await
    };
    let route = exports().delete(delete).done();
    Router::new().route("/api/notifications/{id}", route)
}
