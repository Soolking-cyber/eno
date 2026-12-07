/**
 * Ô Tô Lướt Sài Gòn (src/lib/otoluot-partner.ts) → its own storefront, /otoluotsaigon: the showroom's used cars, created ONCE.
 *
 * What is written and why: src/lib/otoluot-partner.ts. This file is the I/O around it, after scripts/import-car-partners.ts.
 *
 *   DRY (reads the research and the DB read-only; writes nothing, uploads nothing):
 *     set -a; . ~/eno.vn/.env; set +a; npx tsx scripts/import-otoluot.ts
 *   WRITE (journal first):
 *     … scripts/import-otoluot.ts --journal-dir <durable dir> --identity-gate on|off --apply
 *   REFRESH the module's text, price and filters onto rows nobody has edited (dry first; see refreshUnedited):
 *     … scripts/import-otoluot.ts --refresh-unedited [--journal-dir <durable dir> --apply]
 *   --research-dir <dir>  defaults to ~/eno-otoluot-partner-2026-12-07 (data.json, photos/<key>/NN.webp, photo-verdicts.json,
 *                         raw/logo-avatar.png)
 *
 * ⛔ CREATE-ONLY, AND NOT A JOB. After this run the cars belong to the account eno's admin signs in with. A car whose row
 * exists is SKIPPED, whatever it now says, so re-running can never overwrite an admin's edit, a price they changed or a car
 * they took down. Nothing schedules this file.
 *
 * ⛔ PHOTOS: only those photo-verdicts.json keeps (a contact, a price, another business, a face, a readable plate, a duplicate
 * → dropped; every photo looked at on 2026-12-07), its cover — a photo of the whole car — first. A photo the showroom also
 * put on ANOTHER car's page (found by image hash in the research, listed by file path in shared-photos.json) shows only one of them, so neither shows it. A car
 * with no whole-car cover, or left with fewer than the category's floor, is NOT written; a `held` car is skipped.
 *
 * ⛔ THE SELLER IDENTITY GATE, as the other partner importers: asked once before any upload; --identity-gate states
 * production's IDENTITY_GATE_ENFORCED, which this machine cannot read. No row is ever written held.
 *
 * Undo (journal `otoluot-created-rows-<time>.jsonl`): set those rows' status to 'stale' and tombstone their pages
 * (pdp-tombstone.ts). Never delete: a chat may hang off one.
 * After it: scripts/backfill-partner-source-links.ts otoluotsaigon (the staff-only original-page links), then the deploy (strip).
 */
import 'dotenv/config'
import { createHash } from 'node:crypto'
import { closeSync, existsSync, fsyncSync, mkdirSync, openSync, readFileSync, realpathSync, writeSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { createClient } from '@supabase/supabase-js'
import { PrismaPg } from '@prisma/adapter-pg'
import { PrismaClient } from '../src/generated/prisma/client'
import { deriveVerification, type VerificationRow } from '../src/lib/compliance/derive-verification'
import { decideBeforeStatus, decideOwned, type SellerPublishDecision } from '../src/lib/compliance/seller-publish-decision'
import { journalDirProblem } from '../src/lib/honeycomb-listing'
import { makeImageHost } from '../src/lib/host-product-image'
import { HOST_EDGE, imageVerdict, measureImage } from '../src/lib/import-photo-check'
import { enqueuePhotoChecks } from '../src/lib/listing-photo-queue'
import {
  OTOLUOT, OTOLUOT_CARS, otoluotSellerRefusal, stageUsedCar, usedCarResearchProblem,
  type ResearchUsedCar, type UsedCar, type UsedCarSeller,
} from '../src/lib/otoluot-partner'
import { PARTNER_AVATAR_MIN_VISIBLE_PCT, renderPartnerAvatar } from '../src/lib/partner-avatar'
import { assertCleanTexts, minPhotosFor } from '../src/lib/publish-guard'
import { browseRankScore } from '../src/lib/ranking-formula'

const argv = process.argv.slice(2)
const APPLY = argv.includes('--apply')
const REFRESH = argv.includes('--refresh-unedited')
const str = (k: string) => { const i = argv.indexOf(k); return i > -1 ? argv[i + 1] ?? null : null }
const JOURNAL_DIR = str('--journal-dir')
const GATE_ARG = str('--identity-gate')
const RESEARCH = resolve(str('--research-dir') ?? join(homedir(), 'eno-otoluot-partner-2026-12-07'))
if (APPLY && !JOURNAL_DIR) throw new Error('--apply needs --journal-dir <durable dir>')
if (APPLY && !REFRESH && GATE_ARG !== 'on' && GATE_ARG !== 'off') throw new Error('--apply needs --identity-gate on|off: production\'s IDENTITY_GATE_ENFORCED, stated')
const GATE_ENFORCED = GATE_ARG === 'on'
/** A car for sale is looked at from every side; past this the page only gets heavier. */
const MAX_PHOTOS = 8
const FLOOR = minPhotosFor('vehicles')
const PHOTO_FLOOR = { minShortEdge: 300 }

type Verdicts = { verdicts: Record<string, { keep: boolean; why?: string }>; cover: Record<string, string> }
type Research = { cars: Map<string, ResearchUsedCar>; v: Verdicts; shared: Set<string> }

function readResearch(): Research {
  const data = JSON.parse(readFileSync(join(RESEARCH, 'data.json'), 'utf8')) as { cars: ResearchUsedCar[] }
  const vf = join(RESEARCH, 'photo-verdicts.json')
  if (!existsSync(vf)) throw new Error(`no photo-verdicts.json in ${RESEARCH} — every photo is looked at before it is published`)
  const sf = join(RESEARCH, 'shared-photos.json')
  if (!existsSync(sf)) throw new Error(`no shared-photos.json in ${RESEARCH} — photos on two cars' pages are found before anything is written`)
  return { cars: new Map(data.cars.map((c) => [c.key, c])), v: JSON.parse(readFileSync(vf, 'utf8')) as Verdicts, shared: new Set(JSON.parse(readFileSync(sf, 'utf8')) as string[]) }
}

/** The photo files this car may show — its whole-car cover first, then the other kept ones in the showroom's order — or none without a cover. */
function usablePhotos(r: Research, c: UsedCar): string[] {
  const files = r.cars.get(c.key)?.photoFiles ?? []
  for (const f of files) if (!r.v.verdicts[f]) throw new Error(`${c.key}: ${f} has no verdict — look at it first`)
  const kept = files.filter((f) => r.v.verdicts[f].keep && !r.shared.has(f))
  const cover = r.v.cover[c.key]
  if (!cover || !kept.includes(cover)) return []
  return [cover, ...kept.filter((f) => f !== cover)].slice(0, MAX_PHOTOS)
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

const sha1 = (s: string | Buffer) => createHash('sha1').update(s).digest('hex')

/** The columns stageUsedCar writes that --refresh-unedited rewrites and journals. */
const REFRESH_COLUMNS = ['title', 'titleVi', 'description', 'descriptionVi', 'price', 'negotiable', 'attributes', 'year', 'mileageKm', 'engineL', 'brandSlug', 'model', 'searchText'] as const

/**
 * --refresh-unedited: rewrite this module's text, price and filters onto rows NOBODY HAS EDITED since this script created
 * them (2026-12-07: the review of the first run found fuel and body types the showroom's spec table had wrong). ⛔ The guard
 * is the row's own clock, as scripts/import-moto-partners.ts: `updatedAt` still equal to `createdAt`, and the update is
 * conditional on that same `updatedAt`, so a concurrent edit wins. An edited row is listed and left alone. Every row's old
 * values are journaled first (rollback: write them back). The public page is ISR: the next deploy shows the new text.
 */
async function refreshUnedited(db: PrismaClient, sellerId: string) {
  const journal = APPLY ? prepareJournalDir(JOURNAL_DIR!) : null
  const FILE = journal ? join(journal, `otoluot-refreshed-rows-${new Date().toISOString().replace(/[:.]/g, '-')}.jsonl`) : null
  const want = new Map(OTOLUOT_CARS.map((c) => stageUsedCar(c)).map((r) => [r.externalId, r]))
  const rows = await db.listing.findMany({
    where: { sellerId, externalId: { in: [...want.keys()] } },
    select: { id: true, externalId: true, createdAt: true, updatedAt: true, title: true, titleVi: true, description: true, descriptionVi: true, price: true, negotiable: true, attributes: true, year: true, mileageKm: true, engineL: true, brandSlug: true, model: true, searchText: true },
  })
  let changed = 0, same = 0, edited = 0
  for (const r of rows) {
    const next = want.get(r.externalId!)!
    if (r.updatedAt.getTime() !== r.createdAt.getTime()) { edited++; console.log(`  edited since import — left alone: ${r.id} ${r.externalId}`); continue }
    const data = Object.fromEntries(REFRESH_COLUMNS.filter((k) => r[k] !== next[k]).map((k) => [k, next[k]]))
    if (!Object.keys(data).length) { same++; continue }
    console.log(`  ${APPLY ? 'refresh' : 'would refresh'} ${r.id} ${r.externalId}: ${Object.keys(data).join(', ')}`)
    if (!APPLY) { changed++; continue }
    recordDurably(FILE!, JSON.stringify({ id: r.id, externalId: r.externalId, before: Object.fromEntries(REFRESH_COLUMNS.map((k) => [k, r[k]])), at: new Date().toISOString() }))
    const res = await db.listing.updateMany({ where: { id: r.id, updatedAt: r.updatedAt }, data })
    if (res.count === 1) changed++; else { edited++; console.warn(`  ! ${r.id} changed while this ran — left alone`) }
  }
  console.log(`\n${APPLY ? 'refreshed' : 'would refresh'} ${changed} · already current ${same} · edited by someone (left alone) ${edited}${FILE ? `\njournal      ${FILE}` : '\nDRY RUN — nothing written.'}`)
}

async function main() {
  const connectionString = process.env.DIRECT_URL || process.env.DATABASE_URL
  if (!connectionString) throw new Error('DIRECT_URL / DATABASE_URL unset — `set -a; . ~/eno.vn/.env; set +a` first')
  // ⛔ A dry run is read-only at the database: a bug that reaches a write fails.
  const db = new PrismaClient({ adapter: new PrismaPg(APPLY ? { connectionString } : { connectionString, options: '-c default_transaction_read_only=on' }), log: ['warn', 'error'] })
  let created = 0, failed = 0, skippedNoPhoto = 0
  const photoIds: string[] = []
  try {
    const category = await db.category.findUnique({ where: { slug: 'vehicles' }, select: { id: true } })
    if (!category) throw new Error('no vehicles category')
    const r = readResearch()
    const h = await db.handle.findUnique({ where: { handle: OTOLUOT.handle }, select: { sellerId: true } })
    const s = h?.sellerId ? await db.seller.findUnique({ where: { id: h.sellerId }, select: { id: true, ownerId: true, officialPartner: true, trustScore: true, location: true, avatarUrl: true, owner: { select: { email: true, createdAt: true } } } }) : null
    const seller: UsedCarSeller | null = s ? { id: s.id, ownerId: s.ownerId, ownerEmail: s.owner?.email ?? null, officialPartner: s.officialPartner, trustScore: s.trustScore, location: s.location } : null
    if (REFRESH) {
      const refusal = otoluotSellerRefusal(seller)
      if (refusal) throw new Error(refusal)
      await refreshUnedited(db, seller!.id)
      return
    }
    const existing = seller ? await db.listing.findMany({ where: { sellerId: seller.id, externalId: { startsWith: `${OTOLUOT.handle}:` } }, select: { externalId: true } }) : []
    const have = new Set(existing.map((x) => x.externalId))
    const held = OTOLUOT_CARS.filter((c) => c.held)
    const todo = OTOLUOT_CARS.filter((c) => !c.held && !have.has(`${OTOLUOT.handle}:${c.key}`))
    // Everything is checked before anything is written (a stale price stops the whole run).
    const problems = todo.map((c) => usedCarResearchProblem(c, r.cars.get(c.key))).filter(Boolean)
    if (problems.length) throw new Error(`the research disagrees — nothing written:\n  ${problems.join('\n  ')}`)
    for (const c of todo) {
      const row = stageUsedCar(c)
      assertCleanTexts([row.title, row.titleVi, row.description, row.descriptionVi])
    }
    const logo = join(RESEARCH, 'raw', 'logo-avatar.png')
    if (!existsSync(logo)) throw new Error(`no raw/logo-avatar.png in ${RESEARCH} — nothing written`)
    const refusal = otoluotSellerRefusal(seller)
    console.log(`${OTOLUOT.name} (/${OTOLUOT.handle})`)
    console.log(`  storefront   ${refusal ?? `${seller!.id} · official partner · trust ${seller!.trustScore}`}`)
    console.log(`  cars         ${OTOLUOT_CARS.length} in the module · ${held.length} held · ${have.size} already written (skipped) · ${todo.length} to create · photo floor ${FLOOR}`)
    for (const c of held) console.log(`    HELD ${c.key}: ${c.held}`)
    for (const c of todo) {
      const n = usablePhotos(r, c).length
      console.log(`    ${stageUsedCar(c).title.padEnd(58)} ${String(c.price).padStart(12)} đ  ${n >= FLOOR ? `${n} photos` : n ? `only ${n} usable — left out` : 'no whole-car cover — left out'}`)
    }
    if (!APPLY) { console.log('\nDRY RUN — nothing written.'); if (refusal) process.exitCode = 1; return }
    if (refusal) throw new Error(refusal)

    const storageUrl = process.env.NEXT_PUBLIC_SUPABASE_URL
    const SECRET = process.env.SUPABASE_SECRET_KEY
    if (!storageUrl || !SECRET) throw new Error('storage unavailable — NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY must both be set')
    const sb = createClient(storageUrl, SECRET, { auth: { persistSession: false } })
    const host = makeImageHost({ storage: sb.storage.from('listings'), storageUrl, bucket: 'listings', edge: HOST_EDGE, quality: 82, mark: 'overlay' })
    const journal = prepareJournalDir(JOURNAL_DIR!)
    const t = new Date().toISOString().replace(/[:.]/g, '-')
    const CREATED = join(journal, `otoluot-created-rows-${t}.jsonl`)
    const UPLOADED = join(journal, `otoluot-uploaded-objects-${t}.txt`)
    console.log(`\njournal      ${CREATED}`)

    // ⛔ THE GATE, once, before any upload (the header).
    let decision: SellerPublishDecision | null = decideBeforeStatus({ enforced: GATE_ENFORCED, ownerId: seller!.ownerId, accountCreatedAt: s?.owner?.createdAt ?? null, now: new Date() })
    if (!decision) {
      const rows = await db.$queryRaw<VerificationRow[]>`SELECT id, tier, method, status, "decidedAt", "documentExpiresAt", "assuranceLevel"
        FROM identity_verifications WHERE "profileId" = ${seller!.ownerId}::uuid ORDER BY "submittedAt" DESC`
      decision = decideOwned(deriveVerification(rows, new Date()).status, s?.owner?.createdAt ?? null, new Date())
    }
    console.log(`identity gate ${GATE_ENFORCED ? 'ON' : 'off'} → ${decision.ok ? 'may publish' : `REFUSED (${decision.code})`}`)
    if (!decision.ok) throw new Error('⛔ nothing written')

    try {
      for (const c of todo) {
        const files = usablePhotos(r, c)
        if (files.length < FLOOR) { skippedNoPhoto++; continue }
        const urls: string[] = []
        for (const f of files) {
          const body = readFileSync(join(RESEARCH, f))
          const verdict = imageVerdict(await measureImage(body), PHOTO_FLOOR)
          if (verdict === 'undecodable' || verdict === 'tooSmall') { console.warn(`  ! ${c.key}: ${verdict} ${f}`); continue }
          const url = await host.fromBuffer(body, `${OTOLUOT.handle}-${sha1(body).slice(0, 16)}`)
          if (url) { recordDurably(UPLOADED, url); urls.push(url) } else console.warn(`  ! ${c.key}: upload failed ${f}`)
        }
        const distinct = [...new Set(urls)] // the host keys a photo by its bytes: the same shot twice is one URL
        if (distinct.length < FLOOR) { failed++; console.warn(`  ⛔ ${c.key}: only ${distinct.length} distinct photos hosted, not created`); continue }
        const row = stageUsedCar(c)
        recordDurably(CREATED, JSON.stringify({ planned: row.externalId, at: new Date().toISOString() }))
        const now = new Date()
        const made = await db.listing.create({
          data: {
            ...row, categoryId: category.id, sellerId: seller!.id,
            // ⛔ `verified` is the publication gate (feed-query pins it), asked above; the badge is Seller.verified.
            status: 'active', verified: true,
            images: JSON.stringify(distinct),
            postedAt: now, availabilityConfirmedAt: now,
            sellerTrustScore: seller!.trustScore,
            rankScore: browseRankScore({ sellerTrustScore: seller!.trustScore, postedAt: now, featured: false }, Date.now()),
          },
          select: { id: true },
        })
        recordDurably(CREATED, JSON.stringify({ id: made.id, externalId: row.externalId, at: new Date().toISOString() }))
        created++; photoIds.push(made.id)
        console.log(`  created ${made.id}  ${row.title}  (${distinct.length} photos)`)
      }
    } finally {
      // An --apply run only reaches here (the dry run returned above); the guard keeps the shape every importer shares.
      if (APPLY) await enqueuePhotoChecks(db, photoIds.splice(0))
    }

    // The showroom's address is the storefront's (a listing text may not carry one). An admin's own stands.
    await db.seller.updateMany({ where: { id: seller!.id, location: null }, data: { location: OTOLUOT.address } })
    // Its logo, unless the account has set one: the same render and visibility floor as scripts/set-partner-avatar.ts.
    if (!s?.avatarUrl) {
      const { out, visiblePct } = await renderPartnerAvatar(readFileSync(logo))
      if (visiblePct < PARTNER_AVATAR_MIN_VISIBLE_PCT) { failed++; console.warn(`  ! logo only ${visiblePct.toFixed(1)}% visible on white: the storefront keeps its initials`) } else {
        const name = `partner/avatar-${seller!.id}-${Date.now().toString(36)}.webp`
        const { error } = await sb.storage.from('listings').upload(name, out, { contentType: 'image/webp', upsert: false, cacheControl: '31536000' })
        if (error) { failed++; console.warn(`  ! logo upload failed: ${error.message}`) } else {
          recordDurably(UPLOADED, name)
          await db.seller.updateMany({ where: { id: seller!.id, avatarUrl: null }, data: { avatarUrl: `${storageUrl.replace(/\/+$/, '')}/storage/v1/object/public/listings/${name}` } })
          console.log(`  avatar       ${name}`)
        }
      }
    }
    console.log(`\ncreated ${created} · left out (fewer than ${FLOOR} usable photos) ${skippedNoPhoto} · failed ${failed}`)
    console.log('NEXT: scripts/backfill-partner-source-links.ts otoluotsaigon, the deploy (strip), purge Cloudflare by tag {eno-html,eno-public}.')
    if (failed) process.exitCode = 1
  } finally {
    await db.$disconnect()
  }
}

main().catch((e) => { console.error(e instanceof Error ? e.message : e); process.exit(1) })
