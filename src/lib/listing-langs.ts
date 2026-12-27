import { readsAsVietnamese } from '@/lib/detect-lang'
import { folderIndexed, folderPath, hreflangOf, viTwinPath, VI_PILOT, type FolderLang, type ViPilot } from '@/lib/lang-pinned'

/**
 * THE LANGUAGES A LISTING HAS AN ADDRESS IN (owner, 2026-12-27: Vietnamese listing pages, then "hreflang for listing pages … for all
 * 23 languages"): `/listings/<id>`, `/vi/listings/<id>` and `/<folder>/listings/<id>`.
 *
 * ⛔ ONLY A LANGUAGE THE LISTING'S OWN WORDS ARE IN — a page of English words under a Korean header is a second address with nothing
 * new, which Google declines (thin-import.ts):
 *   · Vietnamese: a Vietnamese title and a stored Vietnamese description of at least MIN_VI_DESCRIPTION_CHARS characters, beside a main
 *     text that is not itself Vietnamese (that would be two Vietnamese pages, one of them declared English);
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

export function hasListingViTwin(row: ViTwinRow): boolean {
  const body = (row.descriptionVi ?? '').trim()
  return !!row.titleVi?.trim()
    && Array.from(body).length >= MIN_VI_DESCRIPTION_CHARS
    && readsAsVietnamese(body)
    && !readsAsVietnamese(row.description ?? '')
}

/** Does this edition serve listings in other languages at all (lang-pinned.ts VI_ROW_FAMILIES)? */
export const servesListingLangs = (id: string, lists: ViPilot = VI_PILOT): boolean => !!lists.rowFamilies?.some((re) => re.test(`/listings/${id}`))

/**
 * The reciprocal alternates of a listing, as every page with twins declares them (lang-pinned.ts alternateSet): `en` and `x-default`
 * the plain URL, `vi-VN`, then each of `folders` Google may index. Null when it has English alone. `origin` has no trailing slash.
 */
export function listingAlternates(id: string, row: ViTwinRow, folders: readonly FolderLang[], origin: string, lists: ViPilot = VI_PILOT): Record<string, string> | null {
  if (!servesListingLangs(id, lists)) return null
  const path = `/listings/${id}`
  const en = `${origin}${path}`
  const set: Record<string, string> = { en }
  if (hasListingViTwin(row)) set['vi-VN'] = `${origin}${viTwinPath(path)}`
  for (const l of lists.folders ?? []) if (folders.includes(l) && folderIndexed(l, lists)) set[hreflangOf(l)] = `${origin}${folderPath(l, path)}`
  if (Object.keys(set).length === 1) return null
  set['x-default'] = en
  return set
}
