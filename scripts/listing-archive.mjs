// ListingArchive — the text of the imported listings the dead-stock job deletes (src/lib/core/dead-stock.ts), kept a year.
//   node scripts/listing-archive.mjs ddl                 create the table (ADDITIVE; run BEFORE the deploy that writes it)
//   node scripts/listing-archive.mjs find <listing id>   print one archived listing (READ-ONLY)
//   node scripts/listing-archive.mjs hold <listing id>     keep ONE listing's copy with no end date (an open report, dispute or authority
//                                                        request — the Quy chế's Article 13), as its own row `hold-<id>`. The ARCHIVE only: a removed
//                                                        listing still in "Listing" is held by its open report, takedown order or compliance flag
//   node scripts/listing-archive.mjs release <listing id>  the case is settled: that row is deleted now; the batch it came from ends on its own date
//   node scripts/listing-archive.mjs check               decompress every row and compare its sha256 and row count (READ-ONLY)
// Not in schema.prisma: raw SQL only. Row level security on, anon/authenticated revoked (sb.eno.vn exposes public tables).
//   set -a; . ./.env; set +a; node scripts/listing-archive.mjs ddl
import { createHash } from 'node:crypto'
import { brotliCompressSync, brotliDecompressSync, zstdDecompressSync } from 'node:zlib'
import pg from 'pg'

const [cmd, arg] = process.argv.slice(2)
if (!['ddl', 'find', 'hold', 'release', 'check'].includes(cmd) || (['find', 'hold', 'release'].includes(cmd) && !arg)) { console.error('usage: listing-archive.mjs ddl | find <listing id> | hold <listing id> | release <listing id> | check'); process.exit(1) }
const url = process.env.DIRECT_URL || process.env.DATABASE_URL
if (!url) { console.error('Set DIRECT_URL / DATABASE_URL'); process.exit(1) }

/** One archive row's listings. `tsv+zst` is the 2026-12-02 backlog, pg_dump's COPY text: \N is null, \t \n \\ are escaped. */
function listings({ encoding, data }) {
  if (encoding === 'jsonl+br') return brotliDecompressSync(data).toString('utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
  if (encoding !== 'tsv+zst') throw new Error(`unknown encoding ${encoding}`)
  const [head, ...lines] = zstdDecompressSync(data).toString('utf8').split('\n').filter(Boolean)
  const cols = head.split('\t')
  const cell = (v) => (v === '\\N' ? null : v.replace(/\\(.)/g, (_, c) => ({ t: '\t', n: '\n', r: '\r', b: '\b', f: '\f', v: '\v' })[c] ?? c))
  return lines.map((l) => Object.fromEntries(l.split('\t').map((v, i) => [cols[i], cell(v)])))
}

const client = new pg.Client({ connectionString: url })
await client.connect()
try {
  if (cmd === 'ddl') {
    await client.query('begin')
    await client.query(`set local lock_timeout = '5s'`)
    for (const sql of [
      `create table if not exists public."ListingArchive" (
         "id"         text primary key,
         "archivedAt" timestamp(3) without time zone not null,
         "keepUntil"  timestamp(3) without time zone not null,
         "encoding"   text not null,
         "rows"       integer not null,
         "sha256"     text not null,
         "data"       bytea not null
       )`,
      // Already compressed: never let Postgres spend CPU compressing it again.
      `alter table public."ListingArchive" alter column "data" set storage external`,
      `create index if not exists "ListingArchive_keepUntil_idx" on public."ListingArchive" ("keepUntil")`,
      `alter table public."ListingArchive" enable row level security`,
      `revoke all on public."ListingArchive" from anon, authenticated`,
    ]) await client.query(sql)
    await client.query('commit')
    console.log('ListingArchive ready')
  } else if (cmd === 'release') {
    const { rowCount } = await client.query(`delete from "ListingArchive" where "id" = $1`, [`hold-${arg}`])
    console.log(rowCount ? `released: ${arg}` : 'no hold on that listing')
    if (!rowCount) process.exitCode = 2
  } else {
    await client.query(cmd === 'hold' ? 'begin' : 'begin read only')
    const { rows: heads } = await client.query(`select "id" from "ListingArchive" order by "archivedAt" desc`)
    let total = 0
    let found = false
    for (const { id } of heads) {
      const { rows: [r] } = await client.query(`select "id", "archivedAt"::text || ' UTC' as "archivedAt", "keepUntil"::text || ' UTC' as "keepUntil", "encoding", "rows", "sha256", "data" from "ListingArchive" where "id" = $1`, [id])
      const all = listings(r)
      if (cmd === 'check') {
        if (createHash('sha256').update(r.data).digest('hex') !== r.sha256) throw new Error(`${id}: sha256 differs`)
        if (all.length !== r.rows) throw new Error(`${id}: ${all.length} listings, row says ${r.rows}`)
        total += all.length
      } else {
        const hit = all.find((l) => l.id === arg)
        if (hit && cmd === 'hold') {
          const data = brotliCompressSync(Buffer.from(`${JSON.stringify(hit)}\n`))
          const { rowCount } = await client.query(
            `insert into "ListingArchive" ("id", "archivedAt", "keepUntil", "encoding", "rows", "sha256", "data")
             select $1, "archivedAt", '9999-12-31', 'jsonl+br', 1, $2, $3 from "ListingArchive" where "id" = $4 on conflict ("id") do nothing`,
            [`hold-${arg}`, createHash('sha256').update(data).digest('hex'), data, r.id])
          // ⛔ Nothing inserted is a hold already there, or a batch the purge took meanwhile: say "held" only when the row exists.
          if (!rowCount && !(await client.query(`select 1 from "ListingArchive" where "id" = $1`, [`hold-${arg}`])).rowCount) throw new Error('the batch is gone: not held')
          found = true; break
        }
        if (hit) { console.log(JSON.stringify({ archivedAt: r.archivedAt, keepUntil: r.keepUntil, ...hit }, null, 2)); found = true; break }
      }
    }
    await client.query('commit')
    if (cmd === 'hold' && found) console.log(`held with no end date: ${arg} — \`release ${arg}\` when the case is settled`)
    if (cmd === 'check') console.log(`ok: ${heads.length} archive rows, ${total} listings`)
    else if (!found) { console.log('not in the archive'); process.exitCode = 2 }
  }
} catch (e) {
  await client.query('rollback').catch(() => {})
  console.error('failed:', e.message)
  process.exitCode = 1
} finally {
  await client.end()
}
