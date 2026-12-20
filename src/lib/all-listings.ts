import { db8 } from '@/lib/db8'
import { submittedListingWhere } from '@/lib/sitemap'
import { where8From7 } from '@/lib/where8/from7'

/**
 * /all-listings — EVERY LISTING THE SITEMAP SUBMITS, AS PLAIN LINKS A CRAWLER CAN FOLLOW (owner 2026-11-29, "full exa
 * integration to appear better on their searches").
 *
 * ⛔ WHY IT EXISTS: Exa's crawler (ExaSearchBot) finds pages only by following links — its site-owner docs name no sitemap
 * and no submission (crawler.exa.ai, exa.ai/docs, read 2026-11-29), and in three days of Cloudflare logs it fetched
 * robots.txt ten times and no sitemap at all. A category page links only its first 24 listings (the rest arrive by
 * infinite scroll, and `?page=2` renders the same 24), so most of the 1,747 listings the sitemap submits (2026-11-29) had no
 * link path a link-following crawler could walk. These pages are that path: one footer link → page 1, which links every
 * page → every listing, two hops.
 *
 * ⚠️ THE SET IS THE SITEMAP'S OWN (`submittedListingWhere`): what eno.vn asks search engines to index — no affiliate rows,
 * no thin imports, no unverified or closed listing. A page that lists something else would be the crawl path to pages
 * eno.vn tells Google to drop.
 * ⚠️ ORDER BY `id`, like the sitemap slices (src/app/sitemaps/[file]/route.ts): stable while listings come and go, so a
 * page's links move only when a listing before them leaves.
 * ⛔ THE PAGES THEMSELVES ARE `noindex, follow`: link lists are thin pages that would compete with the listings they point
 * at. Crawlers follow the links; search results show the listings.
 */
export const ALL_LISTINGS_PER_PAGE = 200
/** No crawler walks past this; at 200 a page it is 100,000 listings, far past the site today. */
export const ALL_LISTINGS_MAX_PAGES = 500

/** `/all-listings/<n>` → n, for 2..MAX only; page 1 is the plain `/all-listings`, so `/all-listings/1` is not a page. */
export function parseAllListingsPage(raw: string): number | null {
  if (!/^[1-9]\d{0,3}$/.test(raw)) return null
  const n = Number(raw)
  return n >= 2 && n <= ALL_LISTINGS_MAX_PAGES ? n : null
}

export function allListingsPageCount(total: number): number {
  return Math.min(ALL_LISTINGS_MAX_PAGES, Math.max(1, Math.ceil(total / ALL_LISTINGS_PER_PAGE)))
}

export function allListingsHref(page: number): string {
  return page <= 1 ? '/all-listings' : `/all-listings/${page}`
}

export type AllListingsRow = { id: string; title: string; titleVi: string | null; price: number; currency: string; city: string }

export async function allListingsPage(page: number): Promise<{ rows: AllListingsRow[]; total: number; pages: number }> {
  // `submittedListingWhere()` is a Prisma 7 filter object built from data (src/lib/sitemap.ts), compiled by where8From7.
  const where = where8From7('Listing', await submittedListingWhere())
  const [{ n: total }, rows] = await Promise.all([
    // edition-lint-allow: `where` IS `submittedListingWhere()`, i.e. `scopedListingWhere(...)` AND-ed with the affiliate and
    // thin-import exclusions (src/lib/sitemap.ts) — the edition scope is inside the helper.
    db8.orm.public.Listing.where(where).aggregate((a) => ({ n: a.count() })),
    // edition-lint-allow: the same `submittedListingWhere()` as the count above.
    db8.orm.public.Listing
      .where(where)
      .select('id', 'title', 'titleVi', 'price', 'currency', 'city')
      .orderBy((l) => l.id.asc())
      .offset((page - 1) * ALL_LISTINGS_PER_PAGE)
      .limit(ALL_LISTINGS_PER_PAGE)
      .all(),
  ])
  return { rows, total, pages: allListingsPageCount(total) }
}
