import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HAGA_IMPORT_TEXT } from './haga-import-baseline'
import { HAGA, HAGA_EXTERNAL_PREFIX, SERVICE_GROUPS, mapHagaServiceGroup, mapHagaUsed, type HagaPage, type HagaRead, type HagaRecord } from './haga-partner'
import { parseHagaPage, type HagaListItem } from './haga-read'
import {
  HAGA_SYNC, HAGA_SYNC_KV, emptySvcCache, goneVerdict, hagaUrl, planGroups, planUsed, readOf, retireCap, runHagaSync, serviceEntry, serviceRecord,
  servicesToRead, swapUsedPrice, textSha, uneditedText, usedExternalId, usedRefusal, type HagaRow, type HagaSyncDb, type HagaSyncDeps,
  type SvcCache, type SvcPage,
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
const keptFor = (...rows: HagaRow[]) => Object.fromEntries(rows.map((r) => [r.id, textSha(r)]))

describe('the unedited rule — the text moves only while it is exactly what eno wrote', () => {
  it('the import\'s record: every row it wrote, and the iPhone 13 rebuilt from its two saved pages hashes to it', () => {
    expect(Object.keys(HAGA_IMPORT_TEXT)).toHaveLength(81)
    for (const g of SERVICE_GROUPS) expect(HAGA_IMPORT_TEXT[`service-${g.key}`]).toMatch(/^[0-9a-f]{24}$/)
    const record: HagaRecord = {
      slug: 'iphone-13-128gb-cu-dep.html', url: `${HAGA.site}/iphone-13-128gb-cu-dep.html`, kind: 'used', listName: 'iPhone 13 128GB Cũ Đẹp', listPrices: [11_700_000],
      vi: parseHagaPage(fixture('page-used-vi-2026-11-25.html')), en: parseHagaPage(fixture('page-used-en-2026-11-25.html')),
    }
    const m = mapHagaUsed(record)
    if (!m.ok) throw new Error(m.reason)
    const row: HagaRow = { id: 'x', externalId: m.plan.row.externalId, status: 'active', price: m.plan.row.price, title: m.plan.row.title, titleVi: m.plan.row.titleVi, description: m.plan.row.description, descriptionVi: m.plan.row.descriptionVi, soldChannel: null, soldAt: null }
    expect(textSha(row)).toBe(HAGA_IMPORT_TEXT['iphone-13-128gb-cu-dep'])
    expect(uneditedText(row, {})).toBe(true)
    expect(uneditedText({ ...row, description: `${row.description} ` }, {})).toBe(false)
    // Once the job has written a row, its own record is the one that counts — the import's no longer vouches for it.
    expect(uneditedText(row, { x: 'something-else' })).toBe(false)
    expect(uneditedText(row, { x: textSha(row) })).toBe(true)
  })
  it('a row nobody wrote a record for is never "unedited"', () => {
    const row = usedRow('latitude-7440', 20_000_000)
    expect(uneditedText(row, {})).toBe(false)
    expect(uneditedText(row, keptFor(row))).toBe(true)
  })
  it('moves only the dated price line: the swapped text IS the builder\'s text at the new price and day', () => {
    const row = usedRow('latitude-7440', 20_000_000)
    expect(readOf(row, 'used')).toEqual(HAGA.read)
    const out = swapUsedPrice(row, 18_500_000, DEC17)
    const want = usedRow('latitude-7440', 18_500_000, {}, DEC17)
    expect(out).toEqual({ description: want.description, descriptionVi: want.descriptionVi })
    // A text whose price line is not the row's own price is not the builder's: refused, never guessed.
    expect(swapUsedPrice({ ...row, price: 19_000_000 }, 18_500_000, DEC17)).toEqual({ why: 'the en price line is not the row\'s price, once' })
    expect(swapUsedPrice({ ...row, description: 'Rewritten by an admin.' }, 18_500_000, DEC17)).toEqual({ why: 'no dated price line' })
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
  it('unchanged: the table rebuilt on the row\'s own day reads as the row does — no new day printed for nothing', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const plan = planGroups([row], listOf(), cache, DEC17, keptFor(row))
    expect('actions' in plan && plan.actions.find((a) => a.key === 'iphone-screen')).toMatchObject({ act: 'same' })
  })
  it('a price moved: the whole table is rewritten with the night\'s day — while the text is eno\'s own', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    const plan = planGroups([row], moved, cache, DEC17, keptFor(row))
    const a = 'actions' in plan ? plan.actions.find((x) => x.key === 'iphone-screen') : null
    if (a?.act !== 'write') throw new Error(`expected a write, got ${a?.act}`)
    expect(a.plan.row.price).toBe(850_000)
    expect(a.plan.row.description).toContain('850,000 đ')
    expect(a.plan.row.description).toContain('(read 17 December 2026)')
    expect(a.plan.row.descriptionVi).toContain('(cập nhật 17/12/2026)')
  })
  it('⛔ an edited table is never rewritten: the lowest price alone moves, or it is held', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const moved = listOf(SCREENS, (i) => (i === 0 ? 850_000 : SCREENS[i][3]))
    const edited = planGroups([row], moved, cache, DEC17, { grp: 'not-what-eno-wrote' })
    expect('actions' in edited && edited.actions[0]).toMatchObject({ act: 'priceOnly', to: 850_000 })
    const pricier = listOf(SCREENS, (i) => (i === 3 ? 2_000_000 : SCREENS[i][3]))
    const held = planGroups([row], pricier, cache, DEC17, { grp: 'not-what-eno-wrote' })
    expect('actions' in held && held.actions[0]).toMatchObject({ act: 'hold', why: expect.stringMatching(/edited/) })
  })
  it('held, never sold: a table that would lose more than half its lines, a group HAGA lists nothing for, a hidden listing', () => {
    const cache = cacheOf()
    const row = groupRow(listOf(), cache)
    const one = planGroups([row], listOf(SCREENS.slice(0, 1)), cache, DEC17, keptFor(row))
    expect('actions' in one && one.actions[0]).toMatchObject({ act: 'hold', why: 'the table would shrink from 4 to 1 lines' })
    const housing = { ...row, id: 'h', externalId: `${HAGA_EXTERNAL_PREFIX}service-iphone-housing` }
    const none = planGroups([row, housing], listOf(), cache, DEC17, keptFor(row))
    expect('actions' in none && none.actions.find((a) => a.key === 'iphone-housing')).toMatchObject({ act: 'hold', why: 'HAGA lists no repair for it tonight' })
    const hidden = planGroups([{ ...row, status: 'hidden' }], listOf(), cache, DEC17, keptFor(row))
    expect('actions' in hidden && hidden.actions[0]).toMatchObject({ act: 'hold', why: 'the listing is hidden' })
  })
  it('a group with repairs and no listing yet is created (dated tonight)', () => {
    const plan = planGroups([], listOf(), cacheOf(), DEC17, {})
    const a = 'actions' in plan ? plan.actions.find((x) => x.key === 'iphone-screen') : null
    expect(a).toMatchObject({ act: 'create', lines: 4 })
    expect(a?.act === 'create' && a.plan.row.description).toContain('(read 17 December 2026)')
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
  const kept = keptFor(...rows)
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
  return { rows, kept, used, repairs, pages }
}

describe('runHagaSync — one night', () => {
  it('sells the confirmed, keeps the unconfirmed, moves a price with its line, creates the new device and the new group, journals all', async () => {
    const n = night()
    const { db, writes, raw, rows } = fakeDb(n.rows)
    const haga = fakeHaga(n.used, n.repairs, n.pages)
    const k = fakeKv({ [HAGA_SYNC_KV.text]: n.kept })
    const { d, calls } = deps({ db, get: haga.get, kv: k.kv })
    const r = await runHagaSync(d, { apply: true })
    expect(r.status).toBe(200)
    const body = r.body as { totals: Record<string, number>; used: { goneUnconfirmed: unknown[] }; journal: { op: string; externalId: string; applied?: boolean }[] }
    expect(body.totals).toMatchObject({ sold: 1, priced: 1, priceOnly: 0, created: 2, groupsWritten: 0, servicesRead: 4, servicesWaiting: 0 })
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
    expect(calls.queued).toEqual([fresh.id, group.id])
    expect(raw.filter((q) => q.includes('PartnerPurchaseLink'))).toHaveLength(2)
    expect(calls.gate).toBe(1)
    // The records the next night reads: what this night wrote, and the four repair pages.
    const kept = k.store.get(HAGA_SYNC_KV.text) as Record<string, string>
    expect(kept['id-l1']).toBe(textSha(l1))
    expect(kept[fresh.id]).toBe(textSha(fresh))
    expect(Object.keys((k.store.get(HAGA_SYNC_KV.services) as SvcCache).items)).toHaveLength(4)
    expect(body.journal.map((j) => j.op)).toEqual(['sold', 'price', 'create', 'create'])
    expect(body.journal.every((j) => (j as { applied?: boolean }).applied === true)).toBe(true)
    expect(k.store.get(HAGA_SYNC_KV.sold)).toEqual(['id-l28'])
    expect(calls.revalidated).toEqual(expect.arrayContaining(['id-l28', 'id-l1', fresh.id, group.id]))
    expect(k.store.has(HAGA_SYNC_KV.lock)).toBe(false)
    expect(writes.filter((w) => w.op === 'create')).toHaveLength(2)
  })

  it('⛔ an admin\'s text is never overwritten: the price alone moves, and the row is reported', async () => {
    const n = night()
    const { db, rows } = fakeDb(n.rows)
    const k = fakeKv({ [HAGA_SYNC_KV.text]: { ...n.kept, 'id-l1': 'an admin edited it' } })
    const before = rows.find((x) => x.id === 'id-l1')!.description
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true })
    const l1 = rows.find((x) => x.id === 'id-l1')!
    expect([l1.price, l1.description]).toEqual([9_500_000, before])
    expect((r.body as { used: { priceOnly: unknown[] } }).used.priceOnly).toEqual([{ externalId: `${HAGA_EXTERNAL_PREFIX}l1`, why: 'edited since eno wrote it' }])
  })

  it.each([
    ['an incomplete list walk', (n: ReturnType<typeof night>) => ({ ...n, used: [] })],
    ['more live devices missing than a night may sell', (n: ReturnType<typeof night>) => ({ ...n, used: n.used.slice(0, 15) })],
  ])('⛔ %s turns the night red and writes NOTHING', async (_, tamper) => {
    const n = tamper(night())
    const { db, writes, raw } = fakeDb(n.rows)
    const k = fakeKv({ [HAGA_SYNC_KV.text]: n.kept })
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
    const { d, calls } = deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.text]: n.kept, [HAGA_SYNC_KV.sold]: ['id-back'] }).kv, publishDecision: async () => ({ ok: false, code: 'identity_required' }) })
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
    const k = fakeKv({ [HAGA_SYNC_KV.text]: { ...n.kept, ...keptFor(back) }, [HAGA_SYNC_KV.sold]: ['id-back', 'id-other'] })
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: k.kv }).d, { apply: true })
    expect(r.body).toMatchObject({ totals: { revived: 1 } })
    expect(rows.find((x) => x.id === 'id-back')).toMatchObject({ status: 'active', price: 11_000_000 })
    expect(rows.find((x) => x.id === 'id-back')!.description).toContain('11,000,000 đ, as HAGA publishes it (read 17 December 2026)')
    // Out of the record once it is back; tonight's sale in.
    expect(k.store.get(HAGA_SYNC_KV.sold)).toEqual(['id-other', 'id-l28'])
  })

  it('⛔ a sold row this job did not sell is never revived (a person\'s sale has no soldAt either), nor one at a price that moved by half', async () => {
    const n = night()
    for (const [slug, to] of [['person', 10_500_000], ['typo', 4_000_000]] as const) {
      n.rows.push({ ...usedRow(slug, 10_000_000, { status: 'sold' }), subcategorySlug: 'laptops-pcs', sellerId: 'seller-haga' })
      n.used.push([`/${slug}.html`, slug, to])
    }
    const { db, rows } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.text]: n.kept, [HAGA_SYNC_KV.sold]: ['id-typo'] }).kv }).d, { apply: true })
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
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.text]: n.kept }).kv }).d, { apply: true })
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
    const r = await runHagaSync(deps({ db, get: haga.get, kv: fakeKv({ [HAGA_SYNC_KV.text]: n.kept }).kv }).d, { apply: true })
    expect(rows.find((x) => x.externalId === `${HAGA_EXTERNAL_PREFIX}imac`)).toMatchObject({ status: 'active', subcategorySlug: 'laptops-pcs', condition: 'used', price: 39_700_000 })
    expect((r.body as { used: { refusedNew: { path: string; why: string }[] } }).used.refusedNew).toEqual([{ path: '/no-en.html', why: 'missingPage: the Vietnamese or English page did not parse' }])
    expect(haga.hits).not.toContain('GET /en/')
    // A repair "path" that is not one is never fetched, and does not keep the tables waiting.
    expect(haga.hits.some((h) => h.includes('evil'))).toBe(false)
    expect(r.body).toMatchObject({ read: { repairsUnreadable: 1 }, totals: { servicesWaiting: 0 } })
  })

  it('creates at most the night\'s cap; the rest wait for the next night', async () => {
    const n = night()
    const extra = Array.from({ length: HAGA_SYNC.createCap + 3 }, (_, i) => `n${i}`)
    for (const s of extra) {
      n.used.push([`/${s}.html`, s, 8_000_000])
      n.pages[`/${s}.html`] = usedPage(s, 8_000_000)
      n.pages[`/en/${s}.html`] = usedPageEn(s, 8_000_000)
    }
    const { db, writes } = fakeDb(n.rows)
    const r = await runHagaSync(deps({ db, get: fakeHaga(n.used, n.repairs, n.pages).get, kv: fakeKv({ [HAGA_SYNC_KV.text]: n.kept }).kv }).d, { apply: true })
    expect(writes.filter((w) => w.op === 'create')).toHaveLength(HAGA_SYNC.createCap)
    expect((r.body as { totals: { newDeferred: number } }).totals.newDeferred).toBe(extra.length + 1 - HAGA_SYNC.createCap + 1)
  })

  it('a dry run reads everything and writes nothing — no row, no upload, no lock, no record', async () => {
    const n = night()
    const { db, writes, raw } = fakeDb(n.rows)
    const k = fakeKv({ [HAGA_SYNC_KV.text]: n.kept })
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
