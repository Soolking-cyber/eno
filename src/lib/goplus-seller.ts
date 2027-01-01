import type { Prisma } from '@/generated/prisma/client'

/**
 * GoPlus's prod storefront id, and the homes a foreigner can rent. Every GoPlus apartment is "Vietnamese tenants only"
 * (goplus-listing.ts GOPLUS_TENANT_NOTE_EN; owner, 2026-12-27), and they are most of the cheap supply: a page that answers "under 12
 * million" for a foreigner must not count them. Client-safe: goplus-listing.ts is the importer's half and is not.
 */
export const GOPLUS_SELLER_ID = '1f82663d-0bf3-4da0-9adf-91b1ae6a82a8'

/** Every listing but the homes marked for Vietnamese tenants only. */
export const OPEN_TO_FOREIGN_TENANTS = { sellerId: { not: GOPLUS_SELLER_ID } } satisfies Prisma.ListingWhereInput
