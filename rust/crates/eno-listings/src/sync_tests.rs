//! `oracle/sync.ts` recorded the TypeScript on the same rows, with the same stand-ins for the importer, the edit and the status: `[seller,
//! owner, rows, mode, identity gate on, answer, calls, ids taken out of the index, listings whose status changed or that are new]`.

use std::sync::{Mutex, PoisonError};

use eno_db::sqlx::query;
use uuid::Uuid;

use super::*;
use crate::seller::tests::{Run, lines};

/// Notes what it is asked, and puts a row in the table where the count matters.
struct Noted<'c> {
    cx: &'c Cx,
    calls: Mutex<Vec<Value>>,
    unindexed: Mutex<Vec<String>>,
}

fn code(decision: Decision) -> Value {
    match decision {
        Decision::Allowed => Value::Null,
        Decision::Refused(code) => code.as_str().into(),
    }
}

fn refusal(error: &'static str, detail: Option<&str>) -> Result<Result<(), Refusal>, Error> {
    Ok(Err(Refusal {
        code: 400,
        error,
        detail: detail.map(str::to_owned),
    }))
}

const HOST: &str = "https://files.example/";

impl Noted<'_> {
    fn say(&self, call: Value) {
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.push(call);
    }
}

impl Work for Noted<'_> {
    fn import<'a>(
        &'a self,
        seller: &'a BulkSeller,
        rows: &'a [BulkRow],
        decision: Decision,
    ) -> BoxFuture<'a, Result<BulkOutcome, Error>> {
        Box::pin(async move {
            let sent: Vec<&Value> = rows.iter().map(|row| &row.0).collect();
            self.say(json!(["import", seller.id, sent, code(decision)]));
            let mut results = Vec::new();
            for (at, row) in rows.iter().enumerate() {
                let mut result = crate::bulk::BulkRowResult {
                    row: at,
                    id: None,
                    external_id: None,
                    error: None,
                };
                match row.0["title"].as_str() {
                    Some("bad") => result.error = Some("title is too short".to_owned()),
                    Some("mute") => {}
                    _ => {
                        let ext = row.0["external_id"].as_str().unwrap();
                        let id = format!("new-{ext}");
                        query(
                            r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId",
                                                      "updatedAt", status, "externalId", verified)
                               VALUES ($1, 't', 'd', 1, 'x', 'x', '[]', 'c', $2, '2026-01-01', 'active', $3, true)"#,
                        )
                        .bind(&id)
                        .bind(&seller.id)
                        .bind(ext)
                        .execute(self.cx.db.one_write())
                        .await
                        .unwrap();
                        result.id = Some(id);
                    }
                }
                results.push(result);
            }
            Ok(BulkOutcome {
                created: 0,
                failed: 0,
                results,
                image_budget_reached: false,
                blocked: None,
            })
        })
    }

    fn rehost<'a>(&'a self, url: &'a str, seller: &'a str) -> BoxFuture<'a, Option<String>> {
        self.say(json!(["rehost", url, seller]));
        let stored = if url.starts_with(HOST) {
            Some(url.to_owned())
        } else {
            (!url.contains("dead")).then(|| format!("{HOST}bulk/{}", url.len()))
        };
        Box::pin(async move { stored })
    }

    fn claim<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()> {
        self.say(json!(["claim", fresh]));
        Box::pin(async {})
    }

    fn discard<'a>(&'a self, fresh: &'a [String]) -> BoxFuture<'a, ()> {
        self.say(json!(["discard", fresh]));
        Box::pin(async {})
    }

    fn update<'a>(
        &'a self,
        id: &'a str,
        body: &'a Map<String, Value>,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>> {
        self.say(json!(["update", id, body]));
        let word = |key: &str| body.get(key).and_then(Value::as_str);
        let answer = match (word("title"), word("description")) {
            (Some("boom"), _) => Err(Error::Other("boom".to_owned())),
            (Some("refuse"), _) => refusal("title_too_short", None),
            (_, Some("visa")) => refusal("job_residence_wording", Some("description:Visa")),
            (_, Some("mute")) => refusal("job_candidate_fee", Some("")),
            _ => Ok(Ok(())),
        };
        Box::pin(async move { answer })
    }

    fn set_status<'a>(
        &'a self,
        id: &'a str,
        status: &'a str,
        decision: Decision,
    ) -> BoxFuture<'a, Result<Result<(), Refusal>, Error>> {
        self.say(json!(["status", id, status, code(decision)]));
        Box::pin(async move {
            if id.contains("race") {
                return refusal("review_seat_listing", None);
            }
            if id.contains("fee") {
                return refusal("job_candidate_fee", Some("title:phí"));
            }
            query(r#"UPDATE "Listing" SET status = $2 WHERE id = $1"#)
                .bind(id)
                .bind(status)
                .execute(self.cx.db.one_write())
                .await
                .unwrap();
            Ok(Ok(()))
        })
    }

    fn created(&self, ids: Vec<String>, seller: &str) {
        self.say(json!(["event", "listing.created", ids, seller]));
    }

    fn retired(&self, mut ids: Vec<String>) {
        ids.sort();
        *self.unindexed.lock().unwrap() = ids;
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_syncs_as_in_typescript() {
    let mut run = Run::start().await;
    let mut cases = lines(include_str!(
        "../tests/fixtures/shared-lib_core-6-sync.jsonl"
    ));
    let setup = cases.next().unwrap();
    run.all(&setup[1]).await;
    let mut count = 0;
    for case in cases {
        run.sql(r#"DELETE FROM "Listing""#).await;
        run.sql(setup[2].as_str().unwrap()).await;
        let was: Vec<(String, String)> = sqlx::query_as(r#"SELECT id, status FROM "Listing""#)
            .fetch_all(&mut run.admin)
            .await
            .unwrap();
        let gate: &[_] = if case[4] == true {
            &[("IDENTITY_GATE_ENFORCED", "1")]
        } else {
            &[]
        };
        let cx = run.cx(gate);
        let work = Noted {
            cx: &cx,
            calls: Mutex::default(),
            unindexed: Mutex::default(),
        };
        let seller = BulkSeller {
            id: case[0].as_str().unwrap().to_owned(),
            owner_id: case[1].as_str().map(|id| Uuid::parse_str(id).unwrap()),
            trust_tier: "standard".to_owned(),
            trust_score: 100,
        };
        let rows: Vec<SyncRow> = case[2]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .map(SyncRow)
            .collect();
        let mode = if case[3] == "full" {
            SyncMode::Full
        } else {
            SyncMode::Partial
        };
        let got = sync_with(&cx, &work, &seller, &rows, mode).await.unwrap();
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            case[5].to_string(),
            "{case}"
        );
        assert_eq!(json!(work.calls.into_inner().unwrap()), case[6], "{case}");
        assert_eq!(
            json!(work.unindexed.into_inner().unwrap()),
            case[7],
            "{case}"
        );
        let left: Vec<(String, String, bool)> = sqlx::query_as(
            r#"SELECT id, status, "updatedAt" > (now() AT TIME ZONE 'utc') - interval '1 minute' FROM "Listing""#,
        )
        .fetch_all(&mut run.admin)
        .await
        .unwrap();
        let mut left: Vec<Value> = left
            .into_iter()
            .filter(|(id, status, fresh)| *fresh || !was.contains(&(id.clone(), status.clone())))
            .map(|row| json!(row))
            .collect();
        let mut want = case[8].as_array().unwrap().clone();
        for rows in [&mut left, &mut want] {
            rows.sort_by_key(Value::to_string);
        }
        assert_eq!(left, want, "{case}");
        count += 1;
    }
    assert!(count > 50);
}

#[test]
fn a_row_is_read_as_javascript_reads_it() {
    let ext = |row: Value| SyncRow(row).external_id();
    assert_eq!(ext(json!({ "externalId": "", "external_id": "b" })), "");
    assert_eq!(ext(json!({ "externalId": null, "external_id": 7.0 })), "7");
    // On purpose (DECISIONS-2 27).
    assert_eq!(ext(Value::Null), "");
    assert_eq!(ext(json!({ "externalId": "a\0b" })), "");
    let bulk = SyncRow(json!({ "title": null, "images": [" a ", null, ""] })).to_bulk("x");
    assert_eq!(
        bulk.0.to_string(),
        r#"{"title":null,"image_urls":"a|null","external_id":"x"}"#
    );
}
