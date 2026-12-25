use std::fmt;

use ::time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};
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
pub struct DbTime(OffsetDateTime);

impl DbTime {
    #[must_use]
    pub fn now() -> Self {
        Self::from(OffsetDateTime::now_utc())
    }

    #[must_use]
    pub fn from_millis(millis: i64) -> Option<Self> {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
            .ok()
            .map(Self)
    }

    #[must_use]
    pub fn millis(self) -> i64 {
        self.0.unix_timestamp() * 1000 + i64::from(self.0.millisecond())
    }

    #[must_use]
    pub fn as_utc(self) -> OffsetDateTime {
        self.0
    }
}

impl From<OffsetDateTime> for DbTime {
    fn from(value: OffsetDateTime) -> Self {
        let utc = value.to_offset(UtcOffset::UTC);
        // Setting the milliseconds to themselves clears what is below them; they are always in range.
        Self(utc.replace_millisecond(utc.millisecond()).unwrap_or(utc))
    }
}

/// `Date.prototype.toISOString()` for the years 0 to 9999.
impl fmt::Display for DbTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = self.0;
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second(),
            t.millisecond()
        )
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
        <PrimitiveDateTime as Type<Postgres>>::type_info()
    }
}

impl Encode<'_, Postgres> for DbTime {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        let wall = PrimitiveDateTime::new(self.0.date(), self.0.time());
        Encode::<Postgres>::encode_by_ref(&wall, buf)
    }
}

impl<'r> Decode<'r, Postgres> for DbTime {
    fn decode(value: PgValueRef<'r>) -> Result<Self, BoxDynError> {
        Ok(Self::from(
            <PrimitiveDateTime as Decode<Postgres>>::decode(value)?.assume_utc(),
        ))
    }
}

impl From<PrimitiveDateTime> for DbTime {
    fn from(value: PrimitiveDateTime) -> Self {
        Self::from(value.assume_utc())
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(DbTime::from_millis(-1).map(DbTime::millis), Some(-1));
    }

    #[test]
    fn drops_microseconds_and_never_rounds_up() {
        // 2026-12-31T23:59:59.999999999Z
        let raw = OffsetDateTime::from_unix_timestamp_nanos(1_798_761_599_999_999_999).ok();
        let time = raw.map(DbTime::from);
        assert_eq!(
            time.map(|t| t.to_string()).as_deref(),
            Some("2026-12-31T23:59:59.999Z")
        );
    }
}
