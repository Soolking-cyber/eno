// WEEKLY OUTCOME COHORTS for Reach (task 08, producer half). PURE: no I/O, no clock reads (`now` is a parameter).
// Judges with src/lib/outcome-contract.ts (v1) and nothing else, so numerator and definition cannot drift.
//
// ONE SESSION DEFINITION, used for numerator AND denominator: a row of `outcome_session` = one browser tab-session that landed on a
// public eno.vn page with Analytics consent in force, not a crawler, not a staff browser (src/app/api/track/outcome/route.ts). The
// denominator counts those rows; every numerator counts actions CLAIMED BY those same rows (outcome_action.session_id). A visit
// without consent has no row, so it is in neither side (untracked, and not counted anywhere).
//
// CREDIT RULE: an action initiated in session S is credited to S's ORIGINAL week, once. Qualification matures for 7 days after the
// first delivered message; a late reply therefore raises the ORIGINAL week's qualified count and lowers its pending count.
// ⛔ The count is "distinct", never "events": one first valid listing per seller, one conversation per buyer-listing pair, however
// many sessions or retries claimed it (credited to the EARLIEST claiming session).

import { createHash } from 'node:crypto'
import {
  classifyConversation, firstValidListingBySeller, consentHeldAt,
  OUTCOME_CONTRACT_VERSION, QUALIFICATION_WINDOW_MS,
  type ConsentRecord, type ListingEvent, type MessageEvent, type Qualification, type SellerReply,
} from './outcome-contract'

export const EXPORT_SCHEMA_VERSION = '1.0.0'
export { OUTCOME_CONTRACT_VERSION }

/** An action must be initiated within this long after its session started, else it is not that session's action. */
export const ACTION_CREDIT_WINDOW_MS = 24 * 60 * 60 * 1000
/** Fixed offset: Vietnam has no DST. Weeks run Monday 00:00 to Sunday 24:00 in UTC+7 (GA4 property timezone is still unconfirmed, see ledger 07). */
export const WEEK_TZ_OFFSET_MS = 7 * 60 * 60 * 1000
const WEEK_MS = 7 * 24 * 60 * 60 * 1000
/** A week is mature once its last possible action (session end + credit window) has had its full 7-day qualification window. */
export const MATURITY_LAG_MS = ACTION_CREDIT_WINDOW_MS + QUALIFICATION_WINDOW_MS

/** Minimum eligible sessions in a published cell. No earlier policy exists in the repo; this is the conservative default. */
export const DEFAULT_MIN_CELL = 10
export const MIN_CELL_FLOOR = 5

export function minCellFromEnv(raw: string | undefined): number {
  const n = Number(raw)
  return Number.isInteger(n) && n >= MIN_CELL_FLOOR ? n : DEFAULT_MIN_CELL
}

// ───────────────────────── weeks ─────────────────────────

const pad = (n: number) => String(n).padStart(2, '0')

/** Start (ms epoch) of the Monday-00:00 UTC+7 week containing `t`. */
export function weekStartMs(t: number): number {
  const local = t + WEEK_TZ_OFFSET_MS
  const dayIdx = Math.floor(local / 86400000) // days since epoch (Thu 1970-01-01)
  const dow = (dayIdx + 3) % 7 // Mon=0
  return (dayIdx - dow) * 86400000 - WEEK_TZ_OFFSET_MS
}
/** 'YYYY-MM-DD' of that Monday (local date). */
export function weekKey(t: number): string {
  const d = new Date(weekStartMs(t) + WEEK_TZ_OFFSET_MS)
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`
}
export function weekStartFromKey(key: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(key)
  if (!m) return null
  const ms = Date.UTC(+m[1], +m[2] - 1, +m[3]) - WEEK_TZ_OFFSET_MS
  if (!Number.isFinite(ms) || weekKey(ms) !== key) return null // must be a real Monday
  return ms
}
export type WeekStatus = 'open' | 'maturing' | 'mature'
export function weekStatus(startMs: number, now: number): WeekStatus {
  const end = startMs + WEEK_MS
  if (now < end) return 'open'
  return now < end + MATURITY_LAG_MS ? 'maturing' : 'mature'
}
export const MAX_WEEKS_PER_REQUEST = 26

// ───────────────────────── inputs (what the loader supplies) ─────────────────────────

export type SessionRow = {
  id: string
  startedAt: number
  channel: string
  family: string
  lang: string
  market: string
  /** Defensive: loader rows are deleted on revoke, but a row that survives with a revocation is dropped here. */
  consent?: ConsentRecord | null
}

export type ListingClaim = { sessionId: string; initiatedAt: number; listingId: string; sellerId: string }
export type ConversationClaim = {
  sessionId: string
  initiatedAt: number
  /** Everything about the buyer-listing pair the loader read from the marketplace DB (opaque ids only). */
  messages: MessageEvent[]
  replies: SellerReply[]
  qualification?: Qualification | null
}
export type CohortInput = {
  sessions: SessionRow[]
  listingClaims: ListingClaim[]
  /** EVERY listing event of the claiming sellers (not only claimed ones), so "first" is judged against the seller's whole history. */
  sellerListings: ListingEvent[]
  conversationClaims: ConversationClaim[]
  now: number
}

export type Cell = {
  week: string
  channel: string
  family: string
  lang: string
  market: string
  eligibleSessions: number
  sessionsWithAction: number
  firstValidListings: number
  qualifiedConversations: number
  pendingConversations: number
  expiredConversations: number
}
const METRICS = ['eligibleSessions', 'sessionsWithAction', 'firstValidListings', 'qualifiedConversations', 'pendingConversations', 'expiredConversations'] as const

const cellKey = (c: Pick<Cell, 'week' | 'channel' | 'family' | 'lang' | 'market'>) => [c.week, c.channel, c.family, c.lang, c.market].join('\u001f')

const inCredit = (s: SessionRow, at: number) => at >= s.startedAt && at <= s.startedAt + ACTION_CREDIT_WINDOW_MS

// ───────────────────────── aggregation ─────────────────────────

/** Unsuppressed cells. NEVER export this directly: pass it through suppress(). */
export function aggregateCells(input: CohortInput): Cell[] {
  // Duplicate session rows (a double import / retry) collapse on id; a session that lost consent is not eligible.
  const sessions = new Map<string, SessionRow>()
  for (const s of input.sessions) {
    if (sessions.has(s.id)) continue
    if (s.consent !== undefined && !consentHeldAt(s.consent, s.startedAt)) continue
    sessions.set(s.id, s)
  }
  const cells = new Map<string, Cell>()
  const cellOf = (s: SessionRow): Cell => {
    const base = { week: weekKey(s.startedAt), channel: s.channel, family: s.family, lang: s.lang, market: s.market }
    const k = cellKey(base)
    let c = cells.get(k)
    if (!c) { c = { ...base, eligibleSessions: 0, sessionsWithAction: 0, firstValidListings: 0, qualifiedConversations: 0, pendingConversations: 0, expiredConversations: 0 }; cells.set(k, c) }
    return c
  }
  for (const s of sessions.values()) cellOf(s).eligibleSessions++

  const acting = new Set<string>() // session ids with a counted action

  // First valid public listing: judged over the seller's WHOLE history, credited to the earliest session that claimed that listing.
  const { firsts } = firstValidListingBySeller(input.sellerListings)
  const firstIds = new Set(firsts.map((f) => f.listingId))
  const claimBy = new Map<string, { s: SessionRow; at: number }>()
  for (const c of input.listingClaims) {
    if (!firstIds.has(c.listingId)) continue // a relisting / later listing is not "first"
    const s = sessions.get(c.sessionId)
    if (!s || !inCredit(s, c.initiatedAt)) continue
    const cur = claimBy.get(c.listingId)
    if (!cur || s.startedAt < cur.s.startedAt || (s.startedAt === cur.s.startedAt && s.id < cur.s.id)) claimBy.set(c.listingId, { s, at: c.initiatedAt })
  }
  for (const { s } of claimBy.values()) { cellOf(s).firstValidListings++; acting.add(s.id) }

  // Conversations: one per buyer-listing pair; earliest claiming session gets it.
  const pairs = new Map<string, { s: SessionRow; claim: ConversationClaim }>()
  for (const c of input.conversationClaims) {
    const s = sessions.get(c.sessionId)
    if (!s || !inCredit(s, c.initiatedAt)) continue
    const m0 = c.messages[0]
    if (!m0) continue
    const key = `${m0.buyerId}|${m0.listingId}`
    const cur = pairs.get(key)
    if (!cur || s.startedAt < cur.s.startedAt || (s.startedAt === cur.s.startedAt && s.id < cur.s.id)) pairs.set(key, { s, claim: c })
  }
  for (const { s, claim } of pairs.values()) {
    const v = classifyConversation({ messages: claim.messages, replies: claim.replies, qualification: claim.qualification, now: input.now })
    const cell = cellOf(s)
    if (v.status === 'qualified') { cell.qualifiedConversations++; acting.add(s.id) }
    else if (v.status === 'pending') { cell.pendingConversations++; acting.add(s.id) }
    else if (v.status === 'expired') { cell.expiredConversations++; acting.add(s.id) }
    // excluded / no_contact: never counted, never pending
  }
  for (const id of acting) cellOf(sessions.get(id) as SessionRow).sessionsWithAction++

  return [...cells.values()].sort(compareCells)
}

export function compareCells(a: Cell, b: Cell): number {
  return cellKey(a) < cellKey(b) ? -1 : cellKey(a) > cellKey(b) ? 1 : 0
}

// ───────────────────────── suppression (primary + complementary) ─────────────────────────

export type OtherBucket = Omit<Cell, 'channel' | 'family' | 'lang' | 'market'> & { channel: 'other'; family: 'other'; lang: 'other'; market: 'other'; mergedCells: number }
export type WeekPublication = {
  week: string
  cells: Cell[]
  /** All cells that were folded away (small ones plus any complementary ones), only when it is itself safe to publish. */
  other: OtherBucket | null
  /** True when every session of the week is accounted for by `cells` + `other` (so a week total may be shown). */
  complete: boolean
  /** True when some cells exist that cannot be shown or merged (week too small): publish nothing for them, and say so. */
  withheldSmallWeek: boolean
}

function sum(cells: Cell[], week: string): OtherBucket {
  const o = { week, channel: 'other', family: 'other', lang: 'other', market: 'other', mergedCells: cells.length } as OtherBucket
  for (const m of METRICS) o[m] = cells.reduce((a, c) => a + c[m], 0)
  return o
}

/**
 * Per week: a cell with fewer than `k` eligible sessions is folded into an "other" bucket. Folding alone is not enough:
 * if only one cell were folded (or the bucket stayed below k), subtracting the published cells from a known total would reveal
 * it. So the smallest published cells are folded in too until the bucket has at least 2 cells and at least k sessions. If the
 * whole week cannot reach that, the bucket is withheld and the week publishes no total (`complete:false`).
 * Metrics in a published cell are the cell's own; the k rule is on the DENOMINATOR (sessions), the standard cell-size rule.
 */
export function suppress(cells: Cell[], k: number): WeekPublication[] {
  const byWeek = new Map<string, Cell[]>()
  for (const c of cells) { if (!byWeek.has(c.week)) byWeek.set(c.week, []); byWeek.get(c.week)!.push(c) }
  const out: WeekPublication[] = []
  for (const week of [...byWeek.keys()].sort()) {
    const all = byWeek.get(week)!
    const keep = all.filter((c) => c.eligibleSessions >= k).sort((a, b) => a.eligibleSessions - b.eligibleSessions || compareCells(a, b))
    const folded = all.filter((c) => c.eligibleSessions < k)
    const total = () => folded.reduce((a, c) => a + c.eligibleSessions, 0)
    while (folded.length > 0 && (folded.length < 2 || total() < k) && keep.length > 0) folded.push(keep.shift() as Cell)
    const bucketOk = folded.length >= 2 && total() >= k
    out.push({
      week,
      cells: keep.sort(compareCells),
      other: folded.length > 0 && bucketOk ? sum(folded, week) : null,
      complete: folded.length === 0 || bucketOk,
      withheldSmallWeek: folded.length > 0 && !bucketOk,
    })
  }
  return out
}

// ───────────────────────── the export document ─────────────────────────

export type WeekMeta = {
  week: string
  start: string
  end: string
  status: WeekStatus
  /** From this instant the week's qualification numbers are final. */
  matureAt: string
  trackedSessions: number | null
  smallCellsFoldedInto: 'other' | 'none' | 'withheld'
}

export type ExportRow = Cell | OtherBucket

export type ExportDoc = {
  schemaVersion: string
  contractVersion: string
  snapshot: string
  generatedAt: string
  window: { from: string; toExclusive: string; weeks: string[]; timezone: 'UTC+07:00'; weekStartsOn: 'monday' }
  definitions: {
    session: string
    action: string
    creditRule: string
    qualification: string
    untracked: string
    minCellSessions: number
  }
  coverage: { consentRequired: true; untrackedVisits: 'not_counted'; sessionCreditWindowHours: number }
  weeks: WeekMeta[]
  rows: ExportRow[]
}

const iso = (ms: number) => new Date(ms).toISOString()

export function buildExport(input: { publications: WeekPublication[]; weekKeys: string[]; from: number; toExclusive: number; k: number; now: number }): ExportDoc {
  const rows: ExportRow[] = []
  const weeks: WeekMeta[] = []
  const pubBy = new Map(input.publications.map((p) => [p.week, p]))
  for (const wk of input.weekKeys) {
    const start = weekStartFromKey(wk) as number
    const p = pubBy.get(wk)
    if (p) { rows.push(...p.cells); if (p.other) rows.push(p.other) }
    const shown = p ? p.cells.reduce((a, c) => a + c.eligibleSessions, 0) + (p.other?.eligibleSessions ?? 0) : 0
    weeks.push({
      week: wk,
      start: iso(start),
      end: iso(start + WEEK_MS),
      status: weekStatus(start, input.now),
      matureAt: iso(start + WEEK_MS + MATURITY_LAG_MS),
      trackedSessions: p ? (p.complete ? shown : null) : 0,
      smallCellsFoldedInto: !p ? 'none' : p.other ? 'other' : p.withheldSmallWeek ? 'withheld' : 'none',
    })
  }
  const body = {
    schemaVersion: EXPORT_SCHEMA_VERSION,
    contractVersion: OUTCOME_CONTRACT_VERSION,
    window: { from: iso(input.from), toExclusive: iso(input.toExclusive), weeks: input.weekKeys, timezone: 'UTC+07:00' as const, weekStartsOn: 'monday' as const },
    definitions: {
      session: 'One browser tab-session that landed on a public eno.vn page with analytics consent in force; crawlers and staff browsers excluded. Numerator and denominator both count these.',
      action: 'First valid public listing (one per seller, ever) or a delivered first message to a seller (one per buyer-listing pair). Excluded actors never count.',
      creditRule: `An action is credited once, to the week of the session that initiated it (within ${ACTION_CREDIT_WINDOW_MS / 3600000}h of landing). Qualification matures for 7 days and updates that original week.`,
      qualification: 'A seller substantive reply or confirmation within 7 days (inclusive) of the first delivered message. pendingConversations are still inside the window; expiredConversations are not misses of a week still open.',
      untracked: 'Visits without analytics consent are neither counted nor identified.',
      minCellSessions: input.k,
    },
    coverage: { consentRequired: true as const, untrackedVisits: 'not_counted' as const, sessionCreditWindowHours: ACTION_CREDIT_WINDOW_MS / 3600000 },
    weeks,
    rows,
  }
  // The snapshot digest ignores generatedAt: the same data gives the same snapshot (ETag), a changed number gives a new one.
  const snapshot = createHash('sha256').update(JSON.stringify(body)).digest('hex').slice(0, 32)
  return { ...body, snapshot, generatedAt: iso(input.now) }
}

// ───────────────────────── pagination ─────────────────────────

export const DEFAULT_PAGE = 200
export const MAX_PAGE = 500

export function encodeCursor(offset: number, snapshot: string): string {
  return Buffer.from(JSON.stringify({ o: offset, s: snapshot })).toString('base64url')
}
export function decodeCursor(raw: string | null | undefined): { offset: number; snapshot: string } | null {
  if (!raw) return null
  try {
    const j = JSON.parse(Buffer.from(raw, 'base64url').toString('utf8')) as { o?: unknown; s?: unknown }
    if (typeof j.o === 'number' && Number.isInteger(j.o) && j.o >= 0 && typeof j.s === 'string') return { offset: j.o, snapshot: j.s }
  } catch { /* fall through */ }
  return null
}

export function pageRows<T>(rows: T[], offset: number, limit: number): { page: T[]; next: number | null } {
  const page = rows.slice(offset, offset + limit)
  return { page, next: offset + limit < rows.length ? offset + limit : null }
}

/** Parse + bound the requested range: `from`/`to` are Monday keys (inclusive); at most 26 weeks; never the future beyond the current week. */
export function resolveRange(q: { from?: string | null; to?: string | null }, now: number): { ok: true; weekKeys: string[]; from: number; toExclusive: number } | { ok: false; error: string } {
  const curStart = weekStartMs(now)
  const toStart = q.to ? weekStartFromKey(q.to) : curStart
  const fromStart = q.from ? weekStartFromKey(q.from) : toStart === null ? null : toStart - 7 * WEEK_MS
  if (toStart === null || fromStart === null) return { ok: false, error: 'bad_week' }
  if (fromStart > toStart) return { ok: false, error: 'bad_range' }
  if (toStart > curStart) return { ok: false, error: 'future_week' }
  const n = Math.round((toStart - fromStart) / WEEK_MS) + 1
  if (n > MAX_WEEKS_PER_REQUEST) return { ok: false, error: 'range_too_long' }
  const weekKeys: string[] = []
  for (let i = 0; i < n; i++) weekKeys.push(weekKey(fromStart + i * WEEK_MS))
  return { ok: true, weekKeys, from: fromStart, toExclusive: toStart + WEEK_MS }
}
