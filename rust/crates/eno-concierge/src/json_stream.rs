//! `src/lib/concierge/json-stream.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct KeyError {}

#[derive(Clone, Debug)]
pub struct Member {
    pub key: String,
    pub raw: String,
    pub complete: bool,
}

pub fn top_level_members(json: &str) -> Result<Vec<Member>, KeyError> {
    todo!()
}

pub fn partial_text(raw: &str) -> String {
    todo!()
}
