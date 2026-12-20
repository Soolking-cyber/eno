# Moving eno.vn from Prisma 7 to Prisma 8 (owner, 2026-12-20: "rewrite and move")

Prisma 8 (`@prisma/orm-postgres`, release candidate 8.0.0-rc.29, CLI `prisma` 8.0.0-rc.45) is not a version bump of
Prisma 7: it is a new ORM with a new query API. `@prisma/client` and `@prisma/adapter-pg` have no 8.0. Every query moves.

**Scope, measured 2026-12-20 on 3fb8b35a8:** 575 source files import the client (730 with tests); 3,338 model calls,
621 `$queryRaw`/`$executeRaw`, 123 `*Unsafe`, 225 `$transaction`, 2,023 `select:`, 282 `_count`, 117 P2002/P2025 checks
(109 files test P2025); 461 test files mock `@/lib/db`. About 30 exported Prisma-7 filter builders
(`scopedListingWhere` alone reaches 112 files).

## Strategy

1. **Side by side, one pool.** Prisma 8 (`db8` from `src/lib/db8.ts`) runs beside Prisma 7 (`db` from `src/lib/db.ts`) on
   the SAME `pg.Pool` (`globalThis.enoPgPool`): one connection cap for both. Code moves module by module; every batch is
   shippable on its own (owner's "deploy" each time), so a fault shows in one batch, not in a big bang.
2. **Prisma 7 owns nothing at runtime at the end.** Production schema changes are already hand-written DDL scripts (never
   `db push`); Prisma 7's only remaining jobs are the generated client and CI's `migrate diff` schema. Both go last.
3. **Contract source.** Prisma 8 reads `prisma/schema.prisma` through `prisma7Schema(...)`, via a derived copy
   (`scripts/prisma8-contract-source.mjs`) that drops the three index field arguments Prisma 8 refuses
   (`ops: raw("gin_trgm_ops")`, two `sort: Desc`). The live indexes keep them; Prisma 8 never builds indexes here.
   `bun run db:contract` emits `src/prisma/contract.json` + `contract.d.ts` (committed, ~2.3 MB, linguist-generated).
4. **Tests run SQL, not mocks.** Ported code is tested on a real Postgres 17 per test file (`src/test/pg8.ts`: PGlite with
   the whole schema, served over a socket to an ordinary `pg.Pool`). A mock of Prisma 8's builder chain would prove nothing.
5. **No production database writes** for the move. `prisma db sign` (writes a `prisma.signatures` row) is NOT run; the
   client's `CONTRACT.SIGNATURE_MISSING` warning is silenced in `db8.ts`. Signing is the owner's call, later.

## Order

0. Foundation (this commit): Prisma 8 beside Prisma 7, `db8`, `db-errors`, harness, this guide.
1. Filter builders: COMPILED, not twinned (changed 2026-12-20, measured). The 49 exported builders return plain Prisma 7
   filter objects, most of them built from data (ward spellings, province aliases, the licence whitelist); a hand-written
   twin would duplicate that logic for as long as both clients run. `where8From7(model, builder(...))`
   (`src/lib/where8/from7.ts`) compiles the one object to a Prisma 8 predicate with Prisma 7's meaning, including Prisma
   7's position-dependent rules for empty filters and its THREE-VALUED to-one relation filters (Prisma 7 joins, so a NULL
   on the related row stays NULL under NOT; Prisma 8's EXISTS is two-valued — the compiler builds a TRUE and a FALSE form
   per node). Both measured from the SQL Prisma 7 sends; the file's header has the rules. Proof: `from7.test.ts`
   runs 60 measured edge shapes, 600 random Listing trees (optional relations with the foreign key on either side,
   `undefined` values, inherited `mode`, ISO date strings) and 300 Seller trees (`every`/`none` over NULL columns)
   through BOTH clients on the same rows and demands the same ids — with NULL columns behind to-one relations under
   `isNot`/`NOT`, multi-hop relation trees (and back to the same table through another model: Listing → seller → listings), and every operand checked; twelve seeds agreed when it
   was written. It THROWS on
   anything it does not cover (list and JSON fields, class-instance values such as `Prisma.DbNull`, `search`, `mode`
   beside anything but `contains`/`startsWith`/`endsWith`) — those are written by hand. When Prisma 7 is removed, the builders keep
   their plain objects under eno's own filter type.
2. Leaf libraries (`src/lib/**`), smallest first, with their tests rewritten onto the harness.
3. API routes (`src/app/api/**`, 222 files), then pages (`src/app/[lang]/**`), components, sitemaps.
4. Scripts (`scripts/**`) and box jobs. ⚠️ `@/lib/db8` and `@/lib/pg-raw` are `server-only` (they throw outside Next's
   server and vitest), and no script imports `@/lib/db` today: a script builds its own client with
   `createDb8(pool)` from `src/lib/db8-client.ts` (no side effects, no server-only), and may use `where8From7` (not
   server-only either: `prisma8-lint` instead refuses any Prisma 8 module reachable from a 'use client' module). Dynamic SQL in a script needs a
   script-safe split of pg-raw (the `Sql` builder and value types without the shared pool) — made when step 4 starts.
5. Removal: `@prisma/client`, `@prisma/adapter-pg`, `prisma7`, `src/generated/prisma`, `src/lib/db.ts` (pool moves into
   `db8.ts`), CI's `migrate diff` → Prisma 8's own DDL; rename `db8` → `db`.

## Conversion table (✅ = measured on the harness)

| Prisma 7 | Prisma 8 |
|---|---|
| `db.m.findUnique({ where: { id } })` | `db8.orm.public.M.where((m) => m.id.eq(id)).first()` ✅ — ⛔ never `.where({ id })` (below) |
| `findFirst({ where, orderBy, select })` | `.where(...).orderBy(...).select(...).first()` |
| `findUniqueOrThrow` / `findFirstOrThrow` | `.firstOrThrow()` — throws `RUNTIME.NO_ROWS`, not P2025 |
| `findMany({ where, orderBy, take, skip, distinct })` | `.where().orderBy().limit().offset().distinct…().all()` (`await` gives the array; consume once) |
| an `orderBy` VALUE passed around (`[{ rankScore: 'desc' }, { id: 'desc' }]`, the feed engine; compared with Prisma 7 on Listing's text, number and date columns — add a case before porting an order on another column type) | `.orderBy(orderBy8From7('Listing', order))` (`src/lib/where8/order7.ts`) ✅ — one scalar column per item, `{ sort, nulls }` on nullable columns; refuses an empty or undefined order (Prisma 7 read `[]` and `undefined` as none: leave `.orderBy()` out), relations, `_count`, JSON and ⚠️ BOOLEAN columns (Prisma 8 cannot order by a boolean: sort in JS or pg-raw — licence-checks.tsx, help-center-data.ts) |
| `cursor: { k }, skip: 1` | `.orderBy(k…).cursor({ k })` — Prisma 8's cursor is ALREADY exclusive: drop the `skip: 1` ✅ (`api/pagination.ts` `pageQuery` returns both). Cursor keys must be the `orderBy` fields |
| `select: { a: true, b: true }` | `.select('a', 'b')` |
| `include` / nested `select` of a relation | `.include('rel', (r) => r.select(...))` |
| `_count: { select: { rel: true } }` | `.include('rel', (r) => r.count())` → the field is a number |
| `count({ where })` | `.where(...).aggregate((a) => ({ n: a.count() }))` → `.n` ✅ |
| `aggregate` / `groupBy` | `.aggregate(...)` / `.groupBy('k').aggregate(...)`; no order by an aggregate alias |
| `create({ data, select })` | `.select(...).create(data)` — `@default(cuid())` and `now()` filled ✅ |
| `createMany({ data, skipDuplicates })` | `.createAndCount(data, { onConflict: 'skip' })` |
| `createManyAndReturn` | `.createAll(data)` |
| `update({ where: { id } })` — key only | `.where((m) => m.id.eq(id)).updateFirst(data)` → row or **`null`** (no P2025) ✅ |
| ⛔ `update({ where: { id, ...guard } })` — any condition beyond the key | `.where(...).updateAll(data)` → `rows.length === 0` means the guard failed. `updateFirst` is SELECT-then-`UPDATE … WHERE id`: it DROPS the guard, a race window Prisma 7's single UPDATE never had ✅ |
| `updateMany` | `.where(...).updateAndCount(data)`; `updateManyAndReturn` → `.updateAll(data)` |
| `delete` / `deleteMany` | `.deleteFirst()` for a key-only where (row or `null`); guarded or many: `.deleteAll()` / `.deleteAndCount()` |
| `upsert({ where, create, update })` | `.upsert({ conflictOn: where, create, update })` — without `conflictOn` it keys on the PRIMARY KEY ✅ |
| `{ increment: n }` | callback form on `updateAll` / `updateAndCount` (one UPDATE): `(m, { fns }) => ({ n: fns.raw\`${m.n} + ${k}\`.returns('pg/int4@1') })`. `upsert` takes plain values only: an upsert with an increment is raw `INSERT … ON CONFLICT` |
| `@updatedAt` | maintained on `updateFirst` and `updateAll` ✅ |
| `AND` / `OR` / `NOT` | `and` / `or` / `not` from `@prisma/orm-postgres/orm-client` |
| `contains` / `startsWith` + `mode: 'insensitive'` | `.like(\`%${v}%\`)` / `.ilike(...)` with the value AS IS — Prisma 7 does NOT escape `%` and `_`, and the port keeps that (parity, ✅). Escaping is a separate, deliberate change |
| `in` / `notIn` / `lt` … | `.in([...])` / `.notIn` / `.lt` … ; `{ equals: null }` → `.isNull()` |
| relation `is` / `isNot` / `some` / `every` / `none` | `m.rel.some(pred)` / `.none(pred)` / `.every(pred)` (to-one uses `some` for `is`) |
| array `has` / `hasSome`, JSON `path` | `fns.raw` predicates (prove equality) |
| `$transaction(async (tx) => …, { timeout })` | `db8.transaction(async (tx) => …, { timeout })`, every query through `tx`; db8 defaults to Prisma 7's 5 s ✅; Prisma 7's `maxWait` has NO counterpart; `Promise.all` of reads ✅, but a multi-statement write (nested create) rejects its siblings with `RUNTIME.TRANSACTION_SUSPENDED` — await it alone |
| `$transaction([a, b])` | `db8.transaction(async (tx) => { await a(tx); await b(tx) })` — no array form |
| `isolationLevel: 'Serializable'` | `db8.transaction(fn, { isolationLevel: 'Serializable' })` (native option; `SET TRANSACTION` as the first statement also works ✅) |
| `` $queryRaw`…` `` (static) | `` db8.query(db8.raw.sql`…`.returnsRow({ col: 'pg/text@1', … }).build()) `` — every column declared |
| `` $executeRaw`…` `` | `` db8.execute(db8.raw.sql`…`.affectedCount().build()) `` → `{ affectedRows }` |
| `$queryRawUnsafe`, `Prisma.sql/join/raw/empty` | no Prisma 8 form: `src/lib/pg-raw.ts` — `sql`/`join`/`raw`/`empty`, `pgQuery`/`pgExecute` on the shared pool with Prisma 7's raw values (timestamp/date as UTC, int8 bigint, Date params UTC — ✅ at +07); `numeric` reads as text. Inside a transaction: `pgTransaction(client => …)`, ⛔ never `db8` on that client (its writes send their own BEGIN/COMMIT) |
| P2002 / P2003 / P2021 / P2022 / P2034 / P2010 | `src/lib/db-errors.ts`: `isUniqueViolation`, `isForeignKeyViolation`, `isMissingTable`, `isMissingColumn`, `isSerializationFailure`, `sqlState(e)` — Prisma 7, Prisma 8 and pg errors alike ✅ |
| `Prisma.ListingWhereInput` etc. | a shared builder's object or a data-built tree: `.where(where8From7('Listing', w))` ✅ (differential test); a simple inline filter: a native predicate `(l) => expr` (types `Where8<'Listing'>`, `src/lib/db8-where.ts`). Result types `ResultType<typeof q>` / `Shape<Models.public_M, …>` |
| `@db.Date` (4 fields: `ListingDailyStat.day`, `postedOn`, `lastPostedOn`, `applyBy`) | read as a `"YYYY-MM-DD"` **string**, not `Date` |
| codecs | text `pg/text@1`, DateTime `pg/timestamp-date@1`, int `pg/int4@1`, uuid `pg/uuid@1`, bool `pg/bool@1`, Json `pg/jsonb@1`, Float `pg/float8@1`, BigInt `pg/int8@1` (bigint), Bytes `pg/bytea@1`, `@db.Date` `pg/date-string@1` |

## Rules for every ported file

- ⛔ **A HELPER MOVES WITH EVERY CALLER THAT PASSES IT A TRANSACTION.** A Prisma 7 `$transaction` that calls a ported helper
  on `db8` runs it on ANOTHER connection: not atomic, blind to the transaction's uncommitted rows, and able to wait on a
  saturated pool until Prisma 7's 5 s timeout. 20 files pass `Prisma.TransactionClient` to helpers (`zalo.ts`,
  `job-dms/consent.ts` …): never "fix" a type error by dropping the `tx` argument. `scripts/prisma8-lint.mjs` (in
  `bun run lint`) refuses a module with a Prisma 7 transaction (`$transaction(` or a `TransactionClient`) that uses
  `db8`/`pg-raw` itself or imports a module that does — direct imports only, so a chain through a module that does
  neither is still the porter's to check. The groups that must move together (2026-12-20): classroom (`audit`, `budget`,
  `join`, `tutors`); calls (`events`, `session`); the teacher job DMs (`dm-lock`, `dm-quota`, `job-dms/consent`, `zalo`,
  `identity-mark`, `identity-mark-card`); the tombstones (`listing-tombstone`, `storage-tombstones`); each with its callers.
- ⛔ **Never catch a failed statement inside a transaction and carry on.** Postgres aborts the transaction; its COMMIT
  becomes a ROLLBACK, and Prisma 7 and 8 alike RESOLVE with the callback's value while nothing was saved (measured,
  `pg8.semantics.test.ts`). To try a write that may fail (a duplicate), wrap it in a nested `tx.transaction(…)` — a
  SAVEPOINT: its failure rolls back only itself. `pgTransaction` (pg-raw) throws in this case instead.
- **The harness lacks what the DDL scripts add** (the partial unique indexes such as `TrustEvent_one_time_reason_unique`,
  `SavedSearch_profile_params_unique`, `EnforcementAction_active_flag_unique`, `identity_subject_live_uniq`; CHECKs,
  triggers, RLS, the cross-schema FKs). A port whose behaviour depends on one of those applies that script's DDL in its
  test (the scripts are idempotent SQL), and it runs on ONE connection: races are not testable here — reason about them
  from the SQL each call sends (the guarded-write row above).

- ⛔ **NO OBJECT-FORM `.where({…})` ON PRISMA 8 (measured 2026-12-20).** It drops a key whose value is `undefined`:
  `.where({ profileId: undefined }).first()` returns the table's FIRST ROW. Prisma 7's `findUnique` threw there, so a port
  would read someone else's row on a bad input (the teacher export: another teacher's phone). Write callbacks —
  `.where((t) => t.profileId.eq(profileId))` matches nothing for undefined. `scripts/prisma8-lint.mjs` refuses an object
  literal argument (read with the TypeScript parser: ternaries and `??` too); a variable holding one gets past it; at run
  time db8-client.ts refuses any plain object with an undefined value, and an empty `{}` — so never pass `.where` an object
  at all; `src/test/pg8.semantics.test.ts` pins the behaviour. where8From7 keeps Prisma 7's findMany meaning (undefined = no
  condition), so a findUnique port never takes its key through it.
- ⛔ **Prisma 8 loads LAZILY in tests (2026-12-20).** Its entry points cost 0.5–1.3 s to load and vitest gives every test
  file a fresh process, so a module that merely imports a ported one paid it, and unrelated tests timed out at 5 s.
  `db8` is a proxy that builds the client on first use, and `vitest.config.ts` aliases `@prisma/orm-postgres/runtime`,
  `/static` and `/orm-client` to `src/test/orm-lazy-*.ts`. A new VALUE import from those three (beyond
  `postgres`, `contractFromJson`, `and`/`or`/`not`) must be added to its shim, or it is undefined in tests.
- **A shared Prisma 7 select whose keys are all scalars** drives `.select()` through its keys, so the two clients cannot
  drift: `Object.keys(X_SELECT) as [K, ...K[]]` (`kyc/export.ts`, `teachers/writer-verified.ts`). A shared select with
  relations (`LISTING_CARD_SELECT`, 73 files) needs a Prisma 8 form of its own: not ported yet.
- ⛔ **PRISMA 8 RC IS SLOWER PER ROW — measured on a real Postgres 14, 2026-12-20, 5,000 listings.** Every pair below is
  Prisma 7 → Prisma 8. Small reads differ little in absolute terms (one row 1 → 1 ms; a count 3 → 4 ms; a 24-card page
  20 → 34 ms). Bulk reads do: the runtime decodes ~20 µs a row against Prisma 7's ~3 µs (5,000 rows, 6 columns: 37 → 134
  ms; all columns: 285 → 680 ms, the database's share equal), and a NESTED TO-MANY include is built as JSON inside
  Postgres (the seller dashboard's seller → listings → category/seller: 461 → 2,827 ms, 1,806 ms of it in the database). So: a read that can return hundreds of rows selects
  only the columns it uses; a to-many include over a list that can be long (a seller's listings, a thread's messages) is
  NOT ported as an include — measure it on a real Postgres first, and if it is slower, read it some other way (flat
  queries stitched, or `pg-raw`). `core/dashboard.ts` is held back for exactly this. A long `in` list is one statement
  on both (5,000 ids: 283 → 40–105 ms); past 65,535 ids BOTH fail (measured at 70,000: Prisma 7 errors, Prisma 8 sends a
  broken bind). The caller exposed is the sitemap filter's thin-import exclusion (`notThinImport`, sitemap.ts: one id
  per long import) — it needs another form before the live imports approach that number.
- Same behaviour, proven: the harness test covers each query's filter, order, limit and the empty case. Where a filter
  builder is involved, run the Prisma 7 and Prisma 8 forms on the same rows and assert equal ids.
- Every `catch` that tested P2025 becomes a `null` test; every P2002 test becomes `isUniqueViolation`.
- A write needs a filter on every path (Prisma 8 refuses an unfiltered `updateAll`/`deleteAll` at compile time).
- `tsc` (TS 7 via `bun run typecheck`), the file's tests and the lint pass before a batch is committed; the commit gate
  reviews each batch. Before a batch ships: a full `bun run build` (TS 6 checks the app graph there).
- ⛔ Prisma 8's CLI points at `DATABASE_URL`, which in the main checkout is the production tunnel. `prisma.config.ts` is an
  ALLOWLIST: `contract emit|format|print`, `lsp`, help. Anything else (`db …`, `migration …`, `studio`, the cloud
  commands) runs only with `ENO_PRISMA8_DB_WRITE='<the whole command line after prisma>'` — the owner's call.

## The feed engine — PLAN (2026-12-21, not started; plan review before code)

`src/lib/feed-window.ts` (`diverseFeedHead`, `diverseFeedWindow`, `feedPageAfterHead`) serves the home page, the category
and category×district pages, storefronts, the feed API (`feed-payload.ts`, `ranked-page.ts`) and the listing-photos cron.
It takes a Prisma 7 `where`, an order ARRAY and a `select` (`LISTING_CARD_SELECT`, or it plus `listingType` / `status`),
and fans out: a seller `groupBy` (`_max rankScore`, ordered by it, `take: MAX_SELLER_FANOUT`), per-seat `aggregate`s,
one `findMany` per seller (`take: perSeller`) and top-up `findMany`s with `id notIn`.

**Measured on a real Postgres 14** (10,000 listings, 12 sellers × 2 cards + a 24-card top-up, identical filters, two
rounds, medians): Prisma 7 today 42–49 ms; Prisma 8 the same way (card includes in every fan-out query) 48–51 ms;
**Prisma 8 in two phases 33–41 ms — faster than today.**

**Design — two phases.**
1. The engine's reads ask only for what the engine decides with: `id`, `sellerId` and the order columns (narrow rows are
   cheap in Prisma 8: its cost is per row × column). `where` through `where8From7`, the order through `orderBy8From7`.
2. One card read for the window's final ids: `listingCards8(ids, where, extra)` — `where` AND-ed with `id in ids` (the
   same predicate as phase 1, so a row that stopped matching in between is dropped, never shown), the card columns plus
   `extra` (`listingType` / `status`), category and seller→owner as to-one includes, returned in the engine's id order.
   Rows are typed by `ListingCardRow` (serialize.ts), not by Prisma 7's `GetPayload`.
3. The seller `groupBy`: Prisma 8 cannot order groups by an aggregate, so it reads every seller's `max(rankScore)` in
   scope (one row per seller — hundreds) and sorts in JS by `max desc, sellerId desc`, keeping `MAX_SELLER_FANOUT`.
   The `catch` → `single()` fallbacks stay, loud as now.
4. Callers pass the card's extra columns instead of a Prisma 7 `select`; they keep their `where` and order values.

**Behaviour that must not change (tests on the harness, Prisma 7 engine vs Prisma 8 engine on the same rows):** the
window's ids and their order for every caller shape (shared seats on/off, goods seats, teachers, offsets across pages,
the `notIn` top-ups), the fallback paths, and each card's serialized form (`serializeListingCard` output equal).

**Risks to attack in review:** the race between the phases (a row changing in between: dropped, so a page can be one
card short); the seller `groupBy` reading every seller instead of `take` (cost with many sellers); edition scope on the
phase-2 read (Rule A); the id order restored in JS; whether any caller uses rows the engine returns for more than
cards (e.g. `rankScore` for pagination cursors); what moves together (every importer listed above, one batch).

### Plan review 1 — REFUTED (2026-12-21). The redesign must answer each point before any code.
1. **Phase 1 is not "id, sellerId, order columns".** The engine decides with more: `varyCovers` reads `images` and
   `title` (feed-diversity.ts:268, feed-window.ts:446 — the rentals feed's repeated covers); `seatOrder` reads `price`
   (feed-window.ts:574, the eSIM free plan first); `withGoodsCandidates` needs `listingType`, `condition` and the
   category slug (feed-diversity.ts:352-354, feed-window.ts:500). Missing columns raise no error — the rules just stop.
   Phase 1 carries those columns (category slug from `categoryId` via the category list), or a middle read runs before
   `varyCovers` / `withGoodsCandidates`. Phase 2 (cards) runs ONCE, after both, inside the memo's `built` (a failure
   deletes the memo entry, :215). The tail in `feedPageAfterHead` stays one offset/limit read.
2. **The goods groupBy is ordered by `_max` too** (feed-window.ts:506-512) — JS sort like the seller groupBy. And
   `seatBests` tells a failed read (`undefined` → `single()`) from an empty seat (`null`): Prisma 8's
   `aggregate(max)` over no rows must give `null` — harness test with an empty seat, or every page with an empty
   shared seat serves the undiversified window for ever.
3. **Phase 2 keeps the teacher flag.** Re-scoping without `{ teachers }` drops every teacher card (`/c/teachers` empty,
   `/c/teachers/<district>` 404 — feed-window.ts:122-128, district page.tsx:183). Keep the card read private to
   feed-window.ts on the already-scoped predicate, or require `{ teachers }` and re-scope inside it.
4. **Measure the real shape:** a window of 60, `perSeller = ceil(60/seats)+2` (≥ 5), the shared catalogue seats
   (`CATALOGUE_FETCH = 240` rows each, up to 6 — 1,440 rows), `varyCovers`, the goods reads, and a production-sized
   seller count (the seller groupBy without `take` decodes one row per seller, ~20 µs each, on every memo miss).
5. JS sort vs SQL: `rankScore` is NOT NULL (no NULLS question); floats arrive with 15 digits (`extra_float_digits = 0`,
   listing-photos/route.ts:287-291) so two SQL-distinct maxima can tie in JS; and the `sellerId` tie-break must match
   the database's collation (cuids and UUIDs mixed) — check production's collation, PGlite cannot show it.
6. **What moves together:** feed-window.ts and its importers EXCEPT ranked-page.ts (imports only the pure
   `feedPagePlan`); the source-reading tests that pin the `LISTING_CARD_SELECT` argument (paging-contract.test.ts:24-27,
   district-status-contract.test.ts:75, feed-window.test.ts:316); the tests that mock `@/lib/feed-window`
   (route.goods-seats, teacher-links, report-block). No engine caller passes `status`; storefronts' `listingType` is
   already in the card select — so no `extra` parameter. `ListingCardRow` is not exported yet. The memo key (:185)
   takes whatever replaces `select`. Every feed `where` (`buildFeedFilters`, `inAppOnly`, `GOODS_WHERE`'s category
   relation) goes into the where8From7 test first: a refused shape throws in `single()` too — a 500, not a fallback.

### The feed engine — PLAN v2 (2026-12-21, answers review 1)

**Measured first:** Prisma 8 `aggregate((a) => ({ m: a.max('rankScore') }))` over no rows gives `{ m: null }` (Prisma 7:
`_max.rankScore: null`), so an empty seat stays `null` and a failed read stays `undefined`. Production, read-only on
2026-12-21: 9,154 live listings from 289 sellers (376 in all), the biggest seller 4,204 live rows; eSIM 10 rows from 9
sellers; second-hand goods 3,206 rows from 9 sellers; `images` averages 792 characters. Collation en_US.UTF-8, yet the
database's `ORDER BY id DESC` equals JS code-unit order on all 376 seller ids (59 hyphenated). Floats arrive with 15
digits on the box — for both clients alike.

1. **The engine returns cards, nothing else.** Every caller passes `LISTING_CARD_SELECT` (the storefronts' `listingType`
   is already in it), so the `select` parameter goes; rows are `ListingCardRow` (exported from serialize.ts). Memo key
   `[scoped, orderBy, sharedSeats, goodsSeats]`.
2. **Phase 1 reads the DECIDING columns:** `id, sellerId, subcategorySlug, listingType, condition, categoryId, price,
   title, images` plus the order's columns. `category.slug` (isSecondHandGoods) comes from `categoryId` through one
   Category read (`id, slug`) per window build. `seatOrder`, `varyCovers`, `withGoodsCandidates` and their rules run
   unchanged on these rows. `single()` reads the same columns.
3. **Phase 2, ONCE, at the end of `built`** (after `withGoodsCandidates`): `where AND[scoped, id in ids]`, the card
   columns, category and seller→owner as to-one includes; rows put back in the window's id order in JS; a row that
   stopped matching in between is dropped (never shown, never shifts another). Private to feed-window.ts, on the
   already-scoped predicate (teacher flag kept). A failure rejects `built` — the memo entry is deleted, as today.
4. **Grouped reads** (seller and goods `groupBy`): Prisma 8 `groupBy('sellerId').aggregate(max rankScore)` over the scope,
   every group (≤ 289 sellers today), sorted in JS by max desc then `sellerId` desc, cut to the same `take`. It can
   differ from SQL only on a tie at 15 digits or a collation-sensitive id pair — deterministic either way (SSR = API).
5. **The tail** (`feedPageAfterHead`) stays one read: card columns with includes, `notIn` head, offset/limit.
6. Filters through `where8From7`, orders through `orderBy8From7`, on the callers' unchanged Prisma 7 values; the feed's
   shapes (`buildFeedFilters` output, `inAppOnly`, `GOODS_WHERE`, `sellerScope`'s `null`-OR-`notIn`) join from7.test first.
7. **Moves together:** feed-window.ts; home page, `s/[handle]`, both category pages, feed-payload.ts, the listing-photos
   cron, seller-storefront.tsx; the source-reading tests and the `@/lib/feed-window` mocks named in review 1.
   ranked-page.ts stays.

**Tests:** the current engine copied to `src/test/feed-window7.ts` (Prisma 7, a test-only oracle, deleted with Prisma 7)
against the new one on the same harness rows: head ids with shared seats on/off, goods seats on/off, teachers, a cover
wall, an under-filled window, a non-rank order (`single()`), tail pages 1–4; `serializeListingCard` equal row for row;
cuid and UUID seller ids; rank ties; an empty shared seat stays diverse; a row unpublished between the phases is dropped.
**Perf gate before any caller moves:** a bench DB shaped like production (the numbers above), both engines, the home
seats and a category page, cold memo, medians — Prisma 8 at most +10 % over Prisma 7, or the engine stays on Prisma 7.

### Plan review 2 — design holds, TEST PLAN REFUTED (2026-12-21). Amendments, binding:
1. **The engine's own tests move to the harness, not away.** feed-window.test.ts (~40 cases through a `./db` mock: memo
   built once and keyed per predicate, fallbacks never memoized, an all-top-up window not diverse, every `fresh` rule,
   each failure → `single()`, scope in every read) and route.goods-seats.test.ts (SSR twelve = API page 1; pages 2..N
   serve every row once) are ported: `vi.mock('@/lib/db8')` → the harness's `db8`, `vi.spyOn` to reject chosen reads,
   query counts for the memo cases, route.goods-seats with `@/lib/db` → `db7` and the engine on `db8` over the same rows.
   Obsolete: feed-window.test.ts:209 (memo keyed on `select`) and :718 (`GoodsReadable`); paging-contract.test.ts:24/:26
   pins updated.
2. **Every scenario seeds a hidden-desk seller's row and a teacher row (teachers off) and asserts neither appears.**
3. **Phase 2's columns are DERIVED from `LISTING_CARD_SELECT`** (scalar keys minus `category`/`seller`; the includes from
   those two nested selects), with a test that the key sets are equal — a new card field must reach the feeds too.
4. Phase-1 rows carry `category: { slug }` as an object. The 240-row catalogue reads: measure reading the deciding
   columns against `id, sellerId, price` plus a fill read for the kept rows (varyCovers reads `images`/`title` of the
   catalogue rows that stay in the window).
5. **Perf gate:** the bench loads the real `SHARED_SEAT_SELLERS` ids with production's live row counts per seat, sets
   `extra_float_digits = 0`, interleaves the two engines' runs, fixed rounds (≥ 15 each, after 3 warm-ups), medians and
   p90 — and the +10 % bar must clear the spread between rounds.
6. `src/test/feed-window7.ts` (not a `.test.ts`) keeps its `edition-lint-allow` lines; every new Prisma 8 read in
   feed-window.ts has its own allow line. The race "unpublished between phases" is tested on the phase-2 function
   directly (ids in, a missing id dropped) — the harness is one connection, nothing runs between phases without a seam.

### The feed engine — BUILT (2026-12-21)
**Perf gate, production-shaped bench** (9,154 live rows / 289 sellers, the real shared-seat ids with production's live
counts — housing partners 994 rows, car 74, job boards 47, moto 30, eSIM 10, vehicle rentals 0 — `extra_float_digits = 0`,
30 interleaved cold rounds after 3 warm-ups, medians): home 92.3 → 93.2 ms (1.01), category electronics 38.1 → 41.7 ms
(1.10), category real-estate 87.9 → 87.8 ms (1.00), feed page 3 149.6 → 151.1 ms (1.01). Same ids and same serialized
cards in all four shapes. ⚠️ The first build failed on electronics (1.20): **Prisma 8 RC spends ~14 ms of CLIENT time on
a query with both a large predicate and nested includes** (24 ms; the same SQL through raw pg 8–10 ms; includes on
`id in` alone 9 ms; the predicate without includes 6.5 ms; not the plan cache — `force_custom_plan` changed nothing). So
phase 2 is two concurrent reads (scope ids + cards by id, a card kept only if both return it). ⛔ The same pattern applies
to any other Prisma 8 read that needs both: split it.
**Tests — one deviation from review 2's amendment 1, stated:** feed-window.test.ts's cases were NOT moved onto the
harness; they run against the Prisma 8 engine through a FAKE of Prisma 8's query chain that replays each chain as the
Prisma 7 call it replaced (where8From7 / orderBy8From7 / select8From7 mocked to hand back their Prisma 7 values). Why:
the cases build scenarios no real database gives without hooks (rows that move between the groupBy and the reads, the
k-th read failing) and assert on the exact filter each read carried; on the harness most would become weaker. The real
database is covered beside it: `feed-window.pg8.test.ts` (both engines, the real edition scope with the desks and teacher
rows ranked first, seven shapes, the card shape, phase 2's scope drop) and `route.goods-seats.test.ts` (the home page's
render and the API on PGlite). Seven deliberate engine breaks (phase-1 columns images / price / condition, no scope
recheck, groups sorted worst-first, an empty seat read as a failure, the tie-break reversed) each fail at least one suite.
**Gate 1 on the build — REFUTED (no leak, no shown bug; untested states), answered:** `select7.test.ts` added (the
select's rows equal Prisma 7's in three shapes, nested nulls included; nine refusals by name); every filter
`/api/listings` builds — 25 query strings, a search matching nothing (empty head, tail `notIn []`) among them — and the
storefront's `sellerId: { not }` run through both engines on the harness, four of them asserting what they keep; a filter
the compiler refuses is now a FAILED READ (`later()`: compiled inside the read's promise), so it reaches each read's
fallback — the cover top-up's included, which it skipped before (that case fails without the fix); a failed card read
fails the request and is not memoized (tested); the two ⛔ notes on the seller ranking say where it happens now.
**Gate 2 CONFIRMED; its four non-blocking points answered:** category slugs remembered ten minutes per process (the
usual full home window reads nothing extra again); a failed card read is tried once more; the snapshot gap between the
two phase-2 reads is stated where it lives; every API filter case that the seed can serve must now FIND rows.

**Gate 3 REFUTED (no wrong row, no leak; coverage and one hang), answered:**
- The category pages' own filters — `/c/rentals` places-only and homes-only, `/c/<category>/<district>` for a curated
  district with the digit guard (d7 against "District 70"), a wide one (thu-duc), one matched by database-read names
  (hoan-kiem), a city (provinceWhere) and a teacher district — are built by the pages' own functions and run through
  both engines, window and tail pages, with what each must keep and drop asserted.
- The district, featured, deal, verified, jobs-text and electronics-price API cases must find rows (seeded).
- Only a category map that was READ is remembered; a read in flight is never shared, so a hung read holds one build.
- **The tail is now two reads (MEASURED, reversing review 1):** electronics past the head with a warm memo was 8.8 ms on
  Prisma 7 and 24.7 ms as one Prisma 8 read; ids-then-cards is 13.0 (real estate 41.7 / 45.9 / 38.8, home 90.1 / 92.6 /
  66.1, same ids). A test fails if the cards come back in the database's order instead of the picked ids'.
- **Perf gate on the finished engine** (load average 11–15, noisy; 30 interleaved rounds): home 99.8 → 99.7 ms (1.00),
  electronics 36.5 → 43.2 (1.18; 1.10 on a quiet machine before), real estate 91.1 → 78.0 (0.86), home tail page 3
  149.0 → 141.3 (0.95); electronics tail with a warm memo 6.8 → 10.4. Same ids and cards in every shape.

**Gate 4 CONFIRMED; its non-blocking points:**
- The tail now reads its cards through `windowCards`: the scope is re-checked beside the cards, so a row taken down
  between the reads is dropped (tested), and the pair is tried twice. Cost of the recheck: 0.4–0.8 ms (electronics tail
  7.9 → 12.7 ms on Prisma 7 → 8; real estate 23.8 → 21.9; home 38.5 → 33.2).
- ⏳ **Before this deploys: the perf gate once more on a QUIET machine.** The last full run (load 11–15) had electronics
  at 1.18, over the +10 % line; the run before, at low load, 1.10.
- Accepted: a failed category read degrades a full home window to the plain fan-out (not memoized, so it is retried on
  the next request), like any other failed seat read.
- Limit: the `/c/...` page cases compose the pages' own helpers in the test; a clause a page adds later is not covered
  until it is added there. `single()` compiles the caller's filter too, so such a refusal fails the page.
- `db8` queries through Prisma 7's pg pool (`src/lib/db8.ts`): the fan-out adds no connections.

**Gate 5 CONFIRMED (committed 2bd4217dc, rebased onto deps-major1 cf47d4a79); its points, answered after:**
- `featured=1` and `deal=1` were not values the API reads (it reads `featured=true`, `deal=good`): those cases filtered
  nothing. Fixed, and the API shapes no case had run are added — places-only rentals, `attr_*` (`attributes` contains a
  quoted pair, or `facetTokens`), `attr_posted` (`postedAt: { gte: Date }`), `range_areaM2`, `range_year` — each with the
  rows it must keep asserted exactly or what it must drop (53 cases).
- The card read's retry skips a STALL (pool-acquire, query or statement timeout: tested) and retries only a blip.
