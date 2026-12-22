import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { MIN_IMPORT_DESCRIPTION_CHARS, isImport, isThinImport } from '@/lib/thin-import'

/**
 * ⛔ AN IMPORTED UNIT THAT REPEATS AN OLDER ONE OF THE SAME SELLER IS `noindex, follow`, AND LEFT OUT OF THE SITEMAP
 * (Seobility crawl 3, 2026-11-24: 88 duplicate titles and 246 duplicate descriptions, nearly all partner imports —
 * Victoria Village's seven identical 2-bedroom villas, Masteri Thảo Điền's identical apartments). Google had already said as
 * much ("Duplicate, Google chose different canonical", 432 GoPlus rooms, 2026-11-22 — thin-import.ts, the same "best proper
 * handling" the owner asked for there). A copy is: same seller, live, OLDER (created earlier; the id breaks a tie), and
 * either the same title at the same price — an identical <title> (titleWithPrice) — or the same description — an identical
 * meta description. The oldest copy stays indexable and listed; the others stay on the site, browsable and linked, and
 * pass their links (`follow`). A copy that outlives the original is indexable again from its next render.
 * ⛔ THE ORIGINAL MUST BE INDEXABLE ITSELF (gate review, 2026-11-24): an import, not a link-out (`affiliateUrl` null — the
 * vehicle-hire and linked-job references), and not thin (thin-import.ts). Otherwise an old thin copy would push a newer,
 * fuller one out of the index too, and the group would have no indexed page at all.
 * ⛔ IMPORTS ONLY (thin-import.ts isImport): a member's own post is a person's post, however alike two of them are.
 */
export type DuplicateImportRow = {
  id: string
  sellerId: string
  externalId: string | null
  title: string
  price: number
  description: string
  createdAt: Date
}

export async function isDuplicateImport(row: DuplicateImportRow): Promise<boolean> {
  if (!isImport(row.externalId)) return false
  // Within the edition's scope (edition-lint rule A), like every listing read: the copy that keeps the page indexed must be
  // one this edition shows.
  const older = await db.listing.findMany({
    where: await scopedListingWhere({
      sellerId: row.sellerId,
      id: { not: row.id },
      verified: true,
      status: 'active',
      affiliateUrl: null,
      externalId: { not: null },
      NOT: { externalId: { startsWith: 'fb:' } },
      AND: [
        { OR: [{ createdAt: { lt: row.createdAt } }, { createdAt: row.createdAt, id: { lt: row.id } }] },
        { OR: [{ title: row.title, price: row.price }, ...(row.description ? [{ description: row.description }] : [])] },
      ],
    }),
    select: { externalId: true, description: true },
    take: 25,
  })
  return older.some((o) => !isThinImport(o))
}

/**
 * The same rule in SQL for the sitemap's kept-imports read (src/lib/sitemap.ts): the ids of the live, indexable imports that
 * no older one of the same seller repeats. "An older copy exists" is "not the first of its group": first by (createdAt, id)
 * among the seller's rows with its title at its price, AND first among those with its description. One pass and two sorts,
 * not a self-join that compared every pair of a seller's rows (2026-12-22: same 1,668 ids, about a quarter of the time).
 * ⚠️ The length floor keeps empty descriptions out, so they never group. md5: the sort key stays short.
 */
export const KEPT_IMPORTS_SQL = Prisma.sql`
  SELECT k.id FROM (
    SELECT l.id,
      row_number() OVER (PARTITION BY l."sellerId", l.title, l.price ORDER BY l."createdAt", l.id) AS same_title,
      row_number() OVER (PARTITION BY l."sellerId", md5(l.description) ORDER BY l."createdAt", l.id) AS same_description
    FROM "Listing" l
    WHERE l.verified AND l.status = 'active' AND l."affiliateUrl" IS NULL
      AND l."externalId" IS NOT NULL AND l."externalId" NOT LIKE 'fb:%'
      AND length(l.description) >= ${MIN_IMPORT_DESCRIPTION_CHARS}
  ) k WHERE k.same_title = 1 AND k.same_description = 1`
