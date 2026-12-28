//! `src/lib/teachers/check-in-copy.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! The words of the teachers' weekly check-in. Nothing here can mark a profile sold.

use eno_base::teachers_alert_copy::Bi;

/// The type of the bell row.
pub const CHECK_IN_TYPE: &str = "teacher_checkin";

pub const CHECK_IN_URL: &str = "/teachers/check-in";

/// Asked at most once in so many days, and not before a profile is this old or this soon after a "yes".
pub const CHECK_IN_EVERY_DAYS: i64 = 7;

pub const CHECK_IN_TITLE: &str =
    "Hồ sơ giáo viên: kiểm tra hằng tuần · Your teacher profile: weekly check-in";

/// What the profile offers: the question follows it.
#[derive(Clone, Debug)]
pub struct CheckInOffer<'a> {
    pub job_types: &'a [String],
    pub cover_open: bool,
}

/// The week's question. It names cover whenever cover is on, because "yes" confirms the free periods too.
pub fn check_in_question(t: &CheckInOffer<'_>) -> Bi {
    let wants = |name: &str| t.job_types.iter().any(|j| j == name);
    if wants("fulltime") || wants("parttime") {
        if t.cover_open {
            Bi {
                en: "Still looking for a teaching job — and free for cover lessons?",
                vi: "Bạn vẫn đang tìm việc dạy — và vẫn rảnh để dạy thay?",
            }
        } else {
            Bi {
                en: "Still looking for a teaching job?",
                vi: "Bạn vẫn đang tìm việc dạy?",
            }
        }
    } else if wants("private") {
        if t.cover_open {
            Bi {
                en: "Still taking private students — and free for cover lessons?",
                vi: "Bạn vẫn nhận học viên dạy kèm — và vẫn rảnh để dạy thay?",
            }
        } else {
            Bi {
                en: "Still taking private students?",
                vi: "Bạn vẫn nhận học viên dạy kèm?",
            }
        }
    } else if t.cover_open {
        Bi {
            en: "Still free for cover lessons?",
            vi: "Bạn vẫn rảnh để dạy thay?",
        }
    } else {
        Bi {
            en: "Still available to teach?",
            vi: "Bạn vẫn sẵn sàng đi dạy?",
        }
    }
}

/// The body of the bell row, in both languages.
pub fn check_in_body(t: &CheckInOffer<'_>) -> String {
    let q = check_in_question(t);
    format!(
        "{} Nhấn để trả lời — hồ sơ của bạn vẫn hiển thị. · {} Tap to answer — your profile stays up.",
        q.vi, q.en
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::cv_store::recorded;

    #[test]
    fn the_words_of_the_typescript() {
        let constants = json!([
            crate::cv_store::MAX_CV_BYTES,
            CHECK_IN_TYPE,
            CHECK_IN_URL,
            CHECK_IN_EVERY_DAYS,
            CHECK_IN_TITLE
        ]);
        assert_eq!(constants, recorded("constants")[0]["out"]);
        let cases = recorded("question");
        assert_eq!(cases.len(), 16);
        for case in cases {
            let job_types: Vec<String> =
                serde_json::from_value(case["in"]["jobTypes"].clone()).unwrap();
            let offer = CheckInOffer {
                job_types: &job_types,
                cover_open: case["in"]["coverOpen"] == true,
            };
            let q = check_in_question(&offer);
            assert_eq!(
                json!([q.en, q.vi, check_in_body(&offer)]),
                case["out"],
                "{case}"
            );
        }
    }
}
