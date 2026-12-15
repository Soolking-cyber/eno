import 'server-only'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { logError } from '@/lib/log'
import { clipTitle } from './meta-description'

/**
 * The titles of this shop's other live items at the same price that begin as this one does — the only ones whose cut <title> could
 * equal this one's (listing-head.ts). One indexed read (seller), for a cut title only; a failed read leaves the title as it was.
 */
export async function sameHeadTitles(l: { id: string; sellerId: string; price: number; title: string; titleVi: string | null }, shown: string, vi: boolean): Promise<string[]> {
  // A shown title that is a machine translation has no counterpart to compare with: the others' translations are not read here.
  const field = shown === l.title ? 'title' : vi && shown === l.titleVi ? 'titleVi' : null
  if (!field) return []
  const start = clipTitle(shown, 24).replace(/…$/, '')
  try {
    const rows = await db.listing.findMany({
      where: await scopedListingWhere({ sellerId: l.sellerId, price: l.price, verified: true, status: 'active', id: { not: l.id }, [field]: { startsWith: start } }),
      select: { title: true, titleVi: true },
      orderBy: { id: 'asc' },
      take: 20,
    })
    return [...new Set(rows.map((r) => r[field]).filter((t): t is string => !!t && t !== shown))]
  } catch (e) {
    logError(e, { op: 'listing.sameHeadTitles' })
    return []
  }
}
