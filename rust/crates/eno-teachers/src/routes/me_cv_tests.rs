#![allow(clippy::unwrap_used)]

use super::*;

fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

/// `oracle/forms.ts`: content type, body, and of the file the name kept, the name as Bun has it and the bytes; null where the route finds no
/// file. `AREA_TEACHERS_1_FORMS=<file>`: the whole recording.
#[test]
fn forms_as_bun_reads_them() {
    let full = std::env::var("AREA_TEACHERS_1_FORMS").ok();
    let full = full.map(|file| std::fs::read_to_string(file).unwrap());
    let few = include_str!("../../tests/fixtures/area-teachers-1-forms.jsonl");
    let (mut count, mut files, mut wrong) = (0, 0, 0);
    for line in full.as_deref().unwrap_or(few).lines() {
        let case: Value = js_compat::json::parse(line).unwrap();
        let body = Bytes::from(latin1(case[1].as_str().unwrap()));
        let got = file_of(&latin1(case[0].as_str().unwrap()), &body);
        files += u32::from(got.is_some());
        let got = got.map_or(Value::Null, |file| {
            let bytes: String = file.bytes.iter().copied().map(char::from).collect();
            // Bun names a file without a name `undefined`, which ends in the same name kept.
            let named = if file.name.is_empty() {
                "undefined"
            } else {
                &file.name
            };
            json!([safe_cv_file_name(Some(&file.name)), named, bytes])
        });
        if got != case[2] {
            wrong += 1;
            println!("{line}\n  {got}");
        }
        count += 1;
    }
    println!("{count} forms, {files} files");
    assert_eq!(wrong, 0);
    assert!(count >= 300 && files >= 40);
}

#[test]
fn first_and_last() {
    assert_eq!(find(b"--x-x--x-", b"-x-"), Some(1));
    assert_eq!(rfind(b"--x-x--x-", b"-x-"), Some(6));
    assert_eq!((find(b"abc", b"d"), rfind(b"ab", b"abc")), (None, None));
    assert_eq!((find(b"ab", b"bc"), find(b"", b"a")), (None, None));
}
