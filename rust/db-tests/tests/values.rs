mod common;

use eno_db::{DbTime, float15};
use sqlx::types::time::{OffsetDateTime, PrimitiveDateTime};

/// 15 digits is what the server prints for node-postgres, on every kind of value.
#[tokio::test]
async fn float15_equals_the_servers_text() {
    let mut db = common::owner().await;
    sqlx::query("SET extra_float_digits = 0")
        .execute(&mut db)
        .await
        .expect("set");
    let rows: Vec<(f64, String)> = sqlx::query_as(
        "SELECT v, v::text FROM (SELECT (random() - 0.5) * power(10, (random() * 40 - 20)::int) AS v FROM generate_series(1, 50000)) x",
    )
    .fetch_all(&mut db)
    .await
    .expect("rows");
    let mut changed = 0;
    for (value, text) in rows {
        assert_eq!(
            float15(value),
            text.parse::<f64>().expect("number"),
            "{text}"
        );
        changed += usize::from(float15(value) != value);
    }
    assert!(changed > 10_000, "the samples must need the rounding");
}

#[tokio::test]
async fn a_written_time_reads_back_equal() {
    let mut db = common::owner().await;
    for _ in 0..200 {
        let now = DbTime::now();
        let back: DbTime = sqlx::query_scalar("SELECT $1::timestamp(3)")
            .bind(now)
            .fetch_one(&mut db)
            .await
            .expect("time");
        assert_eq!(back, now);
    }
    // The untruncated clock is what goes wrong: Postgres rounds it, often up.
    let mut differs = false;
    for _ in 0..200 {
        let now = OffsetDateTime::now_utc();
        let raw = PrimitiveDateTime::new(now.date(), now.time());
        let back: PrimitiveDateTime =
            sqlx::query_scalar("SELECT $1::timestamp(3)")
                .bind(raw)
                .fetch_one(&mut db)
                .await
                .expect("time");
        differs |= DbTime::from(back) != DbTime::from(raw);
    }
    assert!(differs);
}
