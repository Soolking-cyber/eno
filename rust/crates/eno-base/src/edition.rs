//! `src/lib/edition.ts`, and the lists of addresses that `src/lib/edition-scope.ts` and the two desk modules read from the
//! environment. The server is the marketplace and nothing else: it does not start as any other edition.

use js_compat::text::{to_lower_case, trim};

/// The support account: `visa-shop.ts` and `trips/dm-thread.ts` both fall back to it.
const DEFAULT_DESK_OWNER: &str = "support@eno.forum";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Marketplace,
    Services,
}

impl Edition {
    /// `None` for anything but the two words, exactly. TypeScript takes every other word for the services edition and
    /// lets the build refuse it; here the start of the server must.
    #[must_use]
    pub fn parse(v: Option<&str>) -> Option<Self> {
        match v {
            Some("marketplace") => Some(Self::Marketplace),
            Some("services") => Some(Self::Services),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Marketplace => "marketplace",
            Self::Services => "services",
        }
    }

    /// `SITE_NAME`: the domain.
    #[must_use]
    pub fn site_name(self) -> &'static str {
        match self {
            Self::Marketplace => "eno.vn",
            Self::Services => "eno.forum",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EditionConfig {
    pub edition: Edition,
    /// `HIDDEN_DESK_OWNER_EMAILS`, each address once.
    pub hidden_desk_emails: Vec<String>,
    /// `MARKETPLACE_ALLOWED_OWNER_EMAILS`, each address once. Empty: no allow-list.
    pub allowed_emails: Vec<String>,
    /// `VISA_SHOP_OWNER_EMAILS`, as written: an address may be there twice.
    pub visa_emails: Vec<String>,
    /// `TRIP_DESK_OWNER_EMAILS`, as written.
    pub trip_emails: Vec<String>,
}

impl EditionConfig {
    /// `get` must answer `Some("")` for a variable that is set and empty: an empty `HIDDEN_DESK_OWNER_EMAILS` means no
    /// desk (and the listing scope then refuses), an unset one means the two desk lists.
    ///
    /// # Errors
    /// When `NEXT_PUBLIC_ENO_EDITION` is not `marketplace`: the server must not start as the wrong one.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let edition = Edition::parse(get("NEXT_PUBLIC_ENO_EDITION").as_deref());
        if edition != Some(Edition::Marketplace) {
            return Err("NEXT_PUBLIC_ENO_EDITION must be `marketplace`".to_owned());
        }
        let desk = |name: &str| {
            let set = get(name).filter(|list| !list.is_empty());
            addresses(set.as_deref().unwrap_or(DEFAULT_DESK_OWNER))
        };
        let visa_emails = desk("VISA_SHOP_OWNER_EMAIL");
        let trip_emails = desk("TRIP_DESK_OWNER_EMAIL");
        let hidden_desk_emails = match get("HIDDEN_DESK_OWNER_EMAILS") {
            Some(list) => unique(addresses(&list)),
            None => unique([visa_emails.as_slice(), trip_emails.as_slice()].concat()),
        };
        let allowed = get("MARKETPLACE_ALLOWED_OWNER_EMAILS").unwrap_or_default();
        Ok(Self {
            edition: Edition::Marketplace,
            hidden_desk_emails,
            allowed_emails: unique(addresses(&allowed)),
            visa_emails,
            trip_emails,
        })
    }
}

/// `split(',')`, trimmed and lower-cased as JavaScript does it, the empty ones left out.
fn addresses(list: &str) -> Vec<String> {
    list.split(',')
        .map(|address| to_lower_case(trim(address)))
        .filter(|address| !address.is_empty())
        .collect()
}

/// `[...new Set(list)]`: the first of each, in its place.
fn unique(list: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(list.len());
    for address in list {
        if !kept.contains(&address) {
            kept.push(address);
        }
    }
    kept
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn with<'a>(values: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            values
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn only_the_marketplace_starts() {
        for word in [
            "",
            "services",
            "Marketplace",
            " marketplace",
            "marketplace\n",
        ] {
            let values = [("NEXT_PUBLIC_ENO_EDITION", word)];
            assert!(EditionConfig::from_env(with(&values)).is_err(), "{word:?}");
        }
        assert!(EditionConfig::from_env(with(&[])).is_err());
        let ok = EditionConfig::from_env(with(&[("NEXT_PUBLIC_ENO_EDITION", "marketplace")]));
        assert_eq!(ok.unwrap().edition, Edition::Marketplace);
    }

    #[test]
    fn the_words() {
        for edition in [Edition::Marketplace, Edition::Services] {
            assert_eq!(Edition::parse(Some(edition.as_str())), Some(edition));
        }
        assert_eq!(Edition::parse(None), None);
        assert_eq!(Edition::Marketplace.site_name(), "eno.vn");
        assert_eq!(Edition::Services.site_name(), "eno.forum");
    }

    /// The lists as TypeScript read them, for every environment of the recorded cases.
    #[test]
    fn the_lists_of_typescript() {
        let files = [
            include_str!("../../eno-core/tests/fixtures/shared-lib-12-1.jsonl"),
            include_str!("../../eno-core/tests/fixtures/shared-lib-12-2.jsonl"),
        ];
        let mut count = 0;
        for line in files.iter().flat_map(|file| file.lines().skip(1)) {
            let case: serde_json::Value = serde_json::from_str(line).unwrap();
            let env = case["env"].as_object().unwrap();
            let config = EditionConfig::from_env(|name| match name {
                "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
                _ => env.get(name).and_then(|v| v.as_str()).map(str::to_owned),
            })
            .unwrap();
            let got = serde_json::json!([
                config.hidden_desk_emails,
                config.allowed_emails,
                config.visa_emails,
                config.trip_emails,
            ]);
            let want =
                serde_json::json!([case["hidden"], case["allowed"], case["visa"], case["trip"]]);
            assert_eq!(got, want, "{}", case["name"]);
            count += 1;
        }
        assert!(count > 60, "{count}");
    }
}
