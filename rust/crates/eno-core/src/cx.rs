//! What a handler and a job get. The server makes one [`Cx`]; a test makes one with a database of its own and addresses on this machine.

use std::{collections::HashMap, sync::Arc};

use eno_bridge::Bridge;
use eno_db::{Db, DbError};
use eno_fetch::{
    Failure, Fetch,
    storage::{Storage, StorageError},
};
use eno_guard::{ApiError, Secret};

/// Cheap to clone: everything in it is a handle.
#[derive(Clone)]
pub struct Cx {
    pub db: Db,
    /// Services on the internet. A service of our own network has a client of its own, in the crate that asks it.
    pub fetch: Fetch,
    pub bridge: Bridge,
    /// None where no login for files is configured: a route that needs one answers as TypeScript does without the service key.
    pub storage: Option<Storage>,
    pub config: Arc<Config>,
}

/// The settings, read once at the start. Each crate reads its own names with [`Config::get`] when the service starts, never in a request.
#[derive(Clone, Default)]
pub struct Config {
    values: HashMap<String, String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Config")
    }
}

impl Config {
    /// Empty values are left out: in TypeScript `''` and `undefined` mean the same to every reader of `process.env`.
    pub fn new(values: impl IntoIterator<Item = (String, String)>) -> Self {
        let values = values.into_iter().filter(|(_, value)| !value.is_empty());
        Self {
            values: values.collect(),
        }
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    #[must_use]
    pub fn secret(&self, name: &str) -> Option<Secret> {
        self.get(name).and_then(Secret::new)
    }
}

/// For work with more than one way to fail. A function that only asks the database returns [`DbError`], one that only calls a service
/// [`Failure`]; a refusal the visitor must read is a type of its own.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Call(#[from] Failure),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Bridge(#[from] eno_bridge::BridgeError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// For the log: no personal data, no key.
    #[error("{0}")]
    Other(String),
}

/// What `route()` does with an error nobody caught: the log gets the cause, the visitor `internal_error`.
impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        tracing::error!(%error, "a request failed");
        Self::internal()
    }
}
