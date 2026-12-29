#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;

fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

/// `oracle/forms.ts`: content type, body, and the fields, a file as a list with its bytes; null where `formData()` throws.
/// `AREA_TEACHERS_2_FORMS=<file>`: the whole recording.
#[test]
fn forms_as_bun_reads_them() {
    let full = std::env::var("AREA_TEACHERS_2_FORMS").ok();
    let full = full.map(|file| std::fs::read_to_string(file).unwrap());
    let few = include_str!("../../../tests/fixtures/area-teachers-2-forms.jsonl");
    let (mut count, mut read, mut wrong) = (0, 0, 0);
    for line in full.as_deref().unwrap_or(few).lines() {
        let case: Value = js_compat::json::parse(line).unwrap();
        let body = Bytes::from(latin1(case[1].as_str().unwrap()));
        let form = Form::read(&latin1(case[0].as_str().unwrap()), &body);
        read += u32::from(form.is_some());
        let got = form.map_or(Value::Null, |Form(fields)| {
            let fields = fields.into_iter().map(|(name, field)| match field {
                Field::Text(text) => json!([name, text]),
                Field::File(file) => {
                    let bytes: String = file.iter().copied().map(char::from).collect();
                    json!([name, [bytes]])
                }
            });
            fields.collect()
        });
        if got != case[2] {
            wrong += 1;
            println!("{line}\n  {got}");
        }
        count += 1;
    }
    println!("{count} forms, {read} read");
    assert_eq!(wrong, 0);
    assert!(count >= 300 && read >= 150);
}
