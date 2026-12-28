//! `src/lib/teachers/visa-mention.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::fold::fold;
use regress::Regex;

struct Rules {
    /// "v.i.s.a": letters with a mark between them.
    spelled: Regex,
    visa: Regex,
    thi_thuc: Regex,
    other_scripts: Regex,
}

/// `None` only if one does not compile, and a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    Some(Rules {
        spelled: re(r"(^|[^a-z])((?:[a-z][._*-]){2,}[a-z])(?![a-z])", "")?,
        visa: re(r"(^|[^a-z])(e-?)?visas?([^a-z]|$)", "")?,
        thi_thuc: re(r"thi[\s._*-]*thuc", "")?,
        other_scripts: re("비자|签证|簽證|ビザ|виза", "i")?,
    })
});

/// Whether a text speaks of visas, in any of the ways teachers write it. eno.vn may not offer visa services, and a profile that does looks
/// as if it did.
#[must_use]
pub fn teacher_visa_mention(raw: &str) -> bool {
    let Some(rules) = RULES.as_ref() else {
        return true;
    };
    let folded = fold(raw);
    let spelled = rules.spelled.replace_all_with(&folded, |found| {
        // What stands before the word, and the word without its marks.
        let word = found.group(2).unwrap_or(0..0);
        let mut out = folded[found.start()..word.start].to_owned();
        out.extend(
            folded[word]
                .chars()
                .filter(|c| !matches!(c, '.' | '_' | '*' | '-')),
        );
        out
    });
    rules.visa.find(&spelled).is_some()
        || thi_thuc(&rules.thi_thuc, &folded)
        || rules.other_scripts.find(raw).is_some()
}

/// "thị thực", but not the food in "siêu thị thực phẩm".
fn thi_thuc(pattern: &Regex, folded: &str) -> bool {
    pattern.find_iter(folded).any(|found| {
        // The only white space left is the space.
        !folded[..found.start()].ends_with("sieu ")
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `oracle/pure.ts` recorded them. With `TEACHERS_10_FULL` (a folder) the whole recording, unpacked.
    #[test]
    fn mentions_as_the_typescript() {
        assert!(RULES.is_some());
        let text = std::env::var("TEACHERS_10_FULL").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_teachers-10-texts.json").to_owned(),
            |folder| std::fs::read_to_string(format!("{folder}/texts.json")).unwrap(),
        );
        let cases: Value = serde_json::from_str(&text).unwrap();
        let visa = cases["visa"].as_array().unwrap();
        assert!(visa.len() > 200);
        for case in visa {
            assert_eq!(
                teacher_visa_mention(case[0].as_str().unwrap()),
                case[1],
                "{case}"
            );
        }
    }
}
