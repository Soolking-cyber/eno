//! What the TypeScript answered (`oracle/pure.ts`, `oracle/db.ts`) against `draft.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::dm_quota::teachers_2_db::{Tables, recording, tables, uid};
use crate::test_people::own;
use sha2::{Digest, Sha256};

/// The answers that are not empty, as `answered` of the oracle.
fn answered(t: &TeacherInput) -> Value {
    let read = |t: &TeacherInput| -> Value {
        serde_json::from_str(&js_json::stringify(t).unwrap()).unwrap()
    };
    let (mut t, empty) = (read(t), read(&EMPTY_TEACHER));
    t.as_object_mut()
        .unwrap()
        .retain(|key, value| *value != empty[key]);
    t
}

fn cases() -> (i32, Vec<Value>) {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-2-draft.jsonl");
    let mut cases = recording("draft", fixture);
    let year = cases.remove(0)["year"].as_i64().unwrap();
    assert!(cases.len() > 50);
    (i32::try_from(year).unwrap(), cases)
}

/// Cases with a district in words, which ask `canonical_district_slug` and `is_curated` of shared:lib#10. The other recordings have the
/// old field only where the list is not asked.
fn old_districts() -> impl Iterator<Item = Value> {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-2-district.jsonl");
    recording("district", fixture).into_iter()
}

/// The test waits for `is_masked_name` with a name, which is another unit's.
fn resumes(year: i32, cases: impl IntoIterator<Item = Value>, all: bool) -> usize {
    let mut seen = 0;
    for case in cases {
        let t = draft_data_of(&case["raw"]);
        if !all && js_compat::text::utf16_len(&t.full_name) >= 2 {
            continue;
        }
        let saved = step_or_first(case["saved"].as_str());
        let (step, at) = draft_resume_step(&t, saved, year);
        let got = json!({ "step": step_name(step), "index": at.index, "total": at.total });
        assert_eq!(got, case["resume"], "{case}");
        seen += 1;
    }
    seen
}

fn same_draft(case: &Value) {
    let t = draft_data_of(&case["raw"]);
    assert_eq!(answered(&t), case["data"], "{case}");
    assert_eq!(
        json!(draft_refusals_of(&case["raw"])),
        case["off"],
        "{case}"
    );
    assert_eq!(t == EMPTY_TEACHER, case["empty"] == true, "{case}");
    let handoff = encode_handoff(&t);
    let want = case["handoff"].as_str().unwrap();
    if want.starts_with('{') {
        let text = String::from_utf8(base64::decode_lenient(&handoff)).unwrap();
        assert_eq!(text, want);
    } else {
        let digest = Sha256::digest(&handoff);
        let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, want, "{case}");
    }
}

#[test]
fn drafts_as_the_typescript_keeps_them() {
    for case in cases().1 {
        same_draft(&case);
    }
}

#[test]
fn a_draft_without_a_name_opens_where_it_should() {
    let (year, cases) = cases();
    assert!(resumes(year, cases, false) > 10);
}

#[test]
fn a_draft_opens_where_it_should() {
    let (year, cases) = cases();
    assert!(resumes(year, cases, true) > 50);
}

#[test]
fn hand_offs_and_generations_as_the_typescript_reads_them() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-2-handoff.jsonl");
    let mut seen = [0; 3];
    for case in recording("handoff", fixture) {
        if let Some(text) = case["gen"].as_str() {
            assert_eq!(json!(parse_draft_gen(text)), case["out"], "{case}");
            seen[0] += 1;
            continue;
        }
        seen[1 + usize::from(same_handoff(&case))] += 1;
    }
    assert!(seen[0] > 100 && seen[1] > 10 && seen[2] > 30, "{seen:?}");
}

/// Whether it could be read.
fn same_handoff(case: &Value) -> bool {
    let value = match case["text"].as_str() {
        Some(text) => base64::encode_url(text.as_bytes()),
        None => case["value"].as_str().unwrap().to_owned(),
    };
    let got = decode_handoff(&value);
    assert_eq!(json!(got.as_ref().map(answered)), case["out"], "{case}");
    got.is_some()
}

#[test]
fn an_old_district_becomes_the_key_of_the_typescript() {
    let (drafts, handoffs): (Vec<_>, Vec<_>) =
        old_districts().partition(|case| case.get("raw").is_some());
    let mut keys = 0;
    for case in &drafts {
        same_draft(case);
        keys += usize::from(case["data"]["currentDistrictKey"].is_string());
    }
    for case in &handoffs {
        assert!(same_handoff(case));
        keys += usize::from(case["out"]["currentDistrictKey"].is_string());
    }
    assert!(drafts.len() > 50 && handoffs.len() > 50 && keys > 60);
    assert!(resumes(cases().0, drafts, true) > 50);
}

fn recorded() -> Value {
    serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-2-drafts.json"
    ))
    .unwrap()
}

fn word(refusal: DraftRefusal) -> &'static str {
    match refusal {
        DraftRefusal::Stale => "stale",
        DraftRefusal::Gone => "gone",
        DraftRefusal::TeacherExists => "teacher_exists",
        DraftRefusal::TooLarge => "too_large",
        DraftRefusal::BadRequest => "bad_request",
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn saves_and_deletes_as_the_typescript_does_them() {
    let recorded = recorded();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["seed"]).await;
    let mut seen = 0;
    for case in recorded["did"].as_array().unwrap() {
        let (person, x) = (uid(case[1].as_i64().unwrap()), &case[2]);
        let got = if case[0] == "save" {
            match save_teacher_draft(&t.db, own(person), x).await {
                Ok(Ok(saved)) => {
                    let proposed = x["gen"].as_str().and_then(parse_draft_gen);
                    json!(["ok", saved.rev, proposed == Some(saved.r#gen)])
                }
                Ok(Err(refusal)) => json!([word(refusal)]),
                Err(_) => json!(["error"]),
            }
        } else {
            let at: Option<(i32, Uuid)> = serde_json::from_value(x.clone()).unwrap();
            match drop_draft(&mut t, person, at).await {
                Deleted::Deleted => json!(["deleted"]),
                Deleted::Stale => json!(["stale"]),
            }
        };
        assert_eq!(got, case[3], "{case}");
        seen += 1;
    }
    assert!(seen > 40);
    assert_eq!(t.rows(&recorded["DRAFTS"]).await, recorded["draftsLeft"]);

    // A limit cuts an emoji in two, and Postgres takes no half of one (decision 24).
    let bio = format!("{}😀", "y".repeat(1999));
    let body = json!({ "t": { "bio": bio }, "rev": 0 });
    let saved = save_teacher_draft(&t.db, own(uid(7)), &body).await.unwrap();
    assert_eq!(saved.unwrap().rev, 1);
    let kept = read_teacher_draft(&t.db, own(uid(7)))
        .await
        .unwrap()
        .unwrap();
    assert!(kept.t.bio.ends_with("y\u{fffd}"));

    // Two first saves at once, and a save beside a publish.
    let body = json!({ "t": { "bio": "x" }, "rev": 0 });
    let (one, two) = tokio::join!(
        save_teacher_draft(&t.db, own(uid(8)), &body),
        save_teacher_draft(&t.db, own(uid(8)), &body)
    );
    let mut both = [one.unwrap().is_ok(), two.unwrap().is_ok()];
    both.sort_unstable();
    assert_eq!(both, [false, true]);
    sqlx::query("SELECT pg_advisory_lock(hashtext('teacher:' || $1::text))")
        .bind(uid(8))
        .execute(&mut t.admin)
        .await
        .unwrap();
    let wait = std::time::Duration::from_millis(300);
    let save = tokio::time::timeout(wait, save_teacher_draft(&t.db, own(uid(8)), &body));
    assert!(save.await.is_err());
    let delete = tokio::time::timeout(
        wait,
        delete_teacher_draft(&t.db, own(uid(8)), (1, Uuid::nil())),
    );
    assert!(delete.await.is_err());
    t.run("SELECT pg_advisory_unlock_all()").await;
}

/// Without a revision TypeScript takes whatever is there: the account's own cleanups, which are not this unit's any more.
async fn drop_draft(t: &mut Tables, person: Uuid, at: Option<(i32, Uuid)>) -> Deleted {
    let Some(at) = at else {
        sqlx::query(r#"DELETE FROM "TeacherDraft" WHERE "profileId" = $1"#)
            .bind(person)
            .execute(&mut t.admin)
            .await
            .unwrap();
        return Deleted::Deleted;
    };
    delete_teacher_draft(&t.db, own(person), at).await.unwrap()
}

/// `reads`: the lines of `read` in the oracle.
async fn same_reads(t: &Tables, reads: &Value) {
    for case in reads.as_array().unwrap() {
        let person = uid(case[0].as_i64().unwrap());
        let got = read_teacher_draft(&t.db, own(person)).await.unwrap();
        let got = got.map(|d| {
            let parts = (
                d.t,
                d.opt_ins_off,
                step_name(d.step),
                d.rev,
                d.r#gen,
                d.updated_at,
            );
            js_json::stringify(&parts).unwrap()
        });
        assert_eq!(json!(got), case[1]);
        let got = teacher_draft_export(&t.db, person).await.unwrap();
        assert_eq!(js_json::stringify(&got).unwrap(), case[2]);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reads_and_the_retention_as_the_typescript_has_them() {
    let recorded = recorded();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["readSeed"]).await;
    // The recordings also sweep on days that are still to come.
    let functions = include_str!("../../../../scripts/rust-login-timers.sql")
        .lines()
        .filter(|line| !line.ends_with("-- the clock"))
        .collect::<Vec<_>>()
        .join("\n");
    let functions = sqlx::raw_sql(sqlx::AssertSqlSafe(functions));
    functions.execute(&mut t.admin).await.unwrap();
    same_reads(&t, &recorded["read"]).await;
    for case in recorded["purged"].as_array().unwrap() {
        let now = DbTime::from_millis(case[0].as_i64().unwrap()).unwrap();
        let gone = purge_stale_teacher_drafts(t.db.one_write(), now)
            .await
            .unwrap();
        assert_eq!(json!(gone), case[1], "{case}");
    }
    let kept =
        json!(r#"SELECT to_jsonb("profileId")::text FROM "TeacherDraft" ORDER BY "profileId""#);
    assert_eq!(t.rows(&kept).await, recorded["kept"]);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_dashboard_row_as_the_typescript_has_it() {
    let recorded = recorded();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["readSeed"]).await;
    for case in recorded["read"].as_array().unwrap() {
        let person = uid(case[0].as_i64().unwrap());
        let got = teacher_draft_progress(&t.db, person).await;
        assert_eq!(json!(got), case[3], "{case}");
    }
    // A table that cannot be read costs the row and nothing else.
    t.run(r#"ALTER TABLE "TeacherDraft" RENAME TO "TeacherDraftAway""#)
        .await;
    let got = teacher_draft_progress(&t.db, uid(2)).await;
    t.run(r#"ALTER TABLE "TeacherDraftAway" RENAME TO "TeacherDraft""#)
        .await;
    assert_eq!(got, None);
}

/// Saved, read, exported and on the dashboard: a district in words, as the form of before the redesign sent it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn old_districts_in_the_table_as_the_typescript_has_them() {
    let recorded = recorded();
    let mut t = tables().await;
    let only_drafts = json!(r#"DELETE FROM "TeacherDraft""#);
    // Its accounts, none of which has a profile.
    t.fill(&recorded["empty"], &recorded["readSeed"]).await;
    t.fill(&only_drafts, &json!([])).await;
    for case in recorded["oldDid"].as_array().unwrap() {
        let saved = save_teacher_draft(&t.db, own(uid(case[1].as_i64().unwrap())), &case[2]).await;
        let saved = saved.unwrap().unwrap();
        let proposed = case[2]["gen"].as_str().and_then(parse_draft_gen);
        let got = json!(["ok", saved.rev, proposed == Some(saved.r#gen)]);
        assert_eq!(got, case[3], "{case}");
    }
    assert_eq!(t.rows(&recorded["DRAFTS"]).await, recorded["oldLeft"]);

    t.fill(&only_drafts, &recorded["oldSeed"]).await;
    same_reads(&t, &recorded["oldRead"]).await;
    for case in recorded["oldRead"].as_array().unwrap() {
        let got = teacher_draft_progress(&t.db, uid(case[0].as_i64().unwrap())).await;
        assert_eq!(json!(got), case[3], "{case}");
    }
}

/// The function of the database holds back most of a draft and veils the words. The step made of what is left is the one the whole draft has.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_step_needs_no_more_than_the_function_gives() {
    let recorded = recorded();
    let mut t = tables().await;
    t.fill(&recorded["empty"], &recorded["readSeed"]).await;
    let person = uid(recorded["read"][0][0].as_i64().unwrap());
    let year = DbTime::now().as_utc().year();
    let full = json!({
        "livesIn": "city", "currentCity": "ho-chi-minh-city", "currentDistrictKey": "d7", "currentProvince": "", "jobTypes": ["fulltime"],
        "relocate": "no", "teachAreas": ["d7"], "teachAreasConfirmed": true, "expectedSalaryM": 40, "subjects": ["general-english"],
        "ageGroups": ["kids"], "experienceBand": "5-10-years", "fullName": "Jane Doe", "nationality": "GB", "englishLevel": "native",
        "headline": "CELTA-certified English teacher", "experience": [], "certificates": [], "degreeLevel": "bachelor", "degreeYear": 2015,
        "degreeMajor": "History", "bio": "Born in Leeds", "languages": ["English"], "teachLanguages": [], "phone": "+84901234567",
    });
    let job = |role: &str, employer: &str, from: &str, to: &str| json!([{ "role": role, "employer": employer, "city": "Huế", "from": from, "to": to }]);
    let mut changes: Vec<Vec<(&str, Value)>> = vec![
        vec![],
        vec![("bio", json!(5)), ("languages", Value::Null)],
        vec![(
            "experience",
            job("Giáo viên", "Trường Ánh", "2020-01", "2021-02"),
        )],
        vec![("experience", job("Giáo viên", " ", "2020-01", ""))],
        vec![("experience", job("", "Trường", "", ""))],
        vec![("experience", job("a", "b", "2021-02", "2020-01"))],
        vec![("experience", json!([5]))],
        vec![("experience", json!("x"))],
        vec![(
            "certificates",
            json!([{ "type": "celta", "hours": 120, "provider": "Cambridge", "year": 2016 }]),
        )],
        vec![("certificates", json!([{ "type": "celta", "year": 1800 }]))],
        vec![(
            "certificates",
            json!([{ "type": "celta" }, { "type": "celta" }]),
        )],
        vec![("certificates", json!([{ "provider": "Cambridge" }]))],
        vec![
            ("subjects", json!(["other-language"])),
            ("teachLanguages", json!([" "])),
        ],
        vec![
            ("subjects", json!(["other-language"])),
            ("teachLanguages", json!(["Tiếng Việt", 3])),
        ],
        vec![
            ("livesIn", json!("abroad")),
            ("relocate", json!("online-only")),
            ("jobTypes", json!([])),
            ("teachAreas", json!(["online"])),
        ],
        vec![
            ("livesIn", json!("elsewhere")),
            ("currentProvince", json!("52")),
            ("teachAreas", json!(["p-52"])),
        ],
        vec![("relocate", json!("some"))],
        vec![
            ("relocate", json!("some")),
            ("teachAreas", json!(["d7", "da-nang"])),
        ],
        vec![
            ("degreeLevel", json!("no-degree")),
            ("degreeYear", json!(1)),
        ],
    ];
    for name in [
        "J",
        "Jo**",
        "12",
        "1 a",
        "Đỗ",
        "李明",
        "  A  ",
        "😀😀",
        "Ðàm Ánh",
        "",
    ] {
        changes.push(vec![("fullName", json!(name))]);
    }
    changes.push(vec![("fullName", json!(["Jane"]))]);
    for headline in [
        "too short",
        "just ten !",
        "Cô giáo Việt",
        "  a   b   c  d ",
        "",
        "Giáo viên",
    ] {
        changes.push(vec![("headline", json!(headline))]);
    }
    for nationality in ["gb", "VN", "British", ""] {
        changes.push(vec![("nationality", json!(nationality))]);
    }
    for key in full.as_object().unwrap().keys() {
        changes.push(vec![(key, Value::Null)]);
    }
    let (mut steps, mut done) = (std::collections::HashSet::new(), 0);
    for change in changes {
        let mut data = full.clone();
        for (key, value) in change {
            data[key] = value;
        }
        // The body of the form before the redesign.
        let mut old = data.clone();
        old.as_object_mut().unwrap().remove("teachAreas");
        old["preferredCities"] = json!(["ho-chi-minh-city", "online"]);
        old["yearsExperience"] = json!(3);
        old["nativeSpeaker"] = json!(true);
        for data in [data, old] {
            for step in ["plans", "teaching", "finish"] {
                t.run(&format!(
                    r#"UPDATE "TeacherDraft" SET data = $json${data}$json$, step = '{step}' WHERE "profileId" = '{person}'"#
                ))
                .await;
                let whole = draft_data_of(&stored(&data.to_string()));
                let whole = draft_resume_step(&whole, step_or_first(Some(step)), year).1;
                let got = teacher_draft_progress(&t.db, person).await;
                assert_eq!(got, Some(whole), "{step} {data}");
                steps.insert(whole.index);
                done += 1;
            }
        }
    }
    assert!(done > 200 && steps.len() >= 4, "{done} {steps:?}");
}
