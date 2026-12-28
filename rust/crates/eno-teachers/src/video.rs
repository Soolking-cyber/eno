//! `src/lib/teachers/video.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! ⛔ A teacher's intro video has exactly one home: none, public (the profile and its listing show it) or private (a school sees it when the
//! teacher sends it). This file decides what a save does to it, `video_store.rs` does it.

#![warn(unused, clippy::all, clippy::todo)]

use eno_core::supabase_admin::{LISTING_VIDEOS_BUCKET, TEACHER_VIDEOS_BUCKET};
use serde::{Deserialize, Deserializer, Serialize};

/// Stands for the address or path the copy will get.
pub const PENDING: &str = "<pending>";

/// What the body of a save says about the video.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoBody {
    /// `None`: not in the body, from an app older than the choice. Anything there but `true`, `null` included, is `Some(false)`.
    #[serde(
        default,
        deserialize_with = "is_true",
        skip_serializing_if = "Option::is_none"
    )]
    pub video_on_request: Option<bool>,
    /// The public address in the form: the stored one, a new upload, or none.
    pub video_url: Option<String>,
    /// The `videoVersion` the form was loaded with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_base: Option<f64>,
}

fn is_true<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(Some(value == serde_json::Value::Bool(true)))
}

/// What is stored, read under the account's lock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredVideo {
    pub video_on_request: bool,
    /// `TeacherProfile.videoUrl`
    pub video_url: Option<String>,
    /// `TeacherPrivate.videoPath`
    pub video_path: Option<String>,
    pub video_version: f64,
}

/// A file that has lost its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoRef {
    /// By its address, in [`LISTING_VIDEOS_BUCKET`].
    Public { url: String },
    /// By its path, in [`TEACHER_VIDEOS_BUCKET`].
    Private { path: String },
}

impl VideoRef {
    #[must_use]
    pub const fn bucket(&self) -> &'static str {
        match self {
            Self::Public { .. } => LISTING_VIDEOS_BUCKET,
            Self::Private { .. } => TEACHER_VIDEOS_BUCKET,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VideoHome {
    None,
    /// `url` is [`PENDING`] when the file must first be copied from this private path.
    Public {
        url: String,
        copy_from_private: Option<String>,
    },
    /// `path` is [`PENDING`] when the file must first be copied from this public address.
    Private {
        path: String,
        copy_from_public: Option<String>,
    },
}

impl VideoHome {
    fn shown(url: &str) -> Self {
        Self::Public {
            url: url.to_owned(),
            copy_from_private: None,
        }
    }

    fn hidden_from(url: &str) -> Self {
        Self::Private {
            path: PENDING.to_owned(),
            copy_from_public: Some(url.to_owned()),
        }
    }

    fn url(&self) -> Option<&str> {
        match self {
            Self::Public { url, .. } => Some(url),
            _ => None,
        }
    }

    fn path(&self) -> Option<&str> {
        match self {
            Self::Private { path, .. } => Some(path),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRefusal {
    /// Another window has changed the video since this form was loaded.
    VideoChanged,
    /// Only the uploader's own file is moved out of the public bucket.
    VideoNotOwned,
}

impl VideoRefusal {
    /// The code clients read.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VideoChanged => "video_changed",
            Self::VideoNotOwned => "video_not_owned",
        }
    }
}

/// `kind: 'apply'`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoPlan {
    pub changed: bool,
    pub video_on_request: bool,
    pub home: VideoHome,
    /// In the order they are given up.
    pub displaced: Vec<VideoRef>,
    /// The schools that may see the private video may not see the next one.
    pub revoke_grants: bool,
}

/// `owned`: whether this account uploaded the file of a public address.
///
/// # Errors
/// The save must be refused.
pub fn plan_video_change(
    row: Option<&StoredVideo>,
    body: &VideoBody,
    owned: impl Fn(&str) -> bool,
) -> Result<VideoPlan, VideoRefusal> {
    let was_on_request = row.is_some_and(|row| row.video_on_request);
    let on_request = body.video_on_request.unwrap_or(was_on_request);
    let stored_url = row.and_then(|row| row.video_url.as_deref());
    let stored_path = row.and_then(|row| row.video_path.as_deref());
    let public = stored_url.filter(|url| !url.is_empty());
    let private = stored_path.filter(|path| !path.is_empty());
    let url = body
        .video_url
        .as_deref()
        .filter(|url| !url.is_empty() && !(private.is_some() && stored_url == Some(url)));
    if let Some(url) = url
        && stored_url != Some(url)
        && on_request
        && !owned(url)
    {
        return Err(VideoRefusal::VideoNotOwned);
    }

    let of_url = |url: &str| VideoRef::Public {
        url: url.to_owned(),
    };
    let mut displaced = Vec::new();
    let home = match (private, url) {
        (Some(path), None) if on_request => VideoHome::Private {
            path: path.to_owned(),
            copy_from_public: None,
        },
        (Some(path), None) => VideoHome::Public {
            url: PENDING.to_owned(),
            copy_from_private: Some(path.to_owned()),
        },
        (None, None) => VideoHome::None,
        (_, Some(url)) if on_request => VideoHome::hidden_from(url),
        (_, Some(url)) => VideoHome::shown(url),
    };
    if let Some(path) = private {
        if home.path() != Some(path) {
            displaced.push(VideoRef::Private {
                path: path.to_owned(),
            });
        }
        // The public copy the new private one is made from.
        displaced.extend(url.filter(|_| on_request).map(of_url));
        displaced.extend(public.filter(|url| home.url() != Some(url)).map(of_url));
    } else {
        displaced.extend(public.filter(|url| home.url() != Some(url)).map(of_url));
        let copied = url.filter(|url| on_request && public != Some(url));
        displaced.extend(copied.map(of_url));
    }

    let changed =
        on_request != was_on_request || home.url() != stored_url || home.path() != stored_path;
    if changed && row.is_some_and(|row| body.video_base != Some(row.video_version)) {
        return Err(VideoRefusal::VideoChanged);
    }
    let revoke_grants = private.is_some() && home.path() != private;
    Ok(VideoPlan {
        changed,
        video_on_request: on_request,
        home,
        displaced,
        revoke_grants,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// As the TypeScript writes it.
    fn json_of(plan: &Result<VideoPlan, VideoRefusal>) -> Value {
        let plan = match plan {
            Ok(plan) => plan,
            Err(refusal) => return json!({ "kind": "refuse", "code": refusal.as_str() }),
        };
        let home = match &plan.home {
            VideoHome::None => json!({ "kind": "none" }),
            VideoHome::Public {
                url,
                copy_from_private: None,
            } => json!({ "kind": "public", "url": url }),
            VideoHome::Public {
                url,
                copy_from_private: Some(from),
            } => json!({ "kind": "public", "url": url, "copyFromPrivate": from }),
            VideoHome::Private {
                path,
                copy_from_public: None,
            } => json!({ "kind": "private", "path": path }),
            VideoHome::Private {
                path,
                copy_from_public: Some(from),
            } => json!({ "kind": "private", "path": path, "copyFromPublic": from }),
        };
        let displaced = plan.displaced.iter().map(|lost| match lost {
            VideoRef::Public { url } => json!({ "bucket": lost.bucket(), "url": url }),
            VideoRef::Private { path } => json!({ "bucket": lost.bucket(), "path": path }),
        });
        json!({
            "kind": "apply", "changed": plan.changed, "videoOnRequest": plan.video_on_request, "home": home,
            "displaced": displaced.collect::<Vec<_>>(), "revokeGrants": plan.revoke_grants,
        })
    }

    /// Every row of what can be stored with every body: `oracle/pure.ts`. The fixture has the answers once each.
    #[test]
    fn plans_as_the_typescript() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers-10-video.json"
        ))
        .unwrap();
        let list = |name: &str| cases[name].as_array().unwrap().clone();
        let (rows, bodies, answers, index) =
            (list("rows"), list("bodies"), list("answers"), list("index"));
        let mut index = index.iter();
        for row in &rows {
            let stored: Option<StoredVideo> = serde_json::from_value(row.clone()).unwrap();
            for body in &bodies {
                let read: VideoBody = serde_json::from_value(body.clone()).unwrap();
                for owned in [true, false] {
                    let got = plan_video_change(stored.as_ref(), &read, |_| owned);
                    let want = index.next().unwrap().as_u64().unwrap();
                    let want = &answers[usize::try_from(want).unwrap()];
                    assert_eq!(&json_of(&got), want, "{row} {body} {owned}");
                }
            }
        }
        assert_eq!(index.next(), None);
    }
}
