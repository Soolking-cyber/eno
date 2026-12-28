//! The spellings of a place (`geo-boundary.ts`, `vn-ward-pairs.ts`, `geo.ts`).

use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim};
use regress::Regex;

/// `v.normalize('NFC').trim().toLowerCase()`
pub(crate) fn fold(s: &str) -> String {
    to_lower_case(trim(&nfc(s)))
}

/// `s.replace(/\s+/g, ' ')`
pub(crate) fn one_spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        let space = is_space(c);
        if !space {
            out.push(c);
        } else if !in_space {
            out.push(' ');
        }
        in_space = space;
    }
    out
}

/// Without accents, `đ` as `d`, lower case.
pub(crate) fn bare(s: &str) -> String {
    let marks = '\u{300}'..='\u{36f}';
    let letters: String = nfd(s)
        .chars()
        .filter(|c| !marks.contains(c))
        .map(|c| if matches!(c, 'đ' | 'Đ') { 'd' } else { c })
        .collect();
    to_lower_case(&letters)
}

/// `normalizePlace`: `bare`, letters and digits of ASCII only.
#[must_use]
pub fn normalize_place(s: &str) -> String {
    bare(s)
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Ward,
    District,
}

/// `boundaryCacheKey`: the primary key of "GeoBoundary".
pub(crate) fn cache_key(kind: Kind, name: &str, province: &str) -> String {
    let norm = |s: &str| one_spaced(&fold(s));
    let kind = match kind {
        Kind::Ward => "ward",
        Kind::District => "district",
    };
    format!("{kind}|{}|{}", norm(province), norm(name))
}

/// The expressions of the TypeScript source, word for word.
pub(crate) struct Patterns {
    gloss: Regex,
    abbreviated_city: Regex,
    has_prefix: Regex,
    pub ward_level: Regex,
    pub country_of_search: Regex,
    pub country_of_google: Regex,
    pub city_before: Regex,
    pub city_after: Regex,
}

impl Patterns {
    pub(crate) fn new() -> Result<Self, String> {
        let regex = |source: &str, flags: &str| {
            Regex::with_flags(source, flags).map_err(|error| format!("{source}: {error}"))
        };
        Ok(Self {
            gloss: regex(r"\s*\([^)]*\)\s*$", "")?,
            abbreviated_city: regex(r"^TP\.?\s+", "i")?,
            has_prefix: regex(r"^(Quận|Huyện|Thành phố|TP|Thị xã|TX)(?:\s|$)", "i")?,
            ward_level: regex(
                r"^(phường|p\.|xã|thị\s*trấn|tt\.|ấp|thôn|khu\s*phố|kp\.|tổ\s*dân\s*phố|làng|bản)\s*",
                "i",
            )?,
            country_of_search: regex(r",\s*(Việt Nam|Vietnam|Viet Nam)$", "i")?,
            country_of_google: regex(r",?\s*Vietnam$", "i")?,
            city_before: regex(r"^(thanh pho\s+|tp\.\s*|tp\s+)", "")?,
            city_after: regex(r"\s+city$", "")?,
        })
    }

    /// `districtQueryAliases`: the names OpenStreetMap may know a curated district by, best first.
    fn district_aliases(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let push = |out: &mut Vec<String>, name: &str| {
            let name = trim(name);
            let same = |known: &String| to_lower_case(known) == to_lower_case(name);
            if !name.is_empty() && !out.iter().any(same) {
                out.push(name.to_owned());
            }
        };
        let without_gloss = replaced(&self.gloss, name, "");
        let plain = trim(&without_gloss);
        if self.has_prefix.find(plain).is_none() {
            for prefix in ["Quận ", "Huyện ", "Thành phố ", ""] {
                push(&mut out, &format!("{prefix}{plain}"));
            }
            if name != plain {
                push(&mut out, name);
            }
            return out;
        }
        out.push(name.to_owned());
        push(&mut out, plain);
        push(
            &mut out,
            &replaced(&self.abbreviated_city, plain, "Thành phố "),
        );
        out
    }

    /// `districtQueryCandidates`: what to ask, and the name the answer must have. The province first, then the country.
    pub(crate) fn district_candidates(&self, name: &str, province: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let aliases = self.district_aliases(name);
        for scope in [province, "Việt Nam"] {
            for alias in aliases.iter().take(3) {
                let query = format!("{alias}, {scope}");
                if !out.iter().any(|(known, _)| *known == query) {
                    out.push((query, alias.clone()));
                }
            }
        }
        out.truncate(6);
        out
    }
}

/// `text.replace(regex, with)` for an expression without `g`: the first match only.
pub(crate) fn replaced(regex: &Regex, text: &str, with: &str) -> String {
    match regex.find(text) {
        Some(found) => {
            let range = found.range();
            format!("{}{with}{}", &text[..range.start], &text[range.end..])
        }
        None => text.to_owned(),
    }
}
