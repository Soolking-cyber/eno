//! `/api/teachers/me`, `/me/status` and `/me/video` with the real writers of `publish.rs`, against what TypeScript answered and left in the
//! tables (`oracle/db.ts`). Here and not beside the code: a test build of the crate puts stand-ins into those writers.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::Router;
use eno_ai::gemini::GeminiClients;
use eno_core::cx::Cx;
use eno_teachers::{
    photo_check::{Jpeg, Pixels},
    publish::AfterSave,
    routes::{me, me_status, me_video},
};

#[path = "../src/routes/me_replay.rs"]
mod replay;
use replay::{World, one_step, recorded};

/// The tests share the database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Fake;

impl Pixels for Fake {
    async fn for_check(&self, _: &[u8]) -> Result<Jpeg, eno_photos::PhotoError> {
        Err(eno_photos::PhotoError::refused(
            "no photo is ever downloaded here",
        ))
    }
}

fn app(_: &Cx, clients: Arc<GeminiClients>) -> Router<Cx> {
    let after = AfterSave {
        moderate: Arc::new(|_| {}),
        warm: Arc::new(|_| {}),
    };
    me::routes(Fake, clients, after)
        .merge(me_status::routes())
        .merge(me_video::routes())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_saves_as_the_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new(app, |_| Vec::new()).await;
    let short = [include_str!("fixtures/area-teachers-2-whole.jsonl")];
    let mut steps = 0;
    for text in recorded("whole", &short) {
        steps += world.play(&text).await;
    }
    assert!(steps > 40, "{steps}");
    println!("{steps} steps");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_save_is_finished_when_the_visitor_leaves() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let text = include_str!("fixtures/area-teachers-2-whole.jsonl");
    let marks = [
        r#""call":"PUT me""#,
        r#""status":200"#,
        r#"\"created\":true"#,
    ];
    let private = r#"LOCK TABLE "TeacherPrivate" IN ACCESS EXCLUSIVE MODE"#;
    let mut world = World::new(app, |_| Vec::new()).await;
    world.leave(&one_step(text, &marks), private).await;
}
