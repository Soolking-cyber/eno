//! `src/lib/reactions.ts` and `src/lib/reaction-tally.ts`; unit `shared:lib#44`, note `shared-lib-44.md`.
//!
//! Names, pictures and the filled-up bar are the browser's and stay in TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use eno_db::Db;

/// Every emoji a message may carry, in the picker's order: `reactionEmoji` of `rust/contract/small-lists.json`, to which a test holds it.
/// Four of them end in U+FE0F.
pub const REACTION_EMOJI: [&str; 47] = [
    "❤️", "👍", "😂", "🤯", "😭", "😠", "😍", "🥰", "🤣", "🥳", "🤩", "🥺", "🥹", "😅", "😊", "😃",
    "😁", "😀", "😉", "😋", "😛", "😝", "🤪", "😘", "😗", "😇", "😬", "😟", "😔", "😤", "🫠", "🙈",
    "🙉", "🙊", "👏", "🙌", "👋", "💪", "✌️", "🤞", "☝️", "🔥", "💯", "👀", "☀️", "🐙", "🐢",
];

/// The one shown before anybody has reacted.
pub const PRIMARY_REACTION: &str = "❤️";

/// How many stand in the quick bar.
pub const TOP_REACTION_COUNT: i64 = 5;

/// ⛔ The gate of every write: `MessageReaction.emoji` is text from a visitor that another person sees. Exactly the bytes of the list.
#[must_use]
pub fn is_reaction_emoji(s: &str) -> bool {
    REACTION_EMOJI.contains(&s)
}

const KEPT: Duration = Duration::from_secs(60 * 60);

/// The emoji eno.vn uses most, most used first, counted at most once an hour. The server keeps one of these.
///
/// ⚠️ The raw count: fewer than five while few have reacted, and an emoji that has since left the list may be among them. The browser
/// fills up and filters.
#[derive(Debug, Default)]
pub struct TopReactions {
    pub cache: Mutex<Option<(Instant, Vec<String>)>>,
}

impl TopReactions {
    /// A count that fails is an empty list, and is kept as long as any other: a database in trouble is not asked again at every thread.
    pub async fn get(&self, db: &Db) -> Vec<String> {
        self.at(db, Instant::now()).await
    }

    async fn at(&self, db: &Db, now: Instant) -> Vec<String> {
        if let Some((at, emoji)) = &*self.cache.lock().unwrap_or_else(PoisonError::into_inner)
            && now.saturating_duration_since(*at) < KEPT
        {
            return emoji.clone();
        }
        // The emoji is the last key: TypeScript leaves equal counts to chance.
        let emoji: Vec<String> = sqlx::query_scalar(
            r#"SELECT "emoji" FROM "MessageReaction" GROUP BY "emoji" ORDER BY count("emoji") DESC, "emoji" LIMIT $1"#,
        )
        .bind(TOP_REACTION_COUNT)
        .fetch_all(db)
        .await
        .unwrap_or_default();
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, emoji.clone()));
        emoji
    }
}

#[cfg(test)]
#[path = "reactions_tests.rs"]
mod tests;
