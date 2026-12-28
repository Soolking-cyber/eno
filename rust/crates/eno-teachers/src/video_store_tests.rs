//! The files themselves: `schools_ask_tests.rs` replays the whole recording of `oracle/db.ts`.
#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn new_names_have_the_shape_media_accepts() {
    let public = regress::Regex::new(r"^\d{10,16}-[a-z0-9]{4,12}\.(mp4|webm|mov)$").unwrap();
    let private =
        regress::Regex::new(r"^p1\/[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\.(mp4|webm|mov)$")
            .unwrap();
    for (src, ending) in [
        ("a.mp4", "mp4"),
        ("p/a.b.webm", "webm"),
        ("https://x/a.MOV", "mov"),
        ("a.mov", "mov"),
        ("a.movie", "mp4"),
        ("a.mov ", "mp4"),
        ("mov", "mp4"),
        ("", "mp4"),
        ("a.webm?x=1", "mp4"),
    ] {
        let (one, two) = (
            public_video_key_for(src).unwrap(),
            private_video_path_for("p1", src).unwrap(),
        );
        assert!(public.find(&one).is_some(), "{one}");
        assert!(private.find(&two).is_some(), "{two}");
        assert!(one.ends_with(&format!(".{ending}")), "{src} {one}");
        assert!(two.ends_with(&format!(".{ending}")), "{src} {two}");
        assert_ne!(one, public_video_key_for(src).unwrap());
    }
}
