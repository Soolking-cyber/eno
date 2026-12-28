//! `src/lib/chat-lang-data.ts`; unit `area:messages#1`, note `area-messages-1.md`.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub translated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Original,
    Fixed(String),
    Send { text: String, source: &'static str },
}
