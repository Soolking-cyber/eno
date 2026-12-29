//! Against `oracle/pure.ts`, which asked the TypeScript. `ENO_ADS_JEV_FULL`: the longer recording instead of the kept one.
#![allow(clippy::unwrap_used, clippy::panic)]

use aws_lc_rs::digest::{SHA256, digest};
use js_compat::url::Query;

use super::*;
use crate::{
    offer::{AdKind, HEADER_CREATIVE_ID, Transport, ad_payment_required},
    serve::{HasId, ad_eligible_request, with_ad},
    x402_config::x402_config,
};

fn sha(text: &str) -> String {
    let hash = digest(&SHA256, text.as_bytes());
    let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    hex[..16].to_owned()
}

/// The settings of a server at `site`.
fn at(site: &Value) -> Config {
    let site = site.as_str().map(str::to_owned);
    Config::new(site.map(|site| ("NEXT_PUBLIC_APP_URL".to_owned(), site)))
}

fn scores(v: &Value) -> JevScores {
    let v: Vec<f64> = serde_json::from_value(v.clone()).unwrap();
    JevScores(v.try_into().unwrap())
}

struct Row(String);

impl HasId for Row {
    fn id(&self) -> &str {
        &self.0
    }
}

fn answer(case: &Value) -> Value {
    let text = |i: usize| case[i].as_str();
    let text_of = |i: usize| text(i).unwrap();
    match text_of(0) {
        "policy" => {
            let urls = OfferUrls::from_config(&at(&case[1])).unwrap();
            let policy = urls.policy_url();
            json!([policy.strip_suffix("/advertising-policy"), policy])
        }
        "pay" => {
            let cfg = x402_config(&|name: &str| {
                let value = match name {
                    "X402_PAY_TO" => "0x209693Bc6afc0C5328bA36FaF03C514EF312287C",
                    "X402_NETWORK" => "eip155:84532",
                    "X402_FACILITATOR_URL" => "http://127.0.0.1:9/f",
                    "X402_AD_PRICE_ATOMIC" => text(2)?,
                    _ => return None,
                };
                Some(value.to_owned())
            });
            let transport = match text_of(3) {
                "http" => Transport::Http,
                _ => Transport::Mcp,
            };
            let kind = match text_of(4) {
                "listing" => AdKind::Listing,
                _ => AdKind::Creative,
            };
            let urls = OfferUrls::from_config(&at(&case[1])).unwrap();
            let hours = case[6].as_u64().unwrap() as u32;
            let cfg = cfg.unwrap().unwrap();
            let asked = ad_payment_required(&urls, &cfg, transport, text(5), hours, kind);
            let asked = json::stringify(&asked).unwrap();
            json!([sha(&asked), text::utf16_len(&asked)])
        }
        "questions" => {
            let questions = json::stringify(&jev_ad_questions()).unwrap();
            json!([sha(&questions), words().questions_hash])
        }
        "key" => json!([ad_review_key(text_of(1))]),
        "counts" => {
            let set = text(2).map(|v| ("AD_REVIEW_ALLOW_PROVISIONAL".to_owned(), v.to_owned()));
            let allowed = provisional_review_allowed(&Config::new(set));
            let model = text_of(1);
            json!([
                is_provisional_review(model),
                review_counts_here(model, allowed)
            ])
        }
        "state" => {
            let w = |i: usize| case[1][i].as_str();
            json!([jev_ad_state(&AdWords {
                advertiser_name: w(0).unwrap(),
                legal_name: w(1).unwrap(),
                headline: w(2).unwrap(),
                body: w(3),
                permit_ref: w(4),
                landing_host: w(5).unwrap(),
                landing_final_host: w(6),
                landing_title: w(7),
                landing_description: w(8),
            })])
        }
        "answers" => json!([read_jev_answers(Some(&case[1])).map(|s| s.0)]),
        "verdict" => {
            let (refusals, permits) = jev_ad_verdict(&scores(&case[1]));
            json!([refusals, permits])
        }
        "one" => {
            let mut all = [0.01; 32];
            all[case[1].as_u64().unwrap() as usize] = case[2].as_f64().unwrap();
            let (refusals, permits) = jev_ad_verdict(&JevScores(all));
            json!([refusals, permits])
        }
        "eligible" => {
            let q = Query::parse(text_of(1));
            let offset = case[2].as_i64().unwrap();
            json!([ad_eligible_request(&q, offset, case[3] == true)])
        }
        "with" => {
            let rows = case[1].as_array().unwrap().iter();
            let rows = rows
                .map(|id| Row(id.as_str().unwrap().to_owned()))
                .collect();
            let page = with_ad(rows, text(2).map(|id| Row(id.to_owned())));
            json!([page.iter().map(HasId::id).collect::<Vec<_>>()])
        }
        other => panic!("{other}"),
    }
}

#[test]
fn as_in_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib_ads-4-pure.jsonl");
    let full = std::env::var("ENO_ADS_JEV_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let (mut seen, mut wrong) = (0, Vec::new());
    for line in full.as_deref().unwrap_or(kept).lines() {
        let case = json::parse(line).unwrap();
        let got = answer(&case);
        let from = case.as_array().unwrap().len() - got.as_array().unwrap().len();
        let want = Value::from(case.as_array().unwrap()[from..].to_vec());
        if json::stringify(&got).unwrap() != json::stringify(&want).unwrap() {
            wrong.push(format!("{line}\n  {got}"));
        }
        seen += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
    assert!(seen > 400, "{seen}");
}

#[test]
fn the_exported_words_fit_the_code() {
    let file = json::parse(include_str!("../../../contract/ad-offer.json")).unwrap();
    // TypeScript's own key with this wording: another one would have every stored ad reviewed, and paid for, again.
    assert_eq!(file["reviewKey"], ad_review_key("{GEMINI}"));
    let classes: Vec<&String> = file["questions"].as_object().unwrap().keys().collect();
    assert_eq!(json!(AdQuestionKey::ALL), json!(classes));
    for question in words().questions.values() {
        assert_eq!(
            question.refusal.is_none(),
            question.family == Family::Permit
        );
    }
    assert_eq!(JEV_AD_CALIBRATION.unwrap().model, JEV_AD_MODEL);
    assert!(read_jev_answers(None).is_none());

    let description = file["asked"]["http"]["resource"]["description"]
        .as_str()
        .unwrap();
    assert!(text::utf16_len(description) <= 500);
    let limits = crate::creative_review::AD_FIELD_LIMITS;
    let placement = &file["offer"]["creative_ads"]["placement"];
    assert_eq!(placement["headline_max"], limits.headline);
    assert_eq!(placement["body_max"], limits.body);
    assert_eq!(placement["advertiser_name_max"], limits.advertiser_name);
    assert_eq!(
        placement["image"]["max_bytes"],
        crate::creative_review::AD_IMAGE_MAX_BYTES
    );
    assert_eq!(
        placement["image"]["min_px"],
        crate::creative_review::AD_IMAGE_MIN_EDGE
    );
    assert_eq!(placement["max_hours"], crate::book::AD_CREATIVE_MAX_HOURS);
    let offer = &file["offer"];
    assert_eq!(offer["max_hours"], crate::x402_config::AD_MAX_HOURS);
    assert_eq!(
        offer["price_vnd_reference"],
        crate::x402_config::AD_PRICE_VND
    );
    assert_eq!(offer["duration_days"], crate::x402_config::AD_DAYS);
    for (period, sold) in crate::bank_periods::BankPeriod::ALL
        .into_iter()
        .zip(offer["bank_transfer"]["periods"].as_array().unwrap())
    {
        let ours =
            json!({ "period": period, "days": period.days(), "price_vnd": period.price_vnd() });
        assert_eq!(ours, *sold);
    }
    let approved = offer["creative_ads"]["flow"]["http"][2].as_str().unwrap();
    assert!(approved.contains(HEADER_CREATIVE_ID));
}

/// TypeScript sends the first half of the emoji: `x\ud83d`. Here it is the sign for a letter that is none.
#[test]
fn an_emoji_cut_in_half() {
    let title = format!("{}😀", "x".repeat(199));
    let state = jev_ad_state(&AdWords {
        advertiser_name: "",
        legal_name: "",
        headline: "",
        body: None,
        permit_ref: None,
        landing_host: "a.vn",
        landing_final_host: Some("a.vn"),
        landing_title: Some(&title),
        landing_description: None,
    });
    assert!(state.contains("xx\u{fffd}\"\n"));
    assert!(!state.contains("redirects"));
}
