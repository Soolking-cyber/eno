import { readsAsVietnamese } from '@/lib/detect-lang'
import { folderIndexed, folderPath, hreflangOf, viTwinPath, VI_PILOT, type FolderLang, type ViPilot } from '@/lib/lang-pinned'

/**
 * THE LANGUAGES A LISTING HAS AN ADDRESS IN (owner, 2026-12-27: Vietnamese listing pages, then "hreflang for listing pages … for all
 * 23 languages"): `/listings/<id>`, `/vi/listings/<id>` and `/<folder>/listings/<id>`.
 *
 * ⛔ ONLY A LANGUAGE THE LISTING'S OWN WORDS ARE IN — a page of English words under a Korean header is a second address with nothing
 * new, which Google declines (thin-import.ts):
 *   · Vietnamese: a Vietnamese title and a stored Vietnamese description of at least MIN_VI_DESCRIPTION_CHARS characters, beside a main
 *     text in another language; or a main text in Vietnamese whose English translation is saved, so the plain page reads English
 *     (without it there would be two Vietnamese pages, one of them declared English);
 *   · a language folder: its title AND its description are both saved in that language (listing-langs-server.ts reads which).
 * Read from the stored words on every render and every sitemap build, so a language joins when its text is written; nobody keeps a list.
 * Measured that day, of 2,168 listings long enough for search: ja, ru, ko, zh-Hans, th, hi, km, ms, fr about 2,110–2,168 each; the
 * twelve languages added on 2 December about 480 each; Vietnamese 870.
 *
 * ⛔ GOOGLE'S FOLDERS ARE INDEXED_FOLDERS (lang-pinned.ts; all of them since that day): hreflang and Google's sitemap name only those,
 * since hreflang must point at indexable pages.
 * ⛔ THE HEAD, THE STRUCTURED DATA AND THE SITEMAPS ALL ASK HERE, so they cannot disagree. Robots are the caller's: a noindex page
 * passes no languages.
 */
export const MIN_VI_DESCRIPTION_CHARS = 200

export type ViTwinRow = { titleVi: string | null; description: string | null; descriptionVi: string | null }

/** A language a listing's words can be saved in (listing-langs-server.ts listingFolderLangs): a folder's, or English for one written in Vietnamese. */
export type SavedLang = FolderLang | 'en'

/** Is the listing itself written in Vietnamese? Then its plain page reads English only once an English translation is saved. */
export const writtenInVietnamese = (row: Pick<ViTwinRow, 'description'>): boolean => readsAsVietnamese(row.description ?? '')

/** The description `/vi` prints: the Vietnamese one, else the listing's own. */
export const viDescription = (row: Pick<ViTwinRow, 'description' | 'descriptionVi'>): string => (row.descriptionVi?.trim() || row.description?.trim()) ?? ''

/** `saved`: the languages its words are saved in. A listing written in Vietnamese has two pages once `en` is among them: the plain one in
 * English, and `/vi` in the seller's own words. Without it both would read the same. */
export function hasListingViTwin(row: ViTwinRow, saved: readonly SavedLang[] = []): boolean {
  const body = viDescription(row)
  return (writtenInVietnamese(row) ? saved.includes('en') : !!row.titleVi?.trim())
    && Array.from(body).length >= MIN_VI_DESCRIPTION_CHARS
    && readsAsVietnamese(body)
}

/** Does this edition serve listings in other languages at all (lang-pinned.ts VI_ROW_FAMILIES)? */
export const servesListingLangs = (id: string, lists: ViPilot = VI_PILOT): boolean => !!lists.rowFamilies?.some((re) => re.test(`/listings/${id}`))

/**
 * The reciprocal alternates of a listing, as every page with twins declares them (lang-pinned.ts alternateSet): `en` and `x-default`
 * the plain URL, `vi-VN`, then each of `saved` Google may index. A listing WRITTEN in Vietnamese
 * with no English saved has no `en`: its plain page is the `vi-VN` one, and `/vi` is canonical to it. Null when it has one language alone. `origin` has no trailing slash.
 */
export function listingAlternates(id: string, row: ViTwinRow, saved: readonly SavedLang[], origin: string, lists: ViPilot = VI_PILOT): Record<string, string> | null {
  if (!servesListingLangs(id, lists)) return null
  const path = `/listings/${id}`
  const en = `${origin}${path}`
  const set: Record<string, string> = writtenInVietnamese(row) && !saved.includes('en') ? { 'vi-VN': en } : { en }
  if (hasListingViTwin(row, saved)) set['vi-VN'] = `${origin}${viTwinPath(path)}`
  for (const l of lists.folders ?? []) if (saved.includes(l) && folderIndexed(l, lists)) set[hreflangOf(l)] = `${origin}${folderPath(l, path)}`
  if (Object.keys(set).length === 1) return null
  set['x-default'] = en
  return set
}
