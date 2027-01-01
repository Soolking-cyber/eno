use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use eno_fetch::{Fetch, HangUp};

use super::*;
use crate::server_http::relay_for_client;

/// What Cloudflare was asked: method, path, authorization, content type, body.
pub(crate) type Asked = (String, String, String, Option<String>, Option<String>);

/// By the first word of the path, which is the id of the key: so each test has a Cloudflare of its own. A status of -1 hangs up. Without a
/// line here the answer is 200.
static ANSWERS: LazyLock<Mutex<HashMap<String, (i64, String)>>> = LazyLock::new(Mutex::default);
static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());

pub(super) fn api(config: &Config) -> &'static str {
    assert_eq!(config.get(RELAY_API), None);
    assert_eq!(CLOUDFLARE, "https://rtc.live.cloudflare.com/v1/turn/keys");
    static API: OnceLock<String> = OnceLock::new();
    API.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                std::thread::spawn(move || serve(stream.unwrap()));
            }
        });
        format!("http://{address}")
    })
}

fn serve(mut stream: TcpStream) {
    let mut from = BufReader::new(stream.try_clone().unwrap());
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        match line.trim_end() {
            "" => break,
            line => head.push(line.to_owned()),
        }
    }
    let Some(first) = head.first() else { return };
    let mut words = first.split(' ').map(str::to_owned);
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    let header = |name: &str| {
        head.iter().skip(1).find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then(|| value.to_owned())
        })
    };
    let length = header("content-length").map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    let key = path.split('/').nth(1).unwrap().to_owned();
    let body = Some(String::from_utf8(body).unwrap()).filter(|body| !body.is_empty());
    let token = header("authorization").unwrap();
    let asked = (method, path, token, header("content-type"), body);
    ASKED.lock().unwrap().push(asked);
    let answer = ANSWERS.lock().unwrap().get(&key).cloned();
    let (status, body) = answer.unwrap_or((200, "{}".to_owned()));
    if status > 0 {
        let length = if status == 204 {
            String::new()
        } else {
            format!("content-length: {}\r\n", body.len())
        };
        let head = format!("HTTP/1.1 {status} X\r\n{length}connection: close\r\n\r\n");
        stream.write_all((head + &body).as_bytes()).unwrap();
    }
}

/// What was asked under this key so far.
pub(crate) fn asked(key: &str) -> Vec<Asked> {
    let start = format!("/{key}/");
    let all = ASKED.lock().unwrap();
    let own = all.iter().filter(|asked| asked.1.starts_with(&start));
    own.cloned().collect()
}

pub(crate) fn forget(key: &str) {
    let start = format!("/{key}/");
    ASKED
        .lock()
        .unwrap()
        .retain(|asked| !asked.1.starts_with(&start));
}

/// Reaches the stand-in and nothing else.
pub(crate) fn fetch() -> Fetch {
    Fetch::inside(HangUp::Fails, &[api(&Config::default())]).unwrap()
}

fn cx(settings: &[(&str, &str)]) -> Cx {
    let config = eno_db::DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let own = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
    Cx {
        db: eno_db::Db::open(&config).unwrap(),
        fetch: fetch(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.iter().map(own))),
    }
}

/// The lines of `oracle/pure.ts` about this function.
pub(crate) fn recorded(function: &str) -> Vec<Value> {
    let lines = include_str!("../tests/fixtures/shared-lib_calls_server-1-pure.jsonl").lines();
    let lines: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|line: &Value| line["f"] == function)
        .collect();
    assert!(!lines.is_empty(), "{function}");
    lines
}

fn provider(name: &Value) -> RelayProvider {
    match name.as_str().unwrap() {
        "cloudflare" => RelayProvider::Cloudflare,
        "eno" => RelayProvider::Eno,
        other => unreachable!("{other}"),
    }
}

const KEY: &str = "key%2F%C3%A9%201";
const SETTINGS: [(&str, &str); 2] = [
    ("CF_TURN_KEY_ID", "key/é 1"),
    ("CF_TURN_KEY_API_TOKEN", "token-1"),
];

#[tokio::test]
async fn logins_as_in_typescript() {
    let cx = cx(&SETTINGS);
    let now = DbTime::from_millis(1_798_761_600_123).unwrap();
    let (mut some, mut none) = (0, 0);
    let answer = |status: &Value, body: &str| {
        let answer = (status.as_i64().unwrap(), body.to_owned());
        ANSWERS.lock().unwrap().insert(KEY.to_owned(), answer);
    };
    for line in recorded("mint") {
        forget(KEY);
        answer(&line["in"][0], line["in"][1].as_str().unwrap());
        let grant = mint_relay_credential(&cx, RelayProvider::Cloudflare, now).await;
        assert_eq!(json!(asked(KEY)), line["asked"], "{line}");
        let Some(grant) = grant else {
            assert_eq!(line["out"], Value::Null, "{line}");
            none += 1;
            continue;
        };
        assert_eq!(grant.handle, line["out"]["handle"]);
        assert!(!format!("{grant:?}").contains(&grant.handle));
        let client = js_compat::json::stringify(&relay_for_client(&grant)).unwrap();
        assert_eq!(client, line["client"].as_str().unwrap());
        some += 1;
    }
    assert!(some >= 6 && none >= 25, "{some} {none}");

    for line in recorded("revoke") {
        let input = &line["in"];
        forget(KEY);
        answer(&input[2], "");
        revoke_relay_credential(&cx, provider(&input[0]), input[1].as_str()).await;
        assert_eq!(json!(asked(KEY)), line["asked"], "{line}");
    }
    forget(KEY);
    assert!(
        mint_relay_credential(&cx, RelayProvider::Eno, now)
            .await
            .is_none()
    );
    assert!(asked(KEY).is_empty());
}

#[tokio::test]
async fn settings_as_in_typescript() {
    let texts = |value: &Value| -> Vec<String> { serde_json::from_value(value.clone()).unwrap() };
    for line in recorded("allowed") {
        let input = texts(&line["in"]);
        let config = Config::new([
            ("CALLS_RELAY_EXTRA_RANGES".to_owned(), input[1].clone()),
            ("ENO_TURN_RELAY_IPS".to_owned(), input[2].clone()),
        ]);
        let got = allowed(&config, provider(&line["in"][0]));
        assert_eq!(got, texts(&line["out"]), "{line}");
    }
    for line in recorded("configured") {
        let input = texts(&line["in"]);
        let cx = cx(&[
            ("CF_TURN_KEY_ID", &input[0]),
            ("CF_TURN_KEY_API_TOKEN", &input[1]),
        ]);
        let got = [RelayProvider::Cloudflare, RelayProvider::Eno].map(|p| relay_configured(&cx, p));
        assert_eq!(json!(got), line["out"], "{line}");
    }
}
