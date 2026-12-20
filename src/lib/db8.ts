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
 * Built by `createDb8` (src/lib/db8-client.ts), as the test harness's client is.
 * Contract: src/prisma/contract.json + contract.d.ts, emitted by `bun run db:contract` from prisma/schema.prisma (CI
 * checks they match). Models: `db8.orm.public.<Model>`; tables `db8.sql.public.<table>`; raw `db8.raw.sql`.
 */
import 'server-only'
import { Pool } from 'pg'
import { db as db7 } from '@/lib/db'
import { poolConfig } from '@/lib/db-pool-config'
import { createDb8, type Db8 } from '@/lib/db8-client'

export { contract, TRANSACTION_TIMEOUT_MS } from '@/lib/db8-client'

const g = globalThis as unknown as { enoPgPool?: Pool; prisma8?: Db8 }

/**
 * ⛔ UNDER VITEST THIS CLIENT REACHES NO DATABASE (gate 2026-12-20): not the shared pool — `@/lib/db` builds that from
 * the environment's DATABASE_URL, which in a shell carrying the main checkout's .env is the production tunnel — and not
 * the URL. A test reaches a database only through src/test/pg8.ts, which replaces this module (`mockDb8`).
 */
const NO_DATABASE = 'postgresql://vitest-no-database@127.0.0.1:1/none'

/**
 * The pool when `@/lib/db` built none it could share — see the header. It is PUBLISHED as the shared pool (so
 * `@/lib/pg-raw` runs on it too) and carries the idle-client 'error' listener db.ts's pool has: without one, a
 * connection the pooler drops while idle is an unhandled 'error' event and takes the process down.
 */
function ownPool(): Pool {
  const build = process.env.NEXT_PHASE === 'phase-production-build'
  const server = process.env.NEXT_RUNTIME === 'nodejs' && !build
  console.error('[db8] no shared pg.Pool from @/lib/db — using a second, capped pool (see src/lib/db8.ts)')
  const pool = new Pool({
    ...poolConfig({ url: process.env.DATABASE_URL, build, server, cap: process.env.ENO_DB_POOL_MAX }),
    ...(build ? { allowExitOnIdle: true } : {}),
  })
  pool.on('error', (e) => console.error('[db8] idle pg client error', e instanceof Error ? e.message : e))
  g.enoPgPool ??= pool
  return pool
}

function makeClient(): Db8 {
  void db7 // importing @/lib/db is what builds the shared pool
  const pool = process.env.VITEST ? new Pool({ connectionString: NO_DATABASE, max: 1 }) : (g.enoPgPool ?? ownPool())
  return createDb8(pool)
}

export const db8 = (g.prisma8 ??= makeClient())
