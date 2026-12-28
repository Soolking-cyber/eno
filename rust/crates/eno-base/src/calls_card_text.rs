//! `src/lib/calls/card-text.ts`; unit `shared:lib/calls#1`, note `shared-lib_calls-1.md`.
//!
//! The fixed words of a call, Vietnamese and English in one text. `chat-lines.ts` finds five of them again in stored messages, letter by
//! letter, so a changed letter here shows a visitor both languages.

pub const CALL_DONE_LINE: &str = "📞 Cuộc gọi · Call";
pub const CALL_MISSED_LINE: &str = "📞 Cuộc gọi nhỡ · Missed call";
pub const CALL_FAILED_LINE: &str = "📞 Cuộc gọi không kết nối được · Call didn't connect";
pub const CALL_REQUEST_TEXT: &str = "📞 Muốn gọi cho bạn · Would like to call you";

/// The ring on the lock screen; the next three replace it, and `MISSED_TEXT` is also the notice under the bell.
pub const RING_TEXT: &str = "Cuộc gọi đến · Incoming call";
pub const MISSED_TEXT: &str = "Cuộc gọi nhỡ · Missed call";
pub const ANSWERED_TEXT: &str = "Đã trả lời · Answered";
pub const RING_OVER_TEXT: &str = "Cuộc gọi đã kết thúc · Call ended";

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `scripts/contract/export.ts` writes the file: it moves with the TypeScript, and a constant that did not move with it fails here.
    #[test]
    fn as_in_typescript() {
        let words: Value =
            serde_json::from_str(include_str!("../../../contract/calls-protocol.json")).unwrap();
        assert_eq!(
            words["cardText"],
            json!({
                "CALL_DONE_LINE": CALL_DONE_LINE,
                "CALL_MISSED_LINE": CALL_MISSED_LINE,
                "CALL_FAILED_LINE": CALL_FAILED_LINE,
                "CALL_REQUEST_TEXT": CALL_REQUEST_TEXT,
                "RING_TEXT": RING_TEXT,
                "MISSED_TEXT": MISSED_TEXT,
                "ANSWERED_TEXT": ANSWERED_TEXT,
                "RING_OVER_TEXT": RING_OVER_TEXT,
            })
        );
    }
}
