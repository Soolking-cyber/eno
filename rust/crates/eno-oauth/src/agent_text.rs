//! `src/lib/agent-text.ts`; unit `shared:lib#4`, note `shared-lib-4.md`.
//!
//! `ENO_DESK_SELLER_IDS` is [`is_eno_desk`].
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::phone::contains_phone_number;
use eno_base::rental_check_desk_ids::RENTAL_DESK_SELLER_IDS;
use eno_base::support_thread::SUPPORT_SELLER_ID;
use eno_base::teachers_job_dms_constants::JOBS_DESK_SELLER_ID;
use eno_base::utils::no_odd_letters;
use js_compat::text::nfkc;
use regress::Regex;
use url::Url;

pub const AGENT_NEW_THREADS_PER_DAY: i32 = 10;

pub const AI_PREFIX: &str = "🤖 AI: ";

pub const CONTACT_RULE: &str = "Keep contact details and payment details out of agent messages: people arrange those themselves in the app.";

const OWN_HOST: &str = "eno.vn";
const LONG: &str = "It contains a long number (an account or phone number?). Write amounts grouped, such as 3.500.000 đ.";
const ACCOUNT: &str = "It looks like a bank account number. Payment is arranged between the people themselves, never by an agent.";

/// One of our own desks. An agent negotiates with people, never with eno.
#[must_use]
pub fn is_eno_desk(seller_id: &str) -> bool {
    RENTAL_DESK_SELLER_IDS.contains(&seller_id)
        || [JOBS_DESK_SELLER_ID, SUPPORT_SELLER_ID].contains(&seller_id)
}

struct Rules {
    email: Regex,
    link: Regex,
    number: Regex,
    blocked_digits: Regex,
    grouped_amount: Regex,
    account_words: Regex,
    off_app: Regex,
}

/// `None` only if one does not compile; a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let rule = |source: &str| Regex::with_flags(source, "i").ok();
    Some(Rules {
        // TypeScript has a `+` before the `@`. One character finds the same texts, without trying a long word from each of its letters.
        email: rule(r"[^\s@<>()]@[^\s@<>()]+\.[a-z]{2,}")?,
        link: rule(
            r"\b(?:https?:\/\/|www\.)[^\s]+|\b[a-z0-9][a-z0-9-]{0,62}\.(?:com|net|org|vn|io|me|co|info|xyz|top|shop|link|ly|app|site|online|store|biz|gg|to|cc)\b(?:\/[^\s]*)?",
        )?,
        number: rule(r"\d[\d.,]*\d|\d")?,
        blocked_digits: rule(r"\b\d{3,4}(?:[ -]\d{2,4}){2,}\b")?,
        grouped_amount: rule(r"^[1-9]\d{0,2}(?:[.,]\d{3})+$")?,
        account_words: rule(
            r"\b(?:stk|số\s*tk|số\s*tài\s*khoản|tài\s*khoản|account\s*(?:number|no\.?)|acc\s*no|iban|swift|bank\s*transfer|chuyển\s*khoản|ngân\s*hàng|vietcombank|vcb|techcombank|tcb|bidv|agribank|vietinbank|acb|vpbank|tpbank|sacombank|mb\s*bank|momo|zalopay|vnpay)\b",
        )?,
        off_app: rule(
            r"\b(?:zalo|telegram|whats\s?app|viber|wechat|kakao|signal|line\s+id|messenger|instagram|facebook|fb)\b|(?:^|\s)@[a-z0-9_.]{3,}",
        )?,
    })
});

fn without_www(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

fn is_own(link: &str) -> bool {
    let scheme = |s: &str| {
        link.get(..s.len())
            .is_some_and(|l| l.eq_ignore_ascii_case(s))
    };
    let url = if scheme("https://") || scheme("http://") {
        Url::parse(link)
    } else {
        Url::parse(&format!("https://{link}"))
    };
    let Some(host) = url.ok().and_then(|url| url.host_str().map(str::to_owned)) else {
        return false;
    };
    let host = without_www(&host);
    host == OWN_HOST || host.ends_with(".eno.vn")
}

fn digits(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_digit).count()
}

/// Why an agent may not send this text; `None` when it may.
#[must_use]
pub fn agent_text_problem(raw: &str) -> Option<&'static str> {
    problem(raw, contains_phone_number)
}

fn problem(raw: &str, phone: impl Fn(&str) -> bool) -> Option<&'static str> {
    let text = nfkc(raw).replace(
        [
            '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}', '\u{ad}',
        ],
        "",
    );
    if phone(&text) {
        return Some("It contains a phone number.");
    }
    // Without the rules nothing can be let through.
    let Some(rules) = RULES.as_ref() else {
        return Some(LONG);
    };
    let plain = no_odd_letters(&text);
    if rules.email.find(&plain).is_some() {
        return Some("It contains an email address.");
    }
    if rules.off_app.find(&plain).is_some() {
        return Some("It moves the chat to another app or handle.");
    }
    if rules
        .link
        .find_iter(&plain)
        .any(|m| !is_own(&text[m.range()]))
    {
        return Some("It contains a link to another site.");
    }
    let account_talk = rules.account_words.find(&plain).is_some();
    let too_long = rules.number.find_iter(&text).any(|m| {
        let number = &text[m.range()];
        let grouped = rules.grouped_amount.find(number).is_some();
        digits(number) >= 9 && (account_talk || !grouped)
    });
    if too_long {
        return Some(if account_talk { ACCOUNT } else { LONG });
    }
    let mut blocks = rules.blocked_digits.find_iter(&text);
    blocks
        .any(|m| digits(&text[m.range()]) >= 9)
        .then_some(LONG)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Case {
        text: String,
        phone: bool,
        out: Option<String>,
    }

    fn cases() -> Vec<Case> {
        let kept = include_str!("../tests/fixtures/shared-lib-4-agent-text.jsonl");
        let full = std::env::var("SHARED_LIB_4_FULL").ok();
        let full =
            full.map(|dir| std::fs::read_to_string(format!("{dir}/agent-text.jsonl")).unwrap());
        let text = full.as_deref().unwrap_or(kept);
        let odd = include_str!("../tests/fixtures/shared-lib-3-agent-odd.jsonl");
        text.lines()
            .chain(odd.lines())
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn compare(check: impl Fn(&Case) -> Option<&'static str>) {
        let mut kinds = std::collections::HashSet::new();
        let mut wrong = Vec::new();
        for case in cases() {
            let got = check(&case);
            if got != case.out.as_deref() {
                wrong.push(format!("{:?}: {got:?}, not {:?}", case.text, case.out));
            }
            kinds.insert(case.out);
        }
        assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
        assert_eq!(kinds.len(), 7);
    }

    #[test]
    fn as_typescript_with_its_telephone_numbers() {
        compare(|case| problem(&case.text, |_| case.phone));
    }

    #[test]
    fn as_typescript() {
        compare(|case| agent_text_problem(&case.text));
    }

    #[test]
    fn desks() {
        assert!(is_eno_desk("eno-rental-desk") && is_eno_desk("eno-rental-desk-forum"));
        assert!(is_eno_desk("eno-jobs-desk") && is_eno_desk("eno-support-desk"));
        assert!(!is_eno_desk("x"));
    }
}
