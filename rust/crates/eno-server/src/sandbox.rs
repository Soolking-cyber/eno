//! The sandbox of the partner API, everything under `/api/v1/sandbox`: sample listings, test keys and jobs that are signed, not stored.
//! Of the database it touches the limiter alone.
//!
//! It is mounted where `ENO_RS_SANDBOX_KEY` is set (infra/vn-node/rs/eno-rs-keys.py derives it, so that no secret of the site is here);
//! without it the addresses are not here and `eno-route.sh on` refuses their group.

use std::sync::Arc;

use axum::Router;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_oauth::sandbox::{SANDBOX_KEY, Signer};

const SITE: &str = "NEXT_PUBLIC_APP_URL";

pub struct Sandbox {
    config: Arc<Config>,
}

/// `None` without the key.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn sandbox(var: impl Fn(&str) -> Option<String>) -> Result<Option<Sandbox>, String> {
    let Some(key) = var(SANDBOX_KEY).filter(|key| !key.is_empty()) else {
        return Ok(None);
    };
    let site = var(SITE).filter(|site| !site.is_empty());
    let site = site.ok_or_else(|| format!("{SITE} is not set"))?;
    let config = Config::new([(SANDBOX_KEY.to_owned(), key), (SITE.to_owned(), site)]);
    if Signer::from_config(&config).is_none() {
        return Err(format!("{SANDBOX_KEY} is no key"));
    }
    Ok(Some(Sandbox {
        config: Arc::new(config),
    }))
}

/// [`sandbox`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<Sandbox> {
    sandbox(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the sandbox is not mounted");
        None
    })
}

impl Sandbox {
    /// # Errors
    /// The client for outside services cannot be made. The sandbox does not use it.
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        use eno_partner::routes::v1_sandbox_path;

        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            // Nothing here asks who is signed in or changes a page.
            bridge: Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5))?,
            storage: None,
            config: self.config,
        };
        Ok(v1_sandbox_path::routes().with_state(cx))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use eno_db::{DbConfig, RoleCheck};
    use eno_guard::ClientIp;
    use tower::ServiceExt;

    use super::*;

    fn settings<'a>(values: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            let found = values.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn it_is_there_with_its_key_and_the_site() {
        let key = "0".repeat(64);
        let site = (SITE, "https://eno.vn");
        for values in [
            vec![],
            vec![site],
            vec![site, (SANDBOX_KEY, "")],
            vec![site, ("SUPABASE_SECRET_KEY", "a secret of the site")],
        ] {
            assert!(sandbox(settings(&values)).unwrap().is_none());
        }
        for values in [
            vec![(SANDBOX_KEY, key.as_str())],
            vec![site, (SANDBOX_KEY, "no key")],
        ] {
            assert!(sandbox(settings(&values)).is_err());
        }
        let values = [site, (SANDBOX_KEY, key.as_str())];
        assert!(sandbox(settings(&values)).unwrap().is_some());
    }

    /// `eno-route.sh` asks with a method no route has which methods an address has.
    #[tokio::test]
    async fn every_address_of_the_group_names_all_its_methods() {
        let key = "0".repeat(64);
        let values = [(SITE, "https://eno.vn"), (SANDBOX_KEY, key.as_str())];
        let config = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
        let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
        let routes = sandbox(settings(&values)).unwrap().unwrap().routes(&db);
        let routes = routes.unwrap();
        for below in [
            "",
            "/keys",
            "/categories",
            "/listings",
            "/listings/sbx_lst_1",
            "/exports",
            "/exports/probe",
        ] {
            let request = Request::builder()
                .method("PROBE")
                .uri(format!("/api/v1/sandbox{below}"))
                .extension(ClientIp("203.0.113.7".into()));
            let request = request.body(Body::empty()).unwrap();
            let answer = routes.clone().oneshot(request).await.unwrap();
            assert_eq!(answer.status().as_u16(), 405, "{below}");
            assert_eq!(
                answer.headers()["allow"],
                "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT",
                "{below}"
            );
        }
    }

    /// As the server mounts it, beside the document that is a file of its own: the index, a key, and what the key opens. With no database
    /// the limiter lets through, as it does in Next.
    #[tokio::test]
    async fn the_mounted_routes_answer_beside_their_document() {
        let key = "0".repeat(64);
        let values = [(SITE, "https://eno.vn"), (SANDBOX_KEY, key.as_str())];
        let config = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
        let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
        let routes = sandbox(settings(&values)).unwrap().unwrap().routes(&db);
        let routes = crate::documents_of_next().merge(routes.unwrap());
        let ask = async |method: &str, path: &str, key: &str| {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {key}"))
                .extension(ClientIp("203.0.113.7".into()));
            let request = request.body(Body::empty()).unwrap();
            let answer = routes.clone().oneshot(request).await.unwrap();
            let status = answer.status().as_u16();
            assert_eq!(answer.headers()["x-sandbox"], "true", "{path}");
            let body = to_bytes(answer.into_body(), 1_000_000).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            (status, body)
        };
        let (status, index) = ask("GET", "/api/v1/sandbox", "").await;
        assert_eq!((status, &index["sandbox"]), (200, &true.into()));
        let (status, _) = ask("GET", "/api/v1/sandbox/openapi.json", "").await;
        assert_eq!(status, 200);
        let (status, minted) = ask("POST", "/api/v1/sandbox/keys", "").await;
        assert_eq!(status, 201, "{minted}");
        let key = minted["key"].as_str().unwrap();
        let (status, list) = ask("GET", "/api/v1/sandbox/listings", key).await;
        assert_eq!(status, 200, "{list}");
        assert_eq!(list["listings"].as_array().unwrap().len(), 6);
        let (status, _) = ask("GET", "/api/v1/sandbox/listings", "eno_live_x").await;
        assert_eq!(status, 401);
    }
}
