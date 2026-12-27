import type { Metadata } from 'next'
import { SITE_ROBOTS } from '@/lib/site-robots'
import { alternateSet, folderIndexed, folderPath, hasFolderTwin, hasViTwin, liveFolderOf, viTwinPath, VI_PILOT, type ViPilot } from '@/lib/lang-pinned'

/**
 * The reciprocal hreflang set every page with a `/vi` twin declares — one code for Vietnamese site-wide (`vi-VN`), plus one per
 * language folder Google may index (lang-pinned.ts alternateSet, `hreflangOf`). Always `en`, `vi-VN` and `x-default`.
 */
export type HreflangSet = Record<'en' | 'vi-VN' | 'x-default', string> & Record<string, string>

/**
 * Does a page's own `robots` keep it out of the index? `{ index: false }`, or a string naming `noindex` / `none`.
 * Absent, `index: true` or anything else → false.
 */
export function isNoindex(robots: Metadata['robots'] | undefined): boolean {
  if (!robots) return false
  if (typeof robots === 'string') return /(?:^|[\s,])(?:noindex|none)(?:$|[\s,])/i.test(robots)
  return robots.index === false
}

/**
 * The address of THIS language's copy of a plain path: `/vi/…`, `/lo/…`, or the plain one. Also the whole canonical of a copy Google may not index:
 * noindex beside a canonical to another page are two different requests (Google's canonical docs; Reach work items 143 and 144, 2026-12-27).
 */
export function ownPath(path: string, lang: string, lists: ViPilot = VI_PILOT): string {
  const folder = liveFolderOf(lang, lists)
  if (lang === 'vi') return hasViTwin(path, lists) ? viTwinPath(path) : path
  return folder && hasFolderTwin(path, folder, lists) ? folderPath(folder, path) : path
}

/**
 * ⛔ THE HEAD OF EVERY PAGE WITH A `/vi` TWIN (the pilot `/` and `/c/furniture-appliances`, and the phase-1 families —
 * categories, category×district, help, schools; owner 2026-11-19): its canonical and the reciprocal alternates — the
 * plain URL for `en` and `x-default`, `/vi` + the path for `vi-VN` — or `null`, and the page keeps the plain canonical
 * it always had (and declares no hreflang).
 *
 * - ⛔ THE CANONICAL FOLLOWS THE LANGUAGE THE PAGE RENDERED (`lang`, the `[lang]` segment the proxy chose), not the
 *   URL that served it: `/vi/x` and a Vietnamese reader's plain `/x` (cookie or Accept-Language — a family's plain URL
 *   negotiates) are ONE ISR entry, the same HTML, and both say canonical `/vi/x`. Googlebot sends no cookie and no
 *   Accept-Language, so it reads English at `/x` and Vietnamese at `/vi/x`, each self-canonical. On a pilot path the
 *   plain URL is English for everyone (V-a), so the same rule gives the pilot's head unchanged.
 * - ⛔ NULL ON A NOINDEX PAGE (critic #3): an empty category, a district under the floor, a school with nothing of its
 *   own, an open awards year. Advertising a twin there invites a crawl of a page we asked Google to drop and earns
 *   "missing return tag" errors. Pass the `robots` the page EMITS — build the metadata first and hand this its
 *   `.robots`, so the two cannot disagree.
 * - NULL WHEN `path` HAS NO TWIN (`hasViTwin`: not a pilot path, not a family path, or eno.forum, whose lists are
 *   empty) — e.g. a district slug outside the family pattern. So this never declares a `/vi…` URL that 404s.
 *
 * `path` is the PUBLIC plain path the canonical names (`/c/rentals`, never `/vi/…` and no query). `origin` (no
 * trailing slash needed) makes every URL absolute — the pilot's `/` is the bare origin, as before; without it the
 * URLs are root-relative and `metadataBase` resolves them (pass whichever the page's canonical already used, so its
 * non-twin head is unchanged).
 * ⚠️ IT DOES NOT TOUCH THE SHARE CARD. A page whose og:url follows its canonical (the category, the district — their
 * card is in the variant's words) passes `.canonical` to `pageShare`; a page whose card is English on both variants
 * (help, schools) keeps its plain og:url.
 */
export function langAlternatesFor(
  path: string,
  lang: string,
  robots: Metadata['robots'] | undefined,
  origin = '',
  lists: ViPilot = VI_PILOT,
): { canonical: string; languages: HreflangSet } | null {
  if (isNoindex(robots)) return null
  const base = origin.replace(/\/+$/, '')
  // The root WITH its slash (Seobility, 2026-11-23: "https://eno.vn" was crawled as a link to a redirect). One URL either way.
  const at = (p: string) => (base ? `${base}${p}` : p)
  const set = alternateSet(path, at, lists)
  if (!set) return null
  // A live folder's render is canonical at its folder (it is one of the set when Google may index it; when not, folderIndexing
  // keeps this canonical and drops the set); a folder language without a copy of this path never renders it (the proxy 404s),
  // so the English fallback below is not reached for one.
  const canonical = at(ownPath(path, lang, lists))
  return { canonical, languages: set as HreflangSet }
}

/**
 * The robots of a language-folder page Google may not index (folderIndexing): OUT OF GOOGLE'S INDEX ONLY — `googlebot: noindex, follow`
 * — and open to every other engine (owner 2026-12-21, evening: "yes" to Google skipping these folders while Bing indexes all 23).
 * Bing is where Copilot and ChatGPT search find their sources: in Bing's AI Performance export for 12-12..19, 78 of the 398 citations
 * of named pages were copies in these folders (de 33, zh-hans 20, pl 15), and the plain `noindex` of that morning dropped them for
 * Bing too. Google obeys the stricter of `robots` and `googlebot` (developers.google.com/search/docs/crawling-indexing/robots-meta-tag),
 * so for Google nothing changes: out of its index, links followed. The sitewide large-image preview (SITE_ROBOTS) is kept: this
 * replaces the layout's robots, as any page's own does. Bing finds these pages through /sitemaps/bing-folders.xml (sitemaps/[file]/folder.ts).
 */
export const FOLDER_GOOGLE_NOINDEX = { ...SITE_ROBOTS, googleBot: { index: false, follow: true } } as const satisfies Metadata['robots']

/**
 * ⛔ THE LAST STEP OF EVERY LANGUAGE-FOLDER TEMPLATE'S HEAD (owner 2026-12-21; lang-pinned.ts INDEXED_FOLDERS). `lang` is the page's
 * `[lang]` segment (or a folder's code). In a live folder Google may NOT index, the page is `noindex, follow` FOR GOOGLEBOT ONLY
 * (FOLDER_GOOGLE_NOINDEX: other engines may index it) IN PLACE OF its own
 * robots — unless those are a noindex already (a 404's, an unlisted guide's `nofollow`), which stay exactly as they are: this never
 * loosens a page — and declares no hreflang — no other page names it either (alternateSet) — while it KEEPS ITS CANONICAL, its own
 * folder URL, and everything else (title, description, share card, pagination, other alternates): it stays a translated page for its
 * readers, linked as before. Any other segment — `en`, `vi`, an indexed folder — gets `md` back untouched, so those heads are exactly as before.
 * ⛔ EVERY FOLDER TEMPLATE PASSES WHAT IT RETURNS THROUGH THIS, LAST (folder-indexing.test.ts walks the route tree): a step after it
 * could put an `index` or a hreflang set back.
 */
export function folderIndexing<M extends Metadata>(lang: string, md: M, lists: ViPilot = VI_PILOT): M {
  const folder = liveFolderOf(lang, lists)
  if (!folder || folderIndexed(folder, lists)) return md
  const robots = isNoindex(md.robots) ? md.robots : FOLDER_GOOGLE_NOINDEX
  if (!md.alternates) return { ...md, robots }
  const alternates = { ...md.alternates }
  delete alternates.languages
  return { ...md, robots, alternates }
}
