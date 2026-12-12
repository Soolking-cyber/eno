// OUTCOME CONTRACT v1 — what eno.vn counts as a marketplace outcome, and the pure rules that decide it.
// Doc: docs/outcome-contract.md. Task 08 (weekly organic cohorts) classifies and deduplicates with THESE functions
// and nothing else, so the numerator never drifts from the definition.
//
// ⛔ PURE: no I/O, no clock reads (every function takes `now`/timestamps), no Prisma, no browser globals. The
// caller loads rows; this file only judges them.
// ⛔ PRIVACY: nothing here accepts, returns or keys on a search query, an email, a phone or a name. Ids are the
// marketplace's own opaque ids and never leave eno.vn (task 08 exports aggregate cells only).
// ⛔ NOT REVENUE: an opening click, a contact or a listing price is never money. `value` on GA events is a listing
// price for GA's item reports and is never summed as revenue.

import { isBotUserAgent } from './bot-ua'

export const OUTCOME_CONTRACT_VERSION = '1.0.0'

/** The proposed business defaults (spec task 07). Change them here only with the owners' sign-off + a version bump. */
export const QUALIFICATION_WINDOW_MS = 7 * 24 * 60 * 60 * 1000
/** A seller reply shorter than this (letters/digits only) is a nudge, not an answer. */
export const SUBSTANTIVE_MIN_CHARS = 10

// ───────────────────────── GA4 events → real success states ─────────────────────────

export type GaEventName = 'view_item' | 'search' | 'generate_lead' | 'post_listing'

export type EventSpec = {
  /** The state that must be TRUE before the event fires (never a click). */
  successState: string
  /** Where it fires today. */
  firedFrom: string
  actor: 'buyer' | 'visitor' | 'seller'
  /** Who answers for the definition. */
  owner: string
  dedup: string
  exclusions: string
}

export const GA_EVENT_SUCCESS_STATES: Record<GaEventName, EventSpec> = {
  view_item: {
    successState: 'A public listing detail page rendered in a browser (the server only renders public rows) and TrackView mounted.',
    firedFrom: 'src/components/marketplace/track-view.tsx → analytics.trackViewListing',
    actor: 'visitor',
    owner: 'Growth lead',
    dedup: 'Once per listing id per mounted TrackView (ref guard); the server view counter dedups per tab and per IP+listing.',
    exclusions: 'No consent, non-production host, staff browser (ga()), crawlers never run it; seller own views are dropped by the view counter, not by GA.',
  },
  search: {
    successState: 'A settled query (debounced, 2+ characters) whose /api/listings response arrived.',
    firedFrom: 'src/components/marketplace/listings-explorer.tsx → analytics.trackSearch',
    actor: 'visitor',
    owner: 'Growth lead',
    dedup: 'Once per distinct settled term (lastTrackedSearch ref).',
    exclusions: 'Same consent/host/staff gate as every GA event. The term stays inside GA search_term; it is NEVER joined to a person, a session export or a cohort (redactSearchEvent).',
  },
  generate_lead: {
    successState: 'POST /api/conversations answered 200 with created:true AND a delivered first message (message not null, no `held`). Opening a thread without sending is not a contact.',
    firedFrom: 'src/app/[lang]/messages/pending/page.tsx → analytics.trackContactSeller',
    actor: 'buyer',
    owner: 'Marketplace owner',
    dedup: 'The server answers created:true once per buyer–listing thread (unique constraint); a retry or second tap answers created:false.',
    exclusions: 'A GA lead is a CONTACT, not a qualified conversation: qualification is decided server-side by classifyConversation. Visa threads answer created:false.',
  },
  post_listing: {
    successState: 'POST /api/listings answered 201 with verified:true and no `held`: a PUBLIC listing. A row held for a licence or store-review check answers verified:false and is not a post yet.',
    firedFrom: 'src/components/marketplace/post-wizard.tsx → analytics.trackPostListing',
    actor: 'seller',
    owner: 'Marketplace owner',
    dedup: 'GA counts every public post; the seller-level "first valid public listing" is deduplicated server-side by firstValidListingBySeller.',
    exclusions: 'Held, rejected or removed rows; staff browsers; no consent. Edits never fire it.',
  },
}

// ───────────────────────── consent ─────────────────────────

export type ConsentState = 'granted' | 'declined' | 'revoked' | 'unanswered'

export type ConsentRecord = {
  /** Analytics purpose (consent v2 `a`) answer now. */
  state: ConsentState
  /** ms epoch the purpose was last granted, if ever. */
  grantedAt?: number | null
  /** ms epoch it was withdrawn, if it was. */
  revokedAt?: number | null
}

export type ConsentDecision = {
  /** GA / client analytics events may be sent. */
  sendAnalytics: boolean
  /** The 180-day first-touch cookie may exist. */
  persistFirstTouch: boolean
  /** A stored first-touch must be deleted now. */
  purgeFirstTouch: boolean
  /** A marketplace outcome may be tied to this person's acquisition (attribution), as opposed to counted unattributed. */
  attributable: boolean
}

/** Silence is never a yes; declined and revoked behave the same from the moment of the answer. */
export function consentDecision(c: ConsentRecord | null | undefined): ConsentDecision {
  const on = !!c && c.state === 'granted'
  return { sendAnalytics: on, persistFirstTouch: on, purgeFirstTouch: !on, attributable: on }
}

/**
 * Was analytics consent in force AT `at`? Revocation is not retroactive for a past event the visitor
 * consented to, but nothing at or after `revokedAt` is trackable, and an event before the first grant never was.
 */
export function consentHeldAt(c: ConsentRecord | null | undefined, at: number): boolean {
  if (!c || c.state === 'declined' || c.state === 'unanswered' || c.grantedAt == null) return false
  if (c.state === 'revoked' && c.revokedAt == null) return false
  if (at < c.grantedAt) return false
  // A re-grant is a new `grantedAt` later than `revokedAt`; only a revoke that came after the grant closes the window.
  if (c.revokedAt != null && c.revokedAt >= c.grantedAt && at >= c.revokedAt) return false
  return true
}

// ───────────────────────── exclusions ─────────────────────────

export type ExclusionReason =
  | 'self_contact'
  | 'bot'
  | 'staff'
  | 'test'
  | 'rejected_item'
  | 'retry'
  | 'spam'
  | 'not_public'
  | 'not_delivered'

export type ActorFlags = {
  /** User agent of the request that created the event, when known. */
  userAgent?: string | null
  isStaff?: boolean
  /** Synthetic / preview / test account or host. */
  isTest?: boolean
  /** Flagged by moderation / the spam filters. */
  isSpam?: boolean
}

export function actorExclusion(a: ActorFlags): ExclusionReason | null {
  if (a.isStaff) return 'staff'
  if (a.isTest) return 'test'
  if (a.userAgent && isBotUserAgent(a.userAgent)) return 'bot'
  if (a.isSpam) return 'spam'
  return null
}

// ───────────────────────── first valid public listing (one per seller) ─────────────────────────

export type ListingState = 'public' | 'held' | 'rejected' | 'removed' | 'draft'

export type ListingEvent = ActorFlags & {
  sellerId: string
  listingId: string
  /** ms epoch the listing became PUBLIC (server-confirmed activation), not when the form was opened. */
  publicAt: number
  state: ListingState
  /** An idempotency key shared by retries of the same publish (e.g. the publish-attempt id). */
  attemptKey?: string | null
}

export type Classified<T> = { counted: boolean; reason: ExclusionReason | null; event: T }

export function classifyListingEvent(e: ListingEvent): Classified<ListingEvent> {
  const x = actorExclusion(e)
  if (x) return { counted: false, reason: x, event: e }
  if (e.state === 'rejected' || e.state === 'removed') return { counted: false, reason: 'rejected_item', event: e }
  if (e.state !== 'public') return { counted: false, reason: 'not_public', event: e }
  return { counted: true, reason: null, event: e }
}

/**
 * ONE first valid public listing per seller: the earliest counted `publicAt` (ties: lowest listingId, so the
 * answer never depends on input order). Retries (same attemptKey) and relisting never add a second one.
 * Returns the winners plus every dropped event with its reason.
 */
export function firstValidListingBySeller(events: readonly ListingEvent[]): {
  firsts: ListingEvent[]
  dropped: Classified<ListingEvent>[]
} {
  const dropped: Classified<ListingEvent>[] = []
  const valid: ListingEvent[] = []
  const seenAttempt = new Set<string>()
  const ordered = [...events].sort((a, b) => a.publicAt - b.publicAt || a.listingId.localeCompare(b.listingId))
  for (const e of ordered) {
    const c = classifyListingEvent(e)
    if (!c.counted) { dropped.push(c); continue }
    if (e.attemptKey) {
      const k = `${e.sellerId}|${e.attemptKey}`
      if (seenAttempt.has(k)) { dropped.push({ counted: false, reason: 'retry', event: e }); continue }
      seenAttempt.add(k)
    }
    valid.push(e)
  }
  const bySeller = new Map<string, ListingEvent>()
  for (const e of valid) {
    if (!bySeller.has(e.sellerId)) bySeller.set(e.sellerId, e)
    else dropped.push({ counted: false, reason: null, event: e }) // a later listing of an already-counted seller: not "first"
  }
  return { firsts: [...bySeller.values()], dropped }
}

// ───────────────────────── qualified conversation ─────────────────────────

export type ConversationStatus =
  | 'excluded' // an exclusion applies; never counted, never pending
  | 'no_contact' // no delivered message yet
  | 'pending' // delivered, inside the window, no substantive reply or confirmation yet
  | 'qualified' // delivered + substantive seller reply (or confirmed qualification) inside the window
  | 'expired' // the window closed with neither; kept distinct from `pending`, never counted

export type MessageEvent = ActorFlags & {
  /** Stable server message id; a repeated id is a retry. */
  messageId: string
  conversationId?: string
  buyerId: string
  sellerId: string
  listingId: string
  /** ms epoch the server confirmed delivery. */
  deliveredAt: number | null
  /** Listing state at contact time; a rejected/removed item never qualifies. */
  listingState?: ListingState
}

export type SellerReply = {
  at: number
  body?: string | null
  kind?: 'text' | 'offer' | 'offer_accept' | 'offer_decline' | 'system' | string
  /** Auto-replies, canned away-messages, translation echoes. */
  automated?: boolean
}

export type Qualification = { at: number }

/** Letters/digits only, any script — so punctuation, emoji and "ok!!!!!!!!!!" do not pad a reply. */
export function substantiveChars(body: string | null | undefined): number {
  return ((body ?? '').match(/[\p{L}\p{N}]/gu) ?? []).length
}

export function isSubstantiveReply(r: SellerReply): boolean {
  if (r.automated || r.kind === 'system') return false
  if (r.kind === 'offer' || r.kind === 'offer_accept' || r.kind === 'offer_decline') return true
  return substantiveChars(r.body) >= SUBSTANTIVE_MIN_CHARS
}

export type ConversationVerdict = {
  status: ConversationStatus
  reason: ExclusionReason | null
  /** Dedup key: one qualified conversation per buyer–listing pair. */
  pairKey: string
  /** First successful message that anchors the window. */
  anchorAt: number | null
  /** Window end (inclusive). */
  windowEnd: number | null
  qualifiedAt: number | null
}

export const pairKey = (buyerId: string, listingId: string) => `${buyerId}|${listingId}`

/**
 * Judge ONE buyer–listing pair from its messages (already filtered to that pair), the seller's replies and any
 * confirmed qualification (e.g. the seller marked the lead real, an offer accepted, a visit confirmed).
 *
 * Window: [anchorAt, anchorAt + 7 days] INCLUSIVE at both ends, anchored on the FIRST successful (delivered,
 * non-excluded, non-retry) message. A reply or confirmation at exactly +7d counts; one millisecond later does not.
 * `pending` while `now` <= windowEnd; `expired` after. A reply BEFORE the anchor cannot exist (it would not be a reply).
 */
export function classifyConversation(input: {
  messages: readonly MessageEvent[]
  replies: readonly SellerReply[]
  qualification?: Qualification | null
  now: number
}): ConversationVerdict {
  const first = input.messages[0]
  const key = first ? pairKey(first.buyerId, first.listingId) : ''
  const none = (status: ConversationStatus, reason: ExclusionReason | null = null): ConversationVerdict => ({
    status, reason, pairKey: key, anchorAt: null, windowEnd: null, qualifiedAt: null,
  })
  if (!first) return none('no_contact')

  // Exclusions judged on every message of the pair: a pair touched by a self-contact, staff or test actor never counts.
  for (const m of input.messages) {
    if (m.buyerId === m.sellerId) return none('excluded', 'self_contact')
    const x = actorExclusion(m)
    if (x) return none('excluded', x)
    if (m.listingState === 'rejected' || m.listingState === 'removed') return none('excluded', 'rejected_item')
  }

  // Successful = delivered; a retry repeats a messageId and never moves the anchor.
  const seen = new Set<string>()
  const delivered: MessageEvent[] = []
  for (const m of input.messages) {
    if (m.deliveredAt == null) continue
    if (seen.has(m.messageId)) continue
    seen.add(m.messageId)
    delivered.push(m)
  }
  if (!delivered.length) return none('no_contact', 'not_delivered')
  const anchorAt = Math.min(...delivered.map((m) => m.deliveredAt as number))
  const windowEnd = anchorAt + QUALIFICATION_WINDOW_MS

  const inWindow = (t: number) => t >= anchorAt && t <= windowEnd
  const replyAt = input.replies.filter((r) => isSubstantiveReply(r) && inWindow(r.at)).map((r) => r.at)
  const confirmAt = input.qualification && inWindow(input.qualification.at) ? [input.qualification.at] : []
  const hits = [...replyAt, ...confirmAt]
  if (hits.length) {
    return { status: 'qualified', reason: null, pairKey: key, anchorAt, windowEnd, qualifiedAt: Math.min(...hits) }
  }
  return { status: input.now <= windowEnd ? 'pending' : 'expired', reason: null, pairKey: key, anchorAt, windowEnd, qualifiedAt: null }
}

/**
 * Deduplicate verdicts to ONE counted qualification per buyer–listing pair (the earliest `qualifiedAt`), and keep
 * pending / expired pairs distinct so a still-open window is never reported as a miss.
 */
export function summariseConversations(verdicts: readonly ConversationVerdict[]): {
  qualified: ConversationVerdict[]
  pending: ConversationVerdict[]
  expired: ConversationVerdict[]
  excluded: ConversationVerdict[]
} {
  const out = { qualified: [] as ConversationVerdict[], pending: [] as ConversationVerdict[], expired: [] as ConversationVerdict[], excluded: [] as ConversationVerdict[] }
  const q = new Map<string, ConversationVerdict>()
  for (const v of verdicts) {
    if (v.status === 'excluded') out.excluded.push(v)
    else if (v.status === 'qualified') {
      const cur = q.get(v.pairKey)
      if (!cur || (v.qualifiedAt as number) < (cur.qualifiedAt as number)) q.set(v.pairKey, v)
    }
  }
  out.qualified = [...q.values()]
  const seenOther = new Set<string>()
  for (const v of verdicts) {
    if (v.status !== 'pending' && v.status !== 'expired') continue
    if (q.has(v.pairKey) || seenOther.has(v.pairKey)) continue
    seenOther.add(v.pairKey)
    ;(v.status === 'pending' ? out.pending : out.expired).push(v)
  }
  return out
}

// ───────────────────────── attribution: first touch ≠ current session ─────────────────────────

export type FirstTouch = { source: string; medium: string; campaign?: string; landingAt?: string }
export type SessionSource = { source: string; medium: string; campaign?: string }

export type AttributionRecord = {
  /** Long-lived (180 days), set once, never overwritten by a later session. null without consent. */
  firstTouch: FirstTouch | null
  /** The source of the session that produced the outcome. Never copied into firstTouch, nor the reverse. */
  session: SessionSource | null
}

const EMAILISH = /[^\s@]+@[^\s@]+/
const PHONEISH = /\+?\d[\d\s().-]{7,}\d/
const TRACKING_PARAM = /^(utm_|gclid|fbclid|msclkid|ttclid|_ga|_gl|mc_)/i

/** Keep a source/medium/campaign label short and free of personal identifiers; anything suspect becomes undefined. */
export function sanitizeLabel(v: string | null | undefined, max = 60): string | undefined {
  if (!v) return undefined
  const t = v.trim().toLowerCase().slice(0, max)
  if (!t || EMAILISH.test(t) || PHONEISH.test(t)) return undefined
  if (/[?&=]/.test(t) && t.split(/[?&]/).some((p) => TRACKING_PARAM.test(p))) return undefined
  return t
}

function cleanTouch<T extends { source: string; medium: string; campaign?: string }>(t: T | null | undefined): T | null {
  if (!t) return null
  const source = sanitizeLabel(t.source)
  if (!source) return null
  return { ...t, source, medium: sanitizeLabel(t.medium) ?? 'none', campaign: sanitizeLabel(t.campaign, 100) }
}

/**
 * The two attribution facts, kept apart. Without analytics consent AT THE TIME OF THE OUTCOME both are null: the
 * outcome is still a counted marketplace fact, but it is unattributed (task 08 reports it as "no consent / unknown").
 */
export function buildAttribution(input: {
  firstTouch?: FirstTouch | null
  session?: SessionSource | null
  consent: ConsentRecord | null | undefined
  at: number
}): AttributionRecord {
  if (!consentHeldAt(input.consent, input.at)) return { firstTouch: null, session: null }
  return { firstTouch: cleanTouch(input.firstTouch), session: cleanTouch(input.session) }
}

// ───────────────────────── search: never a person ─────────────────────────

/**
 * What may leave eno.vn about a search. NEVER the term: not hashed, not truncated. A query is free text a person
 * typed and can be a name, a phone or an email; Search Console / GA reconciliation happens on landing page, channel,
 * language and market only (Google's guidance: no personal information in events/URLs).
 */
export function redactSearchEvent(e: { term?: string; results?: number; category?: string; language?: string }): {
  hadTerm: boolean
  resultsBucket: '0' | '1-9' | '10+' | 'unknown'
  category?: string
  language?: string
} {
  const r = e.results
  return {
    hadTerm: !!e.term && e.term.trim().length > 0,
    resultsBucket: typeof r !== 'number' ? 'unknown' : r <= 0 ? '0' : r < 10 ? '1-9' : '10+',
    category: e.category,
    language: e.language,
  }
}
