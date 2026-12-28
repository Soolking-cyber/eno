#![allow(clippy::unwrap_used)]

use super::*;

pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    /// What was pushed. One test only fills it.
    pub static PUSHED: Mutex<Vec<(Uuid, PushInput, PushDelivery)>> = Mutex::new(Vec::new());

    pub async fn send_push_to_profile(
        _: &Cx,
        id: Uuid,
        input: PushInput,
        how: &PushDelivery,
    ) -> Result<u32, DbError> {
        PUSHED.lock().unwrap().push((id, input, how.clone()));
        Ok(0)
    }
}

/// What was pushed since the last call, as `oracle/photo-db.ts` writes it. `photo_verdict_tests.rs` compares it.
pub fn pushed() -> serde_json::Value {
    let text = |text: PushText| match text {
        PushText::Pair { vi, en } => serde_json::json!({ "en": en, "vi": vi }),
        PushText::Plain(text) => text.into(),
    };
    std::mem::take(&mut *stand_in::PUSHED.lock().unwrap())
        .into_iter()
        .map(|(id, push, how)| {
            assert_eq!(how, PushDelivery::default());
            assert_eq!((push.badge, push.silent, push.ring), (None, None, None));
            let id: u32 = id.to_string()[34..].parse().unwrap();
            let body = push.body.map(text);
            serde_json::json!([id, { "title": text(push.title), "body": body, "url": push.url, "tag": push.tag }])
        })
        .collect()
}
