//! `src/lib/schools/job-logos.ts`: the logos of employers that /schools already shows, for the jobs on the browse map.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_db::Db;
use indexmap::{IndexMap, IndexSet};
use regress::Regex;
use serde_json::{Map, Value, json};

use crate::job_match::job_school_id;
use crate::logic::norm_employer;
use crate::logos::school_logo;

/// `None` only if the pattern is broken: the test below would fail.
static CLOSING: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\s*\([^()]*\)\s*$").ok());
static LEADING: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Z]{2,6}\s+[-–]\s+").ok());

fn without(pattern: &LazyLock<Option<Regex>>, text: &str) -> String {
    let found = pattern.as_ref().and_then(|pattern| pattern.find(text));
    let Some(found) = found else {
        return text.to_owned();
    };
    let (before, after) = (text.get(..found.start()), text.get(found.end()..));
    [before, after].into_iter().flatten().collect()
}

/// The ways one posting writes one school: as it stands, without a closing "(SSV)", and past a leading "CIS - ".
fn employer_names(employer: &str) -> IndexSet<String> {
    let bare = without(&CLOSING, employer);
    let past = without(&LEADING, &bare);
    let names = [employer.to_owned(), bare, past].into_iter();
    names.filter(|name| !name.is_empty()).collect()
}

/// How a job finds its employer's logo in the map's answer.
#[must_use]
pub fn logo_key(employer: &str, city: &str) -> String {
    format!("{employer}|{city}")
}

/// `jobLogos` for `(employer, city)`: `<slug>.webp?v=<stamp>` by [`logo_key`]. A failed read costs the logos only.
pub async fn job_logos(db: &Db, jobs: &[(String, String)]) -> IndexMap<String, String> {
    let names = jobs
        .iter()
        .flat_map(|(employer, _)| employer_names(employer));
    let names = names.map(|name| norm_employer(Some(&name)));
    let names: IndexSet<String> = names.filter(|name| !name.is_empty()).collect();
    if names.is_empty() {
        return IndexMap::new();
    }
    let names: Vec<String> = names.into_iter().collect();
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT a.alias, s.slug FROM "SchoolAlias" a JOIN "School" s ON s.id = a."schoolId"
           WHERE a.alias = ANY($1) AND s.status = 'active'"#,
    )
    .bind(names);
    match rows.fetch_all(db).await {
        Ok(rows) => {
            let by_alias = rows.into_iter().map(|(alias, slug)| (alias, json!(slug)));
            logos_of(jobs, &Value::Object(by_alias.collect()))
        }
        Err(error) => {
            tracing::warn!(%error, "the employers' logos could not be read");
            IndexMap::new()
        }
    }
}

fn logos_of(jobs: &[(String, String)], by_alias: &Value) -> IndexMap<String, String> {
    let nobody = Value::Object(Map::new());
    let mut out = IndexMap::new();
    for (employer, city) in jobs {
        let school = employer_names(employer).iter().find_map(|name| {
            let job = json!({ "employer": name, "city": city });
            job_school_id(&job, &nobody, by_alias)
        });
        if let Some(slug) = school
            && let Some(stamp) = school_logo(&slug)
        {
            out.insert(logo_key(employer, city), format!("{slug}.webp?v={stamp}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_posting_writes_a_school_in_up_to_three_ways() {
        let names = |employer| employer_names(employer).into_iter().collect::<Vec<_>>();
        assert_eq!(names("ILA"), ["ILA"]);
        assert_eq!(
            names("SSV - Saigon Star (SSV) "),
            [
                "SSV - Saigon Star (SSV) ",
                "SSV - Saigon Star",
                "Saigon Star"
            ]
        );
        assert_eq!(names("A (b) c"), ["A (b) c"]);
        assert_eq!(names("cis - x"), ["cis - x"]);
        assert!(names("").is_empty());
    }

    #[test]
    fn a_logo_needs_the_exact_name_the_city_and_a_stamp() {
        let by_alias = json!({ "ila": "ila-vietnam", "nowhere": "no-such-school" });
        let job = |employer: &str, city: &str| (employer.to_owned(), city.to_owned());
        let jobs = [
            job("CIS - ILA (HCMC)", "Hồ Chí Minh"),
            job("ILA", "Hà Nội"),
            job("ILA Centre", "Hồ Chí Minh"),
            job("Nowhere", "Hồ Chí Minh"),
        ];
        let found = logos_of(&jobs, &by_alias);
        let keys: Vec<&String> = found.keys().collect();
        assert_eq!(keys, ["CIS - ILA (HCMC)|Hồ Chí Minh"]);
    }
}
