import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * WS6 — `POST /api/admin/moderate` ON THE WIRE, BRANCH BY BRANCH.
 *
 * ⚠️ THIS ROUTE WAS MIGRATED ONTO `route()` BY READING ALONE, and `docs/ws6-route-migration.md`
 * names it first in its own "migrated with no test" list: *fourteen irreversible actions* that dock
 * trust, drive the enforcement ladder, pull listings from sale, purge a false reporter's confirmed
 * history and write into dispute rooms. The same workstream has already shipped one live wire code
 * (`'reserved'`) that reasoning could not see. So this file asserts the contract the migration
 * actually made — **status code AND exact response body bytes, per branch** — rather than "it did
 * not throw".
 *
 * ⚠️ TWO FACTS ABOUT `auth: 'admin'` ARE PINNED HERE BECAUSE THEY WERE CHOSEN, NOT INHERITED:
 *   1. a non-admin gets exactly `{"error":"Forbidden"}` at **403** — capital F, which is a
 *      genuinely different response from the cron mode's lowercase `forbidden` at 401; and
 *   2. the mode resolves **no Profile at all**. The handler receives the admin's EMAIL and nothing
 *      else. Every `resolvedBy` this route writes is therefore a plain email STRING, never an FK to
 *      a Profile row — which is exactly what makes the no-profile mode safe. If someone "restores"
 *      the `getCurrentProfile()` call, or rewires `resolvedBy` to an id, the `resolvedBy` byte
 *      assertions below go red.
 *
 * ⚠️ EVERY DATA MODULE IS MOCKED BY NAME. This handler deletes listings, increments false-report
 * strikes, overturns up to 200 confirmed reports and mutates seller trust mirrors. `@/lib/db` alone
 * would *appear* to be enough — but `@/lib/trust`, `@/lib/enforcement` and `@/lib/dispute` each
 * build their own writes, and `@/lib/dispute` additionally reaches `@/lib/supabase-admin`
 * (evidence bucket) and `@/lib/push`. Relying on one of those happening to route through a mocked
 * `db` is *transitive* safety, and a reviewer already caught transitive safety fronting a live
 * retention purge elsewhere in this repo. So the destructive modules are stubbed explicitly, at the
 * top, where a reader sees them.
 */

type Row = Record<string, any>

const h = vi.hoisted(() => ({
  /** null ⇒ getAdmin() finds no admin session ⇒ the 403 branch. */
  admin: 'mod@eno.vn' as string | null,
  report: null as Row | null,
  listing: null as Row | null,
  seller: null as Row | null,
  locale: 'en' as string | null,
  /** db.report.updateMany → { count }. A queue lets one request return different counts per call. */
  updateManyCount: 1,
  updateManyQueue: [] as number[],
  /** What `approve`'s guarded listing write matches (commit gate, 2026-10-14): 0 = a guard made it miss. */
  approveCount: 1,
  /** db.report.findMany, dispatched on `where.status` — the route uses it three different ways. */
  dismissedRows: [] as Row[],
  /** db.disputeMessage.findMany — a content case's `[[reported …]]` pointer rows. */
  pointers: [] as Row[],
  batchReports: [] as Row[],
  purgedReports: [] as Row[],
  listingUpdateThrows: false,
  /** Name of a db method that should reject, for the accepted `internal_error` wire change. */
  throwOn: null as string | null,
  calls: [] as Array<{ m: string; args?: unknown }>,
  /** Side effects that leave `db` entirely — the trust/enforcement/dispute writes. */
  fx: [] as Array<{ m: string; args: unknown[] }>,
  revalidated: [] as string[],
  /** The seller identity gate's verdict for `approve`: true ⇒ the owner is refused ⇒ HOLD. */
  identityHeld: false,
  /** Rows a downgrade restore inside syncEnforcement parked behind the identity gate (via onHeld). */
  syncHeld: 0,
  /** Report ids whose notifyDispute throws. */
  notifyFails: [] as string[],
  /** The TrustEvent ledger chargedReportIds reads: `report_confirmed` rows already written. */
  ledger: [] as Row[],
  /** Listing id → its `listingType`, as the takedown write (`db.listing.update`) returns the row. Unlisted ids are
   *  ordinary listings ('sell'). A 'teacher' row's takedown purges /c/teachers too (2026-10-20). */
  listingTypes: {} as Record<string, string>,
  /** Listing ids the licence pre-filter (licenceBlockedIds) finds uncleared — an e-Visa / Legal & permits row eno has
   *  not checked (2026-10-14). */
  licenceBlocked: [] as string[],
  /** Successive licenceBlockedIds answers before falling back to `licenceBlocked` — a row whose state changes mid-request. */
  licenceBlockedQueue: [] as string[][],
  /** withdraw-deal: what adminWithdrawDeal answers (or throws), and every call it got. */
  withdrawResult: { ok: true } as Row,
  withdrawThrows: null as unknown,
  withdrawCalls: [] as unknown[][],
}))

// ── the database ────────────────────────────────────────────────────────────────
// The review seats' listings (src/lib/review-seat-accounts.ts): `seatRows.ids` are a seat's; none unless a test says so.
const seatRows = vi.hoisted(() => ({ ids: [] as string[] }))
vi.mock('@/lib/review-seat-listings', () => ({ reviewSeatListingIds: async (ids: string[]) => ids.filter((i) => seatRows.ids.includes(i)) }))
vi.mock('@/lib/db', () => {
  const rec = (m: string, args?: unknown) => {
    h.calls.push({ m, args })
    if (h.throwOn === m) throw new Error('db exploded')
  }
  return {
    db: {
      report: {
        findUnique: async (a: Row) => { rec('report.findUnique', a); return h.report },
        findMany: async (a: Row) => {
          rec('report.findMany', a)
          const st = a?.where?.status
          if (st === 'dismissed') return h.dismissedRows
          if (a?.where?.reporterProfileId) return h.purgedReports
          return h.batchReports
        },
        update: async (a: Row) => { rec('report.update', a); return {} },
        updateMany: async (a: Row) => {
          rec('report.updateMany', a)
          return { count: h.updateManyQueue.length ? h.updateManyQueue.shift()! : h.updateManyCount }
        },
      },
      listing: {
        findUnique: async (a: Row) => { rec('listing.findUnique', a); return h.listing },
        // The written row, as Prisma's update returns it (no `select`): the route reads its listingType.
        update: async (a: Row) => {
          rec('listing.update', a)
          if (h.listingUpdateThrows) throw new Error('takedown write failed')
          return { id: a.where.id, listingType: h.listingTypes[a.where.id] ?? 'sell' }
        },
        // `approve`'s write since 2026-10-14 — conditional (never a tombstone, the licence guard).
        updateMany: async (a: Row) => { rec('listing.updateMany', a); return { count: 1 } },
        delete: async (a: Row) => { rec('listing.delete', a); return {} },
      },
      profile: {
        findUnique: async (a: Row) => { rec('profile.findUnique', a); return { locale: h.locale } },
        update: async (a: Row) => { rec('profile.update', a); return {} },
      },
      seller: {
        findUnique: async (a: Row) => { rec('seller.findUnique', a); return h.seller },
        findMany: async (a: Row) => { rec('seller.findMany', a); return h.seller ? [h.seller] : [] },
      },
      // The REAL chargedReportIds (src/lib/trust.ts) reads the ledger through this — filtered the way the
      // WHERE says, so a wrong subject / type / reportId clause reads as "never charged".
      trustEvent: {
        findMany: async (a: Row) => {
          rec('trustEvent.findMany', a)
          const w = a.where
          return h.ledger.filter((e) => w.subjectProfileId.in.includes(e.subjectProfileId) && e.type === w.type && w.reportId.in.includes(e.reportId))
        },
      },
      notification: { create: async (a: Row) => { rec('notification.create', a); return {} } },
      disputeMessage: {
        create: async (a: Row) => { rec('disputeMessage.create', a); return { id: 'dm-1', createdAt: new Date(0) } },
        // A content case's pointer rows (reported-content pointersFor): what dismiss-target groups a pile-on by.
        findMany: async (a: Row) => { rec('disputeMessage.findMany', a); return h.pointers },
      },
      $executeRaw: async (strings: TemplateStringsArray, ...values: unknown[]) => {
        rec('$executeRaw', { sql: strings.join('${}'), values }); return 1
      },
      // The array form: Prisma's members are lazy; ours are already-invoked promises, which is harmless here and lets
      // the writes be asserted individually.
      $transaction: async (ops: unknown) => {
        rec('$transaction', { n: Array.isArray(ops) ? ops.length : 1 })
        // The callback form is what `reject` uses (the tombstone, its audit row and the case's report resolutions commit
        // together) and, since 2026-10-14, `approve` (its reports are dismissed only if the guarded listing write
        // matched). The tx records into the same log as the plain client, each call marked inTx.
        if (typeof ops === 'function') {
          return (ops as (tx: unknown) => unknown)({
            inTx: true,
            listing: {
              updateMany: async (a: Row) => { rec('listing.updateMany', { ...a, inTx: true }); return { count: h.approveCount } },
            },
            report: {
              updateMany: async (a: Row) => {
                rec('report.updateMany', a)
                return { count: h.updateManyQueue.length ? h.updateManyQueue.shift()! : h.updateManyCount }
              },
            },
          })
        }
        return Array.isArray(ops) ? Promise.all(ops) : ops
      },
    },
  }
})

// ── the tombstone (src/lib/core/listing-tombstone.ts has its own tests) ─────────────
vi.mock('@/lib/core/listing-tombstone', () => ({
  tombstoneListingsTx: async (_tx: unknown, ids: string[], opts: Row) => { h.calls.push({ m: 'tombstone', args: { ids, ...opts } }); return ids.map((id) => ({ id })) },
}))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async () => {}, removeFromIndex: async () => {} }))

// ── the caller ──────────────────────────────────────────────────────────────────
vi.mock('@/lib/admin', () => ({
  getAdmin: async () => h.admin,
  // Present so a regression that re-adds the removed `getCurrentProfile()` call is LOUD rather than
  // silently satisfied by a passthrough stub.
  getCurrentProfile: async () => { throw new Error('auth: admin must not resolve a Profile') },
  getCurrentProfileId: async () => { throw new Error('auth: admin must not resolve a profile id') },
}))

// ── irreversible side effects, stubbed BY NAME (see the header) ─────────────────
// Constants come from the real modules so the caps and penalties asserted below are the live ones;
// only the functions that WRITE are replaced.
const fx = (m: string) => (...args: unknown[]) => { h.fx.push({ m, args }) }
vi.mock('@/lib/trust', async (orig) => ({
  ...(await orig<Record<string, unknown>>()),
  applyTrustEvent: async (...a: unknown[]) => { h.fx.push({ m: 'applyTrustEvent', args: a }); return { score: 70, breakdown: { bd: true } } },
  penalizeSeller: async (...a: unknown[]) => { h.fx.push({ m: 'penalizeSeller', args: a }) },
  // A confirm's charge, written on the confirming transaction's client (its rules: trust.recompute.test.ts). Recorded in
  // the shape of the call it stands for, so the assertions below read as "who was docked, by how much, for which report".
  writeReportCharge: async (tx: { inTx?: boolean }, r: Row, delta: number) => {
    if (!tx.inTx) throw new Error('the charge must be written in the transaction that confirms the report')
    if (h.throwOn === 'writeReportCharge') throw new Error('charge exploded')
    const meta = { reason: `report:${r.id}`, reportId: r.id }
    if (r.targetProfileId) { h.fx.push({ m: 'applyTrustEvent', args: [r.targetProfileId, 'report_confirmed', delta, meta] }); return { profileId: r.targetProfileId } }
    if (r.targetSellerId) { h.fx.push({ m: 'penalizeSeller', args: [r.targetSellerId, delta, meta] }); return { sellerId: r.targetSellerId } }
    return null
  },
  landReportCharge: async (c: Row) => {
    if (h.throwOn === 'landReportCharge') throw new Error('recompute exploded')
    return c.profileId ? { score: 70, breakdown: { bd: true } } : null
  },
  recomputeTrust: async (...a: unknown[]) => { h.fx.push({ m: 'recomputeTrust', args: a }); return { score: 71, breakdown: { bd: true } } },
  // #15: a won appeal re-derives trust + enforcement. Its own rules are tested in
  // src/lib/trust.recompute.test.ts; here only WHICH report ids each branch hands it.
  settleReportCharges: async (...a: unknown[]) => {
    h.fx.push({ m: 'settleReportCharges', args: a })
    if (h.throwOn === 'settleReportCharges') throw new Error('settle exploded')
    return 0
  },
  // The purge's ledger reversal markers — rules tested in trust.recompute.test.ts.
  recordChargeReversals: async (...a: unknown[]) => { h.fx.push({ m: 'recordChargeReversals', args: a }); return [] },
}))
vi.mock('@/lib/enforcement', () => ({
  syncEnforcement: async (...a: unknown[]) => {
    h.fx.push({ m: 'syncEnforcement', args: a })
    const opts = a[2] as { onHeld?: (n: number) => void } | undefined
    if (h.syncHeld) opts?.onHeld?.(h.syncHeld)
    return h.throwOn !== 'syncFailed' // the real one is fail-quiet: false = it did not land
  },
  // The reported listing leaves every hold's restore list — its own rules are proved against the
  // real enforcement code in src/lib/scam-hold.test.ts; here only WHEN and with WHAT it is called.
  forgetPulledListings: async (...a: unknown[]) => {
    h.fx.push({ m: 'forgetPulledListings', args: a })
    if (h.throwOn === 'forgetPulledListings') throw new Error('forget exploded')
    return 1
  },
}))
vi.mock('@/lib/dispute', async (orig) => ({
  ...(await orig<Record<string, unknown>>()),
  notifyDispute: async (...a: unknown[]) => {
    if (h.notifyFails.includes(a[1] as string)) throw new Error('notify exploded')
    h.fx.push({ m: 'notifyDispute', args: a })
  },
  addDisputeMessage: async (...a: unknown[]) => { h.fx.push({ m: 'addDisputeMessage', args: a }); return { id: 'dm-1', createdAt: new Date(0) } },
  respondentProfileId: async (...a: unknown[]) => { h.fx.push({ m: 'respondentProfileId', args: a }); return h.report?.__respondent ?? null },
}))
// Reached only through the modules above, and stubbed anyway: `@/lib/dispute` builds a Supabase
// storage client for the evidence bucket and `@/lib/push` sends real device notifications.
vi.mock('@/lib/supabase-admin', () => ({
  getSupabaseAdmin: () => { throw new Error('no storage client in unit tests') },
  EVIDENCE_BUCKET: 'evidence',
  LISTING_VIDEOS_BUCKET: 'videos',
}))
vi.mock('@/lib/push', () => ({ sendPushToProfile: async () => 0 }))
// The seller identity gate — its own rules are tested in src/lib/compliance; here only the route's
// response to its verdict is. Default = the gate-off answer (every id allowed, no read).
vi.mock('@/lib/compliance/seller-publish-gate', () => ({
  partitionByIdentityGate: async (ids: string[]) => {
    h.calls.push({ m: 'partitionByIdentityGate', args: ids })
    return h.identityHeld ? { allowed: [], held: ids } : { allowed: ids, held: [] }
  },
  // The post-write re-check: the owner is still refused, so nothing is released.
  settleHolds: async () => 0,
}))
// The licence check (2026-10-14): eno's desk and the exact pre-filter — their own rules are tested in
// src/lib/core/licence-check.test.ts; here only what `approve` does with the answer.
vi.mock('@/lib/edition-scope', () => ({ deskSellerIds: async () => ['desk-seller'] }))
// The follow-up photo pass after an approval (listing-photo-hooks.ts): recorded, not run.
vi.mock('@/lib/listing-photo-hooks', () => ({ photoPassSoon: (ids: string[]) => { h.calls.push({ m: 'photoPassSoon', args: { ids } }) } }))
vi.mock('@/lib/core/licence-check', () => ({
  licenceBlockedIds: async (ids: string[], desk?: string[]) => {
    h.calls.push({ m: 'licenceBlockedIds', args: { ids, desk } })
    const blocked = h.licenceBlockedQueue.length ? h.licenceBlockedQueue.shift()! : h.licenceBlocked
    return new Set(ids.filter((i) => blocked.includes(i)))
  },
}))
// withdraw-deal's transaction (the moderator's undo) — its own rules are tested in
// src/lib/service-deal-server.admin-withdraw.test.ts; here only the route's wiring: which thread, which reason → which code.
vi.mock('@/lib/service-deal-server', async () => ({
  isMissingRelation: (await import('@/lib/service-deal')).isMissingRelation,
  adminWithdrawDeal: async (...a: unknown[]) => {
    h.withdrawCalls.push(a)
    if (h.withdrawThrows) throw h.withdrawThrows
    return h.withdrawResult
  },
}))
vi.mock('@/lib/mail', () => ({ sendMail: async () => true, mailEnabled: () => false }))
vi.mock('@/lib/log', () => ({ logError: () => {}, logWarn: () => {}, logInfo: () => {} }))
vi.mock('next/cache', () => ({ revalidatePath: (p: string) => { h.revalidated.push(p) }, revalidateTag: (t: string) => { h.revalidated.push(`tag:${t}`) } }))
vi.mock('next/server', async (orig) => ({
  ...(await orig<Record<string, unknown>>()),
  after: (fn: () => unknown) => { void fn() },
}))

import { POST } from './route'
import { SEVERITY_PENALTY, FALSE_REPORT_PENALTY, REPORT_COOLDOWN_DAYS } from '@/lib/trust'
import { standingConductEvents } from '@/lib/trust-math'
import { DISPUTE_BODY_MAX, DISPUTE_WINDOW_MS } from '@/lib/dispute'
import { licenceClearedWhere } from '@/lib/licence-stamp'
import { NOT_A_REVIEW_SEATS_LISTING } from '@/lib/review-seat-accounts'
import { NOT_PHOTO_HELD } from '@/lib/listing-photo-hold'

/** `approve`'s write: never a tombstone, the licence check's guard for the desk mocked above, never a review seat's row, nor a photo-held one. */
const APPROVE_WHERE = { id: 'l1', status: { not: 'removed' }, AND: [licenceClearedWhere(['desk-seller']), NOT_A_REVIEW_SEATS_LISTING, NOT_PHOTO_HELD] }

/** Returns status + the RAW body text, because the contract is bytes, not a deep-equal shape. */
async function post(body?: unknown, raw?: string) {
  const req = new Request('https://eno.vn/api/admin/moderate', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    ...(raw !== undefined ? { body: raw } : body !== undefined ? { body: JSON.stringify(body) } : {}),
  })
  const res = await POST(req)
  return { status: res.status, text: await res.text(), res }
}

const called = (m: string) => h.calls.filter((c) => c.m === m)
const args = (m: string, i = 0) => called(m)[i]?.args as Row | undefined
const effects = (m: string) => h.fx.filter((f) => f.m === m)

beforeEach(() => {
  seatRows.ids = []
  h.admin = 'mod@eno.vn'
  h.report = null
  h.listing = null
  h.seller = null
  h.locale = 'en'
  h.updateManyCount = 1
  h.updateManyQueue = []
  h.dismissedRows = []
  h.pointers = []
  h.batchReports = []
  h.purgedReports = []
  h.listingUpdateThrows = false
  h.throwOn = null
  h.calls = []
  h.fx = []
  h.revalidated = []
  h.identityHeld = false
  h.syncHeld = 0
  h.notifyFails = []
  h.ledger = []
  h.licenceBlocked = []
  h.licenceBlockedQueue = []
  h.approveCount = 1
  h.listingTypes = {}
  h.withdrawResult = { ok: true }
  h.withdrawThrows = null
  h.withdrawCalls = []
})

// ────────────────────────────────────────────────────────────────────────────────
describe('auth: admin — the only line the migration replaced', () => {
  it('a guest / non-admin gets EXACTLY {"error":"Forbidden"} 403 — capital F', async () => {
    h.admin = null
    const r = await post({ action: 'reject', id: 'l1' })
    expect(r.status).toBe(403)
    // Byte assertion, not toEqual: the cron mode's lowercase `forbidden` at 401 is a DIFFERENT live
    // response, and both are on the wire. Normalising either one is a client-visible change.
    expect(r.text).toBe('{"error":"Forbidden"}')
  })

  it('the 403 lands BEFORE the body is read and before any write — order is the guarantee', async () => {
    h.admin = null
    // Malformed JSON *and* no id: a wrapper that parsed first would answer 400 "Invalid body".
    const r = await post(undefined, '{not json')
    expect(r.status).toBe(403)
    expect(r.text).toBe('{"error":"Forbidden"}')
    expect(h.calls).toEqual([])
    expect(h.fx).toEqual([])
  })

  it('the handler receives the ADMIN EMAIL, and `resolvedBy` is that plain STRING — not an FK', async () => {
    // This is what makes `auth: 'admin'` resolving no Profile safe. If the mode ever went back to
    // resolving a row, or `resolvedBy` were rewired to a profile id, this goes red.
    h.report = { id: 'r1', targetProfileId: null, targetSellerId: null, listingId: null, reporterProfileId: null }
    await post({ action: 'dismiss-report', id: 'r1' })
    const data = args('report.updateMany')!.data
    expect(data.resolvedBy).toBe('mod@eno.vn')
    expect(typeof data.resolvedBy).toBe('string')
    // getCurrentProfile()/getCurrentProfileId() are stubbed to THROW; reaching this line proves the
    // wrapper called neither.
    expect(called('profile.findUnique')).toHaveLength(0)
  })

  it('answers JSON — the content type is part of the wire too', async () => {
    h.admin = null
    const { res } = await post({ action: 'reject', id: 'x' })
    expect(res.headers.get('content-type')).toMatch(/application\/json/)
  })
})

describe('the hand parse — no `body:` schema, deliberately', () => {
  it('malformed JSON → 400 {"error":"Invalid body"} (free text, NOT an ApiErrorCode)', async () => {
    const r = await post(undefined, '{not json')
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"Invalid body"}')
    expect(h.calls).toEqual([])
  })

  it('an absent body is also "Invalid body" — req.json() rejects on empty', async () => {
    const r = await post()
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"Invalid body"}')
  })

  it('a JSON body of literal `null` is the shape a tolerant catch would miss → 500 internal_error', async () => {
    // `null` PARSES, so `catch { body = {} }` never fires; the route's `body.decisionNote` read is
    // the first thing to touch it. This is the exact failure the migration doc calls out.
    const r = await post(undefined, 'null')
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"internal_error"}')
  })

  it('no id on a non-bulk action → 400 {"error":"Missing id"}', async () => {
    const r = await post({ action: 'confirm-report' })
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"Missing id"}')
    expect(h.calls).toEqual([])
  })

  it('a whitespace-only id is no id', async () => {
    expect((await post({ action: 'confirm-report', id: '   ' })).text).toBe('{"error":"Missing id"}')
  })

  it('the two BULK actions are exempt from the id check — that is what `isBulk` buys', async () => {
    for (const action of ['bulk-dismiss', 'bulk-confirm']) {
      h.calls = []
      const r = await post({ action })
      expect(r.status, action).toBe(400)
      expect(r.text, action).toBe('{"error":"No ids"}') // NOT "Missing id"
    }
  })

  it('an unrecognised action → 400 {"error":"Unknown action"}', async () => {
    const r = await post({ action: 'delete-everything', id: 'r1' })
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"Unknown action"}')
    expect(h.calls).toEqual([])
  })

  it('an EMPTY action with an id falls through to Unknown action, not to a default case', async () => {
    expect((await post({ id: 'r1' })).text).toBe('{"error":"Unknown action"}')
  })
})

describe('set-note / append-note — staff-only, and fail-quiet', () => {
  it('set-note → 200 {"ok":true}, capped at 2000 chars', async () => {
    const r = await post({ action: 'set-note', id: 'r1', note: 'x'.repeat(2500) })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    expect(args('report.update')).toEqual({ where: { id: 'r1' }, data: { internalNote: 'x'.repeat(2000) } })
  })

  it('set-note with an empty note writes NULL, not ""', async () => {
    await post({ action: 'set-note', id: 'r1', note: '' })
    expect(args('report.update')!.data).toEqual({ internalNote: null })
  })

  it('set-note swallows a DB failure and still answers 200 — the .catch(logError) is load-bearing', async () => {
    h.throwOn = 'report.update'
    const r = await post({ action: 'set-note', id: 'r1', note: 'hi' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
  })

  it('append-note appends ATOMICALLY in SQL, capped at 500 per line', async () => {
    const r = await post({ action: 'append-note', id: 'r1', note: 'y'.repeat(700) })
    expect(r.text).toBe('{"ok":true}')
    const raw = args('$executeRaw')!
    expect(raw.values).toEqual(['y'.repeat(500), 'r1'])
    expect(raw.sql).toContain('UPDATE "Report"')
    expect(raw.sql).toContain('left(coalesce') // the 2000 cap lives in the SET, server-side
  })

  it('append-note with an empty line writes nothing at all', async () => {
    const r = await post({ action: 'append-note', id: 'r1', note: '' })
    expect(r.text).toBe('{"ok":true}')
    expect(called('$executeRaw')).toHaveLength(0)
  })
})

describe('dismiss-target — the pile-on clear', () => {
  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    const r = await post({ action: 'dismiss-target', id: 'r1' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(called('report.updateMany')).toHaveLength(0)
  })

  it('→ 200 {"ok":true,"dismissed":n}, stamping resolvedBy with the admin EMAIL', async () => {
    h.report = { targetProfileId: 'p9', targetSellerId: null, listingId: null }
    h.updateManyCount = 4
    const r = await post({ action: 'dismiss-target', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"dismissed":4}')
    const upd = args('report.updateMany')!
    expect(upd.where).toEqual({ targetProfileId: 'p9', status: 'open' })
    expect(upd.data.status).toBe('dismissed')
    expect(upd.data.resolvedBy).toBe('mod@eno.vn')
    expect(upd.data.resolvedAt).toBeInstanceOf(Date)
  })

  it.each([
    ['targetProfileId', { targetProfileId: 'p9', targetSellerId: 's1', listingId: 'l1' }, { targetProfileId: 'p9' }],
    ['targetSellerId', { targetProfileId: null, targetSellerId: 's1', listingId: 'l1' }, { targetSellerId: 's1' }],
    ['listingId', { targetProfileId: null, targetSellerId: null, listingId: 'l1' }, { listingId: 'l1' }],
    ['the report itself', { targetProfileId: null, targetSellerId: null, listingId: null }, { id: 'r1' }],
  ])('scopes the pile-on by %s', async (_label, report, where) => {
    h.report = report
    await post({ action: 'dismiss-target', id: 'r1' })
    expect(args('report.updateMany')!.where).toEqual({ ...where, status: 'open' })
  })

  it('notifies from the rows THIS call transitioned — matched by the exact resolve stamp', async () => {
    // The anti-double-notify guard: the re-read is keyed on resolvedBy+resolvedAt, so a concurrent
    // resolve cannot be swept into this call's notifications.
    h.report = { targetProfileId: 'p9', targetSellerId: null, listingId: null }
    h.dismissedRows = [{ id: 'r1', reporterProfileId: 'rep1' }, { id: 'r2', reporterProfileId: null }]
    await post({ action: 'dismiss-target', id: 'r1' })
    const stamp = args('report.updateMany')!.data.resolvedAt
    expect(args('report.findMany')!.where).toEqual({
      targetProfileId: 'p9', resolvedBy: 'mod@eno.vn', resolvedAt: stamp, status: 'dismissed',
    })
    // Only the row with a reporter is notified; the anonymous one is skipped.
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([['rep1', 'r1', 'decided_dismissed_reporter']])
  })

  // ⛔ Sweep 2026-10-22: a content case (a review, help reply or help post) carries no target columns, so the chain fell
  // to `{ id }` and "Dismiss all 3 on this target" dismissed only the one clicked.
  it('a content case dismisses every open report on the same content, matched by its pointer', async () => {
    h.report = { targetProfileId: null, targetSellerId: null, listingId: null }
    h.pointers = [{ reportId: 'r1', body: '[[reported review rv1abcdef]] A review' }]
    await post({ action: 'dismiss-target', id: 'r1' })
    const where = args('report.updateMany')!.where
    expect(where).toEqual({ status: 'open', messages: { some: { senderRole: 'system', body: { startsWith: '[[reported review rv1abcdef]]' } } } })
  })

  it('the respondent of a pile-on is told the case closed — once, however many reports it held', async () => {
    h.report = { targetProfileId: 'p9', targetSellerId: null, listingId: null, __respondent: 'p9' }
    h.dismissedRows = [
      { id: 'r1', reporterProfileId: 'rep1', targetProfileId: 'p9', targetSellerId: null },
      { id: 'r2', reporterProfileId: 'rep2', targetProfileId: 'p9', targetSellerId: null },
    ]
    await post({ action: 'dismiss-target', id: 'r1' })
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([
      ['rep1', 'r1', 'decided_dismissed_reporter'],
      ['p9', 'r1', 'decided_closed_respondent'],
      ['rep2', 'r2', 'decided_dismissed_reporter'],
    ])
  })
})

describe('bulk-dismiss', () => {
  it('empty ids → 400 {"error":"No ids"}', async () => {
    const r = await post({ action: 'bulk-dismiss', ids: [] })
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"No ids"}')
  })

  it('→ 200 {"ok":true,"dismissed":n} for exactly the ids given', async () => {
    h.updateManyCount = 2
    const r = await post({ action: 'bulk-dismiss', ids: ['a', 'b', 'c'] })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"dismissed":2}')
    const upd = args('report.updateMany')!
    expect(upd.where).toEqual({ id: { in: ['a', 'b', 'c'] }, status: 'open' })
    expect(upd.data.resolvedBy).toBe('mod@eno.vn')
  })

  it('caps the batch at 200 ids', async () => {
    await post({ action: 'bulk-dismiss', ids: Array.from({ length: 250 }, (_, i) => `id${i}`) })
    expect(args('report.updateMany')!.where.id.in).toHaveLength(200)
  })

  it('settles exactly the rows THIS call dismissed (won appeals in the batch, #15)', async () => {
    h.dismissedRows = [{ id: 'a', reporterProfileId: null }, { id: 'c', reporterProfileId: null }]
    await post({ action: 'bulk-dismiss', ids: ['a', 'b', 'c'] })
    expect(effects('settleReportCharges').map((e) => e.args[0])).toEqual([['a', 'c']])
  })
})

describe('bulk-confirm — the batch that docks trust', () => {
  const rep = (over: Row = {}) => ({ id: 'r1', targetProfileId: 'p1', targetSellerId: null, listingId: null, reporterProfileId: 'rep1', ...over })

  it('empty ids → 400 {"error":"No ids"}', async () => {
    expect((await post({ action: 'bulk-confirm', ids: [] })).text).toBe('{"error":"No ids"}')
  })

  it('→ 200 {"ok":true,"confirmed":n,"skipped":m}', async () => {
    h.batchReports = [rep({ id: 'r1' }), rep({ id: 'r2' })]
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2', 'r3'], severity: 'severe' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"confirmed":2,"skipped":1}')
    expect(effects('applyTrustEvent')[0].args).toEqual([
      'p1', 'report_confirmed', -SEVERITY_PENALTY.severe, { reason: 'report:r1', reportId: 'r1' },
    ])
    // ⚠️ `toEqual`, NOT `toMatchObject` — the latter ignores an ABSENT key, so a dropped field on
    // the highest-volume destructive write would read as a pass. Every key here is load-bearing:
    // `severity` is what the next read derives a penalty from, `resolvedBy` is the admin EMAIL
    // (the header's "plain STRING, never an FK" fact — bulk-confirm is the one writer that was
    // not checking it), `resolvedAt` is the stamp the resolve-matched re-reads key on.
    expect(args('report.updateMany', 0)!.data).toEqual({
      status: 'confirmed', severity: 'severe', resolvedBy: 'mod@eno.vn', resolvedAt: expect.any(Date),
    })
    // The ladder must know WHICH report triggered it — that id is what the enforcement record
    // links back to in the console. Dropping it left every bulk enforcement unattributed.
    expect(effects('syncEnforcement').map((e) => e.args)).toEqual([
      ['p1', { bd: true }, { persistedScore: 70, triggerReportId: 'r1', onHeld: expect.any(Function) }],
      ['p1', { bd: true }, { persistedScore: 70, triggerReportId: 'r2', onHeld: expect.any(Function) }],
    ])
    // Both sides, per report: the reported party gets the appeal notice deep-linked to their case…
    expect(called('notification.create').map((c) => (c.args as Row).data)).toEqual([
      expect.objectContaining({ recipientId: 'p1', type: 'dispute', actorName: 'eno.vn moderation', url: '/disputes/r1' }),
      expect.objectContaining({ recipientId: 'p1', type: 'dispute', actorName: 'eno.vn moderation', url: '/disputes/r2' }),
    ])
    // …and the reporter is told the case was upheld.
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([
      ['rep1', 'r1', 'decided_upheld_reporter'],
      ['rep1', 'r2', 'decided_upheld_reporter'],
    ])
  })

  it('an already-resolved row is SKIPPED, never double-docked — the idempotency gate', async () => {
    h.batchReports = [rep({ id: 'r1' }), rep({ id: 'r2' })]
    h.updateManyQueue = [1, 0] // r1 transitions, r2 was already resolved
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(r.text).toBe('{"ok":true,"confirmed":1,"skipped":1}')
    expect(effects('applyTrustEvent')).toHaveLength(1)
    // ⚠️ THE GATE IS THE `where`, NOT THE QUEUED COUNT. `updateManyQueue` only exercises the
    // route's `upd.count === 0` read; the actual double-dock guard is the `status: 'open'` clause,
    // which no mock value can prove. Widening it to `{ id: rid }` would re-confirm and re-dock an
    // already-resolved row on every retry — so assert the query the route BUILT, per id, exactly
    // as confirm-report already does.
    expect(args('report.updateMany', 0)!.where).toEqual({ id: 'r1', status: 'open' })
    expect(args('report.updateMany', 1)!.where).toEqual({ id: 'r2', status: 'open' })
  })

  it('an unrecognised severity normalises to `moderate` rather than 400ing', async () => {
    h.batchReports = [rep()]
    await post({ action: 'bulk-confirm', ids: ['r1'], severity: { nope: true } })
    expect(effects('applyTrustEvent')[0].args[2]).toBe(-SEVERITY_PENALTY.moderate)
  })

  it('a storefront target is docked through penalizeSeller, not applyTrustEvent', async () => {
    h.batchReports = [rep({ targetProfileId: null, targetSellerId: 's7' })]
    await post({ action: 'bulk-confirm', ids: ['r1'], severity: 'minor' })
    expect(effects('applyTrustEvent')).toHaveLength(0)
    expect(effects('penalizeSeller')[0].args).toEqual(['s7', -SEVERITY_PENALTY.minor, { reason: 'report:r1', reportId: 'r1' }])
  })

  /**
   * ⚠️ THE TAKEDOWN SUCCESS PATH — untested until now, and it is the whole point of the action.
   * Every OTHER bulk test carrying a `listingId` sets `listingUpdateThrows`, so the write was only
   * ever observed FAILING: a mutation flipping `verified: false` to `true` would make the batch
   * PUBLISH every reported listing instead of pulling it, and deleting the `revalidatePath` would
   * leave a pulled listing serving from ISR — both invisible.
   */
  // ⚠️ `identityHold: false` rides every takedown (2026-09-23): a listing the seller identity gate had
  // parked must not be republished by releaseIdentityHolds() once its seller verifies — a takedown
  // has to clear the hold, or verifying would undo the moderator. With the gate off it is a no-op.
  it('a SUCCESSFUL takedown unverifies each reported listing and revalidates its page', async () => {
    h.batchReports = [rep({ id: 'r1', listingId: 'l1' }), rep({ id: 'r2', listingId: 'l2' })]
    h.listingUpdateThrows = false
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"confirmed":2,"skipped":0}') // no stillPublic — nothing failed
    expect(called('listing.update').map((c) => c.args)).toEqual([
      { where: { id: 'l1' }, data: { verified: false, identityHold: false } },
      { where: { id: 'l2' }, data: { verified: false, identityHold: false } },
    ])
    // …and the home page after EACH landed takedown (its ISR HTML carries cards — the "Find a teacher" shelf has no client
    // fetch). Next keeps one pending entry per tag, stamped with the last call, so the repeats cost nothing.
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi', '/en/listings/l2', '/vi/listings/l2', '/en', '/vi'])
  })

  /**
   * ⚠️ THE PARTIAL-SUCCESS CONTRACT `moderation-client.tsx` DEPENDS ON. The trust docks landed and
   * the listings did NOT come down — so this is a 500 carrying the still-public ids, and it must
   * never read as success. The loop keeps going rather than stranding the remaining reports.
   */
  it('a failed takedown → 500 {"error":"takedown_failed",…} naming the still-public listings', async () => {
    h.batchReports = [rep({ id: 'r1', listingId: 'l1' }), rep({ id: 'r2', listingId: 'l2' })]
    h.listingUpdateThrows = true
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"takedown_failed","confirmed":2,"skipped":0,"stillPublic":["l1","l2"]}')
    expect(h.revalidated).toEqual([]) // nothing came down, so nothing — the home page included — is purged
  })

  it('caps the batch at 100 ids, and `skipped` counts against the CAPPED length', async () => {
    h.batchReports = []
    const r = await post({ action: 'bulk-confirm', ids: Array.from({ length: 150 }, (_, i) => `id${i}`) })
    expect(args('report.findMany')!.where.id.in).toHaveLength(100)
    expect(r.text).toBe('{"ok":true,"confirmed":0,"skipped":100}')
  })

  it('reads the whole batch in ONE findMany, then guards each id with its own updateMany', async () => {
    h.batchReports = [rep({ id: 'r1' }), rep({ id: 'r2' })]
    await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(called('report.findMany').filter((c) => !(c.args as Row).where.status)).toHaveLength(1)
    expect(called('report.updateMany')).toHaveLength(2)
  })

  // ⛔ An appeal never mints a first charge — the bulk path too (see confirm-report's 'a denied APPEAL').
  it('⛔ denied appeals in a batch: an uncharged (removal-closure) appeal is re-closed WITHOUT a charge; a charged one and a fresh report are charged as before', async () => {
    const at = new Date('2026-09-30T00:00:00Z')
    h.batchReports = [rep({ id: 'r1', appealedAt: at }), rep({ id: 'r2', appealedAt: at }), rep({ id: 'r3' })]
    h.ledger = [{ subjectProfileId: 'p1', type: 'report_confirmed', reportId: 'r2' }]
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2', 'r3'], severity: 'minor' })
    expect(r.text).toBe('{"ok":true,"confirmed":3,"skipped":0}')
    expect(effects('applyTrustEvent').map((e) => (e.args[3] as Row).reportId)).toEqual(['r2', 'r3'])
    expect(effects('syncEnforcement').map((e) => (e.args[2] as Row).triggerReportId)).toEqual(['r2', 'r3'])
    // ONE ledger read, for the appealed reports only.
    expect(called('trustEvent.findMany').map((c) => (c.args as Row).where.reportId.in)).toEqual([['r1', 'r2']])
    // All three are still decided: confirmed, and the respondent told each time.
    expect(called('report.updateMany')).toHaveLength(3)
    expect(called('notification.create')).toHaveLength(3)
  })

  it('a batch with no appeal never reads the ledger', async () => {
    h.batchReports = [rep({ id: 'r1' }), rep({ id: 'r2' })]
    await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(called('trustEvent.findMany')).toHaveLength(0)
    expect(effects('applyTrustEvent')).toHaveLength(2)
  })

  it('a storefront-only appealed target: its charge is looked up on the storefront OWNER (penalizeSeller\'s subject)', async () => {
    h.seller = { ownerId: 'o7' }
    h.batchReports = [rep({ id: 'r1', targetProfileId: null, targetSellerId: 's7', appealedAt: new Date() })]
    h.ledger = [{ subjectProfileId: 'o7', type: 'report_confirmed', reportId: 'r1' }]
    await post({ action: 'bulk-confirm', ids: ['r1'], severity: 'minor' })
    expect(effects('penalizeSeller').map((e) => e.args)).toEqual([['s7', -SEVERITY_PENALTY.minor, { reason: 'report:r1', reportId: 'r1' }]])
  })
})

describe('approve / reject / unpublish — the listing actions', () => {
  it('approve on an unknown listing → 404 {"error":"Not found"}', async () => {
    h.listing = null
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(called('$transaction')).toHaveLength(0)
  })

  it('approve → 200 {"ok":true}: publishes and dismisses its open reports in ONE transaction', async () => {
    h.listing = { id: 'l1', verified: false }
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    // ONE callback transaction (commit gate, 2026-10-14): the listing write, then the dismissal only if it matched.
    expect(args('$transaction')).toEqual({ n: 1 })
    // `identityHold: false` rides the publish (a live row never carries a hold); the body is unchanged.
    expect(args('listing.updateMany')).toEqual({ where: APPROVE_WHERE, data: { verified: true, identityHold: false, verificationNotes: null }, inTx: true })
    expect(called('listing.update')).toHaveLength(0)
    const upd = args('report.updateMany')!
    expect(upd.where).toEqual({ listingId: 'l1', status: 'open' })
    expect(upd.data.status).toBe('dismissed')
    expect(upd.data.resolvedBy).toBe('mod@eno.vn')
    // The listing's page — and the home page (2026-10-13): the takedowns' purge in the other direction, so an approved
    // teacher is back on the "Find a teacher" shelf (no client fetch) within the edge cache's window, not the ISR's 6h.
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  // After EVERY approval, whatever the row looked like when read: that read is BEFORE the write, so a "did this one
  // publish?" test on it could race a concurrent relist — and an approval that published nothing costs one regeneration.
  it.each<[string, Row, boolean]>([
    ['already public', { id: 'l1', verified: true }, false],
    ['parked by the identity gate', { id: 'l1', verified: false }, true],
  ])('approve of a listing %s still purges the home page — no decision on a pre-write read', async (_label, listing, gated) => {
    h.listing = listing
    h.identityHeld = gated
    await post({ action: 'approve', id: 'l1' })
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  // ⚖️ SELLER IDENTITY GATE (only while IDENTITY_GATE_ENFORCED is on). An approval is a content
  // verdict: the reports are still dismissed, but a listing whose owner cannot publish yet is PARKED
  // (identityHold) rather than published, and the console is told how many.
  it('approve for an owner the identity gate refuses → HELD: verified stays false, identityHold set, `held:1`', async () => {
    h.listing = { id: 'l1', verified: false }
    h.identityHeld = true
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"held":1}')
    expect(args('listing.updateMany')).toEqual({ where: APPROVE_WHERE, data: { verified: false, identityHold: true }, inTx: true })
    expect(args('report.updateMany')!.data.status).toBe('dismissed')
  })

  it('approve of a listing that is ALREADY verified is never turned into a takedown by the gate', async () => {
    h.listing = { id: 'l1', verified: true }
    h.identityHeld = true
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.text).toBe('{"ok":true}')
    expect(args('listing.updateMany')).toEqual({ where: APPROVE_WHERE, data: { verified: true, identityHold: false, verificationNotes: null }, inTx: true })
  })

  it('⛔ approve of a row parked earlier, for an owner the gate now ALLOWS, publishes it WITHOUT the hold', async () => {
    h.listing = { id: 'l1', verified: false }
    h.identityHeld = false
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.text).toBe('{"ok":true}')
    expect(args('listing.updateMany')).toEqual({ where: APPROVE_WHERE, data: { verified: true, identityHold: false, verificationNotes: null }, inTx: true })
  })

  // ⛔ A PHOTO-HELD LISTING (listing-photo-hold.ts) goes back through its seller's real photo or "Photo is fine", never a
  // content verdict; an approval that publishes goes through the photo pass.
  it('⛔ approve of a PHOTO-HELD listing → 409 {"error":"photo_check_required"} before ANY write', async () => {
    h.listing = { id: 'l1', verified: false, verificationNotes: 'photo:held' }
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"photo_check_required"}')
    expect(called('$transaction')).toHaveLength(0)
  })

  it('an approval hands the listing to the photo pass', async () => {
    h.listing = { id: 'l1', verified: false }
    await post({ action: 'approve', id: 'l1' })
    expect(args('photoPassSoon')).toEqual({ ids: ['l1'] })
  })

  // ⛔ A REVIEW SEAT'S LISTING (round 3, 2026-11-14 — src/lib/review-seat-accounts.ts): an outside reviewer's test post is
  // never published, so a content verdict cannot publish it either — nor park it, which a release would publish.
  it('⛔ approve of a REVIEW SEAT\'s listing → 409 {"error":"review_seat_listing"} before ANY write — not parked, its reports stay open', async () => {
    h.listing = { id: 'l1', verified: false }
    seatRows.ids = ['l1']
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"review_seat_listing"}')
    expect(called('$transaction')).toHaveLength(0)
    expect(called('listing.updateMany')).toHaveLength(0)
    expect(called('listing.update')).toHaveLength(0)
    expect(called('report.updateMany')).toHaveLength(0)
    expect(called('partitionByIdentityGate')).toHaveLength(0)
    expect(h.revalidated).toEqual([])
  })

  it('CONTROL: a takedown of a seat\'s listing stays open (unpublish)', async () => {
    h.listing = { id: 'l1', verified: false }
    seatRows.ids = ['l1']
    expect((await post({ action: 'unpublish', id: 'l1' })).status).toBe(200)
  })

  // ⛔ THE LICENCE CHECK (owner, 2026-10-14 — src/lib/licence-stamp.ts). A content verdict is not a licence check: an
  // e-Visa / Legal & permits row eno has not checked goes live only through Catalogue › Licence checks.
  it('⛔ approve of an UNCHECKED licence-aisle row → 409 {"error":"licence_check_required"} before ANY write — its reports stay open', async () => {
    h.listing = { id: 'l1', verified: false }
    h.licenceBlocked = ['l1']
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"licence_check_required"}')
    // The exact pre-filter, for this id, with eno's desk resolved once.
    expect(args('licenceBlockedIds')).toEqual({ ids: ['l1'], desk: ['desk-seller'] })
    // Nothing written, nothing dismissed, nothing decided about the owner, nothing purged.
    expect(called('$transaction')).toHaveLength(0)
    expect(called('listing.updateMany')).toHaveLength(0)
    expect(called('listing.update')).toHaveLength(0)
    expect(called('report.updateMany')).toHaveLength(0)
    expect(called('partitionByIdentityGate')).toHaveLength(0)
    expect(h.revalidated).toEqual([])
  })

  it('approve of a checked (or non-aisle) row publishes as before — the write ANDs NOT_REMOVED and the licence guard', async () => {
    h.listing = { id: 'l1', verified: false }
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.text).toBe('{"ok":true}')
    expect(args('licenceBlockedIds')).toEqual({ ids: ['l1'], desk: ['desk-seller'] })
    const w = args('listing.updateMany')!
    expect(w.where.status).toEqual({ not: 'removed' })
    // …and never a review seat's row (src/lib/review-seat-accounts.ts), in the same write.
    expect(w.where.AND).toEqual([licenceClearedWhere(['desk-seller']), NOT_A_REVIEW_SEATS_LISTING, NOT_PHOTO_HELD])
    // …in the same transaction as the report dismissal.
    expect(args('$transaction')).toEqual({ n: 1 })
    expect(w.inTx).toBe(true)
  })

  // ⛔ Commit gate, 2026-10-14: a guarded write that matches nothing (an edit re-held the aisle row after the check, or
  // the listing was removed meanwhile) approves nothing — so the complaints are NOT closed, and the answer says why.
  it.each<[string, string[], number, string]>([
    ['an aisle row an edit re-held after the check', ['l1'], 409, '{"error":"licence_check_required"}'],
    ['a listing removed meanwhile', [], 404, '{"error":"Not found"}'],
  ])('⛔ approve whose guarded write matches nothing (%s) dismisses NO report and says so', async (_label, blockedAfter, status, body) => {
    h.listing = { id: 'l1', verified: false }
    h.approveCount = 0
    // The pre-check passes; the re-check after the missed write sees the row's state now.
    h.licenceBlockedQueue = [[], blockedAfter]
    const r = await post({ action: 'approve', id: 'l1' })
    expect(r.status).toBe(status)
    expect(r.text).toBe(body)
    expect(called('report.updateMany')).toHaveLength(0)
    expect(h.revalidated).toEqual([])
  })

  it('approve of an unknown listing answers 404 before it asks the licence check anything', async () => {
    h.listing = null
    expect((await post({ action: 'approve', id: 'l1' })).status).toBe(404)
    expect(called('licenceBlockedIds')).toHaveLength(0)
  })

  it('reject on an unknown listing → 404, and deletes NOTHING', async () => {
    h.listing = null
    const r = await post({ action: 'reject', id: 'l1' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(called('listing.delete')).toHaveLength(0)
  })

  it('reject → 200 and TOMBSTONES the listing — never a hard delete (Law 122/2025)', async () => {
    h.listing = { id: 'l1' }
    h.updateManyCount = 2
    const r = await post({ action: 'reject', id: 'l1', decisionNote: 'counterfeit' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"removed":1,"resolved":2}')
    expect(called('listing.delete')).toHaveLength(0)
    expect(args('tombstone')).toMatchObject({ ids: ['l1'], reason: 'moderation_rejected', note: 'counterfeit', actor: { kind: 'moderator', email: expect.any(String) } })
    // The listing's page AND the home page (both languages): its ISR HTML carries cards — the feed, the rails and the
    // "Find a teacher" shelf (2026-10-13) — so a removal leaves it within the edge cache's window, not the ISR's 6h.
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  // ⛔ The old hard delete CLOSED THE CASE by cascading its reports away. A tombstone keeps them, so the
  // removal resolves the listing's OPEN reports itself — in the tombstone's transaction — or the case
  // sat in the queue, blocked the retention scrub and kept the seller under the open-report delete hold.
  it('reject CLOSES the case: the listing\'s open reports → confirmed, by this moderator, with the note, in the same transaction', async () => {
    h.listing = { id: 'l1' }
    await post({ action: 'reject', id: 'l1', decisionNote: 'counterfeit' })
    expect(called('$transaction')).toHaveLength(1)
    const upd = args('report.updateMany')!
    expect(upd.where).toEqual({ listingId: 'l1', status: 'open' })
    // `listing-removed:<admin>`: labelled an uncharged removal closure (trust-math.ts), still naming the moderator.
    expect(upd.data).toEqual({ status: 'confirmed', resolvedBy: 'listing-removed:mod@eno.vn', resolvedAt: expect.any(Date), decisionNote: 'counterfeit' })
  })

  it('reject docks NO trust (as the old delete did — the charge is Confirm\'s job) and tells each reporter it was upheld', async () => {
    h.listing = { id: 'l1' }
    h.batchReports = [{ id: 'r1', reporterProfileId: 'rep-1' }, { id: 'r2', reporterProfileId: null }]
    await post({ action: 'reject', id: 'l1' })
    expect(effects('applyTrustEvent')).toHaveLength(0)
    expect(effects('penalizeSeller')).toHaveLength(0)
    expect(effects('syncEnforcement')).toHaveLength(0)
    // Only the rows THIS call resolved — matched by the resolve stamp.
    expect(args('report.findMany')!.where).toEqual({ listingId: 'l1', status: 'confirmed', resolvedBy: 'listing-removed:mod@eno.vn', resolvedAt: expect.any(Date) })
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([['rep-1', 'r1', 'decided_upheld_reporter']])
    // No decision note → an earlier note (an appealed case's) is not blanked.
    expect(args('report.updateMany')!.data).not.toHaveProperty('decisionNote')
  })

  it('reject: one reporter\'s failed notice does not abandon the others (per-reporter best effort)', async () => {
    h.listing = { id: 'l1' }
    h.batchReports = [{ id: 'r1', reporterProfileId: 'rep-1' }, { id: 'r2', reporterProfileId: 'rep-2' }, { id: 'r3', reporterProfileId: 'rep-3' }]
    h.notifyFails = ['r1']
    const r = await post({ action: 'reject', id: 'l1' })
    expect(r.res.status).toBe(200)
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([['rep-2', 'r2', 'decided_upheld_reporter'], ['rep-3', 'r3', 'decided_upheld_reporter']])
  })

  it('reject with no open report on the listing: nothing to notify, and the body says so', async () => {
    h.listing = { id: 'l1' }
    h.updateManyCount = 0
    const r = await post({ action: 'reject', id: 'l1' })
    expect(r.text).toBe('{"ok":true,"removed":1,"resolved":0}')
    expect(called('report.findMany')).toHaveLength(0)
    expect(effects('notifyDispute')).toHaveLength(0)
  })

  it('unpublish → 200 {"ok":true}, with NO existence check (it is a blind update, by design)', async () => {
    const r = await post({ action: 'unpublish', id: 'l1' })
    expect(r.text).toBe('{"ok":true}')
    expect(called('listing.findUnique')).toHaveLength(0)
    // verificationNotes: null — a takedown with no report drops the licence hold's mark (licence-stamp.ts LICENCE_HELD_NOTE).
    expect(args('listing.update')).toEqual({ where: { id: 'l1' }, data: { verified: false, identityHold: false, verificationNotes: null } })
    // A pulled listing that keeps serving its cached page is still for sale to every visitor
    // holding the ISR copy — the revalidate is the second half of the takedown, not a nicety.
    // The home page too (2026-10-13): its ISR HTML carries cards, the teacher shelf's with no client fetch behind them.
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  it('unpublish on a missing listing surfaces the Prisma rejection as internal_error 500', async () => {
    h.throwOn = 'listing.update'
    const r = await post({ action: 'unpublish', id: 'nope' })
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"internal_error"}')
  })
})

describe('confirm-report — the single most consequential action', () => {
  const R = { id: 'r1', status: 'open', targetProfileId: 'p1', targetSellerId: null, listingId: null, severity: null, reporterProfileId: 'rep1' }

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(h.fx).toEqual([])
  })

  it('→ 200 {"ok":true}: docks trust, syncs enforcement, notifies both sides', async () => {
    h.report = { ...R }
    const r = await post({ action: 'confirm-report', id: 'r1', severity: 'severe' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    const upd = args('report.updateMany')!
    expect(upd.where).toEqual({ id: 'r1', status: 'open' })
    // `toEqual`, not `toMatchObject`: the latter ignores an ABSENT key, so dropping `resolvedAt`
    // — the stamp every resolve-matched re-read and the whole audit trail key on — passed.
    expect(upd.data).toEqual({
      status: 'confirmed', severity: 'severe', resolvedBy: 'mod@eno.vn', resolvedAt: expect.any(Date), decisionNote: null,
    })
    expect(effects('applyTrustEvent')[0].args).toEqual(['p1', 'report_confirmed', -SEVERITY_PENALTY.severe, { reason: 'report:r1', reportId: 'r1' }])
    expect(effects('syncEnforcement')[0].args).toEqual(['p1', { bd: true }, { persistedScore: 70, triggerReportId: 'r1', onHeld: expect.any(Function) }])
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([['rep1', 'r1', 'decided_upheld_reporter']])
  })

  /** IDEMPOTENT: an admin double-click must not re-dock a score. */
  it('an already-resolved report → 200 {"ok":true} with NO penalty and NO notification', async () => {
    h.report = { ...R }
    h.updateManyCount = 0
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.text).toBe('{"ok":true}')
    expect(h.fx).toEqual([])
    expect(called('notification.create')).toHaveLength(0)
  })

  it('severity: body wins, then the report\'s own, then `moderate`', async () => {
    for (const [body, stored, want] of [
      ['minor', 'severe', 'minor'],
      ['garbage', 'severe', 'severe'],
      ['', null, 'moderate'],
    ] as const) {
      h.calls = []; h.fx = []
      h.report = { ...R, severity: stored }
      await post({ action: 'confirm-report', id: 'r1', severity: body })
      expect(args('report.updateMany')!.data.severity, `${body}/${stored}`).toBe(want)
      expect(effects('applyTrustEvent')[0].args[2], `${body}/${stored}`).toBe(-SEVERITY_PENALTY[want])
    }
  })

  it('a decisionNote is trimmed and capped at DISPUTE_BODY_MAX; blank becomes null', async () => {
    h.report = { ...R }
    await post({ action: 'confirm-report', id: 'r1', decisionNote: `  ${'z'.repeat(DISPUTE_BODY_MAX + 50)}  ` })
    expect(args('report.updateMany')!.data.decisionNote).toBe('z'.repeat(DISPUTE_BODY_MAX))
    h.calls = []
    await post({ action: 'confirm-report', id: 'r1', decisionNote: '   ' })
    expect(args('report.updateMany')!.data.decisionNote).toBeNull()
  })

  it('takes the reported listing down and notifies the reported party in THEIR language', async () => {
    h.report = { ...R, listingId: 'l1' }
    h.locale = 'vi'
    await post({ action: 'confirm-report', id: 'r1' })
    expect(args('listing.update')).toEqual({ where: { id: 'l1' }, data: { verified: false, identityHold: false } })
    // The listing's page and the home page (2026-10-13 — its ISR HTML carries cards; the teacher shelf has no client fetch).
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
    const notif = args('notification.create')!.data
    // `toEqual` on the whole row: the appeal notice is the reported party's ONLY route to a
    // dispute, so a dropped `body` (the sentence that says an appeal exists) or a dropped `url`
    // (the deep link) would leave a notice that notifies nothing — and `toMatchObject` ignores
    // exactly that. Both strings come out in THEIR language, via pickLocale(profile.locale).
    expect(notif).toEqual({
      recipientId: 'p1',
      type: 'dispute',
      title: 'Nội dung của bạn đã bị xử lý',
      body: 'Nội dung của bạn đã bị xử lý do vi phạm chính sách eno.vn. Nếu bạn cho rằng đây là nhầm lẫn, bạn có thể khiếu nại kèm bằng chứng.',
      actorName: 'eno.vn moderation',
      url: '/disputes/r1',
    })
  })

  /**
   * ⚠️ A DISTINCT 500, NOT AN UNCAUGHT THROW. The report row already flipped to `confirmed`, so a
   * retry hits the idempotency guard and answers a clean 200 with the listing still public. The
   * distinct code is what lets the console say the true thing: dock landed, listing did not.
   */
  it('a failed takedown → 500 {"error":"takedown_failed","listingId":…} AFTER the dock landed', async () => {
    h.report = { ...R, listingId: 'l1' }
    h.listingUpdateThrows = true
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"takedown_failed","listingId":"l1"}')
    expect(effects('applyTrustEvent')).toHaveLength(1) // the dock DID land — that is the point
    expect(effects('notifyDispute')).toHaveLength(1)   // and both sides were still told
    expect(h.revalidated).toEqual([]) // the listing did not come down: no home purge either
  })

  /**
   * ⛔ The sync runs BEFORE the takedown, so a scam hold it applies has just pulled — and recorded —
   * the reported listing with the rest; a later release/overturn/lift restored it. The listing leaves
   * every hold's restore list AFTER the sync, whether or not the takedown write landed.
   */
  it('forgets the reported listing from every hold\'s restore list — after the sync', async () => {
    h.report = { ...R, listingId: 'l1' }
    await post({ action: 'confirm-report', id: 'r1', severity: 'severe' })
    expect(effects('forgetPulledListings').map((e) => e.args)).toEqual([[['l1']]])
    const order = h.fx.map((f) => f.m)
    expect(order.indexOf('forgetPulledListings')).toBeGreaterThan(order.indexOf('syncEnforcement'))
  })

  it('…even when the takedown write failed (the hold already hid it; it must not be the hold that restores it)', async () => {
    h.report = { ...R, listingId: 'l1' }
    h.listingUpdateThrows = true
    await post({ action: 'confirm-report', id: 'r1' })
    expect(effects('forgetPulledListings')).toHaveLength(1)
  })

  it('a report with no listing forgets nothing; a failed forget is best-effort and the confirm still answers', async () => {
    h.report = { ...R }
    await post({ action: 'confirm-report', id: 'r1' })
    expect(effects('forgetPulledListings')).toHaveLength(0)
    h.fx = []; h.calls = []
    h.report = { ...R, listingId: 'l1' }
    h.throwOn = 'forgetPulledListings'
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.text).toBe('{"ok":true}')
  })

  it('…and when the score landed but the hold it calls for did not', async () => {
    h.report = { ...R }
    h.throwOn = 'syncFailed'
    expect(JSON.parse((await post({ action: 'confirm-report', id: 'r1' })).text)).toEqual({ ok: true, scorePending: true })
  })

  it('…and in a batch too, once for the whole answer', async () => {
    h.batchReports = [{ ...R, id: 'r1' }, { ...R, id: 'r2' }]
    h.throwOn = 'landReportCharge'
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(JSON.parse(r.text)).toEqual({ ok: true, confirmed: 2, skipped: 0, scorePending: true })
  })

  it('⛔ a charge that cannot be written confirms nothing: 500, no takedown, nobody told — the next Confirm is an ordinary one', async () => {
    h.report = { ...R, listingId: 'l1' }
    h.throwOn = 'writeReportCharge'
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.status).toBe(500)
    expect(called('$transaction')).toHaveLength(1) // the flip and the charge share it, so the flip rolls back
    expect(called('listing.update')).toHaveLength(0)
    expect(effects('notifyDispute')).toHaveLength(0)
  })

  it('a recompute that fails after the charge landed does not lose the takedown or the notices', async () => {
    h.report = { ...R, listingId: 'l1' }
    h.throwOn = 'landReportCharge'
    const r = await post({ action: 'confirm-report', id: 'r1' })
    expect(r.status).toBe(200)
    expect(JSON.parse(r.text)).toEqual({ ok: true, scorePending: true }) // staff are told
    expect(called('listing.update')).toHaveLength(1)
    expect(effects('notifyDispute')).toHaveLength(1)
  })

  it('a storefront-only target is docked via penalizeSeller and gets no appeal notice', async () => {
    h.report = { ...R, targetProfileId: null, targetSellerId: 's7' }
    const r = await post({ action: 'confirm-report', id: 'r1', severity: 'minor' })
    expect(r.text).toBe('{"ok":true}')
    expect(effects('penalizeSeller')[0].args).toEqual(['s7', -SEVERITY_PENALTY.minor, { reason: 'report:r1', reportId: 'r1' }])
    expect(called('notification.create')).toHaveLength(0)
  })

  /**
   * ⛔ AN APPEAL NEVER MINTS A FIRST CHARGE (2026-10-01, review). A case closed by a listing removal
   * ('reject', the console's "Remove") is 'confirmed' with NO report_confirmed TrustEvent, and its
   * respondent is offered "Appeal with proof"; the appeal re-opens it (open + appealedAt). Confirming it
   * is the moderator DENYING that appeal — and it used to write the case's FIRST charge, because the
   * dedupe it relied on (earliest event per report) had no earlier event to keep.
   */
  describe('a denied APPEAL', () => {
    const APPEALED = { ...R, listingId: 'l1', appealedAt: new Date('2026-09-30T00:00:00Z') }
    const charge = (reportId: string, subjectProfileId = 'p1', type = 'report_confirmed') =>
      ({ id: `te-${reportId}`, subjectProfileId, type, reportId, createdAt: new Date('2026-09-01T00:00:00Z') })

    it('of a REMOVAL closure (never charged) → re-closed confirmed with NO trust event and NO enforcement', async () => {
      h.report = { ...APPEALED }
      const r = await post({ action: 'confirm-report', id: 'r1', severity: 'severe' })
      expect(r.status).toBe(200)
      expect(r.text).toBe('{"ok":true}')
      // The ledger was asked about THIS report on THIS respondent — and BEFORE the flip, so a failed read
      // leaves the case open rather than confirmed behind the idempotency guard.
      expect(args('trustEvent.findMany')!.where).toEqual({ subjectProfileId: { in: ['p1'] }, type: 'report_confirmed', reportId: { in: ['r1'] } })
      const order = h.calls.map((c) => c.m)
      expect(order.indexOf('trustEvent.findMany')).toBeLessThan(order.indexOf('report.updateMany'))
      expect(args('report.updateMany')!.data).toMatchObject({ status: 'confirmed', severity: 'severe', resolvedBy: 'mod@eno.vn' })
      expect(effects('applyTrustEvent')).toHaveLength(0)
      expect(effects('penalizeSeller')).toHaveLength(0)
      expect(effects('syncEnforcement')).toHaveLength(0)
      // The decision itself still lands: the listing stays down and both sides hear the outcome.
      expect(args('listing.update')).toEqual({ where: { id: 'l1' }, data: { verified: false, identityHold: false } })
      expect(called('notification.create').map((c) => (c.args as Row).data.url)).toEqual(['/disputes/r1'])
      expect(effects('notifyDispute').map((e) => e.args)).toEqual([['rep1', 'r1', 'decided_upheld_reporter']])
    })

    it('denied again after a second appeal → still uncharged (the ledger, not a label the appeal wipes, decides)', async () => {
      h.report = { ...APPEALED, appealedAt: new Date('2026-10-01T00:00:00Z') }
      await post({ action: 'confirm-report', id: 'r1' })
      expect(effects('applyTrustEvent')).toHaveLength(0)
    })

    it('of a confirm that CHARGED → re-confirmed and charged exactly as before, and the ledger still counts it once', async () => {
      h.report = { ...APPEALED }
      h.ledger = [charge('r1')]
      const r = await post({ action: 'confirm-report', id: 'r1', severity: 'severe' })
      expect(r.text).toBe('{"ok":true}')
      expect(effects('applyTrustEvent').map((e) => e.args)).toEqual([['p1', 'report_confirmed', -SEVERITY_PENALTY.severe, { reason: 'report:r1', reportId: 'r1' }]])
      expect(effects('syncEnforcement')[0].args).toEqual(['p1', { bd: true }, { persistedScore: 70, triggerReportId: 'r1', onHeld: expect.any(Function) }])
      // De-duplicated as before: computeTrustV2 keeps the EARLIEST report_confirmed per report.
      const second = { id: 'te-r1-again', reportId: 'r1', createdAt: new Date('2026-10-01T00:00:00Z') }
      expect(standingConductEvents([second, h.ledger[0] as { id: string; reportId: string; createdAt: Date }], { report: () => ({ status: 'confirmed' }) }))
        .toEqual([h.ledger[0]])
    })

    it('only THIS report\'s charge counts: another report\'s charge, or a reversal marker on this one, is not a charge', async () => {
      h.report = { ...APPEALED }
      h.ledger = [charge('r-other'), charge('r1', 'p1', 'report_dismissed'), charge('r1', 'someone-else')]
      await post({ action: 'confirm-report', id: 'r1' })
      expect(effects('applyTrustEvent')).toHaveLength(0)
    })

    it('a NEVER-appealed report is a first decision: charged, and the ledger is not even read', async () => {
      h.report = { ...R }
      await post({ action: 'confirm-report', id: 'r1' })
      expect(effects('applyTrustEvent')).toHaveLength(1)
      expect(called('trustEvent.findMany')).toHaveLength(0)
    })

    it('a failed ledger read → 500 with the case still OPEN: no flip, no charge, retryable', async () => {
      h.report = { ...APPEALED }
      h.throwOn = 'trustEvent.findMany'
      const r = await post({ action: 'confirm-report', id: 'r1' })
      expect(r.status).toBe(500)
      expect(r.text).toBe('{"error":"internal_error"}')
      expect(called('report.updateMany')).toHaveLength(0)
      expect(h.fx).toEqual([])
    })
  })
})

describe('dismiss-report', () => {
  const R = { id: 'r1', reporterProfileId: 'rep1', targetProfileId: 'p1', targetSellerId: null, __respondent: 'p1' }

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    const r = await post({ action: 'dismiss-report', id: 'r1' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
  })

  it('→ 200 {"ok":true}, stamping resolvedBy and closing the loop for BOTH sides', async () => {
    h.report = { ...R }
    const r = await post({ action: 'dismiss-report', id: 'r1', decisionNote: 'no violation' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    expect(args('report.updateMany')!.data).toEqual({
      status: 'dismissed', resolvedBy: 'mod@eno.vn', resolvedAt: expect.any(Date), decisionNote: 'no violation',
    })
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([
      ['rep1', 'r1', 'decided_dismissed_reporter'],
      ['p1', 'r1', 'decided_closed_respondent'],
    ])
  })

  it('an already-resolved report → 200 {"ok":true} with no second notification', async () => {
    h.report = { ...R }
    h.updateManyCount = 0
    expect((await post({ action: 'dismiss-report', id: 'r1' })).text).toBe('{"ok":true}')
    expect(effects('notifyDispute')).toHaveLength(0)
    expect(effects('settleReportCharges')).toHaveLength(0) // nothing transitioned → nothing to lift
  })

  // #15 (audit 2026-09-23): dismissing a report re-opened by APPEAL is a won appeal — the charge it
  // carried and the enforcement it drove must lift now, not stay until someone notices.
  it('hands the dismissed report to settleReportCharges (the won-appeal lift)', async () => {
    h.report = { ...R }
    await post({ action: 'dismiss-report', id: 'r1' })
    const settle = effects('settleReportCharges')
    expect(settle).toHaveLength(1)
    expect(settle[0].args[0]).toEqual(['r1'])
  })

  it('a failing settle is best-effort — the dismissal that landed still answers 200 {"ok":true}', async () => {
    h.report = { ...R }
    h.throwOn = 'settleReportCharges'
    const r = await post({ action: 'dismiss-report', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
  })
})

describe('abusive-report — the anti-fake-report purge', () => {
  const R = { id: 'r1', reporterProfileId: 'rep1', targetProfileId: null, targetSellerId: null, __respondent: null }

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    expect((await post({ action: 'abusive-report', id: 'r1' })).text).toBe('{"error":"Not found"}')
  })

  it('→ 200 {"ok":true}: strike + cooldown + trust hit on the REPORTER', async () => {
    h.report = { ...R }
    const before = Date.now()
    const r = await post({ action: 'abusive-report', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    expect(args('report.updateMany')!.data).toEqual({
      status: 'abusive', resolvedBy: 'mod@eno.vn', resolvedAt: expect.any(Date), decisionNote: null,
    })
    const p = args('profile.update')!
    expect(p.where).toEqual({ id: 'rep1' })
    expect(p.data.falseReportStrikes).toEqual({ increment: 1 })
    expect(p.data.reportCooldownUntil.getTime()).toBeGreaterThanOrEqual(before + REPORT_COOLDOWN_DAYS * 86_400_000)
    expect(effects('applyTrustEvent')[0].args).toEqual([
      'rep1', 'manual_adjust', -FALSE_REPORT_PENALTY, { reason: 'false_report:r1', reportId: 'r1' },
    ])
    // #15: an appealed report ruled abusive is a won appeal for the respondent — its charge lifts.
    expect(effects('settleReportCharges').map((e) => e.args[0])).toEqual([['r1']])
  })

  /**
   * ⚠️ THE NOTIFICATION BLOCK WAS DEAD IN EVERY OTHER TEST HERE. The shared fixture pins
   * `__respondent: null`, so `decided_closed_respondent` was never reached at all; and no test
   * named the reporter's macro, so swapping `decided_abusive_reporter` for
   * `decided_dismissed_reporter` — which tells a false reporter their case simply closed, with no
   * mention of the strike, cooldown and trust hit this branch is about to apply — stayed green.
   */
  it('tells the REPORTER it was abusive and the respondent the case closed — both macros, in order', async () => {
    h.report = { ...R, __respondent: 'resp9' }
    const r = await post({ action: 'abusive-report', id: 'r1' })
    expect(r.text).toBe('{"ok":true}')
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([
      ['rep1', 'r1', 'decided_abusive_reporter'],
      ['resp9', 'r1', 'decided_closed_respondent'],
    ])
    // Best-effort, but BEFORE the purge — the strike still landed on the same request.
    expect(called('profile.update')).toHaveLength(1)
  })

  it('an already-resolved report → 200 {"ok":true} and NO strike (idempotent)', async () => {
    h.report = { ...R }
    h.updateManyCount = 0
    expect((await post({ action: 'abusive-report', id: 'r1' })).text).toBe('{"ok":true}')
    expect(called('profile.update')).toHaveLength(0)
    expect(h.fx).toEqual([])
  })

  it('overturns the reporter\'s OTHER confirmed reports and recomputes each affected owner', async () => {
    h.report = { ...R }
    h.purgedReports = [
      { id: 'r2', targetProfileId: 'victim1', targetSellerId: null, severity: 'severe' },
      { id: 'r3', targetProfileId: 'victim1', targetSellerId: null, severity: 'minor' },
    ]
    await post({ action: 'abusive-report', id: 'r1' })
    const purgeRead = called('report.findMany').map((c) => c.args as Row).find((a) => a.where.reporterProfileId)!
    // An APPEALED report (re-opened: 'open' + appealedAt) is still this reporter's confirmed charge.
    expect(purgeRead.where).toEqual({
      reporterProfileId: 'rep1',
      id: { not: 'r1' },
      OR: [{ status: 'confirmed' }, { status: 'open', appealedAt: { not: null } }],
    })
    expect(purgeRead.take).toBe(200)
    const overturn = called('report.updateMany').map((c) => c.args as Row).find((a) => a.data.status === 'overturned')!
    expect(overturn.where).toEqual({ id: { in: ['r2', 'r3'] } })
    expect(overturn.data.resolvedBy).toBe('mod@eno.vn')
    // Deduped: one recompute for the one affected owner, uncapped so the stolen points restore.
    expect(effects('recomputeTrust').map((e) => e.args)).toEqual([['victim1', { uncapped: true }]])
    // The reversal is also written to the LEDGER (the Report row can cascade away with its
    // listing), and BEFORE the recompute that must see it.
    const rev = effects('recordChargeReversals')
    expect(rev).toHaveLength(1)
    expect((rev[0].args[0] as Row[]).map((r) => r.id)).toEqual(['r2', 'r3'])
    expect(rev[0].args[1]).toBe('overturned')
    expect(h.fx.findIndex((e) => e.m === 'recordChargeReversals')).toBeLessThan(h.fx.findIndex((e) => e.m === 'recomputeTrust'))
  })

  it('an UNCLAIMED storefront victim gets its mirror credited back directly', async () => {
    h.report = { ...R }
    h.purgedReports = [{ id: 'r2', targetProfileId: null, targetSellerId: 's5', severity: 'moderate' }]
    h.seller = { ownerId: null }
    await post({ action: 'abusive-report', id: 'r1' })
    expect(effects('penalizeSeller')[0].args).toEqual(['s5', SEVERITY_PENALTY.moderate, { reason: 'overturned:r2' }])
  })

  it('a storefront CLAIMED since the report goes through the owner recompute instead', async () => {
    h.report = { ...R }
    h.purgedReports = [{ id: 'r2', targetProfileId: null, targetSellerId: 's5', severity: 'moderate' }]
    h.seller = { ownerId: 'owner9' }
    await post({ action: 'abusive-report', id: 'r1' })
    expect(effects('penalizeSeller')).toHaveLength(0)
    expect(effects('recomputeTrust').map((e) => e.args)).toEqual([['owner9', { uncapped: true }]])
  })

  it('a failing purge is best-effort — the caller still gets 200 {"ok":true}', async () => {
    h.report = { ...R }
    h.throwOn = 'report.findMany'
    const r = await post({ action: 'abusive-report', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
  })
})

describe('extend-window', () => {
  const R = { id: 'r1', status: 'open', evidenceUntil: null, reporterProfileId: 'rep1', targetProfileId: 'p1', targetSellerId: null, __respondent: 'p1' }

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    expect((await post({ action: 'extend-window', id: 'r1' })).text).toBe('{"error":"Not found"}')
  })

  it('an ALREADY-RESOLVED case → 409 {"error":"already_resolved"}', async () => {
    h.report = { ...R, status: 'confirmed' }
    const r = await post({ action: 'extend-window', id: 'r1' })
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"already_resolved"}')
    expect(called('report.update')).toHaveLength(0)
  })

  it('→ 200 {"ok":true,"evidenceUntil":<iso>} measured from NOW when the window has lapsed', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-08-06T00:00:00.000Z'))
    h.report = { ...R, evidenceUntil: new Date('2026-08-01T00:00:00.000Z') }
    const until = new Date(Date.parse('2026-08-06T00:00:00.000Z') + DISPUTE_WINDOW_MS).toISOString()
    const r = await post({ action: 'extend-window', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe(`{"ok":true,"evidenceUntil":"${until}"}`)
    expect(args('report.update')).toEqual({ where: { id: 'r1' }, data: { evidenceUntil: new Date(until) } })
    vi.useRealTimers()
  })

  it('extends from the CURRENT deadline when it is still in the future', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-08-06T00:00:00.000Z'))
    const deadline = Date.parse('2026-08-09T00:00:00.000Z')
    h.report = { ...R, evidenceUntil: new Date(deadline) }
    const r = await post({ action: 'extend-window', id: 'r1' })
    expect(r.text).toBe(`{"ok":true,"evidenceUntil":"${new Date(deadline + DISPUTE_WINDOW_MS).toISOString()}"}`)
    vi.useRealTimers()
  })

  it('writes a SILENT thread event and notifies both sides with the richer copy', async () => {
    h.report = { ...R }
    await post({ action: 'extend-window', id: 'r1' })
    const msg = effects('addDisputeMessage')[0].args
    /**
     * ⚠️ `toEqual`, NOT `toMatchObject` — the latter ignores ADDED keys, and the key that matters
     * here is one nobody meant to add. The route's own comment says the admin's identity is never
     * stored or exposed in a dispute room; a mutation adding `adminEmail: admin` to this event
     * survived `toMatchObject` while the byte-identical leak one describe over was caught, because
     * that test uses an exact shape. An individual moderator's email in a room the reported party
     * can read is a doxxing vector, not a formatting detail.
     */
    expect({ ...(msg[1] as Row), body: undefined }).toEqual({ senderProfileId: null, senderRole: 'system', body: undefined })
    expect(String((msg[1] as Row).body)).toMatch(/^Evidence window extended until /)
    expect(msg[2]).toEqual({ notify: false })
    expect(effects('notifyDispute').map((e) => e.args)).toEqual([
      ['rep1', 'r1', 'window_extended'],
      ['p1', 'r1', 'window_extended'],
    ])
  })
})

describe('dispute-message', () => {
  const R = { id: 'r1', status: 'open', reporterProfileId: 'rep1', targetProfileId: 'p1', targetSellerId: null }

  it('empty text → 400 {"error":"empty"} BEFORE the report is even read', async () => {
    // The order matters: an empty-body 400 must not cost a database read.
    h.report = { ...R }
    const r = await post({ action: 'dispute-message', id: 'r1', message: '   ' })
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"empty"}')
    expect(h.calls).toEqual([])
  })

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    const r = await post({ action: 'dispute-message', id: 'r1', message: 'hello' })
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(effects('addDisputeMessage')).toHaveLength(0)
  })

  it('→ 200 {"ok":true,"id":<rowId>}, posted as `admin` with NO individual identity attached', async () => {
    h.report = { ...R }
    const r = await post({ action: 'dispute-message', id: 'r1', message: '  please send the receipt  ' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"id":"dm-1"}')
    // The admin's email is NEVER stored on the message — rows render as "eno.vn moderation".
    expect(effects('addDisputeMessage')[0].args[1]).toEqual({
      senderProfileId: null, senderRole: 'admin', body: 'please send the receipt',
    })
    expect(JSON.stringify(h.fx)).not.toContain('mod@eno.vn')
  })

  it('caps the body at DISPUTE_BODY_MAX', async () => {
    h.report = { ...R }
    await post({ action: 'dispute-message', id: 'r1', message: 'q'.repeat(DISPUTE_BODY_MAX + 100) })
    expect((effects('addDisputeMessage')[0].args[1] as Row).body).toHaveLength(DISPUTE_BODY_MAX)
  })
})

describe('remediated', () => {
  const R = { id: 'r1', status: 'confirmed', targetProfileId: 'p1' }

  it('unknown report → 404 {"error":"Not found"}', async () => {
    h.report = null
    expect((await post({ action: 'remediated', id: 'r1' })).text).toBe('{"error":"Not found"}')
  })

  it('a NON-confirmed report → 400 {"error":"not_confirmed"}', async () => {
    h.report = { ...R, status: 'open' }
    const r = await post({ action: 'remediated', id: 'r1' })
    expect(r.status).toBe(400)
    expect(r.text).toBe('{"error":"not_confirmed"}')
    expect(called('report.updateMany')).toHaveLength(0)
  })

  it('→ 200 {"ok":true,"remediated":true} and recomputes, guarded on remediatedAt:null', async () => {
    h.report = { ...R }
    const r = await post({ action: 'remediated', id: 'r1' })
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true,"remediated":true}')
    expect(args('report.updateMany')!.where).toEqual({ id: 'r1', remediatedAt: null })
    // No `{ uncapped: true }` here — unlike the abusive-report purge, a remediation is a normal
    // capped recompute. The absent second argument IS the distinction.
    expect(effects('recomputeTrust').map((e) => e.args)).toEqual([['p1']])
    expect(effects('syncEnforcement')[0].args).toEqual(['p1', { bd: true }, { persistedScore: 71, onHeld: expect.any(Function) }])
  })

  it('⚖️ a downgrade restore the identity gate parked → `held` in the body (absent when zero)', async () => {
    h.report = { ...R }
    h.syncHeld = 3
    const r = await post({ action: 'remediated', id: 'r1' })
    expect(r.text).toBe('{"ok":true,"remediated":true,"held":3}')
  })

  it('a second click → 200 {"ok":true,"remediated":false} with NO recompute', async () => {
    h.report = { ...R }
    h.updateManyCount = 0
    const r = await post({ action: 'remediated', id: 'r1' })
    expect(r.text).toBe('{"ok":true,"remediated":false}')
    expect(h.fx).toEqual([])
  })
})

/**
 * ⚠️ THE ONE BRANCH THE MIGRATION KNOWINGLY CHANGED, asserted rather than claimed away. There is no
 * try/catch around the switch, so a rejection from a call that is NOT individually caught used to
 * reach Next's default 500 HTML; `route()` now catches it and answers `{"error":"internal_error"}`
 * 500. Better (a structured code, and never the exception text — which here could carry a
 * reporter's identity), but it IS a wire change, and the DELIBERATE 500s must survive it.
 */
describe('the accepted wire change — and what it must NOT swallow', () => {
  it.each([
    ['confirm-report', { action: 'confirm-report', id: 'r1' }, 'report.findUnique'],
    ['dismiss-report', { action: 'dismiss-report', id: 'r1' }, 'report.updateMany'],
    ['approve', { action: 'approve', id: 'l1' }, 'listing.findUnique'],
    ['bulk-confirm', { action: 'bulk-confirm', ids: ['r1'] }, 'report.findMany'],
  ])('%s: an uncaught rejection → 500 {"error":"internal_error"}, never the exception text', async (_l, body, where) => {
    h.report = { id: 'r1', status: 'open', targetProfileId: 'p1', targetSellerId: null, listingId: null, severity: null, reporterProfileId: 'rep1' }
    h.listing = { id: 'l1' }
    h.throwOn = where
    const r = await post(body)
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"internal_error"}')
    expect(r.text).not.toContain('exploded')
  })

  it('takedown_failed keeps its OWN 500 body — the generic catch must not absorb it', async () => {
    h.report = { id: 'r1', status: 'open', targetProfileId: 'p1', targetSellerId: null, listingId: 'l1', severity: null, reporterProfileId: null }
    h.listingUpdateThrows = true
    expect((await post({ action: 'confirm-report', id: 'r1' })).text).toBe('{"error":"takedown_failed","listingId":"l1"}')
  })
})

/**
 * ⛔ A TAKEDOWN OF A TEACHER'S PROFILE PURGES /c/teachers TOO (2026-10-20). That page's 6h-ISR HTML names every live
 * profile — its grid's cards and, since SEO plan §3(a) item 12, a plain link to each profile past them ("More teachers",
 * c/[category]/teacher-links.tsx) — so a profile pulled here stayed named and linked there for up to six hours. Read off
 * the row the takedown already reads or writes (`listingType`), so another category's takedown purges exactly what it
 * did before, and nothing is read for it. Both languages, beside the home page.
 */
describe('/c/teachers — every moderation takedown of a teacher profile purges it, and only then', () => {
  // …and its later pages (`?page=N`, src/lib/category-pages.ts), by the category's paged tag (revalidate-lang.ts).
  const TEACHER_PAGES = ['/en/c/teachers', '/vi/c/teachers', 'tag:c-paged:teachers']
  const rep = (over: Row = {}) => ({ id: 'r1', status: 'open', targetProfileId: 'p1', targetSellerId: null, listingId: 'l1', severity: null, reporterProfileId: null, ...over })

  it('unpublish: a teacher profile → its page, the home page and /c/teachers; another listing → no /c/teachers', async () => {
    h.listingTypes = { l1: 'teacher' }
    expect((await post({ action: 'unpublish', id: 'l1' })).text).toBe('{"ok":true}')
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi', ...TEACHER_PAGES])
    // No read for it: the write's own row said so.
    expect(called('listing.findUnique')).toHaveLength(0)
    h.revalidated = []
    h.listingTypes = {}
    await post({ action: 'unpublish', id: 'l1' })
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  it('confirm-report: a teacher profile taken down → /c/teachers too; a failed takedown purges nothing', async () => {
    h.listingTypes = { l1: 'teacher' }
    h.report = rep()
    expect((await post({ action: 'confirm-report', id: 'r1' })).text).toBe('{"ok":true}')
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi', ...TEACHER_PAGES])
    h.revalidated = []; h.calls = []; h.fx = []
    h.report = rep()
    h.listingUpdateThrows = true
    expect((await post({ action: 'confirm-report', id: 'r1' })).status).toBe(500)
    expect(h.revalidated).toEqual([])
  })

  it('confirm-report of another listing purges no /c/teachers', async () => {
    h.report = rep()
    await post({ action: 'confirm-report', id: 'r1' })
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })

  it('bulk-confirm: /c/teachers after the takedown of each teacher profile in the batch — not after the others', async () => {
    h.listingTypes = { l2: 'teacher' }
    h.batchReports = [rep({ id: 'r1', listingId: 'l1' }), rep({ id: 'r2', listingId: 'l2' })]
    const r = await post({ action: 'bulk-confirm', ids: ['r1', 'r2'] })
    expect(r.text).toBe('{"ok":true,"confirmed":2,"skipped":0}')
    expect(h.revalidated).toEqual([
      '/en/listings/l1', '/vi/listings/l1', '/en', '/vi',
      '/en/listings/l2', '/vi/listings/l2', '/en', '/vi', ...TEACHER_PAGES,
    ])
  })

  it('reject: a removed teacher profile → /c/teachers too, its type read with the row the removal already reads', async () => {
    h.listing = { id: 'l1', verified: true, listingType: 'teacher' }
    expect((await post({ action: 'reject', id: 'l1' })).status).toBe(200)
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi', ...TEACHER_PAGES])
    expect(called('listing.findUnique')).toHaveLength(1)
    expect(args('listing.findUnique')!.select).toEqual({ id: true, verified: true, listingType: true })
    h.revalidated = []
    h.listing = { id: 'l1', verified: true, listingType: 'sell' }
    await post({ action: 'reject', id: 'l1' })
    expect(h.revalidated).toEqual(['/en/listings/l1', '/vi/listings/l1', '/en', '/vi'])
  })
})

/**
 * withdraw-deal — UNDO THE SELLER'S CONFIRMATION (owner, 2026-11-12). The route reads the REPORT, never the client, for
 * the thread: only a report filed FROM the chat (Report.conversationId) — never the reporter↔seller thread the console
 * derives for a listing or account report — and only while the case is open. The transaction itself
 * (service-deal-server.ts adminWithdrawDeal) is mocked; here the wiring, the codes and what the branch never touches.
 */
describe('withdraw-deal', () => {
  const SEEN = '2026-11-09T08:00:00.123Z'
  const R = { id: 'r1', status: 'open', conversationId: 'c1' }
  const withdraw = (over: Row = {}) => post({ action: 'withdraw-deal', id: 'r1', confirmedAt: SEEN, ...over })

  it('→ 200 {"ok":true}: the REPORT\'s own thread, the admin\'s email, the confirmation the card showed — and the case stays open', async () => {
    h.report = { ...R }
    const r = await withdraw()
    expect(r.status).toBe(200)
    expect(r.text).toBe('{"ok":true}')
    expect(args('report.findUnique')).toEqual({ where: { id: 'r1' }, select: { id: true, status: true, conversationId: true } })
    expect(h.withdrawCalls).toEqual([['c1', { admin: 'mod@eno.vn', reportId: 'r1', seenConfirmedAt: new Date(SEEN) }]])
    // Nothing else moves: no resolution, no listing write, no trust / enforcement / dispute effect, nothing purged.
    expect(called('report.update')).toHaveLength(0)
    expect(called('report.updateMany')).toHaveLength(0)
    expect(called('listing.update')).toHaveLength(0)
    expect(called('listing.updateMany')).toHaveLength(0)
    expect(called('$transaction')).toHaveLength(0)
    expect(h.fx).toEqual([])
    expect(h.revalidated).toEqual([])
  })

  it('⛔ a conversation id in the body is ignored — the thread is the report\'s', async () => {
    h.report = { ...R }
    await withdraw({ conversationId: 'someone-elses-thread' })
    expect(h.withdrawCalls[0][0]).toBe('c1')
  })

  it('unknown report → 404 {"error":"Not found"}, helper never called', async () => {
    const r = await withdraw()
    expect(r.status).toBe(404)
    expect(r.text).toBe('{"error":"Not found"}')
    expect(h.withdrawCalls).toEqual([])
  })

  it.each(['confirmed', 'dismissed', 'abusive'])('a %s case → 409 {"error":"already_resolved"}, helper never called', async (status) => {
    h.report = { ...R, status }
    const r = await withdraw()
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"already_resolved"}')
    expect(h.withdrawCalls).toEqual([])
  })

  it('⛔ a report with no conversationId (a listing / account report, whose thread the console only DERIVES) → 409 not_confirmed, helper never called', async () => {
    h.report = { ...R, conversationId: null }
    const r = await withdraw()
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"not_confirmed"}')
    expect(h.withdrawCalls).toEqual([])
  })

  it.each([
    ['missing', undefined],
    ['garbage', 'not-a-date'],
    ['a number', 1731139200000],
    ['empty', ''],
  ])('confirmedAt %s → 409 {"error":"not_confirmed"}, helper never called', async (_l, confirmedAt) => {
    h.report = { ...R }
    const r = await withdraw({ confirmedAt })
    expect(r.status).toBe(409)
    expect(r.text).toBe('{"error":"not_confirmed"}')
    expect(h.withdrawCalls).toEqual([])
  })

  it.each([
    ['already_reviewed', '{"error":"already_reviewed"}'],
    ['deal_declined', '{"error":"deal_declined"}'],
    ['not_confirmed', '{"error":"not_confirmed"}'],
    ['already_resolved', '{"error":"already_resolved"}'],
  ])('the helper refuses with %s → 409 %s', async (reason, text) => {
    h.report = { ...R }
    h.withdrawResult = { ok: false, reason }
    const r = await withdraw()
    expect(r.status).toBe(409)
    expect(r.text).toBe(text)
    expect(h.fx).toEqual([])
  })

  it('before the deal DDL (a missing table) → 503 {"error":"migration_pending"}', async () => {
    h.report = { ...R }
    h.withdrawThrows = Object.assign(new Error('The table `public.DealConfirmation` does not exist in the current database.'), { code: 'P2021' })
    const r = await withdraw()
    expect(r.status).toBe(503)
    expect(r.text).toBe('{"error":"migration_pending"}')
  })

  it('any other failure (a lock timeout, say) → 500 {"error":"internal_error"}, never the exception text', async () => {
    h.report = { ...R }
    h.withdrawThrows = new Error('canceling statement due to lock timeout')
    const r = await withdraw()
    expect(r.status).toBe(500)
    expect(r.text).toBe('{"error":"internal_error"}')
  })
})
