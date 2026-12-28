#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::net::TcpListener;

use eno_fetch::HangUp;
use serde_json::json;

use super::*;
use crate::facebook_connect::tests::{Log, Service, call_cases, calls, config, config_of, logged};

/// Asks a service of the test: `base` is what came before the path of GoTrue's settings.
fn probe(settings: &Config, service: &Service) -> FacebookProbe {
    let probe = FacebookProbe::new(settings, service.fetch.clone());
    let mut inner = Arc::into_inner(probe.0).unwrap();
    if let Some((url, _)) = &mut inner.settings {
        *url = url.replace("https://sb.eno.vn", &service.url);
    }
    FacebookProbe(Arc::new(inner))
}

fn usual() -> Config {
    config(&[
        ("NEXT_PUBLIC_SUPABASE_URL", "https://sb.eno.vn"),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ])
}

/// How long the answer still holds, in seconds.
fn holds(probe: &FacebookProbe) -> u64 {
    let answer = probe.0.known().answer.unwrap();
    (answer.until - Instant::now()).as_secs_f64().round() as u64
}

fn end(probe: &FacebookProbe) {
    probe.0.known().answer.as_mut().unwrap().until = Instant::now();
}

#[tokio::test]
async fn every_answer_means_what_it_means_in_typescript() {
    let service = Service::start();
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    for case in call_cases("probe") {
        service.answers(&case["answers"]);
        let probe = probe(&config_of(&case["env"]), &service);
        assert_eq!(json!(probe.enabled().await), case["got"], "{case}");
        let host = "https://sb.eno.vn";
        assert_eq!(service.asked(), calls(&case, host), "{case}");
        let lines = log.take();
        assert_eq!(lines, logged(&case["log"]), "{case}");
        assert_eq!(holds(&probe), if lines.is_empty() { 600 } else { 60 });
        // Kept: nobody is asked again.
        assert_eq!(Some(probe.enabled().await), probe.cached());
        assert_eq!(service.asked().len(), 0);
    }
}

#[tokio::test]
async fn callers_share_a_question_and_a_page_never_waits() {
    let service = Service::start();
    service.answers(&json!({ "settings": { "body": "{\"external\":{\"facebook\":true}}" } }));
    let probe = probe(&usual(), &service);
    assert_eq!((probe.cached(), probe.cached()), (None, None));
    // A caller that leaves does not stop it.
    {
        let mut gone = std::pin::pin!(probe.enabled());
        std::future::poll_fn(|cx| {
            let _ = gone.as_mut().poll(cx);
            std::task::Poll::Ready(())
        })
        .await;
    }
    let answers = tokio::join!(probe.enabled(), probe.enabled(), probe.enabled());
    assert_eq!(answers, (true, true, true));
    assert_eq!(probe.cached(), Some(true));
    assert_eq!(service.asked().len(), 1);

    // An answer that has ended is not given again, also while the next one is on its way.
    end(&probe);
    service.answers(&json!({ "settings": { "status": 500 } }));
    assert_eq!(probe.cached(), None);
    assert!(!probe.enabled().await);
    assert_eq!(service.asked().len(), 1);
}

#[tokio::test]
async fn without_a_key_it_is_off_and_nobody_is_asked() {
    let probe = FacebookProbe::new(&config(&[]), Fetch::public().unwrap());
    // As in TypeScript: the first look finds nothing kept.
    assert_eq!((probe.cached(), probe.cached()), (None, Some(false)));
    end(&probe);
    assert!(!probe.enabled().await);
    assert_eq!(holds(&probe), 600);
}

#[tokio::test]
async fn a_silent_service_is_off_for_a_minute() {
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", silent.local_addr().unwrap());
    let settings = config(&[
        ("NEXT_PUBLIC_SUPABASE_URL", &url),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ]);
    let probe = FacebookProbe::new(&settings, Fetch::inside(HangUp::Fails, &[&url]).unwrap());
    let started = Instant::now();
    assert!(!probe.enabled().await);
    let took = started.elapsed().as_millis();
    assert!((1400..3000).contains(&took), "{took}");
    assert_eq!(
        log.take(),
        ["[facebook] settings probe failed name=TimeoutError"]
    );
    assert_eq!(holds(&probe), 60);
}
