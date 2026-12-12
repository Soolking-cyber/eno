import { createHash } from 'node:crypto'
import {
  APARTMENT_BANDS, MIN_CELL_N, RENT_INDEX_RULES_VERSION, computeRentIndex,
  type ApartmentBand, type ExclusionReason, type RentIndex, type RentRow, type RentSource, type Stats,
} from '@/lib/rent-index'
import { FRESH_DAYS, WINDOW_DAYS_BY_SELLER } from '@/lib/apartment-freshness'

/**
 * THE REPRODUCIBLE REFERENCE ASSET (task 21): ONE DATED district x bedroom comparison of asking rents, cut from the same rules as the
 * live Rent Index (src/lib/rent-index.ts) but stored as a frozen, digested aggregate that a person approves before it is public.
 *
 * ⛔ THE AGGREGATE IS THE ONLY THING THE PAGE, THE CSV AND THE JSON READ. A reviewer who has the dated file can recompute every number
 * the section prints (`derivedFigures`, `verifyAggregate`): totals, shares, differences from the city figure, the supply identity
 * read = used + excluded, and the revision digest. No individual listing, id, seller or address is in it (a cell is counts and
 * quantiles of a group of >= MIN_CELL_N listings); sources are NAMED as in the live page, never counted per source.
 *
 * ⛔ SMALL GROUPS ARE NEVER PUBLISHED AND NEVER DERIVABLE. A cell under the floor is `suppressed`; then COMPLEMENTARY suppression
 * (`suppressSmall`) hides one more cell on any line (a district row with its published total, a bedroom column with its city figure)
 * that would otherwise leave exactly one hidden cell recoverable by subtraction. Hidden cells carry no n, no median, no quartiles.
 * The supply counts (read, used, excluded by reason) are CITY-WIDE and exact: they describe rows removed, not a group of homes, and
 * hiding one of them would make the identity unverifiable.
 *
 * Release control: RENT_REFERENCE_ASSET=1 (default off) — see rentReferenceEnabled().
 */

export const REFERENCE_SCHEMA = 1
export const REFERENCE_ASSET_SLUG = 'hcmc-rent-reference'
/** The bedroom bands of the comparison, plus apartments that name no bedroom count (they are a cell so rows add up and so hiding is honest). */
export type RefBand = ApartmentBand | 'nobed'
export const REF_BANDS: readonly RefBand[] = [...APARTMENT_BANDS, 'nobed']
export type RefStatus = 'published' | 'suppressed' | 'withheld'
export type RefExcluded = Record<ExclusionReason | 'importPastWindow', number>

export type RefCell = {
  band: RefBand
  status: RefStatus
  /** Null unless published. */
  n: number | null
  median: number | null
  p25: number | null
  p75: number | null
}
export type RefRow = {
  slug: string
  name: string
  nameEn: string
  partOf: string | null
  total: { status: RefStatus; n: number | null }
  cells: RefCell[]
}
export type RefAggregate = {
  schema: typeof REFERENCE_SCHEMA
  /** `r-` + 12 hex of the digest of everything below (`revisionOf`). Stable: the same data on the same day is the same revision. */
  revision: string
  rulesVersion: number
  floor: number
  period: {
    /** The HCMC calendar day the listings were read, YYYY-MM-DD. */
    asOf: string
    /** An imported listing counts only if posted inside its source's window: this many days by default. */
    defaultWindowDays: number
    longestWindowDays: number
  }
  supply: { read: number; used: number; excluded: RefExcluded }
  city: RefRow
  districts: RefRow[]
  sources: RentSource[]
}

/** The rows the reference reads: the index's own row plus what the freshness rule needs. */
export type RefInputRow = RentRow & { affiliateUrl: string | null; postedAt: Date | null; status: string; verified: boolean }

export const EXCLUDED_ORDER: (keyof RefExcluded)[] = [
  'notResidential', 'notForRent', 'currency', 'unit', 'commercial', 'belowBand', 'aboveBand', 'crossPosted', 'importPastWindow',
]

// ───────────────────────────── build ─────────────────────────────

const hcmcDay = (d: Date): string => new Date(d.getTime() + 7 * 3_600_000).toISOString().slice(0, 10)

/** An imported listing (it has a source link) posted outside its source's window is not current supply. Same rule as rental-journey.ts isFreshStock. */
export function isImportPastWindow(r: Pick<RefInputRow, 'affiliateUrl' | 'postedAt' | 'sellerId'>, now: number): boolean {
  if (!r.affiliateUrl) return false
  if (!r.postedAt) return true
  const days = (WINDOW_DAYS_BY_SELLER as Readonly<Record<string, number | undefined>>)[r.sellerId] ?? FRESH_DAYS
  return r.postedAt.getTime() < now - days * 86_400_000
}

type Grid = Map<string, RefCell[]>
const cellOf = (s: Stats, band: RefBand, n: number): RefCell =>
  n >= MIN_CELL_N && band !== 'nobed' && s.median !== null
    ? { band, status: 'published', n, median: s.median, p25: s.p25, p75: s.p75 }
    : n >= MIN_CELL_N && band === 'nobed'
      ? { band, status: 'published', n, median: null, p25: null, p75: null }
      : { band, status: 'suppressed', n: null, median: null, p25: null, p75: null }

function rowOf(slug: string, name: string, nameEn: string, partOf: string | null, apartment: Stats, bands: Record<ApartmentBand, Stats>): RefRow {
  const banded = APARTMENT_BANDS.reduce((a, b) => a + bands[b].n, 0)
  const cells = [...APARTMENT_BANDS.map((b) => cellOf(bands[b], b, bands[b].n)), cellOf(apartment, 'nobed', Math.max(0, apartment.n - banded))]
  const total: RefRow['total'] = apartment.n >= MIN_CELL_N ? { status: 'published', n: apartment.n } : { status: 'suppressed', n: null }
  return { slug, name, nameEn, partOf, total, cells }
}

const hide = (c: RefCell): void => { c.status = 'withheld'; c.n = null; c.median = null; c.p25 = null; c.p75 = null }
const hideTotal = (r: RefRow): void => { r.total = { status: 'withheld', n: null } }

/**
 * COMPLEMENTARY SUPPRESSION on the district x bedroom table with its margins (row total per district, city row per bedroom column).
 * A line whose margin is published and which hides EXACTLY ONE cell lets a reader recover it by subtraction, so one more cell of that
 * line goes (the smallest published one — least information lost), or the margin itself when nothing else is left to hide. Repeated
 * until stable, because hiding a cell on one line can leave one hidden cell on the other. Umbrella-part districts (d2, d9 inside
 * Thủ Đức) sit in the table, but the column rule only sums the non-overlapping rows.
 * Exported for its own tests; mutates `city` and `districts`.
 */
export function suppressSmall(city: RefRow, districts: RefRow[]): void {
  const rows = [city, ...districts]
  const cellN = (c: RefCell) => c.n ?? Infinity
  for (let pass = 0; pass < 50; pass++) {
    let changed = false
    // Rows: a published total with exactly one hidden cell.
    for (const r of rows) {
      if (r.total.status !== 'published') continue
      const hidden = r.cells.filter((c) => c.status !== 'published')
      if (hidden.length !== 1) continue
      const next = r.cells.filter((c) => c.status === 'published').sort((a, b) => cellN(a) - cellN(b))[0]
      if (next) hide(next); else hideTotal(r)
      changed = true
    }
    // Columns: a published city cell with exactly one hidden district cell (counting only rows that do not overlap).
    const flat = districts.filter((d) => d.partOf === null)
    for (let k = 0; k < REF_BANDS.length; k++) {
      const top = city.cells[k]
      if (top.status !== 'published') continue
      const col = flat.map((d) => d.cells[k])
      const hidden = col.filter((c) => c.status !== 'published')
      if (hidden.length !== 1) continue
      const next = col.filter((c) => c.status === 'published').sort((a, b) => cellN(a) - cellN(b))[0]
      if (next) hide(next); else hide(top)
      changed = true
    }
    // The "All apartments" TOTAL column: a published city total with exactly one hidden district total gives that district's count by
    // subtraction. Hide one more district total: a row that already hides 2+ cells loses only its total (the total is not derivable
    // from its cells); otherwise the smallest published row goes whole (total and cells), because its total would be the sum of its
    // cells. The cell columns that this opens are closed by the next pass. Nothing left to hide: the city total goes.
    if (city.total.status === 'published') {
      const hiddenTotals = flat.filter((d) => d.total.status !== 'published')
      if (hiddenTotals.length === 1) {
        const open = flat.filter((d) => d.total.status === 'published').sort((a, b) => (a.total.n ?? Infinity) - (b.total.n ?? Infinity))
        const cheap = open.find((d) => d.cells.filter((c) => c.status !== 'published').length >= 2)
        const next = cheap ?? open[0]
        if (next) { if (!cheap) next.cells.forEach(hide); hideTotal(next) } else hideTotal(city)
        changed = true
      }
    }
    if (!changed) return
  }
}

const sortKeys = (v: unknown): unknown =>
  Array.isArray(v) ? v.map(sortKeys)
    : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys((v as Record<string, unknown>)[k])]))
      : v
/** Deterministic JSON: keys sorted, no whitespace. The digest and any independent recomputation read exactly this. */
export const stableStringify = (v: unknown): string => JSON.stringify(sortKeys(v))

export function revisionOf(agg: Omit<RefAggregate, 'revision'> | RefAggregate): string {
  const { revision: _ignored, ...rest } = agg as RefAggregate
  void _ignored
  return `r-${createHash('sha256').update(stableStringify(rest)).digest('hex').slice(0, 12)}`
}

/** The full digest (what `revisionOf` shortens), for the store's integrity column. */
export function digestOf(agg: RefAggregate): string {
  const { revision: _ignored, ...rest } = agg
  void _ignored
  return createHash('sha256').update(stableStringify(rest)).digest('hex')
}

/** Pure: rows in, the dated aggregate out. `photos` and `partners` as in computeRentIndex. */
export function buildReferenceAggregate(
  rows: RefInputRow[],
  opts: { now: Date; photos?: ReadonlyMap<string, string[]>; partners?: ReadonlyMap<string, string> },
): RefAggregate {
  const now = opts.now.getTime()
  const stale = rows.filter((r) => isImportPastWindow(r, now))
  const staleIds = new Set(stale.map((r) => r.id))
  const live: RentRow[] = rows.filter((r) => !staleIds.has(r.id))
  const index: RentIndex = computeRentIndex(live, opts.photos ?? new Map(), opts.now, opts.partners ?? new Map())
  const excluded = { ...index.excluded, importPastWindow: stale.length } as RefExcluded

  const city = rowOf('all', 'TP. Hồ Chí Minh', 'Ho Chi Minh City', null, index.cityWide.apartment, index.cityBands)
  const districts = index.districts
    .filter((d) => d.cells.apartment.n > 0)
    .map((d) => rowOf(d.slug, d.name, d.nameEn, d.partOf, d.cells.apartment, d.bands))
  suppressSmall(city, districts)

  const longest = Math.max(FRESH_DAYS, ...Object.values(WINDOW_DAYS_BY_SELLER as Readonly<Record<string, number>>))
  const base: Omit<RefAggregate, 'revision'> = {
    schema: REFERENCE_SCHEMA,
    rulesVersion: RENT_INDEX_RULES_VERSION,
    floor: MIN_CELL_N,
    period: { asOf: hcmcDay(opts.now), defaultWindowDays: FRESH_DAYS, longestWindowDays: longest },
    supply: { read: rows.length, used: index.used, excluded },
    city,
    districts,
    sources: index.sources,
  }
  return { ...base, revision: revisionOf(base) }
}

// ───────────────────────────── verify and derive (what a reviewer recomputes) ─────────────────────────────

/** Problems found in a dated aggregate; empty = it checks out. Needs nothing but the aggregate. */
export function verifyAggregate(agg: RefAggregate): string[] {
  const out: string[] = []
  if (agg.schema !== REFERENCE_SCHEMA) out.push(`unknown schema ${String(agg.schema)}`)
  if (revisionOf(agg) !== agg.revision) out.push('revision does not match the contents (digest)')
  const sum = EXCLUDED_ORDER.reduce((a, k) => a + (agg.supply.excluded[k] ?? 0), 0)
  if (agg.supply.read !== agg.supply.used + sum) out.push(`supply: read ${agg.supply.read} != used ${agg.supply.used} + excluded ${sum}`)
  const rows = [agg.city, ...agg.districts]
  for (const r of rows) {
    for (const c of r.cells) {
      if (c.status === 'published' && (c.n === null || c.n < agg.floor)) out.push(`${r.slug}/${c.band}: published below the floor`)
      if (c.status !== 'published' && (c.n !== null || c.median !== null || c.p25 !== null || c.p75 !== null)) out.push(`${r.slug}/${c.band}: hidden cell carries figures`)
    }
    if (r.total.status === 'published') {
      const hidden = r.cells.filter((c) => c.status !== 'published')
      if (hidden.length === 1) out.push(`${r.slug}: one hidden cell recoverable from the row total`)
      const published = r.cells.filter((c) => c.status === 'published').reduce((a, c) => a + (c.n ?? 0), 0)
      if (hidden.length === 0 && published !== r.total.n) out.push(`${r.slug}: cells sum to ${published}, total says ${String(r.total.n)}`)
    } else if (r.total.n !== null) out.push(`${r.slug}: hidden total carries a figure`)
  }
  const flat = agg.districts.filter((d) => d.partOf === null)
  if (agg.city.total.status === 'published' && flat.filter((d) => d.total.status !== 'published').length === 1) out.push('total: one hidden district total recoverable from the city total')
  REF_BANDS.forEach((b, k) => {
    if (agg.city.cells[k]?.status !== 'published') return
    if (flat.filter((d) => d.cells[k].status !== 'published').length === 1) out.push(`${b}: one hidden district cell recoverable from the city figure`)
  })
  return out
}

/**
 * The figures the section prints that are DERIVED from the aggregate: a cell's percentage difference from the city median for its
 * band, rounded to whole percent. Recomputed here and nowhere else, so the page and a reviewer agree by construction.
 */
export function derivedFigures(agg: RefAggregate): { district: string; band: RefBand; vsCityPct: number | null }[] {
  const out: { district: string; band: RefBand; vsCityPct: number | null }[] = []
  for (const d of agg.districts) {
    d.cells.forEach((c, k) => {
      const top = agg.city.cells[k]
      const pct = c.status === 'published' && c.median !== null && top.status === 'published' && top.median !== null && top.median > 0
        ? Math.round(((c.median - top.median) / top.median) * 100)
        : null
      out.push({ district: d.slug, band: c.band, vsCityPct: pct })
    })
  }
  return out
}

// ───────────────────────────── export (CSV / JSON) ─────────────────────────────

export const REF_CSV_COLUMNS = [
  'revision', 'as_of', 'rules_version', 'floor', 'record', 'district_slug', 'district_name', 'part_of', 'band',
  'status', 'n', 'median_vnd_month', 'p25_vnd_month', 'p75_vnd_month',
] as const

const q = (v: string | number | null): string => {
  if (v === null) return ''
  const s = typeof v === 'string' && /^[=+\-@\t\r]/.test(v) ? `'${v}` : String(v)
  return /[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s
}

/**
 * The aggregate as CSV, long format: record = cell | row_total | excluded | supply. Every record carries revision, as_of, rules_version
 * and floor, so a row saved on its own still says which dated aggregate it belongs to. `parseReferenceCsv` reads it back.
 */
export function referenceCsv(agg: RefAggregate): string {
  const lines: string[] = [REF_CSV_COLUMNS.join(',')]
  const put = (record: string, slug: string, name: string, partOf: string | null, band: string, status: string, n: number | null, c?: RefCell) => {
    lines.push([agg.revision, agg.period.asOf, agg.rulesVersion, agg.floor, record, slug, name, partOf, band, status, n, c?.median ?? null, c?.p25 ?? null, c?.p75 ?? null].map(q).join(','))
  }
  for (const r of [agg.city, ...agg.districts]) {
    put('row_total', r.slug, r.nameEn, r.partOf, 'apartment', r.total.status, r.total.n)
    for (const c of r.cells) put('cell', r.slug, r.nameEn, r.partOf, c.band, c.status, c.n, c)
  }
  put('supply', 'all', 'Ho Chi Minh City', null, 'read', 'published', agg.supply.read)
  put('supply', 'all', 'Ho Chi Minh City', null, 'used', 'published', agg.supply.used)
  for (const k of EXCLUDED_ORDER) put('excluded', 'all', 'Ho Chi Minh City', null, k, 'published', agg.supply.excluded[k])
  return lines.join('\r\n') + '\r\n'
}

type Parsed = { revision: string; asOf: string; rulesVersion: number; floor: number; cells: Map<string, RefCell>; totals: Map<string, RefRow['total']>; supply: { read: number; used: number; excluded: Partial<RefExcluded> } }

function splitCsv(text: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []; let cur = ''; let inQ = false
  for (let i = 0; i < text.length; i++) {
    const ch = text[i]
    if (inQ) { if (ch === '"') { if (text[i + 1] === '"') { cur += '"'; i++ } else inQ = false } else cur += ch }
    else if (ch === '"') inQ = true
    else if (ch === ',') { row.push(cur); cur = '' }
    else if (ch === '\n') { row.push(cur.replace(/\r$/, '')); rows.push(row); row = []; cur = '' }
    else cur += ch
  }
  if (cur !== '' || row.length) { row.push(cur); rows.push(row) }
  return rows.filter((r) => r.length > 1)
}

/** Reads `referenceCsv` back into the figures a reviewer compares with the page. */
export function parseReferenceCsv(text: string): Parsed {
  const [head, ...body] = splitCsv(text)
  const col = (r: string[], name: (typeof REF_CSV_COLUMNS)[number]) => r[head.indexOf(name)] ?? ''
  const num = (s: string): number | null => (s === '' ? null : Number(s))
  const first = body[0]
  const out: Parsed = {
    revision: col(first, 'revision'), asOf: col(first, 'as_of'), rulesVersion: Number(col(first, 'rules_version')), floor: Number(col(first, 'floor')),
    cells: new Map(), totals: new Map(), supply: { read: 0, used: 0, excluded: {} },
  }
  for (const r of body) {
    const record = col(r, 'record'); const slug = col(r, 'district_slug'); const band = col(r, 'band'); const n = num(col(r, 'n'))
    if (record === 'cell') out.cells.set(`${slug}|${band}`, { band: band as RefBand, status: col(r, 'status') as RefStatus, n, median: num(col(r, 'median_vnd_month')), p25: num(col(r, 'p25_vnd_month')), p75: num(col(r, 'p75_vnd_month')) })
    else if (record === 'row_total') out.totals.set(slug, { status: col(r, 'status') as RefStatus, n })
    else if (record === 'supply') out.supply[band as 'read' | 'used'] = n ?? 0
    else if (record === 'excluded') out.supply.excluded[band as keyof RefExcluded] = n ?? 0
  }
  return out
}

// ───────────────────────────── freshness, correction summary, release control ─────────────────────────────

/** Release control (default OFF): the dated comparison, its export and the staff preview exist only with RENT_REFERENCE_ASSET=1. */
export const rentReferenceEnabled = (env: Record<string, string | undefined> = process.env): boolean => env.RENT_REFERENCE_ASSET === '1'

export const DEFAULT_STALE_DAYS = 45
export function staleDays(env: Record<string, string | undefined> = process.env): number {
  const n = Number(env.RENT_REFERENCE_STALE_DAYS)
  return Number.isInteger(n) && n >= 7 && n <= 400 ? n : DEFAULT_STALE_DAYS
}

export type Freshness = { state: 'fresh' | 'stale'; ageDays: number; asOf: string; limitDays: number }
/** Whole days between the aggregate's day and `now` (HCMC calendar days). Stale when older than the limit — shown, never silent. */
export function referenceFreshness(asOf: string, now: number, limitDays: number = staleDays()): Freshness {
  const t = Date.parse(`${asOf}T00:00:00Z`)
  const today = Date.parse(`${hcmcDay(new Date(now))}T00:00:00Z`)
  const ageDays = Number.isFinite(t) ? Math.max(0, Math.round((today - t) / 86_400_000)) : Infinity
  return { state: ageDays > limitDays ? 'stale' : 'fresh', ageDays, asOf, limitDays }
}

export type ReferenceMonitor = { level: 'ok' | 'warn' | 'none'; messages: string[] }
/** What staff should know: nothing approved, the approved one is stale, a newer computed revision waits for a person. */
export function monitorReference(input: { approved: RefAggregate | null; latest: RefAggregate | null; now: number; limitDays?: number }): ReferenceMonitor {
  const msgs: string[] = []
  if (!input.approved) return { level: 'none', messages: ['No revision is approved: the public page shows no dated comparison.'] }
  const f = referenceFreshness(input.approved.period.asOf, input.now, input.limitDays)
  if (f.state === 'stale') msgs.push(`The approved revision ${input.approved.revision} is ${f.ageDays} days old (limit ${f.limitDays}): the page shows it with a stale warning.`)
  if (input.latest && input.latest.revision !== input.approved.revision && input.latest.period.asOf >= input.approved.period.asOf) {
    msgs.push(`Revision ${input.latest.revision} (as of ${input.latest.period.asOf}) is computed and waits for approval.`)
  }
  return { level: msgs.length ? 'warn' : 'ok', messages: msgs }
}

export type RefChange = { cellsChanged: number; cellsTotal: number; readBefore: number; readAfter: number; usedBefore: number; usedAfter: number }
const cellKey = (agg: RefAggregate) => {
  const m = new Map<string, string>()
  for (const r of [agg.city, ...agg.districts]) {
    m.set(`${r.slug}|total`, `${r.total.status}:${r.total.n}`)
    for (const c of r.cells) m.set(`${r.slug}|${c.band}`, `${c.status}:${c.n}:${c.median}:${c.p25}:${c.p75}`)
  }
  return m
}
/** What changed between two revisions, as numbers (the page words them in both languages). */
export function describeChange(prev: RefAggregate, next: RefAggregate): RefChange {
  const a = cellKey(prev); const b = cellKey(next)
  let changed = 0
  for (const k of new Set([...a.keys(), ...b.keys()])) if (a.get(k) !== b.get(k)) changed++
  return { cellsChanged: changed, cellsTotal: new Set([...a.keys(), ...b.keys()]).size, readBefore: prev.supply.read, readAfter: next.supply.read, usedBefore: prev.supply.used, usedAfter: next.supply.used }
}
