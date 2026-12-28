//! The files of unit `shared-lib-3` against what TypeScript answered. `SHARED_LIB_3_FULL` names the folder with the whole recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use eno_base::compliance_account_state::VerificationStatus;
use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::publish_guard::{IdentityBlockCode, PublishBlockCode};
use eno_core::cx::Config;
use eno_db::DbTime;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::compliance_derive_verification::{
    VerificationRow, as_status, derive_verification, start_of_ict_day,
};
use crate::compliance_legal_archive::{LegalDoc, archive, archived_path, superseded};
use crate::compliance_publish_block_response::{
    publish_blocked_body, publish_blocked_json, publish_blocked_v1,
};
use crate::compliance_seller_publish_gate::{
    Decision, decide_before_status, decide_owned, decision_for_status,
};
use crate::compliance_subject_hash::{
    hmac_subject, identity_hashing_available, subject_hash_equals,
};
use crate::listing_photo_check as check;
use crate::listing_photo_hold::{RemovedPhoto, not_photo_held_sql, stripped_photos_of};
use crate::listing_photo_pass::{PhotoVerdict, plan_photo_pass, restore_order};
use crate::profile::provider_avatar_url;
use crate::push::is_allowed_push_endpoint;
use crate::user_blocks::BlockHandles;

fn cases(name: &str, kept: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(kept);
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect()
}

fn config(values: &[(&str, &str)]) -> Config {
    Config::new(
        values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    )
}

fn time(value: &Value) -> Option<DbTime> {
    DbTime::from_millis(value.as_i64()?)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn compare(
    name: &str,
    kept: &str,
    answer: impl Fn(&str, &Value) -> Value,
) -> BTreeMap<String, usize> {
    let mut seen = BTreeMap::new();
    for case in cases(name, kept) {
        let kind = text(&case["f"]);
        let got = answer(kind, &case["a"]);
        assert!(same(&got, &case["out"]), "{case}\n     got {got}");
        *seen.entry(kind.to_owned()).or_insert(0) += 1;
    }
    seen
}

/// `1` and `1.0` are one number in JavaScript.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|((k, a), (l, b))| k == l && same(a, b))
        }
        _ => a == b,
    }
}

fn decision(d: Decision) -> Value {
    match d {
        Decision::Allowed => json!({ "ok": true }),
        Decision::Refused(code) => json!({ "ok": false, "code": code.as_str() }),
    }
}

fn row(a: &Value) -> AuditInput<'_> {
    AuditInput {
        actor_type: match text(&a["actorType"]) {
            "user" => ActorType::User,
            "admin" => ActorType::Admin,
            "authority" => ActorType::Authority,
            _ => ActorType::System,
        },
        actor_id: a["actorId"].as_str(),
        actor_ip: a["actorIp"].as_str(),
        action: text(&a["action"]),
        subject_type: match text(&a["subjectType"]) {
            "profile" => SubjectType::Profile,
            "listing" => SubjectType::Listing,
            "seller" => SubjectType::Seller,
            _ => SubjectType::Consent,
        },
        subject_id: text(&a["subjectId"]),
        detail: &a["detail"],
        legal_basis: match a["legalBasis"].as_str() {
            None => None,
            Some("ecommerceLaw") => Some(LegalBasisKey::EcommerceLaw),
            Some(_) => Some(LegalBasisKey::IdentityDecree),
        },
    }
}

fn verification(a: &Value) -> VerificationRow {
    VerificationRow {
        id: text(&a["id"]).to_owned(),
        tier: text(&a["tier"]).to_owned(),
        method: text(&a["method"]).to_owned(),
        status: text(&a["status"]).to_owned(),
        decided_at: time(&a["decidedAt"]),
        document_expires_at: time(&a["documentExpiresAt"]),
        assurance_level: a["assuranceLevel"].as_str().map(str::to_owned),
    }
}

/// What `hmacSubject` of the TypeScript answered with this key.
#[test]
fn a_document_number_has_one_hash_in_both_apps() {
    let config = config(&[("IDENTITY_HASH_PEPPER", "a-pepper-for-tests-of-32-letters")]);
    assert!(identity_hashing_available(&config));
    for (raw, issuer, hash) in [
        (
            "x 12-345<<67",
            Some("vnm"),
            "c5a75b43f5597dac7a4e320f75c8ccedc5eb1428a108cc50e56d15117479df61",
        ),
        (
            "X1234567",
            None,
            "c46d7f08452cbc5d3b58b9e315b3b64990dce244c4c333fa7d9e73d0bf1faa43",
        ),
        (
            "ß ı\u{a0}é9",
            Some("Fra"),
            "423484e4e238ad0a2a3354076b2e959360f002b24d8f5679d46abe85f10bbdf8",
        ),
    ] {
        assert_eq!(hmac_subject(&config, raw, issuer).unwrap(), hash, "{raw}");
    }
}

#[test]
fn compliance_as_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib-3-audit.jsonl");
    let config = config(&[("IDENTITY_HASH_PEPPER", "a-pepper-for-tests")]);
    let code = |name: &Value| -> PublishBlockCode { serde_json::from_value(name.clone()).unwrap() };
    let identity = |name: &Value| IdentityBlockCode::parse(text(name)).unwrap();
    let seen = compare("audit", kept, |kind, a| match kind {
        "audit" => {
            let row = row(&a["row"]);
            let at = time(&a["row"]["at"]).unwrap();
            json!([
                canonical_json(row.detail),
                compute_row_hash(a["prev"].as_str(), &row, at)
            ])
        }
        "derive" => {
            let rows: Vec<_> = a["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(verification)
                .collect();
            let at = time(&a["at"]).unwrap();
            let (status, source) = derive_verification(&rows, at);
            json!([
                status.as_str(),
                source.map(|row| &row.id),
                start_of_ict_day(at).millis()
            ])
        }
        "status" => json!(as_status(text(a)).map(VerificationStatus::as_str)),
        "decision" => decision(decision_for_status(text(a))),
        "owned" => decision(decide_owned(
            text(&a["s"]),
            a["created"].as_i64(),
            a["now"].as_i64().unwrap(),
        )),
        "before" => {
            let (enforced, guest) = (a["enforced"] == true, a["guestCreate"] == true);
            json!(decide_before_status(enforced, a["ownerId"].as_str(), guest).map(decision))
        }
        "subject" => match hmac_subject(&config, text(&a["raw"]), a["issuer"].as_str()) {
            Ok(hash) => json!(hash),
            Err(error) => json!({ "error": error.to_string() }),
        },
        "hashing" => json!(identity_hashing_available(&config)),
        "archive" => {
            let docs = match text(&a[0]) {
                "both" => vec![LegalDoc::Terms, LegalDoc::Regulations],
                "terms" => vec![LegalDoc::Terms],
                _ => vec![LegalDoc::Regulations],
            };
            let answers = docs.into_iter().map(|doc| {
                let old = superseded(doc, text(&a[1])).unwrap();
                let dates = old.dates().unwrap();
                json!([
                    { "version": old.by, "published": old.published, "inForce": old.in_force },
                    { "publishedVi": dates.published_vi, "publishedEn": dates.published_en, "inForceVi": dates.in_force_vi, "inForceEn": dates.in_force_en },
                ])
            });
            let answers: Vec<Value> = answers.collect();
            assert!(answers.iter().all(|answer| *answer == answers[0]));
            answers[0].clone()
        }
        "path" => json!(archived_path(LegalDoc::Terms, "3")),
        "body" => {
            let status = a["status"].as_str().and_then(as_status);
            json!(publish_blocked_body(
                code(&a["code"]),
                status,
                a["draft"] == true
            ))
        }
        "json" => json!(publish_blocked_json(identity(a))),
        "v1" => json!(publish_blocked_v1(identity(a))),
        _ => panic!("{kind}"),
    });
    assert_eq!(seen.len(), 13, "{seen:?}");
    let listed = archive(LegalDoc::Terms).len() + archive(LegalDoc::Regulations).len();
    assert_eq!(listed, seen["archive"] + 1, "version 1 stands for both");
}

#[test]
fn a_hash_needs_its_key_and_is_compared_whole() {
    assert!(!identity_hashing_available(&config(&[])));
    assert!(hmac_subject(&config(&[]), "1", None).is_err());
    let hash = "ab".repeat(32);
    assert!(subject_hash_equals(&hash, &hash.clone()));
    assert!(!subject_hash_equals(&hash, &"ac".repeat(32)));
    assert!(!subject_hash_equals(&hash, "ab"));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exempt {
    category: String,
    subcategory: Option<String>,
    seller_id: String,
    handle: Option<String>,
    ownerless: bool,
    official_partner: bool,
    owner_email: Option<String>,
}

fn rules(o: &Value) -> check::RuleOptions {
    check::RuleOptions {
        flyer_rule: o["flyerRule"] == true,
        contact_rule: o["contactRule"] == true,
    }
}

fn texts(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn photos_as_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib-3-photos.jsonl");
    let facts = |f: &Value| check::parse_photo_facts(f).unwrap();
    let seen = compare("photos", kept, |kind, a| match kind {
        "parse" => json!(check::parse_photo_facts(a)),
        "rule" => {
            let f: check::PhotoFacts = serde_json::from_value(a["f"].clone()).unwrap();
            json!([
                check::photo_rule(&f, rules(&a["o"])),
                check::seller_contact(&f)
            ])
        }
        "decide" => {
            let reads = a["reads"]
                .as_array()
                .unwrap()
                .iter()
                .map(|read| check::PhotoRead {
                    facts: facts(&read["facts"]),
                    model: text(&read["model"]).to_owned(),
                });
            match check::decide_reads(&reads.collect::<Vec<_>>(), rules(&a["o"])) {
                check::PhotoDecision::Ok => json!({ "rule": "ok" }),
                check::PhotoDecision::Refused { rule, confirmed } => {
                    json!({ "rule": rule, "confirmed": confirmed })
                }
            }
        }
        "models" => {
            let models = check::PHOTO_MODELS;
            let ms = |m| u64::try_from(check::timeout_for(m).as_millis()).unwrap();
            let shelves = check::EXEMPT_OWNERLESS_IN.map(|(category, subcategory)| json!({ "category": category, "subcategory": subcategory }));
            json!([models, models.map(ms), models.map(check::other_model), check::other_model("x"), {
                "categories": check::EXEMPT_CATEGORIES,
                "sellerIds": check::EXEMPT_SELLER_IDS,
                "handles": check::EXEMPT_HANDLES,
                "ownerlessIn": shelves,
            }])
        }
        "exempt" => {
            let l: Exempt = serde_json::from_value(a.clone()).unwrap();
            let input = check::ExemptInput {
                category: &l.category,
                subcategory: l.subcategory.as_deref(),
                seller_id: &l.seller_id,
                handle: l.handle.as_deref(),
                ownerless: l.ownerless,
                official_partner: l.official_partner,
                owner_email: l.owner_email.as_deref(),
            };
            let partner = check::partner_photo_exempt(l.official_partner, l.owner_email.as_deref());
            json!([
                check::photo_check_exempt(&input),
                partner,
                check::flyer_rule_for(&l.category)
            ])
        }
        "plan" => {
            let verdicts = a["v"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| match text(&v["kind"]) {
                    "ok" => PhotoVerdict::Ok,
                    "bad" if v["rule"] == "flyer" => PhotoVerdict::Bad(check::Refused::Flyer),
                    "bad" => PhotoVerdict::Bad(check::Refused::Contact),
                    _ => PhotoVerdict::Unknown {
                        budget: v["budget"] == true,
                    },
                });
            json!(plan_photo_pass(
                &verdicts.collect::<Vec<_>>(),
                a["held"] == true
            ))
        }
        "restore" => {
            let strips = a["strips"].as_array().unwrap().iter();
            let strips: Vec<_> = strips.map(|s| stripped_photos_of(s).unwrap()).collect();
            let (images, restored) =
                restore_order(&texts(&a["current"]), &strips, &texts(&a["keys"]));
            json!({ "images": images, "restored": restored })
        }
        "stripped" => json!(stripped_photos_of(a)),
        "heldSql" => match not_photo_held_sql(text(a)) {
            Ok(sql) => json!(sql),
            Err(error) => json!({ "error": error.to_string() }),
        },
        _ => panic!("{kind}"),
    });
    assert_eq!(seen.len(), 9, "{seen:?}");
    let photo: RemovedPhoto =
        serde_json::from_value(json!({ "i": 0, "url": "u", "key": "k" })).unwrap();
    assert_eq!(photo.rule, None);
}

#[test]
fn people_as_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib-3-people.jsonl");
    let handles =
        BlockHandles::from_config(&config(&[("SUPABASE_SECRET_KEY", "a-secret-for-tests")]));
    let handles = handles.unwrap();
    let id = |value: &Value| Uuid::parse_str(text(value)).unwrap();
    let seen = compare("people", kept, |kind, a| match kind {
        "handle" => json!(handles.person(id(&a[0]), id(&a[1]))),
        "shop" => json!(handles.shop(id(&a[0]), text(&a[1]))),
        "avatar" => json!(provider_avatar_url(a)),
        "endpoint" => json!(is_allowed_push_endpoint(text(a))),
        "admin" => {
            let emails = config(&[("ADMIN_EMAILS", a[0].as_str().unwrap_or_default())]);
            let emails = eno_session::admin::AdminEmails::from_config(&emails);
            json!([emails.list(), emails.contains(a[1].as_str())])
        }
        _ => panic!("{kind}"),
    });
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert!(BlockHandles::from_config(&config(&[])).is_none());
}
