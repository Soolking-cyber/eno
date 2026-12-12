// Rental-journey events DDL (task 18, 2026-12-12) — ONE new table behind /api/track/rental-journey.
//   set -a; . ./.env; set +a; node scripts/rental-journey-ddl.mjs           # apply
//   set -a; . ./.env; set +a; node scripts/rental-journey-ddl.mjs --check   # read-only
// ⛔ NEW TABLE ONLY, additive, idempotent, one transaction. Needs scripts/outcome-sessions-ddl.mjs applied first (FK to outcome_session).
// ⛔ NO PERSONAL DATA: an opaque tab-session id (cascade-deleted with the session when consent is withdrawn), an event kind, a district
//    slug and a kind-of-home label. No budget, rent, URL, query, IP or user agent. RLS on, no policy (Prisma raw SQL only).
import pg from 'pg'

export const STEPS = [
  `CREATE TABLE IF NOT EXISTS rental_journey_event (
     session_id text NOT NULL REFERENCES outcome_session(id) ON DELETE CASCADE,
     kind       text NOT NULL CHECK (kind IN ('empty_result','alternative_opened','requirement_saved')),
     district   text NOT NULL DEFAULT '',
     band       text NOT NULL DEFAULT '',
     at         timestamptz NOT NULL DEFAULT now(),
     PRIMARY KEY (session_id, kind, district, band)
   )`,
  `CREATE INDEX IF NOT EXISTS rental_journey_event_at_idx ON rental_journey_event (at)`,
  `ALTER TABLE rental_journey_event ENABLE ROW LEVEL SECURITY`,
]

if (process.argv[1] && process.argv[1].endsWith('rental-journey-ddl.mjs')) {
  const url = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!url) { console.error('Set DIRECT_URL'); process.exit(1) }
  const c = new pg.Client({ connectionString: url })
  await c.connect()
  try {
    if (process.argv.includes('--check')) {
      const r = await c.query(`select table_name from information_schema.tables where table_name = 'rental_journey_event'`)
      console.log('existing:', r.rows.map((x) => x.table_name))
    } else {
      await c.query('BEGIN')
      for (const s of STEPS) await c.query(s)
      await c.query('COMMIT')
      console.log('rental_journey_event ready')
    }
  } catch (e) { await c.query('ROLLBACK').catch(() => {}); console.error(e); process.exitCode = 1 } finally { await c.end() }
}
