//! The only door from Rust to Postgres. It owns the pool, the transaction rules, the error mapping and the
//! client-made values (ids, `updatedAt`) that Prisma produces on the TypeScript side.
//!
//! Schema changes are hand-written SQL run by a person: nothing here creates or alters anything.

mod config;
mod error;
mod float;
mod halt;
mod id;
mod limiter;
mod lock;
mod pool;
mod read;
mod time;
mod tx;

pub use config::{ConfigError, DbConfig, MAX_POOL, PlanCache, RoleCheck};
pub use error::{DbError, DbErrorKind};
pub use float::float15;
pub use futures_util::future::BoxFuture;
pub use halt::{Halt, watch};
pub use id::cuid;
pub use limiter::{Cooldown, Kv, RateLimit, Window};
pub use lock::LockKey;
pub use pool::{Db, PoolStatus};
pub use sqlx;
pub use time::DbTime;
pub use tx::{Isolation, Tx, TxOptions};
