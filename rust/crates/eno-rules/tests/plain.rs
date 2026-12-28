//! The files must stay readable for a proof tool that knows the language and `std`, and nothing else.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path};

/// The part before the tests of the file.
fn rule(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap()
}

fn breaks(text: &str) -> Option<&'static str> {
    let code: String = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    [
        "async ",
        ".await",
        "macro_rules!",
        "extern ",
        "unsafe",
        "std::time",
        "SystemTime",
        "Instant",
        "std::env",
        "std::fs",
        "std::process",
        "std::thread",
        "std::net::Tcp",
        "std::net::Udp",
        "std::io",
        "\nstatic ",
        "include!",
    ]
    .into_iter()
    .find(|word| code.contains(word))
}

#[test]
fn only_plain_rust() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo = fs::read_to_string(here.join("Cargo.toml")).unwrap();
    assert!(!cargo.contains("dependencies"));
    assert!(!here.join("build.rs").exists());
    let mut files = 0;
    for file in fs::read_dir(here.join("src")).unwrap() {
        let file = file.unwrap().path();
        assert!(file.is_file(), "{file:?}: the test reads one level");
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(breaks(rule(&text)), None, "{file:?}");
        files += 1;
    }
    assert!(files > 4);
    assert_eq!(
        breaks("let now = std::time::Instant::now();"),
        Some("std::time")
    );
    assert_eq!(breaks("// std::time"), None);
}
