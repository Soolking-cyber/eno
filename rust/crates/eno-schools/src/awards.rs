//! `src/lib/schools/awards.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! Teachers' Choice: one category for each school kind, frozen once final. While a year is open the page lists who
//! qualifies by name only.

// Done: the skeleton's exceptions end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_base::{
    edition::{Edition, EditionConfig},
    schools_constants::{AWARD_FIRST_YEAR, SCHOOL_KINDS, SchoolKind},
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{Db, DbError, DbTime, LockKey, TxOptions, cuid, float15, sqlx};
use eno_trust::kyc_identity::verified_profile_ids;
use indexmap::IndexMap;
use serde::{Serialize, Serializer, ser::SerializeMap};
use uuid::Uuid;

use crate::{
    award_rank::{
        Standing, Tally, award_window, award_window_millis, current_award_year, places_of,
        rank_category,
    },
    logic::name_order,
    queries::{Live, SchoolReads, Switches},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Qualified {
    pub standing: Standing,
    pub slug: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standings {
    /// Every kind, in the order of `SCHOOL_KINDS`, best first.
    pub categories: Vec<(SchoolKind, Vec<Qualified>)>,
    pub voters: usize,
    pub reviews: usize,
}

/// The award reads use no listing, so the scope they are built with hides and allows nothing.
fn no_scope(db: &Db) -> EditionScope {
    EditionScope::new(
        db.clone(),
        &EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: Vec::new(),
            allowed_emails: Vec::new(),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        },
    )
}

/// Every category's qualified schools for a year, with what they were computed from.
///
/// # Errors
/// A query that failed, or a year no time can hold.
pub async fn award_standings(cx: &Cx, year: i32, now: DbTime) -> Result<Standings, Error> {
    standings(&cx.db, Switches::SITE, year, now, None).await
}

fn window(year: i32) -> Result<(DbTime, DbTime), Error> {
    award_window(year).ok_or_else(|| Error::Other("award year out of range".to_owned()))
}

/// `verified` stands for [`verified_profile_ids`] in the tests; the site passes `None`.
async fn standings(
    db: &Db,
    switches: Switches,
    year: i32,
    now: DbTime,
    verified: Option<&HashSet<Uuid>>,
) -> Result<Standings, Error> {
    let (start, end) = window(year)?;
    // Identity is judged at the cutoff for a closed year, and at today for an open one.
    let as_of = if now < end { now } else { end };
    let scope = no_scope(db);
    let reads = SchoolReads::with(db, &scope, &Live, switches);
    let schools = async {
        sqlx::query_as::<_, (String, String, String, String)>(
            r#"select id, slug, name, kind from "School" where status = 'active' order by id"#,
        )
        .fetch_all(db)
        .await
        .map_err(|error| Error::from(DbError::from(error)))
    };
    let (votes, reviews, schools) = tokio::try_join!(
        reads.award_votes(start, end, Some(as_of)),
        reads.award_reviews(start, end),
        schools
    )?;
    let people: HashSet<Uuid> = if !switches.votes_need_identity && !switches.reviews_need_proof {
        HashSet::new()
    } else if let Some(known) = verified {
        known.clone()
    } else {
        let ids: Vec<Uuid> = votes
            .iter()
            .map(|v| v.profile_id)
            .chain(reviews.iter().map(|r| r.profile_id))
            .collect();
        if now < end {
            verified_profile_ids(db, &ids, now, None).await?
        } else {
            verified_profile_ids(db, &ids, end, Some(end)).await?
        }
    };
    let counts = |on: bool, id: &Uuid| !on || people.contains(id);
    // up, down, reviews
    let mut tally: HashMap<&str, (i64, i64, i64)> = HashMap::new();
    let mut voters = HashSet::new();
    for v in &votes {
        if !counts(switches.votes_need_identity, &v.profile_id) || (v.value != 1 && v.value != -1) {
            continue;
        }
        voters.insert(v.profile_id);
        let t = tally.entry(&v.school_id).or_default();
        if v.value == 1 {
            t.0 += 1;
        } else {
            t.1 += 1;
        }
    }
    let mut review_count = 0;
    for r in &reviews {
        if counts(switches.reviews_need_proof, &r.profile_id) {
            tally.entry(&r.school_id).or_default().2 += 1;
            review_count += 1;
        }
    }
    let categories = SCHOOL_KINDS
        .into_iter()
        .map(|kind| {
            let mut slugs: HashMap<&str, &str> = HashMap::new();
            let of: Vec<Tally> = schools
                .iter()
                .filter(|(_, _, _, k)| k == kind.as_str())
                .filter_map(|(id, slug, name, _)| {
                    let &(up, down, reviews) = tally.get(id.as_str())?;
                    slugs.insert(id, slug);
                    Some(Tally {
                        school_id: id.clone(),
                        name: name.clone(),
                        up,
                        down,
                        reviews,
                    })
                })
                .collect();
            let ranked = rank_category(of)
                .into_iter()
                .map(|standing| Qualified {
                    slug: slugs
                        .get(standing.tally.school_id.as_str())
                        .map_or_else(String::new, |slug| (*slug).to_owned()),
                    standing,
                })
                .collect();
            (kind, ranked)
        })
        .collect();
    Ok(Standings {
        categories,
        voters: voters.len(),
        reviews: review_count,
    })
}

/// What closing a year answered. The route maps the codes to 409, 409 and 400.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinaliseResult {
    Closed {
        already: bool,
        places: usize,
        slugs: Vec<String>,
    },
    YearOpen,
    YearInvalid,
    ReviewsPending {
        pending: i32,
    },
}

impl Serialize for FinaliseResult {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Self::Closed {
                already,
                places,
                slugs,
            } => {
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("already", already)?;
                map.serialize_entry("places", places)?;
                map.serialize_entry("slugs", slugs)?;
            }
            Self::YearOpen => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("code", "award_year_open")?;
            }
            Self::YearInvalid => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("code", "award_year_invalid")?;
            }
            Self::ReviewsPending { pending } => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("code", "award_reviews_pending")?;
                map.serialize_entry("pending", pending)?;
            }
        }
        map.end()
    }
}

/// `Number.isInteger(year) && year >= AWARD_FIRST_YEAR`, as an `int4` where it fits one.
fn award_year(year: f64) -> Option<f64> {
    (year.is_finite() && year.fract() == 0.0 && year >= f64::from(AWARD_FIRST_YEAR)).then_some(year)
}

/// The year as the database and the window take it. Past `int4` TypeScript's read fails too.
fn year_int(year: f64) -> Result<i32, Error> {
    #[allow(clippy::cast_possible_truncation)]
    (year <= f64::from(i32::MAX))
        .then_some(year as i32)
        .ok_or_else(|| Error::Other("award year out of range".to_owned()))
}

async fn is_closed(db: impl sqlx::PgExecutor<'_>, year: i32) -> Result<bool, DbError> {
    let found: Option<i32> =
        sqlx::query_scalar(r#"select year from "SchoolAwardYear" where year = $1"#)
            .bind(year)
            .fetch_optional(db)
            .await?;
    Ok(found.is_some())
}

/// Close a year: write its places and its marker, once. A second call finds the marker under the same lock.
///
/// # Errors
/// A query that failed, or a year no time can hold: the route answers 500.
pub async fn finalise_awards(
    cx: &Cx,
    year: f64,
    by: &str,
    now: DbTime,
) -> Result<FinaliseResult, Error> {
    finalise(&cx.db, Switches::SITE, year, by, now, None).await
}

async fn finalise(
    db: &Db,
    switches: Switches,
    year: f64,
    by: &str,
    now: DbTime,
    verified: Option<&HashSet<Uuid>>,
) -> Result<FinaliseResult, Error> {
    let Some(year) = award_year(year) else {
        return Ok(FinaliseResult::YearInvalid);
    };
    let year = year_int(year)?;
    // An invalid JavaScript date is not after `now`: TypeScript goes on and fails at the database.
    if award_window_millis(year).is_some_and(|(_, end)| now.millis() < end) {
        return Ok(FinaliseResult::YearOpen);
    }
    let closed = FinaliseResult::Closed {
        already: true,
        places: 0,
        slugs: Vec::new(),
    };
    if is_closed(db, year).await? {
        return Ok(closed);
    }
    // Not while the year's reviews are still being read: one in the queue would miss the year for good.
    let (start, end) = window(year)?;
    let scope = no_scope(db);
    let pending = SchoolReads::with(db, &scope, &Live, switches)
        .queued_review_count_in(start, end)
        .await?;
    if pending > 0 {
        return Ok(FinaliseResult::ReviewsPending { pending });
    }
    // Computed before the transaction; a closed year's inputs no longer change.
    let st = standings(db, switches, year, now, verified).await?;
    let by = by.to_owned();
    let options = TxOptions {
        limit: std::time::Duration::from_secs(120),
        wait: std::time::Duration::from_secs(10),
        ..TxOptions::default()
    };
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("school-awards:{year}")))
                .await?;
            if is_closed(&mut **tx, year).await? {
                return Ok(closed);
            }
            let mut slugs = Vec::new();
            let computed_at = DbTime::now();
            for (category, ranked) in &st.categories {
                let standings: Vec<Standing> = ranked.iter().map(|q| q.standing.clone()).collect();
                for ((rank, p), qualified) in places_of(&standings).into_iter().zip(ranked) {
                    sqlx::query(
                        r#"insert into "SchoolAward" (id, year, category, rank, "schoolId", score, up, down, reviews, "computedAt")
 values ($1, $2, $3, $4, $5, $6, $7::bigint, $8::bigint, $9::bigint, $10)"#,
                    )
                    .bind(cuid())
                    .bind(year)
                    .bind(category.as_str())
                    .bind(rank)
                    .bind(&p.tally.school_id)
                    .bind(p.score)
                    .bind(p.tally.up)
                    .bind(p.tally.down)
                    .bind(p.tally.reviews)
                    .bind(computed_at)
                    .execute(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
                    slugs.push(qualified.slug.clone());
                }
            }
            sqlx::query(
                r#"insert into "SchoolAwardYear" (year, "finalisedAt", "finalisedBy", voters, reviews)
 values ($1, $2, $3, $4::bigint, $5::bigint)"#,
            )
            .bind(year)
            .bind(DbTime::now())
            .bind(by)
            .bind(i64::try_from(st.voters).unwrap_or(i64::MAX))
            .bind(i64::try_from(st.reviews).unwrap_or(i64::MAX))
            .execute(&mut **tx)
            .await
            .map_err(DbError::from)?;
            Ok::<_, DbError>(FinaliseResult::Closed {
                already: false,
                places: slugs.len(),
                slugs,
            })
        })
    })
    .await
    .map_err(Error::from)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SchoolName {
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Place {
    pub category: String,
    pub rank: i32,
    pub score: f64,
    pub up: i32,
    pub down: i32,
    pub reviews: i32,
    pub school: SchoolName,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunningState {
    Open,
    Counting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FinalState {
    Final,
}

/// What `/schools/awards/[year]` shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AwardsPage {
    Final {
        state: FinalState,
        year: i32,
        #[serde(rename = "finalisedAt")]
        finalised_at: DbTime,
        voters: i32,
        reviews: i32,
        withheld: IndexMap<String, u32>,
        places: Vec<Place>,
    },
    Running {
        state: RunningState,
        year: i32,
        qualified: IndexMap<SchoolKind, Vec<SchoolName>>,
    },
}

/// The frozen results, or, while a year is not closed, who qualifies so far. `None` for a year with no page.
///
/// # Errors
/// A query that failed.
pub async fn awards_page(cx: &Cx, year: f64, now: DbTime) -> Result<Option<AwardsPage>, Error> {
    page(&cx.db, Switches::SITE, year, now, None).await
}

#[derive(sqlx::FromRow)]
struct AwardRow {
    category: String,
    rank: i32,
    score: f64,
    up: i32,
    down: i32,
    reviews: i32,
    slug: String,
    name: String,
    status: String,
}

async fn page(
    db: &Db,
    switches: Switches,
    year: f64,
    now: DbTime,
    verified: Option<&HashSet<Uuid>>,
) -> Result<Option<AwardsPage>, Error> {
    let current = current_award_year(now);
    let Some(year) = award_year(year).filter(|year| *year <= f64::from(current)) else {
        return Ok(None);
    };
    let year = year_int(year)?;
    let closed: Option<(DbTime, i32, i32)> = sqlx::query_as(
        r#"select "finalisedAt", voters, reviews from "SchoolAwardYear" where year = $1"#,
    )
    .bind(year)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    if let Some((finalised_at, voters, reviews)) = closed {
        let rows: Vec<AwardRow> = sqlx::query_as(
            r#"select a.category, a.rank, a.score, a.up, a.down, a.reviews, s.slug, s.name, s.status
 from "SchoolAward" a join "School" s on s.id = a."schoolId" where a.year = $1 order by a.category, a.rank, a.id"#,
        )
        .bind(year)
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
        // A school hidden since is not named: the page says only that a place is no longer listed.
        let mut withheld: IndexMap<String, u32> = IndexMap::new();
        let mut places = Vec::new();
        for row in rows {
            if row.status == "active" {
                places.push(Place {
                    category: row.category,
                    rank: row.rank,
                    score: float15(row.score),
                    up: row.up,
                    down: row.down,
                    reviews: row.reviews,
                    school: SchoolName {
                        slug: row.slug,
                        name: row.name,
                    },
                });
            } else {
                *withheld.entry(row.category).or_default() += 1;
            }
        }
        return Ok(Some(AwardsPage::Final {
            state: FinalState::Final,
            year,
            finalised_at,
            voters,
            reviews,
            withheld,
            places,
        }));
    }
    let st = standings(db, switches, year, now, verified).await?;
    let qualified = st
        .categories
        .into_iter()
        .map(|(kind, ranked)| {
            let mut names: Vec<SchoolName> = ranked
                .into_iter()
                .map(|q| SchoolName {
                    slug: q.slug,
                    name: q.standing.tally.name,
                })
                .collect();
            names.sort_by(|a, b| name_order(&a.name, &b.name));
            (kind, names)
        })
        .collect();
    Ok(Some(AwardsPage::Running {
        state: if year == current {
            RunningState::Open
        } else {
            RunningState::Counting
        },
        year,
        qualified,
    }))
}

#[cfg(test)]
#[path = "awards_tests.rs"]
mod tests;
