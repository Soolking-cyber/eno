//! `src/lib/classroom/constants.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Others also import `BACKGROUND_UPLOADS_OPEN`, `LEVELS`, `LIKENESS_REQUESTS_OPEN`, `LIMITS`, `SESSION_MINUTES`, `STRICTNESS`.

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VoiceStatus {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct VoiceFailReason {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SessionMinutes {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Level {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Strictness {}

pub const ADULT_AGE: i64 = 18;

pub const CHILD_ASSENT_AGE: i64 = 7;

pub const CLASSROOM_PATH: &str = "/classroom";

pub const CLASSROOM_SUBDOMAIN: &str = "classroom";

pub const OWN_VOICE_OPEN: &str = "staff";

pub const SPATIUS_CHILD_AGE: i64 = 13;

pub const VOICE_RATE: i64 = 24_000;
