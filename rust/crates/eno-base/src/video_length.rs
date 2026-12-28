//! `src/lib/video-length.ts`; unit `shared:lib#66`, note `shared-lib-66.md`.
//!
//! The longest clip each kind of video upload keeps, and where the server's transcode cuts it.
//!
//! Others also import `VIDEO_CUT_SECONDS`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoUploadKind {
    Listing,
    TeacherIntro,
}

/// One number of seconds for each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindSeconds {
    pub listing: u32,
    pub teacher_intro: u32,
}

/// A listing's clip is a minute, a teacher's intro video five.
pub const VIDEO_MAX_SECONDS: KindSeconds = KindSeconds {
    listing: 60,
    teacher_intro: 300,
};

/// A listing's clip is cut 2 s past its limit, an intro video half a minute past.
pub const VIDEO_CUT_SECONDS: KindSeconds = KindSeconds {
    listing: VIDEO_MAX_SECONDS.listing + 2,
    teacher_intro: VIDEO_MAX_SECONDS.teacher_intro + 30,
};

impl VideoUploadKind {
    /// `isVideoUploadKind`: only the exact word. A JSON value that is not a string is `None` at the caller.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "listing" => Some(Self::Listing),
            "teacher_intro" => Some(Self::TeacherIntro),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Listing => "listing",
            Self::TeacherIntro => "teacher_intro",
        }
    }

    #[must_use]
    pub fn max_seconds(self) -> u32 {
        self.of(VIDEO_MAX_SECONDS)
    }

    #[must_use]
    pub fn cut_seconds(self) -> u32 {
        self.of(VIDEO_CUT_SECONDS)
    }

    fn of(self, seconds: KindSeconds) -> u32 {
        match self {
            Self::Listing => seconds.listing,
            Self::TeacherIntro => seconds.teacher_intro,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn answers_as_the_typescript() {
        let recorded: Value =
            serde_json::from_str(include_str!("../tests/fixtures/video.json")).unwrap();
        for (ours, theirs) in [
            (VIDEO_MAX_SECONDS, &recorded["max"]),
            (VIDEO_CUT_SECONDS, &recorded["cut"]),
        ] {
            let ours = json!({ "listing": ours.listing, "teacher_intro": ours.teacher_intro });
            assert_eq!(&ours, theirs);
        }
        for case in recorded["kinds"].as_array().unwrap() {
            let got = VideoUploadKind::parse(case[0].as_str().unwrap());
            assert_eq!(Value::Bool(got.is_some()), case[1], "{case}");
            if let Some(kind) = got {
                assert_eq!(case[0], kind.as_str());
            }
        }
        assert_eq!(VideoUploadKind::TeacherIntro.max_seconds(), 300);
        assert_eq!(VideoUploadKind::Listing.cut_seconds(), 62);
    }
}
