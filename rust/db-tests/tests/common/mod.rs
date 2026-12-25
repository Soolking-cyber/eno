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

/// A network that goes silent: `silent` stops the bytes of every connection that is open at that moment.
#[allow(dead_code)]
async fn proxy(silent: tokio::sync::watch::Receiver<bool>) -> u16 {
    let server = url("postgres");
    let target = server
        .split(['@', '/'])
        .nth(3)
        .expect("host and port")
        .to_owned();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let port = listener.local_addr().expect("address").port();
    tokio::spawn(async move {
        while let Ok((mut near, _)) = listener.accept().await {
            let (target, mut silent) = (target.clone(), silent.clone());
            silent.mark_unchanged();
            tokio::spawn(async move {
                let mut far = tokio::net::TcpStream::connect(target).await.expect("far");
                tokio::select! {
                    _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                    _ = silent.changed() => std::future::pending::<()>().await,
                }
            });
        }
    });
    port
}

/// The service with one connection, through that network.
#[allow(dead_code)]
pub async fn through_proxy(silent: tokio::sync::watch::Receiver<bool>) -> Db {
    through_proxy_with(silent, 1).await
}

#[allow(dead_code)]
pub async fn through_proxy_with(silent: tokio::sync::watch::Receiver<bool>, size: usize) -> Db {
    let port = proxy(silent).await;
    let url = url("eno_rust_bench");
    let (login, rest) = url.split_once('@').expect("a login");
    let (_, database) = rest.split_once('/').expect("a database");
    let config = DbConfig::new(&format!("{login}@127.0.0.1:{port}/{database}"))
        .and_then(|c| c.max_connections(size))
        .expect("config");
    Db::connect(&config).await.expect("connect")
}
