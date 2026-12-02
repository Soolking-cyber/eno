// DeadStockSeen — when the dead-stock job (src/lib/core/dead-stock.ts) first saw each imported row dead — and DeadStockRun,
// when it last ran. ADDITIVE: two new tables, the first's FK cascades with the listing, row level security on and anon/authenticated revoked (sb.eno.vn exposes every
// public table to PostgREST otherwise). Not in schema.prisma: read and written by raw SQL only.
// Run BEFORE the deploy that carries the job:
//   set -a; . ./.env; set +a; node scripts/dead-stock-ddl.mjs
import pg from 'pg'

const url = process.env.DIRECT_URL || process.env.DATABASE_URL
if (!url) { console.error('Set DIRECT_URL / DATABASE_URL'); process.exit(1) }
const client = new pg.Client({ connectionString: url })
await client.connect()
const stmts = [
  `create table if not exists public."DeadStockSeen" (
     "listingId"   text primary key references public."Listing"("id") on delete cascade,
     -- ⚠️ UTC DEFAULT: Prisma reads a timestamp WITHOUT time zone as UTC (storage-tombstone-table.mjs).
     "firstSeenAt" timestamp(3) without time zone not null default (now() at time zone 'utc'),
     "status"      text not null
   )`,
  // One row: when the job last ran (a gap restarts every clock).
  `create table if not exists public."DeadStockRun" ("id" integer primary key, "lastRunAt" timestamp(3) without time zone not null)`,
  `create index if not exists "DeadStockSeen_firstSeenAt_idx" on public."DeadStockSeen" ("firstSeenAt")`,
  ...['DeadStockSeen', 'DeadStockRun'].flatMap((t) => [
    `alter table public."${t}" enable row level security`,
    `revoke all on public."${t}" from anon, authenticated`,
  ]),
]
try {
  await client.query('begin')
  await client.query(`set local lock_timeout = '5s'`)
  for (const sql of stmts) await client.query(sql)
  await client.query('commit')
} catch (e) {
  await client.query('rollback').catch(() => {})
  console.error('failed:', e.message)
  process.exit(1)
}
const { rows } = await client.query(
  `select (select rowsecurity from pg_tables where schemaname='public' and tablename='DeadStockSeen') as rls,
          (select rowsecurity from pg_tables where schemaname='public' and tablename='DeadStockRun') as rls_run,
          (select count(*)::int from "DeadStockSeen") as rows`,
)
console.log('DeadStockSeen ready:', rows[0])
await client.end()
