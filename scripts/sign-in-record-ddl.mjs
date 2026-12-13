// Sign-in records DDL (2026-12-13) — the NEW table behind src/lib/sign-in-record.ts.
//   set -a; . ./.env; set +a; node scripts/sign-in-record-ddl.mjs           # apply
//   set -a; . ./.env; set +a; node scripts/sign-in-record-ddl.mjs --check   # read-only
// ⛔ NEW TABLE ONLY, additive, idempotent, one transaction. Run BEFORE the deploy that carries src/lib/sign-in-record.ts (it writes by default).
// ⛔ PERSONAL DATA (an account and its IP address): REVOKE ALL from the API roles AND RLS on with no policy — the app reads and writes it
//    through Prisma only. `profile_id` has no foreign key ON PURPOSE: the row must outlive the account (Decree 333/2026 Art 16.6(c)).
// ⛔ Not in prisma/schema.prisma on purpose (raw SQL), so `prisma migrate diff` lists it as a DROP: refuse that.
import pg from 'pg'

const check = process.argv.includes('--check')

export const STEPS = [
  `CREATE TABLE IF NOT EXISTS public.sign_in_record (
     session_id    uuid PRIMARY KEY,
     profile_id    uuid NOT NULL,
     signed_in_at  timestamptz NOT NULL,
     -- The address of the session's first request the app saw, and when. Beside signed_in_at, never presented as it: a session older than
     -- this table is first seen long after its sign-in.
     first_seen_at timestamptz NOT NULL DEFAULT now(),
     first_seen_ip inet,
     signed_out_at timestamptz,
     sign_out_ip   inet,
     -- When the daily sweep found the session gone, however it ended: up to a day late, never early. Retention counts from here.
     ended_seen_at timestamptz
   )`,
  `CREATE INDEX IF NOT EXISTS sign_in_record_profile_idx ON public.sign_in_record (profile_id)`,
  `ALTER TABLE public.sign_in_record ENABLE ROW LEVEL SECURITY`,
  `DO $$ DECLARE r text; BEGIN
     REVOKE ALL ON public.sign_in_record FROM PUBLIC;
     FOREACH r IN ARRAY ARRAY['anon','authenticated','service_role'] LOOP
       IF to_regrole(r) IS NOT NULL THEN EXECUTE format('REVOKE ALL ON public.sign_in_record FROM %I', r); END IF;
     END LOOP;
   END $$`,
]

if (process.argv[1] && process.argv[1].endsWith('sign-in-record-ddl.mjs')) {
  const url = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!url) { console.error('Set DIRECT_URL'); process.exit(1) }
  const c = new pg.Client({ connectionString: url })
  await c.connect()
  try {
    if (check) {
      const r = await c.query(`select to_regclass('public.sign_in_record') is not null as there`)
      console.log('sign_in_record exists:', r.rows[0].there)
    } else {
      await c.query('BEGIN')
      for (const s of STEPS) await c.query(s)
      await c.query('COMMIT')
      console.log('sign_in_record ready')
    }
  } catch (e) { await c.query('ROLLBACK').catch(() => {}); console.error(e); process.exitCode = 1 } finally { await c.end() }
}
