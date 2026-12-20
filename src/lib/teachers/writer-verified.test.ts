import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'
// The REAL badge test decides "business verified" — a seller row either passes isBusinessVerified or it does not.
import { sellerIdentityHash, VERIFICATION_FACTS_SELECT } from '@/lib/business-verification'

// The chip a teacher sees about who is writing (DM ladder, owner 2026-10-13): the PUBLIC verification facts, never the
// DM rung. The identity status is a fake; the profile and storefront rows are real rows on a real Postgres
// (src/test/pg8.ts, docs/prisma8-move.md), and the badge predicate is real — wrapped only to see the row it was handed.
const h = vi.hoisted(() => ({ identity: 'unverified' as string, badgeRows: [] as unknown[] }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/compliance/recompute-verification', () => ({ verificationStatusForDecision: async () => h.identity }))
vi.mock('@/lib/business-verification', async (orig) => {
  const real = await orig<typeof import('@/lib/business-verification')>()
  return { ...real, isBusinessVerified: (s: Parameters<typeof real.isBusinessVerified>[0]) => { h.badgeRows.push(s); return real.isBusinessVerified(s) } }
})

const { writerVerified } = await import('./writer-verified')
const real = await vi.importActual<typeof import('@/lib/business-verification')>('@/lib/business-verification')

const DAY_MS = 86_400_000
const IDENT = { name: 'Saigon English Centre', legalName: 'CONG TY TNHH SAIGON ENGLISH CENTRE', legalAddress: '12 Le Loi, Ben Nghe, Quan 1', idNumber: null, taxCode: '0312345678' }
/** A seller whose public "Business verified" badge is live: stamped hash = live hash, window open, tax registry verified. */
const liveBadge = (over: Record<string, unknown> = {}) => ({
  ...IDENT, taxCheckedAt: new Date(), taxRegisteredName: IDENT.legalName, taxActive: true,
  verifiedIdentityHash: sellerIdentityHash(IDENT), verifiedUntil: new Date(Date.now() + 90 * DAY_MS), ...over,
})

const P = (n: number) => `00000000-0000-4000-8000-00000000000${n}`
const BIZ_LIVE = P(1) // business account, live badge
const BIZ_EXPIRED = P(2) // business account, badge window over
const PERSON_BADGE = P(3) // individual account whose storefront carries a live badge
const PERSON = P(4) // individual account, no storefront
const BIZ_NO_SHOP = P(5) // business account, no storefront
const GONE = P(9) // no profile row

beforeEach(async () => {
  h.identity = 'unverified'
  h.badgeRows = []
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({
    data: [
      { id: BIZ_LIVE, accountType: 'business' }, { id: BIZ_EXPIRED, accountType: 'business' },
      { id: PERSON_BADGE, accountType: 'individual' }, { id: PERSON, accountType: 'individual' }, { id: BIZ_NO_SHOP, accountType: 'business' },
    ],
  })
  await db7.seller.create({ data: { ownerId: BIZ_LIVE, ...liveBadge() } })
  await db7.seller.create({ data: { ownerId: BIZ_EXPIRED, ...liveBadge({ verifiedUntil: new Date(Date.now() - DAY_MS) }) } })
  await db7.seller.create({ data: { ownerId: PERSON_BADGE, ...liveBadge() } })
}, 60_000) // the first pg8() of the file starts the database
afterAll(async () => (await pg8()).close())

describe('writerVerified — what the teacher is shown about the writer', () => {
  it('⛔ a business whose PUBLIC badge is live reads "business" even when the owner\'s own identity check lapsed or never was (pre-review, 2026-10-13)', async () => {
    for (const identity of ['unverified', 'expired', 'pending', 'verified']) {
      h.identity = identity
      expect(await writerVerified(BIZ_LIVE), identity).toBe('business')
    }
  })

  it('the badge is the storefront\'s predicate: a business account AND a live badge — an expired badge or a personal account is not', async () => {
    h.identity = 'verified'
    expect(await writerVerified(BIZ_EXPIRED)).toBe('identity')
    expect(await writerVerified(PERSON_BADGE)).toBe('identity')
    expect(await writerVerified(BIZ_NO_SHOP)).toBe('identity')
  })

  it('identity verified without a badge reads "identity"; anything else "unverified"', async () => {
    h.identity = 'verified'
    expect(await writerVerified(PERSON)).toBe('identity')
    expect(await writerVerified(GONE)).toBe('identity')
    for (const identity of ['unverified', 'pending', 'expired', 'rejected']) {
      h.identity = identity
      expect(await writerVerified(PERSON), identity).toBe('unverified')
    }
  })

  it('⛔ a revoked identity reads "unverified", badge or not — and the profile is not even read', async () => {
    const { pool } = await pg8()
    let reads = 0
    const count = () => { reads++ }
    pool.on('acquire', count)
    try {
      h.identity = 'revoked'
      expect(await writerVerified(BIZ_LIVE)).toBe('unverified')
      expect(reads).toBe(0)
      h.identity = 'verified'
      await writerVerified(BIZ_LIVE)
      expect(reads).toBeGreaterThan(0) // the counter does see a read
    } finally { pool.off('acquire', count) }
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    h.identity = 'verified'
    for (const id of [BIZ_LIVE, BIZ_EXPIRED, PERSON_BADGE, PERSON, BIZ_NO_SHOP, GONE]) {
      const p7 = await db7.profile.findUnique({ where: { id }, select: { accountType: true, seller: { select: VERIFICATION_FACTS_SELECT } } })
      h.badgeRows = []
      const got = await writerVerified(id)
      const business = p7?.accountType === 'business' && !!p7.seller
      // The storefront row the badge test was handed is the Prisma 7 row, field for field.
      expect(h.badgeRows, id).toEqual(business ? [p7!.seller] : [])
      expect(got, id).toBe(business && real.isBusinessVerified(p7!.seller!) ? 'business' : 'identity')
    }
  })
})
