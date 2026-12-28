//! `src/lib/teachers/bio-ai.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.

use crate::bio_context::BioRejection;
use crate::bio_context::TeacherBioRequest;
use axum::http::HeaderMap;
use eno_ai::claude_first::AiError;
use eno_db::Db;
use eno_db::DbError;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TikTokEvent {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BioFallback {
    English,
    Vietnamese,
}

#[derive(Clone, Debug)]
pub enum BioRewrite {
    Ok {
        bio: String,
        model: &'static str,
        calls: u32,
    },
    Model {
        calls: u32,
        error: AiError,
    },
    Rejected {
        reason: BioRejection,
        calls: u32,
    },
}

pub trait AskBio: Send + Sync {}

pub fn bio_contents(req: &TeacherBioRequest, f: BioFallback, retry: Option<BioRejection>) -> Value {
    todo!()
}

pub async fn rewrite_teacher_bio(
    ask: &impl AskBio,
    req: &TeacherBioRequest,
    f: BioFallback,
    now: impl Fn() -> i64 + Send,
) -> BioRewrite {
    todo!()
}

pub async fn consent_record_names_tiktok(db: &Db, h: &HeaderMap) -> Result<bool, DbError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct TikTok {}

impl TikTok {
    pub fn configured(&self) -> bool {
        todo!()
    }
    pub async fn send(&self, event: &str, o: TikTokEvent) {
        todo!()
    }
}
