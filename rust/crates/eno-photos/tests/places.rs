//! Who gets a place, and what is said when there is none or the program fails. In a process of its own: the places are of the process.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};
use std::{env, fs};

use eno_photos::{ONE_REQUEST, PhotoError, Photos, for_one_request};
use tokio::sync::Mutex;

static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// A photo process that does this instead.
fn does(name: &str, script: &str) -> Photos {
    let file = env::temp_dir().join(format!("eno-photos-{}-{name}", std::process::id()));
    fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    Photos::at(file)
}

fn unavailable<T: std::fmt::Debug>(got: Result<T, PhotoError>) -> String {
    match got.unwrap_err() {
        PhotoError::Unavailable(why) => why,
        refused @ PhotoError::Refused(_) => panic!("called a bad photo: {refused:?}"),
    }
}

#[tokio::test]
async fn a_process_that_is_killed_or_fails_says_nothing_about_the_photo() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let why = unavailable(does("killed", "kill -9 $$").probe(b"photo").await);
    assert!(why.contains("signal: 9"), "{why}");
    let why = unavailable(does("fails", "echo oh >&2; exit 3").probe(b"photo").await);
    assert!(why.contains("exit status: 3: oh"), "{why}");
    unavailable(Photos::at("/no/such/program".into()).probe(b"photo").await);
}

/// The clock stands still but for the limits.
#[tokio::test(start_paused = true)]
async fn out_of_time_and_without_a_place_nothing_is_said_about_the_photo() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let slow = does("slow", "exec sleep 600");
    // Two at a time, a minute each, and nobody waits longer than half of one.
    let eight = [(); 8].map(|()| slow.probe(b"photo"));
    let [a, b, c, d, e, f, g, h] = eight;
    let said = tokio::join!(a, b, c, d, e, f, g, h);
    let said = [
        said.0, said.1, said.2, said.3, said.4, said.5, said.6, said.7,
    ];
    let said = said.map(unavailable);
    let of = |why: &str| said.iter().filter(|said| *said == why).count();
    let (late, none) = (of("a photo took too long"), of("no free place for a photo"));
    assert_eq!((late, none), (2, 6), "{said:?}");
}

/// However many steps a request has, and however long each of them may take.
#[tokio::test(start_paused = true)]
async fn all_steps_of_one_request_end_together() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let slow = does("steps", "exec sleep 600");
    let began = tokio::time::Instant::now();
    let said = for_one_request(async {
        let mut said = Vec::new();
        for _ in 0..5 {
            said.push(unavailable(slow.probe(b"photo").await));
        }
        said
    });
    let said = said.await;
    let took = began.elapsed();
    assert!(
        took >= ONE_REQUEST && took < ONE_REQUEST + Duration::from_secs(1),
        "{took:?}"
    );
    let (late, none) = ("a photo took too long", "no time left for a photo");
    assert_eq!(said, [late, late, none, none, none]);
    // And the next request has a time of its own.
    let after = tokio::time::Instant::now();
    unavailable(slow.probe(b"photo").await);
    assert!(after.elapsed() >= Duration::from_secs(60));
}

#[tokio::test]
async fn timers_and_logos_leave_a_place_for_people() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let slow = does("timer", "exec sleep 30");
    let timers: Vec<_> = (0..4)
        .map(|n| {
            let slow = slow.clone();
            tokio::spawn(async move {
                if n % 2 == 0 {
                    slow.for_timers().probe(b"photo").await.map(drop)
                } else {
                    slow.logo("<svg/>", 96).await.map(drop)
                }
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let started = Instant::now();
    let person = does("person", "exit 3");
    for _ in 0..3 {
        unavailable(person.probe(b"photo").await);
    }
    let waited = started.elapsed();
    for timer in timers {
        timer.abort();
    }
    assert!(waited < Duration::from_secs(15), "{waited:?}");
}

/// Six guests whose photos take as long as they may, and somebody who is signed in.
#[tokio::test]
async fn guests_leave_a_place_for_whoever_is_signed_in() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let slow = does("guest", "exec sleep 30").for_guests();
    let guests: Vec<_> = (0..6)
        .map(|_| {
            let slow = slow.clone();
            tokio::spawn(async move {
                let began = Instant::now();
                (unavailable(slow.probe(b"photo").await), began.elapsed())
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let started = Instant::now();
    let person = does("signed-in", "exit 3");
    for _ in 0..3 {
        let why = unavailable(person.probe(b"photo").await);
        assert!(why.contains("exit status: 3"), "{why}");
    }
    assert!(started.elapsed() < Duration::from_secs(6));
    // One after the other, eight seconds each, and nobody waits longer than half a minute for a place.
    let mut ends = Vec::new();
    for guest in guests {
        ends.push(guest.await.unwrap());
    }
    let late = ends
        .iter()
        .filter(|(why, _)| why == "a photo took too long");
    let first = late.clone().map(|(_, took)| *took).min().unwrap();
    assert!((3..=5).contains(&late.count()), "{ends:?}");
    assert!(first < Duration::from_secs(12), "{ends:?}");
}

/// The program is not even started.
#[tokio::test]
async fn a_jpeg_with_a_thousand_scans_is_refused_by_its_markers() {
    let photo = [&b"\xff\xd8"[..], &b"\xff\xda\x00\x02".repeat(1000)].concat();
    let refused = Photos::at("/no/such/program".into()).probe(&photo).await;
    assert!(
        matches!(refused, Err(PhotoError::Refused(_))),
        "{refused:?}"
    );
}

/// Whatever the process says, what is stored for everybody to see is a WebP.
#[tokio::test]
async fn what_is_no_webp_never_comes_back() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let says = r#"printf '\060\000\000\000{"Drawn":{"width":100,"height":50,"channels":3}}<html>'"#;
    let made = does("html", says);
    // As a picture for the next step it passes: the process reads that one itself.
    assert_eq!(
        made.on_white(b"photo", 9, 9).await.unwrap().bytes,
        b"<html>"
    );
    unavailable(made.webp(b"photo", 82).await);
    unavailable(made.small_webp(b"photo", 2000, 85).await);
}
