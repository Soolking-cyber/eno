//! `src/lib/classroom/safety.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! A harm flag reaches a person: every admin gets a short alert that holds no word of what the learner said.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::limits::AgeBand;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_send::mail::{MailMessage, send_mail_once};
use futures_util::future::join_all;
use js_compat::text::trim;
use serde_json::{Map, Value, json};

const OP: &str = "classroom.safety.alert";

fn context(session_id: Option<&str>) -> Map<String, Value> {
    let mut ctx = Map::new();
    ctx.insert("op".into(), json!(OP));
    if let Some(id) = session_id {
        ctx.insert("sessionId".into(), json!(id));
    }
    ctx
}

fn thrown(message: String) -> ErrorInfo {
    ErrorInfo {
        name: Some("Error".into()),
        message,
        stack: None,
    }
}

/// Never fails: a mail that does not go out is logged, and the flag is already in the database. The same session is told of under the
/// same key each time, so Resend sends it once.
pub async fn alert_safety_team(app: &Cx, session_id: &str) {
    let admins = app.config.get("ADMIN_EMAILS").unwrap_or_default();
    let to: Vec<&str> = admins
        .split(',')
        .map(trim)
        .filter(|a| !a.is_empty())
        .collect();
    // Never silent: with no address set, the log says loudly that no person was told.
    if to.is_empty() {
        let message = "classroom: a safety flag with no ADMIN_EMAILS to alert";
        log_error(thrown(message.into()), context(Some(session_id)));
    }
    let base = app
        .config
        .get("NEXT_PUBLIC_APP_URL")
        .unwrap_or("https://eno.vn");
    let link = format!("{base}/admin/classroom");
    let sends: Vec<_> = to
        .iter()
        .enumerate()
        .map(|(i, address)| {
            let message = MailMessage {
                to: (*address).to_owned(),
                subject: "eno Classroom: a session was flagged for a learner’s safety".into(),
                text: Some(format!(
                    "A learner mentioned harm or danger in an eno Classroom session.\n\nReview it (admins only): {link}\nSession: {session_id}"
                )),
                html: format!(
                    "<p>A learner mentioned harm or danger in an eno Classroom session.</p><p><a href=\"{link}\">Review it on /admin/classroom</a> (admins only).</p><p>Session: {session_id}</p>"
                ),
                ..MailMessage::default()
            };
            let key = format!("classroom-safety-{session_id}-{i}");
            let cx = app.clone();
            async move {
                send_mail_once(&cx, &message, &key, false).await;
            }
        })
        .collect();
    // All at once, and to their end even when the caller goes away.
    let all = async move {
        join_all(sends).await;
        Ok::<_, DbError>(())
    };
    if let Err(error) = app.db.run_to_end(all).await {
        log_error(thrown(error.to_string()), context(None));
    }
}

/// Our own words for a turn flagged for harm whose reply could not be used.
#[must_use]
pub fn safety_reply(age_band: AgeBand) -> &'static str {
    if age_band == AgeBand::Adult {
        "Thank you for telling me. If you are in danger, please reach out to someone you trust or to local emergency services."
    } else {
        "Thank you for telling me. That sounds important. Please talk to a grown-up you trust, like a parent or a teacher."
    }
}

/// The same words in Vietnamese, said first: for a child or a beginner, who may not follow the English.
#[must_use]
pub fn safety_support(age_band: AgeBand, level: &str) -> Option<&'static str> {
    let child = matches!(age_band, AgeBand::ChildYoung | AgeBand::Child);
    if !child && level != "A1" && level != "A2" {
        return None;
    }
    Some(match age_band {
        AgeBand::Adult => {
            "Cảm ơn bạn đã chia sẻ. Nếu bạn đang gặp nguy hiểm, hãy tìm đến người bạn tin tưởng hoặc gọi cấp cứu."
        }
        AgeBand::Teen => {
            "Cảm ơn bạn đã kể. Hãy nói với một người lớn bạn tin tưởng, như bố mẹ hoặc thầy cô."
        }
        AgeBand::ChildYoung | AgeBand::Child => {
            "Cảm ơn con đã kể. Hãy nói với một người lớn con tin tưởng, như bố mẹ hoặc thầy cô."
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{Arc, Mutex};

    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{Db, DbConfig};
    use eno_fetch::{Fetch, HangUp};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn band(word: &str) -> AgeBand {
        match word {
            "child-young" => AgeBand::ChildYoung,
            "child" => AgeBand::Child,
            "teen" => AgeBand::Teen,
            _ => AgeBand::Adult,
        }
    }

    #[test]
    fn the_kind_words_are_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-safety.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "safety" {
                let age = band(case[1][0].as_str().unwrap());
                let level = case[1][1].as_str().unwrap();
                let ours = json!([safety_reply(age), safety_support(age, level)]);
                assert_eq!(ours, case[2], "{line}");
                seen += 1;
            }
        }
        assert!(seen > 20, "{seen}");
    }

    /// A stand-in for Resend: every request is kept, each is answered as sent.
    async fn resend() -> (String, Arc<Mutex<Vec<Value>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
        let keep = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut heard = Vec::new();
                let (head, body) = loop {
                    assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
                    let text = String::from_utf8_lossy(&heard).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let size = head.lines().find_map(|l| {
                        let (name, value) = l.split_once(": ")?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.parse::<usize>().unwrap())
                    });
                    if body.len() >= size.unwrap_or(0) {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                let key = head.lines().find_map(|l| {
                    let (name, value) = l.split_once(": ")?;
                    name.eq_ignore_ascii_case("idempotency-key")
                        .then(|| value.to_owned())
                });
                let mail: Value = serde_json::from_str(&body).unwrap();
                keep.lock().unwrap().push(json!({
                    "to": mail["to"], "subject": mail["subject"], "text": mail["text"], "html": mail["html"], "key": key,
                }));
                let answer = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 10\r\nconnection: close\r\n\r\n{\"id\":\"1\"}";
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        (url, asked)
    }

    #[tokio::test]
    async fn every_admin_is_told_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-safety.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] != "alert" {
                continue;
            }
            let (url, asked) = resend().await;
            let mut settings = vec![
                ("RESEND_API_KEY".to_owned(), "k".repeat(20)),
                ("RESEND_BASE_URL".to_owned(), url.clone()),
            ];
            for (name, at) in [("ADMIN_EMAILS", 0), ("NEXT_PUBLIC_APP_URL", 1)] {
                if let Some(value) = case[1][at].as_str() {
                    settings.push((name.to_owned(), value.to_owned()));
                }
            }
            let db = DbConfig::new("postgresql://x@127.0.0.1:9/none").unwrap();
            let cx = Cx {
                db: Db::open(&db).unwrap(),
                fetch: Fetch::inside(HangUp::Fails, &[&url]).unwrap(),
                bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
                storage: None,
                config: Arc::new(Config::new(settings)),
            };
            alert_safety_team(&cx, case[1][2].as_str().unwrap()).await;
            let mut got = asked.lock().unwrap().clone();
            got.sort_by_key(|mail| mail["key"].as_str().unwrap().to_owned());
            assert_eq!(Value::Array(got), case[2], "{line}");
            seen += 1;
        }
        assert!(seen > 5, "{seen}");
    }
}
