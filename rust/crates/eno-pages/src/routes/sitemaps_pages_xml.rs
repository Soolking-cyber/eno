//! `src/app/sitemaps/pages.xml/route.ts`; unit `area:page-sitemaps#1`, note `area-page-sitemaps-1.md`.
//!
//! The answer comes from the copy kept in [`crate::sitemaps_vi_xml_build`]; nothing of the request is read.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::State, response::Response};
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};

use crate::sitemaps_vi_xml_build::Sitemaps;

pub fn routes() -> Router<Cx> {
    Router::new().route("/sitemaps/pages.xml", only_get(get))
}

async fn get(State(cx): State<Cx>) -> Response {
    match Sitemaps::of(&cx) {
        Ok(sitemaps) => sitemaps.pages.answer().await,
        Err(error) => {
            tracing::error!(%error, "Failed to generate sitemaps/pages.xml");
            bare_500()
        }
    }
}
