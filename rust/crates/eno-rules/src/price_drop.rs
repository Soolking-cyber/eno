//! `priceChangeEffects` of `src/lib/price-drop.ts`: when a lower price earns a badge and a message. All times in milliseconds.

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// The lowest price offered in this time is what a drop is measured against.
pub const WINDOW: i64 = 30 * DAY;
pub const BADGE: i64 = 3 * DAY;
pub const MIN_PRICE: f64 = 50_000.0;
/// Below this share of the reference it is a typing mistake or a false price.
pub const TYPO_FLOOR: f64 = 0.2;
pub const BAND_SPLIT: f64 = 5_000_000.0;
pub const BAND_SMALL: f64 = 0.9;
pub const BAND_LARGE: f64 = 0.95;
pub const MIN_AGE: i64 = 72 * HOUR;
pub const MIN_HOLD: i64 = 72 * HOUR;
/// In seven days. More is a price that goes up to come down.
pub const MAX_RAISES: usize = 2;
pub const NOTIFY_RATCHET: f64 = 0.9;
pub const NOTIFY_COOLDOWN: i64 = DAY;
pub const RECIPIENT_DAILY_CAP: i64 = 5;
pub const AUDIENCE_CAP: usize = 100;

#[derive(Clone, Copy, Debug)]
pub struct Current {
    pub price: f64,
    pub created_at: i64,
    pub previous_price: Option<f64>,
    pub price_drop_at: Option<i64>,
    pub lowest_notified_price: Option<f64>,
    pub notified_at: Option<i64>,
}

/// One change of the last [`WINDOW`].
#[derive(Clone, Copy, Debug)]
pub struct Change {
    pub old: f64,
    pub new: f64,
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// The price went up: an old badge goes.
    ClearBadge,
    /// Not a drop worth a badge. An old badge stays.
    Nothing,
    /// The badge shows `from`. With `notify`, the notified price and time are written as well.
    Badge { from: f64, notify: bool },
}

/// `changes` from the oldest to the newest, only those younger than [`WINDOW`].
#[must_use]
pub fn effect(current: &Current, changes: &[Change], price: f64, now: i64) -> Effect {
    if price > current.price {
        return Effect::ClearBadge;
    }
    let reference = changes.iter().fold(current.price, |low, change| {
        low.min(change.old).min(change.new)
    });
    let held_since = changes
        .last()
        .map_or(current.created_at, |change| change.at);
    let raises = changes
        .iter()
        .filter(|change| change.new > change.old && change.at > now - 7 * DAY)
        .count();
    let band = if reference >= BAND_SPLIT {
        BAND_LARGE
    } else {
        BAND_SMALL
    };
    let earns = price >= MIN_PRICE
        && price >= reference * TYPO_FLOOR
        && price <= reference * band
        && now - current.created_at >= MIN_AGE
        && now - held_since >= MIN_HOLD
        && raises <= MAX_RAISES;
    if !earns {
        return Effect::Nothing;
    }
    let shown = current
        .previous_price
        .filter(|_| current.price_drop_at.is_some_and(|at| now - at < BADGE));
    let rested = current
        .notified_at
        .is_none_or(|at| now - at >= NOTIFY_COOLDOWN);
    let lower = current
        .lowest_notified_price
        .is_none_or(|lowest| price <= lowest * NOTIFY_RATCHET);
    Effect::Badge {
        from: shown.unwrap_or(reference),
        notify: rested && lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 100 * DAY;

    fn listing(price: f64) -> Current {
        Current {
            price,
            created_at: NOW - 40 * DAY,
            previous_price: None,
            price_drop_at: None,
            lowest_notified_price: None,
            notified_at: None,
        }
    }

    fn badge(from: f64, notify: bool) -> Effect {
        Effect::Badge { from, notify }
    }

    #[test]
    fn the_band_depends_on_the_reference() {
        for (old, new, expected) in [
            (1_000_000.0, 900_000.0, badge(1_000_000.0, true)),
            (1_000_000.0, 900_001.0, Effect::Nothing),
            (5_000_000.0, 4_750_000.0, badge(5_000_000.0, true)),
            (4_999_999.0, 4_750_000.0, Effect::Nothing),
            (1_000_000.0, 200_000.0, badge(1_000_000.0, true)),
            (1_000_000.0, 199_999.0, Effect::Nothing),
            (60_000.0, 50_000.0, badge(60_000.0, true)),
            (60_000.0, 49_999.0, Effect::Nothing),
            (1_000_000.0, 1_000_001.0, Effect::ClearBadge),
            (1_000_000.0, 1_000_000.0, Effect::Nothing),
        ] {
            assert_eq!(
                effect(&listing(old), &[], new, NOW),
                expected,
                "{old} {new}"
            );
        }
    }

    #[test]
    fn a_price_raised_before_the_drop_earns_nothing() {
        let change = |old, new, days: i64| Change {
            old,
            new,
            at: NOW - days * DAY,
        };
        let of = |changes: &[Change]| effect(&listing(1_000_000.0), changes, 800_000.0, NOW);
        assert_eq!(of(&[change(800_000.0, 1_000_000.0, 10)]), Effect::Nothing);
        assert_eq!(
            of(&[change(1_100_000.0, 1_000_000.0, 3)]),
            badge(1_000_000.0, true)
        );
        assert_eq!(of(&[change(1_100_000.0, 1_000_000.0, 2)]), Effect::Nothing);
        let raise = change(950_000.0, 1_000_000.0, 5);
        assert_eq!(of(&[raise; 2]), badge(950_000.0, true));
        assert_eq!(of(&[raise; 3]), Effect::Nothing);
        let young = Current {
            created_at: NOW - MIN_AGE + 1,
            ..listing(1_000_000.0)
        };
        assert_eq!(effect(&young, &[], 800_000.0, NOW), Effect::Nothing);
    }

    #[test]
    fn a_running_badge_keeps_its_price_and_messages_are_rare() {
        let shown = Current {
            previous_price: Some(2_000_000.0),
            price_drop_at: Some(NOW - BADGE + 1),
            ..listing(1_000_000.0)
        };
        let of = |current: Current| effect(&current, &[], 800_000.0, NOW);
        assert_eq!(of(shown), badge(2_000_000.0, true));
        let over = Current {
            price_drop_at: Some(NOW - BADGE),
            ..shown
        };
        assert_eq!(of(over), badge(1_000_000.0, true));
        for (lowest, at, notify) in [
            (None, Some(NOW - DAY), true),
            (None, Some(NOW - DAY + 1), false),
            (Some(900_000.0), None, true),
            (Some(880_000.0), None, false),
        ] {
            let told = Current {
                lowest_notified_price: lowest,
                notified_at: at,
                ..listing(1_000_000.0)
            };
            assert_eq!(of(told), badge(1_000_000.0, notify));
        }
    }
}
