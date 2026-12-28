//! `src/lib/teachers/surface.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! The teacher pages live on eno.vn; eno.forum sends every one of them there. The redirects themselves are not here.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::to_lower_case;

pub const TEACHER_SURFACE_ORIGIN: &str = "https://eno.vn";

pub const TEACHER_SIGNUP_ORIGIN: &str = "https://teacher.eno.vn";

pub const FORUM_TEACHER_HOST: &str = "teacher.eno.forum";

/// A folder of teacher pages, and whether the folder's own address is one too: `/teachers` is not.
pub const TEACHER_SURFACE_PREFIXES: [(&str, bool); 4] = [
    ("/c/teachers", true),
    ("/teachers", false),
    ("/schools", true),
    ("/classroom", true),
];

#[must_use]
pub fn teacher_surface_url(path: &str) -> String {
    format!("{TEACHER_SURFACE_ORIGIN}{path}")
}

/// Capitals do not matter. An empty part ("/schools/", "/schools//a") makes it no page.
#[must_use]
pub fn is_teacher_surface_path(p: &str) -> bool {
    let path = to_lower_case(p);
    TEACHER_SURFACE_PREFIXES
        .iter()
        .any(|(prefix, root)| match path.strip_prefix(prefix) {
            Some("") => *root,
            Some(rest) => rest
                .strip_prefix('/')
                .is_some_and(|rest| rest.split('/').all(|part| !part.is_empty())),
            None => false,
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `oracle/pure.ts` recorded them.
    #[test]
    fn paths_as_the_typescript() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-surface.json"
        ))
        .unwrap();
        assert_eq!(
            cases["constants"],
            serde_json::json!([
                TEACHER_SURFACE_ORIGIN,
                TEACHER_SIGNUP_ORIGIN,
                FORUM_TEACHER_HOST,
                TEACHER_SURFACE_PREFIXES
            ])
        );
        let paths = cases["paths"].as_array().unwrap();
        assert!(paths.len() > 100);
        for case in paths {
            let path = case[0].as_str().unwrap();
            assert_eq!(is_teacher_surface_path(path), case[1], "{path:?}");
            assert_eq!(teacher_surface_url(path), case[2]);
        }
    }

    #[test]
    fn lines_as_the_typescript() {
        use crate::teachers_thread_lines as l;
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-surface.json"
        ))
        .unwrap();
        assert_eq!(
            cases["lines"],
            serde_json::json!([
                l::TEACHER_SHARED_PHONE_LINE,
                l::TEACHER_SHARED_LINE,
                l::TEACHER_SHARE_STOPPED_LINE,
                l::TEACHER_VIDEO_SENT_LINE,
                l::TEACHER_VIDEO_STOPPED_LINE,
                l::TEACHER_VIDEO_ASK_LINE
            ])
        );
    }
}
