//! Every expected value is recorded from the TypeScript (`oracle/vertex.ts`), run against a stand-in for both services.

use std::collections::VecDeque;

use aws_lc_rs::{
    encoding::AsDer,
    rsa::KeySize,
    signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey},
};
use eno_fetch::HangUp;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

const BODIES: &str = include_str!("../../tests/fixtures/vertex_bodies.jsonl");
const REST: &str = include_str!("../../tests/fixtures/vertex_rest.jsonl");
const HOME: &str = "/v1/projects/p/locations/global/collections/default_collection";
const BANDS: &str = r#"{"condition":"trustScore >= 110","boost":0.6},{"condition":"trustScore >= 85 AND trustScore < 110","boost":0.4},{"condition":"trustScore < 60","boost":-0.5}"#;
const SPEC: &str = r#","relevanceThreshold":"LOW","contentSearchSpec":{"summarySpec":{"summaryResultCount":3,"ignoreAdversarialQuery":true,"includeCitations":false,"languageCode":"#;
const TOKEN: &str = r#"{"access_token":"tok","expires_in":3599,"token_type":"Bearer"}"#;

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| js_json::parse(line).unwrap())
}

fn of(kind: &str) -> Vec<Value> {
    let found: Vec<Value> = lines(REST).filter(|l| l["k"] == kind).collect();
    assert!(!found.is_empty(), "{kind}");
    found
}

#[derive(Clone, Debug)]
struct Asked {
    method: String,
    path: String,
    head: String,
    body: String,
}

#[derive(Default)]
struct Services {
    asked: Vec<Asked>,
    answers: VecDeque<(u16, String)>,
    tokens: VecDeque<(u16, String)>,
}

#[derive(Clone)]
struct Stand {
    origin: String,
    services: Arc<Mutex<Services>>,
}

impl Stand {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let services = Arc::new(Mutex::new(Services::default()));
        let held = services.clone();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut read = Vec::new();
                let mut buffer = [0; 4096];
                let (head, body) = loop {
                    let n = stream.read(&mut buffer).await.unwrap();
                    read.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&read);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")?
                                    .trim()
                                    .parse()
                                    .ok()
                            })
                            .unwrap_or(0_usize);
                        if body.len() >= length || n == 0 {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                    assert!(n > 0, "the request broke off");
                };
                let mut first = head.split(' ');
                let asked = Asked {
                    method: first.next().unwrap().to_owned(),
                    path: first.next().unwrap().to_owned(),
                    head: head.clone(),
                    body,
                };
                let (status, answer) = {
                    let mut held = held.lock().unwrap();
                    let token = asked.path == "/token";
                    held.asked.push(asked);
                    if token {
                        held.tokens.pop_front().unwrap_or((200, TOKEN.to_owned()))
                    } else {
                        held.answers.pop_front().unwrap_or((200, "{}".to_owned()))
                    }
                };
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    answer.len(),
                    if status == 204 { "" } else { &answer }
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
                stream.shutdown().await.ok();
            }
        });
        Self { origin, services }
    }

    fn vertex(&self, settings: &[(&str, &str)]) -> Vertex {
        Vertex::with(
            VertexCfg::new(&config(settings)),
            Fetch::inside(HangUp::Fails, &[&self.origin]).unwrap(),
            self.origin.clone(),
            format!("{}/token", self.origin),
        )
    }

    fn answer(&self, status: u16, body: &str) {
        let mut held = self.services.lock().unwrap();
        held.answers.clear();
        held.answers.push_back((status, body.to_owned()));
    }

    /// The questions since the last look, without those for a token.
    fn taken(&self) -> Vec<Asked> {
        let mut held = self.services.lock().unwrap();
        let mut asked = std::mem::take(&mut held.asked);
        asked.retain(|a| a.path != "/token");
        asked
    }
}

fn config(settings: &[(&str, &str)]) -> Config {
    Config::new(
        settings
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned())),
    )
}

/// A throwaway key, made for this run.
fn key() -> &'static (String, Vec<u8>) {
    static KEY: LazyLock<(String, Vec<u8>)> = LazyLock::new(|| {
        let pair = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der = pair.as_der().unwrap();
        let pem = format!(
            "-----BEGIN {0}-----\n{1}\n-----END {0}-----\n",
            "PRIVATE KEY",
            base64::encode(der.as_ref())
        );
        (pem, pair.public_key().as_ref().to_vec())
    });
    &KEY
}

fn credentials() -> String {
    js_json::stringify(&json!({
        "type": "service_account",
        "client_email": "x@p.iam.gserviceaccount.com",
        "private_key": key().0,
    }))
    .unwrap()
}

fn usual(credentials: &str) -> [(&str, &str); 4] {
    [
        ("GOOGLE_VERTEX_PROJECT", "p"),
        ("VERTEX_SEARCH_ENGINE_ID", "e"),
        ("VERTEX_SEARCH_DATASTORE_ID", "d"),
        ("GOOGLE_VERTEX_CREDENTIALS", credentials),
    ]
}

fn filters(recorded: &Value) -> SearchFilters {
    let number = |name: &str| {
        recorded.get(name).map(|v| {
            v.as_f64()
                .unwrap_or_else(|| v.as_str().unwrap().parse().unwrap())
        })
    };
    SearchFilters {
        category_slug: recorded
            .get("categorySlug")
            .map(|v| v.as_str().unwrap().to_owned()),
        min_price_vnd: number("minPriceVnd"),
        max_price_vnd: number("maxPriceVnd"),
        take: number("take").map(|t| t as u32),
        lang: if recorded.get("lang").is_some_and(|l| l == "vi") {
            Lang::Vi
        } else {
            Lang::En
        },
    }
}

fn plain() -> SearchFilters {
    filters(&json!({}))
}

/// The recorded requests with the repeated constants put back.
fn expected(recorded: &Value) -> Vec<(String, String, String)> {
    let preamble = js_json::stringify(PREAMBLE.as_str()).unwrap();
    let requests = recorded.as_array().unwrap();
    requests
        .iter()
        .map(|r| {
            let body = r["body"].as_str().unwrap_or_default();
            let body = body
                .replace("<BANDS>", BANDS)
                .replace("<SPEC>", SPEC)
                .replace("\"<PREAMBLE>\"", &preamble);
            let url = r["url"].as_str().unwrap().replace("<C>", HOME);
            (r["method"].as_str().unwrap().to_owned(), url, body)
        })
        .collect()
}

fn got(asked: &[Asked]) -> Vec<(String, String, String)> {
    asked
        .iter()
        .map(|a| (a.method.clone(), a.path.clone(), a.body.clone()))
        .collect()
}

#[test]
fn the_preamble_is_the_contract_s() {
    assert_eq!(text::utf16_len(&PREAMBLE), 797);
    assert!(PREAMBLE.starts_with("You are eno, the friendly blue bird mascot of eno.vn,"));
}

#[tokio::test]
async fn search_requests_are_the_recorded_bytes() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    let mut cases = 0;
    for case in lines(BODIES) {
        let q = case["q"].as_str().unwrap();
        let f = filters(&case["f"]);
        if case["fn"] == "conciergeSearch" {
            vertex.concierge_search(q, &f).await.unwrap();
        } else {
            vertex.search_listing_ids(q, &f).await.unwrap();
        }
        assert_eq!(got(&stand.taken()), expected(&case["req"]), "{case}");
        cases += 1;
    }
    assert!(cases > 100, "{cases}");
}

#[tokio::test]
async fn answers_are_read_as_recorded() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    for case in of("answer") {
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        stand.answer(status, case["body"].as_str().unwrap());
        let ours = if case["fn"] == "conciergeSearch" {
            let found = vertex.concierge_search("q", &plain()).await;
            found.map(|f| {
                f.map_or(
                    Value::Null,
                    |(answer, ids)| json!({ "answer": answer, "listingIds": ids }),
                )
            })
        } else {
            let found = vertex.search_listing_ids("q", &plain()).await;
            found.map(|f| f.map_or(Value::Null, |ids| json!(ids)))
        };
        match ours {
            Ok(ours) => assert_eq!(ours, strings_only(case["r"].clone()), "{case}"),
            Err(_) => assert_eq!(case["throws"], true, "{case}"),
        }
    }
}

/// Listed: an id that is not a string is left out.
fn strings_only(mut answer: Value) -> Value {
    let ids = match &mut answer {
        Value::Array(ids) => Some(ids),
        other => other.get_mut("listingIds").and_then(Value::as_array_mut),
    };
    if let Some(ids) = ids {
        ids.retain(Value::is_string);
    }
    answer
}

fn listing(l: &Value) -> ListingWithCategorySeller {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    ListingWithCategorySeller {
        id: text(&l["id"]).unwrap(),
        title: text(&l["title"]).unwrap(),
        title_vi: text(&l["titleVi"]),
        description: text(&l["description"]),
        category_slug: text(&l["category"]["slug"]),
        category_name: text(&l["category"]["name"]),
        brand_slug: text(&l["brandSlug"]),
        model: text(&l["model"]),
        price: l["price"].as_f64(),
        currency: text(&l["currency"]),
        district: text(&l["district"]),
        province: text(&l["province"]),
        ward: text(&l["ward"]),
        condition: text(&l["condition"]),
        listing_type: text(&l["listingType"]),
        trust_score: l["seller"]["trustScore"].as_f64(),
        featured: l["featured"] == true,
        posted_at_ms: l["postedAt"]
            .as_str()
            .map(|at| js_compat::date::parse(at).unwrap()),
    }
}

#[test]
fn documents_are_the_recorded_bytes() {
    for case in of("doc") {
        let ours = js_json::stringify(&listing_to_doc(&listing(&case["l"]))).unwrap();
        assert_eq!(ours, case["text"].as_str().unwrap());
    }
}

#[tokio::test]
async fn writes_are_the_recorded_requests() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    let full = lines(REST).find(|l| l["k"] == "doc").unwrap();
    let full = listing(&full["l"]);
    for case in of("upsert") {
        let mut l = full.clone();
        l.id = case["id"].as_str().unwrap().to_owned();
        vertex.upsert(&listing_to_doc(&l)).await.unwrap();
        assert_eq!(got(&stand.taken()), expected(&case["req"]), "{case}");
    }
    for case in of("delete") {
        vertex.delete(case["id"].as_str().unwrap()).await.unwrap();
        assert_eq!(got(&stand.taken()), expected(&case["req"]), "{case}");
    }
    for case in of("writeAnswer") {
        stand.answer(
            u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
            case["body"].as_str().unwrap(),
        );
        let done = if case["fn"] == "upsert" {
            let doc = listing_to_doc(&full);
            vertex.upsert(&doc).await
        } else {
            vertex.delete("a").await
        };
        assert_eq!(done.is_err(), case["throws"] == true, "{case}");
    }
    stand.taken();
    for case in of("importBody") {
        let docs: Vec<ListingDoc> = case["docs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| listing_to_doc(&listing(l)))
            .collect();
        assert_eq!(vertex.import(&docs).await.unwrap(), 2);
        assert_eq!(got(&stand.taken()), expected(&case["req"]), "{case}");
    }
    for case in of("import") {
        let count = case["count"].as_u64().unwrap();
        let docs: Vec<ListingDoc> = (0..count)
            .map(|i| {
                listing_to_doc(&ListingWithCategorySeller {
                    id: format!("i{i}"),
                    title: "t".into(),
                    ..ListingWithCategorySeller::default()
                })
            })
            .collect();
        {
            let mut held = stand.services.lock().unwrap();
            held.answers = case["plan"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    let status = u16::try_from(p["status"].as_u64().unwrap()).unwrap();
                    (status, p["body"].as_str().unwrap().to_owned())
                })
                .collect();
        }
        match vertex.import(&docs).await {
            Ok(taken) => assert_eq!(case["r"], taken, "{case}"),
            Err(_) => assert_eq!(case["throws"], true, "{case}"),
        }
        let sizes: Vec<usize> = stand
            .taken()
            .iter()
            .map(|a| {
                let body = js_json::parse(&a.body).unwrap();
                body["inlineSource"]["documents"].as_array().unwrap().len()
            })
            .collect();
        assert_eq!(json!(sizes), case["sizes"], "{case}");
    }
}

#[tokio::test]
async fn headers_are_the_recorded_ones() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    vertex.concierge_search("q", &plain()).await.unwrap();
    vertex.delete("a").await.unwrap();
    let asked = stand.taken();
    assert_eq!(asked.len(), 2);
    for case in of("headers") {
        for (name, value) in case["headers"].as_object().unwrap() {
            let line = format!("{}: {}", name.to_lowercase(), value.as_str().unwrap());
            for a in &asked {
                let head = a.head.to_lowercase();
                assert!(head.contains(&line.to_lowercase()), "{line} in {head}");
            }
        }
    }
}

#[tokio::test]
async fn settings_as_recorded() {
    let credentials = credentials();
    for case in of("env") {
        let settings: Vec<(&str, &str)> = case["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(n, v)| {
                let v = v.as_str().unwrap();
                (n.as_str(), if v == "<KEY>" { &credentials } else { v })
            })
            .collect();
        let cfg = VertexCfg::new(&config(&settings));
        assert_eq!(case["configured"], vertex_configured(&cfg), "{case}");
        let urls: Vec<String> = case["urls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|u| {
                let home = format!("https://discoveryengine.googleapis.com{HOME}");
                // Listed: `Config` drops an empty setting, so an empty data store reads as an unset one.
                u.as_str()
                    .unwrap()
                    .replace("<C>", &home)
                    .replace("dataStores//", "dataStores/undefined/")
            })
            .collect();
        if urls.is_empty() {
            continue;
        }
        let at = |path: String| format!("{}/v1/{path}", cfg.host());
        let mut ours = Vec::new();
        // Credentials that are no JSON ask nothing.
        if urls.len() == 2 {
            ours.push(at(format!("{}:search", cfg.serving_config())));
            ours.push(at(format!("{}/documents/a", cfg.doc_parent())));
        }
        assert_eq!(ours, urls, "{case}");
    }
}

#[tokio::test]
async fn credentials_and_tokens_as_recorded() {
    let stand = Stand::start().await;
    let good = credentials();
    let with = |change: fn(&mut Value)| {
        let mut json = js_json::parse(&good).unwrap();
        change(&mut json);
        js_json::stringify(&json).unwrap()
    };
    let encoded = base64::encode(good.as_bytes());
    for case in of("cred") {
        let name = case["name"].as_str().unwrap();
        let raw = match name {
            "good" => good.clone(),
            "spaced" => format!("  \n{good}\n "),
            "base64" => encoded.clone(),
            "base64 broken up" => format!("{}\n{}", &encoded[..40], &encoded[40..]),
            "not json" => "garbage".into(),
            "brace not json" => "{oops".into(),
            "empty object" => "{}".into(),
            "no key" => with(|j| {
                j.as_object_mut().unwrap().remove("private_key");
            }),
            "no email" => with(|j| {
                j.as_object_mut().unwrap().remove("client_email");
            }),
            "bad key" => with(|j| j["private_key"] = "nope".into()),
            "no type" => with(|j| {
                j.as_object_mut().unwrap().remove("type");
            }),
            _ => good.clone(),
        };
        let token = match name {
            "token 400" => Some((400, r#"{"error":"invalid_grant","error_description":"no"}"#)),
            "token 500" => Some((500, "x")),
            "token without token" => Some((200, r#"{"expires_in":3599}"#)),
            "token empty" => Some((200, r#"{"access_token":"","expires_in":3599}"#)),
            _ => None,
        };
        if let Some((status, body)) = token {
            let mut held = stand.services.lock().unwrap();
            held.tokens = std::iter::repeat_n((status, body.to_owned()), 4).collect();
        }
        let vertex = stand.vertex(&usual(&raw));
        assert!(vertex.configured(), "{name}");
        let found = vertex.search_listing_ids("q", &plain()).await;
        match found {
            Ok(found) => assert_eq!(json!(found), case["r"], "{name}"),
            Err(_) => assert_eq!(case["throws"], true, "{name}"),
        }
        let tokens = {
            let mut held = stand.services.lock().unwrap();
            held.tokens.clear();
            held.asked.iter().filter(|a| a.path == "/token").count()
        };
        // As `gaxios`: a 500 is asked four times, a 400 once.
        match name {
            "token 500" => assert_eq!(tokens, 4),
            "token 400" => assert_eq!(tokens, 1),
            _ => {}
        }
        assert_eq!(
            !stand.taken().is_empty(),
            case["searched"] == true,
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_token_request_is_the_recorded_one_and_kept() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    vertex.delete("a").await.unwrap();
    vertex.delete("b").await.unwrap();
    let tokens: Vec<Asked> = {
        let held = stand.services.lock().unwrap();
        held.asked
            .iter()
            .filter(|a| a.path == "/token")
            .cloned()
            .collect()
    };
    assert_eq!(tokens.len(), 1);
    let recorded = &of("token")[0];
    assert_eq!(recorded["url"], TOKEN_URL);
    assert_eq!(recorded["method"], tokens[0].method.as_str());
    let form = js_compat::url::parse_query(&tokens[0].body);
    let names: Vec<&str> = form.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(json!(names), recorded["fields"]);
    assert_eq!(recorded["grant"], form[0].1.as_str());
    let parts: Vec<&str> = form[1].1.split('.').collect();
    let text = |part: &str| {
        let plain = part.replace('-', "+").replace('_', "/");
        String::from_utf8(base64::decode_lenient(&plain)).unwrap()
    };
    assert_eq!(recorded["header"], text(parts[0]));
    let claims = text(parts[1]);
    let read = js_json::parse(&claims).unwrap();
    let (exp, iat) = (read["exp"].as_u64().unwrap(), read["iat"].as_u64().unwrap());
    assert_eq!(recorded["life"], exp - iat);
    let template = recorded["claims"].as_str().unwrap();
    assert_eq!(
        claims,
        template
            .replace("<EXP>", &exp.to_string())
            .replace("<IAT>", &iat.to_string())
    );
    let signature = parts[2].replace('-', "+").replace('_', "/");
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &key().1)
        .verify(
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &base64::decode_lenient(&signature),
        )
        .unwrap();
}

#[tokio::test]
async fn a_token_that_ends_soon_is_not_used_again() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    let short = (200, r#"{"access_token":"s","expires_in":30}"#.to_owned());
    stand.services.lock().unwrap().tokens = [short.clone(), short].into();
    vertex.delete("a").await.unwrap();
    vertex.delete("b").await.unwrap();
    let held = stand.services.lock().unwrap();
    assert_eq!(held.asked.iter().filter(|a| a.path == "/token").count(), 2);
}

#[tokio::test]
async fn unset_asks_nothing() {
    let stand = Stand::start().await;
    let vertex = stand.vertex(&[]);
    assert_eq!(vertex.concierge_search("q", &plain()).await, Ok(None));
    assert_eq!(vertex.search_listing_ids("q", &plain()).await, Ok(None));
    assert_eq!(vertex.delete("a").await, Ok(()));
    assert_eq!(vertex.import(&[]).await, Ok(0));
    assert!(stand.services.lock().unwrap().asked.is_empty());
}

impl Stand {
    fn tokens_asked(&self) -> usize {
        let held = self.services.lock().unwrap();
        held.asked.iter().filter(|a| a.path == "/token").count()
    }

    fn refuse_tokens(&self, times: usize) {
        let refusal = (503, "{}".to_owned());
        self.services.lock().unwrap().tokens = std::iter::repeat_n(refusal, times).collect();
    }
}

#[tokio::test]
async fn searches_at_the_same_moment_share_one_failed_token_request() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    stand.refuse_tokens(24);
    let searches: Vec<_> = (0..6)
        .map(|_| {
            let vertex = vertex.clone();
            tokio::spawn(async move { vertex.concierge_search("q", &plain()).await })
        })
        .collect();
    for search in searches {
        let failed = search.await.unwrap();
        assert!(matches!(failed, Err(VertexError::Token(_))), "{failed:?}");
    }
    assert_eq!(stand.tokens_asked(), 4);
    // A failure is not kept: the next search asks again.
    stand.refuse_tokens(0);
    assert!(vertex.concierge_search("q", &plain()).await.is_ok());
    assert_eq!(stand.tokens_asked(), 5);
}

#[tokio::test]
async fn a_visitor_who_leaves_does_not_restart_the_token_request() {
    let stand = Stand::start().await;
    let credentials = credentials();
    let vertex = stand.vertex(&usual(&credentials));
    stand.refuse_tokens(24);
    let search = || {
        let vertex = vertex.clone();
        tokio::spawn(async move { vertex.concierge_search("q", &plain()).await })
    };
    let (first, second) = (search(), search());
    while stand.tokens_asked() < 2 {
        sleep(Duration::from_millis(5)).await;
    }
    first.abort();
    assert!(second.await.unwrap().is_err());
    assert_eq!(stand.tokens_asked(), 4);
    // Everybody leaves: the request goes with them, and the next search starts its own.
    let last = search();
    while stand.tokens_asked() < 5 {
        sleep(Duration::from_millis(5)).await;
    }
    last.abort();
    assert!(last.await.is_err());
    stand.refuse_tokens(0);
    assert!(vertex.concierge_search("q", &plain()).await.is_ok());
    assert_eq!(stand.tokens_asked(), 6);
}
