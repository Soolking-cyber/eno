use std::fmt;

/// What a failed statement means to the caller. Prisma's codes are named where TypeScript code tests for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbErrorKind {
    /// 23505, Prisma P2002.
    UniqueViolation,
    /// 23503, Prisma P2003.
    ForeignKeyViolation,
    /// 23502.
    NotNullViolation,
    /// 23514.
    CheckViolation,
    /// 40001, Prisma P2034.
    SerializationFailure,
    /// 40P01, Prisma P2034.
    Deadlock,
    /// 55P03: a `lock_timeout` ran out or `NOWAIT` found the row taken.
    LockNotAvailable,
    /// 57014: `statement_timeout`, or somebody cancelled the statement.
    StatementTimeout,
    /// The transaction reached its limit and was rolled back.
    TransactionTimeout,
    /// 25P02: an earlier statement failed and its error was swallowed. Nothing was saved.
    TransactionAborted,
    /// The connection broke during COMMIT: the rows may or may not be saved. Never retry blindly.
    CommitUnknown,
    /// 42501: the role has no such grant, or a row policy refused the write.
    PermissionDenied,
    /// 42P01 / 42703, Prisma P2021 / P2022: the code expects a schema the database does not have.
    SchemaMismatch,
    /// 53300: Postgres has no free connection slot, or this role reached its limit.
    TooManyConnections,
    /// Every pooled connection stayed busy.
    PoolTimeout,
    /// The query must return a row and returned none, Prisma P2025.
    NotFound,
    /// The connection could not be made or was lost.
    Connection,
    /// The code inside a transaction panicked. It was rolled back.
    Panicked,
    /// The login may do more than its grants say (superuser, BYPASSRLS and the like).
    RoleTooPowerful,
    Other,
}

/// Prints the kind, the SQLSTATE and the names of the constraint and table. Postgres repeats row values in its
/// messages ("Key (phone)=(...) already exists"), so neither `Display` nor `Debug` shows them.
pub struct DbError {
    kind: DbErrorKind,
    source: Option<sqlx::Error>,
}

impl DbError {
    pub(crate) fn of(kind: DbErrorKind) -> Self {
        Self { kind, source: None }
    }

    /// For the `sqlx` traits, which know no other error. [`DbError::from`] finds the kind again.
    pub(crate) fn into_sqlx(self) -> sqlx::Error {
        match self.source {
            Some(source) => source,
            None if self.kind == DbErrorKind::PoolTimeout => sqlx::Error::PoolTimedOut,
            None => sqlx::Error::Configuration(Box::new(self)),
        }
    }

    #[must_use]
    pub fn kind(&self) -> DbErrorKind {
        self.kind
    }

    #[must_use]
    pub fn sqlstate(&self) -> Option<String> {
        self.database()?.code().map(|code| code.into_owned())
    }

    /// The violated constraint, to tell two unique indexes of one table apart.
    #[must_use]
    pub fn constraint(&self) -> Option<&str> {
        self.database()?.constraint()
    }

    #[must_use]
    pub fn table(&self) -> Option<&str> {
        self.database()?.table()
    }

    /// The whole transaction may be run again from the start.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            DbErrorKind::SerializationFailure | DbErrorKind::Deadlock
        )
    }

    fn database(&self) -> Option<&dyn sqlx::error::DatabaseError> {
        self.source.as_ref()?.as_database_error()
    }
}

fn kind_of_code(code: &str) -> DbErrorKind {
    match code {
        "23505" => DbErrorKind::UniqueViolation,
        "23503" => DbErrorKind::ForeignKeyViolation,
        "23502" => DbErrorKind::NotNullViolation,
        "23514" => DbErrorKind::CheckViolation,
        "40001" => DbErrorKind::SerializationFailure,
        "40P01" => DbErrorKind::Deadlock,
        "55P03" => DbErrorKind::LockNotAvailable,
        "57014" => DbErrorKind::StatementTimeout,
        // The idle limit (25P03) ends the session the same way: the transaction is gone.
        "25P03" | "25P04" => DbErrorKind::TransactionTimeout,
        "25P02" => DbErrorKind::TransactionAborted,
        "42501" => DbErrorKind::PermissionDenied,
        "42P01" | "42703" | "42883" => DbErrorKind::SchemaMismatch,
        "53300" => DbErrorKind::TooManyConnections,
        // 57P01..57P03: shut down, crashed, starting up. Class 08: connection exceptions.
        code if code.starts_with("57P") || code.starts_with("08") => DbErrorKind::Connection,
        _ => DbErrorKind::Other,
    }
}

impl From<sqlx::Error> for DbError {
    fn from(source: sqlx::Error) -> Self {
        let source = match source {
            sqlx::Error::Configuration(error) => match error.downcast::<Self>() {
                Ok(ours) => return *ours,
                Err(error) => sqlx::Error::Configuration(error),
            },
            other => other,
        };
        let kind = match &source {
            sqlx::Error::Database(error) => error
                .code()
                .map_or(DbErrorKind::Other, |code| kind_of_code(&code)),
            sqlx::Error::RowNotFound => DbErrorKind::NotFound,
            sqlx::Error::PoolTimedOut => DbErrorKind::PoolTimeout,
            sqlx::Error::Io(_) | sqlx::Error::PoolClosed | sqlx::Error::WorkerCrashed => {
                DbErrorKind::Connection
            }
            _ => DbErrorKind::Other,
        };
        Self {
            kind,
            source: Some(source),
        }
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "database error: {:?}", self.kind)?;
        if let Some(code) = self.sqlstate() {
            write!(f, " ({code})")?;
        }
        if let Some(table) = self.table() {
            write!(f, " table={table}")?;
        }
        if let Some(constraint) = self.constraint() {
            write!(f, " constraint={constraint}")?;
        }
        // These two name a column or a type of ours, not a value.
        match &self.source {
            Some(sqlx::Error::ColumnDecode { index, .. }) => write!(f, " column={index}"),
            Some(sqlx::Error::ColumnNotFound(name)) => write!(f, " missing column={name}"),
            _ => Ok(()),
        }
    }
}

impl fmt::Debug for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for DbError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisma_codes_keep_their_meaning() {
        assert_eq!(kind_of_code("23505"), DbErrorKind::UniqueViolation);
        assert_eq!(kind_of_code("40P01"), DbErrorKind::Deadlock);
        assert_eq!(kind_of_code("57P01"), DbErrorKind::Connection);
        assert_eq!(kind_of_code("XX000"), DbErrorKind::Other);
        assert_eq!(
            DbError::from(sqlx::Error::RowNotFound).kind(),
            DbErrorKind::NotFound
        );
    }

    #[test]
    fn only_a_conflict_may_be_retried() {
        assert!(DbError::of(DbErrorKind::Deadlock).is_retryable());
        assert!(!DbError::of(DbErrorKind::CommitUnknown).is_retryable());
        assert!(!DbError::of(DbErrorKind::TransactionTimeout).is_retryable());
    }
}
