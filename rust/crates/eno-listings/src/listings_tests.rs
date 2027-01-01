//! Expected values from `oracle/run.ts`: the TypeScript on a throwaway database, one call a line with the rows it changed and
//! the pages it refreshed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck, sqlx};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::categories::tests::as_login;

const PURE: &str = include_str!("../tests/fixtures/shared-lib_core-4-pure.jsonl");
const CASES: [&str; 6] = [
    include_str!("../tests/fixtures/shared-lib_core-4-0.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-4-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-4-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-4-3.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-4-4.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-4-5.jsonl"),
];
const STORAGE: &str = "http://127.0.0.1:9";
/// The one function of `scripts/rust-login-reads.sql` that these calls reach.
const DESK_READ: &str = r#"CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id
$$"#;

fn line(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn pure_helpers_as_the_typescript() {
    let config = Config::new([("NEXT_PUBLIC_SUPABASE_URL".to_owned(), STORAGE.to_owned())]);
    let coming = f64::from(time::OffsetDateTime::now_utc().year() + 1);
    let mut seen = 0;
    for case in PURE.lines().map(line) {
        let out = &case["out"];
        // `in` is a list of one, or null for `undefined`.
        let given = case["in"].as_array().and_then(|list| list.first());
        match case["fn"].as_str().unwrap() {
            "sanitize" => {
                let got = sanitize_attributes(Some(&case["in"]));
                assert_eq!(got.as_deref(), out.as_str(), "{case}");
            }
            "geo" => {
                let limit = case["limit"].as_f64().unwrap();
                assert_eq!(parse_geo_coord(given, limit), out.as_f64(), "{case}");
            }
            "clamp" => {
                let got = clamp_range_facets(
                    case["cat"].as_str().unwrap(),
                    case["sub"].as_str(),
                    case["body"].as_object().unwrap(),
                    case["sparse"].as_bool().unwrap(),
                );
                let want: Vec<(&str, Option<f64>)> = out
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|pair| (pair[0].as_str().unwrap(), pair[1].as_f64()))
                    // Recorded in 2026: the last year is always the coming one.
                    .map(|pair| match pair {
                        ("year", Some(2027.0)) => ("year", Some(coming)),
                        other => other,
                    })
                    .collect();
                assert_eq!(got.into_iter().collect::<Vec<_>>(), want, "{case}");
            }
            "video" => {
                let want = match out["action"].as_str().unwrap() {
                    "set" => VideoField::Set(out["url"].as_str().unwrap().to_owned()),
                    "clear" => VideoField::Clear,
                    _ => VideoField::Ignore,
                };
                assert_eq!(parse_video_field(given, &config), want, "{case}");
            }
            "message" => {
                let reason: DeleteHoldReason = serde_json::from_value(case["in"].clone()).unwrap();
                assert_eq!(delete_hold_message(reason), out.as_str().unwrap());
            }
            other => panic!("{other}"),
        }
        seen += 1;
    }
    assert!(seen > 400);
}

/// Answers 200 to every purge and keeps the paths.
async fn next() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let paths: Arc<Mutex<Vec<String>>> = Arc::default();
    let kept = paths.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let kept = kept.clone();
            tokio::spawn(async move {
                let mut got = String::new();
                while !got.ends_with('}') {
                    let mut piece = [0; 65536];
                    let Ok(size @ 1..) = stream.read(&mut piece).await else {
                        return;
                    };
                    got.push_str(&String::from_utf8_lossy(&piece[..size]));
                }
                let body = got.split("\r\n\r\n").nth(1).unwrap_or_default();
                if let Some(sent) = line(body)["paths"].as_array() {
                    let sent = sent.iter().filter_map(Value::as_str).map(str::to_owned);
                    kept.lock().unwrap().extend(sent);
                }
                let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                let _ = stream.write_all(ok).await;
            });
        }
    });
    (base, paths)
}

async fn run(admin: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap_or_else(|e| panic!("{e}: {sql}"));
}

fn cx(url: &str, next: &str, env: &Value) -> Cx {
    let mut config = vec![
        (
            "NEXT_PUBLIC_ENO_EDITION".to_owned(),
            "marketplace".to_owned(),
        ),
        (
            "HIDDEN_DESK_OWNER_EMAILS".to_owned(),
            "desk@example.test".to_owned(),
        ),
        ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), STORAGE.to_owned()),
    ];
    if let Some(env) = env.as_object() {
        config.extend(
            env.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned())),
        );
    }
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn time(v: &Value) -> Option<DbTime> {
    let t =
        time::OffsetDateTime::parse(v.as_str()?, &time::format_description::well_known::Rfc3339);
    Some(DbTime::from(t.unwrap()))
}

fn sold_meta(v: &Value) -> Option<SoldMeta> {
    v.as_object()?;
    let sale = v["sale"].as_object().map(|_| SalePatch {
        sale_price: v["sale"]["salePrice"].as_f64(),
        sale_confirmed_at: time(&v["sale"]["saleConfirmedAt"]),
        sale_declined_at: time(&v["sale"]["saleDeclinedAt"]),
        sale_buyer_history: text(&v["sale"]["saleBuyerHistory"]),
        sale_confirm_prompted_at: time(&v["sale"]["saleConfirmPromptedAt"]),
    });
    let expect = v["expect"].as_object().map(|_| {
        let f = &v["expect"];
        SaleFacts {
            status: text(&f["status"]).unwrap(),
            compliance_status: text(&f["complianceStatus"]),
            sold_channel: text(&f["soldChannel"]),
            sold_to_profile_id: text(&f["soldToProfileId"]),
            sold_at: time(&f["soldAt"]),
            sale_price: f["salePrice"].as_f64(),
            sale_confirmed_at: time(&f["saleConfirmedAt"]),
            sale_declined_at: time(&f["saleDeclinedAt"]),
            sale_buyer_history: text(&f["saleBuyerHistory"]),
            sale_confirm_prompted_at: time(&f["saleConfirmPromptedAt"]),
        }
    });
    Some(SoldMeta {
        channel: text(&v["channel"]),
        buyer_profile_id: text(&v["buyerProfileId"]),
        platform: text(&v["platform"]),
        sale,
        expect,
    })
}

async fn create_input(admin: &mut PgConnection, a: &Value) -> CreateInput {
    let seller = a["sellerId"].as_str().unwrap();
    let owner: Option<Uuid> = sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#)
        .bind(seller)
        .fetch_one(admin)
        .await
        .unwrap();
    let cat = a["cat"].as_str().unwrap();
    let name = format!("{}{}", cat[..1].to_uppercase(), &cat[1..]);
    CreateInput {
        seller: CreateSeller {
            id: seller.to_owned(),
            trust_tier: a["trustTier"].as_str().unwrap_or("standard").to_owned(),
            trust_score: 100,
            phone: None,
            owner_id: owner,
        },
        guest_create: a["guest"].as_bool().unwrap_or(false),
        category: CreateCategory {
            id: cat.to_owned(),
            slug: cat.to_owned(),
            name,
            name_vi: format!("vi {cat}"),
        },
        title: a["title"].as_str().unwrap().to_owned(),
        price: a["price"].as_f64().unwrap(),
        body: a["body"].as_object().unwrap().clone(),
        headers: HeaderMap::new(),
        client_ip: "127.0.0.1".to_owned(),
        imported: a["imported"].as_object().map(|_| Imported {
            title_vi: text(&a["imported"]["titleVi"]),
            description_vi: text(&a["imported"]["descriptionVi"]),
            external_id: None,
        }),
        require_apply_by: a["requireApplyBy"].as_bool().unwrap_or(false),
    }
}

/// The dates of an answer move with the day.
fn windowed(mut answer: Value) -> Value {
    if answer["detail"]
        .as_str()
        .is_some_and(|d| d.len() == 22 && &d[10..12] == "..")
    {
        answer["detail"] = Value::from("WINDOW");
    }
    answer
}

async fn call(cx: &Cx, admin: &mut PgConnection, kind: &str, a: &Value) -> Value {
    let id = a["id"].as_str().unwrap_or_default();
    match kind {
        "status" => {
            let meta = sold_meta(&a["meta"]);
            match set_status(cx, id, a["status"].as_str().unwrap(), meta, None)
                .await
                .unwrap()
            {
                Ok(status) => json!({ "ok": true, "status": status }),
                Err(r) => refusal_json(&r),
            }
        }
        "confirm" => {
            let profile = Uuid::parse_str(a["profile"].as_str().unwrap()).unwrap();
            match confirm(cx, id, profile).await.unwrap() {
                Ok(bumped) => json!({ "ok": true, "bumped": bumped }),
                Err(r) => refusal_json(&r),
            }
        }
        "update" => {
            let opts = UpdateOpts {
                photo_refusal: a["opts"]["photoRefusal"].as_bool().unwrap_or(true),
                require_apply_by: a["opts"]["requireApplyBy"].as_bool().unwrap_or(false),
            };
            match update(cx, id, a["body"].as_object().unwrap(), opts)
                .await
                .unwrap()
            {
                Ok(saved) => saved_json(saved),
                Err(r) => refusal_json(&r),
            }
        }
        "delete" => delete_listing_core(cx, id).await.unwrap(),
        _ => match create(cx, create_input(admin, a).await).await {
            Ok(made) => {
                let mut answer = json!({ "id": "NEW", "verified": made.verified });
                if made.held {
                    answer["held"] = Value::Bool(true);
                }
                answer
            }
            Err(CreateError::Blocked(error)) => {
                let mut answer = json!({ "throw": error.code.as_str() });
                if let Some(detail) = error.detail {
                    let other = error.code == PublishBlockCode::DuplicateListing && detail != "L1";
                    answer["detail"] = Value::from(if other { "other".to_owned() } else { detail });
                }
                answer
            }
            Err(CreateError::Failed(error)) => json!({ "failed": error.to_string() }),
        },
    }
}

/// `SHARED_LIB_CORE_4_DB="$(fleetdb shared-lib_core-4)"`: a throwaway database with the site's tables. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_call_as_the_typescript() {
    let url = std::env::var("SHARED_LIB_CORE_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, DESK_READ).await;
    let common = line(CASES[0].lines().next().unwrap());
    for sql in common["base"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
    let d30: String = sqlx::query_scalar(
        "select to_char((now() at time zone 'utc') + interval '7 hours' + interval '30 days', 'YYYY-MM-DD')",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    let ago = |hours: i64| {
        let then = time::OffsetDateTime::now_utc() - time::Duration::hours(hours);
        then.format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    };
    let (hour_ago, day_ago) = (ago(1), ago(24));
    let only = std::env::var("ONLY").unwrap_or_default();
    let (mut ran, mut wrong) = (0, Vec::new());
    for case in CASES.iter().flat_map(|file| file.lines().skip(1)).map(line) {
        let name = case["name"].as_str().unwrap();
        if !name.starts_with(&only) {
            continue;
        }
        for sql in common["prep"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
        for sql in case["seed"].as_array().unwrap() {
            // Posted an hour before the recording, urgent until a day before it: the same distance from today.
            let sql = sql.as_str().unwrap();
            let sql = sql.replace("2026-12-28T16:12:38", &hour_ago);
            run(&mut admin, &sql.replace("2026-12-27T17:12:38", &day_ago)).await;
        }
        run(&mut admin, "drop table if exists _b").await;
        run(&mut admin, r#"create table _b as select * from "Listing""#).await;
        let (base, paths) = next().await;
        let args = line(&case["args"].to_string().replace("@D+30", &d30));
        let kind = case["fn"].as_str().unwrap();
        // The other two are no group of their own.
        let login = match kind {
            "confirm" => as_login(&url, "confirm"),
            "update" => as_login(&url, "edit"),
            "create" => as_login(&url, "create"),
            _ => url.clone(),
        };
        let cx = cx(&login, &base, &case["env"]);
        let answer = windowed(call(&cx, &mut admin, kind, &args).await);
        assert!(cx.db.shutdown(Duration::from_secs(60)).await, "{name}");
        let rows: String =
            sqlx::query_scalar(AssertSqlSafe(common["dump"].as_str().unwrap().to_owned()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
        let mut paths = paths.lock().unwrap().clone();
        paths.sort();
        paths.dedup();
        let got = json!({ "answer": answer, "rows": line(&rows), "paths": paths });
        let want =
            json!({ "answer": case["answer"], "rows": case["rows"], "paths": case["paths"] });
        if got != want {
            wrong.push(format!("{name}\n  want {want}\n  got  {got}"));
        }
        ran += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {ran} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(!only.is_empty() || ran > 175, "{ran}");
}
