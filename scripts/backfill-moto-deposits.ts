/**
 * ONE-SHOT: adds the deposits The Extra Mile asked eno to say (owner, 2026-12-03; src/lib/moto-partners.ts EXTRA_MILE_DEPOSITS) to the
 * texts of its live listings. Text only: title, price and attributes are not touched.
 *
 *     set -a; . ~/eno.vn/.env; set +a; npx tsx scripts/backfill-moto-deposits.ts                  # dry run, read-only
 *     … scripts/backfill-moto-deposits.ts --apply --journal-dir ~/eno-import-journals/moto-deposits
 *
 * ⛔ ONLY A TEXT THAT IS EXACTLY THE MODULE'S WITHOUT THE DEPOSITS, at the rate it prints: a text anyone edited is listed and left
 * alone, and the run exits 1. ⛔ ONE TRANSACTION, the pages' tombstones included (a page is ISR for 30 days; as purge-isr-listings.mjs
 * does): all 20 change and refresh, or none. Old values are journaled before each write; a journal without its "committed" line changed nothing.
 */
import 'dotenv/config'
import { closeSync, fsyncSync, mkdirSync, openSync, writeSync } from 'node:fs'
import { join } from 'node:path'
import pg from 'pg'
import { EXTRA_MILE_BIKES, extraMileDescription, type Fx } from '../src/lib/moto-partners'

const argv = process.argv.slice(2)
const APPLY = argv.includes('--apply')
const at = argv.indexOf('--journal-dir')
const DIR = at > -1 ? argv[at + 1] : null
if (APPLY && !DIR) throw new Error('--apply needs --journal-dir <durable dir>')
const SELLER = 'ebb51bf3-1153-49bb-ad79-9e5935f46dda'
const ADDED = [
  / Road-trip deposit from the shop, December 2026\.| Deposits from the shop, December 2026\./, / Tiền cọc đi phượt do cửa hàng cung cấp, tháng 12\/2026\.| Tiền cọc do cửa hàng cung cấp, tháng 12\/2026\./,
  /\n- Security deposit: 10,000,000 đ to 20,000,000 đ; ask the shop for the exact amount\./, /\n- Tiền cọc: 10\.000\.000 đ đến 20\.000\.000 đ; hỏi cửa hàng số tiền cụ thể\./,
  /\nRoad-trip deposit: 10,000,000 đ to 20,000,000 đ\nCity deposit: 20,000,000 đ/, /\nCọc đi phượt: 10\.000\.000 đ đến 20\.000\.000 đ\nCọc đi trong thành phố: 20\.000\.000 đ/,
]
const without = (t: string) => ADDED.reduce((s, r) => s.replace(r, ''), t)

async function main() {
  const c = new pg.Client({ connectionString: process.env.DIRECT_URL || process.env.DATABASE_URL })
  await c.connect()
  await c.query(APPLY ? 'BEGIN' : 'BEGIN READ ONLY')
  const rows = (await c.query(`select id, "externalId", title, status, description, "descriptionVi" from "Listing" where "sellerId" = $1 and status = 'active' order by title`, [SELLER])).rows
  // The rate each text prints ("25,783 đ per US dollar (22 November 2026)").
  let file: number | null = null
  const done: string[] = []
  let same = 0, other = 0
  for (const r of rows) {
    const b = EXTRA_MILE_BIKES.find((x) => `theextramile:${x.slug}` === r.externalId)
    const rate = /at ([\d,]+) đ per US dollar \(([^)]+)\)/.exec(r.description ?? '')
    const dateVi = /đ\/USD \(([^)]+)\)/.exec(r.descriptionVi ?? '')
    if (!b || !rate || !dateVi) { other++; console.log(`  not the module's text, left alone: ${r.title}`); continue }
    if (!b.road) { same++; continue }
    const fx: Fx = { vndPerUsd: Number(rate[1].replace(/,/g, '')), dayEn: rate[2], dayVi: dateVi[1] }
    const en = extraMileDescription(b, fx, 'en'), vi = extraMileDescription(b, fx, 'vi')
    if (r.description === en && r.descriptionVi === vi) { same++; continue }
    if (without(en) !== r.description || without(vi) !== r.descriptionVi) { other++; console.log(`  edited since import, left alone: ${r.title}`); continue }
    console.log(`  ${APPLY ? 'write' : 'would write'} ${r.id} ${r.status} ${r.title}`)
    if (!APPLY) { done.push(r.id); continue }
    if (file === null) { mkdirSync(DIR!, { recursive: true }); file = openSync(join(DIR!, `moto-deposits-${new Date().toISOString().replace(/[:.]/g, '-')}.jsonl`), 'ax') }
    writeSync(file, `${JSON.stringify({ id: r.id, before: { description: r.description, descriptionVi: r.descriptionVi }, after: { description: en, descriptionVi: vi }, at: new Date().toISOString() })}\n`); fsyncSync(file)
    const w = await c.query('update "Listing" set description = $2, "descriptionVi" = $3, "updatedAt" = now() at time zone \'utc\' where id = $1 and description = $4 and "descriptionVi" = $5', [r.id, en, vi, r.description, r.descriptionVi])
    if (w.rowCount === 1) done.push(r.id); else { other++; console.log(`  ! ${r.id} changed while this ran, left alone`) }
  }
  if (APPLY && done.length) {
    const tags = done.flatMap((id) => ['en', 'vi'].map((l) => `eno:isrtag:_N_T_/${l}/listings/${id}`))
    await c.query(`insert into next_cache_tag (tag, stamp, expires_at) select t, $2, now() + interval '40 days' from unnest($1::text[]) as t
      on conflict (tag) do update set stamp = greatest(next_cache_tag.stamp, excluded.stamp), expires_at = greatest(next_cache_tag.expires_at, excluded.expires_at)`, [tags, Date.now()])
  }
  // A row that moved under this run, or was edited, stops it all: nothing is half done.
  const commit = APPLY && other === 0
  await c.query(commit ? 'COMMIT' : 'ROLLBACK')
  if (file !== null) { if (commit) { writeSync(file, `${JSON.stringify({ committed: done.length, at: new Date().toISOString() })}\n`); fsyncSync(file) } closeSync(file) }
  if (APPLY && !commit) console.log('NOTHING WRITTEN: rolled back')
  console.log(`${APPLY ? (commit ? 'wrote' : 'rolled back') : 'would write'} ${done.length} · nothing to add ${same} · left alone ${other}`)
  if (other) process.exitCode = 1
  await c.end()
}
main().catch((e) => { console.error(e); process.exit(1) })
