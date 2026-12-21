import { parseListingSitemapFile, urlsetXml, xmlResponse } from '@/lib/sitemap'
import { NextResponse } from 'next/server'
import { listingSitemapEntries } from './build'
import { BING_FOLDERS_FILE, buildBingFolderSitemap, buildFolderSitemap, folderSitemapFile } from './folder'

/**
 * /sitemaps/listings-<k>.xml — the k-th slice of the submitted listings (src/lib/sitemap.ts).
 *
 * ⚠️ PAGED BY `id`, NOT BY `updatedAt`. The old single file ordered by `updatedAt desc` and cut at
 * 45,000, so every write reshuffled which listings were in it and a bulk write pushed the rest out.
 * `id` is immutable, so a listing stays in the same child until rows before it are removed, and a
 * re-rank, re-price or photo attach moves nothing. The slices are cached independently for 24h, so a
 * boundary can shift between two children's builds; the cost is a listing briefly in two files or
 * in none until the next rebuild — never one silently absent for good, which was the old failure.
 *
 * ⚠️ `pages.xml` IS ITS OWN STATIC ROUTE (../pages.xml/route.ts) and wins over this dynamic segment;
 * any other name, or a `k` past MAX_LISTING_SITEMAPS, is a 404 — each distinct `k` is an ISR cache
 * entry, so the bound is what stops a crawler minting them.
 */

// Rendered on first request per child, then cached (ISR), like /c/<category>/<district>.
export const revalidate = 86400

export async function generateStaticParams() {
  return []
}

export async function GET(_req: Request, { params }: { params: Promise<{ file: string }> }) {
  const { file } = await params
  // The folders Google may not index, for Bing alone (./folder.ts BING_FOLDERS_FILE): submitted in Bing Webmaster Tools, named nowhere else.
  if (file === BING_FOLDERS_FILE) {
    try {
      return xmlResponse(await buildBingFolderSitemap())
    } catch (error) {
      console.error(`Failed to generate sitemaps/${file} (the last good copy stays served):`, error)
      throw error
    }
  }
  // A live language folder's own sitemap (./folder.ts). None while no folder is live: `ko.xml` 404s as before.
  const folder = folderSitemapFile(file)
  if (folder) {
    try {
      return xmlResponse(await buildFolderSitemap(folder))
    } catch (error) {
      console.error(`Failed to generate sitemaps/${file} (the last good copy stays served):`, error)
      throw error
    }
  }
  const k = parseListingSitemapFile(file)
  if (k === null) return new NextResponse('Not Found', { status: 404 })
  try {
    return xmlResponse(urlsetXml(await listingSitemapEntries(k), file))
  } catch (error) {
    // ⛔ RETHROWN, NEVER RETURNED AS A 500 (SEO wave B, D3): a returned 500 is cached by ISR for the
    // route's whole day in place of the good child; a throw keeps serving the last good copy
    // (sitemaps/pages.xml/route.ts says how, and the D3 commit what was measured).
    console.error(`Failed to generate sitemaps/${file} (the last good copy stays served):`, error)
    throw error
  }
}
