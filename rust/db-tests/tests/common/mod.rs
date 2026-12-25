use eno_db::{Db, DbConfig, RoleCheck};
use sqlx::{Connection, PgConnection};

#[allow(dead_code)]
pub fn url(user: &str) -> String {
    let base = std::env::var("ENO_GATE_TEST_DB").expect("run scripts/db-gate/test.sh");
    base.replacen("postgres@", &format!("{user}@"), 1)
}

/// The service's own login, as production would have it.
#[allow(dead_code)]
pub async fn service() -> Db {
    Db::connect(&DbConfig::new(&url("eno_rust_bench")).expect("url"))
        .await
        .expect("connect as the service")
}

/// The owner of the tables, for what the test itself must see or prepare.
#[allow(dead_code)]
pub async fn owner() -> PgConnection {
    PgConnection::connect(&url("postgres"))
        .await
        .expect("connect as owner")
}

#[allow(dead_code)]
pub async fn connect_as(user: &str, check: RoleCheck) -> Result<Db, eno_db::DbError> {
    Db::connect(&DbConfig::new(&url(user)).expect("url").role_check(check)).await
}
