import { beforeEach, describe, expect, it, vi } from 'vitest'
import { sellerIdentityHash } from '@/lib/business-verification'

/** updateSellerCore — an edit that moves the identity off the approved snapshot drops the verified-business stamp. */
type Row = Record<string, unknown>
const APPROVED = { name: 'Lan Shop', legalName: 'Cong ty Lan', legalAddress: '1 Le Loi', idNumber: '0123456789', taxCode: '0123456789' }
const h = vi.hoisted(() => ({ updates: [] as Row[], row: {} as Row }))

vi.mock('next/server', () => ({ after: () => {} }))
vi.mock('@/lib/db', () => ({ db: { seller: { findUnique: async () => h.row, update: async ({ data }: { data: Row }) => { h.updates.push(data); return {} } } } }))
vi.mock('@/lib/phone-unique', () => ({ phoneTakenByOther: async () => false }))
vi.mock('@/lib/trust', () => ({ recordProfileComplete: async () => {} }))
vi.mock('@/lib/tax-lookup', () => ({ lookupTaxCode: async () => null, TAX_FACTS_TTL_MS: 1 }))
vi.mock('@/lib/seller-pdp-refresh', () => ({ refreshSellerPdps: async () => {} }))
const { updateSellerCore } = await import('./seller')

beforeEach(() => { h.updates = []; h.row = { ...APPROVED, verifiedIdentityHash: sellerIdentityHash(APPROVED) } })
const save = async (body: Row) => { expect(await updateSellerCore('s1', 'p1', body)).toEqual({ ok: true }); return h.updates[0] }

describe('the verified-business stamp', () => {
  it('keeps the number on unrelated saves and clears it only on request', async () => {
    const prior = await save({ name: APPROVED.name, bio: 'Books' })
    expect(prior).not.toHaveProperty('idNumber')
    expect(prior).not.toHaveProperty('verifiedIdentityHash')
    h.updates = []
    expect(await save({ idNumber: null })).toMatchObject({ idNumber: null, verifiedIdentityHash: null })
  })

  it.each(['not a number', '   ', '---', '123'])('rejects an invalid replacement %s before any write', async (idNumber) => {
    expect(await updateSellerCore('s1', 'p1', { idNumber })).toEqual({ ok: false, code: 400, error: 'bad_id_number' })
    expect(h.updates).toEqual([])
  })

  it.each(['taxCode', 'legalName', 'legalAddress', 'idNumber'])('⛔ goes when %s is CLEARED', async (field) => {
    expect(await save({ [field]: '' })).toMatchObject({ [field]: null, verifiedIdentityHash: null, verifiedAt: null })
  })
  it('goes when a field changes, stays when it is saved unchanged', async () => {
    expect(await save({ legalName: 'Another' })).toMatchObject({ verifiedIdentityHash: null })
    h.updates = []
    expect(await save({ legalName: APPROVED.legalName })).not.toHaveProperty('verifiedIdentityHash')
  })
})
