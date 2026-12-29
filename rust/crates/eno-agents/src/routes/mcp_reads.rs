//! The tools that this server answers while Next has the rest: the search tools, and what a shop reads of itself. No ad tool, no
//! docs tool and nothing that saves is run here; the service hands those calls on before they reach this place.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::{Cx, Error};
use eno_oauth::auth::ApiAuth;
use serde_json::{Map, Value};

use super::{
    Public, PublicFailure, ToolInfo, Tools,
    live::{Args, call_public, find_tool, parse, parse_public, public_kind},
};
use crate::{
    mcp_all_tools::all_tool_descriptors,
    mcp_apps::{UiCfg, ui_resource_list, ui_resource_read},
    mcp_search_tools::SearchDeps,
    mcp_tool_types::{ToolAnswer, ToolFailure},
    mcp_tools,
};

/// The search tools, which need no credential.
pub const PUBLIC_READS: [&str; 3] = ["get_listing_details", "list_categories", "search_listings"];

/// What a shop reads of itself with its key.
pub const SHOP_READS: [&str; 6] = [
    "analytics_listings",
    "analytics_summary",
    "get_listing",
    "get_shop",
    "list_listings",
    "list_webhooks",
];

/// [`Tools`] with every name known and only the reads run.
#[derive(Clone)]
pub(crate) struct Reads(pub SearchDeps);

impl Tools for Reads {
    type Args = Args;

    fn descriptors(&self) -> Vec<Value> {
        all_tool_descriptors().into_iter().cloned().collect()
    }

    fn ui_list(&self, cx: &Cx, _: &str, uris: &[&str]) -> Vec<Value> {
        ui_resource_list(&UiCfg::from_config(&cx.config), uris)
    }

    fn ui_read(&self, cx: &Cx, _: &str, uri: Option<&Value>, uris: &[&str]) -> Option<Value> {
        ui_resource_read(&UiCfg::from_config(&cx.config), uri, uris)
    }

    fn public(&self, name: &str) -> Option<Public> {
        public_kind(name)
    }

    fn parse_public(&self, name: &str, arguments: &Value) -> Result<Args, String> {
        parse_public(name, arguments)
    }

    async fn call_public(
        &self,
        cx: &Cx,
        issuer: &str,
        visitor: &str,
        args: Args,
    ) -> Result<Value, PublicFailure> {
        match args {
            Args::Search(..) => call_public(&self.0, cx, issuer, visitor, args).await,
            _ => Err(PublicFailure::Internal(NOT_HERE.to_owned())),
        }
    }

    fn find(&self, name: &str) -> Option<ToolInfo> {
        find_tool(name)
    }

    fn parse(&self, name: &str, arguments: Value) -> Result<Args, String> {
        parse(name, arguments)
    }

    async fn call(
        &self,
        cx: &Cx,
        auth: &ApiAuth,
        args: Args,
        _: Option<&Map<String, Value>>,
    ) -> Result<ToolAnswer, ToolFailure> {
        match args {
            Args::Shop(args) if SHOP_READS.contains(&args.name()) => {
                mcp_tools::call(cx, auth, args).await.map(ToolAnswer::Plain)
            }
            _ => Err(ToolFailure::Internal(Error::Other(NOT_HERE.to_owned()))),
        }
    }
}

const NOT_HERE: &str = "a tool that Next answers";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// By the tools' own word, which partners read too: nothing that saves stands in the two lists.
    #[test]
    fn only_tools_that_read_are_run() {
        let listed = all_tool_descriptors();
        for name in PUBLIC_READS.iter().chain(&SHOP_READS) {
            let tool = listed.iter().find(|tool| tool["name"] == *name).unwrap();
            assert_eq!(tool["annotations"]["readOnlyHint"], true, "{name}");
        }
        let public = |name: &&str| public_kind(name) == Some(Public::Search);
        assert!(PUBLIC_READS.iter().all(public));
        assert!(
            SHOP_READS
                .iter()
                .all(|name| mcp_tools::shop_tool(name).is_some())
        );
    }
}
