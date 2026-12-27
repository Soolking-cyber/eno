//! `src/lib/app-store-links.ts`; unit `area:page-app#1`, note `area-page-app-1.md`.
//!
//! `storeOs` and `STORE_OS_HEAD_JS` stay in TypeScript: only React and the page head use them.

pub const IOS_APP_STORE_ID: &str = "6819638569";

pub const IOS_APP_URL: &str = "https://apps.apple.com/vn/app/eno-marketplace/id6819638569";

pub const ANDROID_APP_URL_DEFAULT: &str = "https://play.google.com/store/apps/details?id=eno.vn";

/// `ANDROID_APP_URL`. `configured` is `NEXT_PUBLIC_ANDROID_APP_URL` of the settings read at the start.
#[must_use]
pub fn android_app_url(configured: Option<&str>) -> &str {
    configured
        .filter(|url| !url.is_empty())
        .unwrap_or(ANDROID_APP_URL_DEFAULT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_are_those_of_the_typescript() {
        assert_eq!(
            IOS_APP_URL,
            format!("https://apps.apple.com/vn/app/eno-marketplace/id{IOS_APP_STORE_ID}")
        );
        assert_eq!(android_app_url(None), ANDROID_APP_URL_DEFAULT);
        assert_eq!(android_app_url(Some("")), ANDROID_APP_URL_DEFAULT);
        assert_eq!(android_app_url(Some("market://x")), "market://x");
    }
}
