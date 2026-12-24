/**
 * Premier Realty's spreadsheet (src/lib/premier-realty.ts) → its storefront, /premierrealty. The same three steps for every file:
 *
 *   1. READ     bun scripts/import-premier-realty.ts read <file.xlsx>
 *      The sheet and each row's agency page → <research>/data.json, and the page's photos at full size → photos/<code>/. Then
 *      LOOK at the photos: photo-order.json lists, per code, the ones to show, cover first (a photo of another home, a laundry
 *      room or a duplicate is left out), and copy.json holds the written text.
 *   2. CHECK    set -a; . ~/eno.vn/.env; set +a; bun scripts/import-premier-realty.ts check
 *      Reads the database read-only, writes nothing: what would be created or updated, and why anything is held.
 *   3. APPLY    … import-premier-realty.ts apply --journal-dir <durable dir> --identity-gate on|off
 *      New codes are created. A listing NOBODY HAS EDITED since the last run takes the sheet's new price and text; an edited one
 *      is listed and left alone. A live listing the file no longer names is REPORTED, not taken down: a part file is normal.
 *
 *      --take-down-missing: the file is the agency's WHOLE list (owner, 2026-12-24: "use this to import the offerings and remove
 *      else"), so its other live homes, sales and rentals alike, go to 'stale' — only once every home in the file is live, never a delete (a chat may hang
 *      off a row). check prints what it would take down.
 *
 *   --research-dir <dir>   default ~/eno-premierrealty-partner-2026-12-24 (raw/logo/avatar.png is the storefront's logo)
 *
 * ⛔ THE SELLER IDENTITY GATE, as the other partner importers: asked once before any upload; --identity-gate states production's.
 * ⛔ "Nobody has edited" is the row's own clock against this script's own record (APPLIED): updatedAt
 * still equal to the one the last run left, and the update is conditional on it, so a concurrent edit wins.
 * Undo (journal premier-rows-<time>.jsonl): created → status 'stale' and tombstone; updated → write `before` back. Never delete:
 * a chat may hang off a row.
 * After it: scripts/backfill-partner-source-links.ts premierrealty (the staff-only original-page links).
 */
import 'dotenv/config'
import { createHash } from 'node:crypto'
import { closeSync, existsSync, fsyncSync, mkdirSync, openSync, readFileSync, realpathSync, writeFileSync, writeSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createClient } from '@supabase/supabase-js'
import { PrismaPg } from '@prisma/adapter-pg'
import { strFromU8, unzipSync } from 'fflate'
import { PrismaClient } from '../src/generated/prisma/client'
import { deriveVerification, type VerificationRow } from '../src/lib/compliance/derive-verification'
import { decideBeforeStatus, decideOwned } from '../src/lib/compliance/seller-publish-decision'
import { journalDirProblem } from '../src/lib/honeycomb-listing'
import { makeImageHost } from '../src/lib/host-product-image'
import { HOST_EDGE, imageVerdict, measureImage } from '../src/lib/import-photo-check'
import { enqueuePhotoChecks } from '../src/lib/listing-photo-queue'
import { PARTNER_AVATAR_MIN_VISIBLE_PCT, renderPartnerAvatar } from '../src/lib/partner-avatar'
import { tombstonePdps } from '../src/lib/pdp-tombstone'
import {
  PREMIER, PREMIER_CATEGORY, copyProblem, premierExternalId, premierSellerRefusal, readUnit, sheetWarnings, stagePremier,
  type PremierCopy, type PremierPage, type PremierRow, type PremierSeller, type SheetRow,
} from '../src/lib/premier-realty'
import { parseAgencyPage, parseSheet } from '../src/lib/premier-realty-source'
import { assertCleanTexts, minPhotosFor } from '../src/lib/publish-guard'
import { browseRankScore } from '../src/lib/ranking-formula'

const argv = process.argv.slice(2)
const MODE = argv[0]
const str = (k: string) => { const i = argv.indexOf(k); return i > -1 ? argv[i + 1] ?? null : null }
const RESEARCH = resolve(str('--research-dir') ?? join(homedir(), 'eno-premierrealty-partner-2026-12-24'))
const APPLY = MODE === 'apply'
const TAKE_DOWN = argv.includes('--take-down-missing')
/** One place for every file and research folder, or a later run would take its own rows for edited ones. */
const APPLIED_DIR = join(homedir(), 'eno-import-journals', 'premierrealty')
const APPLIED = join(APPLIED_DIR, 'applied.json')
const JOURNAL_DIR = str('--journal-dir')
const GATE_ARG = str('--identity-gate')
if (!['read', 'check', 'apply'].includes(MODE)) throw new Error('say read <file.xlsx>, check or apply')
if (APPLY && !JOURNAL_DIR) throw new Error('apply needs --journal-dir <durable dir>')
if (APPLY && GATE_ARG !== 'on' && GATE_ARG !== 'off') throw new Error('apply needs --identity-gate on|off: production\'s IDENTITY_GATE_ENFORCED, stated')
const MAX_PHOTOS = 15
const FLOOR = Math.max(3, minPhotosFor('property', 'apartment'), minPhotosFor('rentals', 'apartment-rental'))
const PHOTO_FLOOR = { minShortEdge: 600 }
const UA = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0 Safari/537.36'

type Data = { file: string; rows: { row: SheetRow; page: PremierPage | null; photos: string[] }[] }
const readJson = <T>(name: string, fallback: T): T => { const f = join(RESEARCH, name); return existsSync(f) ? JSON.parse(readFileSync(f, 'utf8')) as T : fallback }
const sha1 = (s: string | Buffer) => createHash('sha1').update(s).digest('hex')

async function get(url: string): Promise<Buffer | null> {
  const u = URL.parse(url)
  if (!u || u.protocol !== 'https:' || u.hostname.replace(/^www\./, '') !== 'premierrealty.vn') return null
  const res = await fetch(url, { headers: { 'user-agent': UA }, signal: AbortSignal.timeout(40_000) }).catch(() => null)
  return res?.ok ? Buffer.from(await res.arrayBuffer()) : null
}

async function read(file: string) {
  const zip = unzipSync(readFileSync(file))
  const rows = parseSheet((name) => (zip[name] ? strFromU8(zip[name]) : null))
  const out: Data = { file, rows: [] }
  const before = new Map(readJson<Data>('data.json', out).rows.flatMap((r) => (r.page?.code ? [[r.page.code, r.photos] as const] : [])))
  for (const { row, link } of rows) {
    const html = link ? await get(link) : null
    const parsed = html && link ? parseAgencyPage(html.toString('utf8'), link) : null
    const photos: string[] = []
    if (parsed?.page.code) {
      const dir = join(RESEARCH, 'photos', parsed.page.code)
      mkdirSync(dir, { recursive: true })
      for (const src of parsed.photos) {
        // Named by its address, so a photo the agency replaces is a new file nobody has looked at yet.
        const name = `${sha1(src.full).slice(0, 8)}.${src.full.split('.').pop()!.toLowerCase()}`
        if (!existsSync(join(dir, name))) {
          const body = await get(src.full) ?? await get(src.shown)
          if (!body) { console.warn(`  ! ${parsed.page.code}: ${src.full} did not download`); continue }
          writeFileSync(join(dir, name), body)
        }
        photos.push(name)
      }
    }
    const old = parsed?.page.code ? before.get(parsed.page.code) : undefined
    if (old && old.join() !== photos.join()) console.warn(`  ? ${parsed!.page.code}: the agency changed this gallery — look at it again; a live listing keeps its photos until someone edits it`)
    out.rows.push({ row, page: parsed?.page ?? null, photos })
    console.log(`  ${row['STT gốc'] ?? '?'}  ${parsed?.page.code ?? 'NO PAGE'}  ${photos.length} photos`)
  }
  writeFileSync(join(RESEARCH, 'data.json'), JSON.stringify(out, null, 1))
  console.log(`\n${out.rows.length} rows → ${join(RESEARCH, 'data.json')}\nNEXT: look at the photos, then photo-order.json and copy.json, then check.`)
}

type Todo = { code: string; category: string; row: PremierRow; photos: string[] }
/** Every row that may be listed, and why the others may not. Nothing here writes. */
async function plan(): Promise<{ todo: Todo[]; held: string[]; named: Set<string>; unread: number }> {
  const data = readJson<Data | null>('data.json', null)
  if (!data) throw new Error(`no data.json in ${RESEARCH} — run read first`)
  const copy = readJson<Record<string, PremierCopy>>('copy.json', {})
  const order = readJson<Record<string, string[]>>('photo-order.json', {})
  const todo: Todo[] = [], held: string[] = [], seen = new Set<string>()
  for (const { row, page } of data.rows) {
    const who = `row ${row['STT gốc'] ?? '?'}${page?.code ? ` (${page.code})` : ''}`
    const r = readUnit(row, page, page?.code ? copy[page.code]?.papers : undefined)
    if ('problems' in r) { held.push(`${who}: ${r.problems.join(' · ')}`); continue }
    const u = r.unit
    if (seen.has(u.code)) { held.push(`${who}: the same code twice in the file`); continue }
    seen.add(u.code)
    const c = copy[u.code]
    const bad = copyProblem(u, c)
    if (bad) { held.push(`${who}: ${bad}`); continue }
    const photos = [...new Set(order[u.code] ?? [])]
    const usable: string[] = []
    for (const [i, f] of photos.entries()) {
      const path = join(RESEARCH, 'photos', u.code, f)
      const v = existsSync(path) ? imageVerdict(await measureImage(readFileSync(path)), PHOTO_FLOOR) : 'undecodable'
      if (v === 'undecodable' || v === 'tooSmall') { if (i === 0) break; continue } // the chosen cover or none
      usable.push(path)
    }
    if (usable.length < FLOOR) { held.push(`${who}: ${usable.length} usable photos, ${FLOOR} needed (photo-order.json)`); continue }
    const staged = stagePremier(u, c)
    try { assertCleanTexts([staged.title, staged.titleVi, staged.location, staged.description, staged.descriptionVi]) } catch (e) {
      held.push(`${who}: the text has a word or contact eno does not publish (${e instanceof Error ? e.message : e})`); continue
    }
    for (const w of sheetWarnings(row, u, page)) console.warn(`  ? ${who}: ${w} — ask the agency`)
    todo.push({ code: u.code, category: PREMIER_CATEGORY[u.deal], row: staged, photos: usable.slice(0, MAX_PHOTOS) })
  }
  // Every home the file names, held ones too: a held home is still for sale, so it is never reported as gone.
  const named = new Set(data.rows.flatMap((r) => (r.page?.code ? [premierExternalId(r.page.code)] : [])))
  return { todo, held, named, unread: data.rows.filter((r) => !r.page?.code).length }
}

function recordDurably(file: string, line: string) {
  const fd = openSync(file, 'a')
  try { writeSync(fd, `${line}\n`); fsyncSync(fd) } finally { closeSync(fd) }
}
function prepareJournalDir(dir: string): string {
  const abs = resolve(dir)
  mkdirSync(abs, { recursive: true })
  const real = realpathSync(abs)
  const problem = journalDirProblem(real, ['/tmp', '/private/tmp', '/var/folders', '/private/var/folders', tmpdir()])
  if (problem) throw new Error(problem)
  return real
}

/** What a later file may change on a listing that is already there. */
const UPDATABLE = ['title', 'titleVi', 'description', 'descriptionVi', 'price', 'areaM2', 'attributes', 'searchText'] as const

async function main() {
  if (MODE === 'read') { if (!argv[1]) throw new Error('read which file?'); await read(argv[1]); return }
  const { todo, held, named, unread } = await plan()
  const connectionString = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!connectionString) throw new Error('DIRECT_URL / DATABASE_URL unset — `set -a; . ~/eno.vn/.env; set +a` first')
  // ⛔ A check is read-only at the database: a bug that reaches a write fails.
  const db = new PrismaClient({ adapter: new PrismaPg(APPLY ? { connectionString } : { connectionString, options: '-c default_transaction_read_only=on' }), log: ['warn', 'error'] })
  try {
    const categories = new Map((await db.category.findMany({ where: { slug: { in: Object.values(PREMIER_CATEGORY) } }, select: { id: true, slug: true } })).map((c) => [c.slug, c.id]))
    for (const slug of Object.values(PREMIER_CATEGORY)) if (!categories.has(slug)) throw new Error(`no ${slug} category`)
    const h = await db.handle.findUnique({ where: { handle: PREMIER.handle }, select: { sellerId: true } })
    const s = h?.sellerId ? await db.seller.findUnique({ where: { id: h.sellerId }, select: { id: true, ownerId: true, officialPartner: true, trustScore: true, avatarUrl: true, owner: { select: { email: true, createdAt: true } } } }) : null
    const seller: PremierSeller | null = s ? { id: s.id, ownerId: s.ownerId, ownerEmail: s.owner?.email ?? null, officialPartner: s.officialPartner, trustScore: s.trustScore } : null
    const refusal = premierSellerRefusal(seller)
    const rows = seller ? await db.listing.findMany({ where: { sellerId: seller.id, externalId: { startsWith: `${PREMIER.handle}:` } }, select: { id: true, externalId: true, status: true, listingType: true, updatedAt: true, title: true, titleVi: true, description: true, descriptionVi: true, price: true, areaM2: true, attributes: true, searchText: true } }) : []
    const have = new Map(rows.map((r) => [r.externalId!, r]))
    const applied = existsSync(APPLIED) ? JSON.parse(readFileSync(APPLIED, 'utf8')) as Record<string, string> : {}
    const create = todo.filter((t) => !have.has(t.row.externalId))
    const update: { t: Todo; r: (typeof rows)[number]; data: Partial<PremierRow> }[] = []
    console.log(`${PREMIER.name} (/${PREMIER.handle})\n  storefront   ${refusal ?? `${seller!.id} · official partner · trust ${seller!.trustScore}`}`)
    for (const t of todo) {
      const r = have.get(t.row.externalId)
      if (!r) { console.log(`  create   ${t.row.title}  ${t.row.price.toLocaleString('en-US')} đ  ${t.photos.length} photos`); continue }
      if (r.status !== 'active') { console.log(`  in this file but ${r.status} on eno.vn, left alone   ${r.id}  ${t.row.title}`); continue }
      if (r.listingType !== t.row.listingType) { console.log(`  live as "${r.listingType}", the file says "${t.row.listingType}", left alone   ${r.id}  ${t.row.title}`); continue }
      const changed = UPDATABLE.filter((k) => r[k] !== t.row[k])
      // The search text follows the titles only: alone, a difference is another job's work on it (import-i18n.ts), not the sheet's.
      const data = (changed.some((k) => k !== 'searchText') ? Object.fromEntries(changed.filter((k) => k !== 'searchText' || changed.includes('title') || changed.includes('titleVi')).map((k) => [k, t.row[k]])) : {}) as Partial<PremierRow>
      if (!Object.keys(data).length) continue
      if (applied[r.id] !== r.updatedAt.toISOString()) { console.log(`  edited by someone, left alone   ${r.id}  ${t.row.title}`); continue }
      console.log(`  update   ${r.id}  ${t.row.title}: ${Object.keys(data).join(', ')}`)
      update.push({ t, r, data })
    }
    for (const x of held) console.log(`  HELD     ${x}`)
    // A held home that is already live keeps its old price and text: said, or a price change in the sheet looks done.
    const ready = new Set(todo.map((t) => t.row.externalId))
    for (const r of rows) if (r.status === 'active' && named.has(r.externalId!) && !ready.has(r.externalId!)) console.log(`  ⚠️ held above but LIVE with its old price and text: ${r.id}  ${r.title}`)
    // A page that did not load could be any of the live homes, so nothing is called missing until every row has its page.
    if (unread) console.log(`  ${unread} row(s) without a readable page: not checked which live homes the file leaves out — run read again`)
    const missing = unread ? [] : rows.filter((r) => r.status === 'active' && !named.has(r.externalId!))
    for (const r of missing) console.log(`  not in this file, ${TAKE_DOWN ? 'to take down' : 'still live'}: ${r.id}  ${r.title}`)
    if (!APPLY) { console.log(`\nCHECK — nothing written. create ${create.length} · update ${update.length} · held ${held.length}`); return }
    if (refusal) throw new Error(refusal)

    const storageUrl = process.env.NEXT_PUBLIC_SUPABASE_URL
    const SECRET = process.env.SUPABASE_SECRET_KEY
    if (!storageUrl || !SECRET) throw new Error('storage unavailable — NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY must both be set')
    let decision = decideBeforeStatus({ enforced: GATE_ARG === 'on', ownerId: seller!.ownerId, accountCreatedAt: s?.owner?.createdAt ?? null, now: new Date() })
    if (!decision) {
      const v = await db.$queryRaw<VerificationRow[]>`SELECT id, tier, method, status, "decidedAt", "documentExpiresAt", "assuranceLevel"
        FROM identity_verifications WHERE "profileId" = ${seller!.ownerId}::uuid ORDER BY "submittedAt" DESC`
      decision = decideOwned(deriveVerification(v, new Date()).status, s?.owner?.createdAt ?? null, new Date())
    }
    if (!decision.ok) throw new Error(`⛔ identity gate refused (${decision.code}) — nothing written`)

    const sb = createClient(storageUrl, SECRET, { auth: { persistSession: false } })
    // ⚠️ 'none': the agency's own mark is already in the middle of most photos, and a second mark on top is what a premium page
    // must not have (the GoPlus rule, host-product-image.ts).
    const host = makeImageHost({ storage: sb.storage.from('listings'), storageUrl, bucket: 'listings', edge: HOST_EDGE, quality: 86, mark: 'none' })
    mkdirSync(APPLIED_DIR, { recursive: true })
    const J = join(prepareJournalDir(JOURNAL_DIR!), `premier-rows-${new Date().toISOString().replace(/[:.]/g, '-')}.jsonl`)
    console.log(`\njournal  ${J}`)
    const remember = (id: string, at: Date) => { applied[id] = at.toISOString(); writeFileSync(APPLIED, JSON.stringify(applied, null, 1)) }
    let failed = 0, down = 0
    const newIds: string[] = [], changedIds: string[] = []
    try {
      // The file's first row is posted last, so the shop shows the homes in the agency's own order.
      const base = Date.now()
      for (const [i, t] of create.entries()) {
        const urls: string[] = []
        for (const [n, path] of t.photos.entries()) {
          const body = readFileSync(path)
          const url = await host.fromBuffer(body, `${PREMIER.handle}-${sha1(body).slice(0, 16)}`)
          if (!url) { console.warn(`  ! ${t.code}: upload failed ${path}`); if (n === 0) break; continue }
          recordDurably(J, JSON.stringify({ uploaded: url })); urls.push(url)
        }
        const distinct = [...new Set(urls)]
        if (distinct.length < FLOOR) { failed++; console.warn(`  ⛔ ${t.code}: only ${distinct.length} photos hosted, not created`); continue }
        const postedAt = new Date(base - i * 60_000)
        recordDurably(J, JSON.stringify({ planned: t.row.externalId }))
        const made = await db.listing.create({
          data: {
            ...t.row, categoryId: categories.get(t.category)!, sellerId: seller!.id,
            // ⛔ `verified` is the publication gate (feed-query pins it), asked above; the badge is Seller.verified.
            status: 'active', verified: true, images: JSON.stringify(distinct),
            postedAt, availabilityConfirmedAt: new Date(), sellerTrustScore: seller!.trustScore,
            rankScore: browseRankScore({ sellerTrustScore: seller!.trustScore, postedAt, featured: false }, Date.now()),
          },
          select: { id: true, updatedAt: true },
        })
        newIds.push(made.id)
        recordDurably(J, JSON.stringify({ created: made.id, externalId: t.row.externalId, at: made.updatedAt }))
        remember(made.id, made.updatedAt)
        console.log(`  created  https://eno.vn/listings/${made.id}  ${t.row.title}`)
      }
      for (const { t, r, data } of update) {
        recordDurably(J, JSON.stringify({ updating: r.id, before: Object.fromEntries(UPDATABLE.map((k) => [k, r[k]])) }))
        const at = new Date()
        const res = await db.listing.updateMany({ where: { id: r.id, updatedAt: r.updatedAt }, data: { ...data, availabilityConfirmedAt: at, updatedAt: at } })
        if (res.count !== 1) { failed++; console.warn(`  ! ${r.id} changed while this ran — left alone`); continue }
        remember(r.id, at); changedIds.push(r.id)
        console.log(`  updated  ${r.id}  ${t.row.title}`)
      }
      if (TAKE_DOWN && missing.length) {
        const live = await db.listing.count({ where: { sellerId: seller!.id, status: 'active', listingType: { in: [...new Set(todo.map((t) => t.row.listingType))] }, externalId: { in: [...named] } } })
        // A home named again after a take-down is "left alone" above: a person relists it first, or this could empty the shop.
        if (!named.size || live !== named.size) { failed++; console.warn(`  ⛔ nothing taken down: ${live} of the file's ${named.size} homes are live`) } else for (const r of missing) {
          recordDurably(J, JSON.stringify({ takingDown: r.id, before: { status: r.status } }))
          const res = await db.listing.updateMany({ where: { id: r.id, status: 'active', updatedAt: r.updatedAt }, data: { status: 'stale' } })
          if (res.count !== 1) { failed++; console.warn(`  ! ${r.id} changed while this ran — left live`); continue }
          changedIds.push(r.id); down++
          console.log(`  taken down  ${r.id}  ${r.title}`)
        }
      }
    } finally {
      if (APPLY) await enqueuePhotoChecks(db, newIds) // never throws, so the refresh below always runs
      if (changedIds.length) console.log(`  pages refreshed: ${await tombstonePdps(db, changedIds)}`)
    }
    await db.seller.updateMany({ where: { id: seller!.id, location: null }, data: { location: PREMIER.address } })
    const logo = join(RESEARCH, 'raw', 'logo', 'avatar.png')
    if (!s!.avatarUrl && existsSync(logo)) {
      const { out, visiblePct } = await renderPartnerAvatar(readFileSync(logo))
      if (visiblePct < PARTNER_AVATAR_MIN_VISIBLE_PCT) { failed++; console.warn(`  ! logo only ${visiblePct.toFixed(1)}% visible: the storefront keeps its initials`) } else {
        const name = `partner/avatar-${seller!.id}-${Date.now().toString(36)}.webp`
        const { error } = await sb.storage.from('listings').upload(name, out, { contentType: 'image/webp', upsert: false, cacheControl: '31536000' })
        if (error) { failed++; console.warn(`  ! logo upload failed: ${error.message}`) } else {
          recordDurably(J, JSON.stringify({ uploaded: name }))
          await db.seller.updateMany({ where: { id: seller!.id, avatarUrl: null }, data: { avatarUrl: `${storageUrl.replace(/\/+$/, '')}/storage/v1/object/public/listings/${name}` } })
          console.log(`  logo     ${name}`)
        }
      }
    }
    console.log(`\ncreated ${newIds.length} · updated ${changedIds.length - down} · taken down ${down} · held ${held.length} · failed ${failed}`)
    if (failed) process.exitCode = 1
  } finally {
    await db.$disconnect()
  }
}

main().catch((e) => { console.error(e instanceof Error ? e.message : e); process.exit(1) })
