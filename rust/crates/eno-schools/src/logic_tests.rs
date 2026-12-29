//! `logic.ts`, `constants.ts`, `logos.ts` and `page-seo.ts`, against TypeScript's answers (`oracle/pure.ts`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eno_base::schools_constants as c;
use eno_db::DbTime;
use serde_json::{Value, json};

use super::*;
use crate::{
    import_entries::slugify,
    logos::school_logo,
    page_seo::{
        school_org_ld, school_page_indexable, school_page_jobs_only, school_page_title,
        shown_website,
    },
    testkit::{Differences, cases, fixtures, int, str_of},
};

#[test]
fn tables_as_typescript() {
    let want = cases(&fixtures!("tables")).remove(0)[2].take();
    let pairs = |ids: &[&str], labels: &[c::Label]| {
        ids.iter()
            .zip(labels)
            .map(|(id, label)| json!([id, label]))
            .collect::<Vec<_>>()
    };
    let got = json!({
        "kinds": c::SCHOOL_KINDS.map(|k| json!([k, k.label()])),
        "tenures": pairs(&c::TENURES, &c::TENURE_LABEL),
        "roles": pairs(&c::ROLES, &c::ROLE_LABEL),
        "employments": pairs(&c::EMPLOYMENTS, &c::EMPLOYMENT_LABEL),
        "good": c::GOOD_TAGS,
        "bad": c::BAD_TAGS,
        "tags": c::TAG_LABEL,
        "areas": c::HCMC_AREAS,
        "areasVi": c::HCMC_AREAS.map(|a| c::area_label(a, "vi")),
        "reasons": pairs(&c::REPORT_REASONS, &c::REPORT_REASON_LABEL),
        "numbers": [c::ELIGIBLE_ACCOUNT_AGE_DAYS, i64::try_from(c::PAY_MIN_REPORTS).unwrap(), i64::from(c::PAY_MAX_AGE_YEARS),
            c::REVIEW_TEXT_MAX, c::REVIEW_ADVICE_MAX, c::REVIEW_TEXT_MIN, c::PURGE_AFTER_DAYS, c::PENDING_MAX_DAYS,
            c::ORPHAN_REVIEW_DAYS, c::PROOFS_PENDING_MAX, c::VOTE_LOG_KEEP_DAYS, c::SUGGESTION_NOTE_MAX,
            c::SUGGESTIONS_PENDING_MAX, i64::from(c::AWARD_FIRST_YEAR), c::AWARD_MIN_VOTERS, c::AWARD_MIN_REVIEWS,
            i64::try_from(c::AWARD_PLACES).unwrap()],
        "flags": [c::REQUIRE_PHONE, c::VOTES_NEED_IDENTITY, c::REVIEWS_NEED_PROOF],
        "texts": [c::VERIFY_IDENTITY_PATH, c::SCHOOLS_PATH, c::SCHOOLS_SUBDOMAIN, c::EXPIRED_PROOF_REASON, c::AWARDS_PATH],
        "logos": want["logos"],
    });
    assert_eq!(got, want);
    assert!(
        c::SCHOOL_KINDS
            .iter()
            .all(|k| c::is_school_kind(&json!(k.as_str())))
    );
    assert!(!c::is_school_kind(&json!("school")) && !c::is_hcmc_area(&json!(1)));
    assert!(c::is_good_tag(&json!("training")) && !c::is_bad_tag(&json!("training")));
}

#[test]
fn names_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("names-0", "names-1")) {
        let name = case[1].as_str();
        let normal = norm_employer(name);
        let got = json!([
            normal,
            is_generic_employer(&normal),
            name.map(is_generic_employer),
            name.map(slugify)
        ]);
        d.check(&case[1], &got, &case[2]);
    }
    d.done();
}

fn row(v: &Value) -> RankRow<'_> {
    RankRow {
        name: str_of(&v["name"]),
        up: int(&v["up"]),
        down: int(&v["down"]),
        reviews: int(&v["reviews"]),
        jobs: int(&v["jobs"]),
    }
}

#[test]
fn order_as_typescript() {
    assert!(LocaleOrder::new(Collation::Default).is_some());
    let mut d = Differences::default();
    for case in cases(&fixtures!("order")) {
        let input = case[1].as_array().unwrap();
        let sort = SchoolSort::parse(str_of(&input[0])).unwrap();
        let got = if case[0] == "cmp" {
            json!(compare_schools(sort, &row(&input[1]), &row(&input[2])) as i8)
        } else {
            let rows: Vec<RankRow<'_>> = input[1].as_array().unwrap().iter().map(row).collect();
            let mut order: Vec<usize> = (0..rows.len()).collect();
            order.sort_by(|&a, &b| compare_schools(sort, &rows[a], &rows[b]));
            if case[2][0].is_string() {
                json!(order.iter().map(|&i| rows[i].name).collect::<Vec<_>>())
            } else {
                // TypeScript names the first of equal rows (`indexOf` of the same object is its own place).
                json!(order)
            }
        };
        d.check(&case[1], &got, &case[2]);
    }
    assert_eq!(SchoolSort::parse("Top"), None);
    d.done();
}

fn period(v: &Value) -> PayPeriod {
    if v == "hour" {
        PayPeriod::Hour
    } else {
        PayPeriod::Month
    }
}

#[test]
fn numbers_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("numbers")) {
        let i = &case[1];
        let got = match str_of(&case[0]) {
            "votes" => {
                let (up, down) = (int(&i[0]), int(&i[1]));
                json!([wilson_lower(up, down), positive_pct(up, down)])
            }
            "vnd" => {
                let number = |v: &Value| str_of(v).parse::<f64>().unwrap();
                let rate = i[2].as_str().map(|_| number(&i[2]));
                json!(to_vnd(number(&i[0]), str_of(&i[1]), rate))
            }
            "band" => json!(pay_in_band(i[0].as_f64().unwrap(), period(&i[1]))),
            "stint" => json!(stint_parts(&Stint {
                current: i[0].as_bool().unwrap(),
                tenure: str_of(&i[1]),
                role: str_of(&i[2]),
                left_year: i[3].as_i64().map(|y| i32::try_from(y).unwrap()),
                show_left_year: i[4].as_bool().unwrap(),
            })),
            "redirect" => json!(schools_redirect_path(str_of(&i[0]), str_of(&i[1]))),
            other => panic!("{other}"),
        };
        d.check(&case, &got, &case[2]);
    }
    d.done();
}

#[test]
fn pay_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("pay")) {
        let now = str_of(&case[1][0]);
        let now = time::OffsetDateTime::parse(now, &time::format_description::well_known::Rfc3339);
        let reports: Vec<PayReport> = case[1][1]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| PayReport {
                pay_vnd: i32::try_from(int(&r[0])).unwrap(),
                pay_period: period(&r[1]),
                created_at: DbTime::from_millis(int(&r[2])).unwrap(),
                profile_id: str_of(&r[3]).to_owned(),
            })
            .collect();
        let got: Vec<Value> = summarise_pay(&reports, DbTime::from(now.unwrap()))
            .into_iter()
            .map(|s| match s {
                PaySummary::Hidden { period, n } => {
                    json!({ "period": period, "n": n, "shown": false })
                }
                PaySummary::Shown { period, lo, hi } => {
                    json!({ "period": period, "shown": true, "lo": lo, "hi": hi })
                }
            })
            .collect();
        d.check(&case[1], &json!(got), &case[2]);
    }
    d.done();
}

#[test]
fn screen_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("screen-0", "screen-1")) {
        let texts: Vec<Option<&str>> = case[1]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::as_str)
            .collect();
        let got = match screen_review_text(&texts) {
            Ok(flags) => json!({ "ok": true, "flags": flags }),
            Err(LinksNotAllowed) => json!({ "ok": false, "code": "links_not_allowed" }),
        };
        d.check(&case[1], &got, &case[2]);
    }
    d.done();
}

/// Every text of up to four parts, by the hash of TypeScript's answers.
#[test]
fn links_as_typescript() {
    let all = cases(&fixtures!("links"));
    let parts: Vec<&str> = all[0][1].as_array().unwrap().iter().map(str_of).collect();
    let mut d = Differences::default();
    for case in all.iter().filter(|case| case[0] == "every") {
        let first = usize::try_from(int(&case[1][0])).unwrap();
        let more = u32::try_from(int(&case[1][1])).unwrap() - 1;
        let texts = parts.len().pow(more);
        let mut bits = String::with_capacity(texts);
        for mut rest in 0..texts {
            let mut text = parts[first].to_owned();
            for _ in 0..more {
                text += parts[rest % parts.len()];
                rest /= parts.len();
            }
            bits.push(if screen_review_text(&[Some(&text)]).is_ok() {
                '0'
            } else {
                '1'
            });
        }
        let hash = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, bits.as_bytes());
        let hash: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let refused = bits.matches('1').count();
        d.check(&case[1], &json!([texts, refused, hash]), &case[2]);
    }
    d.done();
}

/// The largest review the route takes, made to be slow: any account may send it.
#[test]
fn hostile_text_is_screened_at_once() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("links")) {
        if case[0] != "long" {
            continue;
        }
        let (part, end) = (str_of(&case[1][0]), str_of(&case[1][1]));
        let mut texts = [2000, 2000, 1000 - end.len()]
            .map(|n| part.chars().cycle().take(n).collect::<String>());
        texts[2] += end;
        let texts = texts.each_ref().map(|text| Some(text.as_str()));
        let start = std::time::Instant::now();
        let got = screen_review_text(&texts).is_ok();
        let took = start.elapsed();
        assert!(took.as_millis() < 1000, "{} took {took:?}", case[1]);
        d.check(&case[1], &json!(got), &case[2]);
    }
    d.done();
}

#[test]
fn pages_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("pages-0", "pages-1")) {
        let i = &case[1];
        let got = match str_of(&case[0]) {
            "website" => json!(shown_website(i.as_str())),
            "page" => json!([
                school_page_indexable(&i[1]),
                school_page_jobs_only(&i[1]),
                school_page_title(str_of(&i[0]), &i[1], str_of(&i[2]))
            ]),
            "ld" => json!(
                school_org_ld(str_of(&i[0]), str_of(&i[1]), str_of(&i[2]), i[3].as_str())
                    .to_string()
            ),
            "logo" => json!(school_logo(str_of(i))),
            "area" => json!(c::area_label(str_of(&i[0]), str_of(&i[1]))),
            other => panic!("{other}"),
        };
        d.check(&case, &got, &case[2]);
    }
    d.done();
}

/// The function of the database that closes a late proof has the reason as text.
#[test]
fn a_late_proof_is_closed_with_the_same_words() {
    let file = include_str!("../../../../scripts/rust-login-timers.sql");
    let set = format!("\"rejectReason\" = '{}'", c::EXPIRED_PROOF_REASON);
    assert!(file.contains(&set));
}
