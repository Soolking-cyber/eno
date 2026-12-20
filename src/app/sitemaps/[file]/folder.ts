import { buildPagesSitemap } from '@/app/sitemaps/pages.xml/build'
import { folderOf, liveFolderOf, pinnedVariant, type FolderLang, type ViPilot } from '@/lib/lang-pinned'
import { siteOrigin, sitemapViLists, urlsetXml } from '@/lib/sitemap'

/**
 * ⛔ /sitemaps/<folder>.xml — ONE LIVE LANGUAGE FOLDER'S PAGES (src/lib/lang-pinned.ts LIVE_FOLDERS), for its Search Console
 * submission the week it goes live, and for reading its indexing on its own. Built exactly like /sitemaps/vi.xml: a FILTER of
 * pages.xml's own entries (each `<url>` byte for byte, its alternates included), kept where the proxy's resolver renders the
 * URL in that folder for everyone — so it can never list a URL pages.xml does not.
 * ⚠️ NOT A CHILD OF /sitemap.xml and not in robots.txt: its URLs are already there through pages.xml (langUrlEntries writes
 * every language of a page), and the IndexNow cron reads only the index's children.
 * ⛔ A LIVE FOLDER GOOGLE MAY NOT INDEX (lang-pinned.ts INDEXED_FOLDERS) GETS AN EMPTY URLSET, not a 404: pages.xml lists none of
 * its URLs (its pages are `noindex`), so the filter keeps none — and a sitemap already submitted reads as "0 URLs", not an error.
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
