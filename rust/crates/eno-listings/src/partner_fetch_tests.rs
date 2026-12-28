use std::sync::Mutex;

use serde::Deserialize;
use serde_json::json;

use super::*;

/// A made-up shop: what each address answers. An address that is not there is a 404.
pub(super) struct Pages {
    pages: Map<String, Value>,
    asked: Mutex<Vec<String>>,
    rests: Mutex<usize>,
}

impl Pages {
    pub(super) fn rest(&self) {
        *self.rests.lock().unwrap() += 1;
    }

    pub(super) fn answer(&self, url: &str) -> Result<Answer, Failure> {
        self.asked.lock().unwrap().push(url.to_owned());
        let page = self.pages.get(url).cloned().unwrap_or(json!({ "s": 404 }));
        if page.get("gone").is_some() {
            return Err(Failure::Unreachable);
        }
        let header = |name: &str| {
            let headers = page.get("h")?.as_object()?;
            let found = headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name));
            found
                .and_then(|(_, v)| v.as_str())
                .map(|v| v.trim().to_owned())
        };
        let status = page.get("s").and_then(Value::as_u64).unwrap_or(200);
        let body = page.get("b").and_then(Value::as_str).unwrap_or_default();
        Ok(Answer {
            status: u16::try_from(status).unwrap(),
            ok: (200..300).contains(&status),
            total_pages: header("x-wp-totalpages"),
            total: header("x-wp-total"),
            body: if page.get("cut").is_some() {
                Err(Failure::Cut)
            } else {
                Ok(body.strip_prefix('\u{feff}').unwrap_or(body).to_owned())
            },
        })
    }
}

#[derive(Deserialize)]
struct Case {
    cfg: StoreConfig,
    limit: usize,
    pages: Map<String, Value>,
    out: Value,
    asked: Vec<String>,
    rests: usize,
}

/// The recording, or with `SHARED_LIB_37_FULL=<folder>` the full one, unpacked.
fn recorded(name: &str, short: &str) -> String {
    std::env::var("SHARED_LIB_37_FULL").map_or_else(
        |_| short.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}")).unwrap(),
    )
}

/// Recorded by `oracle/fetch.ts`: the answer, every address in the order it was asked, and how often the shop was left in peace.
async fn compare(name: &str, short: &str, least: usize) {
    let text = recorded(name, short);
    let fetch = Fetch::public().unwrap();
    let (mut run, mut products, mut wrong) = (0, 0, Vec::new());
    for line in text.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let pages = Pages {
            pages: case.pages,
            asked: Mutex::default(),
            rests: Mutex::default(),
        };
        let shop = Shop {
            fetch: &fetch,
            cfg: Arc::new(case.cfg),
            limit: case.limit,
            recorded: Some(&pages),
        };
        let out = shop.read().await.ok().map(|read| {
            products += read.products.len();
            let rows = read.products.iter().map(|p| {
                json!({
                    "domain": p.domain, "externalId": p.external_id, "name": p.name, "price": p.price,
                    "url": p.url, "images": p.images, "desc": p.desc, "inStock": p.in_stock,
                })
            });
            json!({
                "products": rows.collect::<Vec<_>>(), "complete": read.complete,
                "seen": read.seen_external_ids,
            })
        });
        let out = parse(&stringify(&out).unwrap()).unwrap();
        let theirs = parse(&stringify(&case.out).unwrap()).unwrap();
        let rests = *pages.rests.lock().unwrap();
        let asked = std::mem::take(&mut *pages.asked.lock().unwrap());
        if (&out, &asked, rests) != (&theirs, &case.asked, case.rests) {
            wrong.push(format!(
                "case {run}\n ours   {out}\n theirs {theirs}\n rests {rests} {} asked alike {}",
                case.rests,
                asked == case.asked
            ));
        }
        run += 1;
    }
    println!(
        "{name}: {run} shops, {products} products, {} differ",
        wrong.len()
    );
    let count = wrong.len();
    wrong.truncate(4);
    assert!(
        run >= least && count == 0,
        "{run} {count}\n{}",
        wrong.join("\n")
    );
}

#[tokio::test]
async fn woocommerce_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-woo.jsonl");
    compare("woo.jsonl", short, 50).await;
}

#[tokio::test]
async fn haravan_and_sapo_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-haravan.jsonl");
    compare("haravan.jsonl", short, 60).await;
}

#[tokio::test]
async fn sitemaps_and_product_pages_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-pages.jsonl");
    compare("pages.jsonl", short, 50).await;
}

/// A shop that names one picture several times.
#[tokio::test]
async fn a_repeated_picture_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-repeats.jsonl");
    compare("repeats.jsonl", short, 30).await;
}

#[tokio::test]
async fn collections_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-crawl.jsonl");
    compare("crawl.jsonl", short, 60).await;
}

/// Recorded by `oracle/pure.ts`; a line without an answer threw.
#[test]
fn clean_as_typescript() {
    let short = include_str!("../tests/fixtures/shared-lib-37-clean.jsonl");
    let (mut run, mut threw) = (0, 0);
    for line in recorded("shared-lib-37-clean.jsonl", short).lines() {
        let case: Vec<String> = serde_json::from_str(line).unwrap();
        assert_eq!(clean(&case[0]).ok(), case.get(1).cloned(), "{line}");
        run += 1;
        threw += usize::from(case.len() == 1);
    }
    println!("clean: {run} texts, {threw} throw");
    assert!(run > 1000 && threw > 10);
    // Decision 27: JavaScript finds a function under this name.
    assert_eq!(
        clean("a &constructor; b").as_deref(),
        Ok("a &constructor; b")
    );
}

#[test]
fn may_reconcile_as_typescript() {
    type Row = (usize, usize, bool, Option<usize>, Option<f64>, bool);
    let mut run = 0;
    for line in include_str!("../tests/fixtures/shared-lib-37-reconcile.jsonl").lines() {
        let (matched, active_held, complete, rows, fraction, answer): Row =
            serde_json::from_str(line).unwrap();
        let usual = Floors::default();
        let floors = Floors {
            min_rows: rows.unwrap_or(usual.min_rows),
            min_fraction: fraction.unwrap_or(usual.min_fraction),
        };
        let read = Reconcile {
            matched,
            active_held,
            complete,
        };
        assert_eq!(may_reconcile(read, floors), answer, "{line}");
        run += 1;
    }
    assert!(run > 1900);
}

#[test]
fn every_pattern_compiles() {
    for p in [&LOC, &HREF, &IMAGE_ATTRIBUTE, &PHOTO_FILE, &NOT_A_PHOTO] {
        assert!(p.is_ok());
    }
}

// What `ld_json_blocks` and `og_images` stand for.
pattern!(
    LD_JSON,
    r"<script[^>]+application\/ld\+json[^>]*>([\s\S]*?)<\/script>",
    "i"
);
pattern!(
    OG_IMAGE,
    r#"<meta[^>]+property=["']og:image["'][^>]+content=["']([^"']+)["']"#,
    "i"
);

/// Every sequence of up to four pieces, and longer ones from a fixed generator.
#[test]
fn the_two_readers_find_what_their_patterns_find() {
    const SCRIPT: [&str; 10] = [
        "<script",
        "<SCRIPT ",
        "application/ld+json",
        " Application/LD+JSON",
        ">",
        "</script>",
        "</Script>",
        "x é",
        "<ſcript ",
        "\n",
    ];
    const META: [&str; 12] = [
        "<meta",
        "<META ",
        "property=\"og:image\"",
        " property='OG:image\"",
        "content=\"",
        " Content='",
        "a",
        "\"",
        "'",
        ">",
        "ſé",
        " property=",
    ];
    let (mut run, mut found) = (0, [0, 0]);
    let mut check = |text: &str| {
        let folded = as_js_folds(text);
        let blocks = ld_json_blocks(&folded, text);
        assert_eq!(blocks, all(&LD_JSON, &folded, text), "{text:?}");
        let images = og_images(&folded, text);
        assert_eq!(images, all(&OG_IMAGE, &folded, text), "{text:?}");
        run += 1;
        found[0] += blocks.len();
        found[1] += images.len();
    };
    let mut seed = 7_u32;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % below
    };
    for pieces in [&SCRIPT[..], &META[..]] {
        for length in 0..=4 {
            for mut n in 0..pieces.len().pow(length) {
                let mut text = String::new();
                for _ in 0..length {
                    text.push_str(pieces[n % pieces.len()]);
                    n /= pieces.len();
                }
                check(&text);
            }
        }
        for _ in 0..10_000 {
            let length = 6 + next(20);
            check(
                &(0..length)
                    .map(|_| pieces[next(pieces.len())])
                    .collect::<String>(),
            );
        }
    }
    println!("{run} texts, {found:?} found");
    assert!(found[0] > 1000 && found[1] > 1000, "{found:?}");
}

/// Decision 28: pages built to be slow. Each is read within seconds, in a test build too; the patterns of the two readers took 34 s for
/// 16 KB. The one shop pattern for a price (`PRICE`) still grows with the square, so it gets a shorter text.
#[test]
fn a_hostile_page_does_not_hold_the_reader() {
    const PRICE: &str = "id=\"ext_price\"";
    let stores = eno_base::partner_stores::PARTNER_STORES.iter();
    let price = stores.filter_map(|s| s.html_price.clone()).next().unwrap();
    let cfg = json!({ "domain": "shop.test", "name": "A", "city": "B", "adapter": "sitemap-jsonld", "endpoint": "", "condition": null, "htmlPrice": price });
    let cfg: StoreConfig = serde_json::from_value(cfg).unwrap();
    let product = r#"<script type="application/ld+json">{"@type":"Product","name":"A","image":"https://shop.test/a.jpg"}</script>"#;
    let size = std::env::var("SHARED_LIB_37_HOSTILE").map_or(1 << 16, |n| n.parse().unwrap());
    for piece in [
        "<script",
        "<script application/ld+json",
        "<script application/ld+json>",
        "<meta",
        "<meta property=\"og:image\" ",
        "<meta property=\"og:image\" content=",
        "<meta property='og:image' content='",
        "<loc>",
        "<loc> a ",
        " ",
        "href=\"",
        "href='a",
        "data-src=\"",
        "src='https://shop.test/iphone-64gb",
        PRICE,
        "id=\"ext_price\">",
        "id=\"ext_price\">1.",
        "1.",
        "<",
    ] {
        let size = if piece == PRICE { size / 16 } else { size };
        let text = piece.repeat(size / piece.len());
        let page = format!("{product}<loc>{text}");
        let start = std::time::Instant::now();
        let read = product_of(&cfg, "https://shop.test/iphone-64gb", &page).unwrap();
        assert_eq!(read.unwrap().name, "A");
        let whole = start.elapsed();
        locations(&page, None);
        links(&page, "shop.test", None);
        clean(&page).unwrap();
        let all = start.elapsed();
        println!("{piece:?}: product {whole:?}, all {all:?}");
        assert!(all < Duration::from_secs(20), "{piece:?} {all:?}");
    }
}

/// The real client, on a server of this machine: what it says of itself, that it follows a redirect, what it reads from the answer.
#[tokio::test]
async fn asks_as_the_typescript_does() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let mut asked = Vec::new();
        for answer in [
            "HTTP/1.1 302 Found\r\nLocation: /b\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nX-WP-TotalPages: 3\r\nX-WP-Total: 7\r\nContent-Length: 5\r\n\r\n\u{feff}[]",
            "HTTP/1.1 503 X\r\nContent-Length: 2\r\n\r\nno",
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nno",
        ] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = vec![0; 4096];
            let size = stream.read(&mut head).await.unwrap();
            asked.push(String::from_utf8_lossy(&head[..size]).to_lowercase());
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
        asked
    });
    let fetch = Fetch::inside(eno_fetch::HangUp::Fails, &[&site]).unwrap();
    let cfg = json!({ "domain": "a.test", "name": "A", "city": "B", "adapter": "sapo", "endpoint": "", "condition": null });
    let shop = Shop {
        fetch: &fetch,
        cfg: Arc::new(serde_json::from_value(cfg).unwrap()),
        limit: 0,
        recorded: None,
    };
    let first = shop.get(&format!("{site}/a")).await.unwrap();
    assert_eq!((first.status, first.ok), (200, true));
    assert_eq!(first.total_pages.as_deref(), Some("3"));
    assert_eq!(first.total.as_deref(), Some("7"));
    assert_eq!(first.body.as_deref(), Ok("[]"));
    let refused = shop.get(&site).await.unwrap();
    assert_eq!((refused.status, refused.ok), (503, false));
    let cut = shop.get(&site).await.unwrap();
    assert!(cut.ok && cut.body == Err(Failure::Cut));
    assert!(shop.get(&site).await.is_err());
    let asked = server.await.unwrap();
    assert!(asked[1].starts_with("get /b "));
    for head in asked {
        assert!(head.contains("accept: application/json\r\n"), "{head}");
        let agent = format!("user-agent: {}\r\n", UA.to_lowercase());
        assert!(head.contains(&agent), "{head}");
    }
}
