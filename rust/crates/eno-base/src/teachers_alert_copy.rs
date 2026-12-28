//! `src/lib/teachers/alert-copy.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! A push takes the teacher's half, the bell row stores both.

/// One text in both languages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bi {
    pub en: &'static str,
    pub vi: &'static str,
}

pub const TEACHER_MESSAGE_TITLE: Bi = Bi {
    vi: "Bạn có tin nhắn mới về hồ sơ giáo viên",
    en: "New message about your teacher profile",
};

pub const TEACHER_MESSAGE_BODY: Bi = Bi {
    vi: "Mở để trả lời — có thể là lời mời dạy thay.",
    en: "Open to reply — it may be a cover-lesson request.",
};

pub const TEACHER_JOBS_TITLE: Bi = Bi {
    vi: "Việc làm phù hợp với bạn",
    en: "Jobs that match your profile",
};

pub const TEACHER_JOBS_BODY: Bi = Bi {
    vi: "Alex · eno.vn đã gửi cho bạn việc làm mới.",
    en: "Alex from eno.vn sent you new jobs.",
};

/// The stored form of the bell row.
pub fn composite(vi: &str, en: &str) -> String {
    format!("{vi} · {en}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_words_of_the_typescript() {
        let texts = [
            TEACHER_MESSAGE_TITLE,
            TEACHER_MESSAGE_BODY,
            TEACHER_JOBS_TITLE,
            TEACHER_JOBS_BODY,
        ];
        let rows = texts.map(|t| json!([t.vi, t.en, composite(t.vi, t.en)]));
        let recorded = crate::teachers_cover::recorded("alert");
        assert_eq!(json!(rows), recorded[0]["out"]);
    }
}
