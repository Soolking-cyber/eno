//! What a person hears on their devices goes out from Next, which has the keys of the push services and the addresses of the devices.

use eno_fetch::{Call, Redirects};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{Bridge, BridgeError, CALL, SECRET};

impl Bridge {
    /// Hands a push to Next, once and after the commit. `push` and `delivery` are `PushInput` and `PushDelivery` of `src/lib/push.ts`.
    ///
    /// ⛔ Never call it again for the same push: without an answer nobody knows whether Next has it, and a device must not ring twice.
    ///
    /// # Errors
    /// Next refused it, or gave no answer. For the log.
    pub async fn push(&self, to: Uuid, push: Value, delivery: Value) -> Result<(), BridgeError> {
        let body = json!({ "to": to, "push": push, "delivery": delivery });
        self.hand_over("push", body).await
    }

    /// Asks Next to set the number on the icon of this person's iPhones.
    ///
    /// # Errors
    /// As [`Bridge::push`].
    pub async fn sync_badge(&self, to: Uuid) -> Result<(), BridgeError> {
        self.hand_over("push", json!({ "to": to })).await
    }

    /// Tells Next of a message just saved, once and after the commit: the shop's welcome, the teacher's bell and the way back to WhatsApp are
    /// its work. `before`: the time of the thread's last message until then, as TypeScript writes it.
    ///
    /// # Errors
    /// As [`Bridge::push`].
    pub async fn message_sent(&self, message: &str, before: &str) -> Result<(), BridgeError> {
        self.hand_over("chat", json!({ "sent": message, "before": before }))
            .await
    }

    /// Tells Next of a thread just begun: the seller hears of the first one about a listing. It does so once for each thread.
    ///
    /// # Errors
    /// As [`Bridge::push`].
    pub async fn thread_begun(&self, thread: &str) -> Result<(), BridgeError> {
        self.hand_over("chat", json!({ "began": thread })).await
    }

    /// Tells Next that an offer on a fixed price was refused in this thread. It looks whether that is so, and has counted when this returns.
    ///
    /// # Errors
    /// As [`Bridge::push`].
    pub async fn fixed_price_offer(&self, buyer: Uuid, thread: &str) -> Result<(), BridgeError> {
        self.hand_over("chat", json!({ "fixedPriceOfferBy": buyer, "in": thread }))
            .await
    }

    async fn hand_over(&self, door: &str, body: Value) -> Result<(), BridgeError> {
        let call = Call::post(format!("{}/api/internal/{door}", self.base))
            .body("application/json", body.to_string())
            .secret(SECRET, &self.secret)
            .redirects(Redirects::HandBack);
        let reply = self.fetch.send(call, CALL).await?;
        if reply.ok() {
            Ok(())
        } else {
            Err(BridgeError::Refused(reply.status()))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        time::Duration,
    };

    use super::*;

    /// Takes every request, and gives the answer or hangs up.
    fn next(answer: Option<&'static str>) -> (Bridge, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (send, asked) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut got = String::new();
                while !got.ends_with('}') {
                    let mut piece = [0; 4096];
                    let size = stream.read(&mut piece).unwrap();
                    if size == 0 {
                        break;
                    }
                    got.push_str(std::str::from_utf8(&piece[..size]).unwrap());
                }
                if let Some(answer) = answer {
                    let _ = stream.write_all(answer.as_bytes());
                }
                if send.send(got).is_err() {
                    return;
                }
            }
        });
        (Bridge::new(&base, &"s".repeat(32)).unwrap(), asked)
    }

    #[tokio::test]
    async fn a_push_is_handed_over_as_next_reads_it() {
        let ok = "HTTP/1.1 200 X\r\nContent-Length: 0\r\n\r\n";
        let (bridge, asked) = next(Some(ok));
        let to = Uuid::from_u128(7);
        let push = json!({ "title": { "vi": "a", "en": "b" } });
        bridge.push(to, push, json!({})).await.unwrap();
        bridge.sync_badge(to).await.unwrap();
        let wait = Duration::from_secs(5);
        let first = asked.recv_timeout(wait).unwrap();
        let (head, body) = first.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("POST /api/internal/push HTTP/1.1"));
        assert!(head.contains(&format!("x-eno-internal: {}", "s".repeat(32))));
        let expected =
            json!({ "to": to, "push": { "title": { "vi": "a", "en": "b" } }, "delivery": {} });
        assert_eq!(serde_json::from_str::<Value>(body).unwrap(), expected);
        let second = asked.recv_timeout(wait).unwrap();
        assert!(second.ends_with(&format!(r#"{{"to":"{to}"}}"#)));
    }

    /// `src/app/api/internal/next-calls.test.ts` sends the same file through the proxy and the routes of Next.
    #[tokio::test]
    async fn every_call_is_the_one_that_next_is_tested_with() {
        let calls = include_str!("../../../contract/fixtures/next-calls.json");
        let calls: Vec<Value> = serde_json::from_str(calls).unwrap();
        let (bridge, asked) = next(Some("HTTP/1.1 200 X\r\nContent-Length: 0\r\n\r\n"));
        let row = "cm5a1b2c3d4e5f6g7h8i9j0k1";
        let person = Uuid::from_u128(0x4000_8000_0000_0000_00b1);
        bridge
            .message_sent(row, "2026-01-02T03:04:05.006Z")
            .await
            .unwrap();
        bridge.thread_begun(row).await.unwrap();
        bridge.fixed_price_offer(person, row).await.unwrap();
        bridge.sync_badge(person).await.unwrap();
        let push = json!({ "title": "A", "body": "B", "url": format!("/messages/{row}"), "tag": format!("convo-{row}") });
        bridge.push(person, push, json!({})).await.unwrap();
        assert_eq!(calls.len(), 5);
        for call in calls {
            let got = asked.recv_timeout(Duration::from_secs(5)).unwrap();
            let (head, body) = got.split_once("\r\n\r\n").unwrap();
            let door = call["door"].as_str().unwrap();
            assert!(
                head.starts_with(&format!("POST /api/internal/{door} HTTP/1.1")),
                "{head}"
            );
            assert!(
                head.contains(&format!("x-eno-internal: {}", "s".repeat(32))),
                "{head}"
            );
            assert_eq!(serde_json::from_str::<Value>(body).unwrap(), call["body"]);
        }
    }

    #[tokio::test]
    async fn a_push_without_an_answer_is_not_sent_again() {
        for answer in [None, Some("HTTP/1.1 503 X\r\nContent-Length: 0\r\n\r\n")] {
            let (bridge, asked) = next(answer);
            let sent = bridge.push(Uuid::nil(), json!({ "title": "x" }), json!({}));
            assert!(sent.await.is_err());
            assert!(asked.recv_timeout(Duration::from_secs(5)).is_ok());
            assert!(asked.recv_timeout(Duration::from_millis(1500)).is_err());
        }
    }
}
