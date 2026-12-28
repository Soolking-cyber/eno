//! `src/lib/ranking-formula.ts`; unit `shared:lib#44`, note `shared-lib-44.md`.
//!
//! The one ranking formula: in Rust for a row that is written now, in SQL for every re-rank ([`rank_score_expr!`]).
#![warn(unused, clippy::all, clippy::todo)]

/// Trust becomes 0 at this score and 1 at [`TRUST_SPAN`] above it.
pub const TRUST_FLOOR: f64 = 50.0;
pub const TRUST_SPAN: f64 = 70.0;
/// After this many days freshness has fallen to 1/e.
pub const DECAY_DAYS: f64 = 14.0;
pub const FEATURED_BOOST: f64 = 0.15;
pub const BROWSE_TRUST_W: f64 = 0.6;
pub const BROWSE_RELEVANCE_W: f64 = 0.25;
pub const BROWSE_RECENCY_W: f64 = 0.15;
/// A buyer who asked for the contact counts as this many views.
pub const DEMAND_CONTACT_W: f64 = 30.0;
pub const DEMAND_REF: f64 = 2000.0;
pub const SEARCH_REL_W: f64 = 0.5;
pub const SEARCH_TRUST_W: f64 = 0.4;
pub const SEARCH_RECENCY_W: f64 = 0.1;
pub const REL_POSITION_DECAY: f64 = 12.0;
/// A teacher who neither signed in nor wrote for this long goes below every teacher who did. In SQL only: whoever publishes is here.
pub const TEACHER_AWAY_DAYS: i64 = 30;
/// More than the rest of the score can be, so the two groups never mix.
pub const TEACHER_AWAY_PENALTY: f64 = 2.0;

const DAY_MS: f64 = 86_400_000.0;

/// `rankScoreExprSql()` as a literal, for `concat!`: SQL is never put together while the service runs. A test holds it to the TypeScript.
///
/// ⚠️ It names `"Listing"."sellerId"`: only for a statement over `"Listing"` without an alias.
#[macro_export]
macro_rules! rank_score_expr {
    () => {
        r#"0.6 * LEAST(GREATEST(("sellerTrustScore"::float - 50) / 70, 0), 1)
  + 0.25 * (1 - EXP(- (GREATEST("contactCount", 0)::float * 30 + GREATEST("views", 0)) / 2000::float))
  + 0.15 * EXP(- GREATEST(EXTRACT(EPOCH FROM (now() - "postedAt")), 0) / 86400.0 / 14)
  + CASE WHEN "featured" THEN 0.15 ELSE 0 END
  - CASE WHEN "listingType" IS DISTINCT FROM 'teacher' THEN 0
    WHEN EXISTS (SELECT 1 FROM "Seller" ts JOIN "Profile" tp ON tp."id" = ts."ownerId" WHERE ts."id" = "Listing"."sellerId"
      AND (tp."lastSeenAt" >= now() - interval '30 days' OR EXISTS (SELECT 1 FROM "Message" tm WHERE tm."senderProfileId" = tp."id" AND tm."createdAt" >= now() - interval '30 days'))) THEN 0
    ELSE 2 END"#
    };
}

pub const RANK_SCORE_EXPR: &str = rank_score_expr!();

/// `Math.max(0, n)`, which keeps a NaN where `f64::max` drops it.
fn at_least_zero(n: f64) -> f64 {
    if n > 0.0 || n.is_nan() { n } else { 0.0 }
}

/// Keeps a NaN, as the TypeScript does.
fn clamp01(n: f64) -> f64 {
    n.clamp(0.0, 1.0)
}

/// How well a row fits, from its place in the search's own order (0 = best).
#[must_use]
pub fn relevance_from_position(pos: f64) -> f64 {
    libm::exp(-at_least_zero(pos) / REL_POSITION_DECAY)
}

/// The seller's trust as 0 to 1.
#[must_use]
pub fn trust_component(trust: f64) -> f64 {
    clamp01((trust - TRUST_FLOOR) / TRUST_SPAN)
}

/// 1 for a row posted now or later, falling with its age.
#[must_use]
pub fn recency_component(posted_ms: i64, now_ms: i64) -> f64 {
    let age_days = at_least_zero((now_ms as f64 - posted_ms as f64) / DAY_MS);
    libm::exp(-age_days / DECAY_DAYS)
}

/// How much a row is wanted, 0 to 1: a runaway success cannot push everything else away.
#[must_use]
pub fn demand_component(views: f64, contacts: f64) -> f64 {
    let raw = at_least_zero(contacts) * DEMAND_CONTACT_W + at_least_zero(views);
    1.0 - libm::exp(-raw / DEMAND_REF)
}

#[derive(Clone, Debug)]
pub struct BrowseInput {
    pub trust: f64,
    pub posted_ms: i64,
    pub featured: bool,
    pub views: i32,
    pub contacts: i32,
}

/// `Listing.rankScore` of a row that is created or bumped now.
#[must_use]
pub fn browse_rank_score(l: &BrowseInput, now_ms: i64) -> f64 {
    BROWSE_TRUST_W * trust_component(l.trust)
        + BROWSE_RELEVANCE_W * demand_component(f64::from(l.views), f64::from(l.contacts))
        + BROWSE_RECENCY_W * recency_component(l.posted_ms, now_ms)
        + if l.featured { FEATURED_BOOST } else { 0.0 }
}

/// The order of a text search: how well the row fits leads, trust weighs nearly as much.
#[must_use]
pub fn search_score(relevance: f64, trust: f64, posted_ms: i64, now_ms: i64) -> f64 {
    SEARCH_REL_W * clamp01(relevance)
        + SEARCH_TRUST_W * trust_component(trust)
        + SEARCH_RECENCY_W * recency_component(posted_ms, now_ms)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Written by `w/shared-lib-44/oracle/pure.ts` from the TypeScript.
    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-44-formula.jsonl");

    /// JSON has no NaN and no infinity: the recording writes them as text.
    fn number(v: &Value) -> f64 {
        v.as_f64()
            .unwrap_or_else(|| v.as_str().unwrap().parse().unwrap())
    }

    #[test]
    fn scores_are_those_of_the_typescript() {
        let mut n = 0;
        for line in RECORDED.lines().skip(1) {
            let case: Value = serde_json::from_str(line).unwrap();
            let f = |i: usize| number(&case[i]);
            let ms = |i: usize| case[i].as_i64().unwrap();
            let small = |i: usize| i32::try_from(ms(i)).unwrap();
            let (got, want) = match case[0].as_str().unwrap() {
                "position" => (relevance_from_position(f(1)), f(2)),
                "trust" => (trust_component(f(1)), f(2)),
                "recency" => (recency_component(ms(1), ms(2)), f(3)),
                "demand" => (demand_component(f(1), f(2)), f(3)),
                "browse" => {
                    let input = BrowseInput {
                        trust: f(1),
                        posted_ms: ms(2),
                        featured: case[3].as_bool().unwrap(),
                        views: small(4),
                        contacts: small(5),
                    };
                    (browse_rank_score(&input, ms(6)), f(7))
                }
                "search" => (search_score(f(1), f(2), ms(3), ms(4)), f(5)),
                other => panic!("{other}"),
            };
            let same = (got - want).abs() < 1e-12 || got == want || got.is_nan() && want.is_nan();
            assert!(same, "{line}: {got}");
            n += 1;
        }
        assert!(n > 500, "{n}");
    }

    #[test]
    fn constants_and_sql_are_those_of_the_typescript() {
        let first: Value = serde_json::from_str(RECORDED.lines().next().unwrap()).unwrap();
        assert_eq!(first["sql"], RANK_SCORE_EXPR);
        let ours = [
            ("TRUST_FLOOR", TRUST_FLOOR),
            ("TRUST_SPAN", TRUST_SPAN),
            ("DECAY_DAYS", DECAY_DAYS),
            ("FEATURED_BOOST", FEATURED_BOOST),
            ("BROWSE_TRUST_W", BROWSE_TRUST_W),
            ("BROWSE_RELEVANCE_W", BROWSE_RELEVANCE_W),
            ("BROWSE_RECENCY_W", BROWSE_RECENCY_W),
            ("DEMAND_CONTACT_W", DEMAND_CONTACT_W),
            ("DEMAND_REF", DEMAND_REF),
            ("SEARCH_REL_W", SEARCH_REL_W),
            ("SEARCH_TRUST_W", SEARCH_TRUST_W),
            ("SEARCH_RECENCY_W", SEARCH_RECENCY_W),
            ("REL_POSITION_DECAY", REL_POSITION_DECAY),
            ("TEACHER_AWAY_DAYS", TEACHER_AWAY_DAYS as f64),
            ("TEACHER_AWAY_PENALTY", TEACHER_AWAY_PENALTY),
        ];
        let theirs = first["rank"].as_object().unwrap();
        assert_eq!(theirs.len(), ours.len());
        for (name, value) in ours {
            assert_eq!(theirs[name].as_f64(), Some(value), "{name}");
        }
        assert_eq!(
            first["recentSearchesKey"],
            json!(crate::reco_signals::RECENT_SEARCHES_KEY)
        );
    }
}
