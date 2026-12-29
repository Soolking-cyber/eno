//! `src/lib/listing-langs.ts` and `src/lib/listing-langs-server.ts`: the languages a listing has an address in.
//!
//! ⛔ Only a language its own words are in. The head, the structured data and the sitemaps all ask here, so they cannot disagree.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};

use eno_ai::translate::{hash, written_by_machine};
use eno_base::{
    detect_lang::{reads_as_vietnamese, title_shown_translated_in_english},
    i18n_langs::{Language, in_every_language, is_ui_only},
    lang_pinned::{
        FolderLang, ViPilot, folder_indexed, folder_path, hreflang_of, in_row_family, vi_twin_path,
    },
    languages::language_code,
};
use eno_db::{Db, DbError, DbTime, sqlx};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::trim;

const MIN_VI_DESCRIPTION_CHARS: usize = 200;
/// Hashes in one read.
const CHUNK: usize = 2_000;

/// A language a listing's words can be saved in: a folder's, or English for one written in Vietnamese.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SavedLang {
    En,
    Folder(FolderLang),
}

impl SavedLang {
    fn language(self) -> Language {
        match self {
            Self::En => Language::En,
            Self::Folder(folder) => folder.language(),
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        language_code(self.language())
    }
}

/// What the rules read of a listing.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ListingWords {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: Option<String>,
    pub description_vi: Option<String>,
    pub created_at: DbTime,
    pub seller_id: String,
}

fn words(text: Option<&String>) -> Option<&str> {
    text.map(|t| trim(t)).filter(|t| !t.is_empty())
}

impl ListingWords {
    fn written_in_vietnamese(&self) -> bool {
        reads_as_vietnamese(self.description.as_deref().unwrap_or_default())
    }

    /// The description `/vi` prints: the Vietnamese one, else the listing's own.
    fn vi_description(&self) -> &str {
        words(self.description_vi.as_ref())
            .or_else(|| words(self.description.as_ref()))
            .unwrap_or_default()
    }

    /// In the interface-only languages only a new listing's checked rows are shown.
    #[allow(clippy::cast_precision_loss)]
    fn may_read(&self, lang: SavedLang) -> bool {
        !is_ui_only(lang.language())
            || in_every_language(self.created_at.millis() as f64, Some(&self.seller_id))
    }
}

/// `hasListingViTwin`. `saved`: the languages the listing's words are saved in.
#[must_use]
pub fn has_listing_vi_twin(l: &ListingWords, saved: &[SavedLang]) -> bool {
    let body = l.vi_description();
    let other_page = if l.written_in_vietnamese() {
        saved.contains(&SavedLang::En)
    } else {
        words(l.title_vi.as_ref()).is_some()
    };
    other_page && body.chars().count() >= MIN_VI_DESCRIPTION_CHARS && reads_as_vietnamese(body)
}

/// `servesListingLangs`.
#[must_use]
pub fn serves_listing_langs(id: &str, lists: &ViPilot) -> bool {
    in_row_family(&format!("/listings/{id}"), lists)
}

/// `listingAlternates`: the languages of a listing's page and their addresses, `x-default` last; `None` with one language alone. `origin`
/// has no slash at its end.
#[must_use]
pub fn listing_alternates(
    l: &ListingWords,
    saved: &[SavedLang],
    origin: &str,
    lists: &ViPilot,
) -> Option<IndexMap<&'static str, String>> {
    if !serves_listing_langs(&l.id, lists) {
        return None;
    }
    let path = format!("/listings/{}", l.id);
    let plain = format!("{origin}{path}");
    let own = if l.written_in_vietnamese() && !saved.contains(&SavedLang::En) {
        "vi-VN"
    } else {
        "en"
    };
    let mut set = IndexMap::from([(own, plain.clone())]);
    if has_listing_vi_twin(l, saved) {
        set.insert("vi-VN", format!("{origin}{}", vi_twin_path(&path)));
    }
    for folder in &lists.folders {
        if saved.contains(&SavedLang::Folder(*folder)) && folder_indexed(*folder, lists) {
            let lang = hreflang_of(language_code(folder.language()));
            set.insert(lang, format!("{origin}{}", folder_path(*folder, &path)));
        }
    }
    if set.len() == 1 {
        return None;
    }
    set.insert("x-default", plain);
    Some(set)
}

/// The keys a listing's title and description are saved under; no description, no page in another language.
fn keys(l: &ListingWords) -> (String, Option<String>) {
    let body = l.description.as_ref().filter(|d| !trim(d).is_empty());
    (hash(&l.title), body.map(|d| hash(d)))
}

/// `listingFolderLangs`: for each listing which of `langs` its title and its description are both saved in, in their order. Only the keys of
/// the texts are read.
///
/// # Errors
/// The database's.
pub async fn listing_folder_langs(
    db: &Db,
    listings: &[&ListingWords],
    langs: &[SavedLang],
) -> Result<HashMap<String, Vec<SavedLang>>, DbError> {
    if langs.is_empty() || listings.is_empty() {
        return Ok(HashMap::new());
    }
    let asked: Vec<_> = listings.iter().map(|l| (*l, keys(l))).collect();
    let mut hashes = IndexSet::new();
    for (_, (title, body)) in &asked {
        if let Some(body) = body {
            hashes.insert(title.as_str());
            hashes.insert(body.as_str());
        }
    }
    let hashes: Vec<&str> = hashes.into_iter().collect();
    let by_code: HashMap<&str, SavedLang> = langs.iter().map(|l| (l.as_str(), *l)).collect();
    let codes: Vec<&str> = by_code.keys().copied().collect();
    let mut have: HashSet<(SavedLang, String)> = HashSet::new();
    for some in hashes.chunks(CHUNK) {
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT id, hash, target FROM "Translation" WHERE hash = ANY($1) AND target = ANY($2)"#,
        )
        .bind(some)
        .bind(&codes)
        .fetch_all(db)
        .await?;
        for (id, hash, target) in rows {
            if let Some(lang) = by_code.get(target.as_str())
                && (!is_ui_only(lang.language()) || !written_by_machine(&id))
            {
                have.insert((*lang, hash));
            }
        }
    }
    let saved = |lang: SavedLang, key: &String| have.contains(&(lang, key.clone()));
    let readable = |l: &ListingWords, lang: SavedLang, title: &String, body: &String| {
        l.may_read(lang)
            && saved(lang, body)
            // The English page shows a title that needs no translation as it is.
            && (saved(lang, title)
                || (lang == SavedLang::En && !title_shown_translated_in_english(&l.title, None)))
    };
    let out = asked.iter().map(|(l, (title, body))| {
        let of = |body| {
            let langs = langs.iter().copied();
            langs
                .filter(|lang| readable(l, *lang, title, body))
                .collect()
        };
        (l.id.clone(), body.as_ref().map_or_else(Vec::new, of))
    });
    Ok(out.collect())
}

#[cfg(test)]
#[path = "listing_langs_tests.rs"]
mod tests;
