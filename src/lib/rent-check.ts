import { APARTMENT_BANDS, MIN_CELL_N, roundForDisplay, type ApartmentBand, type RentIndex, type RentType, type Stats } from '@/lib/rent-index'

/**
 * /hcmc-rent-check (owner, 2026-12-08: "build tools that have proven demand… a price-check tool type from eno.vn's own listings"):
 * "is this rent fair?" for a home in a Hồ Chí Minh City district, the way rent checkers abroad answer it — the reader picks the
 * district and the kind of home, types the rent asked, and reads where it sits against what similar homes on eno.vn ask.
 * ⛔ THE RENT INDEX'S OWN FIGURES, NEVER RESTATED: every cell is a /hcmc-rent-index cell from the same snapshot (load-rent-index.ts),
 * printed only where the index prints it (n ≥ MIN_CELL_N, with its P25 and P75), at the index's 100,000 ₫ steps
 * (`roundForDisplay`), and the verdict is against those printed figures — the PDP's area-rent line (src/lib/area-rent.ts) reads
 * the same way, so a listing and the checker never disagree about one rent.
 * Pure: the page loads the snapshot and hands the client only these few hundred figures.
 */

/** What the reader picks: an apartment by size (or any size), a whole house, or a room. */
export type RentCheckKind = ApartmentBand | 'apartment' | 'house' | 'room'
export const RENT_CHECK_KINDS: readonly RentCheckKind[] = [...APARTMENT_BANDS, 'apartment', 'house', 'room']

/** One printed cell: the middle half (P25–P75), the median, and how many listings it rests on. Whole đồng, 100,000 ₫ steps. */
export type RentCheckCell = { low: number; median: number; high: number; n: number }

export type RentCheckDistrict = { slug: string; en: string; vi: string; cells: Partial<Record<RentCheckKind, RentCheckCell>> }

export type RentCheckData = { asOf: string; districts: RentCheckDistrict[] }

const printed = (s: Stats): RentCheckCell | null =>
  s.median !== null && s.p25 !== null && s.p75 !== null && s.n >= MIN_CELL_N
    ? { low: roundForDisplay(s.p25), median: roundForDisplay(s.median), high: roundForDisplay(s.p75), n: s.n }
    : null

const statsOf = (d: RentIndex['districts'][number], kind: RentCheckKind): Stats =>
  kind === 'apartment' || kind === 'house' || kind === 'room' ? d.cells[kind as RentType] : d.bands[kind]

/** Every district with at least one printed cell, in the index's order, and only its printed cells. */
export function rentCheckData(index: RentIndex): RentCheckData {
  const districts: RentCheckDistrict[] = []
  for (const d of index.districts) {
    const cells: RentCheckDistrict['cells'] = {}
    for (const k of RENT_CHECK_KINDS) {
      const c = printed(statsOf(d, k))
      if (c) cells[k] = c
    }
    if (Object.keys(cells).length) districts.push({ slug: d.slug, en: d.nameEn, vi: d.name, cells })
  }
  return { asOf: index.computedAt, districts }
}

export type RentPosition = 'below' | 'within' | 'above'

/** Where a rent sits against a cell's printed middle half: the same comparison as the listing page's area-rent line. */
export function rentPosition(cell: RentCheckCell, rent: number): RentPosition {
  return rent < cell.low ? 'below' : rent > cell.high ? 'above' : 'within'
}

/**
 * The worked example the page prints without JavaScript: a 1-bedroom apartment in the district with the most of them, else the
 * printed cell with the most listings. Null when nothing is printed.
 */
export function rentCheckExample(data: RentCheckData): { district: RentCheckDistrict; kind: RentCheckKind; cell: RentCheckCell } | null {
  let best: { district: RentCheckDistrict; kind: RentCheckKind; cell: RentCheckCell } | null = null
  for (const district of data.districts) {
    const c = district.cells.br1
    if (c && (!best || c.n > best.cell.n)) best = { district, kind: 'br1', cell: c }
  }
  if (best) return best
  for (const district of data.districts) {
    for (const kind of RENT_CHECK_KINDS) {
      const c = district.cells[kind]
      if (c && (!best || c.n > best.cell.n)) best = { district, kind, cell: c }
    }
  }
  return best
}
