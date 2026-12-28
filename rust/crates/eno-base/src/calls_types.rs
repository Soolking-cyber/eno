//! `src/lib/calls/types.ts`; unit `shared:lib/calls#1`, note `shared-lib_calls-1.md`.
//!
//! The words of a call that are stored in the database and sent to phones. The types that only a phone reads (codecs, the capability report)
//! stay in the TypeScript: the server passes such a report on as JSON that it does not look into.

use serde::{Deserialize, Serialize};

/// Two phones must agree on it, and run different builds for days: another version is told to reload.
pub const CALL_PROTOCOL_VERSION: u32 = 2;

/// How long a call rings.
pub const RING_TIMEOUT_S: u32 = 45;

/// An enum of fixed words: the same word in JSON, in `as_str` and in `FromStr`.
macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($(#[$note:meta])* $variant:ident = $word:literal,)+ }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$note])* #[serde(rename = $word)] $variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)+
                }
            }
        }

        impl std::str::FromStr for $name {
            type Err = UnknownWord;

            fn from_str(word: &str) -> Result<Self, UnknownWord> {
                match word {
                    $($word => Ok(Self::$variant),)+
                    _ => Err(UnknownWord),
                }
            }
        }
    };
}

/// A text that is none of the words of its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownWord;

impl std::fmt::Display for UnknownWord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not a word of this type")
    }
}

impl std::error::Error for UnknownWord {}

words! {
    CallMedia {
        Audio = "audio",
        Video = "video",
    }
}

words! {
    CallRole {
        Caller = "caller",
        Callee = "callee",
    }
}

words! {
    /// It only moves forward; `Ready` is the callee's call tab listening.
    CallState {
        Ringing = "ringing",
        Accepted = "accepted",
        Ready = "ready",
        Connected = "connected",
        Ended = "ended",
    }
}

words! {
    CallEndReason {
        Hangup = "hangup",
        Declined = "declined",
        Missed = "missed",
        Cancelled = "cancelled",
        Unavailable = "unavailable",
        /// No heartbeat until the deadline.
        Lost = "lost",
        Blocked = "blocked",
        KillSwitch = "kill_switch",
        CapReached = "cap_reached",
        MediaFailed = "media_failed",
        /// Version 1's safety code: stored rows and old tabs still carry it.
        SasMismatch = "sas_mismatch",
        ProtocolMismatch = "protocol_mismatch",
    }
}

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
        assert_eq!(words["version"], CALL_PROTOCOL_VERSION);
        assert_eq!(words["ringTimeoutS"], RING_TIMEOUT_S);
        assert_eq!(words["endReasons"], json!(CallEndReason::ALL));
        assert_eq!(words["states"], json!(CallState::ALL));
        assert_eq!(json!(CallMedia::ALL), json!(["audio", "video"]));
        assert_eq!(json!(CallRole::ALL), json!(["caller", "callee"]));
    }

    #[test]
    fn one_word_everywhere() {
        for reason in CallEndReason::ALL {
            assert_eq!(json!(reason), reason.as_str());
            assert_eq!(reason.as_str().parse(), Ok(*reason));
        }
        assert_eq!("Hangup".parse::<CallEndReason>(), Err(UnknownWord));
        assert_eq!("".parse::<CallState>(), Err(UnknownWord));
    }
}
