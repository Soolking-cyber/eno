//! `src/lib/tools/content.ts`; unit `shared:lib/tools#1`, note `shared-lib_tools-1.md`.
//!
//! The spec rules (`validateToolSpec`) are not run here: the validator stays in the TypeScript, at carry and build time, and
//! Rust reads already checked JSON (answered question of `shared-lib_tools-2.md`). The review gate is run here. A tool is
//! handed out as its checked JSON; while the gate fails none is, as a failed build serves nothing.

use crate::rent_tools_registry::RentToolSlug;
use crate::tools_canonical::tool_digest;
use crate::tools_content_generated::tool_content;
use crate::tools_registry::{ToolEntry, tools};
use serde_json::{Map, Value};
use std::sync::LazyLock;

type Loaded = (&'static [ToolEntry], &'static Map<String, Value>);

static CHECKED: LazyLock<Result<Loaded, String>> = LazyLock::new(|| {
    let (entries, content) = (tools()?, tool_content()?);
    gate(entries, content)?;
    Ok((entries, content))
});

pub(crate) fn checked() -> Result<Loaded, String> {
    CHECKED.clone()
}

fn gate(entries: &[ToolEntry], content: &Map<String, Value>) -> Result<(), String> {
    for (slug, raw) in content {
        let declared = raw.get("slug").and_then(Value::as_str);
        if declared != Some(slug.as_str()) {
            let declared = declared.unwrap_or("undefined");
            return Err(format!("tools: {slug}.json declares slug \"{declared}\""));
        }
        // One address per tool: a generated one named like a hand-built tool would be the same tool twice.
        if RentToolSlug::ALL.iter().any(|r| r.as_str() == slug) {
            return Err(format!("tools: {slug} is a hand-built tool's address"));
        }
    }
    // A review is of this spec, not of a slug.
    for e in entries {
        if entries.iter().filter(|x| x.slug == e.slug).count() > 1 {
            return Err(format!("tools: {} is listed twice", e.slug));
        }
        let Some(raw) = content.get(e.slug) else {
            continue;
        };
        if e.reviewed.is_empty() {
            continue;
        }
        if e.reviewed_digest.is_empty() {
            return Err(format!(
                "tools: {} has a reviewed date but no reviewedDigest",
                e.slug
            ));
        }
        if e.reviewed_digest != tool_digest(raw) {
            return Err(format!(
                "tools: {} changed after its review ({}): it needs a new review",
                e.slug, e.reviewed
            ));
        }
    }
    Ok(())
}

/// The spec of a live entry: reviewed, with a digest, and with content.
fn live<'a>(e: &ToolEntry, content: &'a Map<String, Value>) -> Option<&'a Value> {
    if e.reviewed.is_empty() || e.reviewed_digest.is_empty() {
        return None;
    }
    content.get(e.slug)
}

fn find<'a>(
    slug: &str,
    entries: &[ToolEntry],
    content: &'a Map<String, Value>,
) -> Option<&'a Value> {
    live(entries.iter().find(|x| x.slug == slug)?, content)
}

/// A tool eno.vn shows, or `None`: unregistered, unreviewed or without its spec is a 404.
pub fn live_tool(slug: &str) -> Option<&'static Value> {
    let (entries, content) = checked().ok()?;
    find(slug, entries, content)
}

/// Every tool eno.vn shows, in the registry's order.
pub fn live_tools() -> Vec<(&'static ToolEntry, &'static Value)> {
    let Ok((entries, content)) = checked() else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|e| Some((e, live(e, content)?)))
        .collect()
}

/// A generated tool's address in a language: `/tools/<slug>`, and its `/vi` twin for Vietnamese.
pub fn tool_path(slug: &str, lang: &str) -> String {
    if lang == "vi" {
        format!("/vi/tools/{slug}")
    } else {
        format!("/tools/{slug}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::tools_registry::init_tools;
    use serde_json::json;

    fn recorded() -> Value {
        serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_tools-1-vectors.json"
        ))
        .unwrap()
    }

    /// True of any carry, so a new or newly reviewed tool needs no new fixture: the registry holds the TypeScript's digests.
    #[test]
    fn the_carried_tools_pass_the_gate() {
        assert_eq!(init_tools(), Ok(()));
        let (entries, content) = (tools().unwrap(), tool_content().unwrap());
        let mut registered: Vec<&str> = entries.iter().map(|e| e.slug).collect();
        let mut carried: Vec<&str> = content.keys().map(String::as_str).collect();
        registered.sort_unstable();
        carried.sort_unstable();
        assert_eq!(registered, carried);

        let reviewed: Vec<&str> = entries
            .iter()
            .filter(|e| !e.reviewed.is_empty())
            .map(|e| e.slug)
            .collect();
        assert!(!reviewed.is_empty());
        let live = live_tools();
        assert_eq!(
            live.iter().map(|(e, _)| e.slug).collect::<Vec<_>>(),
            reviewed
        );
        for (e, spec) in live {
            assert_eq!(spec["slug"], e.slug);
            assert_eq!(live_tool(e.slug), Some(spec));
        }
        assert!(live_tool("Missing").is_none());
        assert!(live_tool(&reviewed[0].to_uppercase()).is_none());
    }

    #[test]
    fn paths_as_the_typescript_writes_them() {
        let recorded = recorded();
        let slug = recorded["vectorSpec"]["slug"].as_str().unwrap();
        for row in recorded["paths"].as_array().unwrap() {
            assert_eq!(tool_path(slug, row[0].as_str().unwrap()), row[1]);
        }
    }

    #[test]
    fn digests_of_whole_specs() {
        let recorded = recorded();
        for (spec, digest) in [
            ("vectorSpec", "vectorDigest"),
            ("checklist", "checklistDigest"),
        ] {
            assert_eq!(tool_digest(&recorded[spec]), recorded[digest], "{spec}");
        }
    }

    fn entry(slug: &'static str, reviewed: &'static str, digest: &'static str) -> ToolEntry {
        ToolEntry {
            slug,
            published: "2026-11-23",
            reviewed,
            reviewed_digest: digest,
        }
    }

    #[test]
    fn the_gate() {
        let recorded = recorded();
        let spec = recorded["vectorSpec"].clone();
        let slug: &'static str = spec["slug"].as_str().unwrap().to_owned().leak();
        let digest: &'static str = recorded["vectorDigest"].as_str().unwrap().to_owned().leak();
        let content: Map<String, Value> = [(slug.to_owned(), spec.clone())].into_iter().collect();
        let good = [entry(slug, "2026-11-23", digest)];
        assert_eq!(gate(&good, &content), Ok(()));
        assert!(find(slug, &good, &content).is_some());

        assert_eq!(gate(&[], &content), Ok(()));
        assert!(find(slug, &[], &content).is_none());
        let unreviewed = [entry(slug, "", "")];
        assert_eq!(gate(&unreviewed, &content), Ok(()));
        assert!(find(slug, &unreviewed, &content).is_none());
        assert!(find(slug, &good, &Map::new()).is_none());
        assert_eq!(gate(&good, &Map::new()), Ok(()));

        let twice = [good[0].clone(), good[0].clone()];
        assert_eq!(
            gate(&twice, &content),
            Err(format!("tools: {slug} is listed twice"))
        );
        assert_eq!(
            gate(&[entry(slug, "2026-11-23", "")], &content),
            Err(format!(
                "tools: {slug} has a reviewed date but no reviewedDigest"
            ))
        );
        let mut changed = content.clone();
        changed[slug]["title"]["en"] = json!("Another title");
        assert_eq!(
            gate(&good, &changed),
            Err(format!(
                "tools: {slug} changed after its review (2026-11-23): it needs a new review"
            ))
        );
        let renamed: Map<String, Value> = [("other".to_owned(), spec)].into_iter().collect();
        assert_eq!(
            gate(&[], &renamed),
            Err(format!("tools: other.json declares slug \"{slug}\""))
        );
        let hand = "move-in-cost-calculator";
        let taken: Map<String, Value> = [(hand.to_owned(), json!({ "slug": hand }))]
            .into_iter()
            .collect();
        assert_eq!(
            gate(&[], &taken),
            Err(format!("tools: {hand} is a hand-built tool's address"))
        );
    }
}
