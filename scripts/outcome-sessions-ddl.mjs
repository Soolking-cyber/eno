// Outcome sessions DDL (task 08, 2026-12-12) — the two NEW tables behind /api/track/outcome and /api/reach/outcomes.
//   set -a; . ./.env; set +a; node scripts/outcome-sessions-ddl.mjs           # apply
//   set -a; . ./.env; set +a; node scripts/outcome-sessions-ddl.mjs --check   # read-only
// ⛔ NEW TABLES ONLY, additive, idempotent, one transaction. Run on production BEFORE the deploy that ships the beacon.
// ⛔ PSEUDONYMOUS, not anonymous: a random tab-session id, four coarse labels, timestamps, and opaque marketplace ids of the thing acted on
//    (seller_id / conversation_id join back to a profile). No IP, user agent, referrer, URL, query or profile id. Purged after 28 weeks
//    (daily teacher-draft-retention cron, purgeExpiredOutcomeSessions) and on withdrawal (the tab's session; a signed-in withdrawal also
//    deletes the account's sessions). RLS on, no policies, no grant (Prisma reads/writes only).
// ⛔ Not in prisma/schema.prisma on purpose (raw SQL in src/lib/outcome-store.ts), so `prisma migrate diff` lists them as DROPs: refuse those.
import pg from 'pg'

const check = process.argv.includes('--check')
const url = process.env.DIRECT_URL || process.env.DATABASE_URL
if (!url) { console.error('Set DIRECT_URL'); process.exit(1) }

export const STEPS = [
  `CREATE TABLE IF NOT EXISTS outcome_session (
     id         text PRIMARY KEY,
     started_at timestamptz NOT NULL DEFAULT now(),
     channel    text NOT NULL,
     family     text NOT NULL,
     lang       text NOT NULL,
     market     text NOT NULL
   )`,
  `CREATE INDEX IF NOT EXISTS outcome_session_started_idx ON outcome_session (started_at)`,
  `CREATE TABLE IF NOT EXISTS outcome_action (
     session_id      text NOT NULL REFERENCES outcome_session(id) ON DELETE CASCADE,
     kind            text NOT NULL CHECK (kind IN ('listing','contact')),
     listing_id      text NOT NULL,
     conversation_id text,
     seller_id       text,
     initiated_at    timestamptz NOT NULL DEFAULT now(),
     PRIMARY KEY (session_id, kind, listing_id)
   )`,
  `CREATE INDEX IF NOT EXISTS outcome_action_initiated_idx ON outcome_action (initiated_at)`,
  `ALTER TABLE outcome_session ENABLE ROW LEVEL SECURITY`,
  `ALTER TABLE outcome_action ENABLE ROW LEVEL SECURITY`,
]

if (process.argv[1] && process.argv[1].endsWith('outcome-sessions-ddl.mjs')) {
  const c = new pg.Client({ connectionString: url })
  await c.connect()
  try {
    if (check) {
      const r = await c.query(`select table_name from information_schema.tables where table_name in ('outcome_session','outcome_action')`)
      console.log('existing:', r.rows.map((x) => x.table_name))
    } else {
      await c.query('BEGIN')
      for (const s of STEPS) await c.query(s)
      await c.query('COMMIT')
      console.log('outcome tables ready')
    }
  } catch (e) { await c.query('ROLLBACK').catch(() => {}); console.error(e); process.exitCode = 1 } finally { await c.end() }
}
