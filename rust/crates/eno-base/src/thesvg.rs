//! `src/lib/thesvg.ts`; unit `shared:lib#59`, note `shared-lib-59.md`.
//!
//! Brand marks from theSVG, for the brands the first source lacks. The logo is only drawn as a mask; cleaning it is defence in depth.

use std::{sync::LazyLock, time::Duration};

use eno_fetch::{Bounds, Call, Fetch, Redirects};
use indexmap::IndexSet;
use js_compat::{
    text::{is_space, nfd, to_lower_case, trim, utf16_len},
    url::encode_component,
};
use regress::Regex;

const BASE: &str = "https://thesvg.org/icons";
/// The most UTF-16 units of a cleaned logo.
const MAX_LOGO_UNITS: usize = 60_000;
const TIMEOUT: Duration = Duration::from_millis(7000);
/// What Bun's `fetch` follows, as recorded: a path that leads to itself is asked 127 times.
const MOST_REDIRECTS: usize = 126;
/// TypeScript reads any size. The client needs a bound: far above any logo. [`sanitize_svg`] takes time in proportion to the size.
const MOST_BYTES: usize = 1 << 20;

/// Candidate slugs of a brand, the hyphenated and the collapsed spelling among them; no empty one, none twice.
#[must_use]
pub fn thesvg_candidates(name: &str, slug: &str, normalized: &str) -> Vec<String> {
    let kept: String = nfd(&to_lower_case(name))
        .chars()
        .filter(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || is_space(c))
        .collect();
    let hyphenated = trim(&kept)
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let collapsed = hyphenated.replace('-', "");
    [slug, normalized, &hyphenated, &collapsed]
        .into_iter()
        .filter(|candidate| !candidate.is_empty())
        .collect::<IndexSet<_>>()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

struct Patterns {
    open: Regex,
    close: Regex,
    /// Elements, from the start of the first to the end of the second. Taken out in this order, one pass each.
    elements: [(Regex, Regex); 3],
    /// Attributes, taken out after them, one pass each.
    attributes: [Regex; 2],
}

/// `None` only if a pattern does not compile, which a test rules out. Then no logo is taken.
/// Every letter is written in both cases instead of the `i` flag: with it `regress` also takes `ſ` for `s`, which JavaScript does not.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let re = |source| Regex::new(source).ok();
    Some(Patterns {
        open: re(r"<[sS][vV][gG][\s>]")?,
        close: re(r"</[sS][vV][gG]>")?,
        elements: [
            (
                re(r"<[sS][cC][rR][iI][pP][tT]")?,
                re(r"</[sS][cC][rR][iI][pP][tT]>")?,
            ),
            (
                re(r"<[sS][tT][yY][lL][eE]")?,
                re(r"</[sS][tT][yY][lL][eE]>")?,
            ),
            (
                re(r"<[fF][oO][rR][eE][iI][gG][nN][oO][bB][jJ][eE][cC][tT]")?,
                re(r"</[fF][oO][rR][eE][iI][gG][nN][oO][bB][jJ][eE][cC][tT]>")?,
            ),
        ],
        attributes: [
            re(r#"\s[oO][nN]\w+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)"#)?,
            // As in TypeScript, a quoted `#fragment` goes too: the third choice takes the quote.
            re(
                r#"\s(?:[xX][lL][iI][nN][kK]:)?[hH][rR][eE][fF]\s*=\s*("(?!#)[^"]*"|'(?!#)[^']*'|[^\s>#][^\s>]*)"#,
            )?,
        ],
    })
});

fn remove_all(text: &str, pattern: &Regex) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for found in pattern.find_iter(text) {
        out.push_str(text.get(copied..found.start()).unwrap_or(""));
        copied = found.end();
    }
    out.push_str(text.get(copied..).unwrap_or(""));
    out
}

/// `text.replace(/<start>[\s\S]*?<end>/g, '')`, but it stops for good at the first start without an end: as one pattern it would look for
/// that end again from every later start.
fn remove_elements(text: &str, start: &Regex, end: &Regex) -> String {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    while let Some(open) = start.find_from(text, copied).next()
        && let Some(close) = end.find_from(text, open.end()).next()
    {
        out.push_str(text.get(copied..open.start()).unwrap_or(""));
        copied = close.end();
    }
    out.push_str(text.get(copied..).unwrap_or(""));
    out
}

/// Takes what is active or points outside from a fetched SVG; `None` when what is left is no logo to keep.
#[must_use]
pub fn sanitize_svg(input: &str) -> Option<String> {
    let patterns = PATTERNS.as_ref()?;
    let at = patterns.open.find(input)?.start();
    // The first close of the whole text, also one before the start.
    let end = patterns.close.find(input)?.end();
    let mut svg = input.get(at..end).unwrap_or("").to_owned();
    for (start, end) in &patterns.elements {
        svg = remove_elements(&svg, start, end);
    }
    for pattern in &patterns.attributes {
        svg = remove_all(&svg, pattern);
    }
    let svg = trim(&svg);
    (svg.starts_with("<svg") && utf16_len(svg) <= MAX_LOGO_UNITS).then(|| svg.to_owned())
}

/// The first candidate theSVG has a usable logo for. A failed call goes on to the next one.
pub async fn fetch_thesvg_logo(
    http: &Fetch,
    name: &str,
    slug: &str,
    normalized: &str,
) -> Option<String> {
    fetch_from(http, BASE, &thesvg_candidates(name, slug, normalized)).await
}

async fn fetch_from(http: &Fetch, base: &str, candidates: &[String]) -> Option<String> {
    for candidate in candidates {
        let url = format!("{base}/{}/default.svg", encode_component(candidate));
        if let Some(logo) = one_logo(http, url).await {
            return Some(logo);
        }
    }
    None
}

async fn one_logo(http: &Fetch, url: String) -> Option<String> {
    let call = Call::get(url)
        .header("accept", "image/svg+xml")
        .redirects(Redirects::Follow(MOST_REDIRECTS));
    let reply = http
        .send(call, Bounds::new(TIMEOUT, MOST_BYTES))
        .await
        .ok()?;
    let says_svg = reply
        .headers()
        .get_all("content-type")
        .iter()
        .any(|kind| kind.as_bytes().windows(3).any(|three| three == b"svg"));
    if !reply.ok() || !says_svg {
        return None;
    }
    let body = reply.text().await.ok()?;
    tokio::task::spawn_blocking(move || sanitize_svg(&body))
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_fetch::HangUp;
    use serde::Deserialize;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
    };

    #[test]
    fn the_patterns_compile() {
        assert!(PATTERNS.is_some());
    }

    /// `[head, piece, times, tail, answer or its length]`, written by the TypeScript.
    #[test]
    fn cleans_as_typescript() {
        let mut compared = 0;
        let files = [
            include_str!("../tests/fixtures/shared-lib-59_svg_0.jsonl"),
            include_str!("../tests/fixtures/shared-lib-59_svg_1.jsonl"),
        ];
        for line in files.iter().flat_map(|file| file.lines()) {
            let (head, piece, times, tail, want): (
                String,
                String,
                usize,
                String,
                serde_json::Value,
            ) = serde_json::from_str(line).unwrap();
            let got = sanitize_svg(&format!("{head}{}{tail}", piece.repeat(times)));
            if let Some(length) = want.as_u64() {
                assert_eq!(
                    got.map(|svg| utf16_len(&svg) as u64),
                    Some(length),
                    "{line}"
                );
            } else {
                assert_eq!(got.as_deref(), want.as_str(), "{line}");
            }
            compared += 1;
        }
        assert!(compared > 1500);
    }

    /// An eighth of the largest answer that is read, built to be slow: a pattern that looks for the missing end at every start takes
    /// minutes for it.
    #[test]
    fn a_hostile_answer_stays_quick() {
        let start = std::time::Instant::now();
        for piece in [
            "<script",
            "<style",
            "<foreignObject",
            " on",
            " ona=\"",
            " onx='",
            " href=\"#",
            " href= ",
            " onx ",
            " ",
            "<svg",
            "\"",
            " onxonx",
        ] {
            let svg = format!("<svg {}</svg>", piece.repeat(MOST_BYTES / 8 / piece.len()));
            // Too long to keep, or nothing worth keeping: only the time counts.
            let _ = sanitize_svg(&svg);
        }
        assert_eq!(
            sanitize_svg(&format!("<svg {}</svg>", "<script".repeat(3000))),
            Some(format!("<svg {}</svg>", "<script".repeat(3000)))
        );
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    /// The first name answers nothing at all: after the 7 s the next one is asked, as in TypeScript (`oracle/timeout.ts`).
    #[tokio::test]
    async fn a_silent_answer_goes_on_after_seven_seconds() {
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", silent.local_addr().unwrap());
        std::thread::spawn(move || {
            let held = silent.accept().unwrap();
            let (mut second, _) = silent.accept().unwrap();
            let mut first_line = String::new();
            BufReader::new(second.try_clone().unwrap())
                .read_line(&mut first_line)
                .unwrap();
            assert!(
                first_line.starts_with("GET /b/default.svg "),
                "{first_line}"
            );
            second
                .write_all(b"HTTP/1.1 200 X\r\ncontent-type: image/svg+xml\r\ncontent-length: 11\r\nconnection: close\r\n\r\n<svg></svg>")
                .unwrap();
            drop(held);
        });
        let http = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
        let start = std::time::Instant::now();
        let got = fetch_from(&http, &base, &["a".to_owned(), "b".to_owned()]).await;
        let took = start.elapsed().as_millis();
        assert_eq!(got.as_deref(), Some("<svg></svg>"));
        assert!((6_900..12_000).contains(&took), "{took}");
    }

    #[test]
    fn candidates_as_typescript() {
        let mut compared = 0;
        for line in include_str!("../tests/fixtures/shared-lib-59_candidates.jsonl").lines() {
            let (name, slug, normalized, want): (String, String, String, Vec<String>) =
                serde_json::from_str(line).unwrap();
            assert_eq!(thesvg_candidates(&name, &slug, &normalized), want, "{line}");
            compared += 1;
        }
        assert!(compared > 100);
    }

    #[derive(Deserialize, Clone)]
    struct Answer {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    }

    #[derive(Deserialize)]
    struct Scenario {
        name: String,
        slug: String,
        normalized: String,
        /// By path under the base; a path without one is a 404.
        answers: std::collections::HashMap<String, Answer>,
        asked: Vec<String>,
        result: Option<String>,
    }

    /// A stand-in for theSVG on this machine. Notes the path and the `accept` of every question.
    fn stand_in(
        answers: std::collections::HashMap<String, Answer>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                let path = first.split(' ').nth(1).unwrap().to_owned();
                let mut accept = String::new();
                for line in lines {
                    let line = line.unwrap();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("accept: ") {
                        accept = value.to_owned();
                    }
                }
                seen.lock().unwrap().push(format!("{path} {accept}"));
                let answer = answers.get(&path).cloned().unwrap_or(Answer {
                    status: 404,
                    headers: Vec::new(),
                    body: String::new(),
                });
                let mut head = format!("HTTP/1.1 {} X\r\n", answer.status);
                for (name, value) in &answer.headers {
                    head += &format!("{name}: {value}\r\n");
                }
                head += &format!(
                    "content-length: {}\r\nconnection: close\r\n\r\n",
                    answer.body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(answer.body.as_bytes());
            }
        });
        (base, asked)
    }

    #[tokio::test]
    async fn asks_as_typescript() {
        let mut compared = 0;
        for line in include_str!("../tests/fixtures/shared-lib-59_fetch.jsonl").lines() {
            let case: Scenario = serde_json::from_str(line).unwrap();
            let (base, asked) = stand_in(case.answers);
            let http = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
            let candidates = thesvg_candidates("", &case.slug, &case.normalized);
            let got = fetch_from(&http, &base, &candidates).await;
            assert_eq!(got, case.result, "{}", case.name);
            assert_eq!(*asked.lock().unwrap(), case.asked, "{}", case.name);
            compared += 1;
        }
        assert!(compared >= 15);
    }
}
