//! What `oracle/tiktok.ts` recorded, with the clock at [`NOW_MS`].
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::http::{HeaderName, HeaderValue};
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig};
use eno_fetch::HangUp;
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc,
};

use super::*;

const NOW_MS: i64 = 1_798_250_000_123;

type Logged = Option<(u16, String)>;

#[derive(Deserialize)]
struct Recorded {
    cases: Vec<Case>,
    /// The status and the body of an answer, and what TypeScript logs of it.
    answers: Vec<(u16, String, Logged)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    env: Map<String, Value>,
    headers: Map<String, Value>,
    ip: String,
    extra: Map<String, Value>,
    opt: Map<String, Value>,
    record: Value,
    #[serde(default)]
    no_user: bool,
    on: bool,
    consent: bool,
    user: Map<String, Value>,
    body: Option<String>,
}

fn recorded() -> Recorded {
    // Half an emoji is U+FFFD in Rust (decision 24).
    let read = json::parse(include_str!(
        "../tests/fixtures/area-teachers-3-events.json"
    ));
    serde_json::from_value(read.unwrap()).unwrap()
}

fn text(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)?.as_str().map(str::to_owned)
}

impl Case {
    fn config(&self) -> Config {
        let value = |v: &Value| v.as_str().unwrap().to_owned();
        Config::new(self.env.iter().map(|(name, v)| (name.clone(), value(v))))
    }

    fn headers(&self) -> HeaderMap {
        let header = |(name, value): (&String, &Value)| {
            // One byte in each character, and trimmed, as `new Headers()` and whoever reads the wire do.
            let value = value.as_str().unwrap().trim().chars();
            let value: Vec<u8> = value.map(|c| u8::try_from(c).unwrap()).collect();
            (
                name.parse::<HeaderName>().unwrap(),
                HeaderValue::from_bytes(&value).unwrap(),
            )
        };
        self.headers.iter().map(header).collect()
    }

    fn event(&self) -> TikTokEvent {
        let ids = TikTokIds {
            email: text(&self.extra, "email"),
            apple_linked: self.extra.get("appleLinked").and_then(Value::as_bool),
            phone: text(&self.extra, "phone"),
            external_id: text(&self.extra, "externalId"),
        };
        let user = tiktok_user(&self.headers(), &self.ip, ids, NOW_MS);
        assert_eq!(user.consent, self.consent, "{:?}", self.headers);
        assert_eq!(user.client_ip, text(&self.user, "clientIp"));
        assert_eq!(user.user_agent, text(&self.user, "userAgent"));
        TikTokEvent {
            record_names_tiktok: self.record == true,
            event_id: text(&self.opt, "eventId"),
            page_url: text(&self.opt, "pageUrl"),
            user: (!self.no_user).then_some(user),
            properties: self
                .opt
                .get("properties")
                .and_then(Value::as_object)
                .cloned(),
        }
    }
}

/// TikTok on this machine: gives the answers one after the other and passes on what it was asked.
async fn tiktok(answers: Vec<(u16, String)>) -> (String, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/track/", listener.local_addr().unwrap());
    let (tell, asked) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        for (status, body) in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            loop {
                let seen = String::from_utf8_lossy(&got).into_owned();
                if let Some((head, body)) = seen.split_once("\r\n\r\n") {
                    let head = head.to_lowercase();
                    let size = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "));
                    if body.len() >= size.unwrap().parse::<usize>().unwrap() {
                        break;
                    }
                }
                assert!(stream.read_buf(&mut got).await.unwrap() > 0);
            }
            tell.send(String::from_utf8(got).unwrap()).unwrap();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (url, asked)
}

fn cx(url: &str, config: Config) -> Cx {
    let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    Cx {
        db: Db::open(&nowhere).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[url]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    }
}

/// `"event_time":1798250000`, `"event_id":"…"`: the clock and the random id of this run become the recorded ones.
fn as_recorded(body: &str, has_id: bool) -> String {
    let mut value: Value = serde_json::from_str(body).unwrap();
    let event = &mut value["data"][0];
    let now = since_1970().as_secs();
    assert!(now.abs_diff(event["event_time"].as_u64().unwrap()) < 60);
    event["event_time"] = (NOW_MS / 1000).into();
    if !has_id {
        let id = uuid::Uuid::parse_str(event["event_id"].as_str().unwrap()).unwrap();
        assert_eq!(id.get_version_num(), 4);
        event["event_id"] = "RANDOM".into();
    }
    js_compat::json::stringify(&value).unwrap()
}

#[tokio::test]
async fn what_goes_out_is_what_typescript_sends() {
    let cases = recorded().cases;
    let sent = cases.iter().filter(|case| case.body.is_some()).count();
    assert!(sent > 40 && sent < cases.len() - 15, "{sent}");
    let answers = vec![(200, r#"{"code":0}"#.to_owned()); sent];
    let (url, mut asked) = tiktok(answers).await;
    for case in &cases {
        let cx = cx(&url, case.config());
        assert_eq!(tiktok_events_configured(&cx.config), case.on);
        send_to(&url, &cx, "CompleteRegistration", case.event()).await;
        let got = asked.try_recv().ok();
        let Some(want) = &case.body else {
            assert_eq!(got, None, "{:?} {:?}", case.env, case.headers);
            continue;
        };
        let got = got.unwrap();
        let (head, body) = got.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("POST /track/ HTTP/1.1\r\n"));
        assert!(head.contains("content-type: application/json\r\n"));
        assert!(head.contains("access-token: tok\r\n"));
        let has_id = text(&case.opt, "eventId").is_some_and(|id| !id.is_empty());
        assert_eq!(&as_recorded(body, has_id), want);
    }
}

#[tokio::test]
async fn only_code_nought_is_a_yes() {
    let answers = recorded().answers;
    assert!(answers.len() > 20);
    let given = answers
        .iter()
        .map(|(status, body, _)| (*status, body.clone()));
    let (url, _asked) = tiktok(given.collect()).await;
    let fetch = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
    for (status, body, said) in answers {
        let got = post(&fetch, &url, "tok", &json!({})).await.unwrap();
        // Half an emoji at the cut is U+FFFD here (decision 24).
        assert_eq!(got, said, "{status} {body}");
    }
    assert!(
        post(&fetch, "http://127.0.0.1:1/", "tok", &json!({}))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_failure_is_swallowed_and_nothing_prints_a_person() {
    let config = [("TIKTOK_PIXEL_ID", "P"), ("TIKTOK_EVENTS_TOKEN", "tok")];
    let config = config.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = cx("http://127.0.0.1:1", Config::new(config));
    let user = TikTokUser {
        email: Some("a@example.com".into()),
        consent: true,
        ..TikTokUser::default()
    };
    let event = TikTokEvent {
        record_names_tiktok: true,
        user: Some(user),
        ..TikTokEvent::default()
    };
    assert!(!format!("{event:?}{:?}", TikTokIds::default()).contains("example"));
    // TikTok's own address, which this client may not reach.
    send_tiktok_event(&cx, "E", event).await;
}
