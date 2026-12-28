//! `src/lib/classroom/me.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassroomMe {
    pub teacher: Option<Value>,
    pub learners: Vec<Value>,
}

pub async fn classroom_me(db: &Db, profile_id: Uuid, now: DbTime) -> Result<ClassroomMe, DbError> {
    todo!()
}
