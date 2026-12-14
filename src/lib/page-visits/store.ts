import { createHash, randomBytes } from 'node:crypto'
import { db } from '@/lib/db'
import { logError } from '@/lib/log'
import { coarseUserAgent } from '@/lib/site-stats-shared'

/**
 * Visits wait in memory and go to Postgres in ONE statement every 30 s (the page-speed totals' design, src/lib/rum/store.ts): opening a page never
 * waits for the database. A restart loses at most the last half minute.
 * ⛔ NOTHING ABOUT A VISITOR IS STORED: the row is a page and a number. To count somebody who reloads once, a digest of address + browser family +
 * page is held in memory for half an hour, under a key made at start and kept nowhere.
 */
const FLUSH_EVERY_MS = 30_000
const SAME_VISIT_MS = 30 * 60_000
const MAX_PENDING = 2_000 // pages waiting to be written
const MAX_SEEN = 50_000
/**
 * Anyone can send a made-up address, and nothing here knows every real one. Past this many pages (about four times what eno.vn has) no new one gets a
 * row; those that have one go on counting. Then, at most every six hours, the least opened rows make room (never one opened today), and the log says so.
 */
export const MAX_PAGES = 100_000
const MAKE_ROOM = 20_000
const MAKE_ROOM_EVERY_MS = 6 * 3_600_000
/** As /privacy says: a page nobody has opened for this long loses its row (an expired listing, a closed shop). The page-speed totals' 400 days. */
export const RETENTION_DAYS = 400

type Store = { pending: Map<string, number>; seen: Map<string, number>; key: Buffer; timer: ReturnType<typeof setInterval> | null; flushing: boolean; logged: Map<string, number>; roomAt: number; keptAt: number }
const G = globalThis as unknown as { __enoPageVisits?: Store }
const store = (): Store => (G.__enoPageVisits ??= { pending: new Map(), seen: new Map(), key: randomBytes(32), timer: null, flushing: false, logged: new Map(), roomAt: 0, keptAt: 0 })

/** Counts this visit unless the same browser opened the same page in the last half hour. True when it counted. */
export function recordVisit(page: string, ip: string, userAgent: string, now = Date.now()): boolean {
  const s = store()
  const id = createHash('sha256').update(s.key).update(`${ip} ${coarseUserAgent(userAgent)} ${page}`).digest('base64')
  if ((s.seen.get(id) ?? 0) > now) return false
  if (s.seen.size >= MAX_SEEN) for (const [k, until] of s.seen) if (until <= now) s.seen.delete(k)
  // Full of fresh visits: more pages an hour than this site has ever had. Not counting is the safe side.
  if (s.seen.size >= MAX_SEEN) return false
  if (!s.pending.has(page) && s.pending.size >= MAX_PENDING) return false
  s.seen.set(id, now + SAME_VISIT_MS)
  s.pending.set(page, (s.pending.get(page) ?? 0) + 1)
  if (!s.timer) {
    s.timer = setInterval(() => { void flushVisits() }, FLUSH_EVERY_MS)
    s.timer.unref?.()
  }
  return true
}

/** What the page shows: the stored number and what still waits here. 0 = cannot tell, and the footer shows nothing. */
export async function visitsTo(page: string): Promise<number> {
  const waiting = store().pending.get(page) ?? 0
  try {
    const rows = await db.$queryRaw<Array<{ n: bigint }>>`select n from page_visits where page = ${page}`
    return Number(rows[0]?.n ?? 0) + waiting
  } catch (e) {
    note(e, 'page-visits.read')
    return 0
  }
}

export async function flushVisits(now = Date.now()): Promise<number> {
  const s = store()
  for (const [k, until] of s.seen) if (until <= now) s.seen.delete(k)
  if (s.flushing || !s.pending.size) return 0
  s.flushing = true
  const batch = s.pending
  s.pending = new Map()
  try {
    // Vietnam's day, in address order (two processes writing at a deploy never lock each other out).
    const rows = [...batch].sort(([a], [b]) => (a < b ? -1 : 1))
    const written = await db.$executeRaw`
      insert into page_visits (page, n, first_day, last_day)
      select page, n, d, d
        from unnest(${rows.map(([p]) => p)}::text[], ${rows.map(([, n]) => n)}::bigint[]) as t(page, n),
             (select (now() at time zone 'Asia/Ho_Chi_Minh')::date as d) as today
       where (select reltuples from pg_class where oid = 'public.page_visits'::regclass) < ${MAX_PAGES}::bigint
          or exists (select 1 from page_visits v where v.page = t.page)
      on conflict (page) do update set n = page_visits.n + excluded.n, last_day = excluded.last_day`
    // What follows never throws: the batch above is written, and adding it back would count it twice.
    if (written < rows.length) {
      note(new Error(`page_visits is full: ${rows.length - written} new pages got no row`), 'page-visits.full')
      if (now - s.roomAt > MAKE_ROOM_EVERY_MS) {
        s.roomAt = now
        await db.$executeRaw`
          delete from page_visits where page in (
            select page from page_visits where last_day < (now() at time zone 'Asia/Ho_Chi_Minh')::date order by n, last_day limit ${MAKE_ROOM}::bigint)`
          .catch((e) => note(e, 'page-visits.make-room'))
      }
    }
    if (now - s.keptAt > 86_400_000) {
      s.keptAt = now
      await db.$executeRaw`delete from page_visits where last_day < (now() at time zone 'Asia/Ho_Chi_Minh')::date - ${RETENTION_DAYS}::int`
        .catch((e) => note(e, 'page-visits.retention'))
    }
    return written
  } catch (e) {
    // One transaction: a failure wrote nothing, so adding the batch back cannot count twice. No table yet: these visits are lost, as the DDL's header says.
    if (!/page_visits.*does not exist/.test(String((e as Error)?.message))) for (const [p, n] of batch) s.pending.set(p, (s.pending.get(p) ?? 0) + n)
    note(e, 'page-visits.flush')
    return 0
  } finally {
    s.flushing = false
  }
}

/** Each kind every 10 minutes at most: the counter sits on every page, and a missing table must not fill the log. */
function note(e: unknown, op: string) {
  const s = store()
  if (Date.now() - (s.logged.get(op) ?? 0) < 10 * 60_000) return
  s.logged.set(op, Date.now())
  logError(e, { op })
}

/** Tests only. */
export function __resetPageVisits(): void {
  const s = G.__enoPageVisits
  if (s?.timer) clearInterval(s.timer)
  G.__enoPageVisits = undefined
}
