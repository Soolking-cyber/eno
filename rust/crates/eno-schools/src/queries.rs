//! `src/lib/schools/queries.ts`; unit `shared:lib/schools#2`, note `shared-lib_schools-2.md`.
//!
//! Every read of /schools. Every public number is computed here at read time from the rows, with the rule of
//! whose voice counts applied in SQL.
//!
//! What other units answer (the matching of names, the ranking, the pay range) is asked through [`Rules`], so the
//! SQL and the assembly are tested against TypeScript on their own.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

use eno_base::schools_constants::{
    ELIGIBLE_ACCOUNT_AGE_DAYS, REQUIRE_PHONE, REVIEWS_NEED_PROOF, VOTES_NEED_IDENTITY, is_bad_tag,
    is_good_tag,
};
use eno_base::types::SerializedListingCard;
use eno_core::{
    cx::Error,
    edition_scope::{EditionScope, ListingScope},
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_listings::serialize::{
    BadImages, CARD_COLUMNS, CardRow, LISTING_FROM, safe_parse, serialize_listing_card,
};
use eno_session::admin::Own;
use eno_trust::kyc_identity::verified_profile_ids;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, FromRow, Row};
use uuid::Uuid;

use crate::job_match::{JobPlace, in_hcmc, job_school_id, job_school_ids};
use crate::logic::{
    PayPeriod, PayReport, PaySummary, RankRow, SchoolSort, compare_schools, is_generic_employer,
    norm_employer, summarise_pay,
};
use crate::logos::school_logo;
use crate::page_seo::school_page_indexable;

/// The answers of the other units of this area.
pub trait Rules: Send + Sync {
    fn norm_employer(&self, name: &str) -> String {
        norm_employer(Some(name))
    }
    fn is_generic_employer(&self, normalised: &str) -> bool {
        is_generic_employer(normalised)
    }
    fn compare_schools(&self, sort: SchoolSort, a: &RankRow<'_>, b: &RankRow<'_>) -> Ordering {
        compare_schools(sort, a, b)
    }
    fn summarise_pay(&self, reports: &[PayReport], now: DbTime) -> Vec<PaySummary> {
        summarise_pay(reports, now)
    }
    fn job_school_id(&self, job: &Value, by_seller: &Value, by_alias: &Value) -> Option<String> {
        job_school_id(job, by_seller, by_alias)
    }
    fn job_school_ids(&self, job: &Value, by_seller: &Value, by_alias: &Value) -> Vec<String> {
        job_school_ids(job, by_seller, by_alias)
    }
    fn in_hcmc(&self, place: &JobPlace) -> bool {
        in_hcmc(place)
    }
    fn school_logo(&self, slug: &str) -> Option<String> {
        school_logo(slug)
    }
    fn school_page_indexable(&self, reviews: i64, jobs: i64) -> bool {
        school_page_indexable(&json!({ "reviews": reviews, "jobs": jobs }))
    }
    fn is_good_tag(&self, tag: &str) -> bool {
        is_good_tag(&Value::from(tag))
    }
    fn is_bad_tag(&self, tag: &str) -> bool {
        is_bad_tag(&Value::from(tag))
    }
}

/// The rules as the site runs them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Live;

impl Rules for Live {}

/// The switches of `constants.ts` that shape the SQL. The site runs [`Switches::SITE`]; the tests also pin the strict ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub eligible_account_age_days: i64,
    pub require_phone: bool,
    pub votes_need_identity: bool,
    pub reviews_need_proof: bool,
}

impl Switches {
    pub const SITE: Self = Self {
        eligible_account_age_days: ELIGIBLE_ACCOUNT_AGE_DAYS,
        require_phone: REQUIRE_PHONE,
        votes_need_identity: VOTES_NEED_IDENTITY,
        reviews_need_proof: REVIEWS_NEED_PROOF,
    };

    /// An individual in good standing who does not own the school's own shop. `p` the account, `s` the school.
    fn standing(self) -> String {
        let phone = if self.require_phone {
            " and p.phone is not null"
        } else {
            ""
        };
        format!(
            r#"coalesce(p."accountType", 'individual') <> 'business' and p."enforcementState" = 'good_standing' and p."trustTier" <> 'restricted'
 and (s."sellerId" is null or not exists (select 1 from "Seller" se where se.id = s."sellerId" and se."ownerId" = p.id)){phone}"#
        )
    }

    /// The full rule. ⛔ `$1` of every statement that uses it is the account age in days.
    fn eligible(self) -> String {
        format!(
            r#"p."createdAt" <= (now() at time zone 'UTC') - make_interval(days => $1::int) and {}
 and exists (select 1 from "TeacherProfile" tp where tp."profileId" = p.id)"#,
            self.standing()
        )
    }

    fn author(self) -> String {
        let proof = if self.reviews_need_proof {
            r#"exists (select 1 from "SchoolEmployment" e where e."profileId" = p.id and e."schoolId" = s.id and e.status = 'verified')"#
        } else {
            r#"not exists (select 1 from "SchoolEmployment" x where x."profileId" = p.id and x."schoolId" = s.id and x.status = 'rejected')"#
        };
        format!("{} and {proof}", self.eligible())
    }

    /// Only a filter before the identity rows are read; [`verified_profile_ids`] decides.
    fn identity_filter(on: bool) -> &'static str {
        if on {
            r#" and exists (select 1 from identity_verifications iv where iv."profileId" = p.id and iv.status = 'verified')"#
        } else {
            ""
        }
    }

    fn voter(self) -> String {
        format!(
            "{}{}",
            self.eligible(),
            Self::identity_filter(self.votes_need_identity)
        )
    }

    /// The reviews a moderator can act on.
    fn queued(self) -> &'static str {
        if self.reviews_need_proof {
            r#"r.status = 'pending' and exists (select 1 from "SchoolEmployment" e where e."profileId" = r."profileId" and e."schoolId" = r."schoolId"
 and (e.status = 'verified' or (e.status = 'pending' and e."purgeAt" > (now() at time zone 'UTC'))))"#
        } else {
            r#"r.status = 'pending' and not exists (select 1 from "SchoolEmployment" x where x."profileId" = r."profileId" and x."schoolId" = r."schoolId" and x.status = 'rejected')"#
        }
    }

    fn days(self) -> i32 {
        i32::try_from(self.eligible_account_age_days).unwrap_or(i32::MAX)
    }
}

/// `VERIFIED_MEMO`: who is a verified person, for counting only, kept for a minute by the whole process.
static VERIFIED_MEMO: LazyLock<Mutex<HashMap<Uuid, (bool, Instant)>>> =
    LazyLock::new(Mutex::default);
const VERIFIED_MEMO_TTL: Duration = Duration::from_millis(60_000);
const VERIFIED_MEMO_MAX: usize = 20_000;

fn memo() -> std::sync::MutexGuard<'static, HashMap<Uuid, (bool, Instant)>> {
    VERIFIED_MEMO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For the tests, which change identities and must see it at once.
pub fn forget_counted_voters() {
    memo().clear();
}

/// The first `max` of the ids, each once, in the order first seen.
fn unique(ids: &[String], max: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.iter()
        .filter(|id| seen.insert(id.as_str()))
        .take(max)
        .cloned()
        .collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpDown {
    pub up: i64,
    pub down: i64,
}

/// A pay range that cleared the floor. Below it nothing of a period leaves the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PublicPay {
    pub period: PayPeriod,
    pub shown: bool,
    pub lo: i64,
    pub hi: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct YearRank {
    pub year: i32,
    pub rank: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SchoolListRow {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub districts: Vec<String>,
    pub aliases: Vec<String>,
    pub logo: Option<String>,
    pub up: i64,
    pub down: i64,
    pub reviews: i64,
    pub jobs: i64,
    pub pay: Vec<PublicPay>,
    pub award: Option<YearRank>,
}

impl SchoolListRow {
    fn rank(&self) -> RankRow<'_> {
        RankRow {
            name: &self.name,
            up: self.up,
            down: self.down,
            reviews: self.reviews,
            jobs: self.jobs,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolHead {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub website: Option<String>,
    pub districts: Vec<String>,
    pub curricula: Vec<String>,
    pub summary: String,
    pub summary_vi: Option<String>,
    pub seller_id: Option<String>,
    pub updated_at: DbTime,
    pub logo: Option<String>,
}

/// ⛔ No account and no pay: neither leaves the server on a public page.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicReview {
    pub id: String,
    pub current: bool,
    pub tenure: String,
    pub role: String,
    pub employment: String,
    /// Only when the writer chose to show it.
    pub left_year: Option<i32>,
    pub show_left_year: bool,
    pub district: Option<String>,
    pub pros: String,
    pub cons: String,
    pub advice: Option<String>,
    pub good_tags: Vec<String>,
    pub bad_tags: Vec<String>,
    pub reply_text: Option<String>,
    pub reply_at: Option<DbTime>,
    pub submitted_at: DbTime,
    pub up: i64,
    pub down: i64,
    pub created_at: DbTime,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobCard<C = SerializedListingCard> {
    pub card: C,
    pub employer: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolPage<C = SerializedListingCard> {
    pub school: SchoolHead,
    pub up: i64,
    pub down: i64,
    pub pay: Vec<PublicPay>,
    pub reviews: Vec<PublicReview>,
    pub good_tags: Vec<(String, i64)>,
    pub bad_tags: Vec<(String, i64)>,
    pub jobs: Vec<JobCard<C>>,
    pub awards: Vec<YearRank>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SitemapSchool {
    pub slug: String,
    pub lastmod: Option<DbTime>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AwardYear {
    pub year: i32,
    pub lastmod: DbTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LiveState {
    pub counts: IndexMap<String, UpDown>,
    pub mine: IndexMap<String, i32>,
    /// `None` when signed out.
    pub verified: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SchoolRef {
    pub slug: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AwardVote {
    pub school_id: String,
    pub profile_id: Uuid,
    /// 0 is a vote taken back.
    pub value: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AwardReview {
    pub school_id: String,
    pub profile_id: Uuid,
}

/// What `writeEligibility` reads of an account.
#[derive(Clone, Copy, Debug)]
pub struct WriterFacts<'a> {
    pub account_type: Option<&'a str>,
    pub enforcement_state: &'a str,
    pub trust_tier: &'a str,
    pub created_at: DbTime,
    pub has_phone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteRefusal {
    BusinessAccount,
    AccountRestricted,
    PhoneRequired,
    TeacherProfileRequired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CountsFrom {
    pub counts_now: bool,
    pub counts_from: DbTime,
}

/// Can this account cast a vote or write a review at all, and does it count yet? The first failing rule answers.
///
/// # Errors
/// The rule that refused.
pub fn write_eligibility(
    p: &WriterFacts<'_>,
    teacher: bool,
    now: DbTime,
) -> Result<CountsFrom, WriteRefusal> {
    eligibility(Switches::SITE, p, teacher, now)
}

fn eligibility(
    switches: Switches,
    p: &WriterFacts<'_>,
    teacher: bool,
    now: DbTime,
) -> Result<CountsFrom, WriteRefusal> {
    if p.account_type == Some("business") {
        return Err(WriteRefusal::BusinessAccount);
    }
    // An allow-list, as the read rule: a state nobody has heard of writes nothing.
    if p.enforcement_state != "good_standing" || p.trust_tier == "restricted" {
        return Err(WriteRefusal::AccountRestricted);
    }
    if switches.require_phone && !p.has_phone {
        return Err(WriteRefusal::PhoneRequired);
    }
    // Last: a restricted account is never sent off to make a profile first.
    if !teacher {
        return Err(WriteRefusal::TeacherProfileRequired);
    }
    let age = switches.eligible_account_age_days * 86_400_000;
    // Outside the range of a date only for an account made in the year 9999.
    let counts_from = DbTime::from_millis(p.created_at.millis() + age).unwrap_or(p.created_at);
    Ok(CountsFrom {
        counts_now: counts_from <= now,
        counts_from,
    })
}

fn db_error(error: sqlx::Error) -> Error {
    Error::Db(DbError::from(error))
}

/// Of each school or public review how many votes count, as the site runs the rules. Functions of the database say it
/// (`scripts/rust-login-teachers.sql`), because the login may not read who voted, nor the accounts behind the votes.
const SCHOOL_VOTES: &str = "SELECT id, up, down FROM public.school_vote_counts($1)";
const REVIEW_VOTES: &str = "SELECT id, up, down FROM public.school_review_vote_counts($1)";

async fn vote_counts(
    db: &Db,
    counts: &'static str,
    ids: &[String],
) -> Result<IndexMap<String, UpDown>, Error> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(counts)
        .bind(ids)
        .fetch_all(db)
        .await
        .map_err(db_error)?;
    let counts = rows.into_iter();
    Ok(counts
        .map(|(id, up, down)| (id, UpDown { up, down }))
        .collect())
}

struct VoteRow {
    key: String,
    profile_id: Uuid,
    value: i32,
}

struct VisibleReview {
    id: String,
    school_id: String,
    moderated_at: Option<DbTime>,
}

struct Job {
    id: String,
    posted_at: DbTime,
}

type Jobs = HashMap<String, Vec<Job>>;

/// The reads, with what they need.
#[derive(Clone, Copy)]
pub struct SchoolReads<'a> {
    db: &'a Db,
    scope: &'a EditionScope,
    rules: &'a dyn Rules,
    switches: Switches,
}

impl<'a> SchoolReads<'a> {
    #[must_use]
    pub fn new(db: &'a Db, scope: &'a EditionScope) -> Self {
        Self::with(db, scope, &Live, Switches::SITE)
    }

    #[must_use]
    pub fn with(
        db: &'a Db,
        scope: &'a EditionScope,
        rules: &'a dyn Rules,
        switches: Switches,
    ) -> Self {
        Self {
            db,
            scope,
            rules,
            switches,
        }
    }

    /// Which of the voters count; `None` is all of them.
    async fn counted_voters(&self, ids: &[Uuid]) -> Result<Option<HashSet<Uuid>>, Error> {
        if !self.switches.votes_need_identity {
            return Ok(None);
        }
        let now = Instant::now();
        // The answer is this call's own: another request may clear the memo before it is read.
        let mut counted = HashSet::new();
        let mut stale = Vec::new();
        {
            let mut memo = memo();
            if memo.len() > VERIFIED_MEMO_MAX {
                memo.clear();
            }
            let mut seen = HashSet::new();
            for id in ids.iter().filter(|id| seen.insert(**id)) {
                match memo.get(id) {
                    Some(&(ok, until)) if until > now => {
                        if ok {
                            counted.insert(*id);
                        }
                    }
                    _ => stale.push(*id),
                }
            }
        }
        if !stale.is_empty() {
            let ok = verified_profile_ids(self.db, &stale, DbTime::now(), None).await?;
            let mut memo = memo();
            for id in stale {
                memo.insert(id, (ok.contains(&id), now + VERIFIED_MEMO_TTL));
            }
            counted.extend(ok);
        }
        Ok(Some(counted))
    }

    async fn tally(&self, rows: Vec<VoteRow>) -> Result<IndexMap<String, UpDown>, Error> {
        let ids: Vec<Uuid> = rows.iter().map(|row| row.profile_id).collect();
        let counted = self.counted_voters(&ids).await?;
        let mut out: IndexMap<String, UpDown> = IndexMap::new();
        for row in rows {
            if counted
                .as_ref()
                .is_some_and(|c| !c.contains(&row.profile_id))
            {
                continue;
            }
            let count = out.entry(row.key).or_default();
            match row.value {
                1 => count.up += 1,
                -1 => count.down += 1,
                _ => {}
            }
        }
        Ok(out)
    }

    async fn vote_rows(&self, sql: String, ids: &[String]) -> Result<Vec<VoteRow>, Error> {
        let rows = sqlx::query_as::<_, (String, Uuid, i32)>(AssertSqlSafe(sql))
            .bind(self.switches.days())
            .bind(ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        Ok(rows
            .into_iter()
            .map(|(key, profile_id, value)| VoteRow {
                key,
                profile_id,
                value,
            })
            .collect())
    }

    async fn eligible_votes(
        &self,
        school_ids: &[String],
    ) -> Result<IndexMap<String, UpDown>, Error> {
        if school_ids.is_empty() {
            return Ok(IndexMap::new());
        }
        if self.switches == Switches::SITE {
            return vote_counts(self.db, SCHOOL_VOTES, school_ids).await;
        }
        let sql = format!(
            r#"select v."schoolId", v."profileId", v.value from "SchoolVote" v
 join "Profile" p on p.id = v."profileId" join "School" s on s.id = v."schoolId"
 where v."schoolId" = any($2) and {} order by v."schoolId", v."profileId""#,
            self.switches.voter()
        );
        let rows = self.vote_rows(sql, school_ids).await?;
        self.tally(rows).await
    }

    /// The public reviews: published by a moderator and by an author who counts.
    async fn visible_reviews(&self, school_ids: &[String]) -> Result<Vec<VisibleReview>, Error> {
        if school_ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            r#"select r.id, r."schoolId", r."moderatedAt" from "SchoolReview" r
 join "Profile" p on p.id = r."profileId" join "School" s on s.id = r."schoolId"
 where r."schoolId" = any($2) and r.status = 'published' and {} order by r.id"#,
            self.switches.author()
        );
        let rows = sqlx::query_as::<_, (String, String, Option<DbTime>)>(AssertSqlSafe(sql))
            .bind(self.switches.days())
            .bind(school_ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        Ok(rows
            .into_iter()
            .map(|(id, school_id, moderated_at)| VisibleReview {
                id,
                school_id,
                moderated_at,
            })
            .collect())
    }

    /// The school, its public reviews and the time of the newest. As the site runs the rules, a function of the database says it
    /// (`scripts/rust-login-reads.sql`), because the login may not read the accounts behind the reviews.
    async fn review_facts(
        &self,
        school_ids: &[String],
    ) -> Result<Vec<(String, i64, Option<DbTime>)>, Error> {
        if self.switches == Switches::SITE {
            return sqlx::query_as(
                r#"SELECT "schoolId", reviews, newest FROM school_review_facts()"#,
            )
            .fetch_all(self.db)
            .await
            .map_err(db_error);
        }
        let mut facts: IndexMap<String, (i64, Option<DbTime>)> = IndexMap::new();
        for review in self.visible_reviews(school_ids).await? {
            let entry = facts.entry(review.school_id).or_default();
            entry.0 += 1;
            entry.1 = entry.1.max(review.moderated_at);
        }
        let facts = facts.into_iter();
        Ok(facts
            .map(|(id, (count, newest))| (id, count, newest))
            .collect())
    }

    async fn published_review_counts(
        &self,
        school_ids: &[String],
    ) -> Result<HashMap<String, i64>, Error> {
        let mut out = HashMap::new();
        for review in self.visible_reviews(school_ids).await? {
            *out.entry(review.school_id).or_insert(0) += 1;
        }
        Ok(out)
    }

    /// Pay per school, from public reviews approved before this week, so that a range that moves names no review.
    async fn pay_reports(
        &self,
        school_ids: &[String],
    ) -> Result<HashMap<String, Vec<PublicPay>>, Error> {
        if school_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let sql = format!(
            r#"select r."schoolId", r."profileId", r."payVnd", r."payPeriod", r."submittedAt" from "SchoolReview" r
 join "Profile" p on p.id = r."profileId" join "School" s on s.id = r."schoolId"
 where r."schoolId" = any($2) and r.status = 'published' and r."payVnd" is not null
 and coalesce(r."moderatedAt", r."submittedAt") < date_trunc('week', now() at time zone 'UTC') and {} order by r.id"#,
            self.switches.author()
        );
        let rows =
            sqlx::query_as::<_, (String, Uuid, i32, Option<String>, DbTime)>(AssertSqlSafe(sql))
                .bind(self.switches.days())
                .bind(school_ids)
                .fetch_all(self.db)
                .await
                .map_err(db_error)?;
        let mut by: IndexMap<String, Vec<PayReport>> = IndexMap::new();
        for (school_id, profile_id, pay_vnd, period, created_at) in rows {
            let reports = by.entry(school_id).or_default();
            let pay_period = match period.as_deref() {
                Some("hour") => PayPeriod::Hour,
                Some("month") => PayPeriod::Month,
                _ => continue,
            };
            reports.push(PayReport {
                pay_vnd,
                pay_period,
                created_at,
                profile_id: profile_id.to_string(),
            });
        }
        let now = DbTime::now();
        Ok(by
            .into_iter()
            .map(|(school_id, reports)| {
                let shown = self.rules.summarise_pay(&reports, now);
                let public = shown.into_iter().filter_map(|summary| match summary {
                    PaySummary::Shown { period, lo, hi } => Some(PublicPay {
                        period,
                        shown: true,
                        lo,
                        hi,
                    }),
                    PaySummary::Hidden { .. } => None,
                });
                (school_id, public.collect())
            })
            .collect())
    }

    async fn scoped(&self) -> Result<ListingScope, Error> {
        self.scope
            .scoped_listing(None, false)
            .await
            .map_err(|error| Error::Other(error.to_string()))
    }

    /// Live job listings of each school, newest first. `schools` are id and linked shop.
    async fn jobs_by_school(&self, schools: &[(&str, Option<&str>)]) -> Result<Jobs, Error> {
        let mut out = Jobs::new();
        let category: Option<String> =
            sqlx::query_scalar(r#"select id from "Category" where slug = 'jobs'"#)
                .fetch_optional(self.db)
                .await
                .map_err(db_error)?;
        let Some(category) = category.filter(|id| !id.is_empty()) else {
            return Ok(out);
        };
        if schools.is_empty() {
            return Ok(out);
        }
        let school_ids: Vec<&str> = schools.iter().map(|&(id, _)| id).collect();
        let jobs = async {
            let scope = self.scoped().await?;
            let (only, never) = seller_lists(&scope);
            sqlx::query_as::<_, (String, Option<String>, String, String, DbTime)>(
                r#"select id, attributes, "sellerId", city, "postedAt" from "Listing"
 where "categoryId" = $1 and status = 'active' and verified
 and ($2::text[] is null or "sellerId" = any($2)) and ($3::text[] is null or "sellerId" <> all($3))
 and ($4::text is null or "categoryId" <> $4)
 order by "postedAt" desc, id limit 5000"#,
            )
            .bind(&category)
            .bind(only)
            .bind(never)
            .bind(scope.category_not.as_deref())
            .fetch_all(self.db)
            .await
            .map_err(db_error)
        };
        let aliases = async {
            sqlx::query_as::<_, (String, String)>(
                r#"select alias, "schoolId" from "SchoolAlias" where "schoolId" = any($1) order by alias"#,
            )
            .bind(&school_ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)
        };
        let (jobs, aliases) = tokio::try_join!(jobs, aliases)?;
        let by_alias = object(aliases.into_iter());
        let by_seller = object(schools.iter().filter_map(|&(id, seller)| {
            let seller = seller.filter(|s| !s.is_empty())?;
            Some((seller.to_owned(), id.to_owned()))
        }));
        for (id, attributes, seller_id, city, posted_at) in jobs {
            let mut job = Map::new();
            if let Some(employer) = employer_of(attributes.as_deref()) {
                job.insert("employer".to_owned(), employer);
            }
            job.insert("sellerId".to_owned(), Value::from(seller_id));
            job.insert("city".to_owned(), Value::from(city));
            for school in self
                .rules
                .job_school_ids(&Value::Object(job), &by_seller, &by_alias)
            {
                out.entry(school).or_default().push(Job {
                    id: id.clone(),
                    posted_at,
                });
            }
        }
        Ok(out)
    }

    /// Every active school, in the order of `sort`. The page filters in the browser.
    ///
    /// # Errors
    /// A query that failed, or a licensing desk that did not resolve.
    pub async fn list_schools(&self, sort: SchoolSort) -> Result<Vec<SchoolListRow>, Error> {
        type SchoolRow = (
            String,
            String,
            String,
            String,
            Option<Vec<String>>,
            Option<String>,
        );
        let schools: Vec<SchoolRow> = sqlx::query_as(
            r#"select id, slug, name, kind, districts, "sellerId" from "School" where status = 'active' order by id"#,
        )
        .fetch_all(self.db)
        .await
        .map_err(db_error)?;
        let ids: Vec<String> = schools.iter().map(|s| s.0.clone()).collect();
        let linked: Vec<(&str, Option<&str>)> = schools
            .iter()
            .map(|s| (s.0.as_str(), s.5.as_deref()))
            .collect();
        let aliases = async {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            sqlx::query_as::<_, (String, String)>(
                r#"select "schoolId", alias from "SchoolAlias" where "schoolId" = any($1) order by "schoolId", alias"#,
            )
            .bind(&ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)
        };
        // At most 4 places of the pool at once: the read of the jobs takes up to 3 by itself.
        let (aliases, votes, reviews, mut pay) = tokio::try_join!(
            aliases,
            self.eligible_votes(&ids),
            self.published_review_counts(&ids),
            self.pay_reports(&ids),
        )?;
        let (jobs, awards) =
            tokio::try_join!(self.jobs_by_school(&linked), school_awards(self.db, &ids))?;
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        for (school_id, alias) in aliases {
            names.entry(school_id).or_default().push(alias);
        }
        let mut rows: Vec<SchoolListRow> = schools
            .into_iter()
            .map(|(id, slug, name, kind, districts, _)| {
                let count = votes.get(&id).copied().unwrap_or_default();
                SchoolListRow {
                    aliases: names.remove(&id).unwrap_or_default(),
                    logo: self.rules.school_logo(&slug),
                    up: count.up,
                    down: count.down,
                    reviews: reviews.get(&id).copied().unwrap_or(0),
                    jobs: jobs.get(&id).map_or(0, |list| count_of(list.len())),
                    pay: pay.remove(&id).unwrap_or_default(),
                    award: awards.get(&id).and_then(|list| list.first().copied()),
                    districts: districts.unwrap_or_default(),
                    id,
                    slug,
                    name,
                    kind,
                }
            })
            .collect();
        rows.sort_by(|a, b| self.rules.compare_schools(sort, &a.rank(), &b.rank()));
        Ok(rows)
    }

    /// # Errors
    /// As [`SchoolReads::list_schools`].
    pub async fn list_all_schools(&self) -> Result<Vec<SchoolListRow>, Error> {
        self.list_schools(SchoolSort::Top).await
    }

    async fn eligible_review_votes(
        &self,
        review_ids: &[String],
        school_id: &str,
    ) -> Result<IndexMap<String, UpDown>, Error> {
        if review_ids.is_empty() {
            return Ok(IndexMap::new());
        }
        // An author's own helpful vote never counts.
        let sql = format!(
            r#"select v."reviewId", v."profileId", v.value from "SchoolReviewVote" v
 join "SchoolReview" r on r.id = v."reviewId" join "Profile" p on p.id = v."profileId" join "School" s on s.id = $3
 where v."reviewId" = any($2) and v."profileId" <> r."profileId" and {} order by v."reviewId", v."profileId""#,
            self.switches.voter()
        );
        let rows = sqlx::query_as::<_, (String, Uuid, i32)>(AssertSqlSafe(sql))
            .bind(self.switches.days())
            .bind(review_ids)
            .bind(school_id)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        let rows = rows
            .into_iter()
            .map(|(key, profile_id, value)| VoteRow {
                key,
                profile_id,
                value,
            })
            .collect();
        self.tally(rows).await
    }

    /// The first 24 job cards of a school's page.
    async fn job_cards<C>(
        &self,
        ids: &[String],
        card_of: impl Fn(&CardRow, DbTime) -> Result<C, BadImages>,
    ) -> Result<Vec<JobCard<C>>, Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let scope = self.scoped().await?;
        let (only, never) = seller_lists(&scope);
        let sql = format!(
            r#"select {CARD_COLUMNS} from {LISTING_FROM} where l.id = any($1)
 and ($2::text[] is null or l."sellerId" = any($2)) and ($3::text[] is null or l."sellerId" <> all($3))
 and ($4::text is null or l."categoryId" <> $4)
 order by l."postedAt" desc, l.id"#
        );
        let rows: Vec<CardRow> = sqlx::query_as(AssertSqlSafe(sql))
            .bind(ids)
            .bind(only)
            .bind(never)
            .bind(scope.category_not.as_deref())
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        let now = DbTime::now();
        rows.iter()
            .map(|row| {
                let card = card_of(row, now).map_err(|error| Error::Other(error.to_string()))?;
                let employer = match employer_of(row.attributes.as_deref()) {
                    Some(Value::String(employer)) => Some(employer),
                    _ => None,
                };
                Ok(JobCard { card, employer })
            })
            .collect()
    }

    /// The page of one active school; `None` when there is none. The caller has checked the shape of the slug.
    ///
    /// # Errors
    /// As [`SchoolReads::list_schools`], and a job whose pictures are no list.
    pub async fn school_page(&self, slug: &str) -> Result<Option<SchoolPage>, Error> {
        self.school_page_with(slug, serialize_listing_card).await
    }

    /// The page, with the job cards made by `card_of`.
    async fn school_page_with<C>(
        &self,
        slug: &str,
        card_of: impl Fn(&CardRow, DbTime) -> Result<C, BadImages>,
    ) -> Result<Option<SchoolPage<C>>, Error> {
        let found = sqlx::query(
            r#"select id, slug, name, kind, website, districts, curricula, summary, "summaryVi", "sellerId", "updatedAt"
 from "School" where slug = $1 and status = 'active' limit 1"#,
        )
        .bind(slug)
        .fetch_optional(self.db)
        .await
        .map_err(db_error)?;
        let Some(found) = found else {
            return Ok(None);
        };
        let school = self.school_head(&found).map_err(db_error)?;
        let ids = [school.id.clone()];
        let visible: Vec<String> = self
            .visible_reviews(&ids)
            .await?
            .into_iter()
            .map(|r| r.id)
            .collect();
        let linked = [(school.id.as_str(), school.seller_id.as_deref())];
        let reviews = async {
            sqlx::query(
                r#"select id, current, tenure, role, employment, "leftYear", "showLeftYear", district, pros, cons, advice,
 "goodTags", "badTags", "replyText", "replyAt", "submittedAt" from "SchoolReview" where id = any($1)
 order by "submittedAt" desc, id limit 200"#,
            )
            .bind(&visible)
            .fetch_all(self.db)
            .await
            .map_err(db_error)
        };
        // At most 4 places of the pool at once, as in `list_schools`.
        let (votes, mut pay, rows, mut awards) = tokio::try_join!(
            self.eligible_votes(&ids),
            self.pay_reports(&ids),
            reviews,
            school_awards(self.db, &ids),
        )?;
        let mut job_ids = self.jobs_by_school(&linked).await?;
        let mut reviews = rows
            .iter()
            .map(|row| self.public_review(row))
            .collect::<sqlx::Result<Vec<_>>>()
            .map_err(db_error)?;
        let review_ids: Vec<String> = reviews.iter().map(|r| r.id.clone()).collect();
        let helpful = self.eligible_review_votes(&review_ids, &school.id).await?;
        for review in &mut reviews {
            let count = helpful.get(&review.id).copied().unwrap_or_default();
            (review.up, review.down) = (count.up, count.down);
        }
        let job_ids: Vec<String> = job_ids
            .remove(&school.id)
            .unwrap_or_default()
            .into_iter()
            .take(24)
            .map(|job| job.id)
            .collect();
        let jobs = self.job_cards(&job_ids, card_of).await?;
        let count = votes.get(&school.id).copied().unwrap_or_default();
        Ok(Some(SchoolPage {
            up: count.up,
            down: count.down,
            pay: pay.remove(&school.id).unwrap_or_default(),
            good_tags: tag_counts(reviews.iter().map(|r| &r.good_tags)),
            bad_tags: tag_counts(reviews.iter().map(|r| &r.bad_tags)),
            reviews,
            jobs,
            awards: awards.remove(&school.id).unwrap_or_default(),
            school,
        }))
    }

    fn school_head(&self, row: &sqlx::postgres::PgRow) -> sqlx::Result<SchoolHead> {
        let slug: String = row.try_get("slug")?;
        Ok(SchoolHead {
            id: row.try_get("id")?,
            logo: self.rules.school_logo(&slug),
            slug,
            name: row.try_get("name")?,
            kind: row.try_get("kind")?,
            website: row.try_get("website")?,
            districts: list(row, "districts")?,
            curricula: list(row, "curricula")?,
            summary: row.try_get("summary")?,
            summary_vi: row.try_get("summaryVi")?,
            seller_id: row.try_get("sellerId")?,
            updated_at: row.try_get("updatedAt")?,
        })
    }

    fn public_review(&self, row: &sqlx::postgres::PgRow) -> sqlx::Result<PublicReview> {
        let show_left_year: bool = row.try_get("showLeftYear")?;
        let left_year: Option<i32> = row.try_get("leftYear")?;
        let submitted_at: DbTime = row.try_get("submittedAt")?;
        let mut good_tags = list(row, "goodTags")?;
        good_tags.retain(|tag| self.rules.is_good_tag(tag));
        let mut bad_tags = list(row, "badTags")?;
        bad_tags.retain(|tag| self.rules.is_bad_tag(tag));
        Ok(PublicReview {
            id: row.try_get("id")?,
            current: row.try_get("current")?,
            tenure: row.try_get("tenure")?,
            role: row.try_get("role")?,
            employment: row.try_get("employment")?,
            // ⛔ A hidden year never leaves the server.
            left_year: left_year.filter(|_| show_left_year),
            show_left_year,
            district: row.try_get("district")?,
            pros: row.try_get("pros")?,
            cons: row.try_get("cons")?,
            advice: row.try_get("advice")?,
            good_tags,
            bad_tags,
            reply_text: row.try_get("replyText")?,
            reply_at: row.try_get("replyAt")?,
            submitted_at,
            up: 0,
            down: 0,
            created_at: submitted_at,
        })
    }

    /// The school pages that answer index, by slug, dated by the newest review approval or job they list.
    ///
    /// # Errors
    /// As [`SchoolReads::list_schools`].
    pub async fn schools_for_sitemap(&self) -> Result<Vec<SitemapSchool>, Error> {
        let schools: Vec<(String, String, Option<String>)> = sqlx::query_as(
            r#"select id, slug, "sellerId" from "School" where status = 'active' order by slug, id"#,
        )
        .fetch_all(self.db)
        .await
        .map_err(db_error)?;
        let ids: Vec<String> = schools.iter().map(|s| s.0.clone()).collect();
        let linked: Vec<(&str, Option<&str>)> = schools
            .iter()
            .map(|s| (s.0.as_str(), s.2.as_deref()))
            .collect();
        let (reviews, jobs) =
            tokio::try_join!(self.review_facts(&ids), self.jobs_by_school(&linked))?;
        let reviewed: HashMap<String, (i64, Option<DbTime>)> = reviews
            .into_iter()
            .map(|(school, count, newest)| (school, (count, newest)))
            .collect();
        Ok(schools
            .into_iter()
            .filter_map(|(id, slug, _)| {
                let (count, lastmod) = reviewed.get(&id).copied().unwrap_or_default();
                let listed = jobs.get(&id).map(Vec::as_slice).unwrap_or_default();
                if !self
                    .rules
                    .school_page_indexable(count, count_of(listed.len()))
                {
                    return None;
                }
                let lastmod = listed
                    .iter()
                    .fold(lastmod, |newest, job| newest.max(Some(job.posted_at)));
                Some(SitemapSchool { slug, lastmod })
            })
            .collect())
    }

    /// Helpful-vote counts of the public reviews among the first 400 ids.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn live_review_counts(
        &self,
        review_ids: &[String],
    ) -> Result<IndexMap<String, UpDown>, Error> {
        let ids = unique(review_ids, 400);
        if ids.is_empty() {
            return Ok(IndexMap::new());
        }
        if self.switches == Switches::SITE {
            return vote_counts(self.db, REVIEW_VOTES, &ids).await;
        }
        let sql = format!(
            r#"select v."reviewId", v."profileId", v.value from "SchoolReviewVote" v
 join "SchoolReview" r on r.id = v."reviewId" join "School" s on s.id = r."schoolId" join "Profile" p on p.id = v."profileId"
 where v."reviewId" = any($2) and r.status = 'published' and s.status = 'active' and v."profileId" <> r."profileId"
 and {} order by v."reviewId", v."profileId""#,
            self.switches.voter()
        );
        let rows = self.vote_rows(sql, &ids).await?;
        let counted = self.tally(rows).await?;
        // Zeros only for public reviews: any other id gets nothing back.
        let sql = format!(
            r#"select r.id from "SchoolReview" r join "Profile" p on p.id = r."profileId" join "School" s on s.id = r."schoolId"
 where r.id = any($2) and r.status = 'published' and s.status = 'active' and {} order by r.id"#,
            self.switches.author()
        );
        let published: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(self.switches.days())
            .bind(&ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        Ok(published
            .into_iter()
            .map(|id| {
                let count = counted.get(&id).copied().unwrap_or_default();
                (id, count)
            })
            .collect())
    }

    /// Counts of the first 400 schools asked, the caller's own votes, and whether the caller is a verified person.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn live_state(
        &self,
        school_ids: &[String],
        me: Option<Own>,
    ) -> Result<LiveState, Error> {
        let ids = unique(school_ids, 400);
        let mine = async {
            let Some(me) = me else {
                return Ok(Vec::new());
            };
            sqlx::query_as::<_, (String, i32)>(
                "SELECT id, value FROM public.own_school_votes($1, $2, $3)",
            )
            .bind(me.id)
            .bind(me.session)
            .bind(&ids)
            .fetch_all(self.db)
            .await
            .map_err(db_error)
        };
        // The memo, not the fresh read of `is_counted_voter`: this runs on every page view.
        let verified = async {
            let Some(profile) = me.map(|me| me.id) else {
                return Ok(None);
            };
            let counted = self.counted_voters(&[profile]).await?;
            Ok(Some(counted.is_none_or(|c| c.contains(&profile))))
        };
        let (votes, mine, verified) = tokio::try_join!(self.eligible_votes(&ids), mine, verified)?;
        Ok(LiveState {
            counts: ids
                .into_iter()
                .map(|id| {
                    let count = votes.get(&id).copied().unwrap_or_default();
                    (id, count)
                })
                .collect(),
            mine: mine.into_iter().collect(),
            verified,
        })
    }

    /// Does this account's vote count? Read fresh: someone who has just verified must not be told to verify.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn is_counted_voter(&self, profile_id: Uuid) -> Result<bool, Error> {
        if !self.switches.votes_need_identity {
            return Ok(true);
        }
        let ok = verified_profile_ids(self.db, &[profile_id], DbTime::now(), None)
            .await?
            .contains(&profile_id);
        memo().insert(profile_id, (ok, Instant::now() + VERIFIED_MEMO_TTL));
        Ok(ok)
    }

    /// The review queue's first `limit` ids, those that can be approved first, oldest first within each.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn queued_review_ids(&self, limit: i64) -> Result<Vec<String>, Error> {
        let sql = format!(
            r#"select r.id from "SchoolReview" r
 left join "SchoolEmployment" e on e."profileId" = r."profileId" and e."schoolId" = r."schoolId"
 where {} order by (e.status is not distinct from 'verified') desc, r."updatedAt" asc, r.id limit $1"#,
            self.switches.queued()
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(limit)
            .fetch_all(self.db)
            .await
            .map_err(db_error)
    }

    /// Queued reviews submitted inside `[start, end)`.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn queued_review_count_in(&self, start: DbTime, end: DbTime) -> Result<i32, Error> {
        let sql = format!(
            r#"select count(*)::int from "SchoolReview" r where {} and r."submittedAt" >= $1 and r."submittedAt" < $2"#,
            self.switches.queued()
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(start)
            .bind(end)
            .fetch_one(self.db)
            .await
            .map_err(db_error)
    }

    /// # Errors
    /// A query that failed.
    pub async fn queued_review_count(&self) -> Result<i32, Error> {
        let sql = format!(
            r#"select count(*)::int from "SchoolReview" r where {}"#,
            self.switches.queued()
        );
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(self.db)
            .await
            .map_err(db_error)
    }

    /// Each account's last vote on each school inside `[start, end)`. The account was old enough at `as_of`
    /// (by default `end`) and is in good standing now. Who is a verified person the caller decides.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn award_votes(
        &self,
        start: DbTime,
        end: DbTime,
        as_of: Option<DbTime>,
    ) -> Result<Vec<AwardVote>, Error> {
        let as_of = as_of.unwrap_or(end);
        let age = self.switches.eligible_account_age_days * 86_400_000;
        let cutoff = DbTime::from_millis(as_of.millis() - age).unwrap_or(as_of);
        let sql = format!(
            r#"select distinct on (e."profileId", e."schoolId") e."schoolId", e."profileId", e.value
 from "SchoolVoteEvent" e join "School" s on s.id = e."schoolId" join "Profile" p on p.id = e."profileId"
 where e.at >= $1 and e.at < $2 and s.status = 'active' and p."createdAt" <= $3 and {}{}
 order by e."profileId", e."schoolId", e.at desc, e.id desc"#,
            self.switches.standing(),
            Switches::identity_filter(self.switches.votes_need_identity)
        );
        let rows = sqlx::query_as::<_, (String, Uuid, i32)>(AssertSqlSafe(sql))
            .bind(start)
            .bind(end)
            .bind(cutoff)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        Ok(rows
            .into_iter()
            .map(|(school_id, profile_id, value)| AwardVote {
                school_id,
                profile_id,
                value,
            })
            .collect())
    }

    /// The school and author of each public review submitted inside `[start, end)`.
    ///
    /// # Errors
    /// A query that failed.
    pub async fn award_reviews(
        &self,
        start: DbTime,
        end: DbTime,
    ) -> Result<Vec<AwardReview>, Error> {
        let sql = format!(
            r#"select distinct r."schoolId", r."profileId" from "SchoolReview" r
 join "Profile" p on p.id = r."profileId" join "School" s on s.id = r."schoolId"
 where r.status = 'published' and s.status = 'active' and r."submittedAt" >= $2 and r."submittedAt" < $3 and {}{}
 order by r."schoolId", r."profileId""#,
            self.switches.author(),
            Switches::identity_filter(self.switches.reviews_need_proof)
        );
        let rows = sqlx::query_as::<_, (String, Uuid)>(AssertSqlSafe(sql))
            .bind(self.switches.days())
            .bind(start)
            .bind(end)
            .fetch_all(self.db)
            .await
            .map_err(db_error)?;
        Ok(rows
            .into_iter()
            .map(|(school_id, profile_id)| AwardReview {
                school_id,
                profile_id,
            })
            .collect())
    }
}

/// Has this account a teacher profile, of any status?
///
/// # Errors
/// A query that failed.
pub async fn has_teacher_profile(db: &Db, profile_id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT public.has_teacher_profile($1)")
        .bind(profile_id)
        .fetch_one(db)
        .await
        .map_err(db_error)
}

/// The account's own helpful votes on the first 400 ids.
///
/// # Errors
/// A query that failed.
pub async fn my_review_votes(
    db: &Db,
    review_ids: &[String],
    me: Own,
) -> Result<IndexMap<String, i32>, Error> {
    let asked = review_ids.get(..400).unwrap_or(review_ids);
    let rows: Vec<(String, i32)> =
        sqlx::query_as("SELECT id, value FROM public.own_review_votes($1, $2, $3)")
            .bind(me.id)
            .bind(me.session)
            .bind(asked)
            .fetch_all(db)
            .await
            .map_err(db_error)?;
    Ok(rows.into_iter().collect())
}

/// Each school's Teachers' Choice places, newest year first.
///
/// # Errors
/// A query that failed, other than for a table that is not there yet: a badge is decoration.
pub async fn school_awards(
    db: &Db,
    school_ids: &[String],
) -> Result<HashMap<String, Vec<YearRank>>, Error> {
    let mut out: HashMap<String, Vec<YearRank>> = HashMap::new();
    if school_ids.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query_as::<_, (String, i32, i32)>(
        r#"select "schoolId", year, rank from "SchoolAward" where "schoolId" = any($1) order by year desc, rank asc, id"#,
    )
    .bind(school_ids)
    .fetch_all(db)
    .await
    .map_err(DbError::from);
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => return Ok(out),
        Err(error) => return Err(error.into()),
    };
    for (school_id, year, rank) in rows {
        out.entry(school_id)
            .or_default()
            .push(YearRank { year, rank });
    }
    Ok(out)
}

/// The closed years that have a place, for the sitemap.
///
/// # Errors
/// A query that failed.
pub async fn award_years_for_sitemap(db: &Db) -> Result<Vec<AwardYear>, Error> {
    let years = sqlx::query_as::<_, (i32, DbTime)>(
        r#"select year, "finalisedAt" from "SchoolAwardYear" order by year"#,
    )
    .fetch_all(db);
    let placed =
        sqlx::query_scalar::<_, i32>(r#"select distinct year from "SchoolAward""#).fetch_all(db);
    let (years, placed) = tokio::try_join!(years, placed).map_err(db_error)?;
    let placed: HashSet<i32> = placed.into_iter().collect();
    Ok(years
        .into_iter()
        .filter(|(year, _)| placed.contains(year))
        .map(|(year, lastmod)| AwardYear { year, lastmod })
        .collect())
}

/// The school a job ad belongs to: its own linked shop, else the exact employer name in Ho Chi Minh City.
/// ⛔ Never fails: it runs inside the listing page, so a slow or missing table costs the link, not the page.
pub async fn school_for_job(
    db: &Db,
    employer: Option<&Value>,
    seller_id: &str,
    city: Option<&str>,
) -> Option<SchoolRef> {
    school_for_job_with(db, &Live, employer, seller_id, city)
        .await
        .ok()
        .flatten()
}

async fn school_for_job_with(
    db: &Db,
    rules: &dyn Rules,
    employer: Option<&Value>,
    seller_id: &str,
    city: Option<&str>,
) -> sqlx::Result<Option<SchoolRef>> {
    // The shop first, before the alias read, so that a failed alias read never costs a school its own job.
    let own: Option<(String, String)> = sqlx::query_as(
        r#"select slug, name from "School" where "sellerId" = $1 and status = 'active' limit 1"#,
    )
    .bind(seller_id)
    .fetch_optional(db)
    .await?;
    if let Some((slug, name)) = own {
        return Ok(Some(SchoolRef { slug, name }));
    }
    let key = employer
        .and_then(Value::as_str)
        .map(|name| rules.norm_employer(name))
        .unwrap_or_default();
    let place = JobPlace {
        city: city.map(str::to_owned),
    };
    if key.is_empty() || rules.is_generic_employer(&key) || !rules.in_hcmc(&place) {
        return Ok(None);
    }
    let named: Option<(String, String, String, String)> = sqlx::query_as(
        r#"select s.id, s.slug, s.name, s.status from "SchoolAlias" a join "School" s on s.id = a."schoolId" where a.alias = $1"#,
    )
    .bind(&key)
    .fetch_optional(db)
    .await?;
    let Some((id, slug, name, _)) = named.filter(|(_, _, _, status)| status == "active") else {
        return Ok(None);
    };
    // The rest of the same rule as `jobs_by_school`.
    let mut job = Map::new();
    if let Some(employer) = employer {
        job.insert("employer".to_owned(), employer.clone());
    }
    job.insert("sellerId".to_owned(), Value::from(seller_id));
    if let Some(city) = place.city {
        job.insert("city".to_owned(), Value::from(city));
    }
    let by_alias = object(std::iter::once((key, id.clone())));
    let hit = rules.job_school_id(&Value::Object(job), &Value::Object(Map::new()), &by_alias);
    Ok((hit == Some(id)).then_some(SchoolRef { slug, name }))
}

/// A `Map` of texts as the job matching takes it.
fn object(pairs: impl Iterator<Item = (String, String)>) -> Value {
    Value::Object(pairs.map(|(k, v)| (k, Value::from(v))).collect())
}

/// `safeParse(attributes, {})?.employer`.
fn employer_of(attributes: Option<&str>) -> Option<Value> {
    safe_parse(attributes)?.get_mut("employer").map(Value::take)
}

/// The scope's `sellerId: { in, notIn }`.
fn seller_lists(scope: &ListingScope) -> (Option<&[String]>, Option<&[String]>) {
    let seller = scope.seller.as_ref();
    (
        seller.and_then(|s| s.r#in.as_deref()),
        seller.and_then(|s| s.not_in.as_deref()),
    )
}

/// A `text[]` column; Prisma reads NULL as an empty list.
fn list(row: &sqlx::postgres::PgRow, column: &str) -> sqlx::Result<Vec<String>> {
    Ok(row
        .try_get::<Option<Vec<String>>, _>(column)?
        .unwrap_or_default())
}

fn count_of(len: usize) -> i64 {
    i64::try_from(len).unwrap_or(i64::MAX)
}

/// How often each tag comes, most first; ties in the order first seen.
fn tag_counts<'t>(reviews: impl Iterator<Item = &'t Vec<String>>) -> Vec<(String, i64)> {
    let mut counts: IndexMap<&str, i64> = IndexMap::new();
    for tag in reviews.flatten() {
        *counts.entry(tag).or_insert(0) += 1;
    }
    let mut out: Vec<(String, i64)> = counts.into_iter().map(|(t, n)| (t.to_owned(), n)).collect();
    out.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    out
}

#[cfg(test)]
#[path = "queries_tests.rs"]
mod tests;
