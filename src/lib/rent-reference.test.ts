import { describe, expect, it } from 'vitest'
import {
  buildReferenceAggregate, derivedFigures, describeChange, monitorReference, parseReferenceCsv, referenceCsv, referenceFreshness,
  rentReferenceEnabled, revisionOf, suppressSmall, verifyAggregate, type RefAggregate, type RefInputRow, type RefRow,
} from './rent-reference'
import { secondhandStudyGate } from './secondhand-study-gate'

const NOW = new Date('2026-12-13T05:00:00Z')
let seq = 0
const row = (over: Partial<RefInputRow> = {}): RefInputRow => ({
  id: `t-${++seq}`, price: 10_000_000 + seq * 1000, priceUnit: 'VND/month', currency: '₫', listingType: 'rent', subcategorySlug: 'apartment-rental',
  district: 'Quận 1', areaM2: 40, sellerId: `m-${seq}`, attributes: '{"bedrooms":"1"}', affiliateUrl: null, postedAt: null, status: 'active', verified: true, ...over,
})
const many = (n: number, over: Partial<RefInputRow> = {}) => Array.from({ length: n }, () => row(over))
const find = (a: RefAggregate, slug: string) => (slug === 'all' ? a.city : a.districts.find((d) => d.slug === slug)!)
const cell = (a: RefAggregate, slug: string, band: string) => find(a, slug).cells.find((c) => c.band === band)!

describe('rent reference: small samples, complementary suppression', () => {
  it('hides a cell under the floor with no n and no figures', () => {
    const a = buildReferenceAggregate([...many(12, { district: 'Quận 1', attributes: '{"bedrooms":"2"}' }), ...many(3, { district: 'Quận 1', attributes: '{"bedrooms":"1"}' })], { now: NOW })
    const c = cell(a, 'd1', 'br1')
    expect(c).toMatchObject({ status: 'suppressed', n: null, median: null, p25: null, p75: null })
    expect(JSON.stringify(a)).not.toMatch(/"n":3\b/)
  })
  it('hides a second cell so one hidden cell cannot be recovered from the row total', () => {
    // D1: br1 = 12, br2 = 4 (small), br3plus = 15, studio none (0), nobed none (0): without the rule br2 = total - others.
    const rows = [
      ...many(12, { attributes: '{"bedrooms":"1"}' }), ...many(4, { attributes: '{"bedrooms":"2"}' }), ...many(15, { attributes: '{"bedrooms":"3"}' }),
      ...many(11, { attributes: '{"bedrooms":"1","aptType":"studio"}' }), ...many(11, { attributes: '{}' }),
    ]
    const a = buildReferenceAggregate(rows, { now: NOW })
    const d1 = find(a, 'd1')
    expect(d1.total).toMatchObject({ status: 'published', n: 53 })
    const hidden = d1.cells.filter((c) => c.status !== 'published')
    expect(hidden.length).toBe(2)
    expect(hidden.filter((c) => c.status === 'withheld').length).toBe(1)
    expect(verifyAggregate(a)).toEqual([])
  })
  it('hides the margin when nothing else can be hidden (unit test of the rule, column and row)', () => {
    const mk = (slug: string, ns: (number | null)[], total: number | null): RefRow => ({
      slug, name: slug, nameEn: slug, partOf: null,
      total: total === null ? { status: 'suppressed', n: null } : { status: 'published', n: total },
      cells: ['studio', 'br1', 'br2', 'br3plus', 'nobed'].map((band, i) => ns[i] === null
        ? { band, status: 'suppressed', n: null, median: null, p25: null, p75: null }
        : { band, status: 'published', n: ns[i], median: band === 'nobed' ? null : 1, p25: 1, p75: 1 }) as RefRow['cells'],
    })
    const city = mk('all', [20, 30, 25, 20, 11], 106)
    const ds = [mk('a', [null, 30, 25, 20, 11], 86), mk('b', [20, null, null, null, null], 20)]
    suppressSmall(city, ds)
    // Column studio: city 20, district a hidden, b published 20 -> one hidden: b hidden too.
    expect(ds[1].cells[0].status).toBe('withheld')
    // Row a: one hidden cell (studio) with published total -> one more in the row.
    expect(ds[0].cells.filter((c) => c.status !== 'published').length).toBeGreaterThanOrEqual(2)
  })
})

describe('rent reference: the All apartments total column', () => {
  const mk = (slug: string, ns: (number | null)[], total: number | null): RefRow => ({
    slug, name: slug, nameEn: slug, partOf: null,
    total: total === null ? { status: 'suppressed', n: null } : { status: 'published', n: total },
    cells: ['studio', 'br1', 'br2', 'br3plus', 'nobed'].map((band, i) => ns[i] === null
      ? { band, status: 'suppressed', n: null, median: null, p25: null, p75: null }
      : { band, status: 'published', n: ns[i], median: band === 'nobed' ? null : 1, p25: 1, p75: 1 }) as RefRow['cells'],
  })
  // One district (tiny) is hidden whole: every band cell and its total. The city line stays published with all margins.
  const build = () => {
    const city = mk('all', [60, 60, 60, 60, 60], 300 + 7)
    city.cells[0].n = 60 + 2; city.cells[1].n = 60 + 2; city.cells[2].n = 60 + 1; city.cells[3].n = 60 + 1; city.cells[4].n = 60 + 1
    const tiny = mk('tiny', [null, null, null, null, null], null)
    const ds = [mk('a', [20, 20, 20, 20, 20], 100), mk('b', [20, 20, 20, 20, 20], 100), mk('c', [20, 20, 20, 20, 20], 100), tiny]
    return { city, ds }
  }
  const recoverable = (city: RefRow, ds: RefRow[]) => city.total.status === 'published' && ds.filter((d) => d.total.status !== 'published').length === 1
  it('before the fix a single hidden district total was recoverable: the unfixed rows+columns passes leave it', () => {
    const { city, ds } = build()
    expect(recoverable(city, ds)).toBe(true) // 307 - 100 - 100 - 100 = 7: the tiny district's count
  })
  it('after suppressSmall the district total column no longer isolates one hidden total, and verifyAggregate agrees', () => {
    const { city, ds } = build()
    suppressSmall(city, ds)
    expect(recoverable(city, ds)).toBe(false)
    expect(ds.filter((d) => d.total.status !== 'published').length).toBeGreaterThanOrEqual(2)
    // Every band column is still closed too.
    for (let k = 0; k < 5; k++) if (city.cells[k].status === 'published') expect(ds.filter((d) => d.cells[k].status !== 'published').length).not.toBe(1)
    const agg = { schema: 1, revision: '', rulesVersion: 0, floor: 10, period: { asOf: '2026-12-13', defaultWindowDays: 14, longestWindowDays: 14 }, supply: { read: 0, used: 0, excluded: {} }, city, districts: ds, sources: [] } as unknown as RefAggregate
    expect(verifyAggregate(agg)).not.toContain('total: one hidden district total recoverable from the city total')
  })
  it('verifyAggregate names the leak when a published city total sits over exactly one hidden district total', () => {
    const { city, ds } = build()
    const agg = { schema: 1, revision: '', rulesVersion: 0, floor: 10, period: { asOf: '2026-12-13', defaultWindowDays: 14, longestWindowDays: 14 }, supply: { read: 0, used: 0, excluded: {} }, city, districts: ds, sources: [] } as unknown as RefAggregate
    expect(verifyAggregate(agg)).toContain('total: one hidden district total recoverable from the city total')
  })
})

describe('rent reference: stale data', () => {
  it('flags an aggregate older than the limit and keeps it visible with its age', () => {
    expect(referenceFreshness('2026-12-10', NOW.getTime(), 45)).toMatchObject({ state: 'fresh', ageDays: 3 })
    expect(referenceFreshness('2026-10-01', NOW.getTime(), 45)).toMatchObject({ state: 'stale', ageDays: 73 })
  })
  it('monitor: nothing approved / stale approved / newer waiting', () => {
    const old = buildReferenceAggregate(many(12), { now: new Date('2026-09-01T05:00:00Z') })
    const fresh = buildReferenceAggregate(many(12, { price: 12_000_000 }), { now: NOW })
    expect(monitorReference({ approved: null, latest: fresh, now: NOW.getTime() }).level).toBe('none')
    const m = monitorReference({ approved: old, latest: fresh, now: NOW.getTime() })
    expect(m.level).toBe('warn')
    expect(m.messages.join(' ')).toMatch(/days old/)
    expect(m.messages.join(' ')).toMatch(/waits for approval/)
    expect(monitorReference({ approved: fresh, latest: fresh, now: NOW.getTime() }).level).toBe('ok')
  })
  it('counts an imported listing past its window as excluded supply, not as a rent', () => {
    const old = new Date(NOW.getTime() - 30 * 86_400_000)
    const a = buildReferenceAggregate([...many(12), ...many(2, { affiliateUrl: 'https://x.example/1', postedAt: old, sellerId: 'imp-1' }), row({ affiliateUrl: 'https://x.example/2', postedAt: null, sellerId: 'imp-1' })], { now: NOW })
    expect(a.supply.excluded.importPastWindow).toBe(3)
    expect(a.supply.read).toBe(15)
    expect(a.supply.used).toBe(12)
    expect(verifyAggregate(a)).toEqual([])
  })
})

describe('rent reference: duplicates counted once', () => {
  it('a unit posted by two sellers with the same photos is one listing and one exclusion', () => {
    const SHOTS = ['aaaaaaaaaaaaaaaa', '0f0f0f0f0f0f0f0f', 'ffff0000ffff0000'].map((h) => `https://sb.eno.vn/x-h${h}.webp`)
    const a1 = row({ price: 9_000_000, sellerId: 's-a' }); const b1 = row({ price: 9_000_000, sellerId: 's-b' })
    const agg = buildReferenceAggregate([a1, b1, ...many(11)], { now: NOW, photos: new Map([[a1.id, SHOTS], [b1.id, SHOTS]]) })
    expect(agg.supply.excluded.crossPosted).toBe(1)
    expect(agg.supply.used).toBe(12)
    expect(cell(agg, 'd1', 'br1').n).toBe(12)
  })
})

describe('rent reference: revisions, correction history, reproducibility', () => {
  const base = [...many(14), ...many(12, { attributes: '{"bedrooms":"2"}', price: 20_000_000 })]
  it('same data and day = same revision; a revised sample = a new revision with a change summary', () => {
    const a = buildReferenceAggregate(base, { now: NOW })
    const again = buildReferenceAggregate(base, { now: new Date(NOW.getTime() + 3600_000) })
    expect(again.revision).toBe(a.revision)
    const b = buildReferenceAggregate([...base, ...many(2, { price: 30_000_000 })], { now: NOW })
    expect(b.revision).not.toBe(a.revision)
    const ch = describeChange(a, b)
    expect(ch.cellsChanged).toBeGreaterThan(0)
    expect(ch).toMatchObject({ readBefore: 26, readAfter: 28 })
  })
  it('a tampered aggregate fails verification', () => {
    const a = buildReferenceAggregate(base, { now: NOW })
    const t = structuredClone(a); t.districts[0].cells[1].median = 1
    expect(verifyAggregate(t)).toContain('revision does not match the contents (digest)')
    expect(revisionOf(a)).toBe(a.revision)
  })
  it('every number the section prints is recomputable from the exported CSV alone', () => {
    const a = buildReferenceAggregate([...base, ...many(11, { district: 'Quận 3', attributes: '{"bedrooms":"1"}', price: 8_000_000 })], { now: NOW })
    const p = parseReferenceCsv(referenceCsv(a))
    expect(p).toMatchObject({ revision: a.revision, asOf: a.period.asOf, floor: 10 })
    for (const r of [a.city, ...a.districts]) {
      expect(p.totals.get(r.slug)).toEqual(r.total)
      for (const c of r.cells) expect(p.cells.get(`${r.slug}|${c.band}`)).toEqual(c)
    }
    expect(p.supply.read).toBe(a.supply.read)
    expect(p.supply.excluded).toEqual(a.supply.excluded)
    // Derived: recompute the % difference from the parsed medians only and compare with what the page prints.
    for (const d of derivedFigures(a)) {
      const c = p.cells.get(`${d.district}|${d.band}`)!; const top = p.cells.get(`all|${d.band}`)!
      const again = c.status === 'published' && c.median !== null && top.status === 'published' && top.median ? Math.round(((c.median - top.median) / top.median) * 100) : null
      expect(again).toBe(d.vsCityPct)
    }
    expect(verifyAggregate(a)).toEqual([])
  })
  it('contains no ids, sellers or addresses', () => {
    const a = buildReferenceAggregate(base, { now: NOW })
    const s = JSON.stringify(a) + referenceCsv(a)
    expect(s).not.toMatch(/t-\d+|m-\d+|sellerId|address/)
  })
})

describe('release control and secondhand gate', () => {
  it('is off unless RENT_REFERENCE_ASSET=1', () => {
    expect(rentReferenceEnabled({})).toBe(false)
    expect(rentReferenceEnabled({ RENT_REFERENCE_ASSET: 'true' })).toBe(false)
    expect(rentReferenceEnabled({ RENT_REFERENCE_ASSET: '1' })).toBe(true)
  })
  it('the secondhand gate says insufficient evidence with the reason', () => {
    expect(secondhandStudyGate(null)).toMatchObject({ ok: false })
    const thin = secondhandStudyGate({ groups: [{ listings: 40, sellers: 12, topSellerListings: 5 }], withCondition: 40, total: 40, spanDays: 90, imported: 0 })
    expect(thin).toMatchObject({ ok: false })
    expect((thin as { reason: string }).reason).toMatch(/^insufficient evidence: 1 group/)
    const g = { listings: 40, sellers: 12, topSellerListings: 5 }
    const good = { groups: Array(6).fill(g), withCondition: 230, total: 240, spanDays: 90, imported: 5 }
    expect(secondhandStudyGate(good)).toEqual({ ok: true })
    expect(secondhandStudyGate({ ...good, spanDays: 10 })).toMatchObject({ ok: false })
  })
})
