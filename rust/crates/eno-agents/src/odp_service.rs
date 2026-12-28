//! `src/lib/odp/service.ts`; unit `area:odp#1`, note `area-odp-1.md`.

use axum::http::StatusCode;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use js_compat::url::Query;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ServiceDocument {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Offering {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct OfferingPage {}

#[derive(Clone, Debug)]
pub struct InvalidParam {
    pub r#in: &'static str,
    pub name: &'static str,
    pub reason: &'static str,
}

#[derive(Debug)]
pub enum OdpFail {
    Problem {
        status: StatusCode,
        code: &'static str,
        title: String,
        invalid: Option<InvalidParam>,
    },
    Internal(Error),
}

pub fn read_query(raw: Option<&str>) -> Result<Query, OdpFail> {
    todo!()
}

pub fn decode_cursor(c: Option<&str>) -> Result<u32, OdpFail> {
    todo!()
}

pub fn encode_cursor(offset: u32) -> String {
    todo!()
}

pub async fn list_offerings(cx: &Cx, raw_query: &str) -> Result<OfferingPage, OdpFail> {
    todo!()
}

pub async fn get_offering(cx: &Cx, id: &str) -> Result<Option<Offering>, OdpFail> {
    todo!()
}

pub fn service_document(origin: &str) -> &ServiceDocument {
    todo!()
}
