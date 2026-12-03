import { beforeEach, describe, expect, it, vi } from 'vitest'

const find = vi.hoisted(() => vi.fn())
vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: { listing: { findMany: find } } }))
const { listingsFromFacebook } = await import('./known')

beforeEach(() => vi.clearAllMocks())
describe('listingsFromFacebook', () => {
  it('⛔ the seller\'s own storefront, every status, and only Facebook imports: the rows publish.ts links to', async () => {
    find.mockResolvedValue([{ id: 'L1', externalId: 'fb:123', title: 'Bike', titleVi: 'Xe', status: 'hidden' }])
    expect(await listingsFromFacebook('p1')).toEqual([{ fbItemId: '123', id: 'L1', title: 'Bike', titleVi: 'Xe', status: 'hidden' }])
    expect(find.mock.calls[0][0].where).toEqual({ seller: { ownerId: 'p1' }, externalId: { startsWith: 'fb:' } })
  })
})
