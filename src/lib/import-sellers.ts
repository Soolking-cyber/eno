/**
 * THE PLATFORM-OWNED SELLERS WHOSE ROWS ARE IMPORTED REFERENCE LISTINGS — one list, pinned by id.
 *
 * ⛔ BY ID, NEVER BY NAME. `Seller.name` is not unique and a user can set it, so a name lookup could
 * sweep a real shop's listings into an operator script that hides or re-ranks rows in bulk.
 *
 * ⚠️ ONE LIST FOR EVERY OPERATOR SCRIPT THAT ACTS ON "ALL IMPORTS". It used to be a literal inside
 * scripts/hide-imageless-imports.ts, and three new importers shipped seller ids it did not carry — so
 * their imageless rows would never have been hidden and nothing would have said so. The unit test
 * beside this file scans every importer for a `*-import-seller-NNNN` id and fails until it is here.
 *
 * ⚠️ PURE DATA, NO IMPORTS. Scripts (tsx) and unit tests both read it; a Prisma or server-only import
 * here would drag a database client into a test that only needs the strings.
 */
export const IMPORT_SELLERS = [
  'bds-vn-import-seller-0001', // Batdongsan.com.vn — scripts/import-batdongsan-rentals.ts
  'cmub0wead0000zrq418bqq27m', // Rever.vn — scripts/import-rever-rentals.ts (a cuid: created before the fixed-id convention)
  'nhatot-import-seller-0001', // Chợ Tốt Nhà — NHATOT_SELLER_ID in src/lib/nhatot-listing.ts
  'muaban-net-import-seller-0001', // Muaban.net — SELLER_ID in scripts/muaban-net-map.ts
  'honeycomb-import-seller-0001', // Honeycomb House — HONEYCOMB_SELLER_ID in src/lib/honeycomb-listing.ts
  // Linked job postings — JOB_BOARDS in src/lib/job-listing.ts (scripts/import-jobs.ts), one per board.
  // ⚠️ Jobs are OUT of scripts/hide-imageless-imports.ts (listingType 'job' is excluded there): its
  // --restore would otherwise republish every expired job, since every job has its cover.
  'careerlink-vn-import-seller-0001',
  'eslcafe-com-import-seller-0001',
  'teast-co-import-seller-0001',
  'vietnamteachingjobs-com-import-seller-0001',
  'eslgorilla-com-import-seller-0001',
  'eslboards-com-import-seller-0001',
  'tefl-org-import-seller-0001',
  'vas-edu-vn-import-seller-0001',
  'eiv-edu-vn-import-seller-0001',
  'nordanglia-com-import-seller-0001',
  'inspirededu-com-import-seller-0001',
  'vieclam24h-vn-import-seller-0001',
  'rmit-edu-vn-import-seller-0001',
  'theteflacademy-com-import-seller-0001',
  'vietnamworks-com-import-seller-0001',
  'tesljobs-com-import-seller-0001',
  'fpt-edu-vn-import-seller-0001',
  'wishlistjobs-com-import-seller-0001',
  'asq-international-com-import-seller-0001',
  'teachatlanguagelink-com-import-seller-0001',
  'eslbase-com-import-seller-0001',
  'linkedin-com-import-seller-0001',
  'sna-edu-vn-import-seller-0001',
  'pennschool-edu-vn-import-seller-0001',
  'wass-edu-vn-import-seller-0001',
  // Reserved for two importers that were built and are PARKED, not shipped (lead, 2026-09-24): Mogi's
  // photo host answers robots.txt with HTTP 500 (= disallow everything) and Alonhadat serves a
  // CAPTCHA. Their code sits outside the repo in ~/eno-import-journals/parked/. Listing an id with no
  // importer is harmless — every script scopes by `sellerId IN (…)`, so an id with no rows matches
  // nothing — and it means a revived importer is covered from its first run.
  'mogi-vn-import-seller-0001',
  'alonhadat-com-vn-import-seller-0001',
] as const

export type ImportSellerId = (typeof IMPORT_SELLERS)[number]

/**
 * The RENTAL importers among them — the rows /c/rentals leads with, and the default scope of
 * scripts/reorder-import-covers.ts. Each seller's own stored photos then decide whether it carries a
 * centred stamp at all (src/lib/import-photo-mark.ts): a seller whose marks sit elsewhere, or who has
 * none, learns no stamp and none of its rows move.
 * ⛔ GOPLUS IS DELIBERATELY IN NEITHER LIST (2026-10-19). Its rooms (scripts/import-goplus.ts) belong to a PARTNER's own
 * OWNED storefront — resolved by its handle and owner email, never a fixed id — that renters message; no "all imports"
 * script (hide-imageless, the rank recompute, the daily rental sweep, expire-apartment-rentals) may act on a real
 * account's shop, and its importer expires its own rows. Do not add it here.
 */
export const RENTAL_IMPORT_SELLERS = [
  'bds-vn-import-seller-0001',
  'cmub0wead0000zrq418bqq27m', // Rever.vn
  'nhatot-import-seller-0001',
  'muaban-net-import-seller-0001',
  'honeycomb-import-seller-0001',
] as const satisfies readonly ImportSellerId[]

export function isImportSeller(id: string): id is ImportSellerId {
  return (IMPORT_SELLERS as readonly string[]).includes(id)
}
