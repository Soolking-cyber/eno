//! `src/lib/ucp/agent.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.

use crate::ucp_catalog::UcpRequestError;
use axum::http::HeaderMap;
use eno_core::cx::Cx;
use eno_core::cx::Error;

pub fn platform_profile_url(raw: &str) -> Option<String> {
    todo!()
}

pub fn agent_profile_url(header: Option<&str>) -> Option<String> {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentCheck {
    Ok {
        profile: String,
    },
    Refused {
        code: &'static str,
        content: String,
        status: u16,
    },
    RateLimited {
        content: String,
        reset_sec: i32,
    },
}

pub async fn check_agent(cx: &Cx, headers: &HeaderMap, ip: &str) -> AgentCheck {
    todo!()
}

pub async fn check_profile(cx: &Cx, url: Option<&str>, ip: &str) -> AgentCheck {
    todo!()
}

#[derive(Debug)]
pub enum CatalogError {
    Request(UcpRequestError),
    Internal(Error),
}

pub const CHECKOUT_VERSION: &str = "2026-08-25";

pub const UCP_CHECKOUT: &str = "dev.ucp.shopping.checkout";
