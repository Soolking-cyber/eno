import 'server-only'
import { readFile, readdir } from 'node:fs/promises'
import { join } from 'node:path'
import { cache } from 'react'
import { FOLDER_LANGS } from '@/lib/lang-pinned'

/**
 * ⛔ A FOLDER ARTICLE'S WORDS (src/content/i18n/<lang>/<family>/<slug>.json, written by scripts/translate-content.mjs): the English
 * document with each string replaced by its translation, keyed by the English sentence. A sentence with no row stays English, so
 * an edited English guide never shows a stale translation. Which articles are complete enough for a page: FOLDER_MISSING.
 * ⛔ 'phone-guides' (the English phone guides at the site root, src/content/phone-guides; 2026-12-15) MAY BE ABSENT: a language without the
 * directory has none of them translated, and articleStrings answers {} as for any file it lacks. So it is in no list below that throws on a
 * missing directory (folderCopy), and scripts/gen-folder-content.mjs does not ask a live folder for it (OPTIONAL).
 */
export type ArticleFamily = 'guides' | 'teach-in-vietnam' | 'tools' | 'article-chrome' | 'phone-guides'
export type ArticleStrings = Readonly<Record<string, string>>

/**
 * ⛔ READ FROM DISK WHEN A PAGE ASKS, NEVER IMPORTED. Imported, every language's files went through the bundler: 21 languages took 16 GB
 * to compile and 20 GB in all against 5 GB and 10 GB for one (2026-12-03), and the box that builds has 5-7 GB free. Read from disk, 21 cost
 * what one did. The build's tracer follows this read into .next/standalone, next.config.ts outputFileTracingIncludes names the files
 * outright (preview, CI), and the Dockerfile copies the folder whole (production).
 */
const dirOf = (lang: string, family: ArticleFamily) => join(process.cwd(), 'src', 'content', 'i18n', lang, family)

/** A folder article's strings; {} when it has no file (FOLDER_MISSING keeps it out of the folder). ⛔ Any other failure throws, or English would be cached as the folder's page. */
export const articleStrings = cache(async (lang: string, family: ArticleFamily, slug: string): Promise<ArticleStrings> => {
  if (!(FOLDER_LANGS as readonly string[]).includes(lang)) throw new Error(`[article-text] not a folder language: ${lang}`)
  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug)) return {}
  let text: string
  try {
    text = await readFile(join(dirOf(lang, family), `${slug}.json`), 'utf8')
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return {}
    throw e
  }
  return (JSON.parse(text) as { strings: Record<string, string> }).strings
})

/** Keys whose strings are not words a reader sees — the same set scripts/translate-content.mjs skips (article-text.test.ts). */
export const SKIP_KEYS: ReadonlySet<string> = new Set(['id', 'slug', 'url', 'href', 'related', 'after', 'type', 'tone', 'kind', 'format', 'formula', 'when', 'lastChecked', 'sources', 'vi', 'unit', 'source', 'asOf', 'link'])

/**
 * A table with a column headed "English" and one headed "Tiếng Việt" is a text to copy in both languages (a contract template): those two columns stay as written,
 * even where a cell equals a sentence translated elsewhere on the page. The same rule as scripts/translate-content.mjs copyColumns (article-text.test.ts).
 */
export function copyColumns(table: object): number[] {
  const { headers } = table as { headers?: unknown }
  const both = ['English', 'Tiếng Việt'].map((name) => (Array.isArray(headers) ? headers.findIndex((h) => typeof h === 'string' && h.trim() === name) : -1))
  return both.includes(-1) ? [] : both
}

export function swapStrings<T>(doc: T, strings: ArticleStrings, key = ''): T {
  if (SKIP_KEYS.has(key)) return doc
  if (typeof doc === 'string') return (Object.hasOwn(strings, doc) ? strings[doc] : doc) as T
  if (Array.isArray(doc)) return doc.map((x) => swapStrings(x, strings, key)) as T
  if (doc && typeof doc === 'object') {
    const kept = copyColumns(doc)
    const cells = (row: unknown) => (Array.isArray(row) ? row.map((x, i) => (kept.includes(i) ? x : swapStrings(x, strings))) : row)
    return Object.fromEntries(Object.entries(doc).map(([k, v]) => [k, !kept.length ? swapStrings(v, strings, k) : k === 'headers' ? cells(v) : k === 'rows' && Array.isArray(v) ? v.map(cells) : swapStrings(v, strings, k)])) as T
  }
  return doc
}

/**
 * The copy the interface dictionary lacks, English → the folder's language (ui-dict.server.ts adds it): the tools Reach writes, and the
 * lines code holds in two languages outside the UI harvest (src/content/article-chrome/copy.json, scripts/gen-folder-content.mjs).
 * ⚠️ A tool prints its long text paragraph by paragraph and line by line, so each piece is a key of its own where the pieces pair up.
 * ⛔ A family folder that is not there THROWS: the language's dictionary then does not load, and no page renders without it (ui-dict.server.ts).
 */
export async function folderCopy(lang: string): Promise<Record<string, string>> {
  const out: Record<string, string> = {}
  // The other two families hold the articles themselves: their folders are looked at here so that a server without them says so at once.
  // ⛔ Never 'phone-guides': its directory may be absent (a language with no phone guide translated yet), and that is no error.
  for (const family of ['article-chrome', 'tools', 'guides', 'teach-in-vietnam'] as const) {
    const slugs = (await readdir(dirOf(lang, family))).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).sort()
    if (!slugs.length) throw new Error(`[article-text] ${lang}/${family} is empty`)
    if (family !== 'article-chrome' && family !== 'tools') continue
    for (const slug of slugs) for (const [en, tx] of Object.entries(await articleStrings(lang, family, slug))) {
      out[en] = tx
      // Only a tool prints its text in pieces: a line of a help answer ("Paying") must not become the translation of a button.
      if (family !== 'tools') continue
      for (const cut of [/\n\s*\n/, /\n/]) {
        const a = en.split(cut), b = tx.split(cut)
        if (a.length > 1 && a.length === b.length) a.forEach((x, i) => { if (x.trim() && b[i].trim()) out[x.trim()] ??= b[i].trim() })
      }
    }
  }
  return out
}
