//! Expected values are TypeScript's: `w/gap-lib-1/oracle/pure.ts` and `db.ts`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;

use eno_base::edition::{Edition, EditionConfig};
use eno_base::taxonomy::SubcatDef;
use eno_db::{Db, DbConfig, RoleCheck};
use js_compat::json::stringify;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::c_category_load_category::load_category;
use crate::teacher_shelf::{has_photo, home_teacher_shelf, shelf_rows};

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn same<T: serde::Serialize>(got: &T, want: &Value, what: &Value) {
    assert_eq!(
        stringify(got).unwrap(),
        serde_json::to_string(want).unwrap(),
        "{what}"
    );
}

fn counts(v: &Value) -> HashMap<String, i64> {
    serde_json::from_value(v.clone()).unwrap()
}

fn pairs(v: &Value) -> Groups {
    serde_json::from_value(v.clone()).unwrap()
}

fn whole(v: &Value) -> i64 {
    v.as_i64().unwrap()
}

#[test]
fn the_copy_rules_answer_as_type_script() {
    let mut seen = HashMap::<String, usize>::new();
    for c in lines(include_str!("../tests/fixtures/gap-lib-1-copy.jsonl")) {
        let kind = c[0].as_str().unwrap().to_owned();
        match kind.as_str() {
            "tier" => same(&linked_tier(whole(&c[1]), whole(&c[2])), &c[3], &c),
            "named" => assert_eq!(
                named_cities_hold(whole(&c[1]), whole(&c[2]), whole(&c[3]), whole(&c[4])),
                c[5] == true,
                "{c}"
            ),
            "homes" => same(&home_facts(&counts(&c[1])), &c[2], &c),
            "kinds" => same(&rental_kinds(&counts(&c[1])), &c[2], &c),
            "headline" => {
                let kinds: Vec<KindCount> = c[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| KindCount {
                        slug: k["slug"].as_str().unwrap().to_owned(),
                        count: whole(&k["count"]),
                    })
                    .collect();
                same(&headline_for(c[1] == true, c[2] == true, &kinds), &c[4], &c);
            }
            "top" => {
                let defs: Vec<SubcatDef> = c[2]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|d| SubcatDef {
                        slug: d["slug"].as_str().unwrap().to_owned(),
                        name: d["name"].as_str().unwrap().to_owned(),
                        name_vi: d["nameVi"].as_str().unwrap().to_owned(),
                        icon: String::new(),
                        keywords: Vec::new(),
                    })
                    .collect();
                let max = usize::try_from(whole(&c[4])).unwrap();
                let got = pick_top_subcategories(&pairs(&c[1]), &defs, whole(&c[3]), max);
                same(&got, &c[5], &c);
            }
            "subs" => {
                let got: Vec<_> = subcategories_for(c[1].as_str().unwrap())
                    .iter()
                    .map(|s| (&s.slug, &s.name, &s.name_vi))
                    .collect();
                same(&got, &c[2], &c);
            }
            other => panic!("{other}"),
        }
        *seen.entry(kind).or_default() += 1;
    }
    for kind in ["tier", "named", "homes", "kinds", "headline", "top", "subs"] {
        assert!(seen.get(kind).is_some_and(|n| *n > 10), "{kind} {seen:?}");
    }
}

#[test]
fn job_cities_merge_and_order_as_type_script() {
    let (mut names, mut chips) = (0, 0);
    for c in lines(include_str!("../tests/fixtures/gap-lib-1-jobs.jsonl")) {
        if c[0] == "of" {
            let got = c[1].as_str().and_then(job_city_of).map(|p| p.code.clone());
            assert_eq!(got.as_deref(), c[2].as_str(), "{c}");
            names += 1;
        } else {
            let max = usize::try_from(whole(&c[2])).unwrap();
            same(&job_city_chips(&pairs(&c[1]), max), &c[3], &c);
            chips += 1;
        }
    }
    assert!(names > 500 && chips > 20, "{names} {chips}");
}

#[test]
fn the_province_word_is_the_curated_districts_one() {
    assert_eq!(hcmc_province(), "Ho Chi Minh");
    assert_eq!(PROVINCES.len(), 34);
}

#[test]
fn no_query_for_a_lede_of_its_own() {
    assert!(!names_subcategories("rentals", 5));
    assert!(!names_subcategories("jobs", 5));
    assert!(!names_subcategories("electronics", 0));
    assert!(!names_subcategories("electronics", -1));
    assert!(names_subcategories("electronics", 1));
}

/// What the unported pieces answered in TypeScript: `provinceCityAliases`, `mergeDistrictGroups`, `isRentalCitySlug`.
struct Recorded(Vec<Value>);

impl Recorded {
    fn aliases(&self, province: &str) -> Vec<&'static str> {
        let line = self
            .0
            .iter()
            .find(|c| c[0] == "aliases" && c[1] == province)
            .expect("a recorded province");
        let words: Vec<String> = serde_json::from_value(line[2].clone()).unwrap();
        words.into_iter().map(|w| &*w.leak()).collect()
    }

    fn merge(&self, groups: &[(Option<String>, i64)]) -> Vec<DistrictChip> {
        let mut sent = groups.to_vec();
        sent.sort();
        let line = self
            .0
            .iter()
            .filter(|c| c[0] == "merge")
            .find(|c| {
                let mut known = pairs(&c[1]);
                known.sort();
                known == sent
            })
            .unwrap_or_else(|| panic!("TypeScript never merged {sent:?}"));
        serde_json::from_value(line[2].clone()).unwrap()
    }

    fn is_city(&self, slug: &str) -> bool {
        let line = self.0.iter().find(|c| c[0] == "isCity").unwrap();
        line[1].as_array().unwrap().iter().any(|s| s == slug)
    }
}

/// `f64` counts print without `.0` in an answer; the recording's integers compare as text.
async fn replay(db: &Db, scope: &EditionScope, recorded: &Recorded) -> usize {
    let listing = scope.scoped_listing(None, true).await.unwrap();
    let merge = |g: &[(Option<String>, i64)]| recorded.merge(g);
    let is_city = |s: &str| recorded.is_city(s);
    let aliases = |p: &str| recorded.aliases(p);
    let mut checked = 0;
    for c in &recorded.0 {
        let cat = c[1].as_str().unwrap_or_default();
        match c[0].as_str().unwrap() {
            "row" => {
                let got = category_row(db, cat).await.unwrap().map(|r| {
                    json!({"id": r.id, "name": r.name, "nameVi": r.name_vi, "slug": r.slug, "icon": r.icon,
                        "color": r.color, "description": r.description})
                });
                assert_eq!(got.unwrap_or(Value::Null), c[2], "{c}");
            }
            "load" => {
                let got = load_category(db, scope, None, cat).await.unwrap();
                same(&got.map(|(row, live)| (row.id, live)), &c[2], c);
            }
            "chips" => {
                let places = c[2] == true;
                let got = chips_of(db, &listing, cat, places, merge, is_city)
                    .await
                    .unwrap();
                same(&got, &c[3], c);
            }
            "cities" => {
                let got = city_counts(db, &listing, cat, aliases).await.unwrap();
                same(&got, &c[2], c);
            }
            "otherCities" => {
                let got = rental_city_chips(db, scope, None, "r1", cat).await.unwrap();
                same(&got, &c[2], c);
            }
            "jobs" => same(&job_cities(db, scope, None, cat).await.unwrap(), &c[2], c),
            "linked" => assert_eq!(
                linked_count(db, scope, None, cat).await.unwrap(),
                whole(&c[2]),
                "{c}"
            ),
            "facts" => {
                let got = facts(db, &listing, cat, aliases, merge, is_city)
                    .await
                    .unwrap();
                same(&got, &c[2], c);
            }
            "headline" => same(
                &headline(db, &listing, cat, aliases).await.unwrap(),
                &c[2],
                c,
            ),
            "top" => {
                let slug = c[2].as_str().unwrap();
                let got = top_subcategories(db, scope, None, cat, slug, whole(&c[3]))
                    .await
                    .unwrap();
                same(&got, &c[4], c);
            }
            "links" => {
                let got = teacher_links(db, scope, None, cat, whole(&c[2]))
                    .await
                    .unwrap();
                let got: Vec<_> = got.into_iter().map(|l| (l.id, l.title)).collect();
                same(&got, &c[3], c);
            }
            "teaching" => assert_eq!(
                teaching_jobs_count(db, scope, None).await.unwrap(),
                whole(&c[1]),
                "{c}"
            ),
            // The rows and which of them make the shelf; a card's own words are `serialize_listing_card`'s, whose pieces are not ported.
            "shelf" => {
                let teachers = scope.teachers_category_id().await.unwrap().unwrap();
                let got: Vec<_> = shelf_rows(db, &listing, &teachers)
                    .await
                    .unwrap()
                    .into_iter()
                    .filter(|r| has_photo(&serde_json::from_str::<Vec<Value>>(&r.images).unwrap()))
                    .take(6)
                    .map(|r| (r.id, r.title))
                    .collect();
                let want: Vec<_> = c[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|card| (card["id"].clone(), card["title"].clone()))
                    .collect();
                assert_eq!(json!(got), json!(want), "{c}");
            }
            // `all` is the pages crate's; the rest are the recorded pieces.
            _ => continue,
        }
        checked += 1;
    }
    checked
}

async fn seeded() -> Db {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/gap-lib-1-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The two recordings, each with the accounts it lets through.
fn recordings(db: &Db) -> [(EditionScope, Recorded); 2] {
    [
        (
            Vec::new(),
            include_str!("../tests/fixtures/gap-lib-1-db-open.jsonl"),
        ),
        (
            vec!["shop@example.test".to_owned()],
            include_str!("../tests/fixtures/gap-lib-1-db-allow.jsonl"),
        ),
    ]
    .map(|(allowed, text)| {
        let config = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: vec!["desk@example.test".to_owned()],
            allowed_emails: allowed,
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        };
        (
            EditionScope::new(db.clone(), &config),
            Recorded(lines(text)),
        )
    })
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_loader_answers_as_type_script() {
    let db = seeded().await;
    for (scope, recorded) in recordings(&db) {
        let checked = replay(&db, &scope, &recorded).await;
        assert!(checked > 90, "{checked}");
    }
}

/// The public function and every word of its cards.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_whole_shelf_as_type_script() {
    let db = seeded().await;
    for (scope, recorded) in recordings(&db) {
        let want = recorded.0.iter().find(|c| c[0] == "shelf").unwrap();
        let now = eno_db::DbTime::from_millis(1_798_243_200_000).unwrap();
        let got = home_teacher_shelf(&db, &scope, None, now).await.unwrap();
        assert!(!got.is_empty());
        same(&got, &want[1], &want[0]);
    }
}

/// A route can await every loader. Never run: it has to compile.
#[allow(dead_code)]
fn the_loaders_can_be_sent_between_threads(db: &Db, scope: &EditionScope, now: eno_db::DbTime) {
    fn send<T: Send>(_: T) {}
    send(load_category(db, scope, None, ""));
    send(district_chips(db, scope, None, "", true));
    send(rental_city_chips(db, scope, None, "", ""));
    send(job_cities(db, scope, None, ""));
    send(teaching_jobs_count(db, scope, None));
    send(teacher_links(db, scope, None, "", 0));
    send(linked_count(db, scope, None, ""));
    send(rentals_facts(db, scope, None, ""));
    send(rentals_headline(db, scope, None, ""));
    send(top_subcategories(db, scope, None, "", "", 0));
    send(crate::teacher_shelf::home_teacher_shelf(
        db, scope, None, now,
    ));
}
