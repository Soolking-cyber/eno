//! `src/lib/payments/vietqr.ts`: a NAPAS 247 transfer as an `EMVCo` code. Every object is a two-digit tag, a two-digit length and the value;
//! a wrong length is no error to a bank app but another account.

const NAPAS: &str = "A000000727";
const TO_ACCOUNT: &str = "QRIBFTTA";
const DONG: &str = "704";
const LONGEST_MEMO: usize = 25;
const SHORTEST_MEMO: usize = 4;
/// `Number.MAX_SAFE_INTEGER` has 16 digits, the amount at most 13.
const MOST: u64 = 9_999_999_999_999;

/// A beneficiary that passed the checks: six digits of a bank and 4 to 19 of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    bank: String,
    account: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    BadBankBin,
    BadAccount,
    BadAmount,
    BadMemo,
}

impl Refusal {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::BadBankBin => "bad_bank_bin",
            Self::BadAccount => "bad_account",
            Self::BadAmount => "bad_amount",
            Self::BadMemo => "bad_memo",
        }
    }
}

impl Target {
    /// Both values already trimmed as JavaScript trims.
    pub fn new(bank: &str, account: &str) -> Result<Self, Refusal> {
        if !digits(bank, 6, 6) {
            return Err(Refusal::BadBankBin);
        }
        if !digits(account, 4, 19) {
            return Err(Refusal::BadAccount);
        }
        Ok(Self {
            bank: bank.to_owned(),
            account: account.to_owned(),
        })
    }

    #[must_use]
    pub fn bank(&self) -> &str {
        &self.bank
    }

    #[must_use]
    pub fn account(&self) -> &str {
        &self.account
    }
}

fn digits(text: &str, least: usize, most: usize) -> bool {
    (least..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// What every bank keeps of a memo: capitals, digits and single spaces, 25 characters at most. `decomposed` is the text in NFD.
#[must_use]
pub fn memo(decomposed: &str) -> String {
    let mut memo = String::new();
    for c in decomposed.chars() {
        let c = match c {
            '\u{300}'..='\u{36f}' => continue,
            'đ' | 'Đ' => 'D',
            c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
            _ => ' ',
        };
        if c != ' ' || !(memo.is_empty() || memo.ends_with(' ')) {
            memo.push(c);
        }
    }
    // In this order, as in TypeScript: the cut may leave a space at the end.
    memo.truncate(memo.trim_end().len());
    memo.truncate(LONGEST_MEMO);
    memo
}

/// CRC-16/CCITT-FALSE as four capital hexadecimal digits.
#[must_use]
pub fn crc(text: &str) -> String {
    let mut crc = 0xffff_u16;
    for byte in text.bytes() {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x1021
            };
        }
    }
    format!("{crc:04X}")
}

/// Every value here is ASCII and far below 100 bytes: a [`Target`], an amount, a [`memo`] and the constants above.
fn object(tag: &str, value: &str) -> String {
    format!("{tag}{:02}{value}", value.len())
}

/// The code for one payment of `dong`. `memo` comes from [`memo`]: a text that function would change is refused.
pub fn payload(target: &Target, dong: u64, memo: &str) -> Result<String, Refusal> {
    if !(1..=MOST).contains(&dong) {
        return Err(Refusal::BadAmount);
    }
    let letters = memo.bytes().filter(|b| *b != b' ').count();
    if letters < SHORTEST_MEMO || memo.len() > LONGEST_MEMO || !is_memo(memo) {
        return Err(Refusal::BadMemo);
    }
    let beneficiary = object("00", &target.bank) + &object("01", &target.account);
    let merchant = object("00", NAPAS) + &object("01", &beneficiary) + &object("02", TO_ACCOUNT);
    let body = object("00", "01")
        // 12: for one payment, because the amount is in it.
        + &object("01", "12")
        + &object("38", &merchant)
        + &object("53", DONG)
        + &object("54", &dong.to_string())
        + &object("58", "VN")
        + &object("62", &object("08", memo))
        + "6304";
    let crc = crc(&body);
    Ok(body + &crc)
}

fn is_memo(memo: &str) -> bool {
    memo.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
        && !memo.starts_with(' ')
        // The cut at 25 characters can leave a space at the end, nothing else can.
        && (!memo.ends_with(' ') || memo.len() == LONGEST_MEMO)
        && !memo.contains("  ")
}

/// Whether the checksum at the end belongs to what stands before it.
#[must_use]
pub fn is_whole(payload: &str) -> bool {
    let Some(cut) = payload.len().checked_sub(4) else {
        return false;
    };
    match (payload.get(..cut), payload.get(cut..)) {
        (Some(body), Some(sum)) => body.ends_with("6304") && crc(body).eq_ignore_ascii_case(sum),
        _ => false,
    }
}

/// The first `size` characters, counted as JavaScript counts them.
fn first(text: &str, size: usize) -> Option<&str> {
    let mut left = size;
    let mut end = 0;
    for c in text.chars() {
        if left == 0 {
            break;
        }
        left = left.checked_sub(c.len_utf16())?;
        end += c.len_utf8();
    }
    (left == 0).then(|| &text[..end])
}

/// The objects of one level, up to the first that is broken.
#[must_use]
pub fn objects(payload: &str) -> Vec<(&str, &str)> {
    let mut objects = Vec::new();
    let mut rest = payload;
    while let (Some(tag), Some(size)) = (rest.get(..2), rest.get(2..4)) {
        if !digits(size, 2, 2) {
            break;
        }
        let size = size.bytes().fold(0, |n, b| n * 10 + usize::from(b - b'0'));
        let Some(value) = rest.get(4..).and_then(|rest| first(rest, size)) else {
            break;
        };
        objects.push((tag, value));
        rest = &rest[4 + value.len()..];
    }
    objects
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The real code of `vietqr.test.ts`, made by a bank.
    const REAL: &str = "00020101021238570010A00000072701270006970415011300110019324180208QRIBFTTA53037045406120000\
                        5802VN62170813ung ho lu lut6304C15C";

    fn of<'a>(objects: &[(&'a str, &'a str)], tag: &str) -> &'a str {
        objects.iter().find(|object| object.0 == tag).unwrap().1
    }

    #[test]
    fn a_code_of_a_bank_is_read_and_its_sum_agrees() {
        assert_eq!(crc(&REAL[..REAL.len() - 4]), "C15C");
        assert!(is_whole(REAL));
        assert!(!is_whole(&REAL.replace("120000", "120001")));
        for text in ["", "C15C", "63", "é15C", "6304"] {
            assert!(!is_whole(text), "{text}");
        }
        let top = objects(REAL);
        assert_eq!((of(&top, "53"), of(&top, "54")), ("704", "120000"));
        assert_eq!(of(&objects(of(&top, "62")), "08"), "ung ho lu lut");
        // CRC-16/CCITT-FALSE of the usual check text.
        assert_eq!(crc("123456789"), "29B1");
        assert_eq!(crc(""), "FFFF");
    }

    #[test]
    fn our_code_says_what_it_was_given() {
        let target = Target::new("970415", "0011001932418").unwrap();
        let made = payload(&target, 250_000, "ENO ORDER 7X2K").unwrap();
        assert_eq!(
            made,
            "00020101021238570010A00000072701270006970415011300110019324180208QRIBFTTA53037045406250000\
             5802VN62180814ENO ORDER 7X2K6304"
                .to_owned()
                + &made[made.len() - 4..]
        );
        assert!(is_whole(&made));
        let top = objects(&made);
        let again: String = top.iter().map(|(tag, value)| object(tag, value)).collect();
        assert_eq!(again, made);
        let merchant = objects(of(&top, "38"));
        let beneficiary = objects(of(&merchant, "01"));
        assert_eq!(of(&beneficiary, "01"), "0011001932418");
    }

    #[test]
    fn what_a_bank_would_read_differently_is_refused() {
        for bank in ["97041", "9704155", "97041a", "", " 970415", "９７０４１５"] {
            assert_eq!(Target::new(bank, "0011001932418"), Err(Refusal::BadBankBin));
        }
        for account in ["", "123", "ABC123", "0011-0019-324", "12345678901234567890"] {
            assert_eq!(Target::new("970415", account), Err(Refusal::BadAccount));
        }
        let target = Target::new("970415", "1234").unwrap();
        for dong in [0, MOST + 1, u64::MAX] {
            assert_eq!(payload(&target, dong, "AB12"), Err(Refusal::BadAmount));
        }
        assert!(payload(&target, MOST, "AB12").is_ok());
        for memo in [
            "",
            "ABC",
            "A B C",
            "ab12",
            " AB12",
            "AB12 ",
            "AB  12",
            "AB/12",
            "ABCDE ABCDE ABCDE ABCDE AB",
        ] {
            assert_eq!(payload(&target, 1, memo), Err(Refusal::BadMemo), "{memo}");
        }
    }

    #[test]
    fn a_memo_is_what_banks_keep() {
        for (text, expected) in [
            (
                "Đo\u{31b}n ha\u{300}ng so\u{302}\u{301} 42",
                "DON HANG SO 42",
            ),
            ("ENO/ORDER#7X2K", "ENO ORDER 7X2K"),
            ("  ENO    7X2K  ", "ENO 7X2K"),
            ("—–—", ""),
            ("abcdefghijklmnopqrstuvwx yz", "ABCDEFGHIJKLMNOPQRSTUVWX "),
        ] {
            assert_eq!(memo(text), expected);
        }
        assert_eq!(memo(&"x".repeat(80)).len(), 25);
    }

    #[test]
    fn a_broken_object_ends_the_reading() {
        for (text, count) in [
            ("000201", 1),
            ("00020", 0),
            ("0002010", 1),
            ("00+101", 0),
            ("0001é", 1),
            ("0002é", 0),
            ("0001é5802VN", 2),
        ] {
            assert_eq!(objects(text).len(), count, "{text}");
        }
    }
}
