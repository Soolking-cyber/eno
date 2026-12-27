import 'server-only'
import crypto from 'crypto'
import { unstable_cache } from 'next/cache'
import { db } from '@/lib/db'
import { inEveryLanguage, UI_ONLY_LANGS } from '@/lib/i18n/langs'
import type { FolderLang } from '@/lib/lang-pinned'
import { listingFoldersTag } from '@/lib/listing-folders-tag'
import { titleShownTranslatedInEnglish } from '@/lib/detect-lang'
import type { SavedLang } from '@/lib/listing-langs'
import { cachedTranslations, writtenByMachine } from '@/lib/translate'

export type ListingWords = { id: string; title: string; description: string | null; createdAt: Date; sellerId: string }

const hash = (text: string) => crypto.createHash('sha1').update(text).digest('hex')
/** Hashes per read: well under the driver's parameter cap. */
const CHUNK = 2_000

/**
 * ⛔ MAY A LISTING BE READ IN THIS LANGUAGE FROM SAVED ROWS — what its page prints (listing-content.tsx useLocalizedSource): in the
 * twelve interface-only languages only a new listing's CHECKED rows are shown (translate.ts writtenByMachine), in the others any row.
 */
const mayRead = (l: Pick<ListingWords, 'createdAt' | 'sellerId'>, lang: SavedLang) => !UI_ONLY_LANGS.has(lang) || inEveryLanguage(l.createdAt.getTime(), l.sellerId)

/** The folders a listing can be read in once its words are saved. */
export const readableFolders = (l: Pick<ListingWords, 'createdAt' | 'sellerId'>, langs: readonly FolderLang[]): FolderLang[] => langs.filter((lang) => mayRead(l, lang))

/** Which of `langs` each listing's title AND description are both saved in. Reads keys only, never the texts: a sitemap asks for
 * thousands. `en` needs no title row where the English page shows the title as written. */
export async function listingFolderLangs(listings: readonly ListingWords[], langs: readonly SavedLang[]): Promise<Map<string, SavedLang[]>> {
  const out = new Map<string, SavedLang[]>()
  if (!langs.length || !listings.length) return out
  const keys = listings.map((l) => ({ l, title: hash(l.title), body: l.description?.trim() ? hash(l.description) : null }))
  const hashes = [...new Set(keys.flatMap((k) => (k.body ? [k.title, k.body] : [])))]
  const have = new Set<string>()
  for (let i = 0; i < hashes.length; i += CHUNK) {
    const rows = await db.translation.findMany({ where: { hash: { in: hashes.slice(i, i + CHUNK) }, target: { in: [...langs] } }, select: { id: true, hash: true, target: true } })
    for (const r of rows) if (!UI_ONLY_LANGS.has(r.target as FolderLang) || !writtenByMachine(r.id)) have.add(`${r.target} ${r.hash}`)
  }
  for (const { l, title, body } of keys) {
    out.set(l.id, body ? langs.filter((lang) => mayRead(l, lang) && (have.has(`${lang} ${title}`) || (lang === 'en' && !titleShownTranslatedInEnglish(l.title, null))) && have.has(`${lang} ${body}`)) : [])
  }
  return out
}

/** The listing's saved texts in a folder's language, as `{ [source]: { [lang]: text } }` — what the page embeds; {} where it may not be read. */
export async function listingFolderTexts(l: ListingWords, texts: string[], lang: SavedLang): Promise<Record<string, Record<string, string>>> {
  return mayRead(l, lang) ? cachedTranslations(texts, { langs: [lang], checked: UI_ONLY_LANGS.has(lang) }) : {}
}

/**
 * ⛔ A FOLDER RENDER OF A LISTING CARRIES THE LISTING'S OWN TAG, so one purge reaches every language of it (revalidate-lang.ts): 21 more
 * path purges on each of the thousands of rows an import touches would be 21 more writes each. The no-op cached read adds the tag to this
 * render (category-pages-server.ts tagPagedRender says how).
 */
export async function tagListingFolderRender(id: string): Promise<void> {
  await unstable_cache(async () => true, ['listing-folders', id], { tags: [listingFoldersTag(id)] })()
}

/**
 * A listing with a language still to come is rendered again after a day — a listing page is otherwise kept for 30 — so the nightly
 * translation reaches it, and its languages' pages all name each other. A shorter cached read lowers the render's own window.
 */
export async function readAgainWithinADay(): Promise<void> {
  await unstable_cache(async () => true, ['listing-untranslated'], { revalidate: 86_400 })()
}
