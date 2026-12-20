/**
 * Prisma 8 client (owner 2026-12-20: "rewrite and move"; plan and conversion table: docs/prisma8-move.md). Runs BESIDE
 * the Prisma 7 client in `@/lib/db` while code moves over.
 *
 * ⛔ ONE POOL FOR BOTH CLIENTS. It queries through the pg.Pool `@/lib/db` builds (`globalThis.enoPgPool`, in every phase
 * including `next build`), so the move never adds connections against the production database: the pool's cap
 * (ENO_DB_POOL_MAX, the build's 3) and statement_timeout cover both. The fallbacks below exist for the cases where there
 * is no shared pool, and none of them can reach a database by accident (plan review 2026-12-20, defect 5).
 *
 * ⛔ TRANSACTIONS TIME OUT AFTER 5 s, as Prisma 7's interactive transactions did (its default `timeout`); Prisma 8's own
 * default is none. Prisma 7's `maxWait` (the wait for a connection) has no Prisma 8 counterpart.
 *
 * Contract: src/prisma/contract.json + contract.d.ts, emitted by `bun run db:contract` from prisma/schema.prisma (CI
 * checks they match). Models: `db8.orm.public.<Model>`; tables `db8.sql.public.<table>`; raw `db8.raw.sql`.
 */
import postgres from '@prisma/orm-postgres/runtime'
import { contractFromJson } from '@prisma/orm-postgres/static'
import { Pool } from 'pg'
import type { Contract } from '@/prisma/contract'
import contractJson from '@/prisma/contract.json'
import { db as db7 } from '@/lib/db'
import { poolConfig } from '@/lib/db-pool-config'

const g = globalThis as unknown as {
  enoPgPool?: Pool
  prisma8?: ReturnType<typeof makeClient>
  prisma8Contract?: ReturnType<typeof contractFromJson<Contract>>
}

/** Parsed once per process (~100 ms per evaluation, and Next evaluates this module in several bundles). */
export const contract = (g.prisma8Contract ??= contractFromJson<Contract>(contractJson as never))

/** Prisma 7's default interactive-transaction timeout, kept for every Prisma 8 transaction. */
export const TRANSACTION_TIMEOUT_MS = 5_000

const log = {
  info() {},
  // CONTRACT.SIGNATURE_MISSING until the database is signed (`prisma db sign`, the owner's call); the rest is worth seeing.
  warn(e: unknown) { if ((e as { code?: string })?.code !== 'CONTRACT.SIGNATURE_MISSING') console.warn('[db8]', e) },
  error(e: unknown) { console.error('[db8]', e) },
}

/**
 * ⛔ UNDER VITEST THIS CLIENT REACHES NO DATABASE (gate 2026-12-20): not the shared pool — `@/lib/db` builds that from
 * the environment's DATABASE_URL, which in a shell carrying the main checkout's .env is the production tunnel — and not
 * the URL. A test reaches a database only through src/test/pg8.ts, which replaces this module (`mockDb8`).
 */
const NO_DATABASE = 'postgresql://vitest-no-database@127.0.0.1:1/none'

/** The pool when `@/lib/db` built none it could share — see the header. */
function ownPool(): Pool {
  const build = process.env.NEXT_PHASE === 'phase-production-build'
  const server = process.env.NEXT_RUNTIME === 'nodejs' && !build
  console.error('[db8] no shared pg.Pool from @/lib/db — using a second, capped pool (see src/lib/db8.ts)')
  return new Pool({
    ...poolConfig({ url: process.env.DATABASE_URL, build, server, cap: process.env.ENO_DB_POOL_MAX }),
    ...(build ? { allowExitOnIdle: true } : {}),
  })
}

function makeClient() {
  void db7 // importing @/lib/db is what builds the shared pool
  const pool = process.env.VITEST ? new Pool({ connectionString: NO_DATABASE, max: 1 }) : (g.enoPgPool ?? ownPool())
  return postgres({ contract, pg: pool, log, transactionOptions: { timeout: TRANSACTION_TIMEOUT_MS } })
}

export const db8 = (g.prisma8 ??= makeClient())
