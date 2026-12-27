import { buildPagesSitemap } from '@/app/sitemaps/pages.xml/build'
import { bingListingEntries } from './build'
import { folderIndexed, folderOf, folderPath, folderPrefixed, hasFolderTwin, liveFolderOf, pinnedVariant, type FolderLang, type ViPilot } from '@/lib/lang-pinned'
import { siteOrigin, sitemapViLists, urlsetXml } from '@/lib/sitemap'

/**
 * ⛔ /sitemaps/<folder>.xml — ONE LIVE LANGUAGE FOLDER'S PAGES (src/lib/lang-pinned.ts LIVE_FOLDERS), for its Search Console
 * submission the week it goes live, and for reading its indexing on its own. Built exactly like /sitemaps/vi.xml: a FILTER of
 * pages.xml's own entries (each `<url>` byte for byte, its alternates included), kept where the proxy's resolver renders the
 * URL in that folder for everyone — so it can never list a URL pages.xml does not.
 * ⚠️ NOT A CHILD OF /sitemap.xml and not in robots.txt: its URLs are already there through pages.xml (langUrlEntries writes
 * every language of a page), and the IndexNow cron reads only the index's children.
 * ⛔ A LIVE FOLDER GOOGLE MAY NOT INDEX (lang-pinned.ts INDEXED_FOLDERS) GETS AN EMPTY URLSET, not a 404: pages.xml lists none of
 * its URLs (its pages are `noindex` for Googlebot), so the filter keeps none — and a sitemap already submitted reads as "0 URLs", not
 * an error. Its copies are listed for Bing alone, in BING_FOLDERS_FILE below, never here: this file may be in Search Console.
 */
export function folderSitemapEntries(entries: readonly string[], folder: FolderLang, origin: string = siteOrigin(), lists: ViPilot = sitemapViLists()): string[] {
  const host = new URL(origin).host
  const seg = folderOf(folder)
  return entries.filter((entry) => {
    const loc = /<loc>([^<]+)<\/loc>/.exec(entry)?.[1]
    if (!loc) return false
    let url: URL
    try {
      url = new URL(loc)
    } catch {
      return false
    }
    return url.host === host && pinnedVariant(url.pathname, lists) === seg
  })
}

/** `ko.xml` → the live folder it names (lower case only, as its URLs), else null. */
export function folderSitemapFile(file: string, lists: ViPilot = sitemapViLists()): FolderLang | null {
  if (!file.endsWith('.xml')) return null
  const seg = file.slice(0, -4)
  const folder = liveFolderOf(seg, lists)
  return folder && folderOf(folder) === seg ? folder : null
}

export async function buildFolderSitemap(folder: FolderLang): Promise<string> {
  const { entries } = await buildPagesSitemap({ rentIndex: 'require' })
  return urlsetXml(folderSitemapEntries(entries, folder), `${folderOf(folder)}.xml`)
}

/**
 * ⛔ /sitemaps/bing-folders.xml — THE COPIES IN THE LIVE FOLDERS GOOGLE MAY NOT INDEX, FOR BING (owner 2026-12-21, evening: Google
 * skips those folders, Bing indexes all 23). Their pages are `noindex` for Googlebot alone (lang-alternates.ts FOLDER_GOOGLE_NOINDEX),
 * so every other engine may index them — Bing among them, whose index Copilot and ChatGPT search cite from. No hreflang and no
 * sitemap Google reads names them, so without this file Bing would never find a new one.
 * ⛔ SUBMITTED IN BING WEBMASTER TOOLS ONLY: never a child of /sitemap.xml, never in robots.txt, never in Search Console — Google
 * would spend its crawl on thousands of pages it may not index, the waste the folder rule exists to stop. The IndexNow cron pings these
 * too (since 2026-12-22, api/cron/indexnow/collect.ts): Google does not take part in IndexNow.
 * Built from pages.xml's own entries: for each plain (English) URL, its copy in every live folder Google may not index that has one
 * (hasFolderTwin: the test an indexed folder's entry passes, less folderIndexed), with the entry's lastmod.
 */
export const BING_FOLDERS_FILE = 'bing-folders.xml'

/** The live folders Google may not index: the ones whose copies bingFolderEntries lists. */
export function bingOnlyFolders(lists: ViPilot = sitemapViLists()): FolderLang[] {
  return (lists.folders ?? []).filter((l) => !folderIndexed(l, lists))
}

export function bingFolderEntries(entries: readonly string[], origin: string = siteOrigin(), lists: ViPilot = sitemapViLists()): string[] {
  const base = origin.replace(/\/+$/, '')
  const host = new URL(base).host
  const hidden = bingOnlyFolders(lists)
  const out = new Map<string, string>()
  for (const entry of entries) {
    const loc = /<loc>([^<]+)<\/loc>/.exec(entry)?.[1]
    if (!loc) continue
    let url: URL
    try {
      url = new URL(loc)
    } catch {
      continue
    }
    const path = url.pathname
    // The plain URLs only: a `/vi…` twin or a folder copy is not a source of copies.
    if (url.host !== host || path === '/vi' || path.startsWith('/vi/') || folderPrefixed(path, lists)) continue
    const lastmod = /<lastmod>[^<]*<\/lastmod>/.exec(entry)?.[0] ?? ''
    for (const l of hidden) {
      if (!hasFolderTwin(path, l, lists)) continue
      const at = `${base}${folderPath(l, path)}`
      if (!out.has(at)) out.set(at, `  <url><loc>${at}</loc>${lastmod}</url>\n`)
    }
  }
  return [...out.values()]
}

export async function buildBingFolderSitemap(): Promise<string> {
  const { entries } = await buildPagesSitemap({ rentIndex: 'require' })
  // A listing's copies too (2026-12-27), read per row. The IndexNow cron does not ping these: about 17,000 of them, and Bing reads this file.
  return urlsetXml([...bingFolderEntries(entries), ...await bingListingEntries()], BING_FOLDERS_FILE)
}
