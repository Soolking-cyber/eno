//! Facebook, its database functions and the import are the tests of their own files. The way to Facebook is here too.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use axum::http::{HeaderMap, HeaderValue};
use eno_fetch::Fetch;
use tower::ServiceExt;

use super::*;
use crate::{
    facebook_connect::tests::Service,
    routes::{
        facebook_connect_start,
        return_tests::{Case, Events, compare, context, text},
    },
};

struct World {
    given: Value,
    events: Events,
}

impl World {
    fn event(&self, event: Value) {
        self.events.lock().unwrap().push(event);
    }
}

fn threw(value: &Value) -> Result<(), Error> {
    if value == "throws" {
        return Err(Error::Other("no database".to_owned()));
    }
    Ok(())
}

impl Outside for World {
    async fn profile(
        &self,
        code: &str,
        origin: &str,
        verifier: &str,
        pictures: bool,
    ) -> Result<FacebookProfile, ProfileFailure> {
        self.event(json!(["profile", code, origin, verifier, pictures]));
        let given = &self.given["profile"];
        let list = given["pictures"].as_array();
        match given.as_str() {
            Some("not_configured") => return Err(ProfileFailure::NotConfigured),
            Some("exchange") => return Err(ProfileFailure::Exchange),
            Some("profile") => return Err(ProfileFailure::Profile),
            _ => {}
        }
        Ok(FacebookProfile {
            id: text(&given["id"]).unwrap(),
            email: None,
            name: text(&given["name"]).unwrap(),
            picture: text(&given["picture"]),
            picture_is_default: given["pictureIsDefault"] == true,
            display_name: text(&given["displayName"]).unwrap(),
            pictures: list.map(|list| list.iter().filter_map(text).collect()),
        })
    }

    async fn connected(&self, user: &str) -> Result<Option<String>, Error> {
        self.event(json!(["connected", user]));
        threw(&self.given["connected"])?;
        Ok(text(&self.given["connected"]))
    }

    async fn connect(
        &self,
        user: &str,
        profile: &FacebookProfile,
    ) -> Result<ConnectOutcome, Error> {
        self.event(json!(["connect", user, profile.id]));
        let word = self.given.get("connect").cloned().unwrap_or(json!("ok"));
        threw(&word)?;
        Ok(serde_json::from_value(word)?)
    }

    async fn picture(&self, url: &str) -> Option<String> {
        self.event(json!(["picture", url]));
        let picture = text(&self.given["pictures"][url])?;
        Some(hex(&Sha256::digest(picture)))
    }

    async fn queue(&self, user: &str, name: &str, pictures: &[String]) -> Result<bool, Error> {
        self.event(json!(["queue", user, name, pictures]));
        threw(&self.given["queue"])?;
        Ok(self.given["queue"] != false)
    }

    async fn mail(&self, message: MailMessage) -> bool {
        assert!(message.html.contains("<h1") && message.text.is_some());
        self.event(json!(["mail", message.to, message.subject]));
        self.given.get("mail").is_none_or(|sent| sent == true)
    }
}

#[tokio::test]
async fn facebook_brings_a_visitor_back_as_in_typescript() {
    let recorded = include_str!("../../tests/fixtures/area-page-lang-1-facebook.jsonl");
    compare(
        "facebook/connect/callback",
        recorded,
        25,
        async |case: Case| {
            let visit = Visit::new(&case.request);
            let origin = AuthOrigin::new(&case.cx.config).canonical(&visit.headers, &visit.url);
            let server = AuthServer::new(&case.cx.config).unwrap();
            let world = World {
                given: case.world,
                events: case.events,
            };
            callback(&case.cx, &origin, server, &visit, &world).await
        },
    )
    .await;
}

#[tokio::test]
async fn a_visitor_goes_to_facebook_as_in_typescript() {
    let recorded = include_str!("../../tests/fixtures/area-page-lang-1-start.jsonl");
    compare(
        "facebook/connect/start",
        recorded,
        25,
        async |case: Case| {
            facebook_connect_start::routes()
                .with_state(case.cx)
                .oneshot(case.request)
                .await
                .unwrap()
        },
    )
    .await;
}

/// The recording has one `Cookie` line; Node joins several with `; `.
#[test]
fn the_language_is_found_in_any_cookie_line() {
    let lang = |lines: &[&str]| {
        let mut headers = HeaderMap::new();
        for line in lines {
            headers.append(COOKIE, HeaderValue::from_bytes(line.as_bytes()).unwrap());
        }
        mail_lang(&headers)
    };
    for lines in [
        &["lang=vi"][..],
        &["n=Trần; lang=vi"],
        &["n=Trần", "a=1; lang=vi"],
    ] {
        assert_eq!(lang(lines), MailLang::Vi, "{lines:?}");
    }
    for lines in [&[][..], &["lang=en"], &["a=1;lang=vi"], &["lang=vi "]] {
        assert_eq!(lang(lines), MailLang::En, "{lines:?}");
    }
}

#[tokio::test]
async fn a_picture_counts_by_its_bytes() {
    let service = Service::start();
    service.answers(&json!({ "a": { "body": "pic" }, "b": { "status": 404, "body": "pic" }, "c": { "fail": true } }));
    let mut cx = context(json!({}), false, &json!({}), &Events::default(), None, None).await;
    let facebook = FacebookConnect::new(&cx.config, cx.fetch.clone());
    cx.fetch = service.fetch.clone();
    let live = Live { cx: &cx, facebook };
    let url = |name: &str| format!("{}/{name}", service.url);
    let hash = hex(&Sha256::digest("pic"));
    assert_eq!(live.picture(&url("a")).await, Some(hash));
    assert_eq!(live.picture(&url("b")).await, None);
    assert_eq!(live.picture(&url("c")).await, None);
    // The client for the internet does not come here at all.
    cx.fetch = Fetch::public().unwrap();
    let facebook = FacebookConnect::new(&cx.config, cx.fetch.clone());
    assert_eq!(Live { cx: &cx, facebook }.picture(&url("a")).await, None);
}
