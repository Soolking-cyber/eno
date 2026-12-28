//! `src/lib/storefront-avatar.ts`; unit `shared:lib#55`, note `shared-lib-55.md`. Its test is with `stale.rs`.

#![warn(unused, clippy::all, clippy::todo)]

/// The picture of a shop: its own, else its owner's face if the owner is a private person. `owner` is `(avatarUrl, accountType)`.
#[must_use]
pub fn storefront_avatar_url<'a>(
    own: Option<&'a str>,
    owner: Option<(Option<&'a str>, Option<&'a str>)>,
) -> Option<&'a str> {
    own.filter(|own| !own.is_empty()).or(match owner {
        Some((face, Some("individual"))) => face,
        _ => None,
    })
}
