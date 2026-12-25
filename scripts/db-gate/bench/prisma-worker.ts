/**
 * The TypeScript half of the benchmark and of the two-app tests: the app's own client (`src/lib/db.ts`), limiter and card
 * select, on Bun as in production. Same commands and answers as rust/db-tests/src/bin/worker.rs.
 */
import { createInterface } from 'node:readline'
import { readFileSync } from 'node:fs'
import { db } from '@/lib/db'
import { Prisma } from '@/generated/prisma/client'
import { outlineArea } from '@/lib/geo-boundary'
import { kv, rateLimit } from '@/lib/ratelimit'
import { LISTING_CARD_SELECT } from '@/lib/serialize'

type Params = { outline: string[]; districts: string[][]; wards: string[][]; keep: [string, string | null][]; desk: string[]; teachers: string; listing: string[]; cards: string[][]; seller: string[]; category: [string, string, number, number][]; limiter: string[]; write: [string, number, number][] }
const p = JSON.parse(readFileSync(process.env.ENO_GATE_PARAMS ?? '', 'utf8')) as Params
const at = <T>(list: T[], k: number): T => list[k % list.length]

/** What `scopedListingWhere` returns once its two memos are warm. */
const scoped = <T extends object>(where: T, teachersToo = false) => ({ AND: [where, { sellerId: { notIn: p.desk } }, ...(teachersToo ? [] : [{ categoryId: { not: p.teachers } }])] })

/** src/app/api/geo/boundaries/route.ts and ward-areas/route.ts */
const outlines = (keys: string[]) => db.$queryRaw<{ key: string; geojson: unknown; found: boolean }[]>(Prisma.sql`
  SELECT "key", "geojson", "found" FROM "GeoBoundary" WHERE "key" IN (${Prisma.join(keys)})
`)

const CASES: Record<string, (k: number) => Promise<unknown>> = {
  trip: () => db.$queryRaw`select 1 as one`,
  // src/app/[lang]/listings/[id]/(pdp)/get-listing.ts
  listing: (k) => db.listing.findFirst({
    where: scoped({ id: at(p.listing, k) }, true),
    include: { category: true, seller: { include: { owner: { select: { accountType: true, lastSeenAt: true, avatarUrl: true } }, handle: { select: { handle: true } } } } },
  }),
  // ranked-page.ts: the ranker's ids become cards
  cards: (k) => db.listing.findMany({ where: scoped({ id: { in: at(p.cards, k) } }), select: LISTING_CARD_SELECT }),
  // the storefront page
  seller: (k) => db.listing.findMany({ where: scoped({ sellerId: at(p.seller, k), verified: true, status: 'active' }), select: LISTING_CARD_SELECT, orderBy: { createdAt: 'desc' }, take: 24 }),
  category: (k) => {
    const [categoryId, listingType, gte, lte] = at(p.category, k)
    return db.listing.findMany({
      where: scoped({ AND: [{ verified: true, status: 'active' }, { categoryId }, { listingType }, { price: { gte, lte } }] }),
      select: LISTING_CARD_SELECT, orderBy: [{ rankScore: 'desc' }, { id: 'desc' }], take: 24,
    })
  },
  // src/app/api/geo/boundary/route.ts
  outline: async (k) => (await db.$queryRaw<{ geojson: unknown; found: boolean; stale: boolean }[]>(Prisma.sql`
    SELECT "geojson", "found", ("found" = false AND "fetchedAt" < now() - ${'30 days'}::interval) AS stale
    FROM "GeoBoundary" WHERE "key" = ${at(p.outline, k)} LIMIT 1
  `)).filter((r) => !r.stale).map(({ geojson, found }) => ({ geojson, found })),
  districts: (k) => outlines(at(p.districts, k)),
  // The circles are what the route asks the rows for.
  wards: async (k) => (await outlines(at(p.wards, k))).filter((r) => r.found).map((r) => outlineArea(r.geojson as Parameters<typeof outlineArea>[0])),
  'wards-rows': (k) => outlines(at(p.wards, k)),
  keep: async (k) => {
    const [key, outline] = at(p.keep, k)
    await db.$executeRaw(Prisma.sql`
      INSERT INTO "GeoBoundary" ("key", "geojson", "found", "fetchedAt")
      VALUES (${key}, ${outline}::jsonb, ${outline !== null}, now())
      ON CONFLICT ("key") DO UPDATE SET
        "geojson" = EXCLUDED."geojson", "found" = EXCLUDED."found", "fetchedAt" = now()
    `)
    return { ok: true }
  },
  limiter: async (k) => { const r = await rateLimit('bench-ts', at(p.limiter, k), 1_000_000, '10 m'); return { success: r.success, limit: r.limit } },
  // src/lib/core/listings.ts updateListingCore: the price history and the edit together
  write: async (k) => {
    const [id, a, b] = at(p.write, k)
    const [from, to] = Math.floor(k / p.write.length) % 2 === 0 ? [a, b] : [b, a]
    await db.$transaction([
      db.priceChange.create({ data: { listingId: id, oldPrice: from, newPrice: to } }),
      db.listing.update({ where: { id, status: { not: 'removed' } }, data: { price: to, previousPrice: from, priceDropAt: new Date() } }),
    ])
    return { ok: true }
  },
}

/** Prisma's nested rows with the dotted keys the Rust rows use. A missing relation's keys are null there. */
function flat(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(flat)
  if (value === null || typeof value !== 'object') return value
  const out: Record<string, unknown> = {}
  const walk = (o: Record<string, unknown>, prefix: string) => {
    for (const [k, v] of Object.entries(o)) {
      if (v !== null && typeof v === 'object' && !(v instanceof Date)) walk(v as Record<string, unknown>, `${prefix}${k}.`)
      else out[prefix + k] = v
    }
  }
  walk(value as Record<string, unknown>, '')
  return out
}

const lock = (key: string, extended: boolean) => (extended ? { fn: 'x' as const, key } : { fn: 't' as const, key })

async function answer(c: Record<string, any>): Promise<unknown> {
  switch (c.op) {
    case 'run': {
      const us: number[] = []
      const cpu = process.cpuUsage()
      for (let k = c.from; k < c.from + c.n; k++) {
        const start = performance.now()
        await CASES[c.case](k)
        us.push((performance.now() - start) * 1000)
      }
      const used = process.cpuUsage(cpu)
      return { us, cpuUs: used.user + used.system }
    }
    case 'load': {
      const us: number[] = []
      const cpu = process.cpuUsage()
      const wall = performance.now()
      let next = c.from
      await Promise.all(Array.from({ length: c.width }, async () => {
        while (next < c.from + c.n) {
          const k = next++
          const start = performance.now()
          await CASES[c.case](k)
          us.push((performance.now() - start) * 1000)
        }
      }))
      const wallUs = (performance.now() - wall) * 1000
      const used = process.cpuUsage(cpu)
      return { us, cpuUs: used.user + used.system, wallUs }
    }
    case 'rows': return { rows: ['outline', 'districts', 'wards', 'wards-rows'].includes(c.case) ? await CASES[c.case](c.k) : flat(await CASES[c.case](c.k)) }
    case 'hold': {
      const { fn, key } = lock(c.key, c.extended)
      await db.$transaction(async (tx) => {
        if (fn === 'x') await tx.$executeRaw`select pg_advisory_xact_lock(hashtextextended(${key}, 0))`
        else await tx.$executeRaw`select pg_advisory_xact_lock(hashtext(${key}))`
        console.log(JSON.stringify({ held: true }))
        await Bun.sleep(c.ms)
      })
      return { released: true }
    }
    case 'try-lock': {
      const { fn, key } = lock(c.key, c.extended)
      const rows = fn === 'x'
        ? await db.$queryRaw<{ got: boolean }[]>`select pg_try_advisory_xact_lock(hashtextextended(${key}, 0)) as got`
        : await db.$queryRaw<{ got: boolean }[]>`select pg_try_advisory_xact_lock(hashtext(${key})) as got`
      return { got: rows[0]?.got }
    }
    case 'bump': {
      for (let i = 0; i < c.times; i++) {
        await db.$transaction(async (tx) => {
          if (c.lock) await tx.$executeRaw`select pg_advisory_xact_lock(hashtext(${`db-gate:${c.id}`}))`
          const row = await tx.listing.findUniqueOrThrow({ where: { id: c.id }, select: { views: true } })
          await Bun.sleep(2)
          await tx.$executeRaw`update "Listing" set views = ${row.views + 1} where id = ${c.id}`
        })
      }
      return { done: c.times }
    }
    case 'limit': return rateLimit('db-gate', c.key, c.limit, '24 h')
    case 'kv-set': return { set: (await kv.set(c.key, c.value, { ex: 60 })) === 'OK' }
    case 'kv-get': return { value: await kv.get(c.key) }
    case 'kv-incr': return { value: await kv.incrby(c.key, c.by) }
    default: return { error: 'unknown op' }
  }
}

await db.$queryRaw`select 1`
console.log(JSON.stringify({ ready: true }))
for await (const line of createInterface({ input: process.stdin })) {
  let reply: unknown
  try { reply = await answer(JSON.parse(line)) } catch (e) { reply = { error: e instanceof Error ? e.message : String(e) } }
  console.log(JSON.stringify(reply))
}
await db.$disconnect()
process.exit(0)
