/**
 * Database error tests that hold for EVERY path while code moves from Prisma 7 (`@/lib/db`) to Prisma 8 (`@/lib/db8`):
 *   - Prisma 7 wraps Postgres errors as PrismaClientKnownRequestError with its own codes (P2002 …), and a raw query's
 *     failure as P2010 with the SQLSTATE in `meta.code`;
 *   - Prisma 8 passes Postgres's error through as SqlQueryError (`kind: 'sql_query'`, `sqlState`, `constraint`) — the
 *     class is not part of @prisma/orm-postgres's public surface, so it is recognised by shape;
 *   - pg itself (src/lib/pg-raw.ts) throws DatabaseError with the SQLSTATE in `code` and the name in `constraint`.
 *
 * ⛔ Prisma 7's P2025 ("record to update/delete not found") has NO Prisma 8 error: `updateFirst` / `deleteFirst` return
 * `null`, and `updateAll` an empty array, when nothing matched. Ported code tests the result, not a catch.
 */
type Obj = Record<string, unknown>
const isObj = (e: unknown): e is Obj => typeof e === 'object' && e !== null

/** The SQLSTATE of a database error from any of the three paths, else null. */
export function sqlState(e: unknown): string | null {
  if (!isObj(e)) return null
  if (e.kind === 'sql_query' && typeof e.sqlState === 'string') return e.sqlState
  // pg's DatabaseError: a five-character SQLSTATE in `code`, with the server's severity beside it.
  if (typeof e.code === 'string' && /^[0-9A-Z]{5}$/.test(e.code) && typeof e.severity === 'string') return e.code
  // Prisma 7 raw query failure (P2010): through the pg driver adapter the server's code is
  // meta.driverAdapterError.cause.originalCode; older engines put it in meta.code.
  const meta = isObj(e.meta) ? e.meta : null
  if (e.code === 'P2010' && meta) {
    const dae = isObj(meta.driverAdapterError) ? meta.driverAdapterError : null
    const cause = dae && isObj(dae.cause) ? dae.cause : null
    const code = cause?.originalCode ?? meta.code
    if (typeof code === 'string' && /^[0-9A-Z]{5}$/.test(code)) return code
  }
  return null
}

function p7Code(e: unknown): string | null {
  return isObj(e) && typeof e.code === 'string' && /^P\d{4}$/.test(e.code) ? e.code : null
}

/** A unique (or primary-key) violation. */
export const isUniqueViolation = (e: unknown) => sqlState(e) === '23505' || p7Code(e) === 'P2002'
/** A foreign-key violation. */
export const isForeignKeyViolation = (e: unknown) => sqlState(e) === '23503' || p7Code(e) === 'P2003'
/** The table does not exist (a deploy ahead of its DDL). */
export const isMissingTable = (e: unknown) => sqlState(e) === '42P01' || p7Code(e) === 'P2021'
/** The column does not exist (a deploy ahead of its DDL). */
export const isMissingColumn = (e: unknown) => sqlState(e) === '42703' || p7Code(e) === 'P2022'
/** A serialization failure or deadlock: the transaction may be retried. */
export const isSerializationFailure = (e: unknown) => sqlState(e) === '40001' || sqlState(e) === '40P01' || p7Code(e) === 'P2034'

/** The violated constraint's name, when the error carries it (Prisma 8 and pg do; Prisma 7 reports fields instead). */
export function violatedConstraint(e: unknown): string | null {
  return isObj(e) && typeof e.constraint === 'string' ? e.constraint : null
}
