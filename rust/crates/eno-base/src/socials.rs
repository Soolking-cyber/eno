//! `src/lib/socials.ts`; unit `shared:lib#54`, note `shared-lib-54.md`. eno's public channels.
//!
//! Others also import `SOCIALS`, `X_SITE`.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::number::{round, to_fixed, to_string};

#[derive(Clone, Debug)]
pub struct Social {
    pub key: &'static str,
    pub label: &'static str,
    pub label_vi: &'static str,
    pub href: &'static str,
    pub followers: Option<u64>,
    /// `rel="me"`: a profile that is eno itself.
    pub me: bool,
}

pub const SOCIALS: &[Social] = &[
    Social {
        key: "facebook",
        label: "Facebook",
        label_vi: "Facebook",
        href: "https://www.facebook.com/profile.php?id=61591370031264",
        followers: None,
        me: true,
    },
    Social {
        key: "facebook-group",
        label: "the Facebook group",
        label_vi: "nhóm Facebook",
        href: "https://www.facebook.com/groups/1043790304690605",
        followers: None,
        me: false,
    },
    Social {
        key: "instagram",
        label: "Instagram",
        label_vi: "Instagram",
        href: "https://www.instagram.com/eno.vn/",
        followers: None,
        me: true,
    },
    Social {
        key: "threads",
        label: "Threads",
        label_vi: "Threads",
        href: "https://www.threads.com/@eno.vn",
        followers: None,
        me: true,
    },
    Social {
        key: "reddit",
        label: "Reddit",
        label_vi: "Reddit",
        href: "https://www.reddit.com/user/eno_vn/",
        followers: None,
        me: true,
    },
    Social {
        key: "x",
        label: "X",
        label_vi: "X",
        href: "https://x.com/enovietnam",
        followers: None,
        me: true,
    },
    Social {
        key: "linkedin",
        label: "LinkedIn",
        label_vi: "LinkedIn",
        href: "https://www.linkedin.com/company/eno-vn/",
        followers: None,
        me: true,
    },
    Social {
        key: "youtube",
        label: "YouTube",
        label_vi: "YouTube",
        href: "https://www.youtube.com/@enovietnam",
        followers: None,
        me: true,
    },
    Social {
        key: "tiktok",
        label: "TikTok",
        label_vi: "TikTok",
        href: "https://www.tiktok.com/@eno.vn",
        followers: None,
        me: true,
    },
    Social {
        key: "github",
        label: "GitHub",
        label_vi: "GitHub",
        href: "https://github.com/eno-vn",
        followers: None,
        me: true,
    },
    Social {
        key: "telegram",
        label: "Telegram",
        label_vi: "Telegram",
        href: "https://t.me/eno_vn",
        followers: None,
        me: false,
    },
    Social {
        key: "whatsapp",
        label: "WhatsApp",
        label_vi: "WhatsApp",
        href: "https://wa.me/84772007921",
        followers: None,
        me: false,
    },
];

/// The handle of `twitter:site`: the account of the X row above.
pub const X_SITE: &str = "@enovietnam";

/// 999 is "999", 1200 is "1.2K", 1240000 is "1.2M". The borders are those of the rounded figure.
#[must_use]
pub fn format_followers(n: f64) -> String {
    let one = |v: f64| {
        let text = to_fixed(v, 1);
        match text.strip_suffix(".0") {
            Some(whole) => whole.to_owned(),
            None => text,
        }
    };
    if n < 1000.0 {
        to_string(n)
    } else if n < 9_950.0 {
        format!("{}K", one(n / 1000.0))
    } else if n < 999_500.0 {
        format!("{}K", to_string(round(n / 1000.0)))
    } else {
        format!("{}M", one(n / 1_000_000.0))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/shared-lib-54-socials.jsonl");

    #[test]
    fn the_list_the_handle_and_the_counts_are_the_typescripts() {
        // A digest: one address holds a telephone number.
        let list: Vec<Value> = SOCIALS
            .iter()
            .map(|s| json!([s.key, s.label, s.label_vi, s.href, s.followers, s.me]))
            .collect();
        let digest: String = Sha256::digest(serde_json::to_string(&list).unwrap().as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let mut counts = 0;
        for line in RECORDED.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            match c[0].as_str().unwrap() {
                "list" => assert_eq!(c[1], digest),
                "x" => assert_eq!(c[1], X_SITE),
                "n" => {
                    let n: f64 = c[1].as_str().unwrap().parse().unwrap();
                    assert_eq!(c[2], format_followers(n), "{n}");
                    counts += 1;
                }
                other => panic!("{other}"),
            }
        }
        assert!(counts > 500, "{counts}");
    }
}
