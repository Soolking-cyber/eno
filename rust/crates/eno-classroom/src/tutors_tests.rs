#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, Connection, PgConnection, Row};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::parse;
use serde_json::{Map, json};

use super::*;
use crate::avatar::validate_avatar;
use crate::constants::AvatarLook;
use crate::library_avatars::library_avatar_by_id;
use crate::voices::VOICES;

#[test]
fn the_small_ones_are_those_of_the_typescript() {
    let mut seen = 0;
    for line in include_str!("../tests/fixtures/shared-lib_classroom-8-small.jsonl").lines() {
        let case = parse(line).unwrap();
        let word = |i: usize| case[i].as_str().unwrap_or_default();
        match word(0) {
            "defaults" => assert_eq!(json!(tutor_defaults(word(1), word(2))), case[3], "{line}"),
            "voice" => {
                let mut voice = word(1).to_owned();
                with_listed_voice(&mut voice, word(2));
                assert_eq!(voice, word(3), "{line}");
            }
            "lock" => assert_eq!(teacher_lock(word(1)), word(2)),
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 30, "{seen}");
}

/// The form of a recorded case, as `validate_avatar` had made it.
fn input(v: &Value) -> AvatarInput {
    let text = |name: &str| v[name].as_str().unwrap_or_default().to_owned();
    let form: Map<String, Value> = serde_json::from_value(json!({
        "name": "a", "voice": VOICES[0].id, "look": "photo",
    }))
    .unwrap();
    let mut made = validate_avatar(&form, "none").unwrap();
    made.name = text("name");
    made.best_for = text("bestFor");
    made.persona = text("persona");
    made.greeting = text("greeting");
    made.traits = crate::persona::parse_traits(&v["traits"]);
    made.voice = voice_by_id(&text("voice")).unwrap().id;
    made.look = AvatarLook::of(&text("look")).unwrap();
    made.library_avatar_id = v["libraryAvatarId"]
        .as_str()
        .map(|id| library_avatar_by_id(id).unwrap().id);
    made.background_id = v
        .get("backgroundId")
        .map(|id| id.as_str().map(str::to_owned));
    made.own_voice_id = v.get("ownVoiceId").map(|id| id.as_str().map(str::to_owned));
    made
}

/// Times set by the functions and new ids, as the recording writes them.
fn settled(v: Value) -> Value {
    match v {
        Value::String(s) => {
            // Seeded times are far from today.
            let today = json!(DbTime::now());
            let today = today
                .as_str()
                .unwrap_or_default()
                .get(..10)
                .unwrap_or_default();
            let recent = s.starts_with(today);
            let id = s.len() == 25
                && s.starts_with('c')
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
            if recent {
                json!("<now>")
            } else if id {
                json!("<id>")
            } else {
                Value::String(s)
            }
        }
        Value::Array(list) => list.into_iter().map(settled).collect(),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, settled(v))).collect())
        }
        other => other,
    }
}

fn answer<T: Serialize>(done: Result<T, ApiError>) -> Value {
    match done {
        Ok(value) => json!({ "ok": value }),
        Err(e) => {
            // `ErrorCode("tutor_limit")`: the code has no reader of its own.
            let code = format!("{:?}", e.code);
            json!({ "code": code.split('"').nth(1), "status": e.status.as_u16() })
        }
    }
}

const KEPT: &str = concat!(
    include_str!("../tests/fixtures/shared-lib_classroom-8-db-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_classroom-8-db-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_classroom-8-db-3.jsonl")
);

/// `archive_tutor` reads the real clock: a try that ran while the cases were recorded must still run on any later day.
#[test]
fn the_recorded_cases_do_not_expire() {
    let mut running = 0;
    for line in KEPT.lines() {
        let case = parse(line).unwrap();
        for session in case["rows"]["ClassroomSession"].as_array().unwrap() {
            let end = session["endsAt"].as_str().unwrap();
            // Over long before the recording, or far away.
            let runs = end >= "2099";
            assert!(runs || end < "2026-09", "{end}");
            running += usize::from(runs);
        }
    }
    assert!(running > 10, "{running}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_tutors_are_kept_as_by_the_typescript() {
    let url = std::env::var("CLASSROOM_8_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let (config, seeder) = match std::env::var("CLASSROOM_8_ROLE") {
        Ok(role) => {
            let server = url.split_once('@').unwrap().1;
            (
                DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap(),
                url.clone(),
            )
        }
        Err(_) => (
            DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
            url.clone(),
        ),
    };
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&seeder).await.unwrap();
    let full = std::env::var("ORACLE_FULL")
        .ok()
        .map(|dir| std::fs::read_to_string(format!("{dir}/db.jsonl")).unwrap());
    sqlx::raw_sql(
        r#"SET session_replication_role = replica; INSERT INTO "TeacherProfile" (id, "profileId", "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt") SELECT t, gen_random_uuid(), 'T', 'h', 'GB', 'c', now(), now() FROM unnest(ARRAY['t1','t2','nobody']) t ON CONFLICT DO NOTHING; SET session_replication_role = origin"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let mut seen = 0;
    for line in full.as_deref().unwrap_or(KEPT).lines() {
        let case = parse(line).unwrap();
        seed(&mut admin, &case["rows"]).await;
        let word = |name: &str| case[name].as_str().unwrap_or_default().to_owned();
        let (op, tp) = (word("op"), word("tp"));
        let id = &case["id"];
        // What `String(id)` makes of it.
        let id_text = id.as_str().map_or_else(|| id.to_string(), str::to_owned);
        let out = match op.as_str() {
            "list" => json!({ "ok": list_tutors(&db, &tp).await.unwrap() }),
            "of" => json!({ "ok": tutor_of_teacher(&db, id, &tp).await.unwrap() }),
            "default" => json!({ "ok": default_tutor(&db, &tp).await.unwrap() }),
            "likeness" => json!({ "ok": likeness_tutor(&db, &tp).await.unwrap() }),
            "background" => {
                let found = background_of_teacher(&db, "b0", &tp).await.unwrap();
                json!({ "ok": found.map(|id| json!({ "id": id })) })
            }
            "create" => answer(create_tutor(&db, &tp, &input(&case["v"])).await),
            "update" => answer(update_tutor(&db, &tp, &id_text, &input(&case["v"])).await),
            "archive" => answer(archive_tutor(&db, &tp, &id_text).await),
            other => json!(other),
        };
        assert_eq!(settled(out), case["out"], "{line}");
        let rows = sqlx::query(
            r#"SELECT to_jsonb(a)::text FROM "ClassroomAvatar" a ORDER BY "teacherProfileId", "createdAt", name, id"#,
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let left: Value = rows.iter().map(|r| parse(r.get(0)).unwrap()).collect();
        assert_eq!(settled(left), case["left"], "{line}");
        seen += 1;
    }
    assert!(seen > 40, "{seen}");
}

async fn seed(admin: &mut PgConnection, rows: &Value) {
    let mut script = r#"SET session_replication_role = replica; DELETE FROM "ClassroomSession"; DELETE FROM "ClassroomEnrollment"; DELETE FROM "ClassroomBackground"; DELETE FROM "ClassroomAvatar";"#.to_owned();
    for (table, list) in rows.as_object().unwrap() {
        for row in list.as_array().unwrap() {
            let columns: Vec<String> = row
                .as_object()
                .unwrap()
                .keys()
                .map(|k| format!("\"{k}\""))
                .collect();
            let columns = columns.join(", ");
            let row = row.to_string().replace('\'', "''");
            script += &format!(
                r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::"{table}", '{row}'::jsonb);"#
            );
        }
    }
    script += "SET session_replication_role = origin";
    sqlx::raw_sql(sqlx::AssertSqlSafe(script))
        .execute(admin)
        .await
        .unwrap();
}
