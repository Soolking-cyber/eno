#!/usr/bin/env node
// ── kv_keep: the runtime switches survive a Postgres crash (2026-12-19) ────────────────────────────────────
//
//   set -a; . ./.env; set +a; node scripts/kv-keep-ddl.mjs
//   psql "$DIRECT_URL" -v ON_ERROR_STOP=1 -f scripts/rls-guard.sql     # then: no open relation listed
//
// kv_store is UNLOGGED: an unclean Postgres stop empties it, and the two switches kept there with no expiry went with it
// (2026-12-17: the voice guide read `off` and the teacher job messages `shadow` until someone set them again). kv_keep is
// a LOGGED copy of those keys alone:
//   · every write or delete of a kept key in kv_store is copied here by trigger, in the same transaction;
//   · every 5 minutes pg_cron puts back a kept key that kv_store has lost. It never overwrites one that is there.
// Readers and writers stay as they are (concierge/config.ts, job-dms/run.ts, zalo-invite.ts, concierge-mode.mjs). A kill
// switch is kept too: `off` and `shadow` are values like any other, and are put back as `off` and `shadow`.
// ⛔ SWITCH OFF BY WRITING `off` / `shadow` (concierge-mode.mjs off), NEVER BY DELETING THE KEY: a delete made while kv_store
// is still empty after a crash removes nothing, and the kept value comes back.
// ⛔ ONLY SWITCHES BELONG IN KEYS: a value set by hand, with no expiry. Never a counter, a lease or a cache.
// ⚠️ OUTSIDE PRISMA: prisma/schema.prisma does not know it. Idempotent; one transaction with a 5 s lock timeout.
import pg from 'pg'

const KEYS = ['concierge:mode', 'job-dms:mode'] // concierge/config.ts MODE_KEY · job-dms/constants.ts JOB_DMS_MODE_KEY
const LIST = KEYS.map((k) => `'${k}'`).join(', ')

const STATEMENTS = [
  ['kv_keep table', `CREATE TABLE IF NOT EXISTS public.kv_keep (
     key        text PRIMARY KEY,
     value      jsonb NOT NULL,
     updated_at timestamptz NOT NULL DEFAULT now()
   )`],
  ['kv_keep RLS on', `ALTER TABLE public.kv_keep ENABLE ROW LEVEL SECURITY`],
  // Grants, not RLS, keep PostgREST out (rum-ddl.mjs): Supabase hands new public tables to anon and authenticated.
  ['kv_keep revoke API roles', `REVOKE ALL ON public.kv_keep FROM anon, authenticated, service_role, PUBLIC`],
  ['copy function', `CREATE OR REPLACE FUNCTION public.kv_keep_copy() RETURNS trigger
   LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
   BEGIN
     IF TG_OP = 'DELETE' THEN
       DELETE FROM kv_keep WHERE key = OLD.key;
     ELSIF NEW.expires_at IS NOT NULL THEN
       -- Set with an expiry: not a kept switch any more, and the older value must not come back in its place.
       DELETE FROM kv_keep WHERE key = NEW.key;
     ELSE
       INSERT INTO kv_keep (key, value) VALUES (NEW.key, NEW.value)
       ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = now()
         WHERE kv_keep.value IS DISTINCT FROM excluded.value;
     END IF;
     RETURN NULL;
   END $$`],
  // WHEN is checked before the function is called, so the rate limiter's writes to kv_store pay for a comparison only.
  ['trigger on write', `CREATE OR REPLACE TRIGGER kv_keep_write AFTER INSERT OR UPDATE ON public.kv_store
   FOR EACH ROW WHEN (NEW.key IN (${LIST})) EXECUTE FUNCTION public.kv_keep_copy()`],
  ['trigger on delete', `CREATE OR REPLACE TRIGGER kv_keep_delete AFTER DELETE ON public.kv_store
   FOR EACH ROW WHEN (OLD.key IN (${LIST})) EXECUTE FUNCTION public.kv_keep_copy()`],
  ['restore function', `CREATE OR REPLACE FUNCTION public.kv_keep_restore() RETURNS integer
   LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
     -- FOR UPDATE: a switch being deleted at this moment is waited for, and then not put back.
     WITH kept AS (SELECT key, value FROM kv_keep WHERE key IN (${LIST}) FOR UPDATE),
     back AS (
       INSERT INTO kv_store (key, value) SELECT key, value FROM kept
       ON CONFLICT (key) DO NOTHING RETURNING 1
     ) SELECT count(*)::int FROM back;
   $$`],
  ['functions: no API role', `REVOKE EXECUTE ON FUNCTION public.kv_keep_copy(), public.kv_keep_restore() FROM PUBLIC, anon, authenticated, service_role`],
  // The switches as they stand now: the triggers only see writes made after this.
  ['copy today\'s values', `INSERT INTO public.kv_keep (key, value)
   SELECT key, value FROM public.kv_store WHERE key IN (${LIST}) AND expires_at IS NULL
   ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = now() WHERE kv_keep.value IS DISTINCT FROM excluded.value`],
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
  // The triggers hold off kv_store's writers until the commit: a stalled client must not hold them longer than this.
  await client.query("SET LOCAL idle_in_transaction_session_timeout = '5s'")
  for (const [label, sql] of STATEMENTS) {
    await client.query(sql)
    console.log(`✓ ${label}`)
  }
  const rel = (await client.query(`SELECT relrowsecurity, relpersistence FROM pg_class WHERE oid = 'public.kv_keep'::regclass`)).rows[0]
  if (!rel?.relrowsecurity) throw new Error('RLS did not switch on for kv_keep — rolled back.')
  if (rel.relpersistence !== 'p') throw new Error('kv_keep is not a logged table — rolled back.')
  const open = await client.query(
    `SELECT r.rolname FROM pg_roles r WHERE r.rolname IN ('anon', 'authenticated', 'service_role') AND (
       has_table_privilege(r.rolname, 'public.kv_keep', 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE')
       OR has_function_privilege(r.rolname, 'public.kv_keep_restore()', 'EXECUTE')
       OR has_function_privilege(r.rolname, 'public.kv_keep_copy()', 'EXECUTE'))`)
  if (open.rows.length) throw new Error(`still open to ${JSON.stringify(open.rows)} — rolled back.`)
  // The restore, run once for real on a key that is not there, then undone: a crash must not be its first try.
  await client.query('SAVEPOINT trial')
  await client.query(`ALTER TABLE public.kv_store DISABLE TRIGGER kv_keep_delete`)
  await client.query(`INSERT INTO public.kv_keep (key, value) VALUES ($1, '"trial"') ON CONFLICT (key) DO UPDATE SET value = excluded.value`, [KEYS[0]])
  await client.query(`DELETE FROM public.kv_store WHERE key = $1`, [KEYS[0]])
  await client.query(`SELECT public.kv_keep_restore()`)
  const trial = await client.query(`SELECT value FROM public.kv_store WHERE key = $1`, [KEYS[0]])
  await client.query('ROLLBACK TO SAVEPOINT trial')
  if (trial.rows[0]?.value !== 'trial') throw new Error('the trial restore did not put the switch back — rolled back.')
  console.log('✓ trial restore (undone)')
  await client.query('COMMIT')
  console.log('✓ committed')
  // Outside the transaction, as rate-limit-pg.mjs does. A scratch database has no pg_cron: said, not hidden.
  const cron = await client.query(`SELECT 1 FROM pg_extension WHERE extname = 'pg_cron'`)
  if (cron.rows.length) {
    await client.query(`SELECT cron.schedule('kv-keep-restore', '*/5 * * * *', 'select public.kv_keep_restore()')`)
    console.log('✓ pg_cron: kv-keep-restore every 5 minutes')
  } else console.log('⚠️ no pg_cron here: nothing calls kv_keep_restore() by itself')
  for (const r of (await client.query(`SELECT key, value FROM public.kv_keep ORDER BY key`)).rows) console.log(`kept: ${r.key} = ${JSON.stringify(r.value)}`)
} catch (e) {
  await client.query('ROLLBACK').catch(() => {})
  console.error(e instanceof Error ? e.message : e)
  process.exitCode = 1
} finally {
  await client.end()
}
