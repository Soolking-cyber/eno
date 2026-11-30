/**
 * WHOLESALE GREEN-COFFEE PRICES — the pure half of /robusta-coffee-price-vietnam (owner 2026-11-30: "a price chart how prices
 * fluctuate daily"). The loader (src/app/[lang]/robusta-coffee-price-vietnam/load-coffee-prices.ts) reads the rows; every
 * figure the page prints is computed here, so the tests pin the arithmetic without a database.
 *
 * ⚠️ FIRST-PARTY PRICES ONLY (owner decision 2026-11-30). These are the asking prices of the wholesale lots listed on this
 * site, nothing else: no news-site farm-gate figure (no licence) and no ICE London futures (licensed data). The page says
 * so in words, and never calls them "the Vietnam price".
 * ⚠️ THE HISTORY IS THE PriceChange AUDIT, NOT A SNAPSHOT TABLE. updateListingCore writes one row per price edit in the
 * same transaction as the edit (src/lib/core/listings.ts), on every app path (web, v1, sync, MCP). A raw-SQL price write
 * leaves no row, so the series would show the new price as if it had always been — price the lots through the app.
 * ⚠️ NO DAY BEFORE A LOT EXISTED: createListingCore writes no PriceChange, so a lot with no change has one price from its
 * creation day on, and nothing before it (plan review 2026-11-30: a 90-day line at today's price would invent history).
 * ⚠️ DAYS ARE HO CHI MINH CITY DAYS (UTC+7, no DST): a 23:30 edit belongs to that Vietnamese day, not the next UTC one.
 */

/**
 * eno Trading's seller id: the price list is ITS list (gate review 2026-11-30 — the minimum order, the bag and the origin
 * the page states are eno Trading's terms, and would misstate any other seller's lot). By id, not handle: handles can be
 * re-claimed, the id never names someone else (the LICENCE_WHITELIST rule).
 */
export const ENO_TRADING_SELLER_ID = '98d8c622-777a-4852-856b-9200a1474ae6'

export const BAG_KG = 60
/** A 20 ft container of 60 kg bags: 320 bags, 19.2 tonnes. */
export const CONTAINER_BAGS = 320
export const HISTORY_DAYS = 90

const ICT_MS = 7 * 3_600_000
const DAY_MS = 86_400_000

/** The Ho Chi Minh City calendar day of an instant, as `YYYY-MM-DD`. */
export function ictDay(t: Date | string | number): string {
  return new Date(new Date(t).getTime() + ICT_MS).toISOString().slice(0, 10)
}

/** The instant a Ho Chi Minh City day ends (exclusive). */
function ictDayEnd(day: string): number {
  return Date.parse(`${day}T00:00:00Z`) - ICT_MS + DAY_MS
}

export type PriceChangeRow = { oldPrice: number; newPrice: number; createdAt: Date | string }
export type DayPrice = { day: string; price: number }

/**
 * One price per Ho Chi Minh City day, from the lot's first day (its creation, or `days` ago if older) to `now`'s day: the
 * price standing at the END of each day — the newest change made on or before it, else the price the first later change
 * started from, else the current price.
 */
export function dailySeries(
  changes: readonly PriceChangeRow[],
  current: number,
  createdAt: Date | string,
  now: Date = new Date(),
  days: number = HISTORY_DAYS,
): DayPrice[] {
  const sorted = [...changes]
    .map((c) => ({ ...c, at: new Date(c.createdAt).getTime() }))
    .filter((c) => Number.isFinite(c.at) && Number.isFinite(c.newPrice) && Number.isFinite(c.oldPrice))
    .sort((a, b) => a.at - b.at)
  const today = ictDay(now)
  const windowStart = ictDay(now.getTime() - (days - 1) * DAY_MS)
  const born = ictDay(createdAt)
  const first = born > windowStart ? born : windowStart
  const out: DayPrice[] = []
  for (let t = Date.parse(`${first}T00:00:00Z`); ; t += DAY_MS) {
    const day = new Date(t).toISOString().slice(0, 10)
    if (day > today) break
    const end = ictDayEnd(day)
    let price: number | null = null
    for (const c of sorted) if (c.at < end) price = c.newPrice
    if (price === null) price = sorted.length ? sorted[0].oldPrice : current
    out.push({ day, price })
  }
  return out
}

/** True when the lot's price changed at least once inside its series — the chart has something to show. */
export const hasMovement = (series: readonly DayPrice[]) => series.some((p, i) => i > 0 && p.price !== series[i - 1].price)

export type CoffeeKind = 'commercial' | 'specialty'

/**
 * Commercial grade (screened, polished, B&B-graded, defect lots) or specialty (honey, natural, anaerobic, premium
 * micro-lots) — read from the lot's own title, so it holds for any seller who names the process. Specialty prices run
 * several times a commercial lot's and would flatten a shared chart, so the two are tabled and charted apart.
 */
export function coffeeKind(title: string): CoffeeKind {
  // ⚠️ NOT "natural": dry processing is the norm for Vietnamese COMMERCIAL Robusta (gate review). Vietnamese names count too.
  return /\b(honey|anaerobic|premium|specialty|speciality|fine robusta)\b|mật ong|yếm khí|lên men|đặc sản/i.test(title) ? 'specialty' : 'commercial'
}

/** A defect lot (the sort-outs of the graded lots): tabled with the commercial grades, never quoted as their low price. */
export const isDefectLot = (title: string) => /\bdefect(ive)?\b|\blỗi\b/i.test(title)

/** The change of a lot's price over the last `back` days of its series, or null when the series is shorter. */
export function changeOver(series: readonly DayPrice[], back: number): number | null {
  if (series.length <= back) return null
  return series[series.length - 1].price - series[series.length - 1 - back].price
}
