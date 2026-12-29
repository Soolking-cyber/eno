//! The one real form of [`Tools`]: the search, docs, shop, chat and ad tools of the units that own them.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use eno_ai::import_photo_check;
use eno_core::cx::Cx;
use eno_guard::rate_key_for_ip;
use eno_oauth::auth::ApiAuth;
use eno_trust::{ai_moderation, media};
use serde_json::{Map, Value};

use super::{Public, PublicFailure, ToolInfo, Tools};
use crate::{
    mcp_ad_tools::{AdCtx, AdToolName, ToolAuth, ad_tools, call_ad_tool, parse_ad_args},
    mcp_all_tools::all_tool_descriptors,
    mcp_apps::{UiCfg, ui_resource_list, ui_resource_read},
    mcp_docs_tools::DocsTool,
    mcp_messaging_tools::{self, call_messaging_tool, messaging_tools, parse_messaging_args},
    mcp_search_tools::{
        SearchDeps, SearchError, Surface, get_listing_details, in_time, list_categories,
        parse_args as parse_search_args, search_listings, search_tool_descriptors,
    },
    mcp_tool_types::{ToolAnswer, ToolFailure},
    mcp_tools::{self, ShopArgs},
};

/// What the ad tools ask of a picture.
pub trait AdPixels:
    import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + Sync + 'static
{
}

impl<P> AdPixels for P where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + Sync + 'static
{
}

/// What the tools run on, made once for the service and shared by the four MCP addresses.
#[derive(Debug)]
pub struct McpDeps<P> {
    pub search: SearchDeps,
    pub ads: AdCtx<P>,
}

pub(crate) struct Live<P>(pub Arc<McpDeps<P>>);

impl<P> Clone for Live<P> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

pub(crate) enum Args {
    Search(String, Map<String, Value>),
    Docs(DocsTool, String),
    Shop(ShopArgs),
    Chat(String, Map<String, Value>),
    Ad(AdToolName, Value),
}

fn is_search(name: &str) -> bool {
    search_tool_descriptors()
        .as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["name"].as_str() == Some(name)))
}

fn internal(error: impl std::fmt::Display) -> PublicFailure {
    PublicFailure::Internal(error.to_string())
}

fn search_failure(error: SearchError) -> PublicFailure {
    match error {
        SearchError::Tool(refusal) => PublicFailure::Refused {
            code: refusal.code,
            message: refusal.message,
        },
        SearchError::Internal(error) => internal(error),
    }
}

/// A search or a docs tool, by its name.
pub(super) fn public_kind(name: &str) -> Option<Public> {
    if is_search(name) {
        return Some(Public::Search);
    }
    DocsTool::by_name(name).map(|_| Public::Docs)
}

/// A shop, chat or ad tool, by its name.
pub(super) fn find_tool(name: &str) -> Option<ToolInfo> {
    let def = mcp_tools::shop_tool(name)
        .cloned()
        .or_else(|| {
            messaging_tools()
                .into_iter()
                .map(|tool| tool.def)
                .find(|def| def.name == name)
        })
        .or_else(|| {
            ad_tools()
                .iter()
                .find(|tool| tool.def.name == name)
                .map(|tool| tool.def.clone())
        })?;
    Some(ToolInfo {
        scope: def.scope.as_str(),
        retired: def.retired,
    })
}

/// The arguments of a search or a docs tool, by its schema.
pub(super) fn parse_public(name: &str, arguments: &Value) -> Result<Args, String> {
    match DocsTool::by_name(name) {
        Some(tool) => tool
            .parse_args(Some(arguments))
            .map(|argument| Args::Docs(tool, argument)),
        None => {
            parse_search_args(name, arguments).map(|parsed| Args::Search(name.to_owned(), parsed))
        }
    }
}

/// The arguments of any other tool, by its schema.
pub(super) fn parse(name: &str, arguments: Value) -> Result<Args, String> {
    if mcp_tools::shop_tool(name).is_some() {
        return mcp_tools::validate(name, arguments)
            .map(Args::Shop)
            .map_err(|issues| {
                let issues: Vec<String> = issues
                    .iter()
                    .map(|issue| format!("{}: {}", issue.path, issue.message))
                    .collect();
                issues.join("; ")
            });
    }
    match AdToolName::by_name(name) {
        Some(tool) => parse_ad_args(tool, &arguments).map(|parsed| Args::Ad(tool, parsed)),
        None => {
            parse_messaging_args(name, &arguments).map(|parsed| Args::Chat(name.to_owned(), parsed))
        }
    }
}

/// The answer of a search or a docs tool.
pub(super) async fn call_public(
    deps: &SearchDeps,
    cx: &Cx,
    issuer: &str,
    visitor: &str,
    args: Args,
) -> Result<Value, PublicFailure> {
    match args {
        Args::Docs(tool, argument) => {
            tool.call(cx, &argument, issuer)
                .await
                .map_err(|refusal| PublicFailure::Refused {
                    code: refusal.code,
                    message: refusal.message.to_owned(),
                })
        }
        Args::Search(name, args) => {
            let found = match name.as_str() {
                "search_listings" => {
                    // An address, or `key:` and the id of the key, which stays one of a kind.
                    let turn = deps.turns.enter(&rate_key_for_ip(visitor)).await;
                    let Some(_place) = turn else {
                        tracing::warn!("[mcp] a search got no turn");
                        return Err(PublicFailure::Busy);
                    };
                    let search = search_listings(deps, &args, Surface::Organic);
                    let Some(found) = in_time(search).await else {
                        return Err(PublicFailure::Busy);
                    };
                    serde_json::to_value(found.map_err(search_failure)?)
                }
                "get_listing_details" => {
                    let details = get_listing_details(deps, &args, Surface::Organic);
                    let Some(found) = in_time(details).await else {
                        return Err(PublicFailure::Busy);
                    };
                    serde_json::to_value(found.map_err(search_failure)?)
                }
                "list_categories" => serde_json::to_value(list_categories()),
                _ => return Err(internal("no such search tool")),
            };
            found.map_err(internal)
        }
        Args::Shop(_) | Args::Chat(..) | Args::Ad(..) => Err(internal("not a public tool")),
    }
}

impl<P: AdPixels> Tools for Live<P> {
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
        call_public(&self.0.search, cx, issuer, visitor, args).await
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
        meta: Option<&Map<String, Value>>,
    ) -> Result<ToolAnswer, ToolFailure> {
        let profile_id = auth.profile_id.to_string();
        match args {
            Args::Shop(args) => mcp_tools::call(cx, auth, args).await.map(ToolAnswer::Plain),
            Args::Chat(name, args) => {
                let auth = mcp_messaging_tools::ApiAuth {
                    key_id: auth.key_id.clone(),
                    seller_id: auth.seller_id.clone(),
                    profile_id,
                };
                let answer = call_messaging_tool(cx, &auth, &name, args).await;
                answer.map(ToolAnswer::Plain)
            }
            Args::Ad(name, args) => {
                let auth = ToolAuth {
                    key_id: &auth.key_id,
                    seller_id: &auth.seller_id,
                    profile_id: &profile_id,
                };
                call_ad_tool(&self.0.ads, name, auth, args, meta).await
            }
            Args::Search(..) | Args::Docs(..) => Err(ToolFailure::Internal(
                eno_core::cx::Error::Other("not a tool of a shop".to_owned()),
            )),
        }
    }
}

#[cfg(test)]
#[path = "mcp_live_tests.rs"]
mod real;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Every name of `tools/list`, with what the TypeScript route knows of it.
    #[test]
    fn every_tool_as_typescript_knows_it() {
        let recorded: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/mcp_server_tools.json"))
                .unwrap();
        let ours: Vec<Value> = all_tool_descriptors()
            .iter()
            .map(|row| {
                let name = row["name"].as_str().unwrap();
                match public_kind(name) {
                    Some(Public::Search) => json!({ "name": name, "public": "search" }),
                    Some(Public::Docs) => json!({ "name": name, "public": "docs" }),
                    None => {
                        let tool = find_tool(name).unwrap();
                        json!({ "name": name, "scope": tool.scope, "retired": tool.retired })
                    }
                }
            })
            .collect();
        assert_eq!(Value::Array(ours), recorded);
    }
}
