// Profile."unsubscribeToken": new profiles stop getting a value. No row and no stored value is touched, so every link already in
// an inbox keeps working.
//
// ⚠️ AFTER the release whose schema says `String?`, never before: the release before it reads the column as required, and a
// profile without a value would break its reads. Until this runs, the database's own default goes on filling the column.
// Going back past that release: first run this with --undo --apply.
//
//   bun scripts/unsubscribe-token-ddl.mjs                  # prints the plan
//   bun scripts/unsubscribe-token-ddl.mjs --apply
//   bun scripts/unsubscribe-token-ddl.mjs --undo [--apply]
import 'dotenv/config'
import pg from 'pg'

const APPLY = process.argv.includes('--apply')
export const FORWARD = [
  'ALTER TABLE "Profile" ALTER COLUMN "unsubscribeToken" DROP NOT NULL',
  'ALTER TABLE "Profile" ALTER COLUMN "unsubscribeToken" DROP DEFAULT',
]
export const UNDO = [
  'ALTER TABLE "Profile" ALTER COLUMN "unsubscribeToken" SET DEFAULT (gen_random_uuid())::text',
  'UPDATE "Profile" SET "unsubscribeToken" = (gen_random_uuid())::text WHERE "unsubscribeToken" IS NULL',
  'ALTER TABLE "Profile" ALTER COLUMN "unsubscribeToken" SET NOT NULL',
]
const statements = process.argv.includes('--undo') ? UNDO : FORWARD

if (import.meta.main) {
  const url = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!url) { console.error('DIRECT_URL / DATABASE_URL required'); process.exit(1) }
  const client = new pg.Client({ connectionString: url })
  await client.connect()
  const { rows: [who] } = await client.query('select current_database() db, inet_server_addr()::text host')
  console.log(`target: ${who.db} @ ${who.host ?? 'local socket'}`)
  try {
    if (APPLY) { await client.query('BEGIN'); await client.query("SET LOCAL lock_timeout = '3s'") }
    for (const sql of statements) {
      console.log(`  ${APPLY ? 'RUN ' : 'PLAN'} ${sql}`)
      if (APPLY) await client.query(sql)
    }
    if (APPLY) await client.query('COMMIT')
  } catch (e) {
    if (APPLY) await client.query('ROLLBACK')
    console.error(`nothing changed: ${e.message}`)
    process.exitCode = 1
  }
  const { rows: [col] } = await client.query(`select is_nullable, column_default from information_schema.columns where table_name = 'Profile' and column_name = 'unsubscribeToken'`)
  console.log(`  now: nullable=${col?.is_nullable} default=${col?.column_default ?? 'none'}`)
  await client.end()
  if (!APPLY) console.log('\nDry run. Re-run with --apply.')
}
