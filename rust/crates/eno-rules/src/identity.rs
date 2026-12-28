//! `src/lib/compliance/seller-publish-decision.ts`: may the person behind a shop publish now? One answer for every way to publish.

/// An account made from this moment on must be linked before it sells (Decree 320/2026): 2026-09-28 00:00 in Vietnam.
pub const LINK_DEADLINE_NEW: i64 = 1_790_528_400_000;
/// Accounts from before had until 2026-12-31 23:59:59 in Vietnam.
pub const LINK_DEADLINE_EXISTING: i64 = 1_798_736_399_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Refused(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    SignInRequired,
    Unverified,
    Pending,
    Expired,
    Suspended,
}

impl Refusal {
    /// `IdentityBlockCode`
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::SignInRequired => "identity_sign_in_required",
            Self::Unverified => "identity_unverified",
            Self::Pending => "identity_pending",
            Self::Expired => "identity_expired",
            Self::Suspended => "identity_suspended",
        }
    }
}

/// Who posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poster {
    /// Signed out. There is no account that could be linked.
    Guest,
    /// A shop of our own imports: no person stands behind it.
    Platform,
    /// A shop with an owner, whose status decides.
    Owner,
}

/// What can be said without the owner's status. None: read it and ask [`owned`].
#[must_use]
pub fn before_status(enforced: bool, poster: Poster) -> Option<Decision> {
    match poster {
        _ if !enforced => Some(Decision::Allowed),
        Poster::Guest => Some(Decision::Refused(Refusal::SignInRequired)),
        Poster::Platform => Some(Decision::Allowed),
        Poster::Owner => None,
    }
}

/// `status` as stored; one nobody knows counts as not verified. `created_at` and `now` in milliseconds; an unknown age gets no grace.
#[must_use]
pub fn owned(status: &str, created_at: Option<i64>, now: i64) -> Decision {
    let refusal = match status {
        "verified" => return Decision::Allowed,
        // The grace is for those who have not linked yet, not for a lapsed document, fraud or an order.
        "expired" => return Decision::Refused(Refusal::Expired),
        "revoked" => return Decision::Refused(Refusal::Suspended),
        "pending" => Refusal::Pending,
        _ => Refusal::Unverified,
    };
    if created_at.is_some_and(|created_at| now < link_deadline(created_at)) {
        Decision::Allowed
    } else {
        Decision::Refused(refusal)
    }
}

#[must_use]
pub fn link_deadline(created_at: i64) -> i64 {
    if created_at < LINK_DEADLINE_NEW {
        LINK_DEADLINE_EXISTING
    } else {
        LINK_DEADLINE_NEW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: Option<i64> = Some(LINK_DEADLINE_NEW - 1);
    const NEW: Option<i64> = Some(LINK_DEADLINE_NEW);

    #[test]
    fn without_a_status() {
        for poster in [Poster::Guest, Poster::Platform, Poster::Owner] {
            assert_eq!(before_status(false, poster), Some(Decision::Allowed));
        }
        let guest = Decision::Refused(Refusal::SignInRequired);
        assert_eq!(before_status(true, Poster::Guest), Some(guest));
        assert_eq!(
            before_status(true, Poster::Platform),
            Some(Decision::Allowed)
        );
        assert_eq!(before_status(true, Poster::Owner), None);
    }

    #[test]
    fn grace_ends_at_the_deadline_and_never_covers_a_lapse_or_a_fraud() {
        let refused = Decision::Refused;
        for status in ["unverified", "pending", "rejected"] {
            assert_eq!(
                owned(status, OLD, LINK_DEADLINE_EXISTING - 1),
                Decision::Allowed
            );
        }
        for (status, refusal) in [
            ("unverified", Refusal::Unverified),
            ("rejected", Refusal::Unverified),
            ("pending", Refusal::Pending),
            ("Verified", Refusal::Unverified),
            ("", Refusal::Unverified),
        ] {
            assert_eq!(owned(status, OLD, LINK_DEADLINE_EXISTING), refused(refusal));
            assert_eq!(owned(status, NEW, LINK_DEADLINE_NEW), refused(refusal));
            assert_eq!(owned(status, None, 0), refused(refusal));
        }
        for now in [0, LINK_DEADLINE_EXISTING] {
            assert_eq!(owned("expired", OLD, now), refused(Refusal::Expired));
            assert_eq!(owned("revoked", OLD, now), refused(Refusal::Suspended));
            assert_eq!(owned("verified", None, now), Decision::Allowed);
        }
    }
}
