import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rows: [] as { subcategorySlug: string }[], reads: [] as Record<string, unknown>[] }))
vi.mock('server-only', () => ({}))
vi.mock('react', async (real) => ({ ...(await real<typeof import('react')>()), cache: (f: unknown) => f }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/serialize', () => ({ serializeListingCard: (r: unknown) => r, LISTING_CARD_SELECT: {} }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (r: unknown) => r }))
vi.mock('@/lib/db', () => ({ db: { listing: { findMany: async ({ where }: { where: { subcategorySlug: string } }) => h.reads.push(where) && h.rows.filter((r) => r.subcategorySlug === where.subcategorySlug), count: async ({ where }: { where: { subcategorySlug: string } }) => h.rows.filter((r) => r.subcategorySlug === where.subcategorySlug).length } } }))

const { loadVehicleHub, vehicleHubLiveCount } = await import('./vehicle-hubs')
const row = (id: string, title: string, month: number, subcategorySlug: string) => ({
  id, title, price: month, priceUnit: 'VND/month', subcategorySlug, district: 'Quận 2', updatedAt: new Date('2026-12-20'), affiliateUrl: null, externalId: `theextramile:${id}` as string | null,
  attributes: JSON.stringify({ rentalPeriod: 'monthly', transmission: 'automatic', dayPrice: String(month / 10) }),
  seller: { id: 's', name: 'The Extra Mile', officialPartner: true, handle: null },
})

describe('loadVehicleHub (2026-12-20)', () => {
  beforeEach(() => {
    h.rows = [
      row('a', 'Honda ADV 160 (2026) motorbike rental', 7_000_000, 'motorbike-rental'),
      row('b', 'Yamaha Janus (2021-2022) motorbike rental', 2_800_000, 'motorbike-rental'),
      row('k', 'VinFast Klara S V1 (2021-2023) e-scooter rental', 3_000_000, 'ebike-rental'),
    ]
  })
  it('an electric scooter is in the price by model, and in no count or card', async () => {
    const d = await loadVehicleHub('motorbike')
    expect(d.models.map((m) => m.name)).toEqual(['Honda ADV 160', 'VinFast Klara S', 'Yamaha Janus'])
    expect([d.total, d.counts.daily, d.listings.length, d.shops[0].count]).toEqual([2, 2, 2, 2])
  })
  it('⛔ a person\'s electric scooter sets no price, whatever it says', async () => {
    const mine = row('p', 'VinFast Klara S V1 (2021-2023) e-scooter rental', 10_000, 'ebike-rental')
    h.rows.push({ ...mine, seller: { ...mine.seller, officialPartner: false } } as typeof mine)
    expect((await loadVehicleHub('motorbike')).models.find((m) => m.name === 'VinFast Klara S')).toEqual({ name: 'VinFast Klara S', href: '/listings/k', day: 300_000, month: 3_000_000 })
  })
  it('an imported bike of any make is in the price by model; the same title typed by hand is not (2026-12-20)', async () => {
    const typed = { ...row('z', 'Thao Dien motorbike rental', 1_000_000, 'motorbike-rental'), externalId: null }
    h.rows.push(row('y', 'Yadea Odora (2025) e-scooter rental', 2_000_000, 'ebike-rental'), typed)
    expect((await loadVehicleHub('motorbike')).models.map((m) => m.name)).toEqual(['Honda ADV 160', 'VinFast Klara S', 'Yadea Odora', 'Yamaha Janus'])
  })
  it('⛔ reads Ho Chi Minh City alone, so a bike in Hanoi never sets a price here', async () => {
    h.reads.length = 0
    await loadVehicleHub('motorbike')
    expect(h.reads).toHaveLength(3)
    for (const where of h.reads) expect(where.OR).toEqual([{ city: { contains: 'Hồ Chí Minh' } }, { city: { contains: 'Ho Chi Minh', mode: 'insensitive' } }])
  })
  it('the count is the motorbikes alone', async () => {
    expect(await vehicleHubLiveCount('motorbike')).toBe(2)
  })
  it('cars have no price by model', async () => {
    expect((await loadVehicleHub('car')).models).toEqual([])
  })
})
