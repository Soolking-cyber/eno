import 'server-only'
import { ARTICLE_TEXT } from './article-text.generated'

/**
 * ⛔ A FOLDER ARTICLE'S WORDS (src/content/i18n/<lang>/<family>/<slug>.json, written by scripts/translate-content.mjs): the English
 * document with each string replaced by its translation, keyed by the English sentence. A sentence with no row stays English, so
 * an edited English guide never shows a stale translation. Which articles are complete enough for a page: FOLDER_MISSING.
 */
export type ArticleFamily = 'guides' | 'teach-in-vietnam' | 'tools' | 'article-chrome'
export type ArticleStrings = Readonly<Record<string, string>>

export async function articleStrings(lang: string, family: ArticleFamily, slug: string): Promise<ArticleStrings> {
  const load = Object.hasOwn(ARTICLE_TEXT, `${lang}/${family}/${slug}`) ? ARTICLE_TEXT[`${lang}/${family}/${slug}`] : null
  return load ? (await load()).default.strings : {}
}

/** Keys whose strings are not words a reader sees — the same set scripts/translate-content.mjs skips (article-text.test.ts). */
export const SKIP_KEYS: ReadonlySet<string> = new Set(['id', 'slug', 'url', 'href', 'related', 'after', 'type', 'tone', 'kind', 'format', 'formula', 'when', 'lastChecked', 'sources', 'vi', 'unit'])

export function swapStrings<T>(doc: T, strings: ArticleStrings, key = ''): T {
  if (SKIP_KEYS.has(key)) return doc
  if (typeof doc === 'string') return (Object.hasOwn(strings, doc) ? strings[doc] : doc) as T
  if (Array.isArray(doc)) return doc.map((x) => swapStrings(x, strings, key)) as T
  if (doc && typeof doc === 'object') return Object.fromEntries(Object.entries(doc).map(([k, v]) => [k, swapStrings(v, strings, k)])) as T
  return doc
}

/**
 * The copy the interface dictionary lacks, English → the folder's language (ui-dict.server.ts adds it): the tools Reach writes, and the
 * lines code holds in two languages outside the UI harvest (src/content/article-chrome/copy.json, scripts/gen-folder-content.mjs).
 * ⚠️ A tool prints its long text paragraph by paragraph and line by line, so each piece is a key of its own where the pieces pair up.
 */
export async function folderCopy(lang: string): Promise<Record<string, string>> {
  const out: Record<string, string> = {}
  for (const key of Object.keys(ARTICLE_TEXT)) {
    if (!key.startsWith(`${lang}/tools/`) && !key.startsWith(`${lang}/article-chrome/`)) continue
    for (const [en, tx] of Object.entries((await ARTICLE_TEXT[key]()).default.strings)) {
      out[en] = tx
      // Only a tool prints its text in pieces: a line of a help answer ("Paying") must not become the translation of a button.
      if (!key.startsWith(`${lang}/tools/`)) continue
      for (const cut of [/\n\s*\n/, /\n/]) {
        const a = en.split(cut), b = tx.split(cut)
        if (a.length > 1 && a.length === b.length) a.forEach((x, i) => { out[x.trim()] ??= b[i].trim() })
      }
    }
  }
  return out
}
