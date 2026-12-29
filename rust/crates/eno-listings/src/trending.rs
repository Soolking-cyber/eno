//! `src/lib/trending.ts`; unit `area:search#2`, note `area-search-2.md`.
//!
//! Everything here fails open: a write that fails is silent, a read that fails gives no terms.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::StatusCode;
use eno_base::fold::fold;
use eno_base::search_match::{Col, Op, Pred, text_clauses};
use eno_core::cx::Cx;
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError, SellerFilter};
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError};
use eno_guard::{ClientIp, read_json_within};
use futures_util::StreamExt;
use js_compat::text::{trim, utf16_len, utf16_slice};
use serde_json::Value;
use sha1::{Digest, Sha1};
use tokio::sync::Semaphore;

use crate::categories::{push_live, scope_of};

/// The window in UTC days, today included. 2 keeps one address below `MIN_COUNT`.
const DAYS_TO_UNION: i32 = 2;
const MIN_COUNT: i32 = 3;
const MAX_QUERY_LEN: isize = 60;
const CACHE_TTL: Duration = Duration::from_secs(60);
const DENYLIST: [&str; 7] = ["test", "asdf", "aaa", "xxx", "abc", "undefined", "null"];
/// How many terms are looked up at once, for all callers together: the pool has 12 places.
const LOOKUPS: usize = 4;
/// `JSON_BODY_CAP` of `lib/api/body.ts`.
const BODY_CAP: usize = 64 * 1024;

/// The counter's member for a query, or `None` to leave it out.
#[must_use]
pub fn normalize_query(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let cut = utf16_slice(&fold(raw), 0, Some(MAX_QUERY_LEN));
    let q = trim(&cut);
    (utf16_len(q) >= 2 && !DENYLIST.contains(&q)).then(|| q.to_owned())
}

/// Counts a submitted query for today; with an actor, once a day for that actor and term. Work that was started is finished even if
/// the visitor leaves.
pub async fn log_search(db: &Db, raw: &str, actor: Option<&str>) {
    let Some(member) = normalize_query(raw) else {
        return;
    };
    let actor = actor.map(str::to_owned);
    let own = db.clone();
    let written = db
        .run_to_end(async move {
            sqlx::query("select trend_log($1::text, $2::text)")
                .bind(member)
                .bind(actor)
                .execute(own.one_write())
                .await
                .map_err(DbError::from)
        })
        .await;
    // Fail open: a counter that cannot be written is nothing to the search. The line is Prisma's own of `log: ['error']`.
    if let Err(error) = written {
        tracing::error!(%error, "[trending] search not counted");
    }
}

/// When the terms were read, and the terms.
type Slot = Option<(Instant, Vec<String>)>;

/// One for the process.
#[derive(Clone, Debug)]
pub struct Trending {
    cache: Arc<Mutex<Slot>>,
    lookups: Arc<Semaphore>,
}

impl Default for Trending {
    fn default() -> Self {
        Self {
            cache: Arc::default(),
            lookups: Arc::new(Semaphore::new(LOOKUPS)),
        }
    }
}

impl Trending {
    /// `getTrending`: the most searched terms that find something now, at most `limit`. The cache ignores `limit`.
    pub async fn get(
        &self,
        db: &Db,
        scope: &EditionScope,
        memo: Option<&RequestMemo>,
        limit: usize,
    ) -> Vec<String> {
        if let Some((at, items)) = &*self.cache()
            && at.elapsed() < CACHE_TTL
        {
            return items.iter().take(limit).cloned().collect();
        }
        let mut items = match self.read(db, scope, memo, limit).await {
            Ok(items) => items,
            Err(error) => {
                tracing::error!(%error, "[trending] terms not read");
                return Vec::new();
            }
        };
        *self.cache() = Some((Instant::now(), items.clone()));
        items.truncate(limit);
        items
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn read(
        &self,
        db: &Db,
        scope: &EditionScope,
        memo: Option<&RequestMemo>,
        limit: usize,
    ) -> Result<Vec<String>, ScopeError> {
        // More than asked for: some find nothing. Ties have no order, inside the SQL function, as in TypeScript.
        let over = i32::try_from(limit.saturating_mul(3)).unwrap_or(i32::MAX);
        let candidates: Vec<String> =
            sqlx::query_scalar("select term from trend_top($1::int, $2::int, $3::int)")
                .bind(DAYS_TO_UNION)
                .bind(MIN_COUNT)
                .bind(over)
                .fetch_all(db)
                .await
                .map_err(DbError::from)?;
        let seller = scope.marketplace_listing_scope(memo).await?;
        let teachers = scope.teacher_exclusion(false).await?;
        let lookups: Vec<_> = candidates
            .iter()
            .map(|term| self.finds(db, seller.as_ref(), teachers.as_deref(), term))
            .collect();
        let hits: Vec<bool> = futures_util::stream::iter(lookups)
            .buffered(LOOKUPS)
            .collect()
            .await;
        Ok(candidates
            .into_iter()
            .zip(hits)
            .filter_map(|(term, hit)| hit.then_some(term))
            .collect())
    }

    /// Whether a live listing matches the term. A lookup that fails keeps the term.
    async fn finds(
        &self,
        db: &Db,
        seller: Option<&SellerFilter>,
        teachers: Option<&str>,
        term: &str,
    ) -> bool {
        // The semaphore is never closed.
        let _place = self.lookups.acquire().await;
        let mut sql = QueryBuilder::new(r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE "#);
        push_live(&mut sql, seller);
        if let Some(id) = teachers {
            sql.push(r#" AND "categoryId" <> "#)
                .push_bind(id.to_owned());
        }
        for clause in text_clauses(term, None) {
            sql.push(" AND ");
            push_pred(&mut sql, &clause);
        }
        sql.push(")");
        sql.build_query_scalar::<bool>()
            .fetch_one(db)
            .await
            .map_err(DbError::from)
            .unwrap_or_else(|error| {
                tracing::error!(%error, "[trending] term not looked up");
                true
            })
    }
}

/// A search clause as Prisma writes it: the value is not escaped, an empty AND is true, an empty OR false.
fn push_pred(sql: &mut QueryBuilder<Postgres>, pred: &Pred) {
    match pred {
        Pred::Like { col, op, v } => {
            sql.push(match col {
                Col::SearchText => r#""searchText" LIKE "#,
                Col::City => r#""city" LIKE "#,
            });
            sql.push_bind(match op {
                Op::Contains => format!("%{v}%"),
                Op::StartsWith => format!("{v}%"),
                Op::EndsWith => format!("%{v}"),
            });
        }
        Pred::And(all) => push_joined(sql, all, " AND ", "true"),
        Pred::Or(any) => push_joined(sql, any, " OR ", "false"),
        Pred::Not(inner) => {
            sql.push("NOT (");
            push_pred(sql, inner);
            sql.push(")");
        }
    }
}

fn push_joined(sql: &mut QueryBuilder<Postgres>, parts: &[Pred], join: &str, empty: &str) {
    if parts.is_empty() {
        sql.push(empty);
        return;
    }
    sql.push("(");
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            sql.push(join);
        }
        push_pred(sql, part);
    }
    sql.push(")");
}

static TRENDING: LazyLock<Trending> = LazyLock::new(Trending::default);

/// [`Trending::get`] with the process's cache.
pub async fn get_trending(cx: &Cx, limit: usize) -> Vec<String> {
    match scope_of(cx) {
        Ok(scope) => TRENDING.get(&cx.db, &scope, None, limit).await,
        Err(_) => Vec::new(),
    }
}

/// The searcher's key for one vote a day: never the address itself.
fn actor_of(ip: &str) -> String {
    Sha1::digest(ip.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `POST /api/search/trending` after the guard: counts `q` of the body and answers 204, whatever the body was.
pub async fn post_trending_route(db: &Db, client: &ClientIp, request: Request) -> StatusCode {
    if let Ok(body) = read_json_within(request, BODY_CAP).await
        && let Some(q) = body.get("q").and_then(Value::as_str)
    {
        log_search(db, q, Some(&actor_of(&client.0))).await;
    }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
#[path = "trending_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
