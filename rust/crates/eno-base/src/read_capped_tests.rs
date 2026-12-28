#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpListener;

use eno_fetch::{Bounds, Fetch, HangUp};

use super::*;

/// Sends these pieces as the answer to one call.
async fn reply(pieces: &[String], bytes: usize) -> Result<Reply, Failure> {
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", gate.local_addr().unwrap());
    let pieces: Vec<Vec<u8>> = pieces
        .iter()
        .map(|piece| piece.chars().map(|c| u8::try_from(c).unwrap()).collect())
        .collect();
    std::thread::spawn(move || {
        let (mut line, _) = gate.accept().unwrap();
        let mut asked = Vec::new();
        while !asked.ends_with(b"\r\n\r\n") {
            let mut part = [0; 1024];
            let read = line.read(&mut part).unwrap();
            assert!(read > 0);
            asked.extend_from_slice(&part[..read]);
        }
        for piece in pieces {
            // The reader may have hung up.
            if line.write_all(&piece).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&at]).unwrap();
    fetch
        .get(&at, None, Bounds::new(Duration::from_secs(5), bytes))
        .await
}

fn hex(body: Result<Option<Bytes>, Failure>) -> Option<String> {
    let body = body.unwrap()?;
    Some(body.iter().map(|b| format!("{b:02x}")).collect())
}

/// `oracle/read.ts` read the same answers of a raw server with the TypeScript.
#[tokio::test]
async fn reads_what_the_typescript_reads() {
    type Case = (Vec<String>, usize, Option<String>, Option<String>);
    let cases = include_str!("../tests/fixtures/shared-lib_core-5-read.jsonl");
    let mut count = 0;
    for line in cases.lines() {
        let (pieces, max, capped, prefix): Case = serde_json::from_str(line).unwrap();
        for bound in [1000, max] {
            let res = reply(&pieces, bound).await.unwrap();
            assert_eq!(hex(read_capped(res, max).await), capped, "{bound} {line}");
            let res = reply(&pieces, bound).await.unwrap();
            assert_eq!(hex(read_prefix(res, max).await), prefix, "{bound} {line}");
        }
        count += 1;
    }
    assert_eq!(count, 108);
}

#[tokio::test]
async fn a_broken_answer_is_an_error() {
    let cut = ["HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n", "abc"].map(str::to_owned);
    let res = reply(&cut, 1000).await.unwrap();
    assert_eq!(read_capped(res, 10).await, Err(Failure::Cut));
    let res = reply(&cut, 10).await.unwrap();
    assert_eq!(read_prefix(res, 10).await, Err(Failure::Cut));
    // What was asked for had arrived before.
    let res = reply(&cut, 3).await.unwrap();
    assert_eq!(hex(read_prefix(res, 3).await).as_deref(), Some("616263"));
}
