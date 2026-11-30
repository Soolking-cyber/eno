import { describe, expect, it } from 'vitest'
import { ALERT_SKIPS, COFFEE_ROWS, MAX_MOVE, isOutOfStock, markedUp, parseSheet, planSync, sheetNumber, type SheetRow } from './coffee-sync'

/** A queryCollection answer in the shape the notion.site page receives (property ids as the sheet's schema has them). */
const sheet = (rows: { id: string; title: string; price?: string; expires?: string; stock?: string }[]) => ({
  result: { type: 'reducer', reducerResults: { collection_group_results: { type: 'results', blockIds: rows.map((r) => r.id) } } },
  recordMap: {
    block: Object.fromEntries(rows.map((r) => [r.id, { value: { value: { id: r.id, properties: {
      title: [[r.title]],
      ...(r.price ? { 'M}Bk': [[r.price]] } : {}),
      ...(r.expires ? { uRDf: [['‣', [['d', { type: 'date', start_date: r.expires }]]]] } : {}),
      ...(r.stock ? { 'Vnj|': [[r.stock]] } : {}),
    } } } }])),
  },
})

const [S18, S18_ROW] = Object.entries(COFFEE_ROWS)[0]

describe('markedUp: the sheet price + 10%, to the nearest 1,000 đ (owner 2026-11-30)', () => {
  it.each([[81_000, 89_000], [79_000, 87_000], [76_500, 84_000], [139_500, 153_000], [239_500, 263_000]])('%i → %i', (a, b) => expect(markedUp(a)).toBe(b))
})

describe('parseSheet', () => {
  it('reads title, price and expiry by property id', () => {
    expect(parseSheet(sheet([{ id: S18_ROW, title: 'Robusta S18 Wet Polished', price: '81000', expires: '2026-11-30' }]))).toEqual([
      { id: S18_ROW, title: 'Robusta S18 Wet Polished', price: 81_000, expires: '2026-11-30', effective: null, stock: null },
    ])
  })

  it('⛔ a response that is not the sheet is unknown (null), never "every price is gone"', () => {
    expect(parseSheet({})).toBeNull()
    expect(parseSheet({ isNotionError: true, message: 'Something went wrong. (400)' })).toBeNull()
    expect(parseSheet(sheet([]))).toBeNull()
    expect(parseSheet(sheet([{ id: 'x', title: 'No price anywhere' }]))).toBeNull() // e.g. the price column renamed away
  })

  it('a row with no price, or a non-numeric one, has price null', () => {
    const rows = parseSheet(sheet([{ id: 'a', title: 'A', price: '81000' }, { id: 'b', title: 'B' }, { id: 'c', title: 'C', price: 'call us' }]))!
    expect(rows.map((r) => r.price)).toEqual([81_000, null, null])
  })
})

describe('sheetNumber and isOutOfStock', () => {
  it.each([['81000', 81_000], ['81.000', 81_000], ['81,000', 81_000], ['1.234.500', 1_234_500], ['76500.5', 76_500.5], ['0', null], ['', null], ['call us', null], ['8.1', 8.1]])(
    '%s → %s', (raw, n) => expect(sheetNumber(raw)).toBe(n))
  it('only a stated out-of-stock is out of stock; no status is not', () => {
    expect(isOutOfStock('Hết hàng / Out of stock')).toBe(true)
    expect(isOutOfStock('Còn hàng / In stock')).toBe(false)
    expect(isOutOfStock(null)).toBe(false)
  })
})

describe('planSync', () => {
  const row = (over: Partial<SheetRow> = {}): SheetRow => ({ id: S18_ROW, title: 'S18', price: 81_000, expires: '2026-11-30', effective: '2026-11-26', ...over })
  const cur = (price: number) => new Map([[S18, price]])
  const s18 = (items: ReturnType<typeof planSync>) => items.find((i) => i.listingId === S18)!

  it('reprices a pinned lot to the marked-up sheet price', () => {
    expect(s18(planSync([row()], cur(114_000), '2026-11-30'))).toEqual({ listingId: S18, action: 'update', from: 114_000, to: 89_000, sheetPrice: 81_000, rowId: S18_ROW })
  })

  it('an expired price keeps the lot at its last price (owner: "Keep it, last price")', () => {
    expect(s18(planSync([row({ expires: '2026-11-30' })], cur(114_000), '2026-12-01'))).toMatchObject({ action: 'skip', reason: 'expired' })
  })

  it('a price posted ahead of its effective day waits for that day', () => {
    expect(s18(planSync([row({ effective: '2026-12-01' })], cur(114_000), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'not-yet-effective' })
    expect(s18(planSync([row({ effective: '2026-11-30' })], cur(114_000), '2026-11-30'))).toMatchObject({ action: 'update', to: 89_000 })
  })

  it('out of stock keeps the lot at its last price (owner: "Keep it, last price")', () => {
    expect(s18(planSync([row({ stock: 'Hết hàng / Out of stock' })], cur(114_000), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'out-of-stock' })
  })

  it('⛔ a lot with no current price is never written blind (the move guard has nothing to compare with)', () => {
    expect(s18(planSync([row()], new Map([[S18, 0]]), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'no-current-price' })
    expect(s18(planSync([row()], new Map([[S18, null]]), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'no-current-price' })
    expect(ALERT_SKIPS.has('no-current-price')).toBe(true)
    expect(ALERT_SKIPS.has('expired')).toBe(false)
  })

  it('no row, no price, an unchanged price and no listing all leave the lot alone', () => {
    expect(s18(planSync([], cur(1), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'no-row' })
    expect(s18(planSync([row({ price: null })], cur(1), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'no-price' })
    expect(s18(planSync([row()], cur(89_000), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'unchanged' })
    expect(s18(planSync([row()], new Map(), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'no-listing' })
  })

  it(`⛔ a move over ${MAX_MOVE * 100}% either way is a sheet error, skipped for a human (a mistyped 8,100 for 81,000)`, () => {
    expect(s18(planSync([row({ price: 8_100 })], cur(114_000), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'implausible-move' })
    expect(s18(planSync([row({ price: 810_000 })], cur(114_000), '2026-11-30'))).toMatchObject({ action: 'skip', reason: 'implausible-move' })
  })

  it('only the pinned lots: one sheet row can never reprice a listing outside COFFEE_ROWS', () => {
    const plan = planSync([row()], new Map([[S18, 114_000], ['someone-else', 50_000]]), '2026-11-30')
    expect(plan.map((p) => p.listingId)).toEqual(Object.keys(COFFEE_ROWS))
  })

  it('every eno lot is pinned to a distinct sheet row', () => {
    expect(new Set(Object.values(COFFEE_ROWS)).size).toBe(Object.keys(COFFEE_ROWS).length)
    expect(Object.keys(COFFEE_ROWS)).toHaveLength(16)
  })
})
