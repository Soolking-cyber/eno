//! One file for each route file of the TypeScript app. The server mounts a group when all of its files are ported.

pub mod admin_calls;
pub mod blocks;
pub mod config;
pub mod conversations_id_call;
pub mod conversations_id_call_consent;
pub mod conversations_id_call_request;
pub mod cron_calls_sweep;
pub mod id;
pub mod id_accept;
pub mod id_decline;
pub mod id_end;
pub mod id_heartbeat;
pub mod id_signal;
pub mod id_state;
pub mod id_telemetry;
pub mod ringing;
