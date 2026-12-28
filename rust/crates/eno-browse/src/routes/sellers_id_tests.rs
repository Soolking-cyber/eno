//! The cookie, and the refusal that reaches no database. Answers and rows: the recording in `sellers_id_reviews_tests.rs`.
#![allow(clippy::unwrap_used)]

use axum::http::{HeaderMap, HeaderValue, header};

use super::*;

#[test]
fn the_lang_cookie_is_read_as_next_reads_it() {
    let read = |lines: &[&str]| {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append(header::COOKIE, HeaderValue::from_str(line).unwrap());
        }
        lang_cookie(&headers)
    };
    let some = |v: &str| Some(v.to_owned());
    assert_eq!(read(&[]), None);
    assert_eq!(read(&["a=1; lang=en; lang=ko"]), some("ko"));
    assert_eq!(read(&["lang=en", "lang=vi"]), some("vi"));
    assert_eq!(read(&["lang=%6Bo"]), some("ko"));
    assert_eq!(read(&["lang=%zz"]), None);
    assert_eq!(read(&["lang="]), some(""));
    assert_eq!(read(&["lang"]), some("true"));
}
