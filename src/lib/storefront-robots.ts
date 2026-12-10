import type { Metadata } from 'next'
import { isImportSeller } from '@/lib/import-sellers'
import { SITE_ROBOTS } from '@/lib/site-robots'
import { storefrontTeacherRobots } from '@/lib/teachers/search-index'

/**
 * THE ROBOTS TAG OF EVERY STOREFRONT ROUTE (/sellers/<id>, /<handle>, /s/<handle> and the shop subdomain it serves).
 *
 * ⛔ AN IMPORTER'S STOREFRONT IS `noindex, follow` (owner, 2026-12-10: "yes do recommended", after the Search Console
 * read of that day). The platform-owned importers (src/lib/import-sellers.ts: rental portals such as Chợ Tốt Nhà and
 * Batdongsan, and the job boards) hold only another site's catalogue, under that site's name — "Nhatot.com — listings
 * on eno.vn". pages.xml already leaves them out (SEO wave B, I2: "crawlable, not asked for"), Google listed them as
 * "Crawled - currently not indexed", and in the 90 days to 2026-12-09 they earned 0 clicks. Google's spam policies
 * (scaled content, thin affiliation) name exclusion from Search as the remedy for pages that restate other sites.
 * `follow` stays: the page still passes its links to the listings and categories it shows.
 *
 * ⚠️ BY SELLER ID ONLY, NEVER "EVERY SHOP WITHOUT A SUBMITTED LISTING". A partner's owned shop of imported rows (GoPlus,
 * deliberately not in IMPORT_SELLERS) is a real account renters message, and goplus.eno.vn was the storefront with the
 * most Google clicks in that window (6 of ~25). Small members' shops stay indexable too: they take the clicks of
 * people searching the seller's name.
 *
 * Every other shop keeps the teacher-storefront verdict (src/lib/teachers/search-index.ts), then SITE_ROBOTS — never
 * `undefined`, which drops the layout's SITE_ROBOTS.
 */
export const IMPORTER_STOREFRONT_ROBOTS = { index: false, follow: true } as const satisfies Metadata['robots']

export async function storefrontRobots(sellerId: string, products: number): Promise<NonNullable<Metadata['robots']>> {
  if (isImportSeller(sellerId)) return IMPORTER_STOREFRONT_ROBOTS
  return (await storefrontTeacherRobots(sellerId, products)) ?? SITE_ROBOTS
}
