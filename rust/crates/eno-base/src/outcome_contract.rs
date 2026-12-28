//! `src/lib/outcome-contract.ts`; unit `shared:lib#36`, note `shared-lib-36.md`.
//!
//! What eno.vn counts as a marketplace outcome. ⛔ Pure: the caller loads the rows and says what time it is. Times are milliseconds since
//! 1970. A changed rule needs the owners' yes and a new [`OUTCOME_CONTRACT_VERSION`].
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use regress::Regex;

use crate::bot_ua::is_bot_user_agent;

pub const OUTCOME_CONTRACT_VERSION: &str = "1.0.0";

pub const QUALIFICATION_WINDOW_MS: i64 = 604_800_000;

/// A seller's reply with fewer letters and digits is a nudge, not an answer.
pub const SUBSTANTIVE_MIN_CHARS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentState {
    Granted,
    Declined,
    Revoked,
    Unanswered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsentRecord {
    pub state: ConsentState,
    pub granted_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActorFlags {
    pub user_agent: Option<String>,
    pub is_staff: bool,
    pub is_test: bool,
    pub is_spam: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExclusionReason {
    SelfContact,
    Bot,
    Staff,
    Test,
    RejectedItem,
    Retry,
    Spam,
    NotPublic,
    NotDelivered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingState {
    Public,
    Held,
    Rejected,
    Removed,
    Draft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingEvent {
    pub flags: ActorFlags,
    pub seller_id: String,
    pub listing_id: String,
    /// When it became public, not when the form was opened.
    pub public_at: i64,
    pub state: ListingState,
    /// The same for every retry of one publish.
    pub attempt_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Classified<T> {
    pub counted: bool,
    /// None also for a later listing of a seller who has a first one already.
    pub reason: Option<ExclusionReason>,
    pub event: T,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEvent {
    pub flags: ActorFlags,
    /// A repeated id is a retry.
    pub message_id: String,
    pub conversation_id: Option<String>,
    pub buyer_id: String,
    pub seller_id: String,
    pub listing_id: String,
    pub delivered_at: Option<i64>,
    pub listing_state: Option<ListingState>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SellerReply {
    pub at: i64,
    pub body: Option<String>,
    pub kind: Option<String>,
    pub automated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversationStatus {
    /// Never counted, never pending.
    Excluded,
    /// No delivered message.
    NoContact,
    /// The window is open and nothing has qualified it yet.
    Pending,
    Qualified,
    /// The window closed without an answer.
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationVerdict {
    pub status: ConversationStatus,
    pub reason: Option<ExclusionReason>,
    /// One qualified conversation is counted for each of these. Empty without a message.
    pub pair_key: String,
    pub anchor_at: Option<i64>,
    /// The last moment that still counts.
    pub window_end: Option<i64>,
    pub qualified_at: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub qualified: Vec<ConversationVerdict>,
    pub pending: Vec<ConversationVerdict>,
    pub expired: Vec<ConversationVerdict>,
    pub excluded: Vec<ConversationVerdict>,
}

/// Was analytics consent in force at that moment? A withdrawal does not undo what was allowed before it.
pub fn consent_held_at(c: Option<&ConsentRecord>, at: i64) -> bool {
    let Some(c) = c else { return false };
    let Some(granted) = c.granted_at else {
        return false;
    };
    let ends = match c.state {
        ConsentState::Declined | ConsentState::Unanswered => return false,
        ConsentState::Revoked if c.revoked_at.is_none() => return false,
        // A withdrawal from before the grant ended an earlier one.
        ConsentState::Revoked | ConsentState::Granted => c.revoked_at.filter(|&at| at >= granted),
    };
    at >= granted && ends.is_none_or(|end| at < end)
}

/// A missing or empty user agent is not a bot here.
pub fn actor_exclusion(a: &ActorFlags) -> Option<ExclusionReason> {
    let agent = a.user_agent.as_deref().filter(|agent| !agent.is_empty());
    if a.is_staff {
        Some(ExclusionReason::Staff)
    } else if a.is_test {
        Some(ExclusionReason::Test)
    } else if agent.is_some_and(is_bot_user_agent) {
        Some(ExclusionReason::Bot)
    } else if a.is_spam {
        Some(ExclusionReason::Spam)
    } else {
        None
    }
}

/// None: it counts.
fn listing_exclusion(e: &ListingEvent) -> Option<ExclusionReason> {
    actor_exclusion(&e.flags).or(match e.state {
        ListingState::Public => None,
        ListingState::Rejected | ListingState::Removed => Some(ExclusionReason::RejectedItem),
        ListingState::Held | ListingState::Draft => Some(ExclusionReason::NotPublic),
    })
}

/// The earliest listing of each seller that counts, whatever the order of the input, and what was dropped.
pub fn first_valid_listing_by_seller(
    e: &[ListingEvent],
) -> (Vec<&ListingEvent>, Vec<Classified<&ListingEvent>>) {
    let locale = LocaleOrder::new(Collation::Default);
    let by_id = |a: &str, b: &str| match &locale {
        Some(locale) => locale.compare(a, b),
        None => compare_utf16(a, b),
    };
    let mut ordered: Vec<&ListingEvent> = e.iter().collect();
    ordered.sort_by(|a, b| {
        a.public_at
            .cmp(&b.public_at)
            .then_with(|| by_id(&a.listing_id, &b.listing_id))
    });

    let drop = |reason, event| Classified {
        counted: false,
        reason,
        event,
    };
    let (mut dropped, mut later) = (Vec::new(), Vec::new());
    let mut attempts = HashSet::new();
    let mut firsts: IndexMap<&str, &ListingEvent> = IndexMap::new();
    for event in ordered {
        if let Some(reason) = listing_exclusion(event) {
            dropped.push(drop(Some(reason), event));
            continue;
        }
        if let Some(key) = event.attempt_key.as_deref().filter(|key| !key.is_empty())
            // Joined, as in TypeScript: a `|` inside an id can make two pairs one.
            && !attempts.insert(format!("{}|{key}", event.seller_id))
        {
            dropped.push(drop(Some(ExclusionReason::Retry), event));
            continue;
        }
        if firsts.contains_key(event.seller_id.as_str()) {
            later.push(drop(None, event));
        } else {
            firsts.insert(&event.seller_id, event);
        }
    }
    dropped.append(&mut later);
    (firsts.into_values().collect(), dropped)
}

/// Letters and digits of any script. A combining mark is neither. `None` only if it does not compile, and a test says it does.
static LETTER_OR_DIGIT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[\p{L}\p{N}]", "u").ok());

pub fn is_substantive_reply(r: &SellerReply) -> bool {
    let kind = r.kind.as_deref();
    if r.automated || kind == Some("system") {
        return false;
    }
    if matches!(kind, Some("offer" | "offer_accept" | "offer_decline")) {
        return true;
    }
    let body = r.body.as_deref().unwrap_or_default();
    LETTER_OR_DIGIT.as_ref().is_some_and(|re| {
        re.find_iter(body).take(SUBSTANTIVE_MIN_CHARS).count() == SUBSTANTIVE_MIN_CHARS
    })
}

pub fn pair_key(buyer: &str, listing: &str) -> String {
    format!("{buyer}|{listing}")
}

/// Judges one buyer and one listing: `m` holds only their messages. `qualification_at`: when the lead was confirmed in another way, if it
/// was.
///
/// The window is seven days from the first delivered message, both ends included.
pub fn classify_conversation(
    m: &[MessageEvent],
    r: &[SellerReply],
    qualification_at: Option<i64>,
    now: i64,
) -> ConversationVerdict {
    let pair_key = m
        .first()
        .map(|first| pair_key(&first.buyer_id, &first.listing_id))
        .unwrap_or_default();
    let without_window = |status, reason, pair_key| ConversationVerdict {
        status,
        reason,
        pair_key,
        anchor_at: None,
        window_end: None,
        qualified_at: None,
    };
    if m.is_empty() {
        return without_window(ConversationStatus::NoContact, None, pair_key);
    }
    // Every message, delivered or not: one touched by staff or a test spoils the pair.
    let excluded = m.iter().find_map(|message| {
        if message.buyer_id == message.seller_id {
            return Some(ExclusionReason::SelfContact);
        }
        actor_exclusion(&message.flags).or(match message.listing_state {
            Some(ListingState::Rejected | ListingState::Removed) => {
                Some(ExclusionReason::RejectedItem)
            }
            _ => None,
        })
    });
    if excluded.is_some() {
        return without_window(ConversationStatus::Excluded, excluded, pair_key);
    }

    // The first delivery of an id: a retry never moves the start.
    let mut seen = HashSet::new();
    let anchor = m
        .iter()
        .filter_map(|message| Some((message.message_id.as_str(), message.delivered_at?)))
        .filter(|(id, _)| seen.insert(*id))
        .map(|(_, at)| at)
        .min();
    let Some(anchor) = anchor else {
        let reason = Some(ExclusionReason::NotDelivered);
        return without_window(ConversationStatus::NoContact, reason, pair_key);
    };
    let end = anchor + QUALIFICATION_WINDOW_MS;
    let in_window = |at: &i64| (anchor..=end).contains(at);
    let qualified_at = r
        .iter()
        .filter(|reply| in_window(&reply.at) && is_substantive_reply(reply))
        .map(|reply| reply.at)
        .chain(qualification_at.filter(in_window))
        .min();
    ConversationVerdict {
        status: if qualified_at.is_some() {
            ConversationStatus::Qualified
        } else if now <= end {
            ConversationStatus::Pending
        } else {
            ConversationStatus::Expired
        },
        reason: None,
        pair_key,
        anchor_at: Some(anchor),
        window_end: Some(end),
        qualified_at,
    }
}

/// One verdict for each pair: its earliest qualification, else its first pending or expired one. The excluded ones are all kept, and
/// those without contact are in no list.
pub fn summarise_conversations(v: &[ConversationVerdict]) -> Summary {
    let mut summary = Summary::default();
    let mut qualified: IndexMap<&str, &ConversationVerdict> = IndexMap::new();
    for verdict in v {
        match verdict.status {
            ConversationStatus::Excluded => summary.excluded.push(verdict.clone()),
            ConversationStatus::Qualified => {
                // A better one takes the place of the first in the list.
                let kept = qualified.entry(&verdict.pair_key).or_insert(verdict);
                if verdict.qualified_at < kept.qualified_at {
                    *kept = verdict;
                }
            }
            _ => {}
        }
    }
    let mut seen = HashSet::new();
    for verdict in v {
        let list = match verdict.status {
            ConversationStatus::Pending => &mut summary.pending,
            ConversationStatus::Expired => &mut summary.expired,
            _ => continue,
        };
        let pair = verdict.pair_key.as_str();
        if !qualified.contains_key(pair) && seen.insert(pair) {
            list.push(verdict.clone());
        }
    }
    summary.qualified = qualified.into_values().cloned().collect();
    summary
}

/// `SID_RE` of `outcome-store.ts`: what the browser may call its tab session.
pub fn is_session_id(s: &str) -> bool {
    (16..=40).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
#[path = "outcome_contract_tests.rs"]
mod tests;
