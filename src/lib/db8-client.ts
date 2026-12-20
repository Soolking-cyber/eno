/**
 * How every Prisma 8 client in eno.vn is built: the app's (`@/lib/db8`) and the test harness's (src/test/pg8.ts) come
 * from this one factory, so the harness tests the options production runs with — the 5 s transaction timeout above all
 * (gate 2026-12-20). No side effects: importing this opens nothing.
 */
import postgres from '@prisma/orm-postgres/runtime'
import { contractFromJson } from '@prisma/orm-postgres/static'
import type { Pool } from 'pg'
import type { Contract } from '@/prisma/contract'
import contractJson from '@/prisma/contract.json'

const g = globalThis as unknown as { prisma8Contract?: ReturnType<typeof contractFromJson<Contract>> }

/** The contract, parsed on first use and once per process (~130 ms; Next evaluates this module in several bundles). */
export function getContract() {
  return (g.prisma8Contract ??= contractFromJson<Contract>(contractJson as never))
}

/**
 * Prisma 7's default interactive-transaction timeout, kept for every Prisma 8 transaction (Prisma 8's own default is
 * none). Prisma 7's `maxWait` (the wait for a connection) has no Prisma 8 counterpart.
 */
export const TRANSACTION_TIMEOUT_MS = 5_000

const log = {
  info() {},
  // CONTRACT.SIGNATURE_MISSING until the database is signed (`prisma db sign`, the owner's call); the rest is worth seeing.
  warn(e: unknown) { if ((e as { code?: string })?.code !== 'CONTRACT.SIGNATURE_MISSING') console.warn('[db8]', e) },
  error(e: unknown) { console.error('[db8]', e) },
}

export function createDb8(pool: Pool) {
  const client = postgres({ contract: getContract(), pg: pool, log, transactionOptions: { timeout: TRANSACTION_TIMEOUT_MS } })
  guardObjectWhere(client.orm.public.Category)
  return client
}

const GUARDED = Symbol.for('eno.db8.objectWhereGuard')

/**
 * ⛔ `.where({ key: undefined })` THROWS (2026-12-20). Prisma 8's object form DROPS a key whose value is undefined, so
 * `.where({ profileId: undefined }).first()` reads the table's FIRST ROW (measured; Prisma 7's findUnique threw). A port
 * would then hand one person's row to another on a bad input. scripts/prisma8-lint.mjs refuses a literal object argument,
 * but not a variable or a ternary — so every model's collection (they share one prototype, `CollectionBase`, in the
 * client and in its transactions) checks it here, once per process, and refuses an empty `.where({})` (no condition)
 * too. Callbacks (`.eq()` matches nothing for undefined), where8From7 (callbacks) and `whereUnique` (refuses a missing
 * key itself) are untouched. Pinned in pg8.semantics.test.ts.
 */
function guardObjectWhere(collection: object) {
  const proto = Object.getPrototypeOf(collection) as Record<PropertyKey, unknown> & { where: (this: unknown, ...a: unknown[]) => unknown }
  if (proto[GUARDED]) return
  if (typeof proto.where !== 'function') throw new Error('db8: the Prisma 8 collection has no where() to guard — check the runtime version')
  const where = proto.where
  proto.where = function guardedWhere(this: unknown, ...args: unknown[]) {
    const arg = args[0]
    // Plain objects only (the filter form); `.where(undefined | null)` already throws in Prisma 8 itself.
    const proto = arg !== null && typeof arg === 'object' ? Object.getPrototypeOf(arg) : undefined
    if (proto === Object.prototype || proto === null) {
      const entries = Object.entries(arg as object)
      // `.where({})` is "no condition": `.where(id ? { id } : {})` would read any row. Leave the call out instead.
      if (!entries.length) throw new Error('db8: .where({}) — an empty filter reads any row; leave .where() out, or filter with a callback')
      for (const [key, value] of entries) {
        if (value === undefined) throw new Error(`db8: .where({ ${key}: undefined }) — Prisma 8 would drop the condition and read any row; filter with a callback (.eq)`)
      }
    }
    return where.apply(this, args)
  }
  proto[GUARDED] = true
}

export type Db8 = ReturnType<typeof createDb8>
