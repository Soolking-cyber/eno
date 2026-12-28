//! `src/lib/chat-lang.ts`; unit `area:messages#1`, note `area-messages-1.md`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatLang {
    Vi,
    En,
    Fr,
    Ms,
    Latin,
    Ko,
    Ja,
    Zh,
    Ru,
    Th,
    Km,
    Hi,
    Ar,
    Und,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marks {
    None,
    Partial,
    Full,
}

#[derive(Clone, Debug)]
pub struct Detected {
    pub lang: Option<ChatLang>,
    pub marks: Marks,
}

pub fn deaccent(s: &str) -> String {
    todo!()
}

pub fn is_vi_syllable(token: &str) -> bool {
    todo!()
}

pub fn detect_chat_lang(raw: &str) -> Detected {
    todo!()
}

pub fn foreign_to(lang: Option<ChatLang>, reader: &str) -> bool {
    todo!()
}
