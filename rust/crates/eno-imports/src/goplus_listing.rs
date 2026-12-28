//! `src/lib/goplus-listing.ts`; unit `area:listings#3`, note `area-listings-3.md`.
//!
//! Only `goplusRoomPageUrl` is here: `GET /api/listings/[id]/goplus-link` is its one server route. The rest of the TypeScript file serves
//! the partner importer (`scripts/import-goplus.ts`) and the listing page, which both stay TypeScript.

/// GoPlus's own page for one room, from a stored `externalId` (`goplus:<24 hex>`); anything else has none.
///
/// The address is always on goplus.com.vn: only the 24 checked characters come from the row.
pub fn room_page_url(external_id: Option<&str>) -> Option<String> {
    let id = room_id_of(external_id?)?;
    Some(format!("https://goplus.com.vn/phong/{id}"))
}

/// `goplusRoomIdOf`: `^goplus:([a-f0-9]{24})$`, lower case only, nothing before or after (no trailing newline either).
fn room_id_of(external_id: &str) -> Option<&str> {
    external_id
        .strip_prefix("goplus:")
        .filter(|id| id.len() == 24 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from the TypeScript by `fleet` oracle `area-listings-3/oracle/url.ts`: `[externalId, url]` a line.
    const RECORDED: &str = include_str!("../tests/fixtures/goplus-room-page-url.jsonl");

    #[test]
    fn answers_as_the_typescript_does() -> Result<(), serde_json::Error> {
        let (mut cases, mut answered) = (0, 0);
        for line in RECORDED.lines() {
            let (input, url): (Option<String>, Option<String>) = serde_json::from_str(line)?;
            assert_eq!(room_page_url(input.as_deref()), url, "input: {input:?}");
            cases += 1;
            answered += usize::from(url.is_some());
        }
        // A cut or emptied recording must not pass.
        assert!(
            cases > 800 && answered > 30,
            "{cases} cases, {answered} answered"
        );
        Ok(())
    }
}
