//! `src/lib/mcp/skills.ts`; unit `area:mcp#3`, note `area-mcp-3.md`.
//!
//! The texts, their digests and sizes are exported from the TypeScript into
//! `rust/contract/mcp-skills.json`.

use crate::mcp_docs_server_card::SkillScope;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

const MIME: &str = "text/markdown";

#[derive(Clone, Debug, Serialize)]
pub struct SkillContent {
    pub uri: &'static str,
    #[serde(rename = "mimeType")]
    pub mime_type: &'static str,
    pub text: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkillRead {
    pub contents: [SkillContent; 1],
}

#[derive(Clone, Debug, Serialize)]
pub struct SkillFile {
    pub uri: String,
    pub digest: String,
    pub size: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Frontmatter {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkillEntry {
    pub uri: String,
    pub frontmatter: Frontmatter,
    pub resources: Vec<SkillFile>,
}

#[derive(Deserialize)]
struct Exported {
    name: String,
    description: String,
    ads: bool,
    uri: String,
    digest: String,
    size: usize,
    text: String,
}

#[derive(Default, Deserialize)]
struct Contract {
    skills: Vec<Exported>,
}

struct Built {
    ads: bool,
    text: String,
    entry: SkillEntry,
}

/// The file is compiled in and the tests read it, so the empty fallback is never served.
static BUILT: LazyLock<Vec<Built>> = LazyLock::new(|| {
    let contract: Contract =
        serde_json::from_str(include_str!("../../../contract/mcp-skills.json")).unwrap_or_default();
    contract
        .skills
        .into_iter()
        .map(|s| Built {
            ads: s.ads,
            text: s.text,
            entry: SkillEntry {
                uri: s.uri.clone(),
                frontmatter: Frontmatter {
                    name: s.name,
                    description: s.description,
                },
                resources: vec![SkillFile {
                    uri: s.uri,
                    digest: s.digest,
                    size: s.size,
                }],
            },
        })
        .collect()
});

fn served(s: SkillScope) -> impl Iterator<Item = &'static Built> {
    BUILT.iter().filter(move |b| !b.ads || s.ads)
}

fn find(uri: Option<&str>, s: SkillScope) -> Option<&'static Built> {
    let uri = uri?;
    served(s).find(|b| b.entry.uri == uri)
}

/// `skills/list`.
pub fn list_skills(s: SkillScope) -> Vec<&'static SkillEntry> {
    served(s).map(|b| &b.entry).collect()
}

/// `skills/get`; a `uri` that is not a string is `None`.
pub fn get_skill(uri: Option<&str>, s: SkillScope) -> Option<&'static SkillEntry> {
    find(uri, s).map(|b| &b.entry)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillResourceRow {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
    pub size: usize,
}

/// `resources/list` rows for the skill files.
pub fn skill_resource_list(s: SkillScope) -> Vec<SkillResourceRow> {
    served(s)
        .map(|b| SkillResourceRow {
            uri: b.entry.uri.clone(),
            name: b.entry.frontmatter.name.clone(),
            description: b.entry.frontmatter.description.clone(),
            mime_type: MIME.to_owned(),
            size: b.text.len(),
        })
        .collect()
}

/// `resources/read` for a skill file.
pub fn read_skill(uri: Option<&str>, s: SkillScope) -> Option<SkillRead> {
    find(uri, s).map(|b| SkillRead {
        contents: [SkillContent {
            uri: &b.entry.uri,
            mime_type: MIME,
            text: &b.text,
        }],
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn answers_as_the_typescript() {
        let cases = include_str!("../tests/fixtures/mcp_skills.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let s = SkillScope {
                ads: case["ads"].as_bool().unwrap(),
            };
            let uri = case["uri"].as_str();
            let got = match case["fn"].as_str().unwrap() {
                "list" => serde_json::to_string(&list_skills(s)),
                "rows" => serde_json::to_string(&skill_resource_list(s)),
                "get" => serde_json::to_string(&get_skill(uri, s)),
                _ => serde_json::to_string(&read_skill(uri, s)),
            }
            .unwrap();
            assert_eq!(got, case["out"].as_str().unwrap(), "{line}");
            n += 1;
        }
        assert!(n > 40, "{n}");
    }

    #[test]
    fn sizes_are_bytes_of_the_text() {
        let all = SkillScope { ads: true };
        assert_eq!(list_skills(all).len(), 4);
        assert_eq!(list_skills(SkillScope { ads: false }).len(), 3);
        for b in BUILT.iter() {
            assert_eq!(b.entry.resources[0].size, b.text.len());
        }
    }
}
