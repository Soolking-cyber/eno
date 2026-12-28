//! Against `oracle/read.ts`: whole pages through `readProduct`, with `fetch` answered. `ENO_LIB32_FULL=<folder>` has the full recordings,
//! unpacked.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_fetch::HangUp;
use eno_listings::new_apple::NEW_APPLE_SHOPS;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

pub(crate) fn cases(name: &str, committed: &str) -> Vec<Value> {
    let text = std::env::var("ENO_LIB32_FULL").map_or_else(
        |_| committed.to_owned(),
        |dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
    );
    let lines = text.split('\n').filter(|line| !line.is_empty());
    lines.map(|line| parse(line).unwrap()).collect()
}

pub(crate) fn page_read(v: &Value) -> PageRead {
    let name = || v["name"].as_str().map(str::to_owned);
    match v["kind"].as_str().unwrap() {
        "in" => PageRead::In {
            price: v["price"].as_f64().unwrap(),
            name: name(),
            images: serde_json::from_value(v["images"].clone()).unwrap(),
        },
        "out" => PageRead::Out { name: name() },
        "gone" => PageRead::Gone {
            status: u16::try_from(v["status"].as_u64().unwrap()).unwrap(),
        },
        _ => unknown(v["why"].as_str().unwrap()),
    }
}

fn page_cases() -> Vec<Value> {
    let committed = include_str!("../tests/fixtures/shared-lib-32-pages.jsonl");
    cases("pages", committed)
}

fn read_case(case: &Value, line: impl Fn(&str) -> Option<&'static str>) -> PageRead {
    let text = |name: &str| case[name].as_str().unwrap();
    let shop = &NEW_APPLE_SHOPS[usize::try_from(case["shop"].as_u64().unwrap()).unwrap()];
    let Some(url) = page_of_shop(shop, text("url")) else {
        return unknown("url not on the shop");
    };
    let page = &case["page"];
    if page.is_null() {
        return unknown("down");
    }
    let page = Page {
        status: u16::try_from(page["status"].as_u64().unwrap()).unwrap(),
        html: page["html"].as_str().unwrap().to_owned(),
        final_url: page["finalUrl"].as_str().unwrap().to_owned(),
    };
    judge(shop, &url, &page, text("id"), text("model"), line)
}

/// The line of a title is the recorded one: it needs `is_used_title` of another unit.
#[test]
fn pages_as_typescript() {
    let cases = page_cases();
    for case in &cases {
        let line = |_: &str| case["line"].as_str().map(|model| &*model.to_owned().leak());
        let got = read_case(case, line);
        // A number that only JavaScript reads makes the page unknown here, whatever else it says.
        let beyond = got == unknown("JSON-LD beyond what is read");
        if beyond {
            assert!(case["page"]["html"].as_str().unwrap().contains("1e400"));
        } else {
            assert_eq!(got, page_read(&case["out"]), "{case}");
        }
    }
    assert!(cases.len() > 100);
}

#[test]
fn pages_with_the_real_lines() {
    for case in page_cases() {
        let got = read_case(&case, line_of);
        let beyond = got == unknown("JSON-LD beyond what is read");
        assert!(beyond || got == page_read(&case["out"]), "{case}");
    }
}

#[test]
fn links_as_typescript() {
    let committed = include_str!("../tests/fixtures/shared-lib-32-links.jsonl");
    let cases = cases("links", committed);
    for case in &cases {
        let got = page_url_of_tracking_link(case[0].as_str());
        assert_eq!(json!(got), case[1], "{case}");
    }
    assert_eq!(cases.len(), 328);
}

/// Shops send megabytes, and the patterns look at every place of them.
#[test]
fn a_large_page_is_read_in_time() {
    let filler =
        "<div class=\"x\"><script src='/a.js'></script><meta name=a content=b> text </div>\n"
            .repeat(30_000);
    let start = std::time::Instant::now();
    assert_eq!(read_ld_page(&filler), unknown("0 JSON-LD products"));
    assert_eq!(
        read_shopdunk_page(&filler, "6980"),
        unknown("no add-to-cart button")
    );
    assert!(start.elapsed() < Duration::from_secs(20));
}

/// Soups of tags: which blocks are read, and from where to where.
#[test]
fn blocks_as_typescript() {
    let committed = include_str!("../tests/fixtures/shared-lib-32-blocks.jsonl");
    let cases = cases("blocks", committed);
    for case in &cases {
        let products = ld_products(case[0].as_str().unwrap()).unwrap();
        let names: Vec<&Value> = products.iter().map(|product| &product["name"]).collect();
        assert_eq!(json!(names), case[1], "{case}");
    }
    assert!(cases.len() > 250);
}

/// A broken page, or a hostile one, must not hold the night: twice as long may take twice the time, not four times.
#[test]
fn tags_that_never_end_cost_no_time() {
    for (piece, end) in [
        ("<script type=application/ld+json>{", ""),
        ("<script ", ""),
        ("<script ", ">"),
        ("<script type=", ">"),
        ("<script type=application/ld+json ", ""),
        ("<script></script>", ""),
    ] {
        let page = piece.repeat(4_000_000 / piece.len()) + end;
        let start = std::time::Instant::now();
        assert_eq!(read_ld_page(&page), unknown("0 JSON-LD products"));
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{piece}: {took:?}");
    }
}

#[tokio::test]
async fn a_page_is_asked_for_as_a_browser_does() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        for answer in [
            "HTTP/1.1 302 X\r\nlocation: /b?c=1\r\ncontent-length: 0\r\n\r\n",
            "HTTP/1.1 200 X\r\ncontent-length: 7\r\n\r\n\u{feff}page",
            "HTTP/1.1 404 X\r\ncontent-length: 4\r\n\r\ngone",
        ] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = [0; 4096];
            let size = stream.read(&mut got).await.unwrap();
            let text = String::from_utf8_lossy(&got[..size]).into_owned();
            kept.lock().unwrap().push(text);
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
    let page = fetch_product_page(&fetch, &format!("{base}/a"))
        .await
        .unwrap();
    assert_eq!((page.status, page.html.as_str()), (200, "page"));
    assert_eq!(page.final_url, format!("{base}/b?c=1"));
    let page = fetch_product_page(&fetch, &base).await.unwrap();
    assert_eq!((page.status, page.html.as_str()), (404, ""));
    assert!(fetch_product_page(&fetch, &base).await.is_err());
    let asked = asked.lock().unwrap();
    assert!(asked[0].contains(&format!("user-agent: {AGENT}\r\n")));
    assert!(asked[1].contains("accept-language: vi-VN,vi;q=0.9\r\n"));
}
