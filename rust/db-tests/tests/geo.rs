//! The geo routes on a real table: a visitor who leaves, and the write that has no transaction around it.

mod common;

use std::{sync::Arc, time::Duration};

use axum::{Extension, Router};
use eno_db::{DbError, sqlx};
use eno_geo::{Geo, Services, counted_routes};
use eno_guard::ClientIp;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Notify,
    time::{sleep, timeout},
};

const AREA: &str = "/api/geo/boundary?kind=ward&name=B%E1%BA%BFn%20Th%C3%A0nh&province=H%E1%BB%93%20Ch%C3%AD%20Minh";
const KEY: &str = "ward|hồ chí minh|bến thành";

/// OpenStreetMap, which answers only when told to.
async fn slow_service(asked: Arc<Notify>, go: Arc<Notify>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.read(&mut [0; 4096]).await;
            asked.notify_one();
            go.notified().await;
            let body = r#"[{"category":"boundary","type":"administrative","display_name":"Phường Bến Thành, Thành phố Hồ Chí Minh","geojson":{"type":"Polygon","coordinates":[[[106.69,10.77],[106.70,10.77],[106.70,10.78],[106.69,10.77]]]}}]"#;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all((head + body).as_bytes()).await;
        }
    });
    base
}

async fn count(sql: &'static str) -> i64 {
    let mut owner = common::owner().await;
    let found = sqlx::query_scalar(sql).fetch_one(&mut owner).await;
    found.expect("count")
}

#[tokio::test]
async fn an_outline_is_stored_although_the_visitor_has_left() {
    let mut owner = common::owner().await;
    sqlx::query(r#"DELETE FROM "GeoBoundary" WHERE key = $1"#)
        .bind(KEY)
        .execute(&mut owner)
        .await
        .expect("clean");
    let (asked, go) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let base = slow_service(asked.clone(), go.clone()).await;
    let geo = Geo::new(Services::fake(&base).expect("base")).expect("geo");
    let app: Router = counted_routes(&geo, &common::service().await, None)
        .layer(Extension(ClientIp("203.0.113.77".into())));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });

    let mut visitor = TcpStream::connect(addr).await.expect("connect");
    let request = format!("GET {AREA} HTTP/1.1\r\nHost: x\r\n\r\n");
    visitor.write_all(request.as_bytes()).await.expect("ask");
    timeout(Duration::from_secs(5), asked.notified())
        .await
        .expect("the service is asked");
    drop(visitor);
    sleep(Duration::from_millis(300)).await;
    const STORED: &str =
        r#"SELECT count(*) FROM "GeoBoundary" WHERE key = 'ward|hồ chí minh|bến thành' AND found"#;
    assert_eq!(count(STORED).await, 0, "the service has not answered yet");
    go.notify_one();
    for _ in 0..50 {
        if count(STORED).await == 1 {
            return;
        }
        sleep(Duration::from_millis(100)).await;
    }
    panic!("the outline was asked for and counted, and is lost");
}

#[tokio::test]
async fn a_write_on_its_own_is_a_write_and_nothing_else() {
    let db = common::service().await;
    let insert = r#"INSERT INTO "GeoBoundary" (key, found, "fetchedAt") VALUES ($1, false, now())"#;
    let store = async |key: &str| {
        let query = sqlx::query(insert).bind(key.to_owned());
        query.execute(db.one_write()).await.map_err(DbError::from)
    };
    let key = format!("test|{}", eno_db::cuid());
    assert_eq!(store(&key).await.expect("insert").rows_affected(), 1);
    // The same key again fails, and the connection is still good for the next one.
    assert!(store(&key).await.is_err());
    assert!(store(&format!("{key}-2")).await.is_ok());
    for refused in [
        "BEGIN",
        "SET statement_timeout = 0",
        "TRUNCATE \"GeoBoundary\"",
    ] {
        let error = sqlx::query(refused).execute(db.one_write()).await;
        let error = error.expect_err(refused).to_string();
        assert!(error.contains("use a transaction"), "{error}");
    }
    // Through the ordinary door it is still no write at all.
    let direct = sqlx::query(insert).bind("test|x").execute(&db).await;
    assert!(
        direct
            .expect_err("a write")
            .to_string()
            .contains("not a read")
    );
}
