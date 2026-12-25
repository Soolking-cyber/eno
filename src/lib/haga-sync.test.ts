import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HAGA_IMPORT_TABLES } from './haga-import-baseline'
import {
  HAGA, HAGA_EXTERNAL_PREFIX, SERVICE_GROUPS, groupHagaServices, mapHagaServiceGroup, mapHagaServiceParts, mapHagaUsed, type HagaPage, type HagaRead,
  type HagaRecord,
} from './haga-partner'
import { parseHagaPage, type HagaListItem } from './haga-read'
import {
  HAGA_REPAIR_PATH, HAGA_SYNC, HAGA_SYNC_KV, emptySvcCache, enoTitle, goneVerdict, groupPartOf, groupSection, hagaUrl, planGroups, planUsed, readOf, retireCap, runHagaSync,
  sectionSha, serviceEntry, serviceFailed, serviceRecord, servicesToRead, stallOf, swapUsedPrice, usedExternalId, usedRefusal, type GroupAction,
  type HagaRow, type HagaSyncDb, type HagaSyncDeps, type SvcCache, type SvcPage,
} from './haga-sync'

const fixture = (name: string) => readFileSync(join(__dirname, '__fixtures__/haga-sync', name), 'utf8')
const DEC17 = { en: '17 December 2026', vi: '17/12/2026' }

/** A used device's row as the builder writes it (`read` = the day printed), live. */
function usedRow(slug: string, price: number, over: Partial<HagaRow> = {}, read: HagaRead = HAGA.read): HagaRow {
  const m = mapHagaUsed(usedRecord(slug, price), read)
  if (!m.ok) throw new Error(m.reason)
  const r = m.plan.row
  return { id: `id-${slug}`, externalId: r.externalId, status: 'active', price: r.price, title: r.title, titleVi: r.titleVi, description: r.description, descriptionVi: r.descriptionVi, soldChannel: null, soldAt: null, ...over }
}
function page(over: Partial<HagaPage>): HagaPage {
  return { title: 'Dell Latitude 7440 i7 32GB Pre-Owned', sku: null, price: 1, stock: null, intro: 'Fully tested.', image: '/UserFile/Products/a.jpg', gallery: [], crumbs: ['Pre-owned Products', 'Pre-owned Laptop'], description: '# Specs\n- i7', ...over }
}
function usedRecord(slug: string, price: number): HagaRecord {
  return {
    slug: `${slug}.html`, url: `${HAGA.site}/${slug}.html`, kind: 'used', listName: slug, listPrices: [price],
    vi: page({ title: `Dell ${slug} cũ`, price, crumbs: ['Sản phẩm cũ', 'Laptop cũ'], intro: 'Máy đẹp.', description: '# Cấu hình\n- i7' }),
    en: page({ title: `Dell ${slug} Pre-Owned`, price }),
  }
}
const item = (path: string, price: number | null, name = path): HagaListItem => ({ path, name, price, thumb: null })
/** The record of repair rows' dated lines, as this job keeps it (kv HAGA_SYNC_KV.tables). */
const recordFor = (...rows: HagaRow[]) => Object.fromEntries(rows.map((r) => [r.id, sectionSha(groupSection(r)!)]))

describe('HAGA\'s dated price line — the only text a price moves (owner, 2026-12-17)', () => {
  it('on eno\'s own text: the swapped text IS the builder\'s text at the new price and day', () => {
    const row = usedRow('latitude-7440', 20_000_000)
    expect(readOf(row, 'used')).toEqual(HAGA.read)
    const want = usedRow('latitude-7440', 18_500_000, {}, DEC17)
    expect(swapUsedPrice(row, 18_500_000, DEC17)).toEqual({ description: want.description, descriptionVi: want.descriptionVi })
  })
  it('on a staff-edited text: ONLY the line moves — every other character of the edit stays', () => {
    const row = usedRow('latitude-7440', 20_000_000)
    const edited = { ...row, description: `Staff: battery replaced 2026-12.\n\n${row.description.replace('Fully tested.', 'Fully tested by HAGA and eno.')}`, descriptionVi: `${row.descriptionVi}\n\nGhi chú của nhân viên.` }
    const out = swapUsedPrice(edited, 18_500_000, DEC17)
    if ('why' in out) throw new Error(out.why)
    expect(out.description).toBe(edited.description.replace('- 20,000,000 đ, as HAGA publishes it (read 25 November 2026).', '- 18,500,000 đ, as HAGA publishes it (read 17 December 2026).'))
    expect(out.descriptionVi).toBe(edited.descriptionVi!.replace('- 20.000.000 đ, theo giá HAGA công bố (cập nhật 25/11/2026).', '- 18.500.000 đ, theo giá HAGA công bố (cập nhật 17/12/2026).'))
  })
  it('⛔ a line staff changed, or one that is gone, holds the change: nothing is guessed', () => {
    const row = usedRow('latitude-7440', 20_000_000)
    expect(swapUsedPrice({ ...row, description: row.description.replace('20,000,000 đ', '19,000,000 đ') }, 18_500_000, DEC17)).toEqual({ why: 'HAGA\'s dated price line (en) was changed, or is not there exactly once' })
    expect(swapUsedPrice({ ...row, price: 19_000_000 }, 18_500_000, DEC17)).toMatchObject({ why: expect.stringMatching(/changed/) })
    expect(swapUsedPrice({ ...row, description: 'Rewritten by an admin.' }, 18_500_000, DEC17)).toEqual({ why: 'HAGA\'s dated price line is not in the text' })
  })
})

describe('hagaUrl — a path HAGA\'s HTML prints is fetched only on HAGA\'s own site', () => {
  it('a path on the site', () => {
    expect(hagaUrl('/UserFile/Products/2026_12_02_13_09_32_08.jpg')).toBe('https://hagasmartech.com/UserFile/Products/2026_12_02_13_09_32_08.jpg')
  })
  it.each(['@evil.example/x', '//evil.example/x', '/\\evil.example/x', 'https://evil.example/x.jpg', 'x.jpg', ''])('never %j', (p) => {
    expect(hagaUrl(p)).toBeNull()
  })
})

describe('used devices — the diff', () => {
  const rows = [
    usedRow('a', 10_000_000),
    usedRow('b', 10_000_000),
    usedRow('c', 10_000_000),
    usedRow('d', 10_000_000),
    usedRow('e', 10_000_000, { status: 'sold' }),
    usedRow('f', 10_000_000, { status: 'sold', soldAt: new Date() }),
    usedRow('g', 10_000_000, { status: 'hidden' }),
    { ...usedRow('h', 1), externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-screen` },
  ]
  const p = planUsed(rows, [
    item('/a.html', 10_000_000), item('/b.html', 11_000_000), item('/c.html', 30_000_000), item('/e.html', 9_000_000), item('/f.html', 9_000_000),
    item('/g.html', 9_000_000), item('/new.html', 5_000_000), item('/ask.html', null), item('/weird', 1_000),
  ])
  it('a moved price, a held one, a missing device, a relisted one, a new one', () => {
    expect(p.price.map((x) => [x.row.externalId, x.to])).toEqual([[`${HAGA_EXTERNAL_PREFIX}b`, 11_000_000]])
    expect(p.priceHeld.map((x) => x.to)).toEqual([30_000_000]) // ×3: a typo is likelier
    expect(p.gone.map((r) => r.externalId)).toEqual([`${HAGA_EXTERNAL_PREFIX}d`])
    expect(p.relisted.map((x) => x.row.externalId)).toEqual([`${HAGA_EXTERNAL_PREFIX}e`]) // f: a person recorded that sale
    expect(p.fresh.map((i) => i.path)).toEqual(['/new.html'])
    expect([p.unpriced, p.unreadable, p.activeHeld, p.matched]).toEqual([1, ['/weird'], 4, 3])
  })
  it('a repair group is never a used device: not matched, never missing, never sold', () => {
    expect(p.gone.concat(p.price.map((x) => x.row)).some((r) => r.externalId.includes('service-'))).toBe(false)
    expect(usedExternalId('/service-iphone-screen.html')).toBeNull()
  })
})

describe('the floors — a night that cannot trust its read writes nothing', () => {
  const shop = (active: number, gone: number) => {
    const rows = Array.from({ length: active }, (_, i) => usedRow(`r${i}`, 10_000_000))
    return planUsed(rows, rows.slice(gone).map((r) => item(`/${r.externalId.slice(HAGA_EXTERNAL_PREFIX.length)}.html`, r.price)))
  }
  it('2026-12-17 as measured: 13 of 69 live devices gone after three weeks — within the cap', () => {
    expect(retireCap(69)).toBe(23)
    expect(usedRefusal(shop(69, 13))).toBeNull()
  })
  it('more than a third gone at once is refused', () => {
    expect(usedRefusal(shop(69, 24))).toMatch(/24 of 69 live devices are missing/)
  })
  it('a list that accounts for too few live devices is refused (partner-stock\'s floors)', () => {
    expect(usedRefusal({ ...shop(69, 0), matched: 19 })).toMatch(/accounts for 19 of 69/)
    expect(usedRefusal({ ...shop(69, 0), matched: 30 })).toMatch(/accounts for 30 of 69/)
  })
  it('a small shop: three may go, a fourth is too many', () => {
    expect(usedRefusal(shop(6, 3))).toBeNull()
    expect(usedRefusal(shop(6, 4))).not.toBeNull()
  })
  it('sold only on the page\'s own word: 404/410 or "discontinued" — never a redirect (a renamed page would be sold and listed twice)', () => {
    const p = (kind: 'used' | 'discontinued' | 'service') => ({ ...parseHagaPage(fixture('page-used-vi.html'))!, kind })
    expect(goneVerdict({ status: 404, page: null, movedAway: false })).toBe('gone')
    expect(goneVerdict({ status: 200, page: p('discontinued'), movedAway: false })).toBe('gone')
    expect(goneVerdict({ status: 200, page: p('discontinued'), movedAway: true })).toBe('unknown')
    expect(goneVerdict({ status: 301, page: null, movedAway: false })).toBe('unknown')
    expect(goneVerdict({ status: 200, page: p('used'), movedAway: false })).toBe('live')
    expect(goneVerdict({ status: 200, page: null, movedAway: false })).toBe('unknown') // a page we cannot read is no evidence
    expect(goneVerdict({ status: 503, page: null, movedAway: false })).toBe('unknown')
    expect(goneVerdict({ status: 0, page: null, movedAway: false })).toBe('unknown')
  })
})

// ─── repairs ────────────────────────────────────────────────────────────────────────────────────

const svcPage = (titleEn: string, titleVi: string): SvcPage => ({
  at: '2026-12-16T19:40:00.000Z', titleEn, titleVi, introEn: '3-month warranty (OEM screen)', introVi: 'Bảo hành 3 tháng (màn OEM)',
  image: `/UserFile/Products/${titleEn.length}.jpg`, crumbsVi: ['Dịch vụ sửa chữa', 'Sửa chữa iPhone'],
})
const SCREENS: [string, string, string, number][] = [
  ['/x-screen.html', 'iPhone X OEM screen replacement', 'Thay màn hình iPhone X (OEM)', 900_000],
  ['/11-screen.html', 'iPhone 11 OEM screen replacement', 'Thay màn hình iPhone 11 (OEM)', 1_100_000],
  ['/12-screen.html', 'iPhone 12 OEM screen replacement', 'Thay màn hình iPhone 12 (OEM)', 1_400_000],
  ['/13-screen.html', 'iPhone 13 OEM screen replacement', 'Thay màn hình iPhone 13 (OEM)', 1_900_000],
]
const cacheOf = (list = SCREENS): SvcCache => ({ ...emptySvcCache(), items: Object.fromEntries(list.map(([p, en, vi]) => [p, svcPage(en, vi)])) })
const listOf = (list = SCREENS, price = (i: number) => list[i][3]) => list.map(([p, , vi], i) => item(p, price(i), vi))
const screenGroup = SERVICE_GROUPS.find((g) => g.key === 'iphone-screen')!
/** The group's row as eno would have written it on `read` from `items`. */
function groupRow(items: HagaListItem[], cache: SvcCache, read: HagaRead = HAGA.read, over: Partial<HagaRow> = {}): HagaRow {
  const recs = items.map((i) => serviceRecord(i, cache.items[i.path] as SvcPage))
  const its = recs.map((r) => ({ record: r, titleEn: r.en!.title!, titleVi: r.vi!.title!, price: r.vi!.price!, termsEn: 'warranty 3 months (OEM screen)', termsVi: 'bảo hành 3 tháng (màn OEM)' }))
  const sorted = [...its].sort((a, b) => a.price - b.price)
  const m = mapHagaServiceGroup(screenGroup, sorted, read)
  if (!m.ok) throw new Error(m.reason)
  const r = m.plan.row
  return { id: 'grp', externalId: r.externalId, status: 'active', price: r.price, title: r.title, titleVi: r.titleVi, description: r.description, descriptionVi: r.descriptionVi, soldChannel: null, soldAt: null, ...over }
}
const actionOf = (plan: ReturnType<typeof planGroups>, key = 'iphone-screen', part = 1) => ('actions' in plan ? plan.actions.find((a) => a.key === key && a.part === part) : undefined)

describe('repairs — a page that keeps failing never freezes the tables', () => {
  it('counted night by night, set aside on the third (its line left out), read again in rotation', () => {
    const cache = emptySvcCache()
    expect(serviceFailed(cache, '/a.html', 'answered 503', 'N1')).toEqual({ setAside: false, nights: 1 })
    expect(serviceFailed(cache, '/a.html', 'answered 503', 'N2')).toEqual({ setAside: false, nights: 2 })
    expect(cache.items['/a.html']).toBeUndefined()
    expect(serviceFailed(cache, '/a.html', 'answered 301', 'N3')).toEqual({ setAside: true, nights: 3 })
    expect(cache.items['/a.html']).toEqual({ at: 'N3', refused: 'answered 301, 3 nights running' })
    expect(cache.fails).toEqual({})
    // A page already read keeps what it had; a set-aside one waits for its next turn.
    cache.items['/b.html'] = svcPage('iPhone X OEM screen replacement', 'Thay màn hình iPhone X (OEM)')
    expect(serviceFailed(cache, '/b.html', 'answered 503', 'N4')).toEqual({ setAside: false, nights: 0 })
    expect(cache.items['/b.html']).toMatchObject({ titleEn: 'iPhone X OEM screen replacement' })
    serviceFailed(cache, '/a.html', 'answered 503', 'N5')
    expect(cache.items['/a.html']).toEqual({ at: 'N5', refused: 'answered 301, 3 nights running' })
  })
  it('a night that waits with no fewer pages left than the last adds a stalled night; progress resets it', () => {
    const D17 = '2026-12-17T19:40:00.000Z', D18 = '2026-12-18T19:40:00.000Z'
    expect(stallOf(undefined, 40, D17)).toEqual({ nights: 0, waiting: 40, at: D17 })
    expect(stallOf({ nights: 0, waiting: 40, at: D17 }, 40, D18)).toEqual({ nights: 1, waiting: 40, at: D18 })
    expect(stallOf({ nights: 2, waiting: 40 }, 41, D18)).toEqual({ nights: 3, waiting: 41, at: D18 })
    expect(stallOf({ nights: 2, waiting: 40, at: D17 }, 39, D18)).toEqual({ nights: 0, waiting: 39, at: D18 })
    expect(stallOf({ nights: 2, waiting: 40, at: D17 }, 0, D18)).toEqual({ nights: 0, waiting: 0, at: D18 })
    // A night out of time before any repair page counts like any other: the tables did not move.
    expect(stallOf({ nights: 2, waiting: 40, at: D17 }, 40, D18)).toEqual({ nights: 3, waiting: 40, at: D18 })
    // A second run the same day is not another night.
    expect(stallOf({ nights: 1, waiting: 40, at: D17 }, 40, '2026-12-17T21:00:00.000Z')).toEqual({ nights: 1, waiting: 40, at: '2026-12-17T21:00:00.000Z' })
  })
  it('a page failing twice in one day counts one night', () => {
    const cache = emptySvcCache()
    expect(serviceFailed(cache, '/a.html', 'answered 503', '2026-12-17T19:40:00.000Z')).toEqual({ setAside: false, nights: 1 })
    expect(serviceFailed(cache, '/a.html', 'answered 503', '2026-12-17T20:10:00.000Z')).toEqual({ setAside: false, nights: 1 })
    expect(serviceFailed(cache, '/a.html', 'answered 503', '2026-12-18T19:40:00.000Z')).toEqual({ setAside: false, nights: 2 })
  })
})

describe('repairs — the page cache and the groups', () => {
  it('reads never-read pages first in HAGA\'s order, then the stalest past two weeks, up to the cap', () => {
    const cache: SvcCache = { ...emptySvcCache(), items: { '/old.html': { at: '2026-11-01T00:00:00Z', refused: 'x' }, '/older.html': { at: '2026-10-01T00:00:00Z', refused: 'x' }, '/fresh.html': { at: '2026-12-16T00:00:00Z', refused: 'x' } } }
    const now = Date.parse('2026-12-17T00:00:00Z')
    expect(servicesToRead(['/old.html', '/n1.html', '/fresh.html', '/older.html', '/n2.html'], cache, now, 10)).toEqual(['/n1.html', '/n2.html', '/older.html', '/old.html'])
    expect(servicesToRead(['/old.html', '/n1.html', '/fresh.html', '/older.html', '/n2.html'], cache, now, 3)).toEqual(['/n1.html', '/n2.html', '/older.html'])
  })
  it('a repair page becomes a cache entry from both languages; a page that is not a repair is cached as a refusal', () => {
    const vi = parseHagaPage(fixture('page-service-vi.html'))
    const en = parseHagaPage(fixture('page-service-en.html'))
    expect(serviceEntry(vi, en, 'T')).toMatchObject({ titleVi: 'Thay Vỏ iPhone 15 Pro Max Chuẩn Đẹp', titleEn: 'iPhone 15 Pro Max Back Housing Replacement', crumbsVi: ['Dịch vụ sửa chữa', 'Sửa chữa iPhone'] })
    expect(serviceEntry(parseHagaPage(fixture('page-used-vi.html')), en, 'T')).toEqual({ at: 'T', refused: 'filed as used' })
    expect(serviceEntry(vi, null, 'T')).toEqual({ at: 'T', refused: 'no English page' })
  })
  it('⛔ waits while a listed repair is not read yet: a table without it could drop its line', () => {
    const cache = cacheOf(SCREENS.slice(0, 3))
    expect(planGroups([], listOf(), cache, DEC17, {})).toEqual({ waiting: 1 })
  })
  it('the import\'s record covers its twelve tables', () => {
    expect(Object.keys(HAGA_IMPORT_TABLES).sort()).toEqual(SERVICE_GROUPS.slice(0, 12).map((g) => `service-${g.key}`).sort())
    for (const v of Object.values(HAGA_IMPORT_TABLES)) expect(v).toMatch(/^[0-9a-f]{24}$/)
  })
  it('a group listing\'s parts: "service-<key>" is part 1, "service-<key>-<k>" part k; neither is ever a used device', () => {
    expect(groupPartOf(`${HAGA_EXTERNAL_PREFIX}service-iphone-screen`)).toEqual({ key: 'iphone-screen', part: 1 })
    expect(groupPartOf(`${HAGA_EXTERNAL_PREFIX}service-laptop-other-3`)).toEqual({ key: 'laptop-other', part: 3 })
    expect(groupPartOf(`${HAGA_EXTERNAL_PREFIX}service-unknown`)).toBeNull()
    expect(usedExternalId('/service-iphone-screen-2.html')).toBeNull()
    // HAGA's older repair pages have no ".html" (35 on 2026-12-17): a repair path, never a used device's.
    expect(usedExternalId('/sua-face-id-iphone-11')).toBeNull()
    expect(['/sua-face-id-iphone-11', '/x.html', '/a/b.html', '/x.htm'].map((p) => HAGA_REPAIR_PATH.test(p))).toEqual([true, true, false, false])
  })
  it('unchanged: the table rebuilt on the row\'s own day reads as the row does — no new day printed for nothing', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    expect(actionOf(planGroups([row], listOf(), cache, DEC17, recordFor(row)))).toMatchObject({ act: 'same', record: null })
  })
  it('a price moved: only the dated sentence and the table are rewritten, with the night\'s day', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    const a = actionOf(planGroups([row], moved, cache, DEC17, recordFor(row)))
    if (a?.act !== 'write') throw new Error(`expected a write, got ${a?.act}`)
    const want = groupRow(moved, cache, DEC17)
    expect(a.data.price).toBe(850_000)
    expect(a.data.description).toBe(want.description)
    expect(a.data.descriptionVi).toBe(want.descriptionVi)
    expect(a.data.description).toContain('(read 17 December 2026)')
    expect(a.data.title).toBeUndefined()
  })
  it('⛔ a staff-edited listing keeps every character of its edit: only HAGA\'s dated lines move', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const edited: HagaRow = { ...row, title: 'Staff title', description: `Staff note.\n\n${row.description}\n\nOpen on Sundays.`, descriptionVi: row.descriptionVi!.replace('tại HAGA', 'ở HAGA') }
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    const a = actionOf(planGroups([edited], moved, cache, DEC17, recordFor(row)))
    if (a?.act !== 'write') throw new Error(`expected a write, got ${a?.act}`)
    const want = groupRow(moved, cache, DEC17)
    expect(a.data.description).toBe(`Staff note.\n\n${want.description}\n\nOpen on Sundays.`)
    expect(a.data.descriptionVi).toBe(want.descriptionVi!.replace('tại HAGA', 'ở HAGA'))
    // Staff's title is staff's: neither it nor the search text built from eno's is written.
    expect(a.data).not.toHaveProperty('title')
    expect(a.data).not.toHaveProperty('searchText')
  })
  it('⛔ a table line staff changed is held for staff: nothing written', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const changed = { ...row, description: row.description.replace('1,100,000 đ', '1,050,000 đ') }
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    expect(actionOf(planGroups([changed], moved, cache, DEC17, recordFor(row)))).toMatchObject({ act: 'hold', why: expect.stringMatching(/changed since eno wrote it/) })
    // Never written by the job: measured against the import's record.
    expect(actionOf(planGroups([changed], moved, cache, DEC17, {}))).toMatchObject({ act: 'hold', why: expect.stringMatching(/changed since the import/) })
    expect(actionOf(planGroups([changed], listOf(), cache, DEC17, recordFor(row)))).toMatchObject({ act: 'hold' })
  })
  it('eno\'s record lost (kv emptied): it heals while HAGA\'s prices hold, and holds for staff once they move', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache, { en: '10 December 2026', vi: '10/12/2026' })
    expect(actionOf(planGroups([row], listOf(), cache, DEC17, {}))).toMatchObject({ act: 'same', record: sectionSha(groupSection(row)!) })
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    expect(actionOf(planGroups([row], moved, cache, DEC17, {}))).toMatchObject({ act: 'hold', why: expect.stringMatching(/no record of its price table/) })
    // With the record back (the night's answer carries it), the same night writes.
    expect(actionOf(planGroups([row], moved, cache, DEC17, recordFor(row)))).toMatchObject({ act: 'write' })
  })
  it('held, never sold: a table that would lose more than half its lines, a group HAGA lists nothing for, a hidden listing', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    expect(actionOf(planGroups([row], listOf(SCREENS.slice(0, 1)), cache, DEC17, recordFor(row)))).toMatchObject({ act: 'hold', why: 'its tables would fall from 4 to 1 lines' })
    const housing = { ...row, id: 'h', externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-housing` }
    expect(actionOf(planGroups([row, housing], listOf(), cache, DEC17, recordFor(row)), 'iphone-housing')).toMatchObject({ act: 'hold', why: 'HAGA lists no repair for it tonight' })
    expect(actionOf(planGroups([{ ...row, status: 'hidden' }], listOf(), cache, DEC17, recordFor(row)))).toMatchObject({ act: 'hold', why: 'the listing is hidden' })
  })
  it('a group with repairs and no listing yet is created (dated tonight), with the record of its dated lines', () => {
    const a = actionOf(planGroups([], listOf(), cacheOf(), DEC17, {}))
    if (a?.act !== 'create') throw new Error(`expected a create, got ${a?.act}`)
    expect(a.lines).toBe(4)
    expect(a.plan.row.description).toContain('(read 17 December 2026)')
    expect(a.record).toBe(sectionSha(groupSection(a.plan.row)!))
  })
  it('a table over 5,000 characters is SPLIT by model range: part 1 keeps its listing (renamed), the rest are created', () => {
    const many: [string, string, string, number][] = []
    for (const gen of ['X', '11', '12', '13', '14', '15']) for (const v of ['', ' mini', ' Plus', ' Pro', ' Pro Max']) for (const [q, qv] of [['OEM', 'OEM'], ['Apple original', 'chính hãng']]) {
      many.push([`/s-${gen}-${v.trim().replace(' ', '-')}-${q.split(' ')[0]}.html`.toLowerCase(), `iPhone ${gen}${v} ${q} screen replacement, True Tone kept and tested`, `Thay màn hình iPhone ${gen}${v} (${qv}), giữ True Tone, kiểm tra kỹ`, 1_000_000 + many.length * 10_000])
    }
    const cache = cacheOf(many)
    const row = groupRow(listOf(), cacheOf())
    const plan = planGroups([row], listOf(many), cache, DEC17, recordFor(row))
    if (!('actions' in plan)) throw new Error('waiting')
    const n = plan.parts['iphone-screen']
    expect(n).toBeGreaterThanOrEqual(2)
    const mine = plan.actions.filter((a) => a.key === 'iphone-screen')
    const first = mine.find((a) => a.part === 1)
    if (first?.act !== 'write') throw new Error(`part 1: ${first?.act}`)
    expect(first.row.id).toBe(row.id)
    expect(first.data.title).toMatch(/^iPhone screen and glass repair – prices by model \(iPhone X – iPhone .+\)$/)
    expect(first.data.titleVi).toMatch(/^Thay màn hình, mặt kính iPhone – giá theo từng đời máy \(iPhone X .+\)$/)
    const rest = mine.filter((a): a is Extract<GroupAction, { act: 'create' }> => a.act === 'create')
    expect(rest.map((a) => a.plan.row.externalId)).toEqual(Array.from({ length: n - 1 }, (_, i) => `${HAGA_EXTERNAL_PREFIX}service-iphone-screen-${i + 2}`))
    // Every repair's price shows, once, and every part fits.
    const texts = [first.data.description, ...rest.map((a) => a.plan.row.description)]
    for (const t of texts) expect(t.length).toBeLessThanOrEqual(5000)
    for (const [, en] of many) expect(texts.filter((t) => t.includes(`- ${en}:`)).length).toBe(1)
  })
  it('⛔ a split never drops to fewer parts than the group has: the lines spread over the listed parts, none left stale', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    // Two parts eno wrote when the table was longer: tonight's 4 lines fit one listing, yet both parts stay in use.
    const its = groupHagaServices(listOf().map((i) => serviceRecord(i, cache.items[i.path] as SvcPage))).groups[0].items
    const two = mapHagaServiceParts(screenGroup, its, HAGA.read, 2)
    if (!two.ok) throw new Error(two.reason)
    const [one, part2] = two.parts.map((p, i) => ({ ...row, id: `p${i + 1}`, externalId: p.plan.row.externalId, title: p.plan.row.title, titleVi: p.plan.row.titleVi, price: p.plan.row.price, description: p.plan.row.description, descriptionVi: p.plan.row.descriptionVi }))
    const plan = planGroups([one, part2], listOf(), cache, DEC17, {})
    if (!('actions' in plan)) throw new Error('waiting')
    expect(plan.parts['iphone-screen']).toBe(2)
    expect(plan.actions.filter((a) => a.key === 'iphone-screen').map((a) => [a.part, a.act])).toEqual([[1, 'same'], [2, 'same']])
    expect(two.parts.map((p) => p.items.length)).toEqual([2, 2])
    // A price moves: each part's own lines move, in place.
    const moved = planGroups([one, part2], listOf(SCREENS, (i) => SCREENS[i][3] + 10_000), cache, DEC17, recordFor(one, part2))
    expect('actions' in moved && moved.actions.filter((a) => a.key === 'iphone-screen').map((a) => [a.part, a.act])).toEqual([[1, 'write'], [2, 'write']])
    // HAGA lists fewer repairs than the group has parts: the part with no line is held as it is, never sold.
    const part5 = { ...part2, id: 'p5', externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-screen-5` }
    expect(actionOf(planGroups([row, part5], listOf(), cache, DEC17, recordFor(row)), 'iphone-screen', 5)).toMatchObject({ act: 'hold', why: 'no line left for it: HAGA lists 4 repair(s) for 4 listing(s)' })
  })
  it('⛔ a group moves as one: a part held for staff holds the new parts and the rewrites of every other part', () => {
    const gens = ['X', '11', '12', '13', '14', '15']
    const many: [string, string, string, number][] = Array.from({ length: 60 }, (_, i) => [`/m${i}.html`, `iPhone ${gens[i % 6]} OEM screen replacement, variant ${String(i).padStart(2, '0')}, True Tone kept and tested`, `Thay màn hình iPhone ${gens[i % 6]} (OEM), phương án ${i}, giữ True Tone`, 1_000_000 + i * 10_000])
    const row = groupRow(listOf(), cacheOf())
    // Staff changed a line of HAGA's table: part 1 is held, and so the split's new parts are not created either.
    const edited = { ...row, description: row.description.replace('iPhone X OEM screen replacement:', 'iPhone X OEM screen replacement (call first):') }
    const plan = planGroups([edited], listOf(many), cacheOf(many), DEC17, recordFor(row))
    if (!('actions' in plan)) throw new Error('waiting')
    const mine = plan.actions.filter((a) => a.key === 'iphone-screen')
    expect(mine.length).toBeGreaterThanOrEqual(2)
    expect(mine.every((a) => a.act === 'hold')).toBe(true)
    expect(mine.filter((a) => a.part > 1).map((a) => 'why' in a && a.why)).toEqual(mine.filter((a) => a.part > 1).map(() => expect.stringMatching(/^waits: part 1 of this group is held \(.+\)$/)))
  })
  it('a title is eno\'s only as eno writes it: the group\'s own, a part number, or a model range its own table opens with', () => {
    const g = screenGroup
    const row = groupRow(listOf(), cacheOf())
    const t = (en: string, vi: string) => enoTitle({ ...row, title: en, titleVi: vi }, g)
    expect(t(g.title.en, g.title.vi)).toBe(true)
    expect(t(`${g.title.en} (part 2 of 3)`, `${g.title.vi} (phần 2/3)`)).toBe(true)
    expect(t(`${g.title.en} (part 2 of 3)`, `${g.title.vi} (phần 3/3)`)).toBe(false)
    expect(t(`${g.title.en} (iPhone X – iPhone 13)`, `${g.title.vi} (iPhone X – iPhone 13)`)).toBe(true)
    expect(t(`${g.title.en} (iPhone X – iPhone 16)`, `${g.title.vi} (iPhone X – iPhone 16)`)).toBe(false)
    expect(t(`${g.title.en} (call before visiting)`, `${g.title.vi} (gọi trước khi đến)`)).toBe(false)
    expect(t(`${g.title.en} (iPhone X)`, `${g.title.vi} (call before visiting)`)).toBe(false)
    expect(t(`${g.title.en} – staff`, g.title.vi)).toBe(false)
    // Round trip: every title the writer gives a part reads back as eno's, on that part's own text.
    const gens = ['X', '11', '12', '13', '14', '15']
    const many: [string, string, string, number][] = Array.from({ length: 60 }, (_, i) => [`/m${i}.html`, `iPhone ${gens[i % 6]}${i % 4 ? ' Pro' : ''} OEM screen replacement, variant ${String(i).padStart(2, '0')}, True Tone kept and tested`, `Thay màn hình iPhone ${gens[i % 6]} (OEM), phương án ${i}, giữ True Tone`, 1_000_000 + i * 10_000])
    const cache = cacheOf(many)
    const its = groupHagaServices(listOf(many).map((i) => serviceRecord(i, cache.items[i.path] as SvcPage))).groups[0].items
    for (const min of [1, 3]) {
      const split = mapHagaServiceParts(g, its, HAGA.read, min)
      if (!split.ok) throw new Error(split.reason)
      expect(split.parts.length).toBeGreaterThan(1)
      for (const p of split.parts) expect(enoTitle(p.plan.row, g)).toBe(true)
    }
  })
  it('a split never has fewer parts than asked, whatever the lines\' lengths, and every part fits', () => {
    const long = 'with the original True Tone calibration kept, the Face ID flex checked, and a full test before it goes back'
    const lines: [string, string, string, number][] = Array.from({ length: 40 }, (_, i) => [`/u${i}.html`, `iPhone ${['X', '11', '12', '13', '14'][Math.floor(i / 8)]} OEM screen replacement ${i % 3 ? '' : long} ${i}`, `Thay màn hình iPhone ${i} ${i % 3 ? '' : long}`, 1_000_000 + i])
    const cache = cacheOf(lines)
    const its = groupHagaServices(listOf(lines).map((i) => serviceRecord(i, cache.items[i.path] as SvcPage))).groups[0].items
    for (const min of [1, 2, 3, 4, 5, 7]) {
      const r = mapHagaServiceParts(screenGroup, its, HAGA.read, min)
      if (!r.ok) throw new Error(r.reason)
      expect(r.parts.length).toBeGreaterThanOrEqual(min)
      expect(r.parts.flatMap((p) => p.items).length).toBe(its.length)
      for (const p of r.parts) expect(p.plan.row.description.length).toBeLessThanOrEqual(5000)
    }
  })
  it('iPad, Apple Watch and laptop repairs get grouped listings of their own — prices by model, the card at the lowest', () => {
    const svc = (titleEn: string, titleVi: string, device: string): SvcPage => ({ ...svcPage(titleEn, titleVi), crumbsVi: ['Dịch vụ sửa chữa', `Sửa chữa ${device}`] })
    const list: [string, SvcPage, number][] = [
      ['/ipad-glass.html', svc('iPad Pro 11 inch M1 glass replacement', 'Thay mặt kính iPad Pro 11 inch M1', 'iPad'), 1_730_000],
      ['/ipad-battery.html', svc('iPad Pro 11 inch A1934 OEM battery replacement', 'Thay pin iPad Pro 11 inch A1934 (OEM)', 'iPad'), 2_370_000],
      ['/aw-s9-glass.html', svc('Apple Watch Series 9 glass replacement', 'Thay mặt kính Apple Watch Series 9', 'Apple Watch'), 1_520_000],
      ['/aw-s8-battery.html', svc('Apple Watch Series 8 OEM battery replacement', 'Thay pin Apple Watch Series 8 (OEM)', 'Apple Watch'), 1_300_000],
      ['/dell-battery.html', svc('Dell Latitude 3410 battery replacement', 'Thay pin Dell Latitude 3410', 'Laptop'), 1_610_000],
      ['/dell-lcd.html', svc('Dell Latitude 5320 OEM LCD replacement', 'Thay màn hình LCD Dell Latitude 5320 (OEM)', 'Laptop'), 2_800_000],
      ['/hp-keyboard.html', svc('HP Elitebook 840 G3 OEM keyboard replacement', 'Thay bàn phím HP Elitebook 840 G3 (OEM)', 'Laptop'), 860_000],
      ['/airpods-case.html', svc('AirPods 3rd gen charging case repair', 'Sửa hộp sạc AirPods 3', 'AirPods'), 1_190_000],
    ]
    const cache: SvcCache = { ...emptySvcCache(), items: Object.fromEntries(list.map(([p, e]) => [p, e])) }
    const plan = planGroups([], list.map(([p, e, price]) => item(p, price, e.titleVi)), cache, DEC17, {})
    if (!('actions' in plan)) throw new Error('waiting')
    const created = Object.fromEntries(plan.actions.filter((a): a is Extract<GroupAction, { act: 'create' }> => a.act === 'create').map((a) => [a.key, a.plan.row]))
    expect(Object.keys(created).sort()).toEqual(['ipad-other', 'ipad-screen', 'laptop-battery', 'laptop-other', 'laptop-screen', 'watch'])
    expect(created.watch).toMatchObject({ title: 'Apple Watch glass, screen and battery repair – prices by model', price: 1_300_000, categorySlug: 'services', subcategorySlug: 'repair' })
    expect(created.watch.description).toContain('- Apple Watch Series 9 glass replacement: 1,520,000 đ')
    for (const r of Object.values(created)) expect(r.title).toMatch(/prices by model/)
    // AirPods have no group yet: counted, not placed.
    expect(plan.refused).toEqual([{ slug: 'airpods-case.html', reason: 'noDevice' }])
  })
})

// ─── the night, end to end, over a fake HAGA and a fake database ────────────────────────────────

type FakeRow = HagaRow & Record<string, unknown>
/** Prisma's where, as far as this job uses it: equality, null, startsWith / in / notIn, AND / OR. */
function matches(row: Record<string, unknown>, where: Record<string, unknown>): boolean {
  return Object.entries(where).every(([k, v]) => {
    if (k === 'AND') return (v as Record<string, unknown>[]).every((w) => matches(row, w))
    if (k === 'OR') return (v as Record<string, unknown>[]).some((w) => matches(row, w))
    if (v !== null && typeof v === 'object' && !(v instanceof Date)) {
      const o = v as { startsWith?: string; in?: unknown[]; notIn?: unknown[] }
      const x = row[k]
      if (o.startsWith !== undefined) return typeof x === 'string' && x.startsWith(o.startsWith)
      if (o.in !== undefined) return o.in.includes(x)
      if (o.notIn !== undefined) return x !== null && x !== undefined && !o.notIn.includes(x)
      return false
    }
    return (row[k] ?? null) === v
  })
}

function fakeDb(rows: FakeRow[]) {
  const writes: { op: string; where?: unknown; data: Record<string, unknown> }[] = []
  const raw: string[] = []
  const db: HagaSyncDb = {
    handle: { findUnique: async () => ({ sellerId: 'seller-haga' }) },
    seller: { findUnique: async () => ({ id: 'seller-haga', ownerId: 'owner', officialPartner: true, trustScore: 65, owner: { email: 'support+hagasmartech@eno.vn' } }) },
    listing: {
      findMany: async ({ where }) => rows.filter((r) => matches(r, where)).map((r) => ({ ...r })),
      updateMany: async ({ where, data }) => {
        writes.push({ op: 'updateMany', where, data })
        const hit = rows.filter((r) => matches(r, where))
        for (const r of hit) Object.assign(r, data)
        return { count: hit.length }
      },
      create: async ({ data }) => {
        writes.push({ op: 'create', data })
        const id = `new-${rows.length}`
        rows.push({ ...(data as FakeRow), id })
        return { id }
      },
    },
    brand: { findMany: async () => ['dell', 'apple', 'lenovo'].map((slug) => ({ slug })) },
    category: { findMany: async () => [{ id: 'cat-el', slug: 'electronics' }, { id: 'cat-sv', slug: 'services' }] },
    $executeRaw: async (q: TemplateStringsArray) => { raw.push(q.join('?')); return 1 },
  }
  return { db, writes, raw, rows }
}

function listHtml(paths: [string, string, number | null][]): string {
  return `<input type="hidden" name="__VIEWSTATE" id="__VIEWSTATE" value="VS" />
${paths.map(([p, name, price]) => `<div class="b03_item"><a href='${p}'><p class="b03_itm_img"><img data-src='/t.jpg' /></p><h3 class="b03_itm_ttl">${name}</h3></a>
<p class="b03_itm_bottom"><span class="price"><span class='new'>${price ? `${price.toLocaleString('de-DE')}đ` : 'Liên hệ'}</span></span></p></div>`).join('\n')}
<ul id="ctl00_MainContent_div_page" class="pager"><span id="ctl00_MainContent_PQTPager1"><strong>1</strong></span></ul>`
}
function productHtml(p: { title: string; price: number; crumbs: string[]; intro: string; enUrl?: string; image?: string }): string {
  return `${p.enUrl ? `<link rel="alternate" hreflang="en" href="${p.enUrl}" />` : ''}
<ul class="topic-path"><li><a href="/">Home</a></li>${p.crumbs.map((c) => `<li><a href='/c/'>${c}</a></li>`).join('')}</ul>
<h1><span id="ctl00_MainContent_lblTitle">${p.title}</span></h1>
<input type="hidden" id="ctl00_MainContent_hdn_price" value="${p.price.toLocaleString('de-DE')}" />
<img id="ctl00_MainContent_imgBig" data-zoom-image="${p.image ?? '/UserFile/Products/x.jpg'}" src="/m.jpg" />
<div class="pro-txt"><p>${p.intro}</p></div>
<div class="xvnet-content"><h2>Specs</h2><ul><li>Fast</li></ul></div>
</div>
<div class=" pro-tab-main"></div>`
}

/** HAGA tonight: a used list, a repair list, and the pages behind them. */
function fakeHaga(used: [string, string, number | null][], repairs: [string, string, number | null][], pages: Record<string, string | number>) {
  const hits: string[] = []
  const get: HagaSyncDeps['get'] = async (url, init) => {
    const path = new URL(url).pathname
    hits.push(`${init?.method ?? 'GET'} ${path}`)
    if (path === '/san-pham-cu/') return { status: 200, text: listHtml(used), url }
    if (path === '/dich-vu-sua-chua/') return { status: 200, text: listHtml(repairs), url }
    const p = pages[path]
    if (p === undefined) return { status: 404, text: '', url }
    return typeof p === 'number' ? { status: p, text: '', url } : { status: 200, text: p, url }
  }
  return { get, hits }
}

function fakeKv(init: Record<string, unknown> = {}) {
  const store = new Map(Object.entries(init))
  const sets: string[] = []
  return {
    store, sets,
    kv: {
      get: async <T,>(k: string) => (store.has(k) ? (store.get(k) as T) : null),
      set: async (k: string, v: unknown, o?: { nx?: boolean }) => { if (o?.nx && store.has(k)) return null; sets.push(k); store.set(k, JSON.parse(JSON.stringify(v))); return 'OK' as const },
      del: async (k: string) => { store.delete(k) },
    },
  }
}

const usedPage = (slug: string, price: number, crumbs = ['Sản phẩm cũ', 'Laptop cũ']) => productHtml({ title: `Dell Latitude ${slug} cũ`, price, crumbs, intro: 'Máy đẹp, bảo hành 6 tháng.', enUrl: `https://hagasmartech.com/en/${slug}.html` })
const usedPageEn = (slug: string, price: number) => productHtml({ title: `Dell Latitude ${slug} Pre-Owned`, price, crumbs: ['Pre-owned Products', 'Pre-owned Laptop'], intro: 'Fully tested, 6-month warranty.' })
const svcPageHtml = (path: string, vi: string, en: string, price: number) => ({
  [path]: productHtml({ title: vi, price, crumbs: ['Dịch vụ sửa chữa', 'Sửa chữa iPhone'], intro: 'Bảo hành 3 tháng (màn OEM)', enUrl: `https://hagasmartech.com/en${path}`, image: `/UserFile/Products${path.replace('.html', '.jpg')}` }),
  [`/en${path}`]: productHtml({ title: en, price, crumbs: ['Repair Service', 'iPhone Service'], intro: '3-month warranty (OEM screen)' }),
})

function deps(over: { db: HagaSyncDb; get: HagaSyncDeps['get']; kv: HagaSyncDeps['kv'] } & Partial<HagaSyncDeps>) {
  const calls = { uploads: 0, queued: [] as string[], revalidated: [] as string[], gate: 0 }
  const d: HagaSyncDeps = {
    // Each image its own bytes (the night drops a photo whose bytes it already has: HAGA reuses one across repair pages).
    getBytes: async (url) => Buffer.from(url),
    sleep: async () => {},
    now: () => Date.parse('2026-12-16T19:40:00Z'),
    publishDecision: async () => { calls.gate++; return { ok: true } },
    desk: async () => [],
    photoVerdict: async () => 'ok',
    upload: async (_b, slug) => { calls.uploads++; return `https://sb.eno.vn/storage/v1/object/public/listings/affiliate/m/${slug}.webp` },
    queuePhotos: async (ids) => { calls.queued.push(...ids) },
    revalidate: (ids) => { calls.revalidated.push(...ids) },
    log: () => {},
    ...over,
  }
  return { d, calls }
}

/** The shop on the night: 30 live devices (a–z and four more), one listed at a new price, two missing, one new. */
function night() {
  const slugs = Array.from({ length: 30 }, (_, i) => `l${i}`)
  const rows: FakeRow[] = slugs.map((s) => ({ ...usedRow(s, 10_000_000), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' }))
  const used: [string, string, number | null][] = slugs.filter((s) => s !== 'l28' && s !== 'l29').map((s) => [`/${s}.html`, s, s === 'l1' ? 9_500_000 : 10_000_000])
  used.unshift(['/fresh.html', 'Dell Latitude fresh cũ', 12_000_000])
  const repairs: [string, string, number | null][] = SCREENS.map(([p, , vi, price]) => [p, vi, price])
  const pages: Record<string, string | number> = {
    '/l28.html': productHtml({ title: 'Dell l28 cũ', price: 10_000_001, crumbs: ['Ngừng kinh doanh '], intro: 'x' }), // sold: discontinued
    '/l29.html': usedPage('l29', 10_000_000), // still filed as used: kept live, reported
    '/fresh.html': usedPage('fresh', 12_000_000),
    '/en/fresh.html': usedPageEn('fresh', 12_000_000),
    ...Object.assign({}, ...SCREENS.map(([p, en, vi, price]) => svcPageHtml(p, vi, en, price))),
  }
  return { rows, used, repairs, pages }
}

describe('runHagaSync — one night', () => {
  it('sells the confirmed, keeps the unconfirmed, moves a price with its line, creates the new device and the new group, journals all', async () => {
    const n = night()
    const { db, writes, raw, rows } = fakeDb(n.rows)
    const haga = fakeHaga(n.used, n.repairs, n.pages)
    const k = fakeKv()
    const { d, calls } = deps({ db, get: haga.get, kv: k.kv })
    const r = await runHagaSync(d, { apply: true })
    expect(r.status).toBe(200)
    const body = r.body as { totals: Record<string, number>; used: { goneUnconfirmed: unknown[] }; journal: { op: string; externalId: string; applied?: boolean }[] }
    expect(body.totals).toMatchObject({ sold: 1, priced: 1, created: 2, groupsWritten: 0, priceHeld: 0 })
    expect(r.body).toMatchObject({ repairs: { read: 4, waiting: 0, failing: [], setAside: [] } })
    expect(rows.find((x) => x.id === 'id-l28')!.status).toBe('sold')
    expect(rows.find((x) => x.id === 'id-l29')!.status).toBe('active')
    expect(body.used.goneUnconfirmed).toEqual([{ externalId: `${HAGA_EXTERNAL_PREFIX}l29`, why: 'its page is still filed as a used product' }])
    const l1 = rows.find((x) => x.id === 'id-l1')!
    expect(l1.price).toBe(9_500_000)
    expect(l1.description).toContain('- 9,500,000 đ, as HAGA publishes it (read 17 December 2026).')
    // The new device: the import's builder, published, its photo uploaded, its staff link, its photo check queued.
    const fresh = rows.find((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}fresh`)!
    expect(fresh).toMatchObject({ status: 'active', verified: true, price: 12_000_000, categoryId: 'cat-el', subcategorySlug: 'laptops-pcs', condition: 'used', brandSlug: 'dell', sellerId: 'seller-haga' })
    expect(fresh.description).toContain('(read 17 December 2026)')
    const group = rows.find((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}service-iphone-screen`)!
    expect(group).toMatchObject({ status: 'active', verified: true, categoryId: 'cat-sv', price: 900_000 })
    expect(calls.uploads).toBe(1 + 4)
    expect(calls.queued).toEqual([group.id, fresh.id]) // repair listings are made first
    expect(raw.filter((q) => q.includes('PartnerPurchaseLink'))).toHaveLength(2)
    expect(calls.gate).toBe(1)
    // The records the next night reads: the new table's dated lines (also in the answer), and the four repair pages.
    expect(k.store.get(HAGA_SYNC_KV.tables)).toEqual({ [group.id]: sectionSha(groupSection(group)!) })
    expect(r.body).toMatchObject({ tableRecords: { [group.id]: sectionSha(groupSection(group)!) } })
    expect(Object.keys((k.store.get(HAGA_SYNC_KV.services) as SvcCache).items)).toHaveLength(4)
    expect(body.journal.map((j) => j.op)).toEqual(['sold', 'price', 'create', 'create'])
    expect(body.journal.every((j) => (j as { applied?: boolean }).applied === true)).toBe(true)
    expect(k.store.get(HAGA_SYNC_KV.sold)).toEqual(['id-l28'])
    expect(calls.revalidated).toEqual(expect.arrayContaining(['id-l28', 'id-l1', fresh.id, group.id]))
    expect(k.store.has(HAGA_SYNC_KV.lock)).toBe(false)
    expect(writes.filter((w) => w.op === 'create')).toHaveLength(2)
  })

  it('⛔ a staff-edited listing: only HAGA\'s dated price line moves, the edit stays; a changed line holds the whole change', async () => {
    const n = night()
    const l1 = n.rows.find((x) => x.id === 'id-l1')!
    l1.description = `Staff: charger included.\n\n${l1.description}`
    n.rows.push({ ...usedRow('l30', 10_000_000), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' })
    const l30 = n.rows.find((x) => x.id === 'id-l30')!
    l30.description = l30.description.replace('10,000,000 đ, as HAGA', '9,900,000 đ, as HAGA') // staff changed HAGA's line itself
    n.used.push(['/l30.html', 'l30', 9_000_000])
    const { db, rows } = fakeDb(n.rows)
    const before30 = { ...l30 }
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv().kv }).d, { apply: true })
    const after1 = rows.find((x) => x.id === 'id-l1')!
    expect(after1.price).toBe(9_500_000)
    expect(after1.description).toBe(l1.description.replace('- 10,000,000 đ, as HAGA publishes it (read 25 November 2026).', '- 9,500,000 đ, as HAGA publishes it (read 17 December 2026).'))
    const after30 = rows.find((x) => x.id === 'id-l30')!
    expect([after30.price, after30.description]).toEqual([before30.price, before30.description])
    expect((r.body as { used: { priceHeld: unknown[] } }).used.priceHeld).toEqual([
      { externalId: `${HAGA_EXTERNAL_PREFIX}l30`, from: 10_000_000, to: 9_000_000, why: 'HAGA\'s dated price line (en) was changed, or is not there exactly once' },
    ])
  })

  it('⛔ a repair page that keeps failing is set aside on its third night and the table is built without it, named', async () => {
    const n = night()
    n.pages['/x-screen.html'] = 503
    const cache: SvcCache = { ...emptySvcCache(), fails: { '/x-screen.html': { nights: 2, why: 'answered 503', at: 'T' } } }
    const k = fakeKv({ [HAGA_SYNC_KV.services]: cache })
    const { db, rows } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true })
    expect(r.status).toBe(200)
    expect(r.body).toMatchObject({ repairs: { waiting: 0, setAside: [{ path: '/x-screen.html', why: 'answered 503' }] } })
    const group = rows.find((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}service-iphone-screen`)!
    expect(group.description).not.toContain('iPhone X OEM screen replacement')
    expect(group.description).toContain('iPhone 11 OEM screen replacement')
  })

  it('⛔ a moved repair page is never read as that repair: counted as failing (HAGA\'s renamed pages name other repairs)', async () => {
    const n = night()
    const { db } = fakeDb(n.rows)
    const haga = fakeHaga(n.used, n.repairs, n.pages)
    // The page answers from another address (as a followed redirect would): not that repair.
    const get: HagaSyncDeps['get'] = async (url, init) => {
      const r = await haga.get(url, init)
      return new URL(url).pathname === '/x-screen.html' ? { ...r, url: 'https://hagasmartech.com/other-repair.html' } : r
    }
    const k = fakeKv()
    const r = await runHagaSync(deps({ db, get, kv: k.kv }).d, { apply: true })
    expect((k.store.get(HAGA_SYNC_KV.services) as SvcCache).items['/x-screen.html']).toMatchObject({ refused: 'no page' })
    expect(r.body).toMatchObject({ repairs: { read: 4 } })
    // A redirect as the route sees it (never followed): counted, tried again, set aside on its third night.
    const n2 = night()
    n2.pages['/x-screen.html'] = 301
    const r2 = await runHagaSync(deps({ db: fakeDb(n2.rows).db, get: fakeHaga(n2.used, n2.repairs, n2.pages).get, kv: fakeKv().kv }).d, { apply: true })
    expect(r2.body).toMatchObject({ repairs: { waiting: 1, failing: [{ path: '/x-screen.html', nights: 1, why: 'answered 301' }] } })
  })

  it('⛔ a split waits whole: part 1 is rewritten only once its new parts are listed (a refused gate leaves it as it was)', async () => {
    const gens = ['X', '11', '12', '13', '14', '15']
    const many: [string, string, string, number][] = Array.from({ length: 60 }, (_, i) => [`/m${i}.html`, `iPhone ${gens[i % 6]} OEM screen replacement, variant ${String(i).padStart(2, '0')}, True Tone kept and tested`, `Thay màn hình iPhone ${gens[i % 6]} (OEM), phương án ${i}, giữ True Tone`, 1_000_000 + i * 10_000])
    const setup = () => {
      const n = night()
      const group = { ...usedRow('grp', 1), ...groupRow(listOf(), cacheOf()), id: 'id-grp', sellerId: 'seller-haga', subcategorySlug: 'repair' } as FakeRow
      n.rows.push(group)
      n.repairs = many.map(([p, , vi, price]) => [p, vi, price])
      Object.assign(n.pages, ...many.map(([p, en, vi, price]) => svcPageHtml(p, vi, en, price)))
      const kv = fakeKv({ [HAGA_SYNC_KV.services]: { ...cacheOf(many), listed: many.length }, [HAGA_SYNC_KV.tables]: recordFor(group) })
      return { n, group, kv }
    }
    const refused = setup()
    const before = { ...refused.group }
    const { db, rows } = fakeDb(refused.n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(refused.n.used, refused.n.repairs, refused.n.pages).get, kv: refused.kv.kv, publishDecision: async () => ({ ok: false, code: 'identity_required' }) }).d, { apply: true })
    const g = rows.find((x) => x.id === 'id-grp')!
    expect([g.price, g.title, g.description, g.descriptionVi]).toEqual([before.price, before.title, before.description, before.descriptionVi])
    expect(rows.some((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}service-iphone-screen-2`)).toBe(false)
    expect(r.body).toMatchObject({ groups: { writesWaiting: [{ externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-screen`, why: 'waits until its new part(s) are listed: one could not be listed', red: true }] } })
    expect(r.status).toBe(500)
    // A part whose cover photo does not pass: part 1 waits too, and the night is red until it is listed.
    const photo = setup()
    const run3 = fakeDb(photo.n.rows)
    const r3 = await runHagaSync(deps({ db: run3.db, get: fakeHaga(photo.n.used, photo.n.repairs, photo.n.pages).get, kv: photo.kv.kv, photoVerdict: async () => 'tooSmall' }).d, { apply: true })
    expect(r3.status).toBe(500)
    expect(r3.body).toMatchObject({ ok: false, red: 'a split repair table waits: a new part of it could not be listed' })
    expect(run3.rows.find((x) => x.id === 'id-grp')!.description).toBe(before.description)
    // Over the night's budget for repair listings: waits, not red (tried again the next night).
    const capped = setup()
    const run4 = fakeDb(capped.n.rows)
    const cap = HAGA_SYNC.createCap
    Object.assign(HAGA_SYNC, { createCap: 0 })
    try {
      const r4 = await runHagaSync(deps({ db: run4.db, get: fakeHaga(capped.n.used, capped.n.repairs, capped.n.pages).get, kv: capped.kv.kv }).d, { apply: true })
      expect(r4.body).toMatchObject({ groups: { writesWaiting: [{ why: 'waits until its new part(s) are listed (deferred to the next night)', red: false }] } })
      expect((r4.body as { red?: string }).red).toBeUndefined()
    } finally { Object.assign(HAGA_SYNC, { createCap: cap }) }
    // The gate allows: the new parts are listed, then part 1 takes its share — every price on exactly one listing.
    const allowed = setup()
    const run2 = fakeDb(allowed.n.rows)
    const r2 = await runHagaSync(deps({ db: run2.db, get: fakeHaga(allowed.n.used, allowed.n.repairs, allowed.n.pages).get, kv: allowed.kv.kv }).d, { apply: true })
    expect(r2.body).toMatchObject({ groups: { writesWaiting: [] } })
    const parts = run2.rows.filter((x) => String(x.externalId).startsWith(`${HAGA_EXTERNAL_PREFIX}service-iphone-screen`))
    expect(parts.length).toBeGreaterThanOrEqual(2)
    expect(parts.find((x) => x.id === 'id-grp')!.title).toMatch(/\(iPhone X – /)
    for (const [, en] of many) expect(parts.filter((x) => x.description.includes(`- ${en}:`)).length).toBe(1)
  })

  it('⛔ tables that wait with no progress are reported each night, and the night turns red on the third', async () => {
    const n = night()
    for (const [p] of SCREENS) n.pages[p] = 503
    const run = async (stall: SvcCache['stall']) => {
      const k = fakeKv({ [HAGA_SYNC_KV.services]: { ...emptySvcCache(), listed: 4, stall } })
      return runHagaSync(deps({ db: fakeDb(night().rows).db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true })
    }
    const second = await run({ nights: 1, waiting: 4 })
    expect(second.status).toBe(200)
    expect(second.body).toMatchObject({ repairs: { stalledNights: 2, stalled: expect.stringMatching(/waited 2 night/) } })
    const third = await run({ nights: 2, waiting: 4 })
    expect(third.status).toBe(500)
    expect(third.body).toMatchObject({ ok: false, red: expect.stringMatching(/waited 3 night\(s\) with no progress \(4 repair pages unread\)/) })
    // The rest of the night still ran: the sale and the price are written.
    expect(third.body).toMatchObject({ totals: { sold: 1, priced: 1 } })
  })

  it.each([
    ['an incomplete list walk', (n: ReturnType<typeof night>) => ({ ...n, used: [] })],
    ['more live devices missing than a night may sell', (n: ReturnType<typeof night>) => ({ ...n, used: n.used.slice(0, 15) })],
  ])('⛔ %s turns the night red and writes NOTHING', async (_, tamper) => {
    const n = tamper(night())
    const { db, writes, raw } = fakeDb(n.rows)
    const k = fakeKv()
    const { d, calls } = deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv })
    const r = await runHagaSync(d, { apply: true })
    expect(r.status).toBe(502)
    expect(r.body).toMatchObject({ ok: false, wrote: 0 })
    expect([writes.length, raw.length, calls.uploads, calls.queued.length, calls.revalidated.length]).toEqual([0, 0, 0, 0, 0])
    expect(k.sets).toEqual([HAGA_SYNC_KV.lock]) // the lock only — and released
    expect(k.store.has(HAGA_SYNC_KV.lock)).toBe(false)
  })

  it('⛔ the identity gate refuses: nothing created, nothing revived, the rest done, the unit fails', async () => {
    const n = night()
    n.rows.push({ ...usedRow('back', 10_000_000, { status: 'sold' }), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' })
    n.used.push(['/back.html', 'back', 11_000_000])
    const { db, rows } = fakeDb(n.rows)
    const { d, calls } = deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.sold]: ['id-back'] }).kv, publishDecision: async () => ({ ok: false, code: 'identity_required' }) })
    const r = await runHagaSync(d, { apply: true })
    expect(r.status).toBe(500)
    expect(r.body).toMatchObject({ gateRefused: 'identity_required', totals: { created: 0, revived: 0, sold: 1, priced: 1 } })
    expect(rows.find((x) => x.id === 'id-back')!.status).toBe('sold')
    expect(calls.uploads).toBe(0)
  })

  it('a device this job sold and HAGA lists again comes back at its new price, its line moved with it', async () => {
    const n = night()
    const back = { ...usedRow('back', 10_000_000, { status: 'sold' }), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' }
    n.rows.push(back)
    n.used.push(['/back.html', 'back', 11_000_000])
    const { db, rows } = fakeDb(n.rows)
    const k = fakeKv({ [HAGA_SYNC_KV.sold]: ['id-back', 'id-other'] })
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true })
    expect(r.body).toMatchObject({ totals: { revived: 1 } })
    expect(rows.find((x) => x.id === 'id-back')).toMatchObject({ status: 'active', price: 11_000_000 })
    expect(rows.find((x) => x.id === 'id-back')!.description).toContain('11,000,000 đ, as HAGA publishes it (read 17 December 2026)')
    // Out of the record once it is back; tonight's sale in.
    expect(k.store.get(HAGA_SYNC_KV.sold)).toEqual(['id-other', 'id-l28'])
  })

  it('a fault after the sales still leaves the record of what this job sold', async () => {
    const n = night()
    const { db, rows } = fakeDb(n.rows)
    db.brand.findMany = async () => { throw new Error('connection lost') }
    const k = fakeKv()
    await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true }).catch(() => {})
    expect(rows.find((x) => x.id === 'id-l28')!.status).toBe('sold')
    expect(k.store.get(HAGA_SYNC_KV.sold)).toEqual(['id-l28'])
  })

  it('⛔ a sold row this job did not sell is never revived (a person\'s sale has no soldAt either), nor one at a price that moved by half', async () => {
    const n = night()
    for (const [slug, to] of [['person', 10_500_000], ['typo', 4_000_000]] as const) {
      n.rows.push({ ...usedRow(slug, 10_000_000, { status: 'sold' }), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' })
      n.used.push([`/${slug}.html`, slug, to])
    }
    const { db, rows } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.sold]: ['id-typo'] }).kv }).d, { apply: true })
    expect(r.body).toMatchObject({ totals: { revived: 0 } })
    expect(rows.filter((x) => ['id-person', 'id-typo'].includes(x.id)).map((x) => x.status)).toEqual(['sold', 'sold'])
    expect((r.body as { used: { relistedHeld: unknown[] } }).used.relistedHeld).toEqual([
      { externalId: `${HAGA_EXTERNAL_PREFIX}person`, from: 10_000_000, to: 10_500_000, why: 'not sold by this job' },
      { externalId: `${HAGA_EXTERNAL_PREFIX}typo`, from: 10_000_000, to: 4_000_000, why: 'the price moved by more than half' },
    ])
  })

  it('a write that matches nothing (the row changed after it was read) is journaled as not applied', async () => {
    const n = night()
    const { db, rows } = fakeDb(n.rows)
    // Read as live; hidden by a person before the write.
    const findMany = db.listing.findMany
    db.listing.findMany = async (a) => { const out = await findMany(a); rows.find((x) => x.id === 'id-l28')!.status = 'hidden'; return out }
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv().kv }).d, { apply: true })
    const j = (r.body as { journal: { op: string; applied?: boolean }[] }).journal.find((x) => x.op === 'sold')
    expect(j).toMatchObject({ applied: false })
    expect(rows.find((x) => x.id === 'id-l28')!.status).toBe('hidden')
    expect(r.body).toMatchObject({ totals: { sold: 0 } })
  })

  it('an iMac HAGA files under "MacBook & iMac" is created — it is on the used list; a page with no English twin is refused unread', async () => {
    const n = night()
    n.used = n.used.filter(([p]) => p !== '/fresh.html')
    n.used.push(['/imac.html', 'iMac M4 cũ', 39_700_000], ['/no-en.html', 'MacBook Pro M5 Pro cũ', 78_970_000])
    n.repairs.push(['@evil.example/x', 'not a path', 500_000])
    n.pages['/imac.html'] = productHtml({ title: 'iMac M4 24 inch 2024 Cũ Đẹp', price: 39_700_000, crumbs: ['MacBook & iMac', 'iMAC'], intro: 'Máy đẹp.', enUrl: 'https://hagasmartech.com/en/imac.html' })
    n.pages['/en/imac.html'] = productHtml({ title: 'iMac M4 24-inch 2024 Pre-Owned Like New', price: 39_700_000, crumbs: ['MacBook & iMac', 'iMAC'], intro: 'Like new.' })
    // HAGA has not translated this one yet: its English link is the English home page.
    n.pages['/no-en.html'] = productHtml({ title: 'MacBook Pro M5 Pro 16 inch 2026 Cũ Đẹp', price: 78_970_000, crumbs: ['Sản phẩm cũ', 'Pre-owned MacBook'], intro: 'Máy đẹp.', enUrl: 'https://hagasmartech.com/en/' })
    const { db, rows } = fakeDb(n.rows)
    const haga = fakeHaga(n.used, n.repairs, n.pages)
    const r = await runHagaSync(deps({ db, get: haga.get, kv: fakeKv().kv }).d, { apply: true })
    expect(rows.find((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}imac`)).toMatchObject({ status: 'active', subcategorySlug: 'laptops-pcs', condition: 'used', price: 39_700_000 })
    expect((r.body as { used: { refusedNew: { path: string; why: string }[] } }).used.refusedNew).toEqual([{ path: '/no-en.html', why: 'missingPage: the Vietnamese or English page did not parse' }])
    expect(haga.hits).not.toContain('GET /en/')
    // A repair "path" that is not one is never fetched, and does not keep the tables waiting.
    expect(haga.hits.some((h) => h.includes('evil'))).toBe(false)
    expect(r.body).toMatchObject({ read: { repairsUnreadable: 1 }, repairs: { waiting: 0 } })
  })

  it('creates at most the night\'s cap, repair listings first; the rest wait for the next night', async () => {
    const n = night()
    const extra = Array.from({ length: HAGA_SYNC.createCap + 3 }, (_, i) => `n${i}`)
    for (const s of extra) {
      n.used.push([`/${s}.html`, s, 8_000_000])
      n.pages[`/${s}.html`] = usedPage(s, 8_000_000)
      n.pages[`/en/${s}.html`] = usedPageEn(s, 8_000_000)
    }
    const { db, writes } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv().kv }).d, { apply: true })
    const made = writes.filter((w) => w.op === 'create') as unknown as { data: { externalId: string } }[]
    expect(made).toHaveLength(HAGA_SYNC.createCap)
    // The repair group first, then the devices up to the cap.
    expect(made[0].data.externalId).toBe(`${HAGA_EXTERNAL_PREFIX}service-iphone-screen`)
    expect((r.body as { totals: { newDeferred: number } }).totals.newDeferred).toBe(extra.length + 1 + 1 - HAGA_SYNC.createCap)
  })

  it('a dry run reads everything and writes nothing — no row, no upload, no lock, no record', async () => {
    const n = night()
    const { db, writes, raw } = fakeDb(n.rows)
    const k = fakeKv()
    const { d, calls } = deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv })
    const r = await runHagaSync(d, { apply: false })
    expect(r.status).toBe(200)
    expect([writes.length, raw.length, calls.uploads, k.sets.length, calls.gate >= 0]).toEqual([0, 0, 0, 0, true])
    expect(r.body).toMatchObject({ apply: false, used: { wouldSell: [`${HAGA_EXTERNAL_PREFIX}l28`], wouldCreate: [expect.objectContaining({ externalId: `${HAGA_EXTERNAL_PREFIX}fresh` }), expect.objectContaining({ externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-screen` })] } })
  })

  it('a second run while one holds the lock does nothing', async () => {
    const n = night()
    const { db, writes } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.lock]: 'busy' }).kv }).d, { apply: true })
    expect(r.body).toMatchObject({ skipped: 'another run holds the lock' })
    expect(writes).toHaveLength(0)
  })
})
