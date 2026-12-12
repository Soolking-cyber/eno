// Rent reference asset DDL (task 21, 2026-12-13) — TWO new tables behind the dated district x bedroom comparison.
//   set -a; . ./.env; set +a; node scripts/rent-reference-ddl.mjs           # apply
//   set -a; . ./.env; set +a; node scripts/rent-reference-ddl.mjs --check   # read-only
// ⛔ NEW TABLES ONLY, additive, idempotent, one transaction. Both are append-only (trigger refuses UPDATE/DELETE): a revision's aggregate
//    never changes after it is stored, and the approval record is also the correction history.
// ⛔ NO PERSONAL DATA: aggregates of groups of >= 10 listings (no ids, sellers or addresses) and the approver's staff email. RLS on, no policy.
import pg from 'pg'

export const STEPS = [
  `CREATE TABLE IF NOT EXISTS rent_reference_revision (
     revision    text PRIMARY KEY,
     digest      text NOT NULL,
     as_of       date NOT NULL,
     rules_version integer NOT NULL,
     aggregate   jsonb NOT NULL,
     created_by  text NOT NULL,
     created_at  timestamptz NOT NULL DEFAULT now()
   )`,
  `CREATE INDEX IF NOT EXISTS rent_reference_revision_created_idx ON rent_reference_revision (created_at DESC)`,
  `CREATE TABLE IF NOT EXISTS rent_reference_approval (
     id          bigserial PRIMARY KEY,
     revision    text NOT NULL UNIQUE REFERENCES rent_reference_revision(revision),
     kind        text NOT NULL CHECK (kind IN ('initial','correction')),
     approved_by text NOT NULL,
     approved_at timestamptz NOT NULL DEFAULT now(),
     supersedes  text REFERENCES rent_reference_revision(revision),
     change      jsonb NOT NULL DEFAULT '{}'::jsonb,
     reason      text NOT NULL DEFAULT ''
   )`,
  `CREATE INDEX IF NOT EXISTS rent_reference_approval_at_idx ON rent_reference_approval (approved_at DESC, id DESC)`,
  `CREATE OR REPLACE FUNCTION rent_reference_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
   BEGIN RAISE EXCEPTION '% is append-only', TG_TABLE_NAME; END $$`,
  `DROP TRIGGER IF EXISTS rent_reference_revision_ro ON rent_reference_revision`,
  `CREATE TRIGGER rent_reference_revision_ro BEFORE UPDATE OR DELETE ON rent_reference_revision FOR EACH ROW EXECUTE FUNCTION rent_reference_append_only()`,
  `DROP TRIGGER IF EXISTS rent_reference_approval_ro ON rent_reference_approval`,
  `CREATE TRIGGER rent_reference_approval_ro BEFORE UPDATE OR DELETE ON rent_reference_approval FOR EACH ROW EXECUTE FUNCTION rent_reference_append_only()`,
  `ALTER TABLE rent_reference_revision ENABLE ROW LEVEL SECURITY`,
  `ALTER TABLE rent_reference_approval ENABLE ROW LEVEL SECURITY`,
]

if (process.argv[1] && process.argv[1].endsWith('rent-reference-ddl.mjs')) {
  const url = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!url) { console.error('Set DIRECT_URL'); process.exit(1) }
  const c = new pg.Client({ connectionString: url })
  await c.connect()
  try {
    if (process.argv.includes('--check')) {
      const r = await c.query(`select table_name from information_schema.tables where table_name like 'rent_reference_%'`)
      console.log('existing:', r.rows.map((x) => x.table_name))
    } else {
      await c.query('BEGIN')
      for (const s of STEPS) await c.query(s)
      await c.query('COMMIT')
      console.log('rent_reference_* ready')
    }
  } catch (e) { await c.query('ROLLBACK').catch(() => {}); console.error(e); process.exitCode = 1 } finally { await c.end() }
}
