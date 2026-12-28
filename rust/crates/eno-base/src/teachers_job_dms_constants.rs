//! `src/lib/teachers/job-dms/constants.ts`; unit `shared:lib/teachers/job-dms#1`, note `shared-lib_teachers_job-dms-1.md`.
//!
//! The job messages to teachers: who writes them, under which notice, and how many. The TypeScript file stays, because the browser's
//! panel reads it too; change both together.

#![warn(unused, clippy::all, clippy::todo)]

use serde::{Deserialize, Serialize};

/// The other side of every thread with job messages: a seller without an owner and without listings. eno.forum hides it.
pub const JOBS_DESK_SELLER_ID: &str = "eno-jobs-desk";
/// What the teacher sees as the thread's name.
pub const JOBS_DESK_NAME: &str = "Alex · eno.vn";

/// The notice beside the switch. A teacher's own ON counts only under this one: a new version stops all earlier ones until they switch
/// it on again.
pub const JOB_DM_NOTICE_VERSION: &str = "2026-10-20";
/// The notice version of an ON that eno wrote for a teacher who never chose.
pub const JOB_DM_DEFAULT_ON: &str = "default-on-2026-10-21";
/// The versions an ON counts under.
pub const JOB_DM_ON_VERSIONS: [&str; 2] = [JOB_DM_NOTICE_VERSION, JOB_DM_DEFAULT_ON];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobDmRules {
    /// Jobs in one message.
    pub jobs_per_dm: usize,
    /// Messages of one kind to a teacher on a day in Vietnam. The key of `TeacherJobDmDay` is what enforces it.
    pub per_day_per_kind: u32,
    /// ⛔ The privacy page says it: messages of the desk since the teacher last wrote.
    pub unanswered_max: i32,
    pub max_dms_per_run: usize,
    /// How long after it was posted a job is offered.
    pub job_fresh_days: i64,
    /// The same for a cover lesson without a date.
    pub cover_undated_hours: i64,
    /// From this hour to the next one, in Vietnam, nothing is sent.
    pub quiet_from_hour: u32,
    pub quiet_to_hour: u32,
    /// Then the text of a post is deleted.
    pub retention_days: i64,
    /// Then its key too, which until then keeps it from being stored again.
    pub shell_days: i64,
    /// A pause that nobody lifted becomes an OFF.
    pub pause_to_withdraw_days: i64,
}

pub const JOB_DM_RULES: JobDmRules = JobDmRules {
    jobs_per_dm: 5,
    per_day_per_kind: 1,
    unanswered_max: 5,
    max_dms_per_run: 60,
    job_fresh_days: 5,
    cover_undated_hours: 30,
    quiet_from_hour: 21,
    quiet_to_hour: 8,
    retention_days: 30,
    shell_days: 180,
    pause_to_withdraw_days: 14,
};

/// The key of the mode in `kv_store`. After a crash of the database it is missing for up to five minutes: read that as shadow.
pub const JOB_DMS_MODE_KEY: &str = "job-dms:mode";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobDmsMode {
    Shadow,
    Live,
}

/// Where a post was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobSource {
    Fb,
    Linkedin,
    Intake,
}

pub const JOB_SOURCES: [JobSource; 3] = [JobSource::Fb, JobSource::Linkedin, JobSource::Intake];

/// Whom a listing goes to besides the teachers it fits. ⛔ Never a nationality.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Audience {
    #[serde(rename = "in-vietnam")]
    InVietnam,
}

impl Audience {
    /// The word that the matching reads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InVietnam => "in-vietnam",
        }
    }
}

/// `JOB_DM_BROADCAST`: listing id, audience, and the title the owner chose to send.
const BROADCASTS: [(&str, Audience, &str); 1] = [(
    "cmx5kf8qi00dv01mrj6fvsfs1",
    Audience::InVietnam,
    "Preschool English Teacher – La Mia Casa Montessori (Gia Dinh Ward, HCMC)",
)];

/// The wider audience of a listing. Under another title it is another job, and matched like any other.
#[must_use]
pub fn broadcast_of(id: &str, title: &str) -> Option<Audience> {
    BROADCASTS
        .iter()
        .find(|(listing, _, chosen)| *listing == id && *chosen == title)
        .map(|(_, audience, _)| *audience)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_values_of_the_typescript() {
        let recorded: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_teachers_job-dms-1-constants.json"
        ))
        .unwrap();
        let broadcasts: Vec<Value> = BROADCASTS
            .iter()
            .map(|(id, audience, title)| json!([id, { "audience": audience, "title": title }]))
            .collect();
        let ours = json!({
            "seller": JOBS_DESK_SELLER_ID,
            "name": JOBS_DESK_NAME,
            "notice": JOB_DM_NOTICE_VERSION,
            "defaultOn": JOB_DM_DEFAULT_ON,
            "onVersions": JOB_DM_ON_VERSIONS,
            "rules": JOB_DM_RULES,
            "modeKey": JOB_DMS_MODE_KEY,
            "sources": JOB_SOURCES,
            "broadcasts": broadcasts,
        });
        assert_eq!(ours, recorded["constants"]);
        for case in recorded["broadcastOf"].as_array().unwrap() {
            let got = broadcast_of(case[0].as_str().unwrap(), case[1].as_str().unwrap());
            assert_eq!(json!(got), case[2], "{case}");
            assert_eq!(got.map(Audience::as_str), case[2].as_str(), "{case}");
        }
    }
}
