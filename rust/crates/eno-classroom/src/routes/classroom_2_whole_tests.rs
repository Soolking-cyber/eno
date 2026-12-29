//! `oracle/whole.ts`: whole visits through the two routes, a start that succeeds and turns that are answered aloud. The brain is a server on
//! this machine, Soniox says its own text as bytes; everything between is the real code.

use std::sync::Mutex;

use futures_util::{StreamExt, stream};

use super::*;
use crate::{llm_openai::open_ai_config, soniox::soniox_config, voices::voice_for};

/// Says the text it is given, the voice and the way it is said, as `oracle/whole.ts` has it.
struct Echo {
    mute: bool,
}

fn says(text: &str, voice: &str, style: &VoiceStyle) -> Bytes {
    let mut said = js_compat::json::stringify(&json!([text, voice, style])).unwrap();
    if said.len() % 2 == 1 {
        said.push(' ');
    }
    said.into()
}

impl Engines for Echo {
    fn voice(&self, id: &str) -> &'static Voice {
        voice_for(id).unwrap()
    }
    fn soniox_set_up(&self) -> bool {
        true
    }
    fn box_config(&self) -> Option<LocalSpeechConfig> {
        None
    }
    fn soniox_stream<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        _: CancellationToken,
        _: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        let chunks = [says(text, voice, style), Bytes::from_static(&[0; 4])];
        let chunks = stream::iter(chunks.map(Ok)).boxed();
        let stream = VoiceStream {
            rate: 24_000.0,
            chunks,
            pause_ms: 2,
            preroll_ms: None,
        };
        Box::pin(async move { Ok(stream) })
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        voice: &'a str,
        style: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        let line = (!self.mute).then(|| says(text, voice, style));
        Box::pin(async move { line.ok_or_else(silent) })
    }
    fn box_stream<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("there is no box")
    }
    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        panic!("there is no box")
    }
}

/// `norm` of `oracle/whole.ts`.
fn norm_whole(text: &str) -> String {
    let mut text = norm(text);
    let next = Regex::new(r#""nextAt":"[^"]*""#).unwrap();
    if let Some(found) = next.find(&text) {
        text.replace_range(found.range(), r#""nextAt":"<next>""#);
    }
    let left = Regex::new(r#""secondsLeft":(\d+)"#).unwrap();
    while let Some(found) = left.find(&text) {
        let seconds: u32 = text[found.group(1).unwrap()].parse().unwrap();
        assert!((1..=600).contains(&seconds), "{seconds}");
        text.replace_range(found.range(), r#""secondsLeft":"some""#);
    }
    text
}

/// The marks around what the brain may not obey are new for each question.
fn unmarked(text: &str) -> String {
    let marks = Regex::new("DATA-[0-9a-f]+").unwrap();
    let (mut out, mut from) = (String::new(), 0);
    for found in marks.find_iter(text) {
        out.push_str(&text[from..found.start()]);
        out.push_str("DATA");
        from = found.end();
    }
    out.push_str(&text[from..]);
    out
}

/// The brain: what it answers now, and what it was asked.
#[derive(Clone, Default)]
struct Brain {
    answer: Arc<Mutex<Value>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Brain {
    fn open(&self) -> String {
        let brain = self.clone();
        server(move |_, body| {
            let body: Value = js_compat::json::parse(body).unwrap();
            let input = unmarked(body["input"][0]["content"].as_str().unwrap());
            let asked = json!([body["model"], body["service_tier"], input]);
            brain.asked.lock().unwrap().push(asked);
            let answer = brain.answer.lock().unwrap().clone();
            if let Some(status) = answer.as_u64() {
                return (u16::try_from(status).unwrap(), "no".to_owned());
            }
            let said: Vec<char> = answer.to_string().chars().collect();
            let mut lines = String::new();
            for piece in said.chunks(9) {
                let delta: String = piece.iter().collect();
                let line = json!({ "type": "response.output_text.delta", "delta": delta });
                lines.push_str(&format!("data: {line}\n\n"));
            }
            lines.push_str("data: {\"type\":\"response.completed\"}\n\n");
            (200, lines)
        })
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_visits_as_in_typescript() {
    let recorded = include_str!("../../tests/fixtures/area-classroom-2-whole.jsonl");
    let mut visits: Vec<Value> = recorded
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect();
    let head = visits.remove(0);
    let left_sql = head["left"].as_str().unwrap();
    let url = database();
    let site = Site::new(&url);
    let mut sql = PgConnection::connect(&url).await.unwrap();
    raw(&mut sql, "TRUNCATE rl_window".to_owned()).await;
    let brain = Brain::default();
    let open_ai = brain.open();
    let mut cx = site.cx(false, "http://127.0.0.1:1");
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", site.auth.clone()),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k".to_owned()),
        ("SONIOX_API_KEY", "k".repeat(40)),
        ("OPENAI_API_KEY", format!("sk-{}", "a".repeat(24))),
        ("CLASSROOM_TUTOR_STANDIN_URL", open_ai),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value));
    cx.config = Arc::new(Config::new(settings));
    assert!(soniox_config(&cx.config).is_some());
    assert!(open_ai_config(&cx.config, &cx.fetch).is_some());

    let mut seen = 0;
    for visit in &visits {
        // The rows stand in the case, not in a table beside it.
        let mut table = Vec::new();
        let mut rows = json!({});
        raw(&mut sql, "DELETE FROM \"ClassroomPlan\"".to_owned()).await;
        for (name, list) in visit["rows"].as_object().unwrap() {
            let mut at = Vec::new();
            for row in list.as_array().unwrap() {
                let mut row = row.clone();
                row.as_object_mut().unwrap().retain(|_, v| !v.is_null());
                at.push(table.len());
                table.push(row);
            }
            rows[name] = json!(at);
        }
        fill(&mut sql, &rows, &table).await;
        reset_classroom_config_cache();
        let (mut last, mut before) = ("zz".to_owned(), Value::Null);
        let asks = visit["asks"].as_array().unwrap();
        for (ask, want) in asks.iter().zip(visit["answers"].as_array().unwrap()) {
            *brain.answer.lock().unwrap() = ask["brain"].clone();
            brain.asked.lock().unwrap().clear();
            let voice = SessionVoice::with(Arc::new(Echo {
                mute: ask["mute"] == true,
            }));
            let routes = axum::Router::new()
                .merge(sessions::routes(voice.clone()))
                .merge(sessions_id_turns::routes(voice))
                .with_state(cx.clone());
            let path = ask["route"].as_str().unwrap().replace("{id}", &last);
            let mut request = Request::builder()
                .method("POST")
                .uri(format!("/api/classroom/{path}"))
                .header(
                    header::AUTHORIZATION,
                    bearer(&person(ask["as"].as_u64().unwrap())),
                );
            for (name, value) in ask["headers"].as_object().into_iter().flatten() {
                request = request.header(name, value.as_str().unwrap());
            }
            let body = ask["body"].as_str().unwrap_or_default().to_owned();
            let mut request = request.body(Body::from(body)).unwrap();
            let visitor = ClientIp("203.0.113.9".into());
            request.extensions_mut().insert(visitor);
            let answer = Handler::call(any_service(routes), request, ()).await;
            let (head, body) = answer.into_parts();
            let text = to_bytes(body, 1 << 20).await.unwrap();
            let text = String::from_utf8(text.to_vec()).unwrap();
            if let Ok(started) = serde_json::from_str::<Value>(&text)
                && let Some(id) = started["session"]["id"].as_str()
            {
                id.clone_into(&mut last);
            }
            let of = |name| head.headers.get(name).map(|value| value.to_str().unwrap());
            let about = format!("{} {} {}", visit["name"], ask["route"], ask["headers"]);
            let ours = json!([
                head.status.as_u16(),
                of(header::CONTENT_TYPE),
                of(header::CACHE_CONTROL)
            ]);
            let theirs = json!([want["status"], want["type"], want["cache"]]);
            assert_eq!(ours, theirs, "{about}");
            assert_eq!(norm_whole(&text), want["text"].as_str().unwrap(), "{about}");
            // A start warms the brain without waiting for it.
            let count = want["asked"].as_array().unwrap().len();
            for _ in 0..100 {
                if brain.asked.lock().unwrap().len() >= count {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let asked = json!(*brain.asked.lock().unwrap());
            assert_eq!(asked, want["asked"], "{about}");

            let expected = if want["left"].is_null() {
                before.clone()
            } else {
                want["left"].clone()
            };
            // The last rows may be written after the last line.
            for wait in 0.. {
                let left = sqlx::query_scalar::<_, Value>(AssertSqlSafe(left_sql.to_owned()));
                let left = left.fetch_one(&mut sql).await.unwrap().to_string();
                // The one child of these visits.
                let born = format!(r#""birthYear":{}"#, 2016 + years_since());
                let left = norm_whole(&left).replace(&born, r#""birthYear":2016"#);
                let left: Value = js_compat::json::parse(&left).unwrap();
                if left == expected {
                    break;
                }
                assert!(wait < 100, "{about}\nours   {left}\ntheirs {expected}");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            before = expected;
            seen += 1;
        }
    }
    assert!(seen > 14, "{seen}");
}
