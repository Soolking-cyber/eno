//! What `src/proxy.ts` and `next.config.ts` do for `/api` and `/.well-known`, in front of every Rust route: nginx sends a
//! request here past both of them. The lists and patterns come from `rust/contract`, exported from the TypeScript source.
//!
//! Pages stay with Next. For a page the answer is [`Decision::NotHere`], never permission to go on.

mod contract;
mod decide;
mod error;
mod forms;
mod host;
mod ip;
mod layer;
mod limit;
mod next;
mod rules;
mod secret;
mod turns;

pub use decide::{Answer, By, Decision, Guard, Settings};
pub use error::{
    ApiError, BodyFault, ErrorCode, JSON_BODY_CAP, JSON_CONTENT_TYPE, Json, cron_allowed,
    error_text, read_bytes, read_json, read_json_within,
};
pub use forms::{ANSWER_WITHIN, Entered, Hall, LARGEST_FORM, MIB, ROOM_OF_GUESTS, weight};
pub use ip::{ClientIp, rate_key_for_ip};
pub use layer::{guard, not_here};
pub use limit::{Limit, RateLimiter, Verdict, enforce};
pub use next::{Exports, as_next_sends, bare_500, cron_routes, exports, only_get, without_head};
pub use secret::Secret;
pub use turns::{Place, Turns, busy, come_again, in_turn};
