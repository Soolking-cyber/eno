import { db } from '@/lib/db'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { folderIndexed, folderPath, type ViPilot } from '@/lib/lang-pinned'
import { listingAlternates, servesListingLangs, type SavedLang } from '@/lib/listing-langs'
import { listingFolderLangs } from '@/lib/listing-langs-server'
import { LISTINGS_PER_SITEMAP, siteOrigin, sitemapViLists, submittedListingWhere } from '@/lib/sitemap'

const LISTING_WORDS = { id: true, updatedAt: true, listingType: true, title: true, titleVi: true, description: true, descriptionVi: true, createdAt: true, sellerId: true } as const

/** The k-th slice of the submitted listings, by id. Past the last one: none. */
async function submittedSlice(k: number) {
  // edition-lint-allow: `submittedListingWhere()` IS `scopedListingWhere(...)` AND-ed with the
  // affiliate exclusion (src/lib/sitemap.ts) — the edition scope is inside the helper.
  return db.listing.findMany({ where: await submittedListingWhere(), select: LISTING_WORDS, orderBy: { id: 'asc' }, skip: k * LISTINGS_PER_SITEMAP, take: LISTINGS_PER_SITEMAP })
}

/** The saved languages the alternates ask about: Google's folders, and English for a listing written in Vietnamese. None where no folder is served. */
const servedLangs = (lists: ViPilot): SavedLang[] => (lists.rowFamilies?.length ? ['en', ...(lists.folders ?? []).filter((l) => folderIndexed(l, lists))] : [])

/**
 * THE `<url>` ENTRIES OF THE k-TH LISTING SLICE, OUT OF ITS ROUTE FILE (2026-11-18) so /sitemap.xml can
 * hold them too while the site is small (../../sitemap.xml/build.ts). `route.ts` may export only handlers
 * and route config. The paging rules (by `id`, never `updatedAt`) are in ./route.ts.
 * A listing is one entry per language Google may index that it has words in, by the page head's own rule (listing-langs.ts); a teacher's
 * page has one language. ⛔ NO `xhtml:link` HERE: the pages' heads carry the hreflang set, one place is enough for Google, and 24 links on
 * each of ~28,000 entries would pass the protocol's 50 MB a file.
 */
export async function listingSitemapEntries(k: number): Promise<string[]> {
  const rows = await submittedSlice(k)
  const host = siteOrigin()
  const lists = sitemapViLists()
  const langs = await listingFolderLangs(rows.filter((l) => l.listingType !== TEACHER_LISTING_TYPE), servedLangs(lists))
  return rows.flatMap((l) => {
    const lastmod = `<lastmod>${l.updatedAt.toISOString()}</lastmod>`
    const set = l.listingType === TEACHER_LISTING_TYPE ? null : listingAlternates(l.id, l, langs.get(l.id) ?? [], host, lists)
    return [...new Set(set ? Object.values(set) : [`${host}/listings/${l.id}`])].map((loc) => `  <url><loc>${loc}</loc>${lastmod}</url>\n`)
  })
}

/** The first listing slice's pages in the folders Google may not index, for /sitemaps/bing-folders.xml (./folder.ts): what no other sitemap names. */
export async function bingListingEntries(): Promise<string[]> {
  const lists = sitemapViLists()
  const hidden = (lists.folders ?? []).filter((l) => !folderIndexed(l, lists))
  if (!hidden.length) return []
  const rows = (await submittedSlice(0)).filter((l) => l.listingType !== TEACHER_LISTING_TYPE && servesListingLangs(l.id, lists))
  const langs = await listingFolderLangs(rows, hidden)
  return rows.flatMap((l) => (langs.get(l.id) ?? []).flatMap((f) => (f === 'en' ? [] : [f])).map((f) => `  <url><loc>${siteOrigin()}${folderPath(f, `/listings/${l.id}`)}</loc><lastmod>${l.updatedAt.toISOString()}</lastmod></url>\n`))
}
