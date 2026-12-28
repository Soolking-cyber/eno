//! `src/lib/api/agent-actor.ts`: a person's AI agent, which came through the MCP server.
//!
//! TypeScript marks the request it hands to a chat route. Here the MCP tools call the function behind the route with a caller of the kind
//! `eno_oauth::agent_auth::Caller::Agent`.
//!
//! ⛔ Made in this process only, from a token the MCP server has checked: nothing in a request may ever become one.
#![warn(unused, clippy::all)]

use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentActor {
    pub profile_id: Uuid,
    /// The grant the agent came with: a row of `ApiKey`.
    pub key_id: String,
}
