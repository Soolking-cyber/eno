import { db8 } from '@/lib/db8'
import { scopedListingWhere } from '@/lib/edition-scope'
import { where8From7 } from '@/lib/where8/from7'

/**
 * The category a brand's live listings sit in most — what the explorer gives a bare `?brand=` link before it shows it
 * (listings-explorer.tsx, the brand-heal effect, through /api/search/resolve). Rentals count only when nothing else does.
 * Moved here from that route (Seobility, 2026-11-23) so a page can LINK the URL the explorer would end on —
 * `/?category=<this>&brand=<slug>` — instead of a bare `?brand=` that the explorer then rewrites, which a crawler that runs
 * JavaScript records as a link to a redirect.
 */
export async function dominantCategory(brandSlug: string): Promise<string | null> {
  const topCategoryId = async (excludeRent: boolean): Promise<string | null> => {
    // ⚠️ THE LARGEST GROUP IS PICKED HERE, NOT BY THE DATABASE: Prisma 8 cannot order groups by their count (docs/prisma8-
    // move.md; its own guide's answer is to sort the grouped rows in JS when they are few). One row per category the brand
    // has a live listing in — at most the catalogue's categories. A tie goes to the smaller categoryId, here and in
    // `dominantCategories` below, so the two always agree (the database's `ORDER BY count DESC LIMIT 1` had no tie-break).
    const grouped = await db8.orm.public.Listing
      .where(where8From7('Listing', await scopedListingWhere({ verified: true, status: 'active', brandSlug, ...(excludeRent ? { listingType: { not: 'rent' } } : {}) })))
      .groupBy('categoryId')
      .aggregate((a) => ({ n: a.count() }))
    let top: { categoryId: string; n: number } | null = null
    for (const g of grouped) if (!top || g.n > top.n || (g.n === top.n && g.categoryId < top.categoryId)) top = g
    return top?.categoryId ?? null
  }
  const categoryId = (await topCategoryId(true)) ?? (await topCategoryId(false))
  if (!categoryId) return null
  const cat = await db8.orm.public.Category.where((c) => c.id.eq(categoryId)).select('slug').first()
  return cat?.slug ?? null
}

/**
 * `dominantCategory` for many brands in three reads, whatever their number (/brands lists ~170): the same rule — the
 * category with the most live non-rental listings, else the most live listings; a tie goes to the smaller categoryId, as in
 * `dominantCategory`, so the two name the same category. A brand with no live listing is left out.
 */
export async function dominantCategories(brandSlugs: readonly string[]): Promise<Map<string, string>> {
  const out = new Map<string, string>()
  if (!brandSlugs.length) return out
  // One row per (brand, category) pair with a live listing: three short columns, a few hundred rows at most.
  const counts = async (excludeRent: boolean) => db8.orm.public.Listing
    .where(where8From7('Listing', await scopedListingWhere({ verified: true, status: 'active', brandSlug: { in: [...brandSlugs] }, ...(excludeRent ? { listingType: { not: 'rent' } } : {}) })))
    .groupBy('brandSlug', 'categoryId')
    .aggregate((a) => ({ n: a.count() }))
  const top = (rows: Awaited<ReturnType<typeof counts>>) => {
    const best = new Map<string, { categoryId: string; n: number }>()
    for (const r of rows) {
      if (!r.brandSlug) continue
      const seen = best.get(r.brandSlug)
      if (!seen || r.n > seen.n || (r.n === seen.n && r.categoryId < seen.categoryId)) best.set(r.brandSlug, { categoryId: r.categoryId, n: r.n })
    }
    return best
  }
  const [withoutRent, all] = await Promise.all([counts(true), counts(false)])
  const a = top(withoutRent)
  const b = top(all)
  const ids = new Set([...a.values(), ...b.values()].map((v) => v.categoryId))
  // No live listing for any of them: no categories to name (Prisma 7's `in: []` read returned none).
  const cats = ids.size ? await db8.orm.public.Category.where((c) => c.id.in([...ids])).select('id', 'slug').all() : []
  const slugOf = new Map(cats.map((c) => [c.id, c.slug]))
  for (const slug of brandSlugs) {
    const pick = a.get(slug) ?? b.get(slug)
    const cat = pick && slugOf.get(pick.categoryId)
    if (cat) out.set(slug, cat)
  }
  return out
}

/** The brand's link: with its category when it has one (the explorer's own end URL), else the bare brand. */
export function brandHref(brandSlug: string, category: string | null | undefined): string {
  const b = encodeURIComponent(brandSlug)
  return category ? `/?category=${encodeURIComponent(category)}&brand=${b}` : `/?brand=${b}`
}
