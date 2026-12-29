#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use serde_json::json;
use tokio::time::sleep;

use super::*;
use crate::ucp_http::tests::{cx, sql, throwaway};

fn fine() -> Outcome {
    Outcome {
        status: 200,
        body: json!({ "id": "chk_1" }),
        keep: true,
    }
}

async fn code(db: &Db, key: &str, run: impl Future<Output = Outcome> + Send + 'static) -> Value {
    let said = idempotent(db, "p", key, "{}", run).await.outcome;
    json!([said.status, said.body["messages"][0]["code"]])
}

/// The keys the TypeScript server writes, so that both can answer one platform (note, section 7).
#[test]
fn hashes_as_typescript() {
    assert_eq!(sha("k1"), "arnx6499M4j0-dWG9m6Z_VQIDfLERvDlhmiwnAihbdA");
    let scope = "https://agent.example/.well-known/ucp POST /api/ucp/checkout-sessions";
    assert_eq!(sha(scope), "7OZqG1SaEMaakBn5o-HLaPTraCbr2qZctwNovwFih1Q");
    assert_eq!(sha(""), "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU");
}

#[tokio::test]
async fn without_its_storage_nothing_runs() {
    let cx = cx("postgres://nobody@127.0.0.1:9/none");
    let run = async { panic!("it ran") };
    let said = code(&cx.db, "k", run).await;
    assert_eq!(said, json!([503, "idempotency_unavailable"]));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_at_once_a_visitor_who_leaves_and_a_panic() {
    let Cxs { db } = Cxs::new().await;
    // The second one comes while the first one runs.
    let slow = async {
        sleep(Duration::from_millis(400)).await;
        fine()
    };
    let late = async {
        sleep(Duration::from_millis(150)).await;
        code(&db, "both", async { fine() }).await
    };
    let (first, second) = tokio::join!(code(&db, "both", slow), late);
    assert_eq!(first, json!([200, null]));
    assert_eq!(second, json!([409, "idempotency_in_progress"]));

    // The visitor leaves: it runs to its end, and its answer is there for the retry.
    let ran = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&ran);
    let run = async move {
        sleep(Duration::from_millis(300)).await;
        counted.fetch_add(1, Ordering::SeqCst);
        fine()
    };
    let left = tokio::time::timeout(
        Duration::from_millis(150),
        idempotent(&db, "p", "left", "{}", run),
    );
    assert!(left.await.is_err());
    sleep(Duration::from_millis(600)).await;
    let again = idempotent(&db, "p", "left", "{}", async { panic!("it ran again") }).await;
    assert!(again.replayed);
    assert_eq!(again.outcome, fine());
    assert_eq!(ran.load(Ordering::SeqCst), 1);

    // After a panic the claim is gone, and nothing is stored.
    let said = code(&db, "panic", async { panic!("on purpose") }).await;
    assert_eq!(said, json!([500, "internal_error"]));
    assert_eq!(
        code(&db, "panic", async { fine() }).await,
        json!([200, null])
    );
}

struct Cxs {
    db: Db,
}

impl Cxs {
    async fn new() -> Self {
        let cx = throwaway();
        sql(&cx, "DELETE FROM kv_store WHERE key LIKE 'ucp:idem:%'").await;
        Self { db: cx.db }
    }
}
