/**
 * The PGlite data directory src/test/pg8.ts starts every test file from: eno.vn's schema (Prisma's own DDL for
 * prisma/schema.prisma, `migrate diff --from-empty`, as CI's E2E database starts) plus pg_trgm and unaccent. Built once
 * per schema version into node_modules/.cache/eno-pg8 — by vitest's global setup (src/test/pg8-global-setup.ts) before
 * any test file runs, so no test pays the build inside its own time limit (gate 2026-12-20). No `@/` imports: the global
 * setup loads this outside the test workers.
 */
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { PGlite } from '@electric-sql/pglite'
import { pg_trgm } from '@electric-sql/pglite/contrib/pg_trgm'
import { unaccent } from '@electric-sql/pglite/contrib/unaccent'

const ROOT = process.cwd()
const CACHE = join(ROOT, 'node_modules/.cache/eno-pg8')
export const pg8Extensions = { pg_trgm, unaccent }

/**
 * The schema, the PGlite build and the Prisma 7 CLI that writes the DDL: an upgrade of either must not reuse a data
 * directory built by the old one.
 */
function schemaKey(): string {
  const h = createHash('sha256').update(readFileSync(join(ROOT, 'prisma/schema.prisma')))
  for (const pkg of ['@electric-sql/pglite', 'prisma7']) h.update(readFileSync(join(ROOT, 'node_modules', pkg, 'package.json')))
  return h.digest('hex').slice(0, 16)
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

/** Builds the snapshot if this schema version has none (atomic rename: parallel builders may race). Returns its path. */
export async function ensureSnapshot(): Promise<string> {
  const file = join(CACHE, `${schemaKey()}.tar.gz`)
  if (!existsSync(file)) {
    mkdirSync(CACHE, { recursive: true })
    const db = await PGlite.create({ extensions: pg8Extensions })
    await db.exec('CREATE EXTENSION IF NOT EXISTS pg_trgm; CREATE EXTENSION IF NOT EXISTS unaccent;')
    await db.exec(schemaSql())
    const dump = await db.dumpDataDir('gzip')
    await db.close()
    const tmp = `${file}.${process.pid}.tmp`
    writeFileSync(tmp, Buffer.from(await dump.arrayBuffer()))
    renameSync(tmp, file)
  }
  return file
}

/** The snapshot as PGlite's `loadDataDir` takes it. */
export async function snapshot(): Promise<Blob> {
  return new Blob([readFileSync(await ensureSnapshot())])
}
