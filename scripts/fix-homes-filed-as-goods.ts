/**
 * Re-file homes for rent that sit under goods (A11, 2026-12-15; the rule is src/lib/home-rental-title.ts).
 *
 *   npx tsx scripts/fix-homes-filed-as-goods.ts                  # DRY RUN: prints every row it would move, writes nothing
 *   npx tsx scripts/fix-homes-filed-as-goods.ts --apply          # moves them; the old values go to a file first
 *   npx tsx scripts/fix-homes-filed-as-goods.ts --undo <file> --apply
 *   … --id <listing id>                                          # one listing only
 *
 * ⛔ READ THE DRY RUN BEFORE --apply: a title is the only evidence here. Each row moves to Rentals › house, apartment or room, intent
 * "rent", with no condition (a home is not "used"). The price, its unit and the words stay the seller's: no rent period is guessed, so
 * the page publishes no offer until the seller states one.
 * ⚠️ Pages and feeds are cached: the script prints what to refresh.
 */
import 'dotenv/config'
import { readFileSync, writeFileSync } from 'node:fs'
import { db } from '../src/lib/db'
import { buildSearchText } from '../src/lib/fold'
import { homeFiledAsGoods, homeForRent } from '../src/lib/home-rental-title'

const arg = (n: string) => { const i = process.argv.indexOf(`--${n}`); return i >= 0 ? process.argv[i + 1] : undefined }
const APPLY = process.argv.includes('--apply')
type Before = { id: string; categoryId: string; subcategorySlug: string | null; listingType: string; condition: string | null; searchText: string }

async function undo(path: string) {
  const rows = JSON.parse(readFileSync(path, 'utf8')) as Before[]
  console.log(`${rows.length} row(s) in ${path}`)
  if (!APPLY) { console.log('DRY RUN — nothing written. Add --apply.'); return }
  for (const { id, searchText, ...data } of rows) await db.listing.update({ select: { id: true }, where: { id }, data: { ...data, searchText: searchText ?? '' } })
  console.log(`restored ${rows.length} row(s).`)
}

async function main() {
  const path = arg('undo')
  if (path) return undo(path)
  const rentals = await db.category.findUniqueOrThrow({ where: { slug: 'rentals' }, select: { id: true, name: true, nameVi: true } })
  const id = arg('id')
  const rows = await db.listing.findMany({
    where: { ...(id ? { id } : {}), status: 'active', listingType: { in: ['sell', 'wholesale', 'free'] }, NOT: { categoryId: rentals.id } },
    select: {
      id: true, title: true, titleVi: true, description: true, descriptionVi: true, district: true, brandSlug: true, model: true, price: true, priceUnit: true,
      categoryId: true, subcategorySlug: true, listingType: true, condition: true, searchText: true, category: { select: { slug: true } },
    },
  })
  const wrong = rows.filter((r) => homeFiledAsGoods({ categorySlug: r.category.slug, listingType: r.listingType, title: r.title, titleVi: r.titleVi }))
  console.log(`${rows.length} live goods read; ${wrong.length} offer a home for rent:`)
  for (const r of wrong) console.log(`  ${r.id}  ${r.category.slug}/${r.subcategorySlug ?? '-'} ${r.listingType} ${r.condition ?? '-'} → rentals/${homeForRent(r.title, r.titleVi)} rent -  | ${r.price} per "${r.priceUnit}" | ${r.title.slice(0, 80)}`)
  if (!wrong.length) return
  if (!APPLY) { console.log('\nDRY RUN — nothing written. Re-run with --apply.'); return }
  const file = arg('snapshot') ?? `/tmp/fix-homes-filed-as-goods-${wrong.length}-${process.pid}.json`
  writeFileSync(file, JSON.stringify(wrong.map((r): Before => ({ id: r.id, categoryId: r.categoryId, subcategorySlug: r.subcategorySlug, listingType: r.listingType, condition: r.condition, searchText: r.searchText })), null, 1))
  console.log(`\nold values written to ${file}`)
  for (const r of wrong) {
    await db.listing.update({
      select: { id: true },
      where: { id: r.id },
      data: {
        categoryId: rentals.id, subcategorySlug: homeForRent(r.title, r.titleVi), listingType: 'rent', condition: null,
        // The search text holds the category's name (core/listings.ts updateListingCore has the recipe).
        searchText: buildSearchText([r.title, r.titleVi, r.description, r.descriptionVi, r.district, rentals.name, rentals.nameVi, r.brandSlug, r.model]),
      },
    })
  }
  console.log(`moved ${wrong.length} row(s). To undo: --undo ${file} --apply`)
  console.log(`refresh: ${wrong.map((r) => `/listings/${r.id}`).join(' ')} /c/rentals and the category each one left`)
}

main().catch((e) => { console.error(e); process.exit(1) }).finally(() => db.$disconnect())
