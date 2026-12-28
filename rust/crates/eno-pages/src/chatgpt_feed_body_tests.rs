//! The cache of the ChatGPT feed, event by event as the TypeScript `chatgptFeedBody` went (`w/area-feeds-1/oracle/cache.ts`).

use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use tokio::{sync::oneshot, task::JoinHandle};

use super::*;

type Built = Result<Arc<str>, FeedError>;
type Builds = Arc<Mutex<Vec<Option<oneshot::Sender<Built>>>>>;

/// The fixture, or the full recording when `FEEDS_FULL` names the directory it was unpacked into.
fn scenarios() -> String {
    match std::env::var("FEEDS_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/cache.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/area-feeds-1-cache.jsonl").to_owned(),
    }
}

/// Only its task tracker is used; nothing listens there.
fn db() -> Db {
    let config = DbConfig::new("postgres://nobody@127.0.0.1:9/none").unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

/// Asks in a task of its own, with a build that counts itself when it starts and ends when the test says so.
fn ask(cache: &Arc<BodyCache>, db: &Db, builds: &Builds, exclude_mock: bool) -> JoinHandle<Built> {
    let (cache, db, builds) = (Arc::clone(cache), db.clone(), Arc::clone(builds));
    let build = async move {
        let (finish, end) = oneshot::channel();
        builds.lock().unwrap().push(Some(finish));
        end.await.unwrap()
    };
    tokio::spawn(async move { cache.body(&db, exclude_mock, build).await })
}

fn finish(builds: &Builds, index: usize, body: Option<&str>) {
    let sender = builds.lock().unwrap()[index].take().unwrap();
    let built = body.map(Arc::from).ok_or(FeedError::Edition);
    assert!(sender.send(built).is_ok());
}

/// Lets every task run as far as it can, without letting the paused clock move on by itself.
async fn settle() {
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
}

async fn replay(db: &Db, line: usize, events: &[Value]) {
    let cache = Arc::<BodyCache>::default();
    let builds = Builds::default();
    let mut waiting = Vec::new();
    let mut requests = 0;
    for (step, event) in events.iter().enumerate() {
        let at = format!("scenario {line}, event {step}: {event}");
        match event[0].as_str().unwrap() {
            "get" => {
                let exclude_mock = event[1].as_bool().unwrap();
                waiting.push((requests, ask(&cache, db, &builds, exclude_mock)));
                requests += 1;
            }
            "wait" => {
                tokio::time::advance(Duration::from_millis(event[1].as_u64().unwrap())).await;
            }
            "finish" => {
                let index = usize::try_from(event[1].as_u64().unwrap()).unwrap();
                finish(&builds, index, event[2].as_str());
            }
            other => panic!("{other}"),
        }
        settle().await;
        let [.., started, answers] = event.as_array().unwrap().as_slice() else {
            panic!("{at}");
        };
        assert_eq!(
            json!(builds.lock().unwrap().len()),
            *started,
            "builds, {at}"
        );
        let mut answered = Vec::new();
        let mut still = Vec::new();
        for (request, asked) in waiting {
            if asked.is_finished() {
                let body = asked.await.unwrap().ok();
                answered.push(json!([request, body.as_deref()]));
            } else {
                still.push((request, asked));
            }
        }
        waiting = still;
        assert_eq!(Value::Array(answered), *answers, "answers, {at}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_cache_keeps_and_builds_as_typescript_does() {
    let db = db();
    let mut count = 0;
    for (line, scenario) in scenarios().lines().enumerate() {
        let events: Vec<Value> = serde_json::from_str(scenario).unwrap();
        replay(&db, line + 1, &events).await;
        count += 1;
    }
    println!("cache scenarios: {count}");
    assert!(count >= 60, "{count}");
}

#[tokio::test(start_paused = true)]
async fn a_caller_who_leaves_does_not_end_the_build() {
    let (db, cache, builds) = (db(), Arc::<BodyCache>::default(), Builds::default());
    let first = ask(&cache, &db, &builds, true);
    settle().await;
    let second = ask(&cache, &db, &builds, true);
    settle().await;
    first.abort();
    settle().await;
    finish(&builds, 0, Some("kept\n"));
    assert_eq!(&*second.await.unwrap().unwrap(), "kept\n");
    let third = ask(&cache, &db, &builds, true).await.unwrap();
    assert_eq!(&*third.unwrap(), "kept\n");
    assert_eq!(builds.lock().unwrap().len(), 1);
}
