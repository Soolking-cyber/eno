// RENTAL JOURNEY MEASUREMENT (task 18) — qualified conversations, response time, confirmed bookings, unavailable offers, empty results and
// duplicate contacts for HCMC rentals, from records that exist, by the task 07 outcome contract.
// ⛔ PURE CORE (summariseJourney) + one read (loadJourneyInput) over a `Sql` seam, so tests can use a scratch `_it` database or a fake.
// ⛔ AGGREGATE ONLY: cells of week x district x kind of home with a minimum size and complementary folding; no id, name, message text,
//    budget or URL leaves this module. Nothing here writes.
// ⛔ NOTHING IS INVENTED: a viewing has no record in eno.vn (no table, no message kind), so it is reported as not recorded, never 0.
//    A confirmed booking is the seller's DealConfirmation (kind rental, confirmed, not revoked). Empty results come only from consented
//    sessions' beacons (rental_journey_event); where that table is absent they are `null`, not 0.
import { classifyConversation, isSubstantiveReply, pairKey, summariseConversations, type ConversationVerdict, type MessageEvent, type SellerReply } from './outcome-contract'
import { weekKey } from './outcome-cohorts'
import { apartmentBand, apartmentType, assignDistrict, bedroomCount } from './rent-index'
import type { Sql } from './outcome-store'

/** 1.1.0 (minor, additive): small cells are folded PER WEEK (`otherByWeek`, `withheldWeeks`); the v1.0 window-wide `other` stays in the shape but is always null. */
export const JOURNEY_METRICS_VERSION = '1.1.0'
const MAX_ROWS = 50_000
const UNAVAILABLE_STATUSES = ['expired', 'stale', 'sold']

export type JourneyConv = {
  conversationId: string
  buyerId: string
  listingId: string
  sellerId: string
  district: string | null
  kind: string
  listingStatus: string
  /** Buyer messages (delivered) and the seller's replies, ms epoch. */
  messages: MessageEvent[]
  replies: SellerReply[]
  confirmedBooking: boolean
  /** Tab-sessions that tapped contact on this thread; null when sessions are not captured at all. */
  contactSessions: number | null
}

export type JourneyCell = {
  week: string
  district: string
  kind: string
  contacts: number
  qualified: number
  pending: number
  expired: number
  /** Median hours from the first delivered message to the seller's first reply, over `answered` threads; null with none. */
  medianResponseHours: number | null
  answered: number
  confirmedBookings: number
  unavailableOffers: number
  /** Extra contacts on a thread that already had one (same buyer, same listing): ignored, and their qualification stays with the original. null = sessions not captured. */
  duplicateContacts: number | null
  emptyResults: number | null
}

export type JourneyOther = Omit<JourneyCell, 'district' | 'kind'> & { mergedCells: number }

export type JourneyReport = {
  version: string
  cells: JourneyCell[]
  /** Retired in 1.1.0 (a window-wide bucket can be differenced across overlapping windows): always null. */
  other: null
  /** Per week: cells under the floor merged (with that week's smallest published ones until it has >= 2 cells and >= floor contacts). A week that cannot be made safe is in withheldWeeks instead. */
  otherByWeek: JourneyOther[]
  /** Weeks that had small cells which cannot be combined safely: nothing of those cells is published. */
  withheldWeeks: string[]
  floor: number
  viewings: { recorded: false; reason: string }
  notes: string[]
}

const median = (xs: number[]): number | null => {
  if (!xs.length) return null
  const s = [...xs].sort((a, b) => a - b)
  const m = s.length >> 1
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2
}

type Acc = Omit<JourneyCell, 'medianResponseHours'> & { responseMs: number[] }
const blank = (week: string, district: string, kind: string): Acc => ({
  week, district, kind, contacts: 0, qualified: 0, pending: 0, expired: 0, answered: 0, responseMs: [],
  confirmedBookings: 0, unavailableOffers: 0, duplicateContacts: 0, emptyResults: 0,
})

export function summariseJourney(
  convs: readonly JourneyConv[],
  empties: readonly { week: string; district: string; kind: string; n: number }[] | null,
  opts: { now: number; floor: number; sessionsCaptured: boolean },
): JourneyReport {
  // ONE thread per buyer-listing pair: the earliest first contact is the original; a later claim of the same pair is a duplicate.
  const byPair = new Map<string, JourneyConv[]>()
  for (const c of convs) {
    const k = pairKey(c.buyerId, c.listingId)
    byPair.set(k, [...(byPair.get(k) ?? []), c])
  }
  const cells = new Map<string, Acc>()
  const cell = (week: string, d: string, kind: string) => {
    const k = `${week}|${d}|${kind}`
    let a = cells.get(k)
    if (!a) { a = blank(week, d, kind); cells.set(k, a) }
    return a
  }
  for (const group of byPair.values()) {
    const anchorOf = (c: JourneyConv) => Math.min(...c.messages.filter((m) => m.deliveredAt != null).map((m) => m.deliveredAt as number), Infinity)
    const ordered = [...group].sort((a, b) => anchorOf(a) - anchorOf(b))
    const original = ordered[0]
    // Verdicts for every claim; summariseConversations keeps the earliest qualification per pair.
    const verdicts: ConversationVerdict[] = ordered.map((c) => classifyConversation({ messages: c.messages, replies: c.replies, now: opts.now }))
    const sum = summariseConversations(verdicts)
    const v = sum.qualified[0] ?? sum.pending[0] ?? sum.expired[0]
    if (!v || v.anchorAt == null) continue // excluded or never delivered: not a contact
    // The ORIGINAL's cohort: the week of the FIRST contact. A duplicate is ignored as a contact, but a qualification it carries is credited here.
    const originalAnchor = Math.min(...verdicts.map((x) => x.anchorAt ?? Infinity))
    const a = cell(weekKey(originalAnchor), original.district ?? 'unknown', original.kind)
    a.contacts++
    if (v.status === 'qualified') a.qualified++
    else if (v.status === 'pending') a.pending++
    else a.expired++
    const firstReply = original.replies.filter((r) => !r.automated && r.kind !== 'system' && r.at >= originalAnchor).map((r) => r.at).sort((x, y) => x - y)[0]
    if (firstReply !== undefined) { a.answered++; a.responseMs.push(firstReply - originalAnchor) }
    if (original.confirmedBooking) a.confirmedBookings++
    if (UNAVAILABLE_STATUSES.includes(original.listingStatus) && v.status !== 'qualified') a.unavailableOffers++
    if (opts.sessionsCaptured) {
      const sessions = group.reduce((n, c) => n + (c.contactSessions ?? 0), 0)
      a.duplicateContacts = (a.duplicateContacts ?? 0) + (group.length - 1) + Math.max(0, sessions - group.length)
    } else a.duplicateContacts = null
  }
  for (const e of empties ?? []) {
    const a = cell(e.week, e.district || 'unknown', e.kind || 'any')
    a.emptyResults = (a.emptyResults ?? 0) + e.n
  }
  const finish = (a: Acc): JourneyCell => {
    const { responseMs, ...rest } = a
    const m = median(responseMs)
    return { ...rest, medianResponseHours: m === null ? null : Math.round((m / 3_600_000) * 10) / 10, emptyResults: empties === null ? null : a.emptyResults, duplicateContacts: opts.sessionsCaptured ? a.duplicateContacts : null }
  }
  const all = [...cells.values()].sort((a, b) => a.week.localeCompare(b.week) || a.district.localeCompare(b.district) || a.kind.localeCompare(b.kind))
  // Suppression, the rule of outcome-cohorts.suppress(), PER WEEK: a cell with fewer than `floor` contacts is folded into that WEEK's `other`;
  // folding alone is not enough (subtracting the published cells from a known total would give a lone small cell back), so the smallest
  // published cells of the same week join it until the bucket has at least 2 cells AND at least `floor` contacts. Cells with no contact
  // (empty results only) count as small but add nothing to the bucket's contacts. If the week cannot reach that, its `other` is WITHHELD
  // (listed in `withheldWeeks`) and its small cells are not published.
  // ⛔ PER WEEK, never across the requested window: a window-wide bucket changes with `from`/`to`, so two overlapping windows could be
  // subtracted to isolate one small cell. A week's cells, bucket and withholding depend on that week alone.
  const byWeek = new Map<string, Acc[]>()
  for (const a of all) byWeek.set(a.week, [...(byWeek.get(a.week) ?? []), a])
  const sumOf = (xs: Acc[], f: (a: Acc) => number | null): number | null => (xs.some((a) => f(a) === null) ? null : xs.reduce((n, a) => n + (f(a) as number), 0))
  const published: Acc[] = []
  const otherByWeek: JourneyOther[] = []
  const withheldWeeks: string[] = []
  for (const week of [...byWeek.keys()].sort()) {
    const cellsOfWeek = byWeek.get(week) as Acc[]
    const keep = cellsOfWeek.filter((a) => a.contacts >= opts.floor).sort((a, b) => a.contacts - b.contacts || a.district.localeCompare(b.district) || a.kind.localeCompare(b.kind))
    const folded = cellsOfWeek.filter((a) => a.contacts < opts.floor)
    const contactsIn = () => folded.reduce((n, a) => n + a.contacts, 0)
    while (folded.length > 0 && (folded.length < 2 || contactsIn() < opts.floor) && keep.length > 0) folded.push(keep.shift() as Acc)
    const bucketOk = folded.length >= 2 && contactsIn() >= opts.floor
    published.push(...keep)
    if (folded.length === 0) continue
    if (!bucketOk) { withheldWeeks.push(week); continue }
    otherByWeek.push({
      week, mergedCells: folded.length,
      contacts: sumOf(folded, (a) => a.contacts) as number, qualified: sumOf(folded, (a) => a.qualified) as number,
      pending: sumOf(folded, (a) => a.pending) as number, expired: sumOf(folded, (a) => a.expired) as number,
      answered: sumOf(folded, (a) => a.answered) as number, medianResponseHours: null,
      confirmedBookings: sumOf(folded, (a) => a.confirmedBookings) as number, unavailableOffers: sumOf(folded, (a) => a.unavailableOffers) as number,
      duplicateContacts: opts.sessionsCaptured ? sumOf(folded, (a) => a.duplicateContacts) : null,
      emptyResults: empties === null ? null : sumOf(folded, (a) => a.emptyResults),
    })
  }
  published.sort((a, b) => a.week.localeCompare(b.week) || a.district.localeCompare(b.district) || a.kind.localeCompare(b.kind))
  const withheld = withheldWeeks.length > 0
  return {
    version: JOURNEY_METRICS_VERSION,
    cells: published.map(finish),
    other: null, // v1.0 window-wide bucket: retired in 1.1.0 (see otherByWeek); always null so a v1 reader shows no window-level line
    otherByWeek,
    withheldWeeks,
    floor: opts.floor,
    viewings: { recorded: false, reason: 'eno.vn keeps no record of a viewing: only the seller confirmation of a rental (confirmedBookings) exists.' },
    notes: [
      'A contact counts once per buyer-listing pair, in the week of the first delivered message; a later reply or duplicate is credited to that original week.',
      'Qualified = a substantive seller reply or a confirmed qualification inside 7 days (outcome contract v1). Pending is not a miss.',
      ...(withheld ? [`Some cells are below the floor and too few to be combined safely: they are withheld for the weeks in withheldWeeks, not shown as zero.`] : []),
      opts.sessionsCaptured ? 'Duplicate contacts: extra threads or extra consented sessions on one pair; ignored.' : 'Duplicate contacts and empty results are null: tab-sessions are not captured on this deployment.',
    ],
  }
}

/** Kind-of-home label of a listing, in the rent check's words. */
export function journeyKindOf(subcategory: string | null, attributes: string | null): string {
  if (subcategory === 'house-rental') return 'house'
  if (subcategory === 'room-rental') return 'room'
  return apartmentBand(bedroomCount(attributes), apartmentType(attributes)) ?? 'apartment'
}

type ConvRow = { id: string; listingId: string; buyerProfileId: string; sellerId: string; sellerProfileId: string | null; ownerId: string | null; district: string | null; subcategorySlug: string | null; attributes: string | null; status: string }

/** Read the HCMC rental threads started in [from, toExclusive) (ms). Bounded; read-only. */
export async function loadJourneyInput(sql: Sql, range: { from: number; toExclusive: number }): Promise<{ convs: JourneyConv[]; empties: { week: string; district: string; kind: string; n: number }[] | null; sessionsCaptured: boolean }> {
  const rows = await sql.query<ConvRow>(
    `SELECT c.id, c."listingId", c."buyerProfileId", c."sellerId", c."sellerProfileId", s."ownerId", l.district, l."subcategorySlug", l.attributes, l.status
       FROM "Conversation" c
       JOIN "Listing" l ON l.id = c."listingId"
       JOIN "Category" cat ON cat.id = l."categoryId"
       JOIN "Seller" s ON s.id = c."sellerId"
      WHERE cat.slug = 'rentals' AND (l.city ILIKE '%Ho Chi Minh%' OR l.location ILIKE '%Ho Chi Minh%')
        AND c."createdAt" >= $1 AND c."createdAt" < $2
      ORDER BY c."createdAt" LIMIT ${MAX_ROWS}`,
    [new Date(range.from), new Date(range.toExclusive)],
  )
  const ids = rows.map((r) => r.id)
  const msgs = ids.length
    ? await sql.query<{ id: string; conversationId: string; senderProfileId: string; body: string; kind: string; createdAt: Date }>(
        `SELECT id, "conversationId", "senderProfileId", body, kind, "createdAt" FROM "Message" WHERE "conversationId" = ANY($1::text[]) AND "deletedAt" IS NULL ORDER BY "createdAt" LIMIT ${MAX_ROWS}`, [ids])
    : []
  const byConv = new Map<string, typeof msgs>()
  for (const m of msgs) byConv.set(m.conversationId, [...(byConv.get(m.conversationId) ?? []), m])

  let booked = new Set<string>()
  if (ids.length) {
    try {
      const b = await sql.query<{ conversationId: string }>(
        `SELECT "conversationId" FROM "DealConfirmation" WHERE "conversationId" = ANY($1::text[]) AND kind = 'rental' AND "confirmedAt" IS NOT NULL AND "revokedAt" IS NULL`, [ids])
      booked = new Set(b.map((x) => x.conversationId))
    } catch { /* table not present: no bookings are known, none are claimed */ }
  }

  let sessionsCaptured = true
  const sessions = new Map<string, number>()
  if (ids.length) {
    try {
      const s = await sql.query<{ conversation_id: string; n: number }>(
        `SELECT conversation_id, count(DISTINCT session_id)::int AS n FROM outcome_action WHERE kind = 'contact' AND conversation_id = ANY($1::text[]) GROUP BY conversation_id`, [ids])
      for (const x of s) sessions.set(x.conversation_id, x.n)
    } catch { sessionsCaptured = false }
  }

  const convs: JourneyConv[] = rows.map((r) => {
    const all = byConv.get(r.id) ?? []
    const sellerOwner = r.sellerProfileId ?? r.ownerId
    const buyer: MessageEvent[] = all.filter((m) => m.senderProfileId === r.buyerProfileId)
      .map((m) => ({ messageId: m.id, conversationId: r.id, buyerId: r.buyerProfileId, sellerId: r.ownerId ?? r.sellerId, listingId: r.listingId, deliveredAt: new Date(m.createdAt).getTime() }))
    if (!buyer.length) buyer.push({ messageId: `none:${r.id}`, buyerId: r.buyerProfileId, sellerId: r.ownerId ?? r.sellerId, listingId: r.listingId, deliveredAt: null })
    const replies: SellerReply[] = all.filter((m) => sellerOwner && m.senderProfileId === sellerOwner).map((m) => ({ at: new Date(m.createdAt).getTime(), body: m.body, kind: m.kind }))
    return {
      conversationId: r.id, buyerId: r.buyerProfileId, listingId: r.listingId, sellerId: r.sellerId,
      district: assignDistrict(r.district), kind: journeyKindOf(r.subcategorySlug, r.attributes), listingStatus: r.status,
      messages: buyer, replies, confirmedBooking: booked.has(r.id), contactSessions: sessionsCaptured ? sessions.get(r.id) ?? 0 : null,
    }
  })

  let empties: { week: string; district: string; kind: string; n: number }[] | null = null
  try {
    const e = await sql.query<{ at: Date; district: string; band: string }>(
      `SELECT at, district, band FROM rental_journey_event WHERE kind = 'empty_result' AND at >= $1 AND at < $2 LIMIT ${MAX_ROWS}`,
      [new Date(range.from), new Date(range.toExclusive)])
    const m = new Map<string, number>()
    for (const x of e) { const k = `${weekKey(new Date(x.at).getTime())}|${x.district}|${x.band}`; m.set(k, (m.get(k) ?? 0) + 1) }
    empties = [...m.entries()].map(([k, n]) => { const [week, district, kind] = k.split('|'); return { week, district, kind, n } })
  } catch { empties = null }
  return { convs, empties, sessionsCaptured }
}

export async function rentalJourneyReport(sql: Sql, range: { from: number; toExclusive: number; now: number; floor: number }): Promise<JourneyReport> {
  const i = await loadJourneyInput(sql, range)
  return summariseJourney(i.convs, i.empties, { now: range.now, floor: range.floor, sessionsCaptured: i.sessionsCaptured })
}
export { isSubstantiveReply }
