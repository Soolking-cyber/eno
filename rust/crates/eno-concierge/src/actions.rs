//! `src/lib/concierge/actions.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.

use crate::types::ConciergeAction;
use eno_core::cx::Cx;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct ConciergePage {
    pub path: &'static str,
    pub label: &'static str,
    pub closes: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedAction {
    Browse {
        href: String,
        label: String,
        category: String,
        partial: bool,
        rate_max: Option<u32>,
    },
    Listing {
        href: String,
        label: String,
    },
    Page {
        href: String,
        label: String,
        closes: bool,
    },
}

pub fn resolve_action(
    a: &ConciergeAction,
    page: &Cx,
    lang: &str,
    listing_ids: &HashSet<String>,
) -> Option<ResolvedAction> {
    todo!()
}
