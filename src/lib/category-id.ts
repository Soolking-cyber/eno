import type { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'

/**
 * A category filter by ID, not through the relation. `{ category: { slug } }` makes Prisma join "Category", and Postgres
 * cannot read a joined listing in index order: it fetched every live row of the category and sorted them. With the id as a
 * value the feed walks Listing_live_categoryId_rankScore_idx and stops at the page. Measured on production 2026-12-22, the
 * rentals feed in Ho Chi Minh City: 19.6 ms and 3,820 buffers through the join, 0.7 ms and 133 by id.
 *
 * ⚠️ AN UNKNOWN SLUG KEEPS THE RELATION FILTER, so it still matches nothing (dropping it would match everything). Only a
 * FOUND id is remembered: a category's id never changes, and a row added later is found on the next read.
 */
const ids = new Map<string, string>()

export async function categoryWhere(slug: string): Promise<Prisma.ListingWhereInput> {
  let id = ids.get(slug)
  if (!id) {
    id = (await db.category.findUnique({ where: { slug }, select: { id: true } }))?.id
    if (id) ids.set(slug, id)
  }
  return id ? { categoryId: id } : { category: { slug } }
}

/** Tests only: the memo is process-wide. */
export function resetCategoryIdsForTests(): void { ids.clear() }
