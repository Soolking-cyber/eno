use super::*;
use crate::categories::tests::{cx, no_database};

fn category(slug: &str, live: i64) -> SerializedCategory {
    SerializedCategory {
        id: slug.to_owned(),
        name: slug.to_owned(),
        name_vi: format!("vi {slug}"),
        slug: slug.to_owned(),
        icon: String::new(),
        color: String::new(),
        description: Default::default(),
        verified_count: live,
    }
}

#[test]
fn six_live_shelves_that_are_not_retired() {
    let mut all = vec![category("empty", 0), category("pets", 9)];
    all.extend((0..8).map(|i| category(&format!("c{i}"), 1)));
    let slugs: Vec<String> = shortcuts(all).into_iter().map(|c| c.slug).collect();
    assert_eq!(slugs, ["c0", "c1", "c2", "c3", "c4", "c5"]);
}

#[tokio::test]
async fn a_database_that_fails_gives_two_empty_rows_and_a_post_is_a_204() {
    let cx = cx(
        no_database().await,
        &[
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ],
    );
    let response = get(State(cx.clone())).await;
    assert_eq!(response.headers()["cache-control"], CACHE);
    assert_eq!(
        response.headers()["content-type"],
        "application/json;charset=utf-8"
    );
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(&body[..], br#"{"trending":[],"categories":[]}"#);
    for body in ["nope", r#"{"q":5}"#, "null", "", r#"{"q":"sofa"}"#] {
        let request = Request::new(axum::body::Body::from(body));
        let client = ClientIp("203.0.113.1".into());
        let status = post(State(cx.clone()), Extension(client), request).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
}
