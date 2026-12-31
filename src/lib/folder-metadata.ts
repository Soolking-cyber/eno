import 'server-only'
import type { Metadata } from 'next'
import { LANGUAGES, listingContentLang } from '@/lib/i18n/langs'
import { liveFolderOf } from '@/lib/lang-pinned'
import { cachedTranslations } from '@/lib/translate'
import { SITE_NAME } from '@/lib/edition'
import { withinResult } from '@/lib/site-identity'
import HEADS from '@/content/article-chrome/heads.json'
import { folderText } from '@/lib/i18n/folder-copy'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'

/**
 * ⛔ A LANGUAGE FOLDER'S PAGE HAS ITS TITLE AND DESCRIPTION IN ITS LANGUAGE (src/lib/lang-pinned.ts LIVE_FOLDERS) — the head
 * is what a search result shows. The page's English metadata is looked up in the `Translation` table (the same rows the
 * interface uses, keyed by the English text): title, description, and the share card's title and description where they
 * repeat them. A text with no row stays English (a language's go-live week warms its pages' heads first). `lang` is the
 * `[lang]` segment; anything but a live folder returns `md` untouched, so en|vi pages are exactly as before.
 * Canonical and hreflang are not touched here: langAlternatesFor already follows the rendered language.
 */
export async function folderMetadata(lang: string, md: Metadata): Promise<Metadata> {
  const folder = liveFolderOf(lang)
  if (!folder) return md
  const titleText = (t: Metadata['title']): string | null =>
    typeof t === 'string' ? t : t && typeof t === 'object' && 'absolute' in t && typeof t.absolute === 'string' ? t.absolute : null
  const og = md.openGraph as { title?: unknown; description?: unknown; locale?: unknown } | null | undefined
  const tw = md.twitter as { title?: unknown; description?: unknown } | null | undefined
  const texts = [titleText(md.title), md.description, og?.title, og?.description, tw?.title, tw?.description].filter(
    (t): t is string => typeof t === 'string' && t.trim().length > 0,
  )
  if (!texts.length) return md
  // `strict`: a database error fails the render (Next keeps the last good copy) instead of an English head cached for hours.
  const [rows] = await Promise.all([cachedTranslations(texts, { langs: [folder], strict: true }), primeFolderCopy(folder)])
  // A text with no row falls back to the folder's own copy (src/content/i18n/<lang>/article-chrome), then to English.
  const tx = <T,>(t: T): T => (typeof t === 'string' ? ((rows[t]?.[folder] ?? folderText(t, folder)) as T) : t)
  const out: Metadata = { ...md, description: tx(md.description) }
  const title = titleText(md.title)
  if (title != null) out.title = typeof md.title === 'string' ? tx(title) : { ...(md.title as object), absolute: tx(title) } as Metadata['title']
  const locale = LANGUAGES.find((l) => l.code === folder)?.locale.replace('-', '_')
  if (og) out.openGraph = { ...og, title: tx(og.title), description: tx(og.description), ...(og.locale && locale ? { locale } : {}) } as Metadata['openGraph']
  if (tw) out.twitter = { ...tw, title: tx(tw.title), description: tx(tw.description) } as Metadata['twitter']
  return out
}

const HEAD_OF = {
  category: [HEADS.categoryTitle, HEADS.categoryDescription],
  // The words people search (Search Console, 2026-12-31): "снять квартиру во вьетнаме" met a title that said only "Аренда во Вьетнаме".
  rentals: [HEADS.rentalsTitle, HEADS.categoryDescription],
  vehicles: [HEADS.vehiclesTitle, HEADS.categoryDescription],
  place: [HEADS.placeTitle, HEADS.placeDescription],
  school: [HEADS.schoolTitle, HEADS.schoolDescription],
  schoolJobs: [HEADS.schoolJobsTitle, HEADS.schoolJobsDescription],
} as const

/**
 * A folder page's head built from a template (src/content/article-chrome/heads.json) instead of its English sentence, which carries live
 * counts. English (the head as it was) while the template has no translation. Named values are put in the language where it has them.
 */
export async function folderHead(lang: string, md: Metadata, kind: keyof typeof HEAD_OF, values: Record<string, string>): Promise<Metadata> {
  const folder = liveFolderOf(lang)
  if (!folder) return md
  await primeFolderCopy(folder)
  const [t, d] = HEAD_OF[kind]
  // Judged by the description: a title that is only names ("{name}: {place}") may read the same in every language.
  if (folderText(d, folder) === d) return md
  const v = { ...Object.fromEntries(Object.entries(values).map(([k, x]) => [k, folderText(x, folder)])), site: SITE_NAME }
  // A title of its own with no translation yet: the category's, never an English title over a translated page.
  const own = (kind === 'rentals' || kind === 'vehicles') && folderText(t, folder) === t ? HEAD_OF.category[0] : t
  const { title, description } = withinResult(folderText(own, folder, v), folderText(d, folder, v))
  return { ...md, title, description, ...(md.openGraph ? { openGraph: { ...md.openGraph, title, description } } : {}), ...(md.twitter ? { twitter: { ...md.twitter, title, description } } : {}) }
}

/**
 * The listing-title language a page embeds (localizeListingTitles' `onlyLang`) for its `[lang]` segment: `vi` on a Vietnamese
 * render (it reads `titleVi`), a live folder's language on its folder page — so the cards are server-rendered in it, and the
 * page carries only that language (owner 2026-11-25) — and undefined (English) otherwise. ⚠️ A folder language still UI-only
 * (langs.ts UI_ONLY_LANGS) embeds nothing: its cards show the listing's own words, as its readers' cards do everywhere.
 */
export function pageTitleLang(seg: string): string | undefined {
  if (seg === 'vi') return 'vi'
  const folder = liveFolderOf(seg)
  return folder && listingContentLang(folder) === folder ? folder : undefined
}
