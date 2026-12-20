import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The read runs on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())

import { DECLARATIONS } from '@/lib/compliance/declaration-text'
const { IDENTITY_EXPORT_SELECT, identityVerificationExportOf, identityVerificationExportRows } = await import('./export')

/**
 * The account export's identity section (2026-10-16): the facts of each check and the declaration affirmed before
 * uploading — the consent record for a teacher's "Identity verified" since identity-v2 — and never the document.
 */
const row = (over: Partial<Parameters<typeof identityVerificationExportRows>[0][number]> = {}) => ({
  tier: 'B', method: 'passport_mrz', status: 'verified',
  submittedAt: new Date('2026-10-10T03:00:00Z'), decidedAt: new Date('2026-10-11T03:00:00Z'),
  declarationVersion: 'identity-v2', declarationHash: 'a'.repeat(64), declaredAt: new Date('2026-10-10T02:59:00Z'), declarationIp: '203.0.113.7',
  ...over,
})

describe('identity checks in the account export', () => {
  it('carries the declaration with its exact words, version, time, address and digest', () => {
    const [out] = identityVerificationExportRows([row()])
    expect(out.declaration).toEqual({
      version: 'identity-v2', declaredAt: new Date('2026-10-10T02:59:00Z'), ip: '203.0.113.7', hash: 'a'.repeat(64),
      words: { vi: DECLARATIONS['identity-v2'].vi, en: DECLARATIONS['identity-v2'].en },
    })
    expect(out).toMatchObject({ tier: 'B', method: 'passport_mrz', status: 'verified' })
  })

  it('an identity-v1 record exports v1’s own words — never today’s', () => {
    const [out] = identityVerificationExportRows([row({ declarationVersion: 'identity-v1' })])
    expect(out.declaration?.words?.en).toBe(DECLARATIONS['identity-v1'].en)
    expect(out.declaration?.words?.en).not.toContain('(5)')
  })

  it('a row from before the declaration existed has none; an unknown id has no words', () => {
    expect(identityVerificationExportRows([row({ declarationVersion: null, declarationHash: null, declaredAt: null, declarationIp: null })])[0].declaration).toBeNull()
    expect(identityVerificationExportRows([row({ declarationVersion: 'identity-v9' })])[0].declaration).toMatchObject({ version: 'identity-v9', words: null })
  })

  describe('identityVerificationExportOf', () => {
    const ME = '00000000-0000-4000-8000-000000000001'
    const OTHER = '00000000-0000-4000-8000-000000000002'
    /** An identity_verifications row with every document field filled — none of which may leave. */
    const check = (id: string, profileId: string | null, submittedAt: string, over: Record<string, unknown> = {}) => ({
      id, profileId, tier: 'B', method: 'passport_mrz', status: 'verified', submittedAt: new Date(submittedAt), decidedAt: null,
      subjectHash: 'f'.repeat(64), fullName: 'NGUYEN VAN SECRET', nationality: 'VNM', birthYear: 1990, documentType: 'passport',
      evidence: { note: 'evidence-secret' }, rejectReason: null,
      declarationVersion: 'identity-v2', declarationHash: 'a'.repeat(64), declaredAt: new Date(submittedAt), declarationIp: '203.0.113.7',
      ...over,
    })

    beforeEach(async () => {
      const { db7, reset } = await pg8()
      await reset()
      await db7.profile.createMany({ data: [{ id: ME }, { id: OTHER }] })
      await db7.identityVerification.createMany({
        data: [
          check('iv-new', ME, '2026-10-12T03:00:00Z', { status: 'pending' }),
          check('iv-old', ME, '2026-08-01T03:00:00Z', { tier: 'A', method: 'vneid', declarationVersion: null, declarationHash: null, declaredAt: null, declarationIp: null }),
          check('iv-mid', ME, '2026-10-10T03:00:00Z', { decidedAt: new Date('2026-10-11T03:00:00Z') }),
          check('iv-theirs', OTHER, '2026-09-01T03:00:00Z'),
          check('iv-orphan', null, '2026-09-02T03:00:00Z'),
        ],
      })
    }, 60_000) // the first pg8() of the file starts the database
    afterAll(async () => (await pg8()).close())

    it('the account\'s own checks, oldest first', async () => {
      const out = await identityVerificationExportOf(ME)
      expect(out.map((r) => r.submittedAt.toISOString())).toEqual(['2026-08-01T03:00:00.000Z', '2026-10-10T03:00:00.000Z', '2026-10-12T03:00:00.000Z'])
      expect(out.map((r) => [r.tier, r.method, r.status])).toEqual([['A', 'vneid', 'verified'], ['B', 'passport_mrz', 'verified'], ['B', 'passport_mrz', 'pending']])
      expect(out[0].declaration).toBeNull()
      expect(out[1]).toMatchObject({ decidedAt: new Date('2026-10-11T03:00:00Z'), declaration: { version: 'identity-v2', ip: '203.0.113.7', words: { en: DECLARATIONS['identity-v2'].en } } })
      expect(await identityVerificationExportOf('00000000-0000-4000-8000-000000000009')).toEqual([])
    })

    it('⛔ selects the safe columns only — never the document, the names, the evidence or the subject hash', async () => {
      expect(Object.keys(IDENTITY_EXPORT_SELECT).sort()).toEqual(
        ['decidedAt', 'declarationHash', 'declarationIp', 'declarationVersion', 'declaredAt', 'method', 'status', 'submittedAt', 'tier'],
      )
      const out = JSON.stringify(await identityVerificationExportOf(ME))
      for (const secret of ['NGUYEN VAN SECRET', 'VNM', '1990', 'passport"', 'evidence-secret', 'f'.repeat(64), 'iv-mid']) expect(out).not.toContain(secret)
    })

    it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
      const { db7 } = await pg8()
      for (const profileId of [ME, OTHER]) {
        const p7 = await db7.identityVerification.findMany({ where: { profileId }, orderBy: { submittedAt: 'asc' }, select: IDENTITY_EXPORT_SELECT })
        expect(await identityVerificationExportOf(profileId), profileId).toEqual(identityVerificationExportRows(p7))
      }
    })
  })
})
