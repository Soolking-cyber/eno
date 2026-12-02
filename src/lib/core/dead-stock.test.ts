import { createHash } from 'node:crypto'
import { brotliDecompressSync } from 'node:zlib'
import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * Dead partner stock (src/lib/core/dead-stock.ts, owner 2026-12-02). Pinned: the WHERE, EXECUTED in PGlite against fixture
 * rows — only imported rows dead long enough go, and every reason to keep one keeps it; and the run — each batch deletes
 * under the same rule, queues the first-party media for the storage sweep and journals one audit row, a dry run writes
 * nothing.
 */

type Row = Record<string, any>
const NOW = new Date('2026-12-02T05:00:00Z')
const DAY = 24 * 60 * 60 * 1000
const ago = (d: number) => new Date(NOW.getTime() - d * DAY)
const STORE = 'https://sb.eno.vn/storage/v1/object/public/'

const h = vi.hoisted(() => ({ archive: [] as unknown[][], archiveFails: false, queries: [] as string[], ids: [] as string[][], gone: [] as Row[][], storage: [] as Row[], audits: [] as Row[], counts: [] as number[], seen: false, ran: true }))

vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => {
  // The tagged template's strings with each nested Prisma.sql spelled out (the rule is one), other values as '?'.
  const run = async (strings: TemplateStringsArray, values: unknown[]) => {
    const text = strings.reduce((acc, str, i) => acc + str + (i < values.length ? ((values[i] as { sql?: string })?.sql ?? '?') : ''), '')
    h.queries.push(text)
    if (/^\s*insert into "ListingArchive"/.test(text)) { if (h.archiveFails) throw new Error('archive down'); h.archive.push(values) }
    if (/^\s*select count/.test(text)) return [{ n: BigInt(h.counts.shift() ?? 0) }]
    if (/^\s*select l\.id[\s\S]*for update/.test(text)) return []
    if (/^\s*select l\.id/.test(text)) return (h.ids.shift() ?? []).map((id) => ({ id }))
    if (/^\s*select 1 from "DeadStockRun"/.test(text)) return h.ran ? [{}] : []
    if (/^\s*select 1 from "DeadStockSeen" limit/.test(text)) return h.seen ? [{}] : []
    if (/^\s*delete from "Listing"/.test(text)) return h.gone.shift() ?? []
    return []
  }
  const db: Row = {
    $queryRaw: (s: TemplateStringsArray, ...values: unknown[]) => run(s, values),
    $executeRaw: async (s: TemplateStringsArray, ...values: unknown[]) => { await run(s, values); return 0 },
  }
  db.$transaction = async (fn: (tx: Row) => unknown) => fn(db)
  return { db }
})
vi.mock('@/lib/compliance/audit', () => ({ appendAudit: async (_tx: unknown, input: Row) => { h.audits.push(input) } }))
vi.mock('@/lib/core/storage-tombstones', () => ({ writeTombstones: async (_tx: unknown, refs: Row[], reason: string) => { h.storage.push(...refs.map((r) => ({ ...r, reason }))); return refs.length } }))
vi.mock('@/lib/listing-image', () => ({
  listingObjectKey: (u: string) => {
    for (const bucket of ['listings', 'listing-videos'] as const) if (u.startsWith(`${STORE}${bucket}/`)) return { bucket, key: u.slice(`${STORE}${bucket}/`.length), url: u }
    return null
  },
}))

const { ARCHIVED_INFO, DEAD_STOCK, DEAD_STOCK_CLEARED_HIDDEN, DEAD_STOCK_OWNED_FEEDS, DEAD_STOCK_PROTECTED_SELLERS, DEAD_STOCK_SEED_UNTIL, deadStockAged, deadStockWhere, purgeDeadStock } = await import('./dead-stock')

type Pg = { exec: (sql: string) => Promise<unknown>; query: (sql: string, params?: unknown[]) => Promise<{ rows: Row[] }> }
const pglite = await (async (): Promise<{ PGlite: { create: () => Promise<Pg> } } | null> => {
  const specifier = '@electric-sql/pglite'
  try { return (await import(/* @vite-ignore */ specifier)) as { PGlite: { create: () => Promise<Pg> } } } catch { return null }
})()

describe.skipIf(!pglite)('deadStockWhere — EXECUTED in PGlite', () => {
  it('takes imported rows dead long enough, and keeps every row with a reason to stay', async () => {
    const pg = await pglite!.PGlite.create()
    await pg.exec(`
      set time zone 'Asia/Ho_Chi_Minh'; -- the production box's zone: the cutoffs must not move with it
      create table "Listing" (id text primary key, status text, "externalId" text, "updatedAt" timestamp, "sellerId" text, "takedownOrderId" text, "complianceStatus" text, "verificationNotes" text, "createdAt" timestamp, verified boolean not null default true, "soldAt" timestamp, "soldToProfileId" text, "soldChannel" text, "saleConfirmedAt" timestamp);
      create table "Seller" (id text primary key, "ownerId" text);
      insert into "Seller" values ('s', null), ('busy', null), ('steady', null), ('reported', null), ('cleared-report', null), ('claimed', 'p1'), ('${DEAD_STOCK_CLEARED_HIDDEN.sellers[0]}', 'p3'), ('${DEAD_STOCK_OWNED_FEEDS[0]}', 'p2'), ('${DEAD_STOCK_PROTECTED_SELLERS[0]}', null);
      create table "DeadStockSeen" ("listingId" text primary key, "firstSeenAt" timestamp, "status" text);
      create table "_hide_secondhand_20261016" (id text, hidden_at timestamptz);
      create table "Conversation" ("listingId" text); create table "Order" ("listingId" text); create table "Report" ("listingId" text, status text default 'open', "targetSellerId" text, "targetProfileId" text);
      create table "PartnerPurchaseLink" ("listingId" text); create table "TeacherProfile" ("listingId" text);`)
    const rows: [string, string, string | null, Date, string?, Row?][] = [
      ['expired-8d', 'expired', 'bds:1', ago(8)],
      ['stale-8d', 'stale', 'mioto:1', ago(8)],
      ['hidden-15d', 'hidden', 'tiki:1', ago(15)],
      ['removed', 'removed', 'nhatot:1', ago(90)], // a moderation tombstone
      ['edge-kept', 'expired', 'bds:20', new Date(ago(7).getTime() + 60 * 60 * 1000)], // 6 d 23 h: a session-zone slip of 7 h would take it
      ['edge-gone', 'expired', 'bds:21', new Date(ago(7).getTime() - 60 * 60 * 1000)], // 7 d 1 h
      ['not-seen', 'expired', 'bds:22', ago(90), 's', { seen: null }], // an old updatedAt this job never saw dead
      ['seen-yesterday', 'hidden', 'tiki:9', ago(90), 's', { seen: ago(1) }], // hidden by raw SQL: updatedAt is old, the hide is not
      ['active-importer', 'hidden', 'cps:1', ago(90), 'busy'],
      ['active-importer-expired', 'expired', 'cps:2', ago(90), 'busy'], // not hidden: nothing to bring back live
      ['steady-importer', 'hidden', 'st:1', ago(90), 'steady'], // its importer only updates: no new row, a live one touched
      ['claimed-hidden', 'hidden', 'cl:1', ago(90), 'claimed'],
      ['claimed-expired', 'expired', 'cl:2', ago(90), 'claimed'],
      ['feed-expired', 'expired', 'gp:1', ago(90), DEAD_STOCK_OWNED_FEEDS[0]],
      ['feed-hidden', 'hidden', 'gp:2', ago(90), DEAD_STOCK_OWNED_FEEDS[0]],
      ['unverified', 'expired', 'mod:1', ago(90)], // moderation's Unverify: no report, no note
      ['cleared', 'hidden', 'cps:10', ago(90), DEAD_STOCK_CLEARED_HIDDEN.sellers[0]], // claimed, importer live, source link — named by the owner
      ['cleared-chat', 'hidden', 'cps:11', ago(90), DEAD_STOCK_CLEARED_HIDDEN.sellers[0]],
      ['cleared-expired', 'expired', 'cps:12', ago(90), DEAD_STOCK_CLEARED_HIDDEN.sellers[0]], // hidden rows only
      ['cleared-live', 'active', 'cps:13', ago(1), DEAD_STOCK_CLEARED_HIDDEN.sellers[0]],
      ['showcase-pool', 'hidden', 'bachlong:1', ago(90)],
      ['licence-held', 'hidden', 'x:1', ago(90), 's', { notes: 'licence:held' }],
      ['expired-6d', 'expired', 'bds:2', ago(6)], // not dead long enough
      ['hidden-10d', 'hidden', 'tiki:2', ago(10)], // hidden needs 14 days
      ['active', 'active', 'bds:3', ago(90)],
      ['sold', 'sold', 'bds:4', ago(90)],
      ['posted-by-a-person', 'expired', null, ago(90)],
      ['protected-store', 'hidden', 'sdc:1', ago(90), DEAD_STOCK_PROTECTED_SELLERS[0]],
      ['esim', 'hidden', 'esim:viettel:1', ago(90)],
      ['plan', 'expired', 'plan:viettel:X', ago(90)],
      ['takedown', 'hidden', 'bds:5', ago(90), 's', { takedown: 'ord1' }],
      ['under-review', 'hidden', 'bds:6', ago(90), 's', { compliance: 'review' }],
      ['chat', 'expired', 'bds:7', ago(90)],
      ['order', 'expired', 'bds:8', ago(90)],
      ['report', 'expired', 'bds:9', ago(90)],
      ['purchase-link', 'expired', 'bds:10', ago(90)],
      ['teacher', 'hidden', 'bds:11', ago(90)],
      ['sold-on-eno', 'hidden', 'bds:14', ago(90)],
      ['sale-confirmed', 'hidden', 'bds:16', ago(90)],
      ['partner-sold-out', 'hidden', 'bds:17', ago(90)], // soldAt alone: the partner's item is gone
      ['was-bought', 'expired', 'bds:15', ago(90)],
      ['shop-reported', 'expired', 'bds:12', ago(90), 'reported'],
      ['shop-report-settled', 'expired', 'bds:13', ago(90), 'cleared-report'],
    ]
    for (const [id, status, ext, at, seller = 's', o = {}] of rows) {
      // updatedAt as UTC wall clock, the way Prisma stores it
      await pg.query(`insert into "Listing" values ($1, $2, $3, $4::timestamptz at time zone 'utc', $5, $6, $7, $8, $9::timestamptz at time zone 'utc')`, [id, status, ext, at.toISOString(), seller, o.takedown ?? null, o.compliance ?? 'clear', o.notes ?? null, ago(200).toISOString()])
      if (o.seen !== null) await pg.query(`insert into "DeadStockSeen" values ($1, $2::timestamptz at time zone 'utc', $3)`, [id, (o.seen ?? at).toISOString(), status])
    }
    await pg.query(`insert into "Listing" values ('fresh', 'active', 'cps:9', now(), 'busy', null, 'clear', null, $1::timestamptz at time zone 'utc')`, [ago(3).toISOString()])
    await pg.query(`insert into "Listing" values ('steady-live', 'active', 'st:9', $1::timestamptz at time zone 'utc', 'steady', null, 'clear', null, $2::timestamptz at time zone 'utc')`, [ago(2).toISOString(), ago(300).toISOString()])
    await pg.query(`update "Listing" set verified = false where id = 'unverified'`)
    await pg.query(`update "Listing" set "soldAt" = '2026-01-01' where id = 'partner-sold-out'`)
    await pg.query(`update "Listing" set "soldChannel" = 'eno' where id = 'sold-on-eno'`)
    await pg.query(`update "Listing" set "saleConfirmedAt" = '2026-01-01' where id = 'sale-confirmed'`)
    await pg.query(`update "Listing" set "soldToProfileId" = 'p9' where id = 'was-bought'`)
    await pg.query(`insert into "_hide_secondhand_20261016" values ('showcase-pool', now())`)
    for (const [t, id] of [['Conversation', 'cleared-chat'], ['PartnerPurchaseLink', 'cleared'], ['Conversation', 'chat'], ['Order', 'order'], ['Report', 'report'], ['PartnerPurchaseLink', 'purchase-link'], ['TeacherProfile', 'teacher']]) await pg.query(`insert into "${t}" ("listingId") values ($1)`, [id])
    await pg.query(`insert into "Report" (status, "targetSellerId") values ('open', 'reported'), ('dismissed', 'cleared-report')`)
    // a child row that names no listing (Report, Review, TeacherProfile may) must not turn every `not in` into unknown
    for (const t of ['Conversation', 'Order', 'Report', 'PartnerPurchaseLink', 'TeacherProfile']) await pg.query(`insert into "${t}" ("listingId") values (null)`)
    const w = deadStockWhere(NOW)
    expect(w.text).not.toMatch(/not exists/) // hashed lists only (see deadStockBase)
    const got = (await pg.query(`select l.id from "Listing" l where ${w.text}`, w.values)).rows.map((r) => r.id).sort()
    expect(got).toEqual(['active-importer-expired', 'cleared', 'edge-gone', 'expired-8d', 'feed-expired', 'hidden-15d', 'partner-sold-out', 'shop-report-settled', 'stale-8d'])
    // an open report on the shop's OWNER keeps its rows too (the owned feed)
    await pg.query(`insert into "Report" (status, "targetProfileId") values ('open', 'p2')`)
    expect((await pg.query(`select l.id from "Listing" l where ${w.text}`, w.values)).rows.map((r) => r.id)).not.toContain('feed-expired')
    await pg.query(`delete from "Report" where "targetProfileId" = 'p2'`)
    // …and a row of that storefront hidden after the owner's word is under the ordinary rules
    const later = deadStockWhere(new Date(NOW.getTime() + 60 * DAY))
    await pg.query(`update "Listing" set "updatedAt" = '2026-12-03' where id = 'cleared'`)
    expect((await pg.query(`select l.id from "Listing" l where ${later.text}`, later.values)).rows.map((r) => r.id)).not.toContain('cleared')
    await pg.query(`update "Listing" set "updatedAt" = $1::timestamptz at time zone 'utc' where id = 'cleared'`, [ago(90).toISOString()])
    // the age-only count (the dry run's ifSeeded) adds exactly the rows whose clock has not run
    const a = deadStockAged(NOW)
    // what the archive keeps: the whole row but the media and the derived search text — EXECUTED
    await pg.exec(`alter table "Listing" add images text default '["x"]', add video text default 'v', add "searchText" text default 's', add title text default 'Căn hộ'`)
    const info = (await pg.query(`select ${ARCHIVED_INFO.text} as info from "Listing" l where l.id = 'expired-8d'`)).rows[0].info
    expect(info).toMatchObject({ id: 'expired-8d', status: 'expired', externalId: 'bds:1', title: 'Căn hộ' })
    for (const k of ['images', 'video', 'searchText']) expect(info).not.toHaveProperty(k)
    const aged = (await pg.query(`select l.id from "Listing" l where ${a.text}`, a.values)).rows.map((r) => r.id)
    expect(aged.filter((id) => !got.includes(id)).sort()).toEqual(['not-seen', 'seen-yesterday'])
  }, 60_000)
})

describe('purgeDeadStock — the run', () => {
  beforeEach(() => { h.archive = []; h.archiveFails = false; h.queries = []; h.ids = []; h.gone = []; h.storage = []; h.audits = []; h.counts = []; h.seen = false; h.ran = true })

  it('a dry run only counts', async () => {
    h.counts = [0, 130_000]
    expect(await purgeDeadStock(NOW, { dryRun: true })).toEqual({ archiveExpired: 0, deleted: 0, mediaQueued: 0, seen: 0, revived: 0, remaining: 0, dryRun: true, ifSeeded: 130_000 })
    expect(h.queries.some((q) => /delete|insert/.test(q))).toBe(false)
  })

  it('deletes under the rule, queues first-party media only, journals each batch, and stops when nothing is left', async () => {
    h.ids = [['a', 'b'], []]
    h.gone = [[
      { id: 'a', info: { id: 'a', title: 'Căn hộ Q1', price: 12000000 }, images: JSON.stringify([`${STORE}listings/imported/a1.webp`, 'https://cdn.partner.vn/x.jpg']), video: null },
      { id: 'b', info: { id: 'b', title: 'Xe\nmáy' }, images: JSON.stringify([`${STORE}listings/imported/b1.webp`]), video: `${STORE}listing-videos/b.mp4` },
    ]]
    h.counts = [0]
    const r = await purgeDeadStock(NOW)
    expect(r).toEqual({ archiveExpired: 0, deleted: 2, mediaQueued: 3, seen: 0, revived: 0, remaining: 0, dryRun: false })
    expect(h.storage).toEqual([
      { bucket: 'listings', path: 'imported/a1.webp', reason: 'dead_stock' },
      { bucket: 'listings', path: 'imported/b1.webp', reason: 'dead_stock' },
      { bucket: 'listing-videos', path: 'b.mp4', reason: 'dead_stock' },
    ])
    expect(h.audits).toHaveLength(1)
    expect(h.audits[0]).toMatchObject({ action: 'listing.dead_stock_deleted', subjectType: 'listing', detail: { count: 2, ids: ['a', 'b'], mediaQueued: 3 } })
    // ⛔ the text is saved in the same transaction: one compressed row, every deleted listing in it, its own checksum
    expect(h.archive).toHaveLength(1)
    const data = h.archive[0].find((v): v is Buffer => Buffer.isBuffer(v))!
    expect(brotliDecompressSync(data).toString('utf8').trimEnd().split('\n').map((l) => JSON.parse(l))).toEqual([
      { id: 'a', title: 'Căn hộ Q1', price: 12000000 }, { id: 'b', title: 'Xe\nmáy' },
    ])
    expect(h.archive[0]).toContain(2)
    expect(h.archive[0]).toContain(createHash('sha256').update(data).digest('hex'))
    // the delete carries the whole rule again, not only the ids
    const del = h.queries.find((q) => /delete from "Listing"/.test(q))!
    // ⛔ and the rows are locked by an EARLIER statement, so the delete's snapshot sees every chat committed before the lock
    expect(h.queries.findIndex((q) => /for update/.test(q))).toBeGreaterThanOrEqual(0)
    expect(h.queries.findIndex((q) => /for update/.test(q))).toBeLessThan(h.queries.indexOf(del))
    expect(del).toMatch(/l\.id not in \(select c\."listingId" from "Conversation"/)
  })

  it('a batch whose rows all gained a reason to stay ends the run (no spinning on the same ids)', async () => {
    h.ids = [['a'], ['a'], ['a']]
    h.gone = [[]]
    h.counts = [1]
    expect(await purgeDeadStock(NOW)).toMatchObject({ deleted: 0, remaining: 1 })
    expect(h.queries.filter((q) => /delete from "Listing"/.test(q))).toHaveLength(1)
  })

  it('⛔ ?seed=1 backdates the clock only while DeadStockSeen is empty, and only for the 2026-12-02 backlog', async () => {
    const insert = () => h.queries.find((q) => /insert into "DeadStockSeen"/.test(q))!
    await purgeDeadStock(NOW, { seedFromUpdatedAt: true })
    expect(insert()).toMatch(/least\(l\."updatedAt"/)
    h.queries = []
    await purgeDeadStock(DEAD_STOCK_SEED_UNTIL, { seedFromUpdatedAt: true })
    expect(insert()).not.toMatch(/least\(/)
    h.queries = []; h.seen = true
    await purgeDeadStock(NOW, { seedFromUpdatedAt: true })
    expect(insert()).not.toMatch(/least\(/)
  })

  it('⛔ the clock restarts after a day without a run, and for a row whose status changed', async () => {
    await purgeDeadStock(NOW)
    expect(h.queries.some((q) => /^\s*delete from "DeadStockSeen"\s*$/.test(q))).toBe(false)
    expect(h.queries.findIndex((q) => /insert into "DeadStockRun"/.test(q))).toBeGreaterThan(h.queries.findIndex((q) => /insert into "DeadStockSeen"/.test(q))) // a failed run watched nothing
    const revive = h.queries.findIndex((q) => /delete from "DeadStockSeen" s/.test(q))
    expect(h.queries[revive]).toMatch(/\(s\."listingId", s\."status"\) not in \(select l\.id, l\.status from "Listing" l/)
    expect(h.queries[revive]).not.toMatch(/not exists/) // hashed, never a nested loop
    expect(revive).toBeLessThan(h.queries.findIndex((q) => /insert into "DeadStockSeen"/.test(q))) // then seen afresh, now
    h.queries = []; h.ran = false
    await purgeDeadStock(NOW)
    expect(h.queries.some((q) => /^\s*delete from "DeadStockSeen"\s*$/.test(q))).toBe(true)
  })

  it('⛔ no copy, no delete: a failed archive write fails the batch (its transaction rolls back) before any photo is queued', async () => {
    h.ids = [['a']]
    h.gone = [[{ id: 'a', info: { id: 'a' }, images: JSON.stringify([`${STORE}listings/a.webp`]), video: null }]]
    h.archiveFails = true
    await expect(purgeDeadStock(NOW)).rejects.toThrow('archive down')
    expect(h.storage).toEqual([])
    expect(h.audits).toEqual([])
  })

  it('the archive drops what is past its year, every run', async () => {
    await purgeDeadStock(NOW)
    expect(h.queries.some((q) => /delete from "ListingArchive" where "keepUntil" </.test(q))).toBe(true)
    expect(DEAD_STOCK.archiveDays).toBe(366)
  })

  it('the rule\'s ages', () => {
    expect([DEAD_STOCK.fastDays, DEAD_STOCK.hiddenDays]).toEqual([7, 14])
  })
})
