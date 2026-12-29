#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck, sqlx::Connection, sqlx::PgConnection};

/// What the other units answered in TypeScript for one world; a question it did not ask there fails the test.
struct Table {
    rules: Value,
    lists: Value,
}

impl Table {
    fn of(&self, table: &str, key: &str) -> &Value {
        self.rules[table]
            .get(key)
            .unwrap_or_else(|| panic!("TypeScript never asked {table} {key}"))
    }

    fn matched(job: &Value, by_seller: &Value, by_alias: &Value) -> String {
        let entries = |map: &Value| {
            let mut all: Vec<(String, Value)> =
                map.as_object().unwrap().clone().into_iter().collect();
            all.sort_by(|a, b| a.0.cmp(&b.0));
            json!(all)
        };
        json!([
            job["employer"],
            job["sellerId"],
            job["city"],
            entries(by_seller),
            entries(by_alias)
        ])
        .to_string()
    }
}

impl Rules for Table {
    fn norm_employer(&self, name: &str) -> String {
        self.of("norm", name).as_str().unwrap().to_owned()
    }
    fn is_generic_employer(&self, normalised: &str) -> bool {
        self.of("generic", normalised).as_bool().unwrap()
    }
    fn compare_schools(&self, sort: SchoolSort, a: &RankRow<'_>, b: &RankRow<'_>) -> Ordering {
        let sort = format!("{sort:?}").to_lowercase();
        let order = self.lists[&sort].as_array().unwrap();
        let at = |name: &str| order.iter().position(|row| row["name"] == name);
        at(a.name).cmp(&at(b.name))
    }
    fn summarise_pay(&self, reports: &[PayReport], _now: DbTime) -> Vec<PaySummary> {
        let mut keys: Vec<String> = reports
            .iter()
            .map(|r| {
                let period = format!("{:?}", r.pay_period).to_lowercase();
                format!("{}|{}|{period}|{}", r.profile_id, r.pay_vnd, r.created_at)
            })
            .collect();
        keys.sort();
        let answer = self.of("pay", &keys.join(";")).as_array().unwrap();
        answer
            .iter()
            .map(|s| {
                let period = if s["period"] == "hour" {
                    PayPeriod::Hour
                } else {
                    PayPeriod::Month
                };
                if s["shown"] == true {
                    PaySummary::Shown {
                        period,
                        lo: s["lo"].as_i64().unwrap(),
                        hi: s["hi"].as_i64().unwrap(),
                    }
                } else {
                    PaySummary::Hidden { period, n: 0 }
                }
            })
            .collect()
    }
    fn job_school_id(&self, job: &Value, by_seller: &Value, by_alias: &Value) -> Option<String> {
        let key = Self::matched(job, by_seller, by_alias);
        self.of("job", &key).as_str().map(str::to_owned)
    }
    fn job_school_ids(&self, job: &Value, by_seller: &Value, by_alias: &Value) -> Vec<String> {
        let key = Self::matched(job, by_seller, by_alias);
        serde_json::from_value(self.of("jobs", &key).clone()).unwrap()
    }
    fn in_hcmc(&self, place: &JobPlace) -> bool {
        self.of("hcmc", place.city.as_deref().unwrap_or_default())
            .as_bool()
            .unwrap()
    }
    fn school_logo(&self, slug: &str) -> Option<String> {
        self.rules["logo"][slug].as_str().map(str::to_owned)
    }
    fn school_page_indexable(&self, reviews: i64, jobs: i64) -> bool {
        reviews > 0 || jobs > 0
    }
    fn is_good_tag(&self, tag: &str) -> bool {
        [
            "pays_on_time",
            "supportive_management",
            "materials_provided",
            "fair_hours",
            "paid_prep",
            "work_permit_help",
            "good_students",
            "training",
        ]
        .contains(&tag)
    }
    fn is_bad_tag(&self, tag: &str) -> bool {
        [
            "late_pay",
            "unpaid_prep",
            "last_minute_changes",
            "contract_issues",
            "high_workload",
            "poor_management",
            "pay_deductions",
            "no_work_permit_help",
        ]
        .contains(&tag)
    }
}

/// Every number as a float (JavaScript has one kind), and aliases in one order.
fn normal(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => Value::Array(items.into_iter().map(normal).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let mut value = normal(value);
                    if key == "aliases"
                        && let Value::Array(names) = &mut value
                    {
                        names.sort_by_key(Value::to_string);
                    }
                    (key, value)
                })
                .collect(),
        ),
        other => other,
    }
}

fn as_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

#[track_caller]
fn same<T: Serialize>(what: &str, rust: &T, typescript: &Value) {
    assert_eq!(normal(as_json(rust)), normal(typescript.clone()), "{what}");
}

/// The order of two lists that TypeScript leaves to Postgres.
fn any_order(value: &Value) -> Value {
    let mut items = value.as_array().unwrap().clone();
    items.sort_by_key(Value::to_string);
    Value::Array(items)
}

fn time(text: &str) -> DbTime {
    let format = &time::format_description::well_known::Rfc3339;
    DbTime::from(time::OffsetDateTime::parse(text, format).unwrap())
}

fn texts(value: &Value) -> Vec<String> {
    serde_json::from_value(value.clone()).unwrap()
}

async fn load(admin: &mut PgConnection, rows: &str) {
    let clear = r#"TRUNCATE "Profile","Seller","School","SchoolAlias","SchoolReview","SchoolVote","SchoolReviewVote",
"SchoolVoteEvent","SchoolEmployment","SchoolAward","SchoolAwardYear","TeacherProfile","identity_verifications","Listing","Category" CASCADE"#;
    sqlx::raw_sql(clear).execute(&mut *admin).await.unwrap();
    for line in rows.lines() {
        let statement: String = serde_json::from_str(line).unwrap();
        sqlx::raw_sql(AssertSqlSafe(statement))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

fn scope_of(db: &Db, desk: &str) -> EditionScope {
    let config = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some(desk.to_owned()),
        _ => None,
    })
    .unwrap();
    EditionScope::new(db.clone(), &config)
}

async fn world(db: &Db, admin: &mut PgConnection, switches: Switches, rows: &str, answers: &str) {
    load(admin, rows).await;
    forget_counted_voters();
    let want: Value = serde_json::from_str(answers).unwrap();
    let table = Table {
        rules: want["rules"].clone(),
        lists: want["lists"].clone(),
    };
    let scope = scope_of(db, "desk@x.test");
    let reads = SchoolReads::with(db, &scope, &table, switches);
    let w = &want["w"];

    for sort in [
        SchoolSort::Top,
        SchoolSort::Net,
        SchoolSort::Reviews,
        SchoolSort::Hiring,
        SchoolSort::Name,
    ] {
        let name = format!("{sort:?}").to_lowercase();
        let rows = reads.list_schools(sort).await.unwrap();
        same(
            &format!("world {w} list {name}"),
            &rows,
            &want["lists"][&name],
        );
    }
    for (slug, page) in want["pages"].as_object().unwrap() {
        // The card's own fields are `serialize_listing_card`'s; here only which jobs, in which order.
        let got = reads
            .school_page_with(slug, |row, _| Ok(json!({ "id": row.id })))
            .await
            .unwrap();
        let mut page = page.clone();
        if let Some(jobs) = page.get_mut("jobs").and_then(Value::as_array_mut) {
            for job in jobs {
                job["card"] = json!({ "id": job["card"]["id"] });
            }
        }
        same(&format!("world {w} page {slug}"), &got, &page);
    }
    let sitemap = reads.schools_for_sitemap().await.unwrap();
    same("sitemap", &sitemap, &want["sitemap"]);

    let review_ids = texts(&want["reviewIds"]);
    let live = reads.live_review_counts(&review_ids).await.unwrap();
    same("live reviews", &live, &want["liveReviews"]);
    let none = reads.live_review_counts(&[]).await.unwrap();
    same("no live reviews", &none, &want["liveReviewsNone"]);

    let school_ids = texts(&want["schoolIds"]);
    for (profile, state) in want["live"].as_object().unwrap() {
        let profile = match Uuid::parse_str(profile) {
            Ok(id) => Some(signed_in(admin, id).await),
            Err(_) => None,
        };
        let got = reads.live_state(&school_ids, profile).await.unwrap();
        same(&format!("world {w} state {profile:?}"), &got, state);
    }
    for (profile, mine) in want["mine"].as_object().unwrap() {
        let id = Uuid::parse_str(profile).unwrap();
        let got = my_review_votes(db, &review_ids, signed_in(admin, id).await)
            .await
            .unwrap();
        same("my votes", &got, mine);
        let teacher = has_teacher_profile(db, id).await.unwrap();
        same("teacher", &teacher, &want["teacher"][profile]);
        let counted = reads.is_counted_voter(id).await.unwrap();
        same("counted", &counted, &want["counted"][profile]);
    }

    let queue = [
        reads.queued_review_ids(100).await.unwrap(),
        reads.queued_review_ids(2).await.unwrap(),
    ];
    same("queue", &queue, &want["queue"]);
    let count = reads.queued_review_count().await.unwrap();
    same("queue count", &count, &want["queueCount"]);
    let (year_start, year_end) = (
        time("2025-12-31T17:00:00.000Z"),
        time("2026-12-31T17:00:00.000Z"),
    );
    // The third and ninth review's times of the generator.
    let nth = |i: i64| DbTime::from_millis(1_767_225_600_000 + i * 25_201_001).unwrap();
    let within = [
        reads
            .queued_review_count_in(year_start, year_end)
            .await
            .unwrap(),
        reads.queued_review_count_in(nth(3), nth(9)).await.unwrap(),
    ];
    same("queue count in", &within, &want["queueIn"]);

    let votes = reads.award_votes(year_start, year_end, None).await.unwrap();
    assert_eq!(
        any_order(&normal(as_json(&votes))),
        any_order(&normal(want["awardVotes"].clone()))
    );
    let cutoff = Some(time("2020-03-05T00:00:00.000Z"));
    let votes = reads
        .award_votes(year_start, year_end, cutoff)
        .await
        .unwrap();
    assert_eq!(
        any_order(&normal(as_json(&votes))),
        any_order(&normal(want["awardVotesAsOf"].clone()))
    );
    let reviews = reads.award_reviews(year_start, year_end).await.unwrap();
    assert_eq!(
        any_order(&as_json(&reviews)),
        any_order(&want["awardReviews"])
    );
    let awards = school_awards(db, &school_ids).await.unwrap();
    same("awards", &awards, &want["awards"]);
    let years = award_years_for_sitemap(db).await.unwrap();
    same("award years", &years, &want["awardYears"]);

    for case in want["forJob"].as_array().unwrap() {
        let employer = Some(&case[0]);
        let seller = case[1].as_str().unwrap();
        let got = school_for_job_with(db, &table, employer, seller, case[2].as_str())
            .await
            .unwrap();
        same(&format!("world {w} job {case}"), &got, &case[3]);
    }

    // A desk that resolves to nobody refuses where the jobs are read.
    let lost = scope_of(db, "nobody@x.test");
    let refused = SchoolReads::with(db, &lost, &table, switches);
    // With no school or no `jobs` category no listing is asked for, so no desk either.
    let has_jobs = want["lists"]["top"] != json!([]) && rows.contains("'jobs','i'");
    assert_eq!(
        refused.list_schools(SchoolSort::Name).await.is_err(),
        has_jobs,
        "world {w}"
    );

    // A badge table that is not there costs the badges only.
    let rename = r#"ALTER TABLE "SchoolAward" RENAME TO hidden_award"#;
    sqlx::raw_sql(rename).execute(&mut *admin).await.unwrap();
    let awards = school_awards(db, &school_ids).await;
    let rows = reads.list_schools(SchoolSort::Name).await;
    let saigon = json!("Alpha School");
    let job = school_for_job_with(db, &table, Some(&saigon), "desk", Some("Saigon")).await;
    let back = r#"ALTER TABLE hidden_award RENAME TO "SchoolAward""#;
    sqlx::raw_sql(back).execute(&mut *admin).await.unwrap();
    same(
        "no awards",
        &awards.unwrap(),
        &want["noAwardTable"]["awards"],
    );
    let badges: Vec<Option<YearRank>> = rows.unwrap().iter().map(|r| r.award).collect();
    same("no badges", &badges, &want["noAwardTable"]["rows"]);
    same(
        "job without awards",
        &job.unwrap(),
        &want["noAwardTable"]["job"],
    );
}

macro_rules! worlds {
    ($($name:literal),*) => {
        [$((
            include_str!(concat!("../tests/fixtures/schools-2-", $name, "-rows.jsonl")),
            include_str!(concat!("../tests/fixtures/schools-2-", $name, "-answers.json")),
        )),*]
    };
}

/// The session has the person's own id.
async fn signed_in(admin: &mut PgConnection, id: Uuid) -> Own {
    let sql = "INSERT INTO auth.sessions (id, user_id) VALUES ($1, $1) ON CONFLICT DO NOTHING";
    sqlx::query(sql).bind(id).execute(admin).await.unwrap();
    Own {
        id,
        session: Some(id),
    }
}

/// ⚠️ Both tests change the same tables: run them with `--test-threads=1`.
fn database() -> String {
    let url = std::env::var("ENO_SCHOOLS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reads_answer_as_typescript() {
    let url = database();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("SET session_replication_role = replica")
        .execute(&mut admin)
        .await
        .unwrap();
    for (rows, answers) in worlds!("site-0", "site-1", "site-3", "site-4", "site-5") {
        world(&db, &mut admin, Switches::SITE, rows, answers).await;
    }
    let strict = Switches {
        eligible_account_age_days: 7,
        require_phone: true,
        votes_need_identity: true,
        reviews_need_proof: true,
    };
    for (rows, answers) in worlds!("strict-0", "strict-2", "strict-6") {
        world(&db, &mut admin, strict, rows, answers).await;
    }
}

/// `school_review_facts()` of `scripts/rust-login-reads.sql` and `counts_for_school()` of `scripts/rust-login-teachers.sql` are written for
/// these.
#[test]
fn the_function_of_the_database_knows_the_switches_of_the_site() {
    let site = Switches::SITE;
    assert_eq!(site.eligible_account_age_days, 0);
    assert!(!site.require_phone && !site.reviews_need_proof && !site.votes_need_identity);
}

/// The most statements of `work` that ran at the same moment, each table a view that takes its time.
async fn most_at_once(watch: &mut PgConnection, work: impl Future<Output = ()>) -> i64 {
    let mut most = 0;
    let mut work = std::pin::pin!(work);
    loop {
        let running = sqlx::query_scalar::<_, i64>(
            "select count(*) from pg_stat_activity where datname = current_database() and wait_event = 'PgSleep'",
        )
        .fetch_one(&mut *watch)
        .await
        .unwrap();
        most = most.max(running);
        let pause = std::time::Duration::from_millis(10);
        if tokio::time::timeout(pause, &mut work).await.is_ok() {
            return most;
        }
    }
}

/// Decision 5: a page takes at most 4 places of the pool, the reads inside its reads included.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_page_takes_at_most_four_places() {
    const SLOW: [&str; 6] = [
        "SchoolAlias",
        "SchoolVote",
        "SchoolReview",
        "SchoolAward",
        "Listing",
        "Category",
    ];
    let url = database();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("SET session_replication_role = replica")
        .execute(&mut admin)
        .await
        .unwrap();
    let [(rows, answers)] = worlds!("site-0");
    load(&mut admin, rows).await;
    let want: Value = serde_json::from_str(answers).unwrap();
    let table = Table {
        rules: want["rules"].clone(),
        lists: want["lists"].clone(),
    };
    for name in SLOW {
        let slow = format!(
            r#"ALTER TABLE "{name}" RENAME TO "slow_{name}"; CREATE VIEW "{name}" AS
WITH s AS MATERIALIZED (SELECT pg_sleep(0.2)) SELECT t.* FROM s CROSS JOIN "slow_{name}" t"#
        );
        sqlx::raw_sql(AssertSqlSafe(slow))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let db = Db::open(&config).unwrap();
    let scope = scope_of(&db, "desk@x.test");
    let reads = SchoolReads::with(&db, &scope, &table, Switches::SITE);
    let list = most_at_once(&mut admin, async {
        reads.list_schools(SchoolSort::Name).await.unwrap();
    })
    .await;
    let slug = want["pages"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, page)| !page.is_null())
        .unwrap()
        .0;
    // A new scope: the one above remembers the category of the teachers.
    let scope = scope_of(&db, "desk@x.test");
    let reads = SchoolReads::with(&db, &scope, &table, Switches::SITE);
    let page = most_at_once(&mut admin, async {
        let page = reads.school_page_with(slug, |row, _| Ok(json!({ "id": row.id })));
        assert!(page.await.unwrap().is_some());
    })
    .await;
    let scope = scope_of(&db, "desk@x.test");
    let reads = SchoolReads::with(&db, &scope, &table, Switches::SITE);
    let sitemap = most_at_once(&mut admin, async {
        reads.schools_for_sitemap().await.unwrap();
    })
    .await;
    for name in SLOW {
        let back = format!(r#"DROP VIEW "{name}"; ALTER TABLE "slow_{name}" RENAME TO "{name}""#);
        sqlx::raw_sql(AssertSqlSafe(back))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    // The first reads of both do run together, so the measure sees them.
    assert_eq!((list, page), (4, 4));
    assert!((2..=4).contains(&sitemap), "{sitemap}");
}

#[test]
fn ids_are_taken_once_and_capped() {
    let ids: Vec<String> = ["a", "b", "a", "c"].map(str::to_owned).to_vec();
    assert_eq!(unique(&ids, 400), ["a", "b", "c"]);
    assert_eq!(unique(&ids, 2), ["a", "b"]);
}

#[test]
fn tags_count_most_first_then_first_seen() {
    let reviews = [
        vec!["b".to_owned(), "a".to_owned()],
        vec!["c".to_owned(), "c".to_owned()],
        vec!["a".to_owned()],
    ];
    let counts = tag_counts(reviews.iter());
    let shown: Vec<(&str, i64)> = counts.iter().map(|(t, n)| (t.as_str(), *n)).collect();
    assert_eq!(shown, [("a", 2), ("c", 2), ("b", 1)]);
}

#[test]
fn eligibility_answers_as_typescript() {
    let cases = include_str!("../tests/fixtures/schools-2-eligibility.jsonl");
    let mut n = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let p = &case["p"];
        let facts = WriterFacts {
            account_type: p["accountType"].as_str(),
            enforcement_state: p["enforcementState"].as_str().unwrap(),
            trust_tier: p["trustTier"].as_str().unwrap(),
            created_at: time(p["createdAt"].as_str().unwrap()),
            has_phone: p["phone"].as_str().is_some_and(|phone| !phone.is_empty()),
        };
        let switches = if case["strict"] == true {
            Switches {
                eligible_account_age_days: 7,
                require_phone: true,
                votes_need_identity: true,
                reviews_need_proof: true,
            }
        } else {
            Switches::SITE
        };
        let teacher = case["teacher"].as_bool().unwrap();
        let now = time("2026-12-26T00:00:00.000Z");
        let got = match eligibility(switches, &facts, teacher, now) {
            Ok(c) => json!({"ok": true, "countsNow": c.counts_now, "countsFrom": c.counts_from}),
            Err(code) => json!({"ok": false, "code": code}),
        };
        assert_eq!(got, case["out"], "{line}");
        n += 1;
    }
    assert!(n > 200, "{n}");
}
