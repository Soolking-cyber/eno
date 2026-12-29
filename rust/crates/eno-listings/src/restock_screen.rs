//! `src/lib/restock-screen.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! The nightly stock jobs put sold rows back on. That advertises them again, so each is screened first, exactly as an importer screens a
//! row that exists: a banned one is hidden instead, a doubtful one goes back on and is reported.
//!
//! The pages of these rows are refreshed by the jobs, through `eno_bridge::Purge`; `revalidatePublicPath` has no function here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_db::{Db, DbError, DbTime};
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::import_screen::{ScreenOutcome, ScreenRow, SkipReason, screen_import_row};

/// The texts of a listing that the screen reads.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct RestockRow {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: Option<String>,
    pub description_vi: Option<String>,
    pub subcategory_slug: Option<String>,
    /// `category.slug`
    pub category_slug: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RestockFlag {
    pub id: String,
    #[serde(serialize_with = "reason")]
    pub reason: SkipReason,
    pub rule: String,
    pub matched: String,
}

// The signature serde asks for.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn reason<S: Serializer>(reason: &SkipReason, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(match reason {
        SkipReason::BannedWord => "banned_word",
        SkipReason::AdBanned => "ad_banned",
        SkipReason::AdReview => "ad_review",
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestockDecision {
    /// May go from sold to active, the doubtful ones among them. That write is the caller's, and it also asks the licence rule
    /// (`licenceClearedWhere`), as every write back to `active` does: nothing here has.
    pub restock: Vec<String>,
    /// Refused, and hidden.
    pub hide: Vec<RestockFlag>,
    /// Put back on, and listed for a person.
    pub review: Vec<RestockFlag>,
}

/// The decision for each id, in their order. An id without a row, gone or no longer sold, is in none of the lists.
#[must_use]
pub fn partition_restock(
    ids: &[String],
    rows: &[RestockRow],
    merchant: Option<&str>,
) -> RestockDecision {
    partition(ids, rows, merchant, screen_import_row)
}

fn partition(
    ids: &[String],
    rows: &[RestockRow],
    merchant: Option<&str>,
    screen: impl Fn(&ScreenRow<'_>) -> ScreenOutcome,
) -> RestockDecision {
    let by_id: HashMap<&str, &RestockRow> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut out = RestockDecision::default();
    for id in ids {
        let Some(row) = by_id.get(id.as_str()) else {
            continue;
        };
        let outcome = screen(&ScreenRow {
            title: Some(&row.title),
            title_vi: row.title_vi.as_deref(),
            description: row.description.as_deref(),
            description_vi: row.description_vi.as_deref(),
            category: row.category_slug.as_deref(),
            subcategory: row.subcategory_slug.as_deref(),
            merchant,
            extra_texts: &[],
        });
        let ScreenOutcome::Skip {
            reason,
            rule,
            matched,
        } = outcome
        else {
            out.restock.push(id.clone());
            continue;
        };
        let flag = RestockFlag {
            id: id.clone(),
            reason,
            rule,
            matched,
        };
        if reason == SkipReason::AdReview {
            out.review.push(flag);
            out.restock.push(id.clone());
        } else {
            out.hide.push(flag);
        }
    }
    out
}

/// Rows of one statement.
const CHUNK: usize = 1000;

/// The decision alone, about those of the rows that are still sold. Nothing is written: a night whose login may not hide a listing itself does
/// that through a function of the database.
pub async fn decide_restock(
    db: &Db,
    ids: &[String],
    merchant: Option<&str>,
) -> Result<RestockDecision, DbError> {
    decide_with(db, ids, merchant, screen_import_row).await
}

/// Reads the texts of those rows that are still sold, screens them, and hides the refused ones that are sold even then: a removed row, or
/// one a person moved, is never touched. The number is of the rows the hide changed.
///
/// No transaction: after an error some rows may already be hidden, and the caller puts nothing back on. A job started by a request runs this
/// inside [`Db::run_to_end`], with the rest of its work.
pub async fn screen_restock(
    db: &Db,
    ids: &[String],
    merchant: Option<&str>,
) -> Result<(RestockDecision, u64), DbError> {
    screen_with(db, ids, merchant, screen_import_row).await
}

async fn screen_with(
    db: &Db,
    ids: &[String],
    merchant: Option<&str>,
    screen: impl Fn(&ScreenRow<'_>) -> ScreenOutcome + Send + 'static,
) -> Result<(RestockDecision, u64), DbError> {
    let decision = decide_with(db, ids, merchant, screen).await?;
    let mut hidden = 0;
    let hide: Vec<&str> = decision.hide.iter().map(|flag| flag.id.as_str()).collect();
    for ids in hide.chunks(CHUNK) {
        let done = sqlx::query(
            r#"UPDATE "Listing" SET status = 'hidden', "updatedAt" = $2 WHERE id = ANY($1) AND status = 'sold'"#,
        )
        .bind(ids)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        hidden += done.rows_affected();
    }
    Ok((decision, hidden))
}

async fn decide_with(
    db: &Db,
    ids: &[String],
    merchant: Option<&str>,
    screen: impl Fn(&ScreenRow<'_>) -> ScreenOutcome + Send + 'static,
) -> Result<RestockDecision, DbError> {
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids.iter().filter(|id| seen.insert(*id)).cloned().collect();
    let mut rows = Vec::new();
    for ids in ids.chunks(CHUNK) {
        // No edition scope: a job reads rows it already holds by id, and they are never rendered.
        let mut read = sqlx::query_as::<_, RestockRow>(
            r#"SELECT l.id, l.title, l."titleVi" AS title_vi, l.description, l."descriptionVi" AS description_vi,
                      l."subcategorySlug" AS subcategory_slug, c.slug AS category_slug
                 FROM "Listing" l
                 LEFT JOIN "Category" c ON c.id = l."categoryId"
                WHERE l.id = ANY($1) AND l.status = 'sold'"#,
        )
        .bind(ids)
        .fetch_all(db)
        .await?;
        rows.append(&mut read);
    }
    // Thousands of texts against long lists of patterns: not on a thread that answers visitors.
    let merchant = merchant.map(str::to_owned);
    let work = move || partition(&ids, &rows, merchant.as_deref(), screen);
    let decision = tokio::task::spawn_blocking(work).await;
    Ok(decision.map_err(|_| sqlx::Error::WorkerCrashed)?)
}

/// Flags a report names. Their number is always the full one.
const NAMED: usize = 50;

/// What a job adds to its result: nothing when nothing was flagged, else the counts and enough of the rows for a person to undo a wrong
/// hide.
#[must_use]
pub fn restock_report(d: &RestockDecision, hidden: u64) -> Map<String, Value> {
    let mut report = Map::new();
    if !d.hide.is_empty() || !d.review.is_empty() {
        let first = |flags: &[RestockFlag]| json!(flags.iter().take(NAMED).collect::<Vec<_>>());
        report.insert(
            "restockScreen".to_owned(),
            json!({
                "hidden": hidden,
                "hiddenRows": first(&d.hide),
                "review": d.review.len(),
                "reviewRows": first(&d.review),
            }),
        );
    }
    report
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    #[derive(Clone, Deserialize)]
    struct Row {
        id: String,
        title: String,
        #[serde(rename = "titleVi")]
        title_vi: Option<String>,
        description: Option<String>,
        #[serde(rename = "descriptionVi")]
        description_vi: Option<String>,
        #[serde(rename = "subcategorySlug")]
        subcategory_slug: Option<String>,
        category: Option<Category>,
    }

    #[derive(Clone, Deserialize)]
    struct Category {
        slug: String,
    }

    impl From<Row> for RestockRow {
        fn from(row: Row) -> Self {
            Self {
                id: row.id,
                title: row.title,
                title_vi: row.title_vi,
                description: row.description,
                description_vi: row.description_vi,
                subcategory_slug: row.subcategory_slug,
                category_slug: row.category.map(|c| c.slug),
            }
        }
    }

    #[derive(Clone, Deserialize)]
    struct Answer {
        action: String,
        reason: Option<String>,
        rule: Option<String>,
        matched: Option<String>,
    }

    /// What the TypeScript's own screen said about a row, by all that it is asked: the texts, the category and the shop.
    type Answers = HashMap<String, Answer>;

    fn key(row: &ScreenRow<'_>) -> String {
        assert!(row.extra_texts.is_empty());
        json!([
            row.title,
            row.title_vi,
            row.description,
            row.description_vi,
            row.category,
            row.subcategory,
            row.merchant
        ])
        .to_string()
    }

    fn answer(answers: &Answers, row: &ScreenRow<'_>) -> ScreenOutcome {
        let said = answers[&key(row)].clone();
        if said.action == "import" {
            return ScreenOutcome::Import;
        }
        ScreenOutcome::Skip {
            reason: match said.reason.as_deref() {
                Some("banned_word") => SkipReason::BannedWord,
                Some("ad_banned") => SkipReason::AdBanned,
                Some("ad_review") => SkipReason::AdReview,
                other => unreachable!("{other:?}"),
            },
            rule: said.rule.unwrap(),
            matched: said.matched.unwrap(),
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case {
        ids: Vec<String>,
        /// Indexes into the rows of the file.
        rows: Vec<usize>,
        merchant: Option<String>,
        out: Value,
        hidden: u64,
        /// `JSON.stringify` of the report.
        report: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Recorded {
        rows: Vec<Row>,
        answers: Answers,
        cases: Vec<Case>,
    }

    fn as_json(d: &RestockDecision) -> Value {
        json!({ "restock": d.restock, "hide": d.hide, "review": d.review })
    }

    fn check(screen: impl Fn(&Answers, &ScreenRow<'_>) -> ScreenOutcome) {
        let recorded = include_str!("../tests/fixtures/shared-lib-47-restock.json");
        let recorded: Recorded = serde_json::from_str(recorded).unwrap();
        assert!(recorded.cases.len() > 40);
        for case in recorded.cases {
            let rows = case.rows.iter().map(|&i| recorded.rows[i].clone().into());
            let rows: Vec<RestockRow> = rows.collect();
            let got = partition(&case.ids, &rows, case.merchant.as_deref(), |row| {
                screen(&recorded.answers, row)
            });
            assert_eq!(as_json(&got), case.out, "{:?}", case.ids);
            let report = restock_report(&got, case.hidden);
            assert_eq!(js_compat::json::stringify(&report).unwrap(), case.report);
        }
    }

    #[test]
    fn decides_as_typescript_from_the_same_answers() {
        check(answer);
    }

    #[test]
    fn decides_as_typescript() {
        check(|_, row| screen_import_row(row));
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Run {
        ids: Vec<String>,
        merchant: Option<String>,
        out: Value,
        hidden: u64,
        /// Every listing afterwards: id, status, and whether `updatedAt` moved.
        left: Vec<(String, String, bool)>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Runs {
        setup: Vec<String>,
        answers: Answers,
        runs: Vec<Run>,
    }

    /// `SHARED_LIB_47_DB="$(fleetdb shared-lib-47)"`: a throwaway database with the site's tables, which are emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_and_rows_as_typescript() {
        let url = std::env::var("SHARED_LIB_47_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let recorded = include_str!("../tests/fixtures/shared-lib-47-restock-rows.json");
        let recorded: Runs = serde_json::from_str(recorded).unwrap();
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        assert!(recorded.runs.len() > 5);
        for run in recorded.runs {
            for sql in &recorded.setup {
                sqlx::query(AssertSqlSafe(sql.clone()))
                    .execute(&mut admin)
                    .await
                    .unwrap();
            }
            let answers = recorded.answers.clone();
            let before = DbTime::now();
            let (got, hidden) = screen_with(&db, &run.ids, run.merchant.as_deref(), move |row| {
                answer(&answers, row)
            })
            .await
            .unwrap();
            assert_eq!((as_json(&got), hidden), (run.out, run.hidden));
            let left: Vec<(String, String, DbTime)> =
                sqlx::query_as(r#"SELECT id, status, "updatedAt" FROM "Listing" ORDER BY id"#)
                    .fetch_all(&mut admin)
                    .await
                    .unwrap();
            let left: Vec<_> = left
                .into_iter()
                .map(|(id, status, at)| (id, status, at.millis() >= before.millis()))
                .collect();
            assert_eq!(left, run.left);
        }

        // More than two statements' worth. TypeScript hides all 2300 too, in three writes (`oracle/db.ts`).
        for sql in &recorded.setup[..3] {
            sqlx::query(AssertSqlSafe(sql.clone()))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        sqlx::query(
            r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt", status)
               SELECT 'x' || n, 't', 'd', 1, 'x', 'x', '[]', 'c', 's', '2026-01-01', 'sold' FROM generate_series(1, 2300) n"#,
        )
        .execute(&mut admin)
        .await
        .unwrap();
        let ids: Vec<String> = (1..=2300).map(|n| format!("x{n}")).collect();
        let refuse = |_: &ScreenRow<'_>| ScreenOutcome::Skip {
            reason: SkipReason::AdBanned,
            rule: String::new(),
            matched: String::new(),
        };
        let (got, hidden) = screen_with(&db, &ids, None, refuse).await.unwrap();
        assert_eq!((got.hide.len(), hidden), (2300, 2300));
    }
}
