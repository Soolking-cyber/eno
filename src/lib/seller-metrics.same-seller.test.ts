import { beforeEach, describe, expect, it, vi } from 'vitest'

/** "More from this seller": which listings a page shows, so that every listing of a shop is linked from another's page. */
type Row = { id: string; sellerId: string; status: string; verified: boolean; postedAt: Date }
const h = vi.hoisted(() => ({ rows: [] as unknown[], reads: 0 }))

/** Just the operators the query uses; an unknown one throws, so the fake cannot quietly match everything. */
const matches = (r: Record<string, unknown>, where: Record<string, unknown>): boolean => Object.entries(where).every(([k, v]) => {
  if (k === 'OR') return (v as Record<string, unknown>[]).some((w) => matches(r, w))
  if (v === null || typeof v !== 'object') return r[k] === v
  if (v instanceof Date) return (r[k] as Date).getTime() === v.getTime()
  return Object.entries(v).every(([op, x]) => {
    if (op === 'not') return r[k] !== x
    if (op === 'lt') return (r[k] as string) < (x as string)
    if (op === 'notIn') return !(x as unknown[]).includes(r[k])
    throw new Error(`unknown operator ${op}`)
  })
})
vi.mock('@/lib/db', () => ({ db: { listing: { findMany: async ({ where, take }: { where: Record<string, unknown>; take: number }) => {
  h.reads++
  return (h.rows as Row[]).filter((r) => matches(r, where))
    .sort((a, b) => b.postedAt.getTime() - a.postedAt.getTime() || (a.id < b.id ? 1 : -1)).slice(0, take)
} } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/serialize', () => ({ serializeListingCard: (r: unknown) => r, LISTING_CARD_SELECT: {} }))

const { sameSellerListings } = await import('./seller-metrics')

const at = (n: number) => new Date(Date.UTC(2026, 10, 25, 0, n))
/** `n` live listings, the first the newest; `same` posts them all at one instant, as an import does. */
const shop = (n: number, same = false): Row[] =>
  Array.from({ length: n }, (_, i) => ({ id: `l${String(n - i).padStart(3, '0')}`, sellerId: 's', status: 'active', verified: true, postedAt: at(same ? 0 : n - i) }))
const ids = async (r: Row, after: Date | null) => (await sameSellerListings('s', r.id, 10, after)).map((x) => x.id)

beforeEach(() => { h.reads = 0 })

describe('sameSellerListings', () => {
  it.each([['posted one by one', false], ['posted at one instant', true]])('links every listing of a big shop from ten others (%s)', async (_, same) => {
    const rows = shop(57, same)
    h.rows = rows
    const linked = new Map<string, number>()
    for (const r of rows) {
      const shown = await ids(r, r.postedAt)
      expect(shown).toHaveLength(10)
      expect(new Set(shown).size).toBe(10)
      expect(shown).not.toContain(r.id)
      for (const id of shown) linked.set(id, (linked.get(id) ?? 0) + 1)
    }
    expect(rows.map((r) => linked.get(r.id))).toEqual(rows.map(() => 10))
  })

  it('shows the ones posted just before, and goes round to the newest after the oldest', async () => {
    h.rows = shop(30)
    expect(await ids(shop(30)[4], at(26))).toEqual(['l025', 'l024', 'l023', 'l022', 'l021', 'l020', 'l019', 'l018', 'l017', 'l016'])
    expect(await ids(shop(30)[27], at(3))).toEqual(['l030', 'l029', 'l028', 'l027', 'l026', 'l025', 'l024', 'l023', 'l002', 'l001'])
  })

  it('a seller with ten others or fewer: all of them, newest first, as without `after`', async () => {
    h.rows = shop(8)
    for (const r of shop(8)) expect(await ids(r, r.postedAt)).toEqual(await ids(r, null))
  })

  it('without `after`: the newest, in one read', async () => {
    h.rows = shop(30)
    expect((await ids(shop(30)[20], null))[0]).toBe('l030')
    expect(h.reads).toBe(1)
  })

  it('never itself, when its date moved after the page read it', async () => {
    h.rows = shop(30)
    expect(await ids(shop(30)[4], at(29))).not.toContain('l026')
  })

  it('never a sold, hidden, unapproved or other seller’s listing', async () => {
    const r = shop(12)
    r[1].status = 'sold'; r[2].status = 'hidden'; r[3].verified = false; r[4].sellerId = 'x'
    h.rows = r
    expect(await ids(r[0], r[0].postedAt)).toEqual(r.slice(5).map((x) => x.id))
  })
})
