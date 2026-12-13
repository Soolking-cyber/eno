import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  HH_ORIGIN, SD_ORIGIN, hoangHaDesc, hoangHaNextPage, isHoangHaListing, isHoangHaModelGone, isNewGoodsTitle,
  parseHoangHaCategoryLinks, parseHoangHaGallery, parseHoangHaModelLinks, parseHoangHaUnitIds, parseHoangHaUnits,
  parseShopDunkModel, parseShopDunkShelf, readHoangHaUsed, readShopDunkUsed, shopDunkModelUrl, shopDunkShelfUrl, type CrawlOpts,
} from './accesstrade-crawl'
import { UA } from './partner-fetch'

const fixture = (name: string) => readFileSync(join(__dirname, '__fixtures__/accesstrade-crawl', name), 'utf8')
const HH = {
  index: fixture('hh-index.html'), cat: fixture('hh-cat.html'), model: fixture('hh-model.html'),
  empty: fixture('hh-model-empty.html'), unit: fixture('hh-unit.html'),
}
/** The data of three real pages (2026-12-13): the shelf, a model with a unit filed under the wrong storage, and one in two grades. */
const SD = { shelf: fixture('sd-shelf.html'), m5872: fixture('sd-model-5872.html'), m3815: fixture('sd-model-3815.html') }

afterEach(() => { vi.restoreAllMocks() })

// ── A fake site: each URL answers with its replies in turn, the last one repeating ────────────────────

type Reply = string | number | Error | { status: number; location?: string }
function fakeSite(routes: Record<string, Reply | Reply[]>, onCall?: (n: number) => void) {
  const calls: { url: string; init?: RequestInit }[] = []
  const queues = new Map(Object.entries(routes).map(([url, r]) => [url, Array.isArray(r) ? [...r] : [r]]))
  const fetchImpl = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input)
    calls.push({ url, init })
    onCall?.(calls.length)
    const q = queues.get(url)
    if (!q) return new Response('not in the fake site', { status: 404 })
    const r = q.length > 1 ? q.shift()! : q[0]
    if (r instanceof Error) throw r
    if (typeof r === 'number') return new Response('', { status: r })
    if (typeof r === 'string') return new Response(r, { status: 200, headers: { 'content-type': 'text/html; charset=utf-8' } })
    return new Response('', { status: r.status, headers: r.location ? { location: r.location } : {} })
  }) as typeof fetch
  const sleeps: number[] = []
  const opts = (over: Partial<CrawlOpts> = {}): CrawlOpts => ({
    deadline: Date.now() + 3_600_000, fetchImpl, delayMs: 7, sleep: async (ms) => { sleeps.push(ms) }, ...over,
  })
  return { calls, sleeps, opts, urls: () => calls.map((c) => c.url) }
}

const vnd = (n: number) => String(n).replace(/\B(?=(\d{3})+(?!\d))/g, '.')

// ── Hoàng Hà builders (a real card as the template) ───────────────────────────────────────────────────

const CARD = /<article[\s\S]*?<\/article>/.exec(HH.model)![0]
const hhUnitUrl = (id: string) => `${HH_ORIGIN}/kho-san-pham-cu/dien-thoai-di-dong-sumo-4g-t2-den-black-t2blk-may-cu-p${id}`
function hhCard(id: string, o: { name?: string; price?: number | null } = {}) {
  let html = CARD.replace(/69333/g, id)
  if (o.name) html = html.replace(/(<h3[\s\S]*?<a\b[^>]*>)[\s\S]*?(<\/a>)/, `$1${o.name}$2`)
  if (o.price === null) html = html.replace('380.000&#x111;', 'Liên hệ')
  else if (o.price) html = html.replace('380.000&#x111;', `${vnd(o.price)}&#x111;`)
  return html
}
const pager = (next?: number) => `<div data-category-pager>${next ? `<button type="button" data-category-more data-next-page="${next}">Xem thêm</button>` : ''}</div>`
const hhModelPage = (cards: string[], next?: number) =>
  `<div class="grid" data-category-products>${cards.join('\n')}</div>${cards.length ? '' : '<div data-category-empty></div>'}${pager(next)}`
const hhCatPage = (models: string[], next?: number) =>
  `<div class="grid" data-category-products>${models.map((m, i) => `<article data-category-product data-product-id="${i}"><a href="${m}">x</a></article>`).join('')}</div>${pager(next)}`
const hhIndex = (cats: string[]) => `<nav>${cats.map((c) => `<a href="${c}">c</a>`).join('')}</nav>`

const A = '/kho-san-pham-cu/a'
const B = '/kho-san-pham-cu/b'
const M1 = '/kho-san-pham-cu/dien-thoai/m1'
const M2 = '/kho-san-pham-cu/dien-thoai-di-dong/m2'
const M3 = '/kho-san-pham-cu/dien-thoai/m3'
/** Two categories sharing a model, a unit on two models, a paginated model, an empty model: 12 pages. */
const hhRoutes = (): Record<string, Reply | Reply[]> => ({
  [`${HH_ORIGIN}/kho-san-pham-cu`]: hhIndex([A, B]),
  [HH_ORIGIN + A]: hhCatPage([M1, M2], 2),
  [`${HH_ORIGIN}${A}?p=2`]: hhCatPage([M2, M3]),
  [`${HH_ORIGIN}${A}?p=3`]: hhCatPage([M3]),
  [HH_ORIGIN + B]: hhCatPage([M1]),
  [`${HH_ORIGIN}${B}?p=2`]: hhCatPage([M1]),
  [HH_ORIGIN + M1]: hhModelPage([hhCard('1', { price: 1_500_000 }), hhCard('2', { price: 2_000_000 })], 2),
  [`${HH_ORIGIN}${M1}?p=2`]: hhModelPage([hhCard('3')]),
  [`${HH_ORIGIN}${M1}?p=3`]: hhModelPage([]),
  [HH_ORIGIN + M2]: hhModelPage([hhCard('2', { price: 999_000 }), hhCard('4')]),
  [`${HH_ORIGIN}${M2}?p=2`]: hhModelPage([hhCard('2', { price: 999_000 }), hhCard('4')]),
  [HH_ORIGIN + M3]: hhModelPage([]),
})

// ── ShopDunk builders ─────────────────────────────────────────────────────────────────────────────────

/** A page carrying `data` the way Next.js streams it, cut in two mid-string. */
const sdPage = (data: string) => {
  const mid = Math.floor(data.length / 2)
  return `<html><body>${[data.slice(0, mid), data.slice(mid)].map((d) => `<script>self.__next_f.push([1,${JSON.stringify(d).replace(/</g, '\\u003c')}])</script>`).join('')}</body></html>`
}
const sdShelf = (models: [id: number, units: number][], o: { page?: number; pages?: number; totalModels?: number; totalUnits?: number } = {}) => sdPage(`35:["$","$L37",null,{"list":${JSON.stringify({
  TotalModels: o.totalModels ?? models.length, TotalUnits: o.totalUnits ?? models.reduce((n, [, u]) => n + u, 0), PageIndex: (o.page ?? 1) - 1, PageSize: 24, TotalPages: o.pages ?? 1,
  Items: models.map(([ProductId, UnitCount]) => ({ ProductId, Name: `Model ${ProductId}`, UnitCount })),
})}}]`)
type SdUnit = { grade: number; price: number | null; code?: string; held?: boolean }
const sdModel = (id: number, units: SdUnit[], o: { name?: string; capacity?: string | null; soldOut?: Record<number, boolean>; grades?: number[] } = {}) => sdPage(`2c:["$","$L34",null,{"model":${JSON.stringify({
  ProductId: id, Name: o.name ?? `Model ${id}`, Capacity: o.capacity ?? null, PictureUrl: null, UnitCount: units.length,
  Grades: (o.grades ?? [1, 3]).map((Id) => ({ Id, Name: Id === 1 ? 'Trôi bảo hành' : 'Cũ đẹp 99%', SoldOut: o.soldOut?.[Id] ?? !units.some((u) => u.grade === Id) })),
  Units: units.map((u, n) => ({ Id: n + 1, Sku: u.code ?? 'X', Color: 'Black', GradeId: u.grade, Price: u.price, ThumbnailUrl: null, Hold: { IsHeld: !!u.held } })),
})},"unit":null}]`)

// ═════════════════════════════════════════════════════════════════════════════════════════════════════

describe('isNewGoodsTitle', () => {
  it.each([
    'iPhone 15 | 128GB | Nguyên Seal', 'iPhone 16 New Seal', 'iPad Air M2 chưa kích hoạt', 'AirPods 4 Mới 100%', 'Watch S10 mới 100 %',
    'iPhone 15 Nguyên seal', // decomposed, the way ShopDunk writes titles
    'iPhone 15 Brand New', 'iPhone 15 brand-new', 'iPhone 15 Sealed', 'iPhone 15 Hàng mới', 'Máy mới chính hãng', 'Fullbox mới',
    'New iPhone 15 128GB', 'iPhone 15 unopened',
  ])('skips %s', (t) => { expect(isNewGoodsTitle(t)).toBe(true) })
  it.each(['Sumo T2 Mới 99%', 'iPhone 13 Like new', 'Trôi bảo hành', 'iPhone 17 Pro | 256GB | Trôi BH', 'Cũ đẹp 99%', 'Trôi BH',
    'Máy mới 99%', 'Hàng mới về - iPhone 12 cũ',
  ])(
    'keeps %s', (t) => { expect(isNewGoodsTitle(t)).toBe(false) })
})

describe('Hoàng Hà parsers (real pages)', () => {
  it('index → the single-segment category links, not filters, models or unit links', () => {
    const cats = parseHoangHaCategoryLinks(HH.index)
    expect(cats).toHaveLength(30)
    expect(cats[0]).toBe('/kho-san-pham-cu/dien-thoai')
    expect(cats.every((c) => /^\/kho-san-pham-cu\/[a-z0-9-]+$/.test(c))).toBe(true)
    expect(HH.index).toContain('href="/kho-san-pham-cu?filters=')
    expect(parseHoangHaCategoryLinks('<a href="/kho-san-pham-cu/may-cu-p69333">u</a><a href="/kho-san-pham-cu/loa">l</a>')).toEqual(['/kho-san-pham-cu/loa'])
  })

  it('category page → model links (two segments, deduped) and its pager', () => {
    expect(parseHoangHaModelLinks(HH.cat)).toEqual([
      '/kho-san-pham-cu/dien-thoai/iphone-16-pro-max-512gb', '/kho-san-pham-cu/dien-thoai/iphone-16-pro-max',
      '/kho-san-pham-cu/dien-thoai/xiaomi-redmi-note-17-pro-5g', '/kho-san-pham-cu/dien-thoai/iphone-17-pro-max',
    ])
    expect(hoangHaNextPage(HH.cat)).toBe(2)
    expect(isHoangHaListing(HH.cat)).toBe(true)
  })

  it('model page → unit cards: id, decoded name, MAIN price not the was-price, badges, warranty, store', () => {
    const units = parseHoangHaUnits(HH.model)
    expect(units.map((u) => u.sku)).toEqual(['69333', '70025', '72331', '77699', '77700', '77701'])
    expect(parseHoangHaUnitIds(HH.model)).toHaveLength(6)
    const u = units[0].unit!
    expect(u).toEqual({
      sku: '69333',
      name: 'Điện thoại di động Sumo 4G T2 đen (Black)_T2BLK - máy cũ',
      price: 380_000, // the struck-through 690.000đ is the was-price
      url: 'https://hoanghamobile.com/kho-san-pham-cu/dien-thoai-di-dong-sumo-4g-t2-den-black-t2blk-may-cu-p69333',
      badges: ['Trôi bảo hành', 'Mới 99%'],
      spec: 'Mặc định · Đen · Đầy đủ hộp phụ kiện đi kèm theo máy ạ',
      warranty: 'Bảo hành đến 17/09/2026',
      store: '101 Kim Mã',
      thumb: 'https://i.hoanghamobile.vn/Uploads/2025/06/17/7bd278ddf28245dc1c93.jpg',
    })
    expect(HH.model).toContain('690.000&#x111;')
    expect(hoangHaDesc(u)).toBe('Trôi bảo hành · Mới 99%\nMặc định · Đen · Đầy đủ hộp phụ kiện đi kèm theo máy ạ\nBảo hành đến 17/09/2026\nCửa hàng: 101 Kim Mã')
    expect(units[2].unit!.warranty).toBe('Còn bảo hành')
    expect(units[1].unit!.badges).toEqual(['Trôi bảo hành', 'Mới 95%'])
    expect(hoangHaNextPage(HH.model)).toBe(2)
  })

  it('a model page past its end is a valid listing with no units and no pager', () => {
    expect(isHoangHaListing(HH.empty)).toBe(true)
    expect(parseHoangHaUnitIds(HH.empty)).toEqual([])
    expect(hoangHaNextPage(HH.empty)).toBeNull()
  })

  it('a card that will not parse keeps its id with unit=null', () => {
    expect(parseHoangHaUnits(hhCard('5', { price: null }))).toEqual([{ sku: '5', unit: null }])
  })

  it('unit page → the unit\'s own photos only (not the promo slider, not related units), bare URLs', () => {
    expect(HH.unit).toContain('iphone-18-cat-082925094.png;p=slider')
    expect(parseHoangHaGallery(HH.unit)).toEqual([
      'https://i.hoanghamobile.vn/Uploads/2025/06/17/7bd278ddf28245dc1c93.jpg',
      'https://i.hoanghamobile.vn/Uploads/2025/06/17/4104b203385c8f02d64d.jpg',
      'https://i.hoanghamobile.vn/Uploads/2025/06/17/e53517369d692a377378.jpg',
      'https://i.hoanghamobile.vn/Uploads/2025/06/17/e9037217f8484f161659.jpg',
    ])
  })

  it('gallery: drops ;p= sizes and _<digits> re-encodes, keeps order, ≤5; the maker\'s photos only without real ones', () => {
    const U = 'https://i.hoanghamobile.vn/Uploads/2026/01/01/'
    const real = ['a.jpg;p=thumb-xs', 'a.jpg;p=zoom', 'b_638610465261235374.jpg;p=zoom', 'b.jpg;p=thumb-sm', 'c.png', 'd.webp', 'e.jpeg', 'f.jpg']
    const page = (r: string[], s: string[]) =>
      `<div data-used-device-gallery-panel="real">${r.map((x) => `<img src="${U}${x}">`).join('')}</div>` +
      `<div data-used-device-gallery-panel="source">${s.map((x) => `<img src="${U}${x}">`).join('')}</div>`
    expect(parseHoangHaGallery(page(real, ['stock.jpg']))).toEqual(
      ['a.jpg', 'b_638610465261235374.jpg', 'c.png', 'd.webp', 'e.jpeg'].map((x) => U + x))
    expect(parseHoangHaGallery(page([], ['stock.jpg;p=zoom']))).toEqual([`${U}stock.jpg`])
    expect(parseHoangHaGallery('<html>no gallery</html>')).toEqual([])
  })
})

describe('ShopDunk parsers (the data of real pages, 2026-12-13)', () => {
  it('shelf → the shop\'s own totals and every model with its unit count', () => {
    expect(parseShopDunkShelf(SD.shelf, 1)).toEqual({
      totalModels: 7, totalUnits: 14, totalPages: 1,
      models: [['5155', 1], ['5879', 2], ['3815', 4], ['4956', 1], ['5872', 3], ['3099', 1], ['5874', 2]].map(([id, units]) => ({ id, units })),
    })
  })

  it('⛔ a shelf that is another page, lacks its data, or has an item we do not understand is null — never an empty shelf', () => {
    expect(parseShopDunkShelf(SD.shelf, 2)).toBeNull() // the shop answers an unknown parameter with page 1
    expect(parseShopDunkShelf('<html><body>Máy lướt</body></html>', 1)).toBeNull()
    expect(parseShopDunkShelf(SD.m5872, 1)).toBeNull()
    expect(parseShopDunkShelf(SD.shelf.replace('\\"ProductId\\":5155', '\\"ProductId\\":null'), 1)).toBeNull()
    expect(parseShopDunkShelf(SD.shelf.slice(0, SD.shelf.lastIndexOf('<script>')), 1)).toBeNull() // cut off mid-data
  })

  it('model → its grades: stock, the cheapest unit\'s price, and the facts a listing states', () => {
    const m = parseShopDunkModel(SD.m3815, '3815')!
    expect(m).toMatchObject({ name: 'AirPods 4', listed: 4 })
    expect(m.grades.map((g) => [g.id, g.name, g.units, g.price])).toEqual([
      ['1', 'Trôi bảo hành', 2, 2_590_000], ['2', 'Cũ đẹp (đủ phụ kiện)', 2, 2_290_000], ['3', 'Cũ đẹp 99%', 0, 0], ['4', 'Cũ đẹp 95%', 0, 0],
    ])
    expect(m.grades[0].desc).toBe('Tình trạng: Đẹp như mới. Máy mới hết bảo hành Apple hoặc kích hoạt sẵn, ngoại hình như mới.\nPhụ kiện: Đầy đủ phụ kiện\nBảo hành: 12 tháng ShopDunk')
    expect(m.grades[0].images).toHaveLength(1) // the model's picture
    expect(parseShopDunkModel(SD.m5872, '5872')!.grades[2].images).toHaveLength(1) // it has none: the photos of its own units
    for (const url of m.grades.flatMap((g) => g.images)) expect(url).toMatch(/^https:\/\/api-production-newpayment\.shopdunkplus\.com\/images\/thumbs\//)
  })

  it('⛔ a 512GB phone the shop filed under its 256GB model is not counted as a 256GB one', () => {
    const m = parseShopDunkModel(SD.m5872, '5872')!
    expect(SD.m5872).toContain('IP15PRM512NT')
    expect(m.listed).toBe(3)
    expect(m.grades.map((g) => [g.id, g.units, g.price, g.unit])).toEqual([['1', 0, 0, undefined], ['2', 0, 0, undefined], ['3', 1, 21_690_000, 7], ['4', 1, 21_190_000, 9]])
  })

  it.each([
    ['alone in its grade: none of this model', 'IP15PRM512NT', '256GB', 0],
    ['1TB filed under 512GB', 'IP17PRM1TSL', '512GB', 0],
    ['a 1TB unit of the 1TB model', 'IP17PRM1TSL', '1TB', 1],
    ['a short iPhone code', 'IP13128BK', '128GB', 1],
    ['a Mac part number that only looks like a storage', 'MW1T3SA/A', '256GB', 1],
    ['a model without a storage', 'IP15PRM512NT', null, 1],
  ])('storage in the stock code — %s', (_, code, capacity, units) => {
    expect(parseShopDunkModel(sdModel(7, [{ grade: 3, price: 5, code }], { capacity }), '7')!.grades[1].units).toBe(units)
  })

  it('⛔ a grade whose flag and units disagree, or with a unit without a price, is UNKNOWN — not sold out', () => {
    const units = (html: string) => parseShopDunkModel(html, '7')!.grades.map((g) => g.units)
    expect(units(sdModel(7, [{ grade: 3, price: 5 }], { soldOut: { 3: true } }))).toEqual([0, null])
    expect(units(sdModel(7, [{ grade: 3, price: 5 }], { soldOut: { 1: false } }))).toEqual([null, 1])
    expect(units(sdModel(7, [{ grade: 3, price: null }, { grade: 3, price: 5 }]))).toEqual([0, null])
  })

  it('a unit on hold is still in stock, but a free one gives the price and the link', () => {
    const grade = (units: SdUnit[]) => parseShopDunkModel(sdModel(7, units), '7')!.grades[1]
    expect(grade([{ grade: 3, price: 5, held: true }])).toMatchObject({ units: 1, price: 5, unit: 1 })
    expect(grade([{ grade: 3, price: 5, held: true }, { grade: 3, price: 9 }, { grade: 3, price: 8 }])).toMatchObject({ units: 3, price: 8, unit: 3 })
  })

  it('⛔ a unit of a grade the page does not describe: the page is not understood', () => {
    expect(parseShopDunkModel(sdModel(7, [{ grade: 1, price: 5 }, { grade: 3, price: 5 }], { grades: [1] }), '7')).toBeNull()
  })

  it('another model\'s page, or a page without the data, is null', () => {
    expect(parseShopDunkModel(SD.m5872, '587')).toBeNull()
    expect(parseShopDunkModel(SD.shelf, '5872')).toBeNull()
    expect(parseShopDunkModel('', '5872')).toBeNull()
  })

  it('the links: the shelf\'s pages and a model\'s page', () => {
    expect([shopDunkShelfUrl(1), shopDunkShelfUrl(2), shopDunkModelUrl('5872'), shopDunkModelUrl('5872', 7)])
      .toEqual(['https://shopdunk.com/may-cu', 'https://shopdunk.com/may-cu?trang=2', 'https://shopdunk.com/may-cu/5872', 'https://shopdunk.com/may-cu/5872?may=7'])
  })
})

describe('readHoangHaUsed', () => {
  it('walks index → categories → models: one row per unit, deduped by id (first wins), complete', async () => {
    const site = fakeSite(hhRoutes())
    const read = await readHoangHaUsed(site.opts())
    expect([...read.rows.keys()]).toEqual(['1', '2', '3', '4'])
    expect(read.rows.get('2')!.price).toBe(2_000_000) // m1's card, not m2's 999.000
    expect(read.rows.get('1')).toMatchObject({ price: 1_500_000, url: hhUnitUrl('1'), inStock: true, images: ['https://i.hoanghamobile.vn/Uploads/2025/06/17/7bd278ddf28245dc1c93.jpg'] })
    expect(read.rows.get('1')!.desc).toContain('Cửa hàng: 101 Kim Mã')
    expect(read).toMatchObject({ complete: true, skippedNew: 0, log: { pages: 12, failed: 0, fatal: false } })
    expect(read.unknown.size).toBe(0)
    expect(site.urls().filter((u) => u.includes('?p=4'))).toEqual([]) // each walk stops at the first page with nothing unseen
  })

  it('every request: the truthful UA, no redirect following, a 30 s timeout signal; a delayMs gap between requests', async () => {
    const site = fakeSite(hhRoutes())
    await readHoangHaUsed(site.opts())
    for (const { init } of site.calls) {
      expect((init!.headers as Record<string, string>)['User-Agent']).toBe(UA)
      expect(init!.redirect).toBe('manual')
      expect(init!.signal).toBeInstanceOf(AbortSignal)
    }
    expect(site.sleeps).toEqual(Array(site.calls.length - 1).fill(7))
  })

  it('a page failing twice then answering is fine (2 s, 6 s backoff)', async () => {
    const site = fakeSite({ ...hhRoutes(), [HH_ORIGIN + M1]: [503, new TypeError('fetch failed'), hhRoutes()[HH_ORIGIN + M1] as string] })
    const read = await readHoangHaUsed(site.opts())
    expect(read).toMatchObject({ complete: true, log: { pages: 12, failed: 0, fatal: false } })
    expect(site.sleeps).toContain(2_000)
    expect(site.sleeps).toContain(6_000)
    expect(read.rows.size).toBe(4)
  })

  it('a model page failing 3 times → fatal, incomplete; the other models are still read', async () => {
    const site = fakeSite({ ...hhRoutes(), [HH_ORIGIN + M2]: 503 })
    const read = await readHoangHaUsed(site.opts())
    expect(read).toMatchObject({ complete: false, log: { fatal: true, failed: 1 } })
    expect(read.log.reason).toContain(M2)
    expect([...read.rows.keys()]).toEqual(['1', '2', '3'])
    expect(site.urls().filter((u) => u === HH_ORIGIN + M2)).toHaveLength(3)
  })

  it.each([
    ['a 404 on a model linked that night', { status: 404 }],
    ['a redirect anywhere but a category (it would land on a 200 "not found" page)', { status: 302, location: '/' }],
    ['a redirect off the site', { status: 301, location: 'https://example.com/kho-san-pham-cu/dien-thoai' }],
  ])('%s → fatal', async (_, reply) => {
    const read = await readHoangHaUsed(fakeSite({ ...hhRoutes(), [HH_ORIGIN + M3]: reply }).opts())
    expect(read.complete).toBe(false)
    expect(read.log.fatal).toBe(true)
    expect(read.log.reason).toMatch(/HTTP (404|302|301)/)
  })

  it('a model page redirecting to a category (measured live) is an empty model: not retried, still complete', async () => {
    const extra = Array.from({ length: 10 }, (_, i) => `/kho-san-pham-cu/x/empty-${i}`) // 1 gone of 13 models, under 10%
    const routes = { ...hhRoutes(), [HH_ORIGIN + M3]: { status: 301, location: '/kho-san-pham-cu/dien-thoai' }, [HH_ORIGIN + B]: hhCatPage([M1, ...extra]) }
    for (const m of extra) routes[HH_ORIGIN + m] = hhModelPage([])
    const site = fakeSite(routes)
    const read = await readHoangHaUsed(site.opts())
    expect(read).toMatchObject({ complete: true, log: { pages: 22, failed: 0, fatal: false } })
    expect(site.urls().filter((u) => u === HH_ORIGIN + M3)).toHaveLength(1)
    expect([...read.rows.keys()]).toEqual(['1', '2', '3', '4'])
  })

  it('isHoangHaModelGone: only a redirect to the warehouse or one of its categories', () => {
    expect(isHoangHaModelGone(301, '/kho-san-pham-cu/dien-thoai')).toBe(true)
    expect(isHoangHaModelGone(302, 'https://hoanghamobile.com/kho-san-pham-cu')).toBe(true)
    expect(isHoangHaModelGone(301, '/kho-san-pham-cu/dien-thoai/iphone-16')).toBe(false)
    expect(isHoangHaModelGone(301, '/')).toBe(false)
    expect(isHoangHaModelGone(301, null)).toBe(false)
    expect(isHoangHaModelGone(200, '/kho-san-pham-cu/dien-thoai')).toBe(false)
    expect(isHoangHaModelGone(404, '/kho-san-pham-cu/dien-thoai')).toBe(false)
  })

  it('more than 10% of model pages redirecting is a site that changed, not sold-out stock → fatal', async () => {
    const routes = hhRoutes()
    routes[HH_ORIGIN + M2] = { status: 301, location: '/kho-san-pham-cu/a' }
    routes[HH_ORIGIN + M3] = { status: 301, location: '/kho-san-pham-cu/a' }
    const read = await readHoangHaUsed(fakeSite(routes).opts())
    expect(read.complete).toBe(false)
    expect(read.log.reason).toBe('2/3 model pages redirect to a category')
  })

  it('a pager that offered page 2 which then adds nothing → fatal, not the end', async () => {
    const read = await readHoangHaUsed(fakeSite({ ...hhRoutes(), [`${HH_ORIGIN}${M1}?p=2`]: hhModelPage([]) }).opts())
    expect(read.complete).toBe(false)
    expect(read.log.reason).toContain('offered page 2')
  })

  it('a 200 that is not a listing page is retried, then fatal', async () => {
    const site = fakeSite({ ...hhRoutes(), [HH_ORIGIN + M3]: '<html>Đang bảo trì</html>' })
    const read = await readHoangHaUsed(site.opts())
    expect(read.log.fatal).toBe(true)
    expect(site.urls().filter((u) => u === HH_ORIGIN + M3)).toHaveLength(3)
  })

  it('the index failing, or carrying no category, is fatal', async () => {
    for (const reply of [500, '<html>no links</html>']) {
      const read = await readHoangHaUsed(fakeSite({ ...hhRoutes(), [`${HH_ORIGIN}/kho-san-pham-cu`]: reply }).opts())
      expect(read).toMatchObject({ complete: false, log: { fatal: true, pages: 1, failed: 1 } })
      expect(read.rows.size).toBe(0)
    }
  })

  it('new-goods titles are left out and counted', async () => {
    const routes = hhRoutes()
    routes[`${HH_ORIGIN}${M1}?p=2`] = hhModelPage([hhCard('3', { name: 'iPhone 15 128GB Nguyên seal' })])
    const read = await readHoangHaUsed(fakeSite(routes).opts())
    expect(read.skippedNew).toBe(1)
    expect(read.rows.has('3')).toBe(false)
    expect(read.unknown.has('3')).toBe(false)
    expect(read.complete).toBe(true)
  })

  it('an unparsable card is unknown, and more than 2% of them makes the read incomplete', async () => {
    const routes = hhRoutes()
    routes[`${HH_ORIGIN}${M1}?p=2`] = hhModelPage([hhCard('3', { price: null })])
    const read = await readHoangHaUsed(fakeSite(routes).opts())
    expect(read.unknown).toEqual(new Set(['3']))
    expect(read.rows.has('3')).toBe(false)
    expect(read.complete).toBe(false)
    expect(read.log.fatal).toBe(false)
    expect(read.log.reason).toContain('would not parse')
  })

  it('a deadline already past → no request, incomplete, reason deadline', async () => {
    const site = fakeSite(hhRoutes())
    const read = await readHoangHaUsed(site.opts({ deadline: Date.now() - 1 }))
    expect(site.calls).toHaveLength(0)
    expect(read).toMatchObject({ complete: false, log: { fatal: true, reason: 'deadline' } })
  })

  it('a deadline reached mid-walk stops the read', async () => {
    const DEADLINE = 1_800_000_000_000
    let past = false
    vi.spyOn(Date, 'now').mockImplementation(() => (past ? DEADLINE + 1 : DEADLINE - 60_000))
    const site = fakeSite(hhRoutes(), (n) => { if (n === 8) past = true })
    const read = await readHoangHaUsed(site.opts({ deadline: DEADLINE }))
    expect(site.calls).toHaveLength(8)
    expect(read).toMatchObject({ complete: false, log: { fatal: true, reason: 'deadline' } })
    expect([...read.rows.keys()]).toEqual(['1', '2', '3']) // what was read is kept
  })

  it('a host that stops answering: five failed pages in a row end the read', async () => {
    const models = Array.from({ length: 8 }, (_, i) => `/kho-san-pham-cu/x/m${i}`)
    const routes: Record<string, Reply> = {
      [`${HH_ORIGIN}/kho-san-pham-cu`]: hhIndex([A]),
      [HH_ORIGIN + A]: hhCatPage(models),
      [`${HH_ORIGIN}${A}?p=2`]: hhCatPage(models),
    }
    for (const m of models) routes[HH_ORIGIN + m] = 503
    const site = fakeSite(routes)
    const read = await readHoangHaUsed(site.opts())
    expect(read.log.reason).toContain('5 pages in a row failed')
    expect(read).toMatchObject({ complete: false, log: { fatal: true, failed: 5 } })
    expect(site.calls).toHaveLength(3 + 5 * 3)
  })

  it('withPhotos: the unit page gallery; a failing unit page keeps the card thumbnail and the read stays complete', async () => {
    const site = fakeSite({ ...hhRoutes(), [hhUnitUrl('1')]: HH.unit, [hhUnitUrl('2')]: 503, [hhUnitUrl('3')]: HH.unit, [hhUnitUrl('4')]: '<html></html>' })
    const read = await readHoangHaUsed(site.opts({ withPhotos: true }))
    expect(read.rows.get('1')!.images).toHaveLength(4)
    expect(read.rows.get('2')!.images).toEqual(['https://i.hoanghamobile.vn/Uploads/2025/06/17/7bd278ddf28245dc1c93.jpg'])
    expect(read.rows.get('4')!.images).toHaveLength(1)
    expect(read).toMatchObject({ complete: true, log: { pages: 16, failed: 1, fatal: false } })
  })
})

describe('readShopDunkUsed', () => {
  const at = (id: number) => shopDunkModelUrl(String(id))
  /** Two models in stock: 10 in both grades, 20 in one. */
  const routes = (): Record<string, Reply | Reply[]> => ({
    [shopDunkShelfUrl(1)]: sdShelf([[10, 3], [20, 1]]),
    [at(10)]: sdModel(10, [{ grade: 1, price: 900 }, { grade: 3, price: 700 }, { grade: 3, price: 600 }]),
    [at(20)]: sdModel(20, [{ grade: 3, price: 500 }]),
  })
  const stock = (read: Awaited<ReturnType<typeof readShopDunkUsed>>) => Object.fromEntries([...read.rows].map(([sku, r]) => [sku, r.inStock ? r.price : 'out']))

  it('one row per model and grade, from the model\'s own page; a complete, proven read', async () => {
    const site = fakeSite(routes())
    const read = await readShopDunkUsed(site.opts())
    expect(stock(read)).toEqual({ '10-1': 900, '10-3': 600, '20-1': 'out', '20-3': 500 })
    // The link opens the unit whose price the row states (the third), not the page's own pick.
    expect(read.rows.get('10-3')).toMatchObject({ name: 'Model 10 | Cũ đẹp 99%', url: 'https://shopdunk.com/may-cu/10?may=3' })
    expect(read).toMatchObject({ complete: true, shelfProven: true, log: { pages: 3, failed: 0, fatal: false } })
    expect(site.urls()).toEqual([shopDunkShelfUrl(1), at(10), at(20)])
  })

  it('the real pages read end to end', async () => {
    const read = await readShopDunkUsed(fakeSite({
      [shopDunkShelfUrl(1)]: sdShelf([[3815, 4], [5872, 3]]), [at(3815)]: SD.m3815, [at(5872)]: SD.m5872,
    }).opts())
    expect(stock(read)).toEqual({
      '3815-1': 2_590_000, '3815-2': 2_290_000, '3815-3': 'out', '3815-4': 'out', '5872-1': 'out', '5872-2': 'out', '5872-3': 21_690_000, '5872-4': 21_190_000,
    })
    expect(read.complete).toBe(true)
  })

  it('every page of a longer shelf is read', async () => {
    const all = { totalModels: 2, totalUnits: 4, pages: 2 }
    const read = await readShopDunkUsed(fakeSite({
      ...routes(), [shopDunkShelfUrl(1)]: sdShelf([[10, 3]], all), [shopDunkShelfUrl(2)]: sdShelf([[20, 1]], { ...all, page: 2 }),
    }).opts())
    expect([...read.rows.keys()]).toEqual(['10-1', '10-3', '20-1', '20-3'])
    expect(read.complete).toBe(true)
  })

  it.each([
    ['fewer models than the shop says', sdShelf([[10, 3]], { totalModels: 2 }), /the shelf says 2 models/],
    ['fewer units than the shop says', sdShelf([[10, 3], [20, 1]], { totalUnits: 9 }), /and 9 units/],
    ['an empty shelf', sdShelf([]), /the shelf is empty/],
    ['a page we do not understand', '<html></html>', /shelf page 1: HTTP 200 but not the page expected/],
    ['a server error', 503, /shelf page 1: HTTP 503/],
  ])('⛔ %s → fatal: no model page is read and nothing held is called sold', async (_, shelf, reason) => {
    const site = fakeSite({ ...routes(), [shopDunkShelfUrl(1)]: shelf })
    const read = await readShopDunkUsed(site.opts({ held: ['10-3', '99-3'] }))
    expect(read.complete).toBe(false)
    expect(read.log.fatal).toBe(true)
    expect(read.log.reason).toMatch(reason)
    expect(read.rows.size).toBe(0)
    expect(read.shelfProven).toBeUndefined()
    expect(site.urls().every((u) => u === shopDunkShelfUrl(1))).toBe(true)
  })

  it('what we hold that is out of stock: the grade sold out on its page, or the model gone (off the shelf and 404)', async () => {
    const site = fakeSite({ ...routes(), [at(30)]: 404, [at(40)]: sdModel(40, []) })
    const read = await readShopDunkUsed(site.opts({ held: ['30-3', '40-1', '20-1', '10-3'] }))
    expect(stock(read)).toMatchObject({ '30-3': 'out', '40-1': 'out', '20-1': 'out', '10-3': 600 })
    expect(read.complete).toBe(true)
    expect(site.urls().filter((u) => u === at(30))).toHaveLength(1) // a 404 is the answer, not retried
  })

  it('⛔ a grade we hold that its page no longer describes is UNKNOWN and fails the read (grades renumbered?), never sold', async () => {
    const renumbered = sdModel(10, [{ grade: 1, price: 900 }, { grade: 13, price: 700 }, { grade: 13, price: 600 }], { grades: [1, 13] })
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(10)]: renumbered }).opts({ held: ['10-3', '20-3'] }))
    expect(read.unknown).toEqual(new Set(['10-3']))
    expect(read.rows.has('10-3')).toBe(false)
    expect(read.complete).toBe(false)
    expect(read.log.reason).toContain('lack a grade we hold')
  })

  it('⛔ a page listing fewer units than the shelf just counted calls no grade sold out; what it lists is still priced', async () => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(10)]: sdModel(10, [{ grade: 1, price: 900 }]) }).opts({ held: ['10-3'] }))
    expect(read.unknown).toEqual(new Set(['10-3']))
    expect(read.rows.get('10-1')).toMatchObject({ inStock: true, price: 900 })
    expect(read.complete).toBe(true)
  })

  it('an id of the old site (a plain number) is not asked for and gets no verdict', async () => {
    const site = fakeSite(routes())
    const read = await readShopDunkUsed(site.opts({ held: ['4474'] }))
    expect(site.calls).toHaveLength(3)
    expect(read.rows.has('4474') || read.unknown.has('4474')).toBe(false)
  })

  it.each([
    ['answers 404', 404], ['answers 503', 503], ['lists no unit at all', sdModel(20, [])], ['is another page', '<html></html>'],
    ['redirects', { status: 302, location: '/page-not-found' }],
  ])('⛔ a model on the shelf whose page %s is a broken page: its rows are UNKNOWN, the read incomplete', async (_, reply) => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(20)]: reply as Reply }).opts({ held: ['20-3'] }))
    expect(read.unknown).toEqual(new Set(['20-3']))
    expect(stock(read)).toEqual({ '10-1': 900, '10-3': 600 })
    expect(read).toMatchObject({ complete: false, log: { fatal: false, failed: 1, reason: '1/2 model pages failed or lack a grade we hold' } })
  })

  it('⛔ a held model off the shelf whose page only fails is UNKNOWN, never sold', async () => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(30)]: 500 }).opts({ held: ['30-3'] }))
    expect(read.unknown).toEqual(new Set(['30-3']))
    expect(read.complete).toBe(false)
  })

  it('a grade the page contradicts itself about is unknown; the rest of the read stands', async () => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(20)]: sdModel(20, [{ grade: 3, price: 500 }], { soldOut: { 1: false } }) }).opts({ held: ['20-1'] }))
    expect(read.unknown).toEqual(new Set(['20-1']))
    expect(read.rows.get('20-3')!.inStock).toBe(true)
    expect(read.complete).toBe(true)
  })

  it('a page failing twice then answering is fine', async () => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(20)]: [502, 502, sdModel(20, [{ grade: 3, price: 500 }])] }).opts())
    expect(read).toMatchObject({ complete: true, log: { failed: 0 } })
  })

  it('a title that declares new goods is left out, as positive evidence', async () => {
    const read = await readShopDunkUsed(fakeSite({ ...routes(), [at(20)]: sdModel(20, [{ grade: 3, price: 500 }], { name: 'iPhone 17 nguyên seal' }) }).opts({ held: ['20-3'] }))
    expect(read.newSkus).toEqual(new Set(['20-1', '20-3']))
    expect(read.skippedNew).toBe(2)
    expect(read.rows.has('20-3') || read.unknown.has('20-3')).toBe(false)
  })

  it('a deadline after the shelf: every model not reached is unknown, not gone', async () => {
    const DEADLINE = 1_800_000_000_000
    let past = false
    vi.spyOn(Date, 'now').mockImplementation(() => (past ? DEADLINE + 1 : DEADLINE - 60_000))
    const site = fakeSite(routes(), (n) => { if (n === 2) past = true })
    const read = await readShopDunkUsed(site.opts({ deadline: DEADLINE, held: ['20-3', '30-3'] }))
    expect([...read.rows.keys()]).toEqual(['10-1', '10-3'])
    expect(read.unknown).toEqual(new Set(['20-3', '30-3']))
    expect(read).toMatchObject({ complete: false, log: { fatal: false, reason: 'deadline' } })
  })

  it('a host that stops answering: the read stops after five pages, the rest is unknown', async () => {
    const models = [1, 2, 3, 4, 5, 6, 7]
    const site = fakeSite({ [shopDunkShelfUrl(1)]: sdShelf(models.map((m) => [m, 1])), ...Object.fromEntries(models.map((m) => [at(m), 503])) })
    const read = await readShopDunkUsed(site.opts({ held: ['7-3'] }))
    expect(site.calls).toHaveLength(1 + 5 * 3)
    expect(read.rows.size).toBe(0)
    expect(read.unknown.has('7-3')).toBe(true)
    expect(read.complete).toBe(false)
  })
})

describe('stripImei — no device identifier reaches a listing (2026-11-15)', () => {
  it('removes a 15-digit IMEI, with or without its label, and the separator it leaves', async () => {
    const { stripImei } = await import('./accesstrade-crawl')
    expect(stripImei('iPhone 13 128GB - 356789104512345')).toBe('iPhone 13 128GB')
    expect(stripImei('Samsung A54 IMEI: 352345678901234 - máy cũ')).toBe('Samsung A54 - máy cũ')
    expect(stripImei('Sumo 4G T2 đen (Black)_T2BLK - máy cũ')).toBe('Sumo 4G T2 đen (Black)_T2BLK - máy cũ')
    // A 16-digit number or a capacity is not an IMEI.
    expect(stripImei('Thẻ 1234567890123456 / 256GB')).toBe('Thẻ 1234567890123456 / 256GB')
  })
})

describe('parseHoangHaGallery — the last panel stops before the related-units rail (commit gate, 2026-11-15)', () => {
  it('takes only the unit\'s own photos even when the real-photo panel is the last one on the page', async () => {
    const { parseHoangHaGallery } = await import('./accesstrade-crawl')
    const html = `<div data-used-device-gallery-panel="source"><img src="https://i.hoanghamobile.vn/Uploads/2024/01/01/stock-1.jpg"></div>
      <div data-used-device-gallery-panel="real"><img src="https://i.hoanghamobile.vn/Uploads/2025/06/17/own-1.jpg"></div>
      <section><article class="x" data-used-device-id="70002"><img src="https://i.hoanghamobile.vn/Uploads/2025/06/18/other-unit.jpg"></article></section>`
    const photos = parseHoangHaGallery(html)
    expect(photos.some((u) => u.includes('own-1'))).toBe(true)
    expect(photos.some((u) => u.includes('other-unit'))).toBe(false)
  })
})

