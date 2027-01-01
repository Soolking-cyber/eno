//! Copies recorded from TypeScript by `oracle/copy.ts`: the real route and everything it calls, on rows that name every column.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{collections::BTreeSet, sync::Mutex, time::Duration};

use axum::{
    body::Body,
    http::{HeaderMap, Method},
};
use eno_trust::compliance_declaration_text::declarations;
use sqlx::AssertSqlSafe;

use super::{
    super::{
        account::tests::{Bench, NOWHERE, ONE_AT_A_TIME, cx, recorded, send, server, signed_in},
        delete, profile_account_type,
    },
    *,
};

const P: &str = "00000000-0000-4000-8000-00000000abcd";
const SESSION: &str = "00000000-0000-4000-8000-0000000000aa";
/// Each begins with the same line: how the tables are made ready and emptied.
const KEPT: [&str; 2] = [
    include_str!("../../tests/fixtures/area-account-1-copy-1.jsonl"),
    include_str!("../../tests/fixtures/area-account-1-copy-2.jsonl"),
];

async fn ask(cx: &Cx, method: Method, way: Option<&str>) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some(way) = way {
        let (name, value) = signed_in(way, &json!({ "sub": P, "session_id": SESSION }));
        request = request.header(name, value);
    }
    let request = request.body(Body::empty()).unwrap();
    send(&routes().with_state(cx.clone()), request).await
}

fn quoted(table: &str) -> String {
    if table.starts_with("auth.") {
        return table.to_owned();
    }
    format!(r#""{table}""#)
}

async fn all(bench: &mut Bench, list: &Value) {
    for sql in list.as_array().unwrap() {
        bench.run(sql.as_str().unwrap()).await;
    }
}

/// The rows of a case, foreign keys left out.
async fn fill(bench: &mut Bench, head: &Value, case: &Value) {
    all(bench, &head["wipe"]).await;
    for part in case["rows"].as_array().unwrap() {
        let table = quoted(part[0].as_str().unwrap());
        for row in part[1].as_array().unwrap() {
            let names = row.as_object().unwrap().keys();
            let names: Vec<String> = names.map(|name| format!(r#""{name}""#)).collect();
            let (names, row) = (names.join(", "), row.to_string().replace('\'', "''"));
            bench
                .run(format!(
                    "INSERT INTO {table} ({names}) SELECT {names} FROM jsonb_populate_record(NULL::{table}, '{row}'::jsonb)"
                ))
                .await;
        }
    }
}

/// The time of the copy, and the long words of a declaration, stand in the recording as names.
fn named(text: &str) -> String {
    let mut text = text.to_owned();
    if let Some(at) = text.find(r#""exportedAt": ""#).map(|at| at + 15) {
        let time = &text[at..at + 24];
        assert!(time.ends_with('Z') && time.contains('T'), "{time}");
        text.replace_range(at..at + 24, "NOW");
    }
    for version in declarations() {
        for (words, name) in [(&version.vi, "vi"), (&version.en, "en")] {
            let words = js_json::stringify(words).unwrap();
            text = text.replace(&words, &format!(r#""{{{}.{name}}}""#, version.id));
        }
    }
    text
}

/// The lists that TypeScript asks for without an order: there the database gives what its plan happens to find first, here the id decides.
const NO_ORDER: [&str; 15] = [
    r#"  "handles": ["#,
    r#"  "listings": ["#,
    r#"  "savedSearches": ["#,
    r#"  "notifications": ["#,
    r#"  "reviewsWritten": ["#,
    r#"  "trustEvents": ["#,
    r#"    "asBuyer": ["#,
    r#"    "asSeller": ["#,
    r#"  "messagesSent": ["#,
    r#"    "votes": ["#,
    r#"    "reviews": ["#,
    r#"    "helpfulVotes": ["#,
    r#"    "proofsOfEmployment": ["#,
    r#"    "reportsFiled": ["#,
    r#"    "suggestions": ["#,
];

/// The lists that TypeScript orders by a time alone: two entries of one time, or of none, come as the plan finds them.
const BY_TIME: [(&str, &str); 2] = [
    (r#"  "savedListings": ["#, r#""createdAt": "#),
    (r#"  "signInMethods": ["#, r#""linkedAt": "#),
];

/// The text line by line, the entries of [`NO_ORDER`] sorted by what they say. Those of [`BY_TIME`] too, after a line with their times as
/// they came.
fn in_one_order(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        out.push(line.to_owned());
        let time = BY_TIME.iter().find(|(list, _)| *list == line);
        if time.is_none() && !NO_ORDER.contains(&line) {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let (end, last) = (" ".repeat(indent) + "]", " ".repeat(indent + 2) + "}");
        let (mut entries, mut entry) = (Vec::new(), Vec::new());
        for line in lines.by_ref() {
            if line.trim_end_matches(',') == end {
                if let Some((_, time)) = time {
                    let times = entries.iter().flatten();
                    let times = times.filter(|line: &&String| line.trim_start().starts_with(time));
                    out.push(times.map(|line| line.trim()).collect());
                }
                entries.sort();
                out.extend(entries.into_iter().flatten());
                out.push(line.to_owned());
                break;
            }
            if line.trim_end_matches(',') == last {
                entry.push(last.clone());
                entries.push(std::mem::take(&mut entry));
            } else {
                entry.push(line.to_owned());
            }
        }
    }
    out
}

const MINE: &str = include_str!("../../../../../scripts/rust-login-account.sql");
const RIGHTS: &str = include_str!("../../../../../scripts/db-gate/account-export.toml");
const LOGIN: &str = "eno_account_export";

async fn ready() -> (Bench, String, Value, Vec<Value>) {
    let (mut bench, url) = Bench::open().await;
    let more = KEPT[1].split_once('\n').unwrap().1;
    let mut cases = recorded("copy", &format!("{}{more}", KEPT[0]));
    let head = cases.remove(0);
    all(&mut bench, &head["setup"]).await;
    bench.run(MINE).await;
    bench.run("SET session_replication_role = replica").await;
    bench
        .run(format!(
            "DELETE FROM auth.sessions; INSERT INTO auth.sessions (id, user_id) VALUES ('{SESSION}', '{P}')"
        ))
        .await;
    (bench, url, head, cases)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_copies_of_the_typescript() {
    copies(false).await;
}

/// The login of the service with the rights that are asked for, and no others.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_copies_with_the_listed_rights() {
    copies(true).await;
}

async fn copies(narrow: bool) {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, mut url, head, cases) = ready().await;
    if narrow {
        url = bench.login(&url, LOGIN, RIGHTS).await;
    }
    assert!(cases.len() >= 5);
    let says = Arc::new(Mutex::new(0));
    let heard = Arc::clone(&says);
    let auth = server(move |_| (*heard.lock().unwrap(), json!({ "id": P })));
    let mut wrong = Vec::new();
    for case in &cases {
        let name = &case["name"];
        fill(&mut bench, &head, case).await;
        all(&mut bench, &case["before"]).await;
        *says.lock().unwrap() = case["auth"].as_u64().unwrap();
        let cx = cx(&url, Some(&auth));
        let (status, headers, body) = ask(&cx, Method::GET, case["way"].as_str()).await;
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        all(&mut bench, &case["after"]).await;
        let (body, wanted) = (named(&body), case["text"].as_str().unwrap());
        let (ours, theirs) = (in_one_order(&body), in_one_order(wanted));
        let mut pairs = ours.iter().zip(&theirs).enumerate();
        if let Some((at, (ours, theirs))) = pairs.find(|(_, (ours, theirs))| ours != theirs) {
            wrong.push(format!("{name}, line {at}: {ours} instead of {theirs}"));
        }
        if json!([status, body.len()]) != json!([case["status"], wanted.len()]) {
            wrong.push(format!("{name}: {status}, {} bytes", body.len()));
        }
        for pair in case["head"].as_array().unwrap() {
            let head = pair[0].as_str().unwrap();
            let ours = headers.get(head).map(|value| value.to_str().unwrap());
            if ours != pair[1].as_str() {
                wrong.push(format!("{name}, {head}: {ours:?}"));
            }
        }
    }
    bench.forget(LOGIN).await;
    assert!(wrong.is_empty(), "{wrong:#?}");
    println!("{} copies", cases.len());
}

/// A column that somebody adds to one of these tables is in the copy, or it is named here with the reason.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_column_is_given() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, url, head, cases) = ready().await;
    fill(&mut bench, &head, &cases[0]).await;
    let auth = server(|_| (200, json!({ "id": P })));
    let cx = cx(&url, Some(&auth));
    let (status, _, body) = ask(&cx, Method::GET, Some("bearer")).await;
    assert_eq!(status, 200);
    let copy: Value = serde_json::from_str(&body).unwrap();
    for (table, part, left_out) in [
        (
            "Profile",
            &copy["account"],
            // The key to the mail settings; what `trustSummary` sums up.
            &[
                "enforcementState",
                "falseReportStrikes",
                "positiveInteractions",
                "trustScore",
                "trustTier",
                "unsubscribeToken",
            ][..],
        ),
        ("Seller", &copy["storefront"], &[]),
        // Who bought.
        ("Listing", &copy["listings"][0], &["soldToProfileId"]),
        ("SavedSearch", &copy["savedSearches"][0], &[]),
        ("Notification", &copy["notifications"][0], &[]),
        ("Review", &copy["reviewsWritten"][0], &[]),
    ] {
        let columns = format!(
            "SELECT jsonb_agg(column_name) FROM information_schema.columns WHERE table_schema = 'public' AND table_name = '{table}'"
        );
        let columns = bench.value(AssertSqlSafe(columns)).await;
        let columns = columns.as_array().unwrap().iter();
        let columns: BTreeSet<&str> = columns.map(|name| name.as_str().unwrap()).collect();
        let given = part.as_object().unwrap().keys().map(String::as_str);
        let named: BTreeSet<&str> = given.chain(left_out.iter().copied()).collect();
        assert_eq!(columns, named, "{table}");
        for name in left_out {
            assert!(part.get(name).is_none(), "{table}.{name}");
        }
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// A table that is missing is `null` in the copy. One that only this login may not read fails the copy, and so does a function that nobody made.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_right_that_is_missing_fails_the_copy() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, url, head, cases) = ready().await;
    fill(&mut bench, &head, &cases[0]).await;
    let theirs = bench.login(&url, LOGIN, RIGHTS).await;
    let auth = server(|_| (200, json!({ "id": P })));
    // Every table and every function that is asked for, the copy of a teacher needs.
    let mut without: Vec<(String, String)> = Vec::new();
    for line in RIGHTS.lines() {
        if let Some(table) = line.strip_prefix("[tables.") {
            let table = table.trim_end_matches(']');
            without.push((
                format!(r#"REVOKE SELECT ON public."{table}" FROM {LOGIN}"#),
                // The rights on its columns go with it: the login is made anew.
                String::new(),
            ));
        } else if let Some(function) = line.strip_prefix("  \"") {
            let function = function.trim_end_matches("\",");
            without.push((
                format!("REVOKE EXECUTE ON FUNCTION public.{function} FROM {LOGIN}"),
                format!("GRANT EXECUTE ON FUNCTION public.{function} TO {LOGIN}"),
            ));
            let name = function.split('(').next().unwrap();
            let args = &function[name.len()..];
            without.push((
                format!("ALTER FUNCTION public.{function} RENAME TO x_gone"),
                format!("ALTER FUNCTION public.x_gone{args} RENAME TO {name}"),
            ));
        }
    }
    assert!(without.len() > 30, "{}", without.len());
    // First with every right.
    without.insert(0, (String::new(), String::new()));
    let mut wrong = Vec::new();
    for (gone, back) in &without {
        bench.run(format!("DELETE FROM rl_window; {gone}")).await;
        // A connection of a login that was made anew is no longer its own.
        let own = cx(&theirs, Some(&auth));
        let (status, _, body) = ask(&own, Method::GET, Some("bearer")).await;
        assert!(own.db.shutdown(Duration::from_secs(10)).await);
        let expected = if gone.is_empty() {
            (200, false)
        } else {
            (500, true)
        };
        if (status, body.is_empty()) != expected {
            wrong.push(format!("{gone}: {status}"));
        }
        if back.is_empty() {
            bench.login(&url, LOGIN, RIGHTS).await;
        } else {
            bench.run(back.clone()).await;
        }
    }
    bench.forget(LOGIN).await;
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// That the person was here, and what a phone confirmed later is worth: as in TypeScript, also with the rights that each of the three asks for. The
/// empty body changes nothing else; who it is has been looked up by then.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_visit_and_the_confirmed_phone_are_noted() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, url, head, _) = ready().await;
    bench.run(delete::tests::RECORD).await;
    bench.run(delete::tests::APPLE).await;
    let person = json!({
        "id": P, "unsubscribeToken": "t1", "updatedAt": "2020-01-01", "lastSeenAt": "2020-01-01", "trustScore": 50, "phone": "+84900000001"
    });
    let auth = server(|_| {
        let user = json!({ "id": P, "phone": "84900000001", "phone_confirmed_at": "2026-08-01T00:00:00Z" });
        (200, user)
    });
    let account_type = include_str!("../../../../../scripts/db-gate/account-type.toml");
    for (path, routes, rights, expected) in [
        (PATH, routes(), RIGHTS, 200),
        (
            "/api/account/delete",
            delete::routes(),
            delete::tests::RIGHTS,
            400,
        ),
        (
            "/api/profile/account-type",
            profile_account_type::routes(),
            account_type,
            400,
        ),
    ] {
        all(&mut bench, &head["wipe"]).await;
        bench.run("DELETE FROM rl_window").await;
        bench.put("Profile", &person).await;
        let theirs = bench.login(&url, LOGIN, rights).await;
        let cx = cx(&theirs, Some(&auth));
        let method = if path == PATH {
            Method::GET
        } else {
            Method::POST
        };
        let (name, value) = signed_in("bearer", &json!({ "sub": P, "session_id": SESSION }));
        let request = Request::builder().method(method).uri(path);
        let request = request.header(name, value).body(Body::from("{}")).unwrap();
        let (status, _, body) = send(&routes.with_state(cx.clone()), request).await;
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        let noted = bench
            .value(
                r#"SELECT jsonb_build_array((SELECT "lastSeenAt" > '2026-01-01' AND "trustScore" > 50 FROM "Profile"),
                     (SELECT count(*) FROM "TrustEvent" WHERE reason = 'phone_verified'))"#,
            )
            .await;
        bench.forget(LOGIN).await;
        assert_eq!(
            (status, noted),
            (expected, json!([true, 1])),
            "{path}: {body}"
        );
    }
}

#[tokio::test]
async fn a_guest_is_refused_and_a_broken_service_is_a_bare_500() {
    let no = server(|_| (403, json!({ "error_code": "bad_jwt" })));
    let yes = server(|_| (200, json!({ "id": P })));
    for (auth, way, expected) in [
        (Some(&*no), None, (401, r#"{"error":"Unauthorized"}"#)),
        (
            Some(&*no),
            Some("bearer"),
            (401, r#"{"error":"Unauthorized"}"#),
        ),
        (Some(&*yes), Some("cookie"), (500, "")),
        (None, Some("bearer"), (500, "")),
    ] {
        let (status, _, body) = ask(&cx(NOWHERE, auth), Method::GET, way).await;
        assert_eq!((status, &*body), expected, "{way:?}");
    }
}

#[tokio::test]
async fn only_get_is_exported() {
    let cx = cx(NOWHERE, Some("http://127.0.0.1:1"));
    for (method, expected) in [
        (Method::HEAD, 401),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::DELETE, 405),
    ] {
        let (status, head, body) = ask(&cx, method.clone(), None).await;
        assert_eq!((status, &*body), (expected, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(head[header::ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}

#[test]
fn who_was_asked_about_a_sale_is_left_out() {
    for (history, expected) in [
        (json!(null), Value::Null),
        (json!(""), Value::Null),
        (json!("{"), Value::Null),
        (json!("{}"), Value::Null),
        (json!("[]"), json!("[]")),
        (
            json!(r#"[{"i":"u","o":1},null,5,["x"]]"#),
            json!(r#"[{"o":1},null,null,{"0":"x"}]"#),
        ),
    ] {
        assert_eq!(without_buyer_ids(&history), expected, "{history}");
    }
}
