//! What a handler gets. The server makes one [`Cx`]; a test makes one with a database of its own and addresses on this machine.

use std::{collections::HashMap, sync::Arc};

use eno_db::Db;

/// Cheap to clone: everything in it is a handle.
#[derive(Clone)]
pub struct Cx {
    pub db: Db,
    pub config: Arc<Config>,
}

/// The settings, read once at the start. Each crate reads its own names with [`Config::get`] when the service starts, never in a request.
#[derive(Clone, Default)]
pub struct Config {
    values: HashMap<String, String>,
}

/// It holds keys: nothing of it is printed.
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_not_printed_and_an_empty_one_is_absent() {
        let config = Config::new([
            ("A_KEY".into(), "sk-word".into()),
            ("B".into(), String::new()),
        ]);
        assert_eq!(
            (config.get("A_KEY"), config.get("B")),
            (Some("sk-word"), None)
        );
        assert_eq!(format!("{config:?} {config:#?}"), "Config Config");
    }
}
