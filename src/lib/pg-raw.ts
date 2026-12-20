/**
 * Raw SQL that Prisma 8 cannot express: SQL assembled at run time (Prisma 7's `$queryRawUnsafe`, `Prisma.sql` /
 * `Prisma.join` / `Prisma.raw` / `Prisma.empty`). Prisma 8's raw lane (`db8.raw.sql`) takes a fixed template only, so
 * these run on the SHARED pg.Pool (the one both clients use — src/lib/db8.ts) through this module.
 *
 * ⛔ SAME VALUES AS PRISMA 7's RAW QUERIES, NOT pg's DEFAULTS (plan review 2026-12-20, defect 4, measured):
 *   - `timestamp` (without time zone, what every Prisma DateTime column is) and `date` read as UTC — pg's default reads
 *     them in the PROCESS time zone, so the Mac (+07) and the box (UTC) would disagree by 7 hours;
 *   - a Date parameter is sent as UTC ISO text — pg's default sends local time, which a `timestamp` column stores shifted;
 *   - `int8` (count(*), bigint columns) reads as a JS bigint, as Prisma 7 returned it;
 *   - the same inside arrays: Date elements of an array parameter, and `timestamp[]` / `date[]` / `int8[]` results.
 *   `numeric` reads as its decimal TEXT (Prisma 7 gave a Decimal object): port each such use explicitly.
 * These are set per query: the global pg type parsers are shared with Prisma 7's adapter and are not touched.
 *
 * ⛔ A TRANSACTION OPENED HERE (`pgTransaction`) IS ITS OWN CONNECTION: never call `db8` inside it — a Prisma 8 write
 * sends its own BEGIN/COMMIT and would commit this transaction early (measured). Inside a db8 transaction use `tx.raw`.
 */
import 'server-only'
import { Pool, type PoolClient, type QueryResultRow } from 'pg'
import { types as pgTypes } from 'pg'
import { db as db7 } from '@/lib/db'
import { logError } from '@/lib/log'

const TIMESTAMP_OID = 1114
const DATE_OID = 1082
const INT8_OID = 20
// Their arrays (gate 2026-12-20: pg's default array parsers read the elements in local time too).
const TIMESTAMP_ARRAY_OID = 1115
const DATE_ARRAY_OID = 1182
const INT8_ARRAY_OID = 1016

const utcTimestamp = (v: string) => new Date(`${v.replace(' ', 'T')}Z`)
const utcDate = (v: string) => new Date(`${v}T00:00:00Z`)
const bigint = (v: string) => BigInt(v)
/** pg-types' own array-literal parser (`{a,b,NULL}`, quoting, nesting) with our element parser. */
// pg-types 2.x (what pg 8 installs) exposes `arrayParser.create(v, el).parse()`; its @types copy declares a plain function.
type ArrayParser = ((v: string, el: (e: string) => unknown) => unknown[]) & { create?: (v: string, el: (e: string) => unknown) => { parse(): unknown[] } }
const arrayOf = (el: (v: string) => unknown) => (v: string) => {
  const ap = pgTypes.arrayParser as unknown as ArrayParser
  return ap.create ? ap.create(v, el).parse() : ap(v, el)
}

/** Per-query type parsers (pg's `types` query option): Prisma 7's raw values, see the header. */
const prismaLikeTypes = {
  getTypeParser(oid: number, format?: 'text' | 'binary') {
    if (format !== 'binary') {
      if (oid === TIMESTAMP_OID) return utcTimestamp
      if (oid === DATE_OID) return utcDate
      if (oid === INT8_OID) return bigint
      if (oid === TIMESTAMP_ARRAY_OID) return arrayOf(utcTimestamp)
      if (oid === DATE_ARRAY_OID) return arrayOf(utcDate)
      if (oid === INT8_ARRAY_OID) return arrayOf(bigint)
    }
    return pgTypes.getTypeParser(oid, format as 'text')
  },
} as const

/** A parameter as Prisma 7 sent it: a Date as UTC ISO text, inside arrays too (`= ANY(${dates})`). */
function param(v: unknown): unknown {
  if (v instanceof Date) return v.toISOString()
  if (Array.isArray(v)) return v.map(param)
  return v
}

/** A piece of SQL with its parameters, composable like Prisma 7's `Prisma.sql`. */
export class Sql {
  constructor(readonly strings: readonly string[], readonly values: readonly unknown[]) {}
  /** `$1…$n` text and the flat parameter list, nested pieces inlined. */
  toQuery(): { text: string; values: unknown[] } {
    const values: unknown[] = []
    const walk = (s: Sql): string =>
      s.strings.reduce((out, str, i) => {
        if (i === s.values.length) return out + str
        const v = s.values[i]
        if (v instanceof Sql) return out + str + walk(v)
        values.push(param(v))
        return `${out}${str}$${values.length}`
      }, '')
    return { text: walk(this), values }
  }
}

/** `sql\`select … where id = ${id}\`` — values become parameters; another `Sql` is spliced in. */
export function sql(strings: TemplateStringsArray, ...values: unknown[]): Sql {
  return new Sql([...strings], values)
}
/** Trusted SQL text spliced in as is (identifiers, directions you chose) — never user input. Prisma 7's `Prisma.raw`. */
export function raw(text: string): Sql {
  return new Sql([text], [])
}
/** Nothing. Prisma 7's `Prisma.empty`. */
export const empty = raw('')
/** Values (or pieces) joined by `separator` — `IN (${join(ids)})`. Prisma 7's `Prisma.join`. */
export function join(items: readonly unknown[], separator = ', '): Sql {
  if (items.length === 0) throw new Error('join(): an empty list is not valid SQL (Prisma.join refused it too)')
  return new Sql(['', ...Array(items.length - 1).fill(separator), ''], items)
}

type Runner = Pool | PoolClient
function sharedPool(): Pool {
  // ⛔ Under vitest only the harness's database (src/test/pg8.ts registers it): never the shared pool, which `@/lib/db`
  // builds from the environment's DATABASE_URL — the production tunnel in a shell with the main checkout's .env.
  if (process.env.VITEST) {
    const test = (globalThis as { enoPgRawTestPool?: Pool }).enoPgRawTestPool
    if (!test) throw new Error('pg-raw under vitest: no test database — use src/test/pg8.ts (await pg8()) first')
    return test
  }
  void db7 // importing @/lib/db is what builds the shared pool
  const pool = (globalThis as { enoPgPool?: Pool }).enoPgPool
  if (!pool) throw new Error('pg-raw: no shared pg.Pool (see src/lib/db.ts / src/lib/db8.ts)')
  return pool
}

/** Rows of a query — Prisma 7's `$queryRaw` / `$queryRawUnsafe`. Pass `on` to run on a `pgTransaction` client. */
export async function pgQuery<T extends QueryResultRow = Record<string, unknown>>(q: Sql | { text: string; values?: readonly unknown[] }, on?: Runner): Promise<T[]> {
  const { text, values } = q instanceof Sql ? q.toQuery() : { text: q.text, values: (q.values ?? []).map(param) }
  const res = await (on ?? sharedPool()).query<T>({ text, values: values as unknown[], types: prismaLikeTypes })
  return res.rows
}

/** Rows affected — Prisma 7's `$executeRaw` / `$executeRawUnsafe`. */
export async function pgExecute(q: Sql | { text: string; values?: readonly unknown[] }, on?: Runner): Promise<number> {
  const { text, values } = q instanceof Sql ? q.toQuery() : { text: q.text, values: (q.values ?? []).map(param) }
  const res = await (on ?? sharedPool()).query({ text, values: values as unknown[], types: prismaLikeTypes })
  return res.rowCount ?? 0
}

/** Prisma 7's interactive-transaction timeout, as db8 keeps it (src/lib/db8.ts). */
export const PG_TRANSACTION_TIMEOUT_MS = 5_000

/**
 * A transaction for dynamic SQL — its own connection, BEGIN … COMMIT, ROLLBACK on a throw. ⛔ No `db8` inside (header).
 * ⛔ A DEADLINE, like every Prisma transaction here: past `timeoutMs` (5 s) it rejects and the connection is DESTROYED, not
 * rolled back and reused — the callback may still be running a query on it, and a closed connection is rolled back by
 * the server and frees its locks.
 * ⛔ AN 'error' LISTENER WHILE CHECKED OUT: pg-pool removes its own for that time, so a connection the server or a pooler
 * drops mid-transaction would otherwise be an unhandled 'error' event and take the process down (db.ts guards idle ones).
 */
export async function pgTransaction<R>(
  fn: (client: PoolClient) => Promise<R>,
  opts: { isolationLevel?: 'Serializable' | 'RepeatableRead' | 'ReadCommitted'; pool?: Pool; timeoutMs?: number } = {},
): Promise<R> {
  const client = await (opts.pool ?? sharedPool()).connect()
  let broken: Error | null = null
  const onError = (e: Error) => { broken ??= e; logError(e, { op: 'pg-raw.transaction.connection' }) }
  client.on('error', onError)
  const ms = opts.timeoutMs ?? PG_TRANSACTION_TIMEOUT_MS
  let timer: ReturnType<typeof setTimeout> | undefined
  const deadline = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      broken ??= new Error(`pgTransaction: timed out after ${ms} ms`)
      reject(broken)
    }, ms)
  })
  try {
    const level = { Serializable: 'SERIALIZABLE', RepeatableRead: 'REPEATABLE READ', ReadCommitted: 'READ COMMITTED' }[opts.isolationLevel ?? 'ReadCommitted']
    await Promise.race([client.query(`BEGIN ISOLATION LEVEL ${level}`), deadline])
    const out = await Promise.race([fn(client), deadline])
    // ⛔ An aborted transaction (a statement failed and the callback caught it) does not make COMMIT throw: the server
    // answers it with ROLLBACK. Returning `out` then would report writes as saved that were not (gate 2026-12-20).
    const done = await Promise.race([client.query('COMMIT'), deadline])
    if (done.command !== 'COMMIT') throw new Error(`pgTransaction: the transaction was aborted (COMMIT answered ${done.command}); nothing was saved`)
    return out
  } catch (e) {
    // Timed out or dropped: the connection is destroyed below, which rolls back. Otherwise roll back on it; a failed
    // ROLLBACK means the connection is unusable, so it is destroyed too.
    if (!broken) {
      try { await client.query('ROLLBACK') } catch (r) { broken = r as Error; logError(r, { op: 'pg-raw.rollback' }) }
    }
    throw e
  } finally {
    clearTimeout(timer)
    client.off('error', onError)
    client.release(broken ?? undefined) // an Error destroys the connection instead of returning it to the pool
  }
}
