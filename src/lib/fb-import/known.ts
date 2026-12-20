import 'server-only'
import { and } from '@prisma/orm-postgres/orm-client'
import { db8 } from '@/lib/db8'

export const FB_EXTERNAL_PREFIX = 'fb:'

export type ImportedListing = { fbItemId: string; id: string; title: string; titleVi: string | null; status: string }

/**
 * What this seller already imported from Facebook (owner, 2026-12-03: "why it doesnt show already imported ones and just focus on new listings"), newest first.
 * ⛔ THE SAME ROWS publish.ts LINKS TO INSTEAD OF POSTING AGAIN (`fb:<id>` on their own storefront, any status): offered as a draft, such a row would never become a new listing.
 * A listing the seller deleted has no `fb:<id>` any more (listing-tombstone.ts releaseExternalId), so it can be imported again; one eno removed keeps it, and can't.
 */
export async function listingsFromFacebook(profileId: string): Promise<ImportedListing[]> {
  // edition-lint-allow: the seller's own rows, matched by their own storefront, to keep an import from offering them again.
  const rows = await db8.orm.public.Listing
    .where((l) => and(l.seller.some((s) => s.ownerId.eq(profileId)), l.externalId.like(`${FB_EXTERNAL_PREFIX}%`)))
    .orderBy((l) => l.createdAt.desc())
    .select('id', 'externalId', 'title', 'titleVi', 'status')
    .all()
  return rows.map((r) => ({ fbItemId: (r.externalId as string).slice(FB_EXTERNAL_PREFIX.length), id: r.id, title: r.title, titleVi: r.titleVi, status: r.status }))
}
