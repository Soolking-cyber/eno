//! `src/app/api/ai/visual-search/route.ts`; unit `area:ai#2`, note `area-ai-2.md`.
//!
//! A photo to a few words to search for: one small picture, one question to the model, for somebody signed in. The page then runs the
//! ordinary search. The upload is read as `/api/ai/classify` reads one.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::{Ai, CallOpts, GenRequest},
    gemini::GeminiClients,
};
use eno_base::{
    gemini_model::{GEMINI_MODEL, quick_thinking},
    taxonomy::{CategoryDef, TAXONOMY, is_postable_category},
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, Json, bare_500, error_text, exports};
use eno_trust::{
    ai_guard::{AI_HOURLY_LIMIT, ai_guard},
    ai_moderation::Pixels,
};
use serde_json::{Map, Value, json};

use super::{
    ai_classify::{NoForm, Unusable, Who, form_of, read_reply, refused, short, small_jpeg},
    ai_rephrase::{Door, finished, profile_id, string_or_empty, unavailable},
};

const PATH: &str = "/api/ai/visual-search";

fn categories() -> impl Iterator<Item = &'static CategoryDef> {
    let all = TAXONOMY.iter();
    all.filter(|c| is_postable_category(Some(&c.slug)))
}

static TAXONOMY_TEXT: LazyLock<String> = LazyLock::new(|| {
    let all: Vec<String> = categories()
        .map(|c| format!("{} ({})", c.slug, c.name))
        .collect();
    all.join(", ")
});

/// `pixels`: the photo process, `eno_photos::Photos`. `clients` are the process's; [`Cx`] has no place for them.
pub fn routes(pixels: impl Pixels + Send + 'static, clients: Arc<GeminiClients>) -> Router<Cx> {
    let door = Arc::new(Door::new(clients));
    let pixels = Arc::new(pixels);
    let post =
        async move |State(cx): State<Cx>, Extension(ip): Extension<ClientIp>, request: Request| {
            let Some(ai) = door.ai() else {
                return unavailable();
            };
            let caller = door.caller(&cx, &request);
            let me = profile_id(caller.as_ref()).await;
            let who = Who::new(me.as_deref(), &ip);
            let gate = ai_guard(
                &cx.db,
                me.as_deref(),
                "visual-search",
                AI_HOURLY_LIMIT,
                false,
            );
            let work = answer(ai, &*pixels, gate, &who, request);
            let response = eno_photos::for_one_request(work).await;
            finished(caller.as_ref(), response)
        };
    Router::new().route(PATH, exports().post(post).done())
}

async fn answer(
    ai: &Ai,
    pixels: &impl Pixels,
    gate: impl Future<Output = Result<(), Box<Response>>>,
    who: &Who,
    request: Request,
) -> Response {
    if let Err(refused) = gate.await {
        return *refused;
    }
    // Unlike `classify`, this route catches what `req.formData()` throws.
    let failed = || error_text(StatusCode::BAD_GATEWAY, "ai_failed");
    let (form, room) = match form_of(request, who).await {
        Ok(form) => form,
        Err(NoForm::Unread) => return refused("bad_request"),
        Err(NoForm::NoRoom) => return failed(),
    };
    let file = match form.photo() {
        Ok(file) => file,
        Err(error) => return refused(error),
    };
    let jpeg = match small_jpeg(pixels, file, "ai/visual-search").await {
        Ok(jpeg) => jpeg,
        Err(Unusable::Photo) => return refused("decode_failed"),
        Err(Unusable::NotRead) => return failed(),
    };
    // ⛔ As in `classify`: before the model is asked.
    drop((form, room));
    let said = ai
        .generate_content(&request_of(&jpeg), &CallOpts::default())
        .await;
    let parsed = match said {
        Ok(out) => read_reply(&out.text),
        Err(error) => Err(format!("{error:?}")),
    };
    match parsed {
        Ok(parsed) => match resolve(&parsed) {
            Some(reply) => Json(reply).into_response(),
            None => bare_500(),
        },
        Err(error) => {
            tracing::error!(error, "[ai/visual-search]");
            failed()
        }
    }
}

/// What the route answers for the model's JSON. `None` where the route throws.
fn resolve(parsed: &Value) -> Option<Value> {
    // Reading a property of `null` throws.
    if parsed.is_null() {
        return None;
    }
    let Some(query) = short(parsed.get("query"), 80)? else {
        return Some(json!({ "query": "", "category": null, "brand": null, "unclear": true }));
    };
    // Compared as text and given back as it came: a list with one slug is that slug, and stays a list.
    let category = parsed.get("category");
    let slug = string_or_empty(category)?;
    let category = category.filter(|_| categories().any(|c| c.slug == slug));
    let brand = short(parsed.get("brand"), 40)?;
    Some(json!({ "query": query, "category": category, "brand": brand }))
}

fn request_of(jpeg: &str) -> GenRequest {
    let (thinking, most) = quick_thinking(GEMINI_MODEL, 128);
    let text = || json!({ "type": "STRING" });
    let schema = json!({
        "type": "OBJECT",
        "properties": { "query": text(), "category": text(), "brand": text() },
        "required": ["query"],
    });
    let mut config = Map::new();
    config.insert("temperature".into(), json!(0.1));
    config.insert("thinkingConfig".into(), json!(thinking));
    config.insert("maxOutputTokens".into(), json!(most));
    config.insert("responseMimeType".into(), "application/json".into());
    config.insert("responseSchema".into(), schema);
    let photo = json!({ "inlineData": { "mimeType": "image/jpeg", "data": jpeg } });
    let words = json!({ "text": prompt() });
    GenRequest {
        model: GEMINI_MODEL.to_owned(),
        contents: json!([{ "role": "user", "parts": [photo, words] }]),
        config,
    }
}

/// Byte for byte the template of the route.
fn prompt() -> String {
    let taxonomy = TAXONOMY_TEXT.as_str();
    format!(
        r#"You identify the main item in a shopper's photo so they can SEARCH for it on eno.vn (a marketplace for expats in Vietnam). People often upload a photo precisely to find out a product's BRAND and MODEL — so identify them whenever you can.

Look only at the single main item in the foreground (ignore background, hands, surface, clutter).

Return "query": the best short search phrase for that item.
- USE YOUR PRODUCT KNOWLEDGE to name the BRAND and MODEL when you recognize the design — you do NOT need a visible logo. This is expected for motorbikes/cars, phones, laptops, cameras, watches and well-known consumer products (e.g. "Triumph Rocket 3", "Honda Wave Alpha", "iPhone 14 Pro", "Toyota Vios", "Sony A7"). You may add the product type when it helps ("Triumph Rocket 3 motorbike").
- If you recognize the brand but not the exact model, give brand + type ("Triumph motorbike"). If you recognize neither, use the plain product type plus one obvious defining attribute ("black motorbike", "blue pen", "wooden chair").
- Be accurate, not reckless: only name a brand/model you genuinely recognize. Don't invent a model number, and don't guess a premium brand from a generic look-alike. But DO make a real effort to identify recognizable products — falling back to a bare "black motorbike" when the bike is clearly identifiable is a failure.
- 1–5 words, no scene words, no condition, no price, no quotes. If you truly cannot tell what the item is, return "".

Also return "category": the single best-matching slug from this list, or "": {taxonomy}
And "brand": the canonical brand name when you recognize it (from a logo OR a distinctive design), else "".
Return ONLY JSON."#
    )
}

#[cfg(test)]
#[path = "ai_visual_search_tests.rs"]
mod tests;
