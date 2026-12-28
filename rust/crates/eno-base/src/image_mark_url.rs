//! `src/lib/image-mark-url.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! Which stored photos get the eno.vn mark drawn over them, read from the address alone:
//! `…-i<cover><contain>-<width>x<height>[-h<16 hex>].webp`. ⚠️ Only an address that begins with our own bucket counts: older photos carry
//! the mark in their pixels, and a second one over it would print the name twice.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::number::{round, to_string};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkInk {
    Dark,
    Light,
}

impl MarkInk {
    fn letter(self) -> char {
        match self {
            Self::Dark => 'd',
            Self::Light => 'l',
        }
    }

    fn of_letter(letter: u8) -> Option<Self> {
        match letter {
            b'd' | b'D' => Some(Self::Dark),
            b'l' | b'L' => Some(Self::Light),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct OverlayMark {
    /// The ink on a card, which shows the centred square of the photo.
    pub cover: MarkInk,
    /// The ink in the gallery, which shows the whole photo.
    pub contain: MarkInk,
    pub width: u32,
    pub height: u32,
}

/// A photo that an importer stored without a mark. `storage` is `NEXT_PUBLIC_SUPABASE_URL`, empty when not set.
#[must_use]
pub fn overlay_mark_from_url(url: Option<&str>, storage: &str) -> Option<OverlayMark> {
    let (head, mark) = name_and_mark(in_bucket(url?, storage)?.strip_prefix("affiliate/m/")?)?;
    let rest = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    let first = head.bytes().next()?;
    (first.is_ascii_alphanumeric() && head.bytes().all(rest)).then_some(mark)
}

/// What the screen draws: the importers' photos, and those that members uploaded since 2026-11-10
/// (`<13 digits>-<1 to 8 letters or digits>-i…`, also below `bulk/` and `api/`).
#[must_use]
pub fn drawn_mark_from_url(url: Option<&str>, storage: &str) -> Option<OverlayMark> {
    if let Some(imported) = overlay_mark_from_url(url, storage) {
        return Some(imported);
    }
    let (head, mark) = name_and_mark(in_bucket(url?, storage)?)?;
    let head = match head.split_once('/') {
        None => head,
        Some((folder, name)) => {
            let known = ["bulk", "api"]
                .iter()
                .any(|f| folder.eq_ignore_ascii_case(f));
            known.then_some(name)?
        }
    };
    let (stamp, rand) = head.split_once('-')?;
    let member = stamp.len() == 13
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && (1..=8).contains(&rand.len())
        && rand.bytes().all(|b| b.is_ascii_alphanumeric());
    member.then_some(mark)
}

/// Whether the address is that of an importer's photo without a mark.
#[must_use]
pub fn is_overlay_image_url(url: Option<&str>, storage: &str) -> bool {
    overlay_mark_from_url(url, storage).is_some()
}

fn in_bucket<'a>(url: &'a str, storage: &str) -> Option<&'a str> {
    let host = storage.trim_end_matches('/');
    if host.is_empty() {
        return None;
    }
    url.strip_prefix(host)?
        .strip_prefix("/storage/v1/object/public/listings/")
}

/// Splits `<head>-i<ink><ink>-<width>x<height>[-h<16 hex>].webp`, in any case.
fn name_and_mark(name: &str) -> Option<(&str, OverlayMark)> {
    let name = without_ending(name, ".webp")?;
    let name = match name
        .len()
        .checked_sub(18)
        .and_then(|at| name.split_at_checked(at))
    {
        Some((before, hash)) if is_hash_part(hash) => before,
        _ => name,
    };
    let (name, height) = name.rsplit_once(['x', 'X'])?;
    let (name, width) = name.rsplit_once('-')?;
    let (head, inks) = name.rsplit_once('-')?;
    let &[b'i' | b'I', cover, contain] = inks.as_bytes() else {
        return None;
    };
    let mark = OverlayMark {
        cover: MarkInk::of_letter(cover)?,
        contain: MarkInk::of_letter(contain)?,
        width: side(width)?,
        height: side(height)?,
    };
    Some((head, mark))
}

fn without_ending<'a>(name: &'a str, ending: &str) -> Option<&'a str> {
    let (name, last) = name.split_at_checked(name.len().checked_sub(ending.len())?)?;
    last.eq_ignore_ascii_case(ending).then_some(name)
}

fn is_hash_part(text: &str) -> bool {
    let hash = text.strip_prefix("-h").or_else(|| text.strip_prefix("-H"));
    hash.is_some_and(is_hash)
}

fn is_hash(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// One to five digits, above 0.
fn side(digits: &str) -> Option<u32> {
    let plain = (1..=5).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    digits.parse().ok().filter(|&side| plain && side > 0)
}

/// The path in the bucket `listings` for an importer's photo.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn overlay_image_path(
    slug: &str,
    cover: MarkInk,
    contain: MarkInk,
    w: f64,
    h: f64,
    hash: Option<&str>,
    stamp: &str,
    rand: &str,
) -> String {
    let mut safe = String::with_capacity(slug.len());
    let mut replaced = false;
    for c in slug.chars() {
        let keep = c.is_ascii_alphanumeric() || c == '-';
        if keep {
            safe.push(c);
        } else if !replaced {
            safe.push('-');
        }
        replaced = !keep;
    }
    // Cut after the ends are cleaned, so the name may end in a dash again.
    let safe = safe.trim_matches('-');
    let safe = match safe.get(..60).unwrap_or(safe) {
        "" => "img",
        safe => safe,
    };
    let hash = hash
        .filter(|hash| is_hash(hash))
        .map_or(String::new(), |hash| {
            format!("-h{}", hash.to_ascii_lowercase())
        });
    let (cover, contain) = (cover.letter(), contain.letter());
    let (w, h) = (to_string(round(w)), to_string(round(h)));
    format!("affiliate/m/{safe}-{stamp}-{rand}-i{cover}{contain}-{w}x{h}{hash}.webp")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    struct Path {
        slug: String,
        cover: MarkInk,
        contain: MarkInk,
        w: f64,
        h: f64,
        hash: Option<String>,
        path: String,
    }

    /// Recorded by `oracle/pure.ts`; `ENO_SL21_MARKS` names the full recording. A line is `[storage, url, overlay, drawn]` or a path.
    #[test]
    fn as_the_typescript() {
        let more =
            std::env::var("ENO_SL21_MARKS").map(|path| std::fs::read_to_string(path).unwrap());
        let cases = include_str!("../tests/fixtures/shared-lib-21-marks.jsonl");
        let (mut read, mut drawn, mut paths) = (0, 0, 0);
        for line in cases.lines().chain(more.iter().flat_map(|m| m.lines())) {
            if line.starts_with('{') {
                let p: Path = serde_json::from_str(line).unwrap();
                let hash = p.hash.as_deref();
                let got = overlay_image_path(&p.slug, p.cover, p.contain, p.w, p.h, hash, "s", "r");
                assert_eq!(got, p.path, "{line}");
                paths += 1;
                continue;
            }
            let (storage, url, want): (String, Option<String>, [Value; 2]) = {
                let (storage, url, a, b) = serde_json::from_str(line).unwrap();
                (storage, url, [a, b])
            };
            let url = url.as_deref();
            let got = [
                json!(overlay_mark_from_url(url, &storage)),
                json!(drawn_mark_from_url(url, &storage)),
            ];
            assert_eq!(got, want, "{line}");
            assert_eq!(is_overlay_image_url(url, &storage), !want[0].is_null());
            read += 1;
            drawn += usize::from(!want[1].is_null());
        }
        assert!(
            read > 200 && drawn > 40 && paths > 40,
            "{read} {drawn} {paths}"
        );
    }
}
