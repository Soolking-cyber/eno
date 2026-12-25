mod common;

use std::time::{Duration, Instant};

use eno_db::{BoxFuture, DbError, DbErrorKind, DbTime, Isolation, LockKey, TxOptions, cuid};
use sqlx::Row;

const FIRST: &str = r#"SELECT id FROM "Listing" ORDER BY id OFFSET $1 LIMIT 1"#;

async fn listing(n: i64) -> String {
    let mut db = common::owner().await;
    sqlx::query_scalar(FIRST)
        .bind(n)
        .fetch_one(&mut db)
        .await
        .expect("a listing")
}

async fn views(id: &str) -> i32 {
    let mut db = common::owner().await;
    sqlx::query_scalar(r#"SELECT views FROM "Listing" WHERE id = $1"#)
        .bind(id)
        .fetch_one(&mut db)
        .await
        .expect("views")
}

fn set_views<'t>(
    tx: &'t mut eno_db::Tx,
    id: String,
    views: i32,
) -> BoxFuture<'t, Result<(), DbError>> {
    Box::pin(async move {
        // updatedAt: a view is not an edit
        sqlx::query(r#"UPDATE "Listing" SET views = $2 WHERE id = $1"#)
            .bind(id)
            .bind(views)
            .execute(&mut **tx)
            .await?;
        Ok(())
    })
}

#[tokio::test]
async fn ok_commits_and_err_rolls_back() {
    let db = common::service().await;
    let id = listing(1).await;
    let a = id.clone();
    db.transaction(move |tx| set_views(tx, a, 7001))
        .await
        .expect("commit");
    assert_eq!(views(&id).await, 7001);
    let a = id.clone();
    let result: Result<(), DbError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                set_views(tx, a, 1).await?;
                Err(sqlx::Error::RowNotFound.into())
            })
        })
        .await;
    assert_eq!(result.expect_err("err").kind(), DbErrorKind::NotFound);
    assert_eq!(views(&id).await, 7001);
}

/// The visitor closes the page: axum drops the handler future while the transaction is open.
#[tokio::test]
async fn a_dropped_request_still_commits() {
    let db = common::service().await;
    let id = listing(2).await;
    let a = id.clone();
    let request = db.transaction(move |tx| {
        Box::pin(async move {
            set_views(tx, a.clone(), 7100).await?;
            tokio::time::sleep(Duration::from_millis(400)).await;
            set_views(tx, a, 7101).await
        })
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(100), request)
            .await
            .is_err()
    );
    assert!(
        db.shutdown(Duration::from_secs(5)).await,
        "shutdown waits for it"
    );
    assert_eq!(views(&id).await, 7101);
}

/// Without the task the same drop stops the work half way: this is what the helper prevents.
#[tokio::test]
async fn a_plain_sqlx_transaction_is_lost_when_dropped() {
    let db = common::service().await;
    let id = listing(3).await;
    let before = views(&id).await;
    let request = async {
        let mut tx = db.pool().begin().await.expect("begin");
        // updatedAt: a view is not an edit
        sqlx::query(r#"UPDATE "Listing" SET views = 7200 WHERE id = $1"#)
            .bind(&id)
            .execute(&mut *tx)
            .await
            .expect("update");
        tokio::time::sleep(Duration::from_millis(400)).await;
        tx.commit().await.expect("commit");
    };
    assert!(
        tokio::time::timeout(Duration::from_millis(100), request)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(views(&id).await, before);
}

#[tokio::test]
async fn five_seconds_end_an_idle_and_a_busy_transaction() {
    let db = common::service().await;
    let id = listing(4).await;
    let (a, b) = (id.clone(), id.clone());
    let before = views(&id).await;
    let start = Instant::now();
    let idle = db.transaction(move |tx| {
        Box::pin(async move {
            set_views(tx, a, 1).await?;
            tokio::time::sleep(Duration::from_secs(20)).await;
            Ok::<_, DbError>(())
        })
    });
    let busy = db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::query("SELECT pg_sleep(20)")
                .execute(&mut **tx)
                .await?;
            Ok::<_, DbError>(())
        })
    });
    let (idle, busy) = tokio::join!(idle, busy);
    let took = start.elapsed();
    assert_eq!(
        idle.expect_err("idle").kind(),
        DbErrorKind::TransactionTimeout
    );
    assert_eq!(
        busy.expect_err("busy").kind(),
        DbErrorKind::TransactionTimeout
    );
    assert!((4900..7500).contains(&took.as_millis()), "{took:?}");

    // The server let go of the row too: another writer gets it at once.
    let start = Instant::now();
    db.transaction(move |tx| set_views(tx, b, before))
        .await
        .expect("row is free");
    assert!(start.elapsed() < Duration::from_secs(1));
}

/// The limit is Postgres's own: it holds when this process cannot act.
#[tokio::test]
async fn the_server_enforces_the_limit_and_a_longer_one_can_be_asked_for() {
    let db = common::service().await;
    let shown = db
        .transaction(|tx| {
            Box::pin(async move {
                let row = sqlx::query("SELECT current_setting('transaction_timeout')")
                    .fetch_one(&mut **tx)
                    .await?;
                Ok::<String, DbError>(row.get(0))
            })
        })
        .await;
    assert_eq!(shown.expect("setting"), "5s");
    let options = TxOptions {
        limit: Duration::from_secs(8),
        ..TxOptions::default()
    };
    let slow = db
        .transaction_with(options, |tx| {
            Box::pin(async move {
                sqlx::query("SELECT pg_sleep(6)").execute(&mut **tx).await?;
                Ok::<_, DbError>(())
            })
        })
        .await;
    assert!(slow.is_ok(), "{slow:?}");
    let after: String = sqlx::query_scalar("SELECT current_setting('transaction_timeout')")
        .fetch_one(db.pool())
        .await
        .expect("setting");
    assert_eq!(after, "0", "the limit ends with its transaction");
}

/// Prisma resolves here with nothing saved (measured on the prisma8 branch). This must be an error.
#[tokio::test]
async fn a_swallowed_failure_is_not_a_success() {
    let db = common::service().await;
    let id = listing(5).await;
    let before = views(&id).await;
    let a = id.clone();
    let result = db
        .transaction(move |tx| {
            Box::pin(async move {
                set_views(tx, a, 9999).await?;
                let _ = sqlx::query("SELECT 1 / 0").execute(&mut **tx).await;
                Ok::<_, DbError>(())
            })
        })
        .await;
    assert_eq!(
        result.expect_err("aborted").kind(),
        DbErrorKind::TransactionAborted
    );
    assert_eq!(views(&id).await, before);
}

#[tokio::test]
async fn a_panic_rolls_back_and_leaves_the_pool_usable() {
    let db = common::service().await;
    let id = listing(6).await;
    let before = views(&id).await;
    let a = id.clone();
    let result: Result<(), DbError> = db
        .transaction(move |tx| {
            Box::pin(async move {
                set_views(tx, a, 1).await?;
                panic!("planted");
            })
        })
        .await;
    assert_eq!(result.expect_err("panic").kind(), DbErrorKind::Panicked);
    assert_eq!(views(&id).await, before);
    db.transaction(move |tx| set_views(tx, id, before))
        .await
        .expect("usable");
}

#[tokio::test]
async fn failures_have_the_kinds_callers_test_for() {
    let db = common::service().await;
    let id = listing(7).await;
    let change = |listing: String, id: String| {
        let db = db.clone();
        async move {
            db.transaction(move |tx| {
                Box::pin(async move {
                    sqlx::query(r#"INSERT INTO "PriceChange" (id, "listingId", "oldPrice", "newPrice", "createdAt") VALUES ($1, $2, 1, 2, $3)"#)
                        .bind(id)
                        .bind(listing)
                        .bind(DbTime::now())
                        .execute(&mut **tx)
                        .await?;
                    Ok::<_, DbError>(())
                })
            })
            .await
        }
    };
    let own = cuid();
    change(id.clone(), own.clone()).await.expect("first");
    let twice = change(id, own.clone()).await.expect_err("same id");
    assert_eq!(twice.kind(), DbErrorKind::UniqueViolation);
    assert_eq!(twice.constraint(), Some("PriceChange_pkey"));
    // Postgres's own text has the value: "Key (id)=(cm…) already exists". Ours must not.
    assert!(!format!("{twice} {twice:?}").contains(&own));
    let orphan = change("nobody".into(), cuid())
        .await
        .expect_err("no listing");
    assert_eq!(orphan.kind(), DbErrorKind::ForeignKeyViolation);
}

#[tokio::test]
async fn a_serializable_conflict_is_retryable() {
    let db = common::service().await;
    let (a, b) = (listing(8).await, listing(9).await);
    let options = TxOptions {
        isolation: Isolation::Serializable,
        ..TxOptions::default()
    };
    // Each reads what the other writes: one of the two must fail.
    let run = |read: String, write: String| {
        let db = db.clone();
        async move {
            db.transaction_with(options, move |tx| {
                Box::pin(async move {
                    let seen: i32 =
                        sqlx::query_scalar(r#"SELECT views FROM "Listing" WHERE id = $1"#)
                            .bind(read)
                            .fetch_one(&mut **tx)
                            .await?;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    set_views(tx, write, seen + 1).await
                })
            })
            .await
        }
    };
    let (x, y) = tokio::join!(run(a.clone(), b.clone()), run(b, a));
    let failed = [x, y]
        .into_iter()
        .filter_map(Result::err)
        .collect::<Vec<_>>();
    assert_eq!(failed.len(), 1);
    assert!(failed[0].is_retryable(), "{:?}", failed[0]);
}

#[tokio::test]
async fn the_two_lock_hashes_are_the_ones_typescript_uses() {
    let db = common::service().await;
    let other = common::service().await;
    for key in [
        LockKey::text("teacher:abc"),
        LockKey::extended("eno-classroom-session:abc"),
    ] {
        let (held, wanted) = (key.clone(), key.clone());
        let twin = match &key {
            LockKey::Text(k) => LockKey::extended(k.clone()),
            LockKey::Extended(k) => LockKey::text(k.clone()),
        };
        let second = other.clone();
        db.transaction(move |tx| {
            Box::pin(async move {
                tx.lock(&held).await?;
                let taken = second
                    .transaction(move |tx| Box::pin(async move { tx.try_lock(&wanted).await }))
                    .await;
                assert!(!taken?, "the same key is taken");
                let free = second
                    .transaction(move |tx| Box::pin(async move { tx.try_lock(&twin).await }))
                    .await;
                assert!(free?, "the other hash of the same words is another lock");
                Ok::<_, DbError>(())
            })
        })
        .await
        .expect("locks");
        let again = other
            .transaction(move |tx| Box::pin(async move { tx.try_lock(&key).await }))
            .await;
        assert!(again.expect("after"), "free after the transaction");
    }
}

/// A network that goes silent: `silent` stops the bytes of every connection that is open at that moment.
async fn proxy(silent: tokio::sync::watch::Receiver<bool>) -> u16 {
    let server = common::url("postgres");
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
async fn through_proxy(silent: tokio::sync::watch::Receiver<bool>) -> eno_db::Db {
    let port = proxy(silent).await;
    let url = common::url("eno_rust_bench");
    let (login, rest) = url.split_once('@').expect("a login");
    let (_, database) = rest.split_once('/').expect("a database");
    let config = eno_db::DbConfig::new(&format!("{login}@127.0.0.1:{port}/{database}"))
        .and_then(|c| c.max_connections(1))
        .expect("config");
    eno_db::Db::connect(&config).await.expect("connect")
}

#[tokio::test]
async fn a_rate_limit_on_a_silent_connection_answers_and_gives_its_place_back() {
    let (silence, silent) = tokio::sync::watch::channel(false);
    let db = through_proxy(silent).await;
    // The pool is still testing the connection that `connect` used: silence in that moment is the one case left open.
    tokio::time::sleep(Duration::from_millis(300)).await;
    silence.send(true).expect("silence");
    let started = Instant::now();
    let window = eno_db::Window::minutes(10);
    assert!(db.rate_limit("gate-silent", "a", 5, window).await.success);
    let waited = started.elapsed().as_secs();
    assert!((12..20).contains(&waited), "{waited} s");
    db.kv()
        .set("gate-silent", &1, Some(Duration::from_secs(60)))
        .await
        .expect("a fresh connection");
    assert!(started.elapsed() < Duration::from_secs(25));
    drop(silence);
}

#[tokio::test]
async fn a_silent_connection_gives_its_place_back() {
    let (silence, silent) = tokio::sync::watch::channel(false);
    // Kept to the end: without a sender every later connection would be silent too.
    let silence = std::sync::Arc::new(silence);
    let silencer = silence.clone();
    let db = through_proxy(silent).await;
    let id = listing(9).await;
    let before = views(&id).await;
    let a = id.clone();
    let started = Instant::now();
    let limit = Duration::from_secs(1);
    let options = TxOptions {
        limit,
        ..TxOptions::default()
    };
    let result = db
        .transaction_with(options, move |tx| {
            Box::pin(async move {
                set_views(tx, a, before + 1).await?;
                silencer.send(true).expect("silence");
                Ok::<_, DbError>(())
            })
        })
        .await;
    assert_eq!(
        result.err().map(|e| e.kind()),
        Some(DbErrorKind::TransactionTimeout)
    );
    assert!(started.elapsed() < limit * 4, "{:?}", started.elapsed());
    // The only place in the pool: the next request gets a fresh connection, and the row was not changed.
    let a = id.clone();
    db.transaction(move |tx| set_views(tx, a, before + 2))
        .await
        .expect("the next request");
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(views(&id).await, before + 2);
    drop(silence);
}
