//! What Rust asks of the Next app on this machine. There is one [`Bridge`] in the service, and nothing else calls `/api/internal/*`.
//!
//! The contracts are `src/app/api/internal/{listing-notes,purge,push,session}/route.ts` and `src/lib/purge-request.ts`.

mod purge;
mod push;
mod session;

use std::{fmt, time::Duration};

use eno_db::Db;
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Redirects};

pub use purge::{Pattern, Purge};
pub use session::{SESSION_WAIT, SessionReply, Who};

/// One call. Next answers a full batch in well under a second.
const CALL: Bounds = Bounds::new(CALL_TIME, 64 * 1024);
const CALL_TIME: Duration = Duration::from_secs(5);
/// Of the task that repeats a refresh after the answer, for each batch: two calls, and the two pauses.
const TASK: Duration = Duration::from_secs(15);
const PAUSES_AFTER_ANSWER: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];
/// A deploy of Next is over by then.
const PAUSES_OF_NOTES: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];
const PAUSES_OF_A_JOB: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(5),
];
/// `INTERNAL_HOST` of `src/lib/api/internal-caller.ts`: under any other name Next refuses us.
const HOSTS: [&str; 5] = ["localhost", "127.0.0.1", "[::1]", "eno-vn", "eno-vn-app"];
const SECRET: &str = "x-eno-internal";
const SHORTEST_SECRET: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BridgeError {
    #[error("Next refused with {0}")]
    Refused(u16),
    #[error("Next: {0}")]
    Call(#[from] Failure),
}

impl BridgeError {
    /// Whether the same call may go better in a moment.
    fn passes(self) -> bool {
        !matches!(self, Self::Refused(status) if status < 500)
    }
}

#[derive(Clone)]
pub struct Bridge {
    fetch: Fetch,
    base: String,
    secret: String,
}

impl fmt::Debug for Bridge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Bridge")
    }
}

impl Bridge {
    /// `base`: where Next listens on this machine, such as `http://127.0.0.1:3001`. `secret`: `ENO_INTERNAL_SECRET`. A setting Next would
    /// refuse later is an error now.
    pub fn new(base: &str, secret: &str) -> Result<Self, String> {
        let base = base.trim_end_matches('/');
        let place = base.strip_prefix("http://").unwrap_or_default();
        let ours = HOSTS.iter().any(|host| {
            let port = place
                .strip_prefix(host)
                .map(|rest| rest.strip_prefix(':').ok_or(rest));
            match port {
                Some(Ok(port)) => port.parse::<u16>().is_ok(),
                Some(Err(rest)) => rest.is_empty(),
                None => false,
            }
        });
        if !ours {
            return Err(format!("Next must be at http:// and one of {HOSTS:?}"));
        }
        let secret = js_compat::text::trim(secret);
        if js_compat::text::utf16_len(secret) < SHORTEST_SECRET {
            return Err("ENO_INTERNAL_SECRET must have 32 characters or more".to_owned());
        }
        Ok(Self {
            // A push must not be repeated. Repeating a refresh is harmless, but a POST is not repeated by the client: `refresh` does that and says so in the log.
            fetch: Fetch::inside(HangUp::Fails, &[base])?,
            base: base.to_owned(),
            secret: secret.to_owned(),
        })
    }

    /// For a request, after its commit. It never fails, because the write has happened and the visitor must hear so: what did not work is
    /// logged and tried twice more after the answer. Call it inside [`Db::run_to_end`], together with the write: a visitor who leaves
    /// would otherwise end the first try, and nothing would start the others.
    pub async fn refresh(&self, db: &Db, pages: Purge) {
        let (failed, error) = self.send_all(pages.batches()).await;
        let Some(error) = error else {
            return;
        };
        if !error.passes() {
            tracing::error!(%error, "Next refuses to refresh pages: they stay old until they expire");
        } else {
            tracing::warn!(%error, batches = failed.len(), "a page refresh failed");
            let bridge = self.clone();
            let limit = TASK.saturating_mul(u32::try_from(failed.len()).unwrap_or(u32::MAX));
            db.spawn_tracked("page refresh", limit, async move {
                if let Err(error) = bridge.repeat(failed, error, &PAUSES_AFTER_ANSWER).await {
                    tracing::error!(%error, "pages stay old until they expire");
                }
            });
        }
    }

    /// For a request, after a commit that left a note about a listing (`scripts/rust-login-partner-listings.sql`): Next takes all notes there
    /// are and does what follows. Never an error, as [`refresh`](Self::refresh). Until Next has taken the note the listing keeps its cached
    /// page, so this is repeated for as long as Next may need to start again; after that Next takes the note in an hourly job.
    pub async fn take_listing_notes(&self, db: &Db) {
        let Err(error) = self.ask_for_notes().await else {
            return;
        };
        tracing::warn!(%error, "Next did not take the notes about listings");
        let bridge = self.clone();
        let limit = PAUSES_OF_NOTES.iter().map(|pause| *pause + CALL_TIME).sum();
        db.spawn_tracked("listing notes", limit, async move {
            let mut last = error;
            for pause in PAUSES_OF_NOTES {
                if !last.passes() {
                    break;
                }
                tokio::time::sleep(pause).await;
                match bridge.ask_for_notes().await {
                    Ok(()) => return,
                    Err(error) => last = error,
                }
            }
            tracing::error!(error = %last, "a listing that was taken down waits for the hourly job of Next: its page, search, webhooks");
        });
    }

    async fn ask_for_notes(&self) -> Result<(), BridgeError> {
        self.post("listing-notes", "{}".to_owned()).await
    }

    /// For a job, after its commits: tried again three times within about ten seconds, and then the job's failure.
    pub async fn refresh_or_fail(&self, pages: Purge) -> Result<(), BridgeError> {
        match self.send_all(pages.batches()).await {
            (_, None) => Ok(()),
            (failed, Some(error)) => self.repeat(failed, error, &PAUSES_OF_A_JOB).await,
        }
    }

    async fn repeat(
        &self,
        mut batches: Vec<String>,
        mut error: BridgeError,
        pauses: &[Duration],
    ) -> Result<(), BridgeError> {
        for pause in pauses {
            if !error.passes() {
                break;
            }
            tokio::time::sleep(*pause).await;
            match self.send_all(batches).await {
                (_, None) => return Ok(()),
                (failed, Some(again)) => (batches, error) = (failed, again),
            }
        }
        Err(error)
    }

    /// Every batch is tried. Returns those that failed and the last reason, a passing one before one that will not pass.
    async fn send_all(&self, batches: Vec<String>) -> (Vec<String>, Option<BridgeError>) {
        let mut failed = Vec::new();
        let mut reason: Option<BridgeError> = None;
        for batch in batches {
            if let Err(error) = self.send(&batch).await {
                failed.push(batch);
                if !reason.is_some_and(BridgeError::passes) {
                    reason = Some(error);
                }
            }
        }
        (failed, reason)
    }

    async fn send(&self, batch: &str) -> Result<(), BridgeError> {
        self.post("purge", batch.to_owned()).await
    }

    async fn post(&self, route: &str, body: String) -> Result<(), BridgeError> {
        let call = Call::post(format!("{}/api/internal/{route}", self.base))
            .body("application/json", body)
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
    use std::sync::{Arc, Mutex};

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    const WORD: &str = "0123456789abcdef0123456789abcdef";

    /// Next with these statuses, one after another, then 200. Keeps the heads and bodies it got.
    async fn next(statuses: &'static [u16]) -> (Bridge, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        tokio::spawn(async move {
            let mut statuses = statuses.iter();
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = String::new();
                while !(got.ends_with("]}") || got.ends_with("\r\n{}")) {
                    let mut piece = [0; 65536];
                    let Ok(size @ 1..) = stream.read(&mut piece).await else {
                        break;
                    };
                    got.push_str(std::str::from_utf8(&piece[..size]).unwrap());
                }
                kept.lock().unwrap().push(got);
                let status = statuses.next().unwrap_or(&200);
                let answer = format!("HTTP/1.1 {status} X\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        (Bridge::new(&base, WORD).unwrap(), asked)
    }

    fn one() -> Purge {
        let mut pages = Purge::default();
        pages.path("/schools");
        pages
    }

    #[test]
    fn a_setting_next_would_refuse_is_an_error_at_the_start() {
        for base in [
            "http://127.0.0.1:3001",
            "http://eno-vn:8080/",
            "http://eno-vn-app",
            "http://[::1]:3001",
        ] {
            assert!(Bridge::new(base, WORD).is_ok(), "{base}");
        }
        for base in [
            "https://eno.vn",
            "http://eno.vn",
            "http://eno-vn.evil.test",
            "http://127.0.0.1.evil.test:80",
            "http://eno-vn-bridge:8080",
            "http://eno-vn:123456",
            "eno-vn:8080",
        ] {
            assert!(Bridge::new(base, WORD).is_err(), "{base}");
        }
        for secret in ["", &WORD[1..], &format!(" {} ", &WORD[1..])] {
            assert!(Bridge::new("http://eno-vn:8080", secret).is_err());
        }
    }

    #[tokio::test]
    async fn a_refresh_is_asked_for_as_next_expects_it() {
        let (bridge, asked) = next(&[]).await;
        bridge.refresh_or_fail(one()).await.unwrap();
        bridge.refresh_or_fail(Purge::default()).await.unwrap();
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        let (head, body) = asked[0].split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("POST /api/internal/purge HTTP/1.1"));
        assert!(head.contains(&format!("x-eno-internal: {WORD}")));
        assert!(!head.to_lowercase().contains("authorization"));
        assert_eq!(body, r#"{"paths":["/schools"],"patterns":[],"tags":[]}"#);
    }

    #[tokio::test]
    async fn a_job_repeats_only_what_failed_and_only_what_can_pass() {
        for (statuses, calls, result) in [
            (&[503, 500][..], 3, Ok(())),
            (&[503; 9], 4, Err(BridgeError::Refused(503))),
            (&[400; 9], 1, Err(BridgeError::Refused(400))),
        ] {
            let (bridge, asked) = next(statuses).await;
            let pauses = [Duration::ZERO; 3];
            let (failed, error) = bridge.send_all(one().batches()).await;
            let got = bridge.repeat(failed, error.unwrap(), &pauses).await;
            assert_eq!(got, result);
            assert_eq!(asked.lock().unwrap().len(), calls);
        }
        let (bridge, asked) = next(&[200, 503]).await;
        let mut many = Purge::default();
        for n in 0..4000 {
            many.path(&format!("/listings/{n}"));
        }
        let batches = many.batches();
        assert_eq!(batches.len(), 2);
        let (failed, _) = bridge.send_all(batches.clone()).await;
        assert_eq!(failed, batches[1..]);
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_request_does_not_fail_with_its_refresh() {
        let config = eno_db::DbConfig::new("postgres://nobody@127.0.0.1:1/none").unwrap();
        let db = Db::open(&config).unwrap();
        let (bridge, asked) = next(&[503]).await;
        bridge.refresh(&db, one()).await;
        assert_eq!(asked.lock().unwrap().len(), 1);
        // The repeat is waited for when the service stops.
        assert!(db.shutdown(Duration::from_secs(5)).await);
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn notes_are_asked_for_again_until_they_are_taken() {
        let config = eno_db::DbConfig::new("postgres://nobody@127.0.0.1:1/none").unwrap();
        // A refusal that will not pass is not repeated.
        for (statuses, calls) in [(&[200][..], 1), (&[503, 200], 2), (&[403, 200], 1)] {
            let db = Db::open(&config).unwrap();
            let (bridge, asked) = next(statuses).await;
            bridge.take_listing_notes(&db).await;
            assert_eq!(asked.lock().unwrap().len(), 1);
            assert!(db.shutdown(Duration::from_secs(5)).await);
            assert_eq!(asked.lock().unwrap().len(), calls);
            assert!(asked.lock().unwrap()[0].starts_with("POST /api/internal/listing-notes "));
        }
    }
}
