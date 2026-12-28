//! What the TypeScript asked and answered (`oracle/pure.ts`, with a double of the Gemini client) against `import_ai.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::dm_quota::teachers_2_db::recording;
use eno_ai::ai_retry::ai_error_status;
use eno_ai::claude_first::{Candidate, GeminiApi, GenResponse};
use eno_db::BoxFuture;
use futures_util::stream::BoxStream;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

/// Answers from a script and keeps the questions.
#[derive(Default)]
struct Double {
    script: Vec<Value>,
    asked: Mutex<Vec<GenRequest>>,
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

impl GeminiApi for Double {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            let mut asked = self.asked.lock().unwrap();
            let step = &self.script[asked.len()];
            asked.push(req.clone());
            if let Some(name) = text(&step["name"]) {
                return Err(GeminiError {
                    name,
                    status: step["status"].as_u64().map(|s| u16::try_from(s).unwrap()),
                    message: text(&step["message"]).unwrap(),
                });
            }
            Ok(GenResponse {
                text: text(&step["text"]).unwrap_or_default(),
                candidates: vec![Candidate {
                    finish_reason: text(&step["finish"]),
                    ..Candidate::default()
                }],
                model_version: text(&step["version"]),
                ..GenResponse::default()
            })
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        unreachable!()
    }

    fn count_tokens<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(req.clone());
            Ok(self.script[0].as_i64())
        })
    }
}

fn double(script: Vec<Value>) -> (Ai, Arc<Double>) {
    let double = Arc::new(Double {
        script,
        ..Double::default()
    });
    let gemini = Arc::clone(&double) as Arc<dyn GeminiApi>;
    (Ai::claude_first(None, Some(gemini), "").unwrap(), double)
}

fn asked(double: &Double) -> Vec<Value> {
    let asked = double.asked.lock().unwrap();
    let all = asked.iter();
    all.map(|r| json!({ "model": r.model, "contents": r.contents, "config": r.config }))
        .collect()
}

fn sha(text: &str) -> String {
    let digest = Sha256::digest(text);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Bytes {
    let digits: Vec<char> = text.chars().collect();
    let pairs = digits.chunks(2).map(|pair| pair.iter().collect::<String>());
    pairs.map(|p| u8::from_str_radix(&p, 16).unwrap()).collect()
}

#[tokio::test]
async fn documents_are_read_as_in_the_typescript() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-2-import.jsonl");
    let (mut steps, mut seen) = (Vec::new(), [0; 4]);
    let one_word = json!([{ "role": "user", "parts": [] }]);
    for case in recording("import", fixture) {
        if let Some(kind) = case["input"].as_str() {
            let data = case["data"].as_str().unwrap();
            let input = match kind {
                "pdf" => ImportInput::Pdf(unhex(data)),
                "image" => ImportInput::Image(unhex(data)),
                _ => ImportInput::Text(data.to_owned()),
            };
            let got = contents_with(&input, case["mark"].as_str().unwrap_or_default());
            assert_eq!(got.to_string(), case["contents"].to_string());
            seen[0] += 1;
        } else if let Some(all) = case["steps"].as_array() {
            steps.clone_from(all);
        } else if let Some(calls) = case["calls"].as_array() {
            let (ai, double) = double(vec![json!({}), json!({})]);
            assert!(read_teacher_document(&ai, &one_word).await.is_err());
            let mut asked = asked(&double);
            for call in &mut asked {
                let told = &mut call["config"]["systemInstruction"];
                *told = sha(told.as_str().unwrap()).into();
            }
            // The order of the schema's keys counts too.
            assert_eq!(json!(asked).to_string(), json!(calls).to_string());
            seen[1] += 1;
        } else if let Some(script) = case["script"].as_array() {
            let step = |at: &Value| steps[usize::try_from(at.as_u64().unwrap()).unwrap()].clone();
            let (ai, double) = double(script.iter().map(step).collect());
            let got = match read_teacher_document(&ai, &one_word).await {
                Ok(read) => {
                    let raw = js_json::stringify(&read.raw).unwrap();
                    let raw: Value = serde_json::from_str(&raw).unwrap();
                    json!({ "ok": { "raw": raw, "model": read.model } })
                }
                Err(error) => {
                    json!({ "error": [ai_error_status(&error), error.to_string()] })
                }
            };
            let want = case["out"].to_string();
            assert_eq!(got.to_string(), want, "{case}");
            assert_eq!(json!(asked(&double).len()), case["asked"], "{case}");
            seen[2] += 1;
        } else if case.get("total").is_some() {
            let (ai, double) = double(vec![case["total"].clone()]);
            let got = count_document_tokens(&ai, &json!([])).await;
            assert_eq!(json!(got), case["count"]);
            assert_eq!(asked(&double)[0], case["asked"]);
            seen[3] += 1;
        }
    }
    assert!(
        seen[0] == 5 && seen[1] == 1 && seen[2] > 400 && seen[3] == 4,
        "{seen:?}"
    );
}

#[test]
fn the_question_is_the_one_of_the_typescript() {
    let question = QUESTION.as_ref().unwrap();
    assert_eq!(
        sha(&question.instruction),
        "02dad8874b5ce8dd6d7a3fe44f91b8067dd586e0d9ba8715e028eef167abe173"
    );
    assert_eq!(IMPORT_MODEL_FALLBACK, "gemini-3.8-flash");
}

#[test]
fn every_text_gets_marks_of_its_own() {
    let text = ImportInput::Text("x".to_owned());
    let [one, two] = [&text, &text].map(|input| document_contents(input).unwrap());
    assert_ne!(one, two);
    let said = one[0]["parts"][0]["text"].as_str().unwrap();
    let mark = said
        .split_once("<CV-")
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .0;
    assert!(mark.len() == 18 && mark.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(format!("{text:?}"), "Text");
}
