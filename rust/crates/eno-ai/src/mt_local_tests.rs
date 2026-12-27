//! Replays `mt-local.jsonl`, which `oracle/local.ts` recorded from TypeScript, against two servers on this machine.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
};

use serde_json::json;

use super::*;

const CASES: &str = include_str!("../tests/fixtures/mt-local.jsonl");

#[derive(Default)]
struct World {
    case: Value,
    seen: Vec<Value>,
}

type Shared = Arc<Mutex<World>>;

fn serve(mut stream: TcpStream, name: &str, world: &Shared) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut head = line.split(' ').map(str::to_owned);
    let (method, path) = (head.next().unwrap(), head.next().unwrap());
    let (mut length, mut kind) = (0, Value::Null);
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        let Some((key, value)) = line.trim().split_once(": ") else {
            break;
        };
        match key.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap(),
            "content-type" => kind = value.into(),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let path = path.split('?').next().unwrap();
    let body = String::from_utf8(body).unwrap();
    let act = {
        let mut world = world.lock().unwrap();
        world.seen.push(json!([name, method, path, kind, body]));
        world.case[name].clone()
    };
    if act["hang"] == true {
        // Until the other side goes.
        let _ = stream.read(&mut [0]);
        return;
    }
    let status = act["status"].as_u64().unwrap_or(200);
    let body = act["body"].as_str().unwrap_or_default();
    let length = if status == 204 {
        String::new()
    } else {
        format!("content-length: {}\r\n", body.len())
    };
    let answer = format!("HTTP/1.1 {status} X\r\n{length}connection: close\r\n\r\n{body}");
    let _ = stream.write_all(answer.as_bytes());
}

fn server(name: &'static str, world: &Shared) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let world = world.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let world = world.clone();
            std::thread::spawn(move || serve(stream.unwrap(), name, &world));
        }
    });
    address
}

#[tokio::test]
async fn as_in_typescript() {
    let world = Shared::default();
    let (shared, chat) = (server("shared", &world), server("chat", &world));
    let (slash, path) = (format!("{shared}/"), format!("{shared}/mt?x=1"));
    let (shared, chat) = (shared.as_str(), chat.as_str());
    let client = |name: &str| match name {
        "both" => MtLocal::new(Some(shared), Some(chat)),
        "shared" => MtLocal::new(Some(shared), None),
        "chat" => MtLocal::new(None, Some(chat)),
        "none" => MtLocal::new(None, None),
        "same" => MtLocal::new(Some(shared), Some(shared)),
        "empty" => MtLocal::new(Some(""), Some(chat)),
        "slash" => MtLocal::new(Some(&slash), None),
        "path" => MtLocal::new(Some(&path), Some("")),
        other => panic!("{other}"),
    };
    let mut seen = 0;
    for line in CASES.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        *world.lock().unwrap() = World {
            case: c.clone(),
            seen: Vec::new(),
        };
        let client = client(c["mod"].as_str().unwrap());
        assert_eq!(client.configured(), c["configured"] == true, "{line}");
        let texts: Vec<String> = serde_json::from_value(c["texts"].clone()).unwrap();
        let timeout = c["timeout"].as_i64().unwrap();
        let started = Instant::now();
        let answer = client.translate(
            &texts,
            c["source"].as_str().unwrap(),
            c["target"].as_str().unwrap(),
            timeout,
            c["interactive"] == true,
            c["shortOk"] == true,
        );
        let answer = answer.await.map(|answer| {
            let rejects = answer.rejects.iter();
            let rejects: serde_json::Map<_, _> = rejects
                .map(|(reason, n)| (reason.as_str().to_owned(), json!(n)))
                .collect();
            json!({ "values": answer.values, "rejects": rejects })
        });
        // Texts are compared, so the order of the reasons counts.
        assert_eq!(json!(answer).to_string(), c["out"].to_string(), "{line}");
        assert_eq!(json!(world.lock().unwrap().seen), c["seen"], "{line}");
        let limit = u64::try_from(timeout).unwrap() + 500;
        assert!(started.elapsed() < Duration::from_millis(limit), "{line}");
        seen += 1;
    }
    assert!(seen > 35, "{seen}");
}

#[tokio::test]
async fn an_address_that_is_none_is_no_answer() {
    let client = MtLocal::new(Some("eno-mt:8088"), None);
    assert!(client.configured());
    let texts = ["xin chào".to_owned()];
    let answer = client.translate(&texts, "vi", "en", 1000, false, false);
    assert_eq!(answer.await, None);
}
