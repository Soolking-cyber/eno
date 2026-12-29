//! Whether calls are on for whoever asks, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server on a real connection.

mod common;
mod signed_in;

use eno_calls::server_config::reset_calls_config_cache;
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Executor};
use tokio::net::{TcpListener, TcpStream};

const PATH: &str = "/api/calls/config";
const RELAY: &str = "ENO_RS_CALLS_RELAY";

async fn connect(stand: &Stand, relay: Option<&str>) -> Line {
    let more: Vec<_> = relay.map(|relay| (RELAY, relay)).into_iter().collect();
    let service = server_with(stand, &more);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, service).await });
    Line(TcpStream::connect(address).await.expect("connect"))
}

/// The switch as somebody of the team would set it. The service has kept the row before for a while, so that is forgotten too.
async fn set(mode: &str, cohort: &[&str], video: bool, relay: &str) {
    let cohort = cohort.join(",");
    run([
        "DELETE FROM call_config".to_owned(),
        format!(
            "INSERT INTO call_config (id, mode, cohort, video, relay) VALUES (1, '{mode}', '{{{cohort}}}', {video}, '{relay}')"
        ),
    ])
    .await;
    reset_calls_config_cache();
}

/// Whether calls are on for these people, and with a camera; that each answer names whom it is for, and that nobody may keep it.
async fn on_for(line: &mut Line, people: &[(&str, &str)]) -> Vec<(bool, bool)> {
    let mut on = Vec::new();
    for (id, token) in people {
        let mut both = Vec::new();
        for by in [By::App(token), By::Browser(token), By::Pieces(token)] {
            let answer = line.get(PATH, by).await;
            assert_eq!(answer.status, 200, "{}", answer.body);
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
            let said: Value = serde_json::from_str(&answer.body).expect("json");
            assert_eq!(
                (&said["userId"], &said["protocolVersion"]),
                (&json!(id), &json!(2))
            );
            both.push((said["enabled"] == true, said["video"] == true));
        }
        both.dedup();
        assert_eq!(
            both.len(),
            1,
            "a session that comes another way gets another answer"
        );
        on.push(both[0]);
    }
    on
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn calls_are_on_for_whom_the_switch_names() {
    seed().await;
    let stand = Stand::start().await;
    let tokens = [ALPHA, BETA, STAFF].map(|id| (id, stand.sign_in(id)));
    let people = tokens.each_ref().map(|(id, token)| (*id, token.as_str()));
    let off = (false, false);
    let mut line = connect(&stand, Some("cloudflare")).await;

    run(["DELETE FROM call_config".to_owned()]).await;
    reset_calls_config_cache();
    assert_eq!(on_for(&mut line, &people).await, [off; 3], "no row");
    set("off", &[ALPHA], true, "cloudflare").await;
    assert_eq!(on_for(&mut line, &people).await, [off; 3], "off");
    set("staff", &[ALPHA], true, "cloudflare").await;
    assert_eq!(
        on_for(&mut line, &people).await,
        [off, off, (true, true)],
        "staff"
    );
    set("beta", &[ALPHA], true, "cloudflare").await;
    assert_eq!(
        on_for(&mut line, &people).await,
        [(true, true), off, (true, true)],
        "beta"
    );
    set("all", &[], false, "cloudflare").await;
    assert_eq!(
        on_for(&mut line, &people).await,
        [(true, false); 3],
        "all, sound alone"
    );
    set("all", &[], true, "eno").await;
    assert_eq!(
        on_for(&mut line, &people).await,
        [off; 3],
        "a relay that is not there"
    );

    // A guest: the same whatever the switch says.
    set("all", &[], true, "cloudflare").await;
    let guest = line.get(PATH, By::Nobody).await;
    let expected = r#"{"enabled":false,"video":false,"protocolVersion":2,"userId":null}"#;
    assert_eq!((guest.status, guest.body.as_str()), (200, expected));
    line.send("HEAD", PATH, By::App(people[0].1)).await;
    assert_eq!(line.answer(false).await.status, 200);

    // Next has no key of the relay, and a settings file that does not say.
    let mut without = connect(&stand, Some("none")).await;
    assert_eq!(on_for(&mut without, &people).await, [off; 3], "no relay");
    for unsaid in [None, Some(""), Some("yes")] {
        let mut line = connect(&stand, unsaid).await;
        assert_eq!(line.get(PATH, By::Nobody).await.status, 404, "{unsaid:?}");
        assert_eq!(line.get("/api/me", By::Nobody).await.status, 200);
    }

    // The switch cannot be read: off, and no error.
    let mut owner = common::owner().await;
    for column in ["mode", "cohort", "video", "relay", "id"] {
        let right = format!("SELECT ({column}) ON call_config");
        let taken = format!("REVOKE {right} FROM eno_rust");
        owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
        reset_calls_config_cache();
        let answers = on_for(&mut line, &people).await;
        let back = format!("GRANT {right} TO eno_rust");
        owner.execute(AssertSqlSafe(back)).await.expect("grant");
        assert_eq!(answers, [off; 3], "without {column}");
    }
    reset_calls_config_cache();
    assert_eq!(on_for(&mut line, &people).await, [(true, true); 3]);
    run(["DELETE FROM call_config".to_owned()]).await;
    run(CLEAR.map(str::to_owned)).await;
}
