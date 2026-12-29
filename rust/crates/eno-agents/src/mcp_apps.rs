//! `src/lib/mcp/apps.ts`; unit `shared:lib/mcp#1`, note `shared-lib_mcp-1.md`.
//!
//! MCP Apps: the one page of listing cards that both servers show inside a chat. The page is `rust/contract/mcp-apps.json`, written from
//! the TypeScript; its script runs in the host's browser.
//!
//! ⛔ No `ui.domain`: Claude requires a form of its own there and refuses any other. ChatGPT reads `openai/widgetDomain`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_core::cx::Config;
use eno_oauth::protected_resource::Site;
use js_compat::json;
use serde_json::{Value, json};
use url::Url;

const UI_MIME: &str = "text/html;profile=mcp-app";
/// Versioned, so that a changed page is a new URI: hosts cache by URI.
pub const SEARCH_UI_URI: &str = "ui://eno/search-listings-v1.html";
pub const SHOP_UI_URI: &str = "ui://eno/shop-listings-v1.html";

/// The page with `__SITE_NAME__` and `__CFG__` left open. Empty only if the contract file is broken, which the tests would show.
static PAGE: LazyLock<String> = LazyLock::new(|| {
    let file: Value =
        json::parse(include_str!("../../../contract/mcp-apps.json")).unwrap_or_default();
    file["cardsPage"].as_str().unwrap_or_default().to_owned()
});

#[derive(Clone, Debug)]
pub struct UiCfg {
    /// The origin of `OAUTH_ISSUER`.
    pub site_origin: String,
    pub site_name: String,
    /// The origin of `NEXT_PUBLIC_SUPABASE_URL`; photos come from it.
    pub storage_origin: Option<String>,
}

impl UiCfg {
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        let site = Site::from_config(config);
        let storage_origin = config
            .get("NEXT_PUBLIC_SUPABASE_URL")
            .and_then(|url| Url::parse(url).ok())
            .map(|url| url.origin().ascii_serialization());
        Self {
            site_origin: site.origin,
            site_name: site.site_name.to_owned(),
            storage_origin,
        }
    }

    fn page(&self) -> String {
        let cfg = json!({ "site": self.site_origin, "siteName": self.site_name });
        // Two strings: it cannot fail.
        let cfg = json::stringify(&cfg).unwrap_or_default();
        // The name first: it stands above the script, so nothing that is put in is read again.
        PAGE.replacen("__SITE_NAME__", &self.site_name, 1)
            .replacen("__CFG__", &cfg, 1)
    }

    /// The name and the description of one of the two resources.
    fn resource(&self, uri: &str) -> Option<(String, &'static str)> {
        let name = &self.site_name;
        match uri {
            SEARCH_UI_URI => Some((
                format!("{name} listing cards"),
                "Shows search results and a listing as cards: photo, title, price in VND, place and a link to the listing page.",
            )),
            SHOP_UI_URI => Some((
                format!("{name} shop listing cards"),
                "Shows the shop's listings and one listing as cards: photo, title, price in VND, status and a link to the listing page.",
            )),
            _ => None,
        }
    }
}

/// The `_meta` by which a tool names its page: the MCP Apps key, ChatGPT's name for the same resource, and ChatGPT's status labels.
#[must_use]
pub fn tool_ui_meta(uri: &str, invoking: &str, invoked: &str) -> Value {
    json!({
        "ui": { "resourceUri": uri },
        "openai/outputTemplate": uri,
        "openai/toolInvocation/invoking": invoking,
        "openai/toolInvocation/invoked": invoked,
        "openai/toolInvocation": { "invoking": invoking, "invoked": invoked },
    })
}

/// `resources/list` entries for the URIs a server serves. One that is not ours has no entry; TypeScript throws there, and every caller
/// passes the constants above.
#[must_use]
pub fn ui_resource_list(cfg: &UiCfg, uris: &[&str]) -> Vec<Value> {
    uris.iter()
        .filter_map(|uri| {
            let (name, description) = cfg.resource(uri)?;
            Some(json!({ "uri": uri, "name": name, "description": description, "mimeType": UI_MIME }))
        })
        .collect()
}

/// `resources/read` for one of `uris`; `None` when the URI is not one of them.
#[must_use]
pub fn ui_resource_read(cfg: &UiCfg, uri: Option<&Value>, uris: &[&str]) -> Option<Value> {
    let uri = uri?.as_str().filter(|uri| uris.contains(uri))?;
    let (_, description) = cfg.resource(uri)?;
    let storage = cfg
        .storage_origin
        .as_ref()
        .filter(|origin| origin.starts_with("https://"));
    let domains: Vec<&String> = std::iter::once(&cfg.site_origin).chain(storage).collect();
    Some(json!({
        "contents": [{
            "uri": uri,
            "mimeType": UI_MIME,
            "text": cfg.page(),
            "_meta": {
                "ui": { "csp": { "resourceDomains": domains, "connectDomains": [] }, "prefersBorder": true },
                "openai/widgetDomain": cfg.site_origin,
                "openai/widgetDescription": description,
            },
        }],
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

    use digest::sha256;

    use super::*;

    mod digest {
        use std::process::{Command, Stdio};

        /// The digest, by the tool of this computer: the crate has no hash of its own.
        pub(super) fn sha256(bytes: &[u8]) -> String {
            use std::io::Write as _;
            let mut child = Command::new("/usr/bin/shasum")
                .args(["-a", "256"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(bytes).unwrap();
            let out = child.wait_with_output().unwrap().stdout;
            String::from_utf8(out).unwrap()[..64].to_owned()
        }
    }

    #[test]
    fn as_typescript() {
        let recorded =
            json::parse(include_str!("../tests/fixtures/shared-lib_mcp-1-apps.json")).unwrap();
        let config = Config::new([(
            "NEXT_PUBLIC_SUPABASE_URL".to_owned(),
            "https://stand-in.supabase.co/x?y".to_owned(),
        )]);
        let cfg = UiCfg::from_config(&config);
        let same = |ours: &Value, theirs: &Value| {
            assert_eq!(
                json::stringify(ours).unwrap(),
                json::stringify(theirs).unwrap()
            );
        };
        same(&tool_ui_meta(SHOP_UI_URI, "a…", "b"), &recorded["meta"]);
        let lists = [
            vec![SEARCH_UI_URI, SHOP_UI_URI],
            vec![SHOP_UI_URI, SEARCH_UI_URI],
            vec![],
        ];
        for (uris, theirs) in lists.iter().zip(recorded["list"].as_array().unwrap()) {
            same(&Value::Array(ui_resource_list(&cfg, uris)), theirs);
        }
        let page = cfg.page();
        assert_eq!(page.len(), recorded["pageBytes"].as_u64().unwrap() as usize);
        assert_eq!(
            sha256(page.as_bytes()),
            recorded["pageSha256"].as_str().unwrap()
        );
        for case in recorded["reads"].as_array().unwrap() {
            let uris: Vec<&str> = case[1]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            let mut ours = ui_resource_read(&cfg, Some(&case[0]), &uris).unwrap_or_default();
            if let Some(text) = ours.pointer_mut("/contents/0/text") {
                assert_eq!(text.as_str(), Some(page.as_str()));
                *text = json!("PAGE");
            }
            same(&ours, &case[2]);
        }
        assert_eq!(ui_resource_read(&cfg, None, &[SHOP_UI_URI]), None);
    }

    /// `apps.test.ts`: seller text reaches the DOM through `textContent` only.
    #[test]
    fn the_page_has_no_way_to_write_html() {
        let page = UiCfg::from_config(&Config::new([])).page();
        assert!(page.starts_with("<!DOCTYPE html>") && page.ends_with("</html>"));
        assert!(page.contains(r#"<meta name="color-scheme" content="light dark">"#));
        for bad in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "__",
        ] {
            assert!(!page.contains(bad), "{bad}");
        }
    }

    #[test]
    fn storage_that_is_not_https_is_no_resource_domain() {
        let config = Config::new([(
            "NEXT_PUBLIC_SUPABASE_URL".to_owned(),
            "http://127.0.0.1:54321".to_owned(),
        )]);
        let cfg = UiCfg::from_config(&config);
        let read = ui_resource_read(&cfg, Some(&json!(SHOP_UI_URI)), &[SHOP_UI_URI]).unwrap();
        let domains = &read["contents"][0]["_meta"]["ui"]["csp"]["resourceDomains"];
        assert_eq!(*domains, json!(["https://eno.vn"]));
    }
}
