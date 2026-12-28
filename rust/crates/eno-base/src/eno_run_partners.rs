//! `src/lib/eno-run-partners.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
//!
//! The shops that eno runs itself: customers chat with eno's staff there, and jobs may write to them as if they had no owner.
//!
//! ⛔ Such a shop is a pinned pair of shop and owner, and only while it is `officialPartner`: a shop's id alone would hand these powers to
//! whoever takes the shop over. ⛔ The owners' ids never reach a browser; `eno_run_sellers.rs` has the shops' ids alone.
#![warn(unused, clippy::all, clippy::todo)]

use std::{error, fmt};

use js_compat::json::stringify;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnoRunPartner<'a> {
    pub seller_id: &'a str,
    pub owner_profile_id: &'a str,
    pub name: &'a str,
}

/// The list of the TypeScript, to which a test holds it through `rust/contract/small-lists.json`.
pub const ENO_RUN_PARTNERS: [EnoRunPartner<'static>; 4] = [
    EnoRunPartner {
        seller_id: "cmt78nvif0000gpq48kvzmxjw",
        owner_profile_id: "a7dcc001-3521-4732-a07b-fda02d50b3b6",
        name: "CellphoneS",
    },
    EnoRunPartner {
        seller_id: "cmtr9qva90000glq44fkjs18b",
        owner_profile_id: "26101f3e-bb4a-45bc-8bf1-d2f0720e41cc",
        name: "Điện Thoại Vui",
    },
    EnoRunPartner {
        seller_id: "cmwgyb5m10000rjq4xxjkwwaz",
        owner_profile_id: "18e1fa7c-0a61-4441-9afa-4ed15ca35d25",
        name: "Hoàng Hà Mobile",
    },
    EnoRunPartner {
        seller_id: "cmwgyb5sl0001rjq4yuj9b2sq",
        owner_profile_id: "ea489372-35f3-4b81-9d91-d8ce5b840b4d",
        name: "ShopDunk",
    },
];

/// `isEnoRunPartner`: exactly one of the pairs, and flagged. The ids are compared as text, so the owner's in small letters.
#[must_use]
pub fn is_eno_run_partner(
    id: Option<&str>,
    owner_id: Option<&str>,
    official_partner: Option<bool>,
) -> bool {
    let pinned =
        |p: &EnoRunPartner<'_>| id == Some(p.seller_id) && owner_id == Some(p.owner_profile_id);
    official_partner == Some(true) && ENO_RUN_PARTNERS.iter().any(pinned)
}

/// The texts are those the TypeScript throws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairError {
    /// The pair as JSON.
    MalformedPair(String),
    NotATableAlias(String),
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedPair(pair) => write!(f, "eno-run partner pair malformed: {pair}"),
            Self::NotATableAlias(alias) => {
                write!(f, "enoRunPartnerSql: not a table alias: {alias}")
            }
        }
    }
}

impl error::Error for PairError {}

fn is_seller_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    (20..=40).contains(&id.len()) && id.bytes().all(plain)
}

/// A UUID in small letters.
fn is_profile_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// Nothing, or a name with its dot.
fn is_alias(alias: &str) -> bool {
    let Some(name) = alias.strip_suffix('.') else {
        return alias.is_empty();
    };
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// `enoRunPartnerSql` for any list. The ids go into the text of the statement, so the form of each is checked first.
pub fn eno_run_partner_sql_for(
    alias: &str,
    list: &[EnoRunPartner<'_>],
) -> Result<String, PairError> {
    if !is_alias(alias) {
        return Err(PairError::NotATableAlias(alias.to_owned()));
    }
    let malformed =
        |p: &&EnoRunPartner<'_>| !is_seller_id(p.seller_id) || !is_profile_id(p.owner_profile_id);
    if let Some(pair) = list.iter().find(malformed) {
        let pair = stringify(pair).unwrap_or_default();
        return Err(PairError::MalformedPair(pair));
    }
    if list.is_empty() {
        return Ok("FALSE".to_owned());
    }
    let tuples: Vec<String> = list
        .iter()
        .map(|p| format!("('{}', '{}'::uuid)", p.seller_id, p.owner_profile_id))
        .collect();
    let tuples = tuples.join(", ");
    Ok(format!(
        r#"(({alias}id, {alias}"ownerId") IN ({tuples}) AND {alias}"officialPartner")"#
    ))
}

/// The same rule as a condition on `"Seller"`, to stand beside `"ownerId" IS NULL`; `alias` with its dot, `s.`. It also takes the place of
/// `enoRunPartnerWhere`. ⚠️ NULL for a shop without an owner: never put NOT before it.
///
/// Where the TypeScript throws, which only a mistake in the code can cause, this logs an error and answers `FALSE`: no shop is eno's.
#[must_use]
pub fn eno_run_partner_sql(alias: &'static str) -> String {
    eno_run_partner_sql_for(alias, &ENO_RUN_PARTNERS).unwrap_or_else(|error| {
        tracing::error!(%error, "eno-run partners");
        "FALSE".to_owned()
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::expat_guides::recorded;
    use serde::Deserialize;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pair {
        seller_id: String,
        owner_profile_id: String,
        name: String,
    }

    impl Pair {
        fn borrowed(&self) -> EnoRunPartner<'_> {
            EnoRunPartner {
                seller_id: &self.seller_id,
                owner_profile_id: &self.owner_profile_id,
                name: &self.name,
            }
        }
    }

    #[derive(Deserialize)]
    struct Sql {
        alias: String,
        list: Option<Vec<Pair>>,
    }

    #[test]
    fn the_list_is_the_typescript_one() {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Lists {
            eno_run_partners: Vec<Pair>,
        }
        let lists: Lists =
            serde_json::from_str(include_str!("../../../contract/small-lists.json")).unwrap();
        let list: Vec<_> = lists.eno_run_partners.iter().map(Pair::borrowed).collect();
        assert_eq!(list, ENO_RUN_PARTNERS);
    }

    #[test]
    fn a_pinned_pair_as_in_typescript() {
        type Asked = (Option<String>, Option<String>, Option<bool>);
        let cases = recorded::<Asked, bool>("partner");
        assert!(cases.iter().filter(|(_, answer)| *answer).count() == 4);
        for ((id, owner, flag), answer) in cases {
            let got = is_eno_run_partner(id.as_deref(), owner.as_deref(), flag);
            assert_eq!(got, answer, "{id:?} {owner:?} {flag:?}");
        }
    }

    #[test]
    fn the_condition_as_in_typescript() {
        #[derive(Debug, Deserialize, PartialEq)]
        #[serde(rename_all = "camelCase")]
        enum Answer {
            Ok(String),
            Error(String),
        }
        let cases = recorded::<Sql, Answer>("sql");
        assert!(cases.len() > 40);
        for (asked, answer) in cases {
            let got = match &asked.list {
                Some(list) => {
                    let list: Vec<_> = list.iter().map(Pair::borrowed).collect();
                    eno_run_partner_sql_for(&asked.alias, &list)
                }
                None => eno_run_partner_sql_for(&asked.alias, &ENO_RUN_PARTNERS),
            };
            let got = got.map_or_else(|e| Answer::Error(e.to_string()), Answer::Ok);
            assert_eq!(got, answer, "{:?}", asked.alias);
        }
        let sql = eno_run_partner_sql_for("s.", &ENO_RUN_PARTNERS);
        assert_eq!(Ok(eno_run_partner_sql("s.")), sql);
        assert_eq!(eno_run_partner_sql("s; drop"), "FALSE");
    }
}
