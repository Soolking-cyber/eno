/**
 * A real Postgres 17 for a test file: PGlite in this process, eno.vn's whole schema loaded, served over a local socket so
 * the Prisma 8 client (`@/lib/db8`) talks to it through an ordinary pg.Pool — the same path production takes.
 *
 * Why not mocks: Prisma 8's queries are chained builders (`db8.orm.public.Listing.where(...).select(...).all()`); a mock
 * of that chain agrees with whatever the code asks and proves nothing about the SQL. Here the SQL runs.
 *
 *   vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
 *   const t = await pg8()                        // the same instance the mock handed out
 *   beforeEach(() => t.reset())                  // empty every table
 *   await t.db8.orm.public.Profile.create({...}) // seed through the client, or t.pool.query('insert …')
 *
 * The schema is Prisma's own DDL for prisma/schema.prisma (`migrate diff --from-empty`, what CI's E2E database starts
 * from) plus pg_trgm and unaccent. It is built once per schema version and cached in node_modules/.cache/eno-pg8 as a
 * PGlite data directory, so a test file starts from a copy in well under a second.
 */
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { pg_trgm } from '@electric-sql/pglite/contrib/pg_trgm'
import { unaccent } from '@electric-sql/pglite/contrib/unaccent'
import { PGLiteSocketServer } from '@electric-sql/pglite-socket'
import postgres from '@prisma/orm-postgres/runtime'
import { contractFromJson } from '@prisma/orm-postgres/static'
import pg from 'pg'
import { PrismaPg } from '@prisma/adapter-pg'
import { PrismaClient } from '@/generated/prisma/client'
import type { Contract } from '@/prisma/contract'
import contractJson from '@/prisma/contract.json'

const ROOT = process.cwd()
const CACHE = join(ROOT, 'node_modules/.cache/eno-pg8')
const extensions = { pg_trgm, unaccent }

function schemaKey(): string {
  return createHash('sha256').update(readFileSync(join(ROOT, 'prisma/schema.prisma'))).digest('hex').slice(0, 16)
}

/** Prisma's DDL for the schema, as CI's E2E job builds its database. */
function schemaSql(): string {
  const out = execFileSync(
    process.execPath.endsWith('bun') ? 'node' : process.execPath,
    [join(ROOT, 'node_modules/prisma7/build/index.js'), 'migrate', 'diff', '--config', 'prisma7.config.ts', '--from-empty', '--to-schema', 'prisma/schema.prisma', '--script'],
    { cwd: ROOT, env: { ...process.env, DATABASE_URL: 'postgresql://none@127.0.0.1:1/none', DIRECT_URL: 'postgresql://none@127.0.0.1:1/none' }, maxBuffer: 64 << 20 },
  )
  return out.toString('utf8')
}

/** The cached data directory for this schema, built on first use (atomic rename: parallel workers may race to build it). */
async function snapshot(): Promise<Blob> {
  const file = join(CACHE, `${schemaKey()}.tar.gz`)
  if (!existsSync(file)) {
    mkdirSync(CACHE, { recursive: true })
    const db = await PGlite.create({ extensions })
    await db.exec('CREATE EXTENSION IF NOT EXISTS pg_trgm; CREATE EXTENSION IF NOT EXISTS unaccent;')
    await db.exec(schemaSql())
    const dump = await db.dumpDataDir('gzip')
    await db.close()
    const tmp = `${file}.${process.pid}.tmp`
    writeFileSync(tmp, Buffer.from(await dump.arrayBuffer()))
    renameSync(tmp, file)
  }
  return new Blob([readFileSync(file)])
}

export type Pg8 = {
  db8: ReturnType<typeof postgres<Contract>>
  /** Prisma 7 on the same database — ONLY to prove a port returns what the Prisma 7 query returned. Goes with Prisma 7. */
  db7: PrismaClient
  pool: pg.Pool
  /** Empty every table in public (keeps the schema). */
  reset: () => Promise<void>
  close: () => Promise<void>
}

let current: Promise<Pg8> | null = null

/** This test file's database (one per file; every call in the file returns the same one). */
export function pg8(): Promise<Pg8> {
  current ??= (async () => {
    const lite = await PGlite.create({ loadDataDir: await snapshot(), extensions })
    // ⚠️ maxConnections above 1: pg destroys a connection after ANY query error and opens a new one, and with the default
    // of 1 the server reset the new socket while the old one was still closing — the query after every error failed with
    // ECONNRESET (measured 2026-12-20). The pool below still uses ONE connection at a time: PGlite is a single session,
    // so two live connections would share one transaction.
    const server = new PGLiteSocketServer({ db: lite, host: '127.0.0.1', port: 0, maxConnections: 4 })
    await server.start()
    const port = Number(String(server.getServerConn()).split(':').pop())
    // PGlite serves one connection at a time; one pooled connection keeps queries in order, as a transaction needs.
    const pool = new pg.Pool({ host: '127.0.0.1', port, user: 'postgres', database: 'postgres', max: 1 })
    const contract = contractFromJson<Contract>(contractJson as never)
    const db8 = postgres({ contract, pg: pool, log: { info() {}, warn() {}, error(e: unknown) { console.error('[pg8]', e) } } })
    const tables = (await pool.query<{ t: string }>(`select format('%I.%I', schemaname, tablename) as t from pg_tables where schemaname = 'public'`)).rows.map((r) => r.t)
    const db7 = new PrismaClient({ adapter: new PrismaPg(pool) })
    // src/lib/pg-raw.ts runs on this database, and only on it, under vitest.
    ;(globalThis as { enoPgRawTestPool?: pg.Pool }).enoPgRawTestPool = pool
    return {
      db8,
      db7,
      pool,
      reset: async () => { if (tables.length) await pool.query(`TRUNCATE ${tables.join(', ')} RESTART IDENTITY CASCADE`) },
      close: async () => { await pool.end(); await server.stop(); await lite.close() },
    }
  })()
  return current
}

/** For `vi.mock('@/lib/db8', ...)`: the module's exports, backed by this file's database. */
export async function mockDb8() {
  const t = await pg8()
  return { db8: t.db8, contract: contractFromJson<Contract>(contractJson as never) }
}
