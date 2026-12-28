//! `src/lib/goplus-listing.ts`; unit `area:listings#3`, note `area-listings-3.md`.
//!
//! Only `goplusRoomPageUrl` and the note for tenants are here, which the routes read. The rest of the TypeScript file serves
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

/// `GOPLUS_TENANT_NOTE_EN`: GoPlus lets its apartments to Vietnamese tenants only.
pub const GOPLUS_TENANT_NOTE_EN: &str =
    "Vietnamese tenants only. This apartment is not available to foreigners.";
/// `GOPLUS_TENANT_NOTE_VI`
pub const GOPLUS_TENANT_NOTE_VI: &str =
    "Chỉ dành cho khách thuê Việt Nam. Căn hộ này không cho người nước ngoài thuê.";

/// `goplusTenantNoteApplies`: an apartment of the official GoPlus shop, not one of its shopfronts.
#[must_use]
pub fn tenant_note_applies(
    external_id: Option<&str>,
    subcategory_slug: Option<&str>,
    official_partner: bool,
) -> bool {
    official_partner
        && subcategory_slug == Some("apartment-rental")
        && external_id.and_then(room_id_of).is_some()
}

/// `withGoplusTenantNote`, for a listing that [`tenant_note_applies`] to: the note stands before the description. Said when read, never
/// stored.
#[must_use]
pub fn with_tenant_note(text: &str, vietnamese: bool) -> String {
    let note = if vietnamese {
        GOPLUS_TENANT_NOTE_VI
    } else {
        GOPLUS_TENANT_NOTE_EN
    };
    if text.is_empty() {
        note.to_owned()
    } else {
        format!("{note}\n\n{text}")
    }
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

    /// `[externalId, subcategorySlug, officialPartner, text, lang, answer]` a line, from `area-listings-1/oracle/note.ts`.
    #[test]
    fn the_note_for_tenants_is_the_typescripts() -> Result<(), serde_json::Error> {
        type Line = (Option<String>, Option<String>, bool, String, String, String);
        let recorded = include_str!("../tests/fixtures/goplus-tenant-note.jsonl");
        for line in recorded.lines() {
            let (id, sub, partner, text, lang, expected): Line = serde_json::from_str(line)?;
            let got = if tenant_note_applies(id.as_deref(), sub.as_deref(), partner) {
                with_tenant_note(&text, lang == "vi")
            } else {
                text
            };
            assert_eq!(got, expected, "{line}");
        }
        assert_eq!(recorded.lines().count(), 120);
        Ok(())
    }
}
