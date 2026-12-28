//! `src/app/[lang]/oauth/agent/scope-text.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

/// What a scope lets an agent do, in English and Vietnamese. Every scope an agent can be granted must have words here: the page must never
/// say less than it grants.
#[must_use]
pub fn scope_text(scope: &str) -> Option<(&'static str, &'static str)> {
    Some(match scope {
        "listings:read" => (
            "See your shop and its listings",
            "Xem cửa hàng và các tin đăng của bạn",
        ),
        "listings:write" => (
            "Post, edit, mark sold and remove your listings, and edit your shop profile",
            "Đăng, sửa, đánh dấu đã bán và gỡ tin đăng, và sửa hồ sơ cửa hàng của bạn",
        ),
        "analytics:read" => (
            "See the views and leads on your listings",
            "Xem lượt xem và lượt liên hệ trên tin đăng của bạn",
        ),
        "messages:read" => (
            "Read your conversations: your inbox, and the messages and offers in each chat",
            "Đọc các cuộc trò chuyện của bạn: hộp thư, tin nhắn và trả giá trong từng cuộc trò chuyện",
        ),
        "messages:write" => (
            "Send messages for you, and make, counter and decline offers. An offer it makes binds you if accepted. Its messages are marked as AI; accepting an offer stays with you",
            "Nhắn tin thay bạn, trả giá, trả giá lại và từ chối giá. Mức giá nó đưa ra ràng buộc bạn nếu bên kia đồng ý. Tin nhắn của nó được ghi là AI; việc đồng ý một mức giá vẫn do bạn quyết định",
        ),
        _ => return None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_oauth::oauth::SIGN_IN_SCOPES;
    use serde_json::Value;

    use super::*;

    /// The table as TypeScript holds it.
    #[test]
    fn the_words_are_those_of_the_typescript() {
        let table = include_str!("../tests/fixtures/scope_text.json");
        let table: Value = serde_json::from_str(table).unwrap();
        let table = table.as_object().unwrap();
        for (scope, words) in table {
            let (en, vi) = scope_text(scope).unwrap();
            assert_eq!(
                (en, vi),
                (words["en"].as_str().unwrap(), words["vi"].as_str().unwrap())
            );
        }
        let known = SIGN_IN_SCOPES
            .iter()
            .filter(|scope| scope_text(scope).is_some());
        assert_eq!(known.count(), table.len());
        assert_eq!(scope_text("toString"), None);
    }
}
