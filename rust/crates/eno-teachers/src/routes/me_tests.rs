//! The routes of the unit against what TypeScript answered and left in the tables (`oracle/db.ts`).
//!
//! `AREA_TEACHERS_2_DB="$(fleetdb area-teachers-2)"`: a throwaway database with the site's tables. `AREA_TEACHERS_2_FULL`: the folder with
//! the whole recordings, unpacked.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::{handler::Handler, http::Method, routing::any_service};
use eno_ai::claude_first::AiEnv;

use super::*;
use crate::{
    import_file::ImportPixels,
    photo_check::Jpeg,
    routes::{me_import, me_job_dms, me_photo_check, me_search, me_status, me_video, share},
};

#[path = "me_replay.rs"]
mod replay;
use replay::{World, one_step, recorded};

static TOLD: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn tell(what: Value) {
    TOLD.lock().unwrap().push(what);
}

fn told(_: &str) -> Vec<Value> {
    std::mem::take(&mut *TOLD.lock().unwrap())
}

/// `null` and what is not there are the same to both platforms.
fn plain(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let kept = map.iter().filter(|(_, value)| !value.is_null());
            Value::Object(kept.map(|(k, v)| (k.clone(), plain(v))).collect())
        }
        other => other.clone(),
    }
}

/// What the recording had a stand-in for.
pub(super) mod neighbours {
    use eno_ai::claude_first::GoogleGenAI;
    use eno_base::publish_guard::PublishBlockCode;
    use eno_core::meta_capi::MetaUserData;

    use super::*;
    use crate::{
        profile::Errors,
        publish::{SavedCover, SavedVideo},
    };

    pub async fn send_meta_capi_event(
        _: &Cx,
        name: &str,
        id: Option<&str>,
        page: Option<&str>,
        user: Option<&MetaUserData>,
        custom: Option<Map<String, Value>>,
    ) {
        assert!(id.is_none());
        let user = user.unwrap();
        let user = json!({
            "email": user.email, "phone": user.phone, "externalId": user.external_id, "clientIp": user.client_ip,
            "userAgent": user.user_agent, "fbp": user.fbp, "fbc": user.fbc, "appleLinked": user.apple_linked, "adConsent": user.ad_consent,
        });
        let event =
            json!({ "eventSourceUrl": page, "userData": plain(&user), "customData": custom });
        tell(json!(["meta", name, plain(&event)]));
    }

    pub async fn send_tiktok_event(_: &Cx, name: &str, event: TikTokEvent) {
        assert!(event.event_id.is_none());
        let user = event.user.unwrap();
        let user = json!({
            "email": user.email, "phone": user.phone, "externalId": user.external_id, "clientIp": user.client_ip,
            "userAgent": user.user_agent, "appleLinked": user.apple_linked, "consent": user.consent,
        });
        let event = json!({
            "recordNamesTikTok": event.record_names_tiktok, "pageUrl": event.page_url, "user": plain(&user), "properties": event.properties,
        });
        tell(json!(["tiktok", name, plain(&event)]));
    }

    /// `__save` in the body names the end of the save.
    #[allow(clippy::too_many_arguments)]
    pub async fn save_teacher_profile(
        _: &Cx,
        _: Option<&GoogleGenAI>,
        _: &impl Pixels,
        _: &AfterSave,
        who: &Account,
        raw: &Value,
        expect: Expect,
        onboard: Option<Onboard>,
    ) -> Result<Saved, SaveError> {
        let who = json!({ "id": who.id, "email": who.email });
        let expect = match expect {
            Expect::CreateOnly => "none".to_owned(),
            Expect::Profile(id) => id,
            Expect::Unchecked => unreachable!(),
        };
        let onboard = onboard.map_or(json!("none"), |onboard| {
            assert_eq!(
                onboard.tos_version.is_some(),
                onboard.tos_accepted_at.is_some()
            );
            json!([
                onboard.name_if_none,
                onboard.tos_version.as_deref().unwrap_or("none")
            ])
        });
        tell(json!(["save", plain(&who), expect, onboard]));
        let say = |n: usize| raw["__save"][n].as_str();
        let what = say(1).unwrap_or_default();
        let has = |letter| what.contains(letter);
        Err(match say(0).unwrap() {
            "saved" => {
                return Ok(Saved {
                    listing_id: "l9".to_owned(),
                    teacher_profile_id: "tp9".to_owned(),
                    created: has('c'),
                    live: has('l'),
                    no_goal: has('n'),
                    cover: SavedCover {
                        cover_open: true,
                        cover_slots: vec!["mon-am".to_owned()],
                        cover_areas: vec!["q1".to_owned()],
                        cover_rate_vnd: has('r').then_some(300_000),
                        cover_confirmed_at: DbTime::from_millis(1_000_000_000_000)
                            .filter(|_| has('r')),
                        cover_consent_version: None,
                    },
                    video: SavedVideo {
                        on_request: false,
                        version: 3,
                        has_private: false,
                        url: None,
                    },
                    onboarded: has('o'),
                });
            }
            "seat" => SaveError::ReviewSeat,
            "invalid" => {
                let fields: Map<String, Value> = serde_json::from_str(what).unwrap();
                let known = ["required", "too_short", "invalid"];
                let fields = fields.into_iter().map(|(field, code)| {
                    let code = known.into_iter().find(|known| code == *known);
                    (field, code.unwrap())
                });
                SaveError::Validation(Errors(fields.collect()))
            }
            "profile" => SaveError::ProfileChanged,
            "notice" => SaveError::NoticeChanged(match what {
                "publish" => Notice::Publish,
                "cover" => Notice::Cover,
                _ => Notice::Ai,
            }),
            "cover" => SaveError::CoverConflict,
            "video" => SaveError::VideoConflict,
            "store" => SaveError::VideoStore,
            "photo" => SaveError::PhotoCheckUnavailable("budget"),
            "goal" => SaveError::NoGoal,
            "blocked" => SaveError::Blocked(PublishBlocked {
                code: serde_json::from_value::<PublishBlockCode>(what.into()).unwrap(),
                detail: say(2).map(str::to_owned),
            }),
            _ => SaveError::Other("boom".to_owned()),
        })
    }
}

struct Fake;

impl Pixels for Fake {
    async fn for_check(&self, _: &[u8]) -> Result<Jpeg, eno_photos::PhotoError> {
        Err(eno_photos::PhotoError::refused(
            "no photo is ever downloaded here",
        ))
    }
}

impl ImportPixels for Fake {
    /// The recording's sharp refuses the picture that is cut off.
    async fn for_import(
        &self,
        photo: axum::body::Bytes,
    ) -> Result<axum::body::Bytes, eno_photos::PhotoError> {
        let whole = photo.windows(4).any(|w| w == b"IEND");
        whole
            .then_some(photo)
            .ok_or_else(|| eno_photos::PhotoError::refused("broken"))
    }
}

fn app(_: &Cx, clients: Arc<GeminiClients>) -> Router<Cx> {
    let after = AfterSave {
        moderate: Arc::new(|_| {}),
        warm: Arc::new(|_| {}),
    };
    routes(Fake, Arc::clone(&clients), after)
        .merge(me_import::routes(Fake, Arc::clone(&clients)))
        .merge(me_photo_check::routes(Fake, clients))
        .merge(me_job_dms::routes())
        .merge(me_search::routes())
        .merge(me_status::routes())
        .merge(me_video::routes())
        .merge(share::routes())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_the_typescript() {
    let mut world = World::new(app, told).await;
    let short = [
        include_str!("../../tests/fixtures/area-teachers-2-share.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-switches.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-photo.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-read-1.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-read-2.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-save.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-import-1.jsonl"),
        include_str!("../../tests/fixtures/area-teachers-2-import-2.jsonl"),
    ];
    let mut steps = 0;
    for text in recorded("db", &short) {
        steps += world.play(&text).await;
    }
    assert!(steps > 400, "{steps}");
    println!("{steps} steps");
}

/// TypeScript answers 500 here: PostgreSQL has no such text. Decision 27: there is no such conversation.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_nul_in_the_conversation_id_is_not_found() {
    let text = include_str!("../../tests/fixtures/area-teachers-2-share.jsonl");
    let mut lines = text.lines();
    let head = lines.next().unwrap();
    let step = lines.find(|line| line.contains(r#""status":404"#) && line.contains("[0,1,"));
    let step = step.unwrap().replace(r#"\"c1\""#, r#"\"c1\\u0000\""#);
    assert!(step.contains("u0000"));
    let mut world = World::new(app, told).await;
    assert_eq!(world.play(&format!("{head}\n{step}\n")).await, 1);
}

/// The record of what was sent has its second half, and the lock is given back.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_cv_is_read_to_its_end_when_the_visitor_leaves() {
    let text = include_str!("../../tests/fixtures/area-teachers-2-import-1.jsonl");
    let step = one_step(text, &[r#""asked":"count,read""#, r#"\"import\":{"#]);
    let log = "SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))";
    World::new(app, told).await.leave(&step, log).await;
}

/// TypeScript has no cap of its own here (DECISIONS-2 25).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_save_has_ten_mebibytes() {
    let text = include_str!("../../tests/fixtures/area-teachers-2-save.jsonl");
    let (body, changed) = (
        r#""body":"null""#,
        r#""status":409,"text":"{\"error\":\"profile_changed\"}""#,
    );
    let step = one_step(text, &[body, changed]);
    let mut world = World::new(app, told).await;
    let spaces = |n: usize| format!(r#""body":"null\u0001{n}: \u0002""#);
    let fits = step.replace(body, &spaces(MAX_BODY - 4));
    assert_eq!(world.play(&fits).await, 1);
    let larger = step.replace(body, &spaces(MAX_BODY - 3));
    let refused = r#""status":400,"text":"{\"error\":\"bad_request\"}""#;
    assert_eq!(world.play(&larger.replace(changed, refused)).await, 1);
}

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const ALL: [(&str, &str); 8] = [
    ("me", "DELETE, GET, HEAD, OPTIONS, PUT"),
    ("me/import", "OPTIONS, POST"),
    ("me/job-dms", "GET, HEAD, OPTIONS, POST"),
    ("me/photo-check", "OPTIONS, POST"),
    ("me/search", "OPTIONS, PUT"),
    ("me/status", "OPTIONS, PATCH"),
    ("me/video", "DELETE, GET, HEAD, OPTIONS"),
    ("share", "OPTIONS, POST"),
];

#[tokio::test]
async fn only_what_typescript_exports() {
    let config = eno_db::DbConfig::new(NOWHERE).unwrap();
    let cx = Cx {
        db: Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::default(),
    };
    let clients = Arc::new(GeminiClients::new(AiEnv::new(Arc::clone(&cx.config))));
    let app = app(&cx, clients).with_state(cx);
    for (route, allowed) in ALL {
        for method in [
            Method::OPTIONS,
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ] {
            let request = Request::builder()
                .method(&method)
                .uri(format!("/api/teachers/{route}"))
                .body(Body::empty())
                .unwrap();
            let answer = Handler::call(any_service(app.clone()), request, ()).await;
            let (head, body) = answer.into_parts();
            let body = to_bytes(body, 1000).await.unwrap();
            if method == Method::OPTIONS {
                assert_eq!(head.headers["allow"], allowed);
            }
            // Without sign-in settings `createSupabaseServer()` throws.
            let known = allowed.contains(method.as_str());
            let expected = match (known, method.as_str()) {
                (_, "OPTIONS") => (204, ""),
                (false, _) => (405, ""),
                (true, _) => (500, r#"{"error":"internal_error"}"#),
            };
            let got = std::str::from_utf8(&body).unwrap();
            assert_eq!((head.status.as_u16(), got), expected, "{method} {route}");
        }
    }
}
