#!/usr/bin/env node
// ── ProductOrder: "Buy now" orders for partner shops' products, paid by VietQR bank transfer (owner 2026-12-01;
//    prisma/schema.prisma model ProductOrder; src/lib/checkout) ─────────────────────────────────────────────────────────
//
//   set -a; . ./.env; set +a; node scripts/product-order-ddl.mjs
//   psql "$DIRECT_URL" -v ON_ERROR_STOP=1 -f scripts/rls-guard.sql     # then: no open relation listed
//
// RUN ON PRODUCTION BEFORE THE DEPLOY THAT DECLARES THE MODEL. prisma/ changed, so eno-deploy.sh's step 2 refuses that deploy
// unless SCHEMA_OK = the full sha of the HEAD being deployed. A NEW table: the old revision never reads it, so DB first is safe.
//
// EXACTLY Prisma's own DDL for the model (`prisma migrate diff --from-empty` prints this CREATE TABLE and these CREATE INDEXes),
// made idempotent; src/lib/checkout/ddl.test.ts pins it to schema.prisma.
// ⛔ CLOSED TO THE API ROLES: RLS on with NO policy, AND anon/authenticated/PUBLIC revoked — it holds buyers' names, phone numbers
// and delivery addresses. The app writes as postgres (BYPASSRLS).
// ⚠️ NO FOREIGN KEY, NO CASCADE: an order is an accounting record — it outlives its listing, its shop and the buyer's account
// (title, image and price are snapshots), and nothing here locks Listing or Profile.
//
// ONE transaction with a 5 s lock timeout; safe to re-run any time (the indexes are on the new table, so no CONCURRENTLY).
import pg from 'pg'

const STATEMENTS = [
  [
    'ProductOrder table',
    `CREATE TABLE IF NOT EXISTS public."ProductOrder" (
       "id" TEXT NOT NULL,
       "reference" TEXT NOT NULL,
       "buyerProfileId" TEXT NOT NULL,
       "listingId" TEXT NOT NULL,
       "sellerId" TEXT NOT NULL,
       "title" TEXT NOT NULL,
       "imageUrl" TEXT,
       "amountVnd" INTEGER NOT NULL,
       "buyerName" TEXT NOT NULL,
       "buyerPhone" TEXT NOT NULL,
       "address" TEXT NOT NULL,
       "note" TEXT,
       "receiverBin" TEXT NOT NULL,
       "receiverAccount" TEXT NOT NULL,
       "receiverName" TEXT NOT NULL,
       "status" TEXT NOT NULL,
       "source" TEXT NOT NULL,
       "lang" TEXT NOT NULL DEFAULT 'en',
       "expiresAt" TIMESTAMP(3) NOT NULL,
       "payerPaidAt" TIMESTAMP(3),
       "paidAt" TIMESTAMP(3),
       "orderedAt" TIMESTAMP(3),
       "shippedAt" TIMESTAMP(3),
       "deliveredAt" TIMESTAMP(3),
       "cancelledAt" TIMESTAMP(3),
       "refundedAt" TIMESTAMP(3),
       "cancelReason" TEXT,
       "adminNote" TEXT,
       "createdAt" TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
       "updatedAt" TIMESTAMP(3) NOT NULL,
       CONSTRAINT "ProductOrder_pkey" PRIMARY KEY ("id")
     )`,
  ],
  ['ProductOrder reference key', `CREATE UNIQUE INDEX IF NOT EXISTS "ProductOrder_reference_key" ON public."ProductOrder"("reference")`],
  ['ProductOrder (status, createdAt) index', `CREATE INDEX IF NOT EXISTS "ProductOrder_status_createdAt_idx" ON public."ProductOrder"("status", "createdAt")`],
  ['ProductOrder (buyerProfileId, createdAt) index', `CREATE INDEX IF NOT EXISTS "ProductOrder_buyerProfileId_createdAt_idx" ON public."ProductOrder"("buyerProfileId", "createdAt")`],
  ['ProductOrder (listingId) index', `CREATE INDEX IF NOT EXISTS "ProductOrder_listingId_idx" ON public."ProductOrder"("listingId")`],
  ['ProductOrder RLS on', `ALTER TABLE public."ProductOrder" ENABLE ROW LEVEL SECURITY`],
  [
    'ProductOrder revoke API roles',
    `DO $$ BEGIN
       IF to_regrole('anon') IS NOT NULL THEN EXECUTE 'REVOKE ALL ON public."ProductOrder" FROM anon'; END IF;
       IF to_regrole('authenticated') IS NOT NULL THEN EXECUTE 'REVOKE ALL ON public."ProductOrder" FROM authenticated'; END IF;
       EXECUTE 'REVOKE ALL ON public."ProductOrder" FROM PUBLIC';
     END $$`,
  ],
]

/** The table as the statement above makes it — asserted, because CREATE TABLE IF NOT EXISTS keeps one of another shape. */
const SHAPE = [
  'id:text:NO', 'reference:text:NO', 'buyerProfileId:text:NO', 'listingId:text:NO', 'sellerId:text:NO', 'title:text:NO', 'imageUrl:text:YES',
  'amountVnd:integer:NO', 'buyerName:text:NO', 'buyerPhone:text:NO', 'address:text:NO', 'note:text:YES', 'receiverBin:text:NO',
  'receiverAccount:text:NO', 'receiverName:text:NO', 'status:text:NO', 'source:text:NO', 'lang:text:NO',
  'expiresAt:timestamp without time zone:NO', 'payerPaidAt:timestamp without time zone:YES', 'paidAt:timestamp without time zone:YES',
  'orderedAt:timestamp without time zone:YES', 'shippedAt:timestamp without time zone:YES', 'deliveredAt:timestamp without time zone:YES',
  'cancelledAt:timestamp without time zone:YES', 'refundedAt:timestamp without time zone:YES', 'cancelReason:text:YES', 'adminNote:text:YES',
  'createdAt:timestamp without time zone:NO', 'updatedAt:timestamp without time zone:NO',
].join(',')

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
  const cols = await client.query(
    `SELECT column_name, data_type, is_nullable FROM information_schema.columns
      WHERE table_schema = 'public' AND table_name = 'ProductOrder' ORDER BY ordinal_position`)
  const shape = cols.rows.map((r) => `${r.column_name}:${r.data_type}:${r.is_nullable}`).join(',')
  if (shape !== SHAPE) throw new Error(`ProductOrder has another shape:\n  got  ${shape}\n  want ${SHAPE}`)
  const rls = await client.query(`SELECT relrowsecurity FROM pg_class WHERE oid = 'public."ProductOrder"'::regclass`)
  if (!rls.rows[0]?.relrowsecurity) throw new Error('ProductOrder: RLS is off')
  for (const role of ['anon', 'authenticated']) {
    const exists = (await client.query(`SELECT to_regrole($1) IS NOT NULL AS ok`, [role])).rows[0].ok
    if (!exists) continue
    const g = await client.query(
      `SELECT has_table_privilege($1, 'public."ProductOrder"', 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER') AS t,
              has_any_column_privilege($1, 'public."ProductOrder"', 'SELECT,INSERT,UPDATE,REFERENCES') AS c`, [role])
    if (g.rows[0].t || g.rows[0].c) throw new Error(`ProductOrder: ${role} still holds a grant`)
  }
  await client.query('COMMIT')
  console.log('✓ committed — ProductOrder is closed to the API roles')
} catch (e) {
  await client.query('ROLLBACK').catch(() => {})
  console.error(e instanceof Error ? e.message : e)
  process.exitCode = 1
}
await client.end()
