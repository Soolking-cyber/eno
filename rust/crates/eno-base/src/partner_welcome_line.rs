//! `src/lib/partner-welcome-line.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.
//!
//! The fixed lines a partner shop writes into a chat, stored as "VI · EN". `chat-lines.ts` finds them again in stored messages letter by
//! letter, so a changed letter here shows a visitor both languages. ⛔ The address behind "Buy now" is never in the text.

#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use crate::chat_lines::half;
use crate::phone::{contains_phone_number, normalize_phone};

/// The first answer of a partner shop: it asks for a phone number.
pub const PARTNER_WELCOME_LINE: &str = "👋 Cảm ơn bạn đã nhắn tin! Đội ngũ của chúng tôi sẽ hỗ trợ bạn sớm nhất có thể. Hãy để lại số điện thoại để chúng tôi liên hệ với bạn nhanh hơn. · Thanks for your message! Our team will help you as soon as possible. Share your phone number so we can reach you faster.";
/// Instead of it on a listing with a "Buy now" link.
pub const PARTNER_BUY_WELCOME_LINE: &str = "👋 Cảm ơn bạn đã nhắn tin! Muốn mua ngay, hãy bấm Mua ngay để đặt hàng tại cửa hàng chính hãng. Cần hỏi thêm về sản phẩm? Chúng tôi luôn sẵn lòng hỗ trợ — để lại số điện thoại để được liên hệ nhanh hơn. · Thanks for your message! To buy right away, tap Buy now to order from the official store. Have a question about this product? We’re happy to help — leave your phone number and we’ll reach you faster.";
/// What the shop's side sends to show the button again.
pub const PARTNER_BUY_LINE: &str = "🛒 Sẵn sàng mua? Bấm Mua ngay để đặt hàng tại cửa hàng chính hãng. · Ready to buy? Tap Buy now to order from the official store.";

/// The two texts a `partner_welcome` message may have.
pub const PARTNER_WELCOME_LINES: [&str; 2] = [PARTNER_WELCOME_LINE, PARTNER_BUY_WELCOME_LINE];

/// Whether the "Buy now" button stands under a message: by its kind and its exact text.
#[must_use]
pub fn is_partner_buy_message(kind: Option<&str>, body: &str) -> bool {
    match kind {
        Some("partner_welcome") => body == PARTNER_BUY_WELCOME_LINE,
        Some("partner_buy") => body == PARTNER_BUY_LINE,
        _ => false,
    }
}

/// The reader's half of one of the three lines: Vietnamese for `vi`, English for everybody else. Any other text comes back as it is.
#[must_use]
pub fn localize_partner_welcome<'a>(text: &'a str, lang: &str) -> Cow<'a, str> {
    let ours = PARTNER_WELCOME_LINES.contains(&text) || text == PARTNER_BUY_LINE;
    // None of the three has a " · " inside a half; its mark ends at the first space.
    let parts = text.split_once(" · ").zip(text.split_once(' '));
    match parts.filter(|_| ours) {
        Some(((vi, en), (mark, _))) => half(vi, &format!("{mark} {en}"), lang).to_owned().into(),
        None => text.into(),
    }
}

/// A number typed into the chat, as the site stores numbers (`+84…`). `None` when it is no phone number.
#[must_use]
pub fn typed_phone(raw: &str) -> Option<String> {
    let phone = normalize_phone(raw);
    let digits = phone.bytes().filter(u8::is_ascii_digit).count();
    ((9..=15).contains(&digits) && contains_phone_number(&phone)).then_some(phone)
}

/// The chat message that shares a number.
#[must_use]
pub fn phone_share_text(phone: &str) -> String {
    format!("📞 {phone}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// `scripts/contract/export.ts` writes the file: it moves with the TypeScript, and a line that did not move with it fails here.
    #[test]
    fn the_lines_are_those_of_typescript() {
        for line in [
            PARTNER_WELCOME_LINE,
            PARTNER_BUY_WELCOME_LINE,
            PARTNER_BUY_LINE,
        ] {
            let of_ours = |l: &&crate::chat_lines::SystemLine| l.stored == line;
            let known = crate::chat_lines::SYSTEM_LINES.iter().find(of_ours);
            let known = known.unwrap();
            let marked = |half: &str| format!("{} {half}", known.mark);
            assert_eq!(localize_partner_welcome(line, "vi"), marked(&known.vi));
            assert_eq!(localize_partner_welcome(line, "en"), marked(&known.en));
        }
    }

    #[test]
    fn answers_as_typescript() {
        let mut count = 0;
        for line in include_str!("../tests/fixtures/shared-lib-39-lines.jsonl").lines() {
            let (op, args, want): (String, Vec<Option<String>>, Value) =
                serde_json::from_str(line).unwrap();
            let first = args.first().and_then(Option::as_deref);
            let got: Value = match op.as_str() {
                "buy" => is_partner_buy_message(first, args[1].as_deref().unwrap()).into(),
                "half" => localize_partner_welcome(first.unwrap(), args[1].as_deref().unwrap())
                    .into_owned()
                    .into(),
                "typed" => typed_phone(first.unwrap()).into(),
                "share" => phone_share_text(first.unwrap()).into(),
                "lines" => PARTNER_WELCOME_LINES.to_vec().into(),
                _ => unreachable!(),
            };
            assert_eq!(got, want, "{line}");
            count += 1;
        }
        assert!(count > 60, "{count}");
    }
}
