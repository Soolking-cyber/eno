/**
 * FILL THE MODEL (and the missing brand) A PHONE, LAPTOP OR WATCH TITLE ALREADY NAMES — src/lib/title-model.ts holds the rules.
 *
 *   npx tsx scripts/fill-title-models.ts            # print what it would write, write NOTHING
 *   npx tsx scripts/fill-title-models.ts --write    # the only writing form: a snapshot first, then the rows
 *
 * ⛔ ONLY EMPTY FIELDS ARE WRITTEN, and the WHERE clause repeats that, so a model a person or an importer set is never replaced.
 * ⛔ LIVE, VERIFIED ROWS ONLY. `updatedAt` is left alone: nothing a reader of the listing sees has changed.
 * ⚠️ ONE SPELLING PER PRODUCT: a name the catalogue already carries in another spelling ("Watch GT3 Pro") is written that way
 * (`modelKey`, letters and digits apart), or the filter would offer the product twice.
 */
import { mkdirSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { modelKey } from '../src/lib/model-lineage'
import { titleModel } from '../src/lib/title-model'

const SUBS = ['phones-tablets', 'laptops-pcs', 'smartwatch']
/** "GT 3" and "GT3" are one key here; modelKey keeps them apart. */
const key = (brand: string, model: string) => `${brand}|${modelKey(model).replace(/([a-z])\s+(?=\d)/g, '$1')}`

async function main() {
  const write = process.argv.includes('--write')
  const { db } = await import('../src/lib/db')
  const rows = await db.listing.findMany({
    where: { status: 'active', verified: true, subcategorySlug: { in: SUBS } },
    select: { id: true, title: true, subcategorySlug: true, brandSlug: true, model: true },
    orderBy: { id: 'asc' },
  })
  const spelled = new Map<string, Map<string, number>>()
  for (const r of rows) {
    if (!r.model || !r.brandSlug) continue
    const k = key(r.brandSlug, r.model)
    const m = spelled.get(k) ?? spelled.set(k, new Map()).get(k)!
    m.set(r.model, (m.get(r.model) ?? 0) + 1)
  }
  const inUse = (brand: string, model: string) => {
    const m = spelled.get(key(brand, model))
    return m ? [...m].sort((a, b) => b[1] - a[1])[0][0] : model
  }
  const todo: { id: string; title: string; model: string | null; brandSlug: string | null; was: { model: string | null; brandSlug: string | null } }[] = []
  for (const r of rows) {
    if (r.model && r.brandSlug) continue
    const t = titleModel(r.title, r.subcategorySlug)
    // A title that names another maker than the listing's own is a question for a person, not for this script.
    if (!t || (r.brandSlug && r.brandSlug !== t.brandSlug)) continue
    todo.push({ id: r.id, title: r.title, model: r.model || inUse(t.brandSlug, t.model), brandSlug: r.brandSlug ?? t.brandSlug, was: { model: r.model, brandSlug: r.brandSlug } })
  }
  const models = todo.filter((t) => !t.was.model).length
  const brands = todo.filter((t) => !t.was.brandSlug).length
  for (const t of todo) console.log(`${t.was.model ? 'brand only' : 'model'} | ${t.brandSlug} | ${t.model} | ${t.title.replace(/\s+/g, ' ').slice(0, 110)}`)
  console.log(`\n${rows.length} live rows read · ${models} models and ${brands} brands to fill${write ? '' : ' · nothing written (add --write)'}`)
  if (write) {
    const dir = join(homedir(), 'eno-journals', 'title-models')
    mkdirSync(dir, { recursive: true })
    const file = join(dir, `before-${Date.now()}.json`)
    writeFileSync(file, JSON.stringify(todo.map(({ id, was }) => ({ id, ...was }))))
    let n = 0
    for (const t of todo) {
      n += await db.$executeRaw`UPDATE "Listing" SET model = COALESCE(NULLIF(model, ''), ${t.model}), "brandSlug" = COALESCE("brandSlug", ${t.brandSlug})
        WHERE id = ${t.id} AND status = 'active' AND verified AND title = ${t.title}
          AND ("brandSlug" IS NULL OR "brandSlug" = ${t.brandSlug}) AND (model IS NULL OR model = '' OR "brandSlug" IS NULL)`
    }
    console.log(`${n} rows written · the fields as they were: ${file}`)
  }
  await db.$disconnect()
}
main().catch((e) => { console.error(e); process.exit(1) })
