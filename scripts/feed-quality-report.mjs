#!/usr/bin/env node
// ── Partner feed quality, as counts (P13, 2026-12-15) ─────────────────────────────────────────────────────
//
//   DATABASE_URL=… node scripts/feed-quality-report.mjs [--category rentals,electronics,jobs] [--stale-days 14] [--sample 3] [--json]
//   (run where the repo runs: the laptop through the DB tunnel, like rum-report.mjs)
//
// Three sellers hold over nine tenths of the rentals and of the electronics, so one import can change what search shows. This says,
// per category: how concentrated the live stock is, and for each of the largest sellers how many live rows lack a field search and
// recommendations rely on (type, unit, model, place, photo), were not refreshed lately, are past their date, or repeat another row's
// title and price. ⛔ FLAGS ARE FOR A PERSON: nothing here hides, edits or expires a row, and a repeated title can be a real second unit.
// ⚠️ Batdongsan and Rever store monthly rent as a bare "VND" (rent-index.ts isMonthlyRent): "no period" is expected there.
// ⛔ READ-ONLY: one read-only transaction, with a time limit. It prints ids and titles of public listings, never an account's details.
import pg from 'pg'

const arg = (name, dflt) => { const i = process.argv.indexOf(`--${name}`); return i > 0 && process.argv[i + 1] && !process.argv[i + 1].startsWith('--') ? process.argv[i + 1] : dflt }
const CATS = arg('category', 'rentals,electronics,jobs').split(',').map((s) => s.trim()).filter(Boolean)
const STALE = Math.max(1, Number(arg('stale-days', '14')) || 14)
const SAMPLE = Math.min(20, Math.max(0, Number(arg('sample', '3')) || 0))
const TOP = 3
const JSON_OUT = process.argv.includes('--json')
if (!process.env.DATABASE_URL) { console.error('feed-quality-report: DATABASE_URL is not set'); process.exit(1) }

/** What a live row of each category needs. A check that does not apply to a category is absent from it, so it is never read as zero. */
const CHECKS = {
  rentals: {
    'no type': `l."subcategorySlug" is null`,
    'no period in the price': `(l."priceUnit" is null or l."priceUnit" !~ '/')`,
    'no price': `l.price <= 0`,
    'no district': `coalesce(l.district, '') = ''`,
    'no bedrooms (homes)': `l."subcategorySlug" in ('apartment-rental','house-rental') and (l.attributes is null or l.attributes !~ '"bedrooms"')`,
  },
  electronics: {
    'no type': `l."subcategorySlug" is null`,
    'no brand': `l."brandSlug" is null`,
    'no model': `l.model is null`,
    'no price': `l.price <= 0`,
    'no condition': `l.condition is null`,
  },
  jobs: {
    'no type': `l."subcategorySlug" is null`,
    'no place': `coalesce(l.city, '') = ''`,
    'past its apply-by day': `l.attributes ~ '"applyBy"\\s*:\\s*"\\d{4}-\\d{2}-\\d{2}"' and substring(l.attributes from '"applyBy"\\s*:\\s*"(\\d{4}-\\d{2}-\\d{2})"') < to_char(now() at time zone 'Asia/Ho_Chi_Minh', 'YYYY-MM-DD')`,
  },
}
const COMMON = {
  'no photo': `(l.images is null or l.images in ('', '[]'))`,
  [`import not refreshed in ${STALE} days`]: `l."externalId" is not null and l."updatedAt" < now() - interval '${STALE} days'`,
  'repeats a title and price': `exists (select 1 from "Listing" o where o."sellerId" = l."sellerId" and o.id <> l.id and o.verified and o.status = 'active' and o.title = l.title and o.price = l.price)`,
}

const c = new pg.Client({ connectionString: process.env.DATABASE_URL })
await c.connect()
try {
  await c.query('begin transaction read only')
  await c.query(`set local statement_timeout = '60s'`)
  const out = []
  for (const cat of CATS) {
    const from = `from "Listing" l join "Category" g on g.id = l."categoryId" where g.slug = $1 and l.verified and l.status = 'active'`
    const { rows: sellers } = await c.query(`select l."sellerId" id, max(s.name) name, count(*)::int n ${from.replace('where', 'join "Seller" s on s.id = l."sellerId" where')} group by 1 order by n desc, 1`, [cat])
    const total = sellers.reduce((a, s) => a + s.n, 0)
    const top = sellers.slice(0, TOP)
    const res = { category: cat, live: total, sellers: sellers.length, topShare: total ? +(100 * top.reduce((a, s) => a + s.n, 0) / total).toFixed(1) : 0, top: [] }
    for (const s of top) {
      const flags = {}
      for (const [name, sql] of Object.entries({ ...(CHECKS[cat] ?? {}), ...COMMON })) {
        const { rows: [{ n }] } = await c.query(`select count(*)::int n ${from} and l."sellerId" = $2 and (${sql})`, [cat, s.id])
        if (!n) { flags[name] = { n: 0 }; continue }
        const { rows } = SAMPLE ? await c.query(`select l.id, left(l.title, 70) title ${from} and l."sellerId" = $2 and (${sql}) order by md5(l.id) limit ${SAMPLE}`, [cat, s.id]) : { rows: [] }
        flags[name] = { n, sample: rows }
      }
      res.top.push({ seller: s.name, live: s.n, flags })
    }
    out.push(res)
  }
  if (JSON_OUT) console.log(JSON.stringify(out, null, 1))
  else for (const r of out) {
    console.log(`\n── ${r.category}: ${r.live} live, ${r.sellers} sellers, the largest ${Math.min(TOP, r.sellers)} hold ${r.topShare}%`)
    for (const s of r.top) {
      console.log(`   ${s.seller} · ${s.live}`)
      for (const [name, f] of Object.entries(s.flags)) {
        console.log(`     ${name.padEnd(38)} ${String(f.n).padStart(6)}  ${(100 * f.n / s.live).toFixed(1)}%`)
        for (const x of f.sample ?? []) console.log(`        /listings/${x.id}  ${x.title}`)
      }
    }
  }
} finally {
  await c.query('rollback').catch(() => {})
  await c.end()
}
