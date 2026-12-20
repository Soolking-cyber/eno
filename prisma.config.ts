// Prisma 8's CLI config (docs/prisma8-move.md). Prisma 7's CLI, still used for the client and CI's schema SQL while code
// moves, runs under the alias `prisma7` with prisma7.config.ts.
import 'dotenv/config'
import { defineConfig as ormConfig, postgres17, postgresDriver, prisma7Schema } from '@prisma/orm-postgres/config'
import { definePrismaConfig } from 'prisma/config'

/**
 * ⛔ NO DATABASE WRITES FROM THIS CLI WITHOUT A NAMED YES. `DATABASE_URL` in the main checkout is the SSH tunnel to the
 * production database (127.0.0.1:5433). `contract emit` needs no database; the commands below write to one (a signature
 * row, a schema change, migrations), so they run only against a loopback database on another port, or when
 * ENO_PRISMA8_DB_WRITE names the exact command — which is the owner's call (plan review 2026-12-20).
 */
const WRITES = [['db', 'init'], ['db', 'update'], ['db', 'sign'], ['db', 'migrate'], ['migration', 'apply']] as const
const argv = process.argv.slice(2)
const args = argv.filter((a) => !a.startsWith('-'))
const writing = WRITES.find(([a, b]) => args.some((x, i) => x === a && args[i + 1] === b))
// `--db <url>` / `--db=<url>` overrides DATABASE_URL for the command: the guard checks the one it will use.
const dbFlag = (() => {
  const i = argv.findIndex((a) => a === '--db' || a.startsWith('--db='))
  return i < 0 ? undefined : argv[i]!.startsWith('--db=') ? argv[i]!.slice(5) : (argv[i + 1] ?? '')
})()
if (writing) {
  const url = dbFlag ?? process.env['DATABASE_URL'] ?? ''
  const host = (() => { try { const u = new URL(url); return { name: u.hostname, port: u.port || '5432' } } catch { return null } })()
  const local = !!host && ['127.0.0.1', 'localhost', '::1', '[::1]'].includes(host.name) && host.port !== '5433'
  if (!local && process.env['ENO_PRISMA8_DB_WRITE'] !== writing.join(' ')) {
    throw new Error(`prisma ${writing.join(' ')} writes to the database at DATABASE_URL, which is not a local test database. ` +
      `Refused (prisma.config.ts). If the owner asked for it: ENO_PRISMA8_DB_WRITE='${writing.join(' ')}'.`)
  }
}

export default definePrismaConfig({
  orm: ormConfig({
    // The derived copy (scripts/prisma8-contract-source.mjs says why); Supabase runs Postgres 17.
    contract: prisma7Schema('prisma/prisma8/schema.prisma', { requiredCapabilities: [...postgres17, ...postgresDriver] }),
    output: 'src/prisma',
    db: {
      connection: process.env['DATABASE_URL']!,
    },
  }),
})
