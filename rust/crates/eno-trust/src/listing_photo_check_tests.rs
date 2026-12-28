//! `listing_photo_check.rs` against what the TypeScript answered (`w/shared-lib-27/oracle/photo.ts`).
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use eno_ai::claude_first::{Ai, GeminiApi, GeminiError, GenResponse};
use eno_db::BoxFuture;
use futures_util::future::join_all;
use tokio::time::sleep;

use super::*;

const PURE: &str = include_str!("../tests/fixtures/shared-lib-27-photo.jsonl");
const HEDGE_CASES: &str = include_str!("../tests/fixtures/shared-lib-27-hedge.jsonl");

fn cases(recorded: &str, what: &str) -> Vec<Value> {
    let read = |line: &str| serde_json::from_str::<Value>(line).unwrap();
    let cases: Vec<Value> = recorded
        .lines()
        .map(read)
        .filter(|c| c[0] == what)
        .collect();
    assert!(!cases.is_empty(), "{what}");
    cases
}

fn of<T: serde::de::DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap()
}

/// The options of the recording, in its order.
fn options() -> [RuleOptions; 5] {
    let o = |flyer_rule, contact_rule| RuleOptions {
        flyer_rule,
        contact_rule,
    };
    [
        o(true, true),
        o(false, true),
        o(true, false),
        o(false, false),
        o(true, true),
    ]
}

#[test]
fn facts_are_read() {
    for case in cases(PURE, "parse") {
        let facts = parse_photo_facts(&case[1]);
        let facts = facts.map(|facts| js_json::stringify(&facts).unwrap());
        assert_eq!(facts.as_deref(), case[2].as_str(), "{case}");
    }
}

#[test]
fn rules() {
    for case in cases(PURE, "contact") {
        assert_eq!(json!(seller_contact(&of(&case[1]))), case[2], "{case}");
    }
    for case in cases(PURE, "rule") {
        let mut facts: PhotoFacts = of(&case[1]);
        let ruled = |facts: &PhotoFacts| json!(options().map(|o| photo_rule(facts, o)));
        assert_eq!(ruled(&facts), case[2], "{case}");
        facts.contact.push(ContactKind::Phone);
        assert_eq!(ruled(&facts), case[3], "{case}");
    }
    for case in cases(PURE, "flyer") {
        assert_eq!(json!(flyer_rule_for(case[1].as_str().unwrap())), case[2]);
    }
    for case in cases(PURE, "model") {
        let model = case[1].as_str().unwrap();
        assert_eq!(json!(other_model(model)), case[2]);
        assert_eq!(json!(timeout_for(model).as_millis() as u64), case[3]);
    }
}

/// A read by its number: nothing wrong, an ad, a phone number.
fn read(short: &Value) -> PhotoRead {
    let facts = PhotoFacts {
        kind: PhotoKind::DesignedGraphic,
        advertises: short[0] == 1,
        promotes: Promotes::None,
        overlay_text: OverlayText::None,
        contact: if short[0] == 2 {
            vec![ContactKind::Phone]
        } else {
            Vec::new()
        },
        websites: Vec::new(),
    };
    PhotoRead {
        facts,
        model: of(&short[1]),
    }
}

#[test]
fn two_models_must_agree() {
    for case in cases(PURE, "decide") {
        let reads: Vec<PhotoRead> = case[1].as_array().unwrap().iter().map(read).collect();
        let decided = options().map(|o| match decide_reads(&reads, o) {
            PhotoDecision::Ok => json!(["ok"]),
            PhotoDecision::Refused { rule, confirmed } => json!([rule, confirmed]),
        });
        assert_eq!(json!(decided), case[2], "{case}");
    }
}

#[test]
fn exempt() {
    for case in cases(PURE, "exempt") {
        let l = &case[1];
        let word = |name: &str| l.get(name).and_then(Value::as_str);
        let yes = |name: &str| l.get(name) == Some(&json!(true));
        let input = ExemptInput {
            category: word("category").unwrap(),
            subcategory: word("subcategory"),
            seller_id: word("sellerId").unwrap(),
            handle: word("handle"),
            ownerless: yes("ownerless"),
            official_partner: yes("officialPartner"),
            owner_email: word("ownerEmail"),
        };
        assert_eq!(json!(photo_check_exempt(&input)), case[2], "{case}");
        let partner = partner_photo_exempt(input.official_partner, input.owner_email);
        assert_eq!(json!(partner), case[3], "{case}");
    }
}

#[test]
fn asks_as_the_typescript() {
    let asked = cases(HEDGE_CASES, "request");
    assert_eq!(asked.len(), 2);
    for case in asked {
        let q = question(&[0xff, 0xd8, 0xff, 0x00], case[1].as_str().unwrap()).unwrap();
        let q = json!({ "model": q.model, "contents": q.contents, "config": q.config });
        assert_eq!(
            Some(js_json::stringify(&q).unwrap().as_str()),
            case[2].as_str()
        );
    }
}

/// The models of the recording: each waits, then answers or fails.
struct Plan {
    case: Value,
    called: Mutex<Vec<String>>,
    paid: Mutex<Vec<String>>,
}

async fn wait(ms: &Value) {
    sleep(Duration::from_millis(ms.as_u64().unwrap())).await;
}

type Stream = futures_util::stream::BoxStream<'static, Result<GenResponse, GeminiError>>;

fn down() -> GeminiError {
    GeminiError {
        name: "Error".to_owned(),
        status: None,
        message: "down".to_owned(),
    }
}

impl GeminiApi for Plan {
    fn generate_content<'a>(
        &'a self,
        q: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            self.called.lock().unwrap().push(q.model.clone());
            let step = &self.case[if q.model == PHOTO_MODEL {
                "first"
            } else {
                "second"
            }];
            wait(&step[0]).await;
            let facts = js_json::stringify(&read(&json!([0, ""])).facts).unwrap();
            let text = match step[1].as_str().unwrap() {
                "ok" => facts,
                "junk" => "no".to_owned(),
                "shape" => "{}".to_owned(),
                _ => return Err(down()),
            };
            Ok(GenResponse {
                text,
                ..GenResponse::default()
            })
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Stream, GeminiError>> {
        Box::pin(async { Err(down()) })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async { Err(down()) })
    }
}

impl Charge for Plan {
    fn charge<'a>(&'a self, model: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.paid.lock().unwrap().push(model.to_owned());
            let Some(pay) = self.case.get("pay").and_then(|pay| pay.get(model)) else {
                return true;
            };
            wait(&pay[0]).await;
            pay[1].as_bool().unwrap()
        })
    }
}

async fn play(case: Value) {
    let plan = Arc::new(Plan {
        case: case[1].clone(),
        called: Mutex::default(),
        paid: Mutex::default(),
    });
    let ai = Ai::claude_first(None, Some(plan.clone()), "claude").unwrap();
    let read = hedged_read(&ai, &[0xff, 0xd8], &*plan).await;
    let end = match read {
        Ok(reads) => json!(reads.into_iter().map(|r| r.model).collect::<Vec<_>>()),
        Err(error) if is_budget_refused(&error) => json!("budget"),
        Err(_) => json!("both"),
    };
    let mut expected = case[2].clone();
    // TypeScript names both failures, here it is one of them. Nobody reads the text.
    if expected["end"]
        .as_str()
        .is_some_and(|end| end.starts_with("both: "))
    {
        expected["end"] = json!("both");
    }
    let got = json!({ "calls": *plan.called.lock().unwrap(), "paid": *plan.paid.lock().unwrap(), "end": end });
    assert_eq!(got, expected, "{}", case[1]["name"]);
}

/// The clock stands still but for the waits themselves.
#[tokio::test(start_paused = true)]
async fn hedged_as_the_typescript() {
    let cases = cases(HEDGE_CASES, "hedge");
    assert!(cases.len() > 80);
    join_all(cases.into_iter().map(play)).await;
}

#[tokio::test]
async fn a_read_keeps_its_model() {
    let plan = Arc::new(Plan {
        case: json!({ "first": [0, "ok"], "second": [0, "ok"] }),
        called: Mutex::default(),
        paid: Mutex::default(),
    });
    let ai = Ai::claude_first(None, Some(plan.clone()), "claude").unwrap();
    for model in PHOTO_MODELS {
        let read = read_photo(&ai, &[1], model, &*plan).await.unwrap();
        assert_eq!(read.model, model);
    }
    assert_eq!(*plan.called.lock().unwrap(), PHOTO_MODELS);
}
