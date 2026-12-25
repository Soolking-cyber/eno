use std::fmt;

use chrono::{DateTime, NaiveDateTime, SubsecRound, Utc};
use serde::{Serialize, Serializer};
use sqlx::{
    Decode, Encode, Postgres, Type,
    encode::IsNull,
    error::BoxDynError,
    postgres::{PgArgumentBuffer, PgTypeInfo, PgValueRef},
};

/// A moment in whole milliseconds, for `timestamp(3)` columns holding UTC. Never for `date` or `timestamptz`.
///
/// JavaScript has no microseconds and Postgres rounds them on insert. Cutting them here, before the write, keeps
/// the stored row equal to the value the caller returns.
///
/// `updatedAt` has no database default and no trigger: every INSERT and every edit binds `DbTime::now()`. A
/// counter that must not look like an edit leaves it out and says so (`scripts/db-gate/sql-lint.mjs`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DbTime(DateTime<Utc>);

impl DbTime {
    #[must_use]
    pub fn now() -> Self {
        Self::from(Utc::now())
    }

    #[must_use]
    pub fn from_millis(millis: i64) -> Option<Self> {
        DateTime::from_timestamp_millis(millis).map(Self)
    }

    #[must_use]
    pub fn millis(self) -> i64 {
        self.0.timestamp_millis()
    }

    #[must_use]
    pub fn as_utc(self) -> DateTime<Utc> {
        self.0
    }
}

impl From<DateTime<Utc>> for DbTime {
    fn from(value: DateTime<Utc>) -> Self {
        Self(value.trunc_subsecs(3))
    }
}

/// `Date.prototype.toISOString()` for the years 0 to 9999.
impl fmt::Display for DbTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m-%dT%H:%M:%S%.3fZ"))
    }
}

impl fmt::Debug for DbTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for DbTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl Type<Postgres> for DbTime {
    fn type_info() -> PgTypeInfo {
        <NaiveDateTime as Type<Postgres>>::type_info()
    }
}

impl Encode<'_, Postgres> for DbTime {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        Encode::<Postgres>::encode_by_ref(&self.0.naive_utc(), buf)
    }
}

impl<'r> Decode<'r, Postgres> for DbTime {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        Ok(Self::from(
            <NaiveDateTime as Decode<Postgres>>::decode(value)?.and_utc(),
        ))
    }
}

impl From<NaiveDateTime> for DbTime {
    fn from(value: NaiveDateTime) -> Self {
        Self::from(value.and_utc())
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Timelike};

    use super::*;

    #[test]
    fn prints_like_to_iso_string() {
        let iso = |millis| DbTime::from_millis(millis).map(|t| t.to_string());
        assert_eq!(iso(0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(
            iso(1_766_620_800_007).as_deref(),
            Some("2025-12-25T00:00:00.007Z")
        );
        // Before 1970 the milliseconds still count upwards.
        assert_eq!(iso(-1).as_deref(), Some("1969-12-31T23:59:59.999Z"));
    }

    #[test]
    fn drops_microseconds_and_never_rounds_up() {
        let raw = Utc
            .with_ymd_and_hms(2026, 12, 31, 23, 59, 59)
            .single()
            .and_then(|t| t.with_nanosecond(999_999_999));
        let time = raw.map(DbTime::from);
        assert_eq!(
            time.map(|t| t.to_string()).as_deref(),
            Some("2026-12-31T23:59:59.999Z")
        );
    }
}
