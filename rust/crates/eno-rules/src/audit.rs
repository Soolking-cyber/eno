//! `src/lib/compliance/audit.ts`: the bytes that a row of the audit chain is a hash of. TypeScript and Rust write one chain, and nobody
//! notices one different byte before an auditor does.

/// A JSON value. Numbers are the text JavaScript writes for them, because writing one is not a rule but a library.
#[derive(Clone, Debug, PartialEq)]
pub enum Json<'a> {
    Null,
    Bool(bool),
    Number(&'a str),
    Text(&'a str),
    List(Vec<Json<'a>>),
    /// In any order, every name once. What JavaScript calls `undefined` is left out by the caller.
    Object(Vec<(&'a str, Json<'a>)>),
}

/// What a row commits to. A column that is not here can be changed later without a trace.
#[derive(Clone, Debug)]
pub struct Row<'a> {
    /// `toISOString()` of the same millisecond that is stored.
    pub occurred_at: &'a str,
    pub actor_type: &'a str,
    pub actor_id: Option<&'a str>,
    pub actor_ip: Option<&'a str>,
    pub action: &'a str,
    pub subject_type: &'a str,
    pub subject_id: &'a str,
    /// The value in memory. Postgres rewrites numbers and the order of names, so never the one read back.
    pub detail: Json<'a>,
    pub legal_basis: Option<&'a str>,
}

/// `rowHash` is the SHA-256 of this text in small hexadecimal digits. `previous` is the hash of the row before, none for the first.
#[must_use]
pub fn hash_input(previous: Option<&str>, row: Row<'_>) -> String {
    let mut text = previous.unwrap_or_default().to_owned();
    text.push('|');
    write(
        &mut text,
        &Json::Object(vec![
            ("occurredAt", Json::Text(row.occurred_at)),
            ("actorType", Json::Text(row.actor_type)),
            ("actorId", optional(row.actor_id)),
            ("actorIp", optional(row.actor_ip)),
            ("action", Json::Text(row.action)),
            ("subjectType", Json::Text(row.subject_type)),
            ("subjectId", Json::Text(row.subject_id)),
            ("detail", row.detail),
            ("legalBasis", optional(row.legal_basis)),
        ]),
    );
    text
}

fn optional(text: Option<&str>) -> Json<'_> {
    text.map_or(Json::Null, Json::Text)
}

/// `canonicalJson`: names in the order of their UTF-16 units at every depth, no spaces.
#[must_use]
pub fn canonical_json(value: &Json<'_>) -> String {
    let mut text = String::new();
    write(&mut text, value);
    text
}

fn write(out: &mut String, value: &Json<'_>) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(text) => out.push_str(text),
        Json::Text(text) => quote(out, text),
        Json::List(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write(out, item);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            let mut entries: Vec<_> = entries.iter().collect();
            entries.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            out.push('{');
            for (at, (name, value)) in entries.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                quote(out, name);
                out.push(':');
                write(out, value);
            }
            out.push('}');
        }
    }
}

/// `JSON.stringify` of a string.
fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_as_javascript_sorts_them() {
        let one = |name| (name, Json::Number("1"));
        for (value, expected) in [
            (Json::Object(vec![one("b"), one("a")]), r#"{"a":1,"b":1}"#),
            (Json::Object(vec![one("10"), one("9")]), r#"{"10":1,"9":1}"#),
            // By bytes it would be the other way round.
            (
                Json::Object(vec![one("～"), one("😀")]),
                r#"{"😀":1,"～":1}"#,
            ),
            (
                Json::Object(vec![("x", Json::Object(vec![one("z"), one("y")]))]),
                r#"{"x":{"y":1,"z":1}}"#,
            ),
            (
                Json::List(vec![Json::Number("3"), Json::Null, Json::Bool(false)]),
                "[3,null,false]",
            ),
        ] {
            assert_eq!(canonical_json(&value), expected);
        }
    }

    #[test]
    fn text_is_escaped_as_javascript_does() {
        let text = "\"\\/\u{8}\u{c}\n\r\t\u{1}\u{1f}\u{7f}\u{2028}é😀";
        let expected = "\"\\\"\\\\/\\b\\f\\n\\r\\t\\u0001\\u001f\u{7f}\u{2028}é😀\"";
        assert_eq!(canonical_json(&Json::Text(text)), expected);
    }

    #[test]
    fn every_column_is_in_the_text_and_an_absent_one_is_null() {
        let row = Row {
            occurred_at: "2026-12-25T01:02:03.004Z",
            actor_type: "system",
            actor_id: None,
            actor_ip: Some("203.0.113.9"),
            action: "identity.verified",
            subject_type: "profile",
            subject_id: "p1",
            detail: Json::Object(vec![("b", Json::Null), ("a", Json::Bool(true))]),
            legal_basis: None,
        };
        let payload = r#"{"action":"identity.verified","actorId":null,"actorIp":"203.0.113.9","actorType":"system","detail":{"a":true,"b":null},"legalBasis":null,"occurredAt":"2026-12-25T01:02:03.004Z","subjectId":"p1","subjectType":"profile"}"#;
        assert_eq!(hash_input(None, row.clone()), format!("|{payload}"));
        assert_eq!(hash_input(Some("ab"), row), format!("ab|{payload}"));
    }
}
