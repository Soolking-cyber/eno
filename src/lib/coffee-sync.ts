/**
 * THE DAILY GREEN-COFFEE PRICE SYNC — the pure half (owner 2026-11-30: "we supposed to fetch daily from here", the supplier's
 * Notion price sheet "Cà phê Robusta Nhân xanh (HUY)"; the route is src/app/api/cron/coffee-prices/route.ts).
 *
 * Owner decisions (2026-11-30):
 *  · eno Trading's price = the sheet's "Price (VND/kg)" × 1.10 ("10% markup on all"), rounded to the nearest 1,000 đ.
 *  · A row that is out of stock ("Hết hàng / Out of stock") or whose price expired ("Expires on" passed, no new price) leaves
 *    the eno lot listed at its LAST price ("Keep it, last price"): the sync skips it, it never hides or withdraws anything.
 *
 * ⚠️ THE SHEET IS READ THROUGH NOTION'S PUBLIC-PAGE API (the one the notion.site page itself calls), not the official API:
 * the page is shared publicly and no integration token exists. Its shape can change without notice, so every reading is
 * checked (`parseSheet`) and a sheet that does not look like itself changes NOTHING.
 * ⚠️ EACH ENO LOT IS PINNED TO ONE SHEET ROW BY ID (`COFFEE_ROWS`), never matched by name at run time: the sheet holds
 * duplicates (two "S18 Wet Polished" rows, two "Eco-Premium", several defect lots in tonnes), and a name match would
 * reprice a lot from the wrong row the day one is renamed.
 */

export const NOTION_SITE = 'https://vietthienb2b.notion.site'
export const NOTION_SPACE_ID = 'dfb6fcb7-1242-81fa-9b18-0003ed75c742'
export const NOTION_COLLECTION_ID = '3696fcb7-1242-81a6-81f7-000b8060aff8'
export const NOTION_VIEW_ID = '3696fcb7-1242-81f0-8378-000cb8989994'

/** The sheet's property ids (stable across renames of the column titles). */
const PROP = { title: 'title', price: 'M}Bk', expires: 'uRDf', effective: 'czDR', stock: 'Vnj|' } as const

export const MARKUP = 1.1

/** The listed price for a sheet price: × 1.10, to the nearest 1,000 đ. */
export function markedUp(sheetPrice: number): number {
  return Math.round((sheetPrice * MARKUP) / 1000) * 1000
}

/**
 * eno Trading listing id → its sheet row id (matched 2026-11-30 by name and by today's price gap; ⚠️ the two marked
 * "inferred" have no same-named row and were matched by the ~32,000 đ gap every other commercial lot shows).
 */
export const COFFEE_ROWS: Readonly<Record<string, string>> = {
  'cc1e2427-e973-4cbc-a410-f78ee693bd1f': '3696fcb7-1242-81a9-8a5b-c7735e322522', // S18 Wet Polished (the in-stock row of two)
  '3faad8ff-8559-4381-9f62-c786dc1c6048': '3696fcb7-1242-8163-b9e7-e7467bca7b45', // S16 Wet Polished
  'd9409bf8-56c7-4b38-8c05-5bf6cc726ba8': '3696fcb7-1242-81ae-ac23-c4ad627cf2db', // S18 Clean
  'e9e86e1e-2fcf-4be3-ae91-bd71b60d01d2': 'b0e6fcb7-1242-8212-a37b-0166fda56fb0', // S16 Clean Grade 1
  'd1906557-a7a5-4866-8bb9-e6c5d83d91dc': '3696fcb7-1242-81dc-afb5-d9b2fe5514fc', // S18 Clean 2% B&B
  'a4b2a12d-f216-4221-b009-8d98692576e4': '3696fcb7-1242-81c7-8629-d2be98e076bd', // S16 Clean 2% B&B
  '12ea9f4f-a671-4aeb-98b0-1bb8f8e12bab': '3696fcb7-1242-8108-943e-d3dd1936c9cc', // S13 Clean 5% B&B
  '2c055937-aa98-4a48-a2ed-8b2bdee31abe': 'd0e6fcb7-1242-83b9-af0a-0175a5f6ed99', // S13 Clean 5% B&B Grade 2
  '1aa3477e-eb2e-4a31-82c6-4b49ba7e6860': '3876fcb7-1242-807c-84f5-e9e7114cd155', // Clean 25% B&B ("10 Packs"), the 51,000 row
  '03ed8867-a7a5-4a06-a1c1-37356a74c6ca': '3876fcb7-1242-8007-aea7-c31c048aa186', // Clean 25% B&B, the 64,500 row
  '6ef67eba-ff64-44d9-b6c7-149fae1a5e12': '9a26fcb7-1242-82e1-b9bd-81a53d93124f', // 25% B&B ← "12 tấn Robusta 25%BB" (inferred)
  'ca6c5ead-f4e0-4292-99fc-cd9d647eb19f': 'c666fcb7-1242-83a5-a634-81a1eca79d3f', // Defect ← "5 tấn Defect Robusta" 62,000 (inferred)
  'a561a107-4b19-48e2-95ca-f3b1f02e2452': '3696fcb7-1242-812e-9389-f31437fce75d', // Eco-Premium (the 92,500 row of two)
  '4c553409-1ec2-422f-9ccc-7e9492f37f69': '3696fcb7-1242-8109-b801-cf28b0d5b021', // Honey Smooth
  'd59b3e4e-8931-4d26-b1a0-0b5b7169501d': '3696fcb7-1242-815c-80d1-d8f22c2fc6ce', // Anaerobic Honey
  'cf354bdd-92fb-4633-9a9f-a94545ca0f43': '3696fcb7-1242-8162-a184-ebe98163796b', // Anaerobic Natural
}

/**
 * A day's move larger than this, either way, is treated as a sheet error and skipped for a human: a mistyped 8,100 for
 * 81,000 must not reprice a lot to 9,000 đ. The first run moves the lots from today's ~+42% to +10% (about −22%), inside it.
 */
export const MAX_MOVE = 0.4

export type SheetRow = { id: string; title: string; price: number | null; expires: string | null; effective: string | null; stock?: string | null }

/** "81000", "81.000", "81,000" → 81000 (a Vietnamese thousands separator is never a decimal point here); else null. */
export function sheetNumber(raw: string): number | null {
  const s = raw.trim()
  const n = /^\d{1,3}([.,]\d{3})+$/.test(s) ? Number(s.replace(/[.,]/g, '')) : /^\d+(\.\d+)?$/.test(s) ? Number(s) : NaN
  return Number.isFinite(n) && n > 0 ? n : null
}

/** "Hết hàng / Out of stock" and the like; an empty status is NOT out of stock (several live rows carry none). */
export const isOutOfStock = (stock: string | null | undefined) => !!stock && /hết hàng|out of stock|sold out/i.test(stock)

type Seg = unknown[]
const text = (p: unknown): string =>
  Array.isArray(p) ? (p as Seg[]).map((s) => (Array.isArray(s) && typeof s[0] === 'string' && s[0] !== '‣' ? s[0] : '')).join('') : ''
const date = (p: unknown): string | null => {
  if (!Array.isArray(p)) return null
  for (const s of p as Seg[]) {
    if (!Array.isArray(s) || !Array.isArray(s[1])) continue
    for (const a of s[1] as Seg[]) {
      const d = Array.isArray(a) && a[0] === 'd' ? (a[1] as { start_date?: unknown }) : null
      if (d && typeof d.start_date === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(d.start_date)) return d.start_date
    }
  }
  return null
}

/**
 * The rows of a queryCollection response, or null when the response does not look like the sheet (no row ids, or not one
 * row with a title and a price): a changed API or an emptied view must read as "unknown", never as "every price is gone".
 */
export function parseSheet(json: unknown): SheetRow[] | null {
  const j = json as { result?: { reducerResults?: { collection_group_results?: { blockIds?: unknown } } }; recordMap?: { block?: Record<string, unknown> } }
  const ids = j?.result?.reducerResults?.collection_group_results?.blockIds
  const blocks = j?.recordMap?.block
  if (!Array.isArray(ids) || !ids.length || !blocks || typeof blocks !== 'object') return null
  const rows: SheetRow[] = []
  for (const id of ids) {
    if (typeof id !== 'string') continue
    const outer = (blocks[id] as { value?: unknown } | undefined)?.value as { value?: unknown; properties?: unknown } | undefined
    const v = (outer && 'value' in outer && outer.value && typeof outer.value === 'object' ? outer.value : outer) as { properties?: Record<string, unknown> } | undefined
    const p = v?.properties
    if (!p) continue
    rows.push({
      id,
      title: text(p[PROP.title]),
      price: sheetNumber(text(p[PROP.price])),
      expires: date(p[PROP.expires]),
      effective: date(p[PROP.effective]),
      stock: text(p[PROP.stock]) || null,
    })
  }
  return rows.some((r) => r.title && r.price !== null) ? rows : null
}

export type PlanItem =
  | { listingId: string; action: 'update'; from: number; to: number; sheetPrice: number; rowId: string }
  | { listingId: string; action: 'skip'; reason: SkipReason; detail?: string }

export type SkipReason = 'no-row' | 'no-price' | 'expired' | 'out-of-stock' | 'unchanged' | 'implausible-move' | 'no-listing' | 'no-current-price' | 'not-live' | 'not-yet-effective'
/** The skips a person should look at (a sheet or mapping problem); expired, out of stock and unchanged are the owner's rules working. */
export const ALERT_SKIPS: ReadonlySet<SkipReason> = new Set(['no-row', 'no-price', 'implausible-move', 'no-listing', 'no-current-price'])

/**
 * What one run would do: per pinned lot, the new price or why it is left alone. `today` is the Ho Chi Minh City day
 * (YYYY-MM-DD); a row whose "Expires on" is before it keeps the lot at its last price (owner).
 */
export function planSync(
  rows: readonly SheetRow[],
  current: ReadonlyMap<string, number | null>,
  today: string,
  /** Pinned lots that exist but are not live (hidden, sold, removed): never repriced — a drop would bell savers about a lot they cannot buy. */
  notLive: ReadonlySet<string> = new Set(),
): PlanItem[] {
  const byId = new Map(rows.map((r) => [r.id, r]))
  return Object.entries(COFFEE_ROWS).map(([listingId, rowId]): PlanItem => {
    if (notLive.has(listingId)) return { listingId, action: 'skip', reason: 'not-live' }
    const now = current.get(listingId)
    if (now === undefined) return { listingId, action: 'skip', reason: 'no-listing' }
    // ⛔ No current price, no guard to compare with: never write blind (gate review — a 0 or null lot skipped the 40% check).
    if (now === null || !(now > 0)) return { listingId, action: 'skip', reason: 'no-current-price' }
    const row = byId.get(rowId)
    if (!row) return { listingId, action: 'skip', reason: 'no-row', detail: rowId }
    if (row.price === null) return { listingId, action: 'skip', reason: 'no-price', detail: row.title }
    if (row.expires && row.expires < today) return { listingId, action: 'skip', reason: 'expired', detail: `${row.title} expired ${row.expires}` }
    // A price posted ahead of its day waits for that day (gate review: the 15:05 run would publish tomorrow's price today).
    if (row.effective && row.effective > today) return { listingId, action: 'skip', reason: 'not-yet-effective', detail: `${row.title} from ${row.effective}` }
    if (isOutOfStock(row.stock)) return { listingId, action: 'skip', reason: 'out-of-stock', detail: `${row.title}: ${row.stock}` }
    const to = markedUp(row.price)
    if (to === now) return { listingId, action: 'skip', reason: 'unchanged' }
    if (to <= 0 || Math.abs(to - now) / now > MAX_MOVE) {
      return { listingId, action: 'skip', reason: 'implausible-move', detail: `${row.title}: ${now} → ${to} (sheet ${row.price})` }
    }
    return { listingId, action: 'update', from: now, to, sheetPrice: row.price, rowId }
  })
}

/** The queryCollection request body for the sheet's "All Products" view (what the notion.site page itself sends). */
export function sheetQuery(): Record<string, unknown> {
  return {
    source: { type: 'collection', id: NOTION_COLLECTION_ID, spaceId: NOTION_SPACE_ID },
    collectionView: { id: NOTION_VIEW_ID, spaceId: NOTION_SPACE_ID },
    loader: { type: 'reducer', reducers: { collection_group_results: { type: 'results', limit: 200 } }, sort: [], searchQuery: '', userTimeZone: 'Asia/Ho_Chi_Minh' },
  }
}
