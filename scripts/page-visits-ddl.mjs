#!/usr/bin/env node
// ── page_visits: how many times each public page was opened (owner, 2026-12-14: "put visit counter on all pages") ─────────
//
//   set -a; . ./.env; set +a; node scripts/page-visits-ddl.mjs
//   psql "$DIRECT_URL" -v ON_ERROR_STOP=1 -f scripts/rls-guard.sql     # then: no open relation listed
//
// RUN ON PRODUCTION BEFORE THE DEPLOY THAT SHIPS /api/page-visits. The code tolerates the table being absent (the flush logs and
// drops its batch, the footer shows no number — src/lib/page-visits/store.ts), so a late run only loses the visits in between.
//
// One row per page address (src/lib/page-visits/shared.ts visitKey): a COUNT and two dates, nothing about a visitor.
// ⚠️ OUTSIDE PRISMA, like rum_daily — `db push` would DROP it. Written only through db.$executeRaw as postgres (BYPASSRLS).
// Idempotent; one transaction with a 5 s lock timeout; safe to re-run any time.
import pg from 'pg'

const STATEMENTS = [
  [
    'page_visits table',
    `CREATE TABLE IF NOT EXISTS public.page_visits (
       page      text   NOT NULL PRIMARY KEY,
       n         bigint NOT NULL DEFAULT 0,
       first_day date   NOT NULL,
       last_day  date   NOT NULL
     )`,
  ],
  ['page_visits RLS on', `ALTER TABLE public.page_visits ENABLE ROW LEVEL SECURITY`],
  [
    // ⚠️ REVOKE FIRST — grants, not RLS, keep PostgREST out (scripts/rum-ddl.mjs).
    'page_visits revoke API roles',
    `REVOKE ALL ON public.page_visits FROM anon, authenticated, PUBLIC`,
  ],
  [
    'page_visits service-role policy',
    `DO $$ BEGIN
       IF NOT EXISTS (SELECT 1 FROM pg_policies WHERE schemaname = 'public' AND tablename = 'page_visits' AND policyname = 'service_only') THEN
         CREATE POLICY service_only ON public.page_visits FOR ALL TO service_role USING (true) WITH CHECK (true);
       END IF;
     END $$`,
  ],
]

const url = process.env.DIRECT_URL || process.env.DATABASE_URL
if (!url) {
  console.error('DIRECT_URL or DATABASE_URL required')
  process.exit(1)
}
const client = new pg.Client({ connectionString: url })
await client.connect()
try {
  await client.query('BEGIN')
  await client.query("SET LOCAL lock_timeout = '5s'")
  for (const [label, sql] of STATEMENTS) {
    await client.query(sql)
    console.log(`✓ ${label}`)
  }
  // Assert rather than assume: logged, RLS on, and no grant left for the API roles.
  const rel = await client.query(`SELECT relrowsecurity, relpersistence FROM pg_class WHERE oid = 'public.page_visits'::regclass`)
  if (!rel.rows[0]?.relrowsecurity) throw new Error('RLS did not switch on for page_visits — rolled back.')
  if (rel.rows[0]?.relpersistence !== 'p') throw new Error(`page_visits is not a logged table (relpersistence=${rel.rows[0]?.relpersistence}) — rolled back.`)
  // ⚠️ has_table_privilege, NOT information_schema.role_table_grants: that view lists only grants involving the CURRENT
  // role, so run as anyone but the owner it could pass while anon still holds a grant (commit-gate review, opus). This
  // asks Postgres directly, whoever runs it — and PUBLIC through aclexplode (grantee 0), which no role name can name.
  // …and COLUMN grants (has_any_column_privilege — a table-level check never sees `GRANT SELECT (col)`), and MAINTAIN on
  // Postgres 17+ (it allows LOCK TABLE; the keyword errors on 16 and older, so it is added only where it exists).
  const v17 = Number((await client.query(`SELECT current_setting('server_version_num') AS v`)).rows[0].v) >= 170000
  const tablePrivs = `SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER${v17 ? ',MAINTAIN' : ''}`
  const priv = await client.query(
    `SELECT r.rolname FROM pg_roles r
      WHERE r.rolname IN ('anon', 'authenticated')
        AND (has_table_privilege(r.rolname, 'public.page_visits', $1)
             OR has_any_column_privilege(r.rolname, 'public.page_visits', 'SELECT,INSERT,UPDATE,REFERENCES'))
     UNION ALL
     SELECT 'PUBLIC' FROM pg_class c, aclexplode(coalesce(c.relacl, acldefault('r', c.relowner))) a
      WHERE c.oid = 'public.page_visits'::regclass AND a.grantee = 0`,
    [tablePrivs],
  )
  if (priv.rows.length) throw new Error(`page_visits still grants ${JSON.stringify(priv.rows)} — rolled back.`)
  await client.query('COMMIT')
  console.log('✓ committed')
} catch (e) {
  await client.query('ROLLBACK').catch(() => {})
  console.error(e instanceof Error ? e.message : e)
  process.exitCode = 1
} finally {
  await client.end()
}
