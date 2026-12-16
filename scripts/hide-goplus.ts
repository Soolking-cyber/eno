/**
 * Hide every GoPlus room on eno.vn — owner, 2026-12-16: "actually hide all goplus listings no more import till we say so"
 * (a minute after "hide all goplus apartments labelled 20m2 or 30m2", which it widened).
 *
 *   set -a; . ./.env; set +a; npx tsx scripts/hide-goplus.ts                                     # DRY RUN (read-only session)
 *   …                         npx tsx scripts/hide-goplus.ts --journal-dir <durable dir> --apply   # hide + tombstone the PDPs
 *   …                         npx tsx scripts/hide-goplus.ts --rollback <journal.json> [--apply]   # the way back (dry without --apply)
 *   …                         npx tsx scripts/hide-goplus.ts --retombstone <journal.json>          # retry the PDP tombstones
 *
 * ⛔ THE IMPORT IS STOPPED FIRST, AND STAYS STOPPED UNTIL THE OWNER SAYS SO. It runs from the Mac's launchd agent
 * vn.eno.apartments-weekly (daily 06:00, ~/eno-apartments-job), which was unloaded on 2026-12-16 and its plist renamed
 * ~/Library/LaunchAgents/vn.eno.apartments-weekly.plist.disabled-2026-12-16. import-goplus.ts never revives a 'hidden' row
 * (it revives only its own 'expired'), but a running import would CREATE new rooms live. To resume: rename the plist back
 * and `launchctl bootstrap gui/$(id -u) <plist>`, then --rollback the journal if the hidden rooms should come back too.
 *
 * ⛔ WHY NOT src/lib/journaled-hide.ts: its SQL writes only ownerless or eno-run storefronts (IMPORTED_ROW), and GoPlus is an
 * OWNED partner account (contact@goplus.com.vn, handle "goplus"). The same discipline, scoped instead to the PINNED
 * (seller, owner) pair below — checked against the handle before anything is read:
 *   · each row's status and updatedAt are read just before the hide and journaled ON DISK before any row changes;
 *   · the hide is raw SQL conditional on both, so it does not bump updatedAt (Prisma's @updatedAt is client-side);
 *   · --rollback restores a row only while it is still exactly what the hide left (hidden, unverified, same updatedAt, no
 *     compliance decision since, still this storefront and owner, licence-cleared), with its journaled status and `verified`.
 *     `identityHold` is never touched (0 GoPlus rows held it on 2026-12-16; the journal records it anyway).
 *   · the 'licence:held' mark follows the repo rule both ways (CLAUDE.md, the licence check): this takedown files no report,
 *     so it clears the mark, and a restore that republishes clears it as import-goplus.ts's rollback does (0 GoPlus rows
 *     carried any verificationNotes on 2026-12-16).
 *
 * ⛔ THE HIDE ALSO UNVERIFIES, AS THE ADMIN CONSOLE'S "hide" DOES (api/admin/listings, the documented takedown idiom): a
 * hidden row that is still verified goes straight back on the public feed when its seller relists it (core/listings.ts,
 * "THE HOLD LEAK"), and GoPlus owns its account. Unverified, a relist only makes it active-but-not-public until an admin
 * verifies it. The dead-stock job keeps both kinds (core/dead-stock.ts: GoPlus rows go only when NOT hidden, and an
 * unverified row always stays), so nothing here is deleted later.
 *
 * ⛔ EVERY ROW A SELLER COULD PUT BACK = status IN ('active','sold','expired'), or 'hidden' while still verified: a sold row still renders a public page, and an
 * expired one (the importer's own 404) goes straight back to active through the seller's relist (core/listings.ts
 * setStatusCore accepts any status but 'removed'; a 'removed' row is a moderation tombstone and is never touched). All of
 * them become hidden + unverified; --rollback puts each back to its
 * own journaled status ('expired' stays 404). The dead-stock job keeps them all while hidden (it deleted expired GoPlus rows
 * after 7 days before this), so the way back stays whole.
 *
 * AFTER --apply each hidden PDP is tombstoned (en + vi; ENO_ISR_PG=1 on the box). /c/rentals refreshes its ISR copy within
 * 6 h (its list is fetched live in the browser), district pages within 24 h; then purge Cloudflare by tag
 * (eno-html, eno-public) on the eno.vn zone — never purge_everything.
 */
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { homedir } from 'node:os'
import { basename, join, resolve } from 'node:path'
import { PrismaClient } from '../src/generated/prisma/client'
import { PrismaPg } from '@prisma/adapter-pg'
import { tombstonePdps } from '../src/lib/pdp-tombstone'
import { GOPLUS_HANDLE } from '../src/lib/goplus-listing'
import { LICENCE_HELD_NOTE, licenceClearedSql } from '../src/lib/licence-stamp'
import { blocksPosting, normalizeEnforcementState } from '../src/lib/enforcement-machine'

/** The GoPlus partner storefront and the account that owns it (read 2026-12-16; handle "goplus"). */
const SELLER_ID = '1f82663d-0bf3-4da0-9adf-91b1ae6a82a8'
const OWNER_ID = '454aaeb5-1412-40d4-bfdc-5f22681955b7'
const KIND = 'hide-goplus'
const MIRROR_DIR = join(homedir(), 'eno-journals', 'goplus-hide')
const CHUNK = 500

type JournalRow = { id: string; priorStatus: string; priorVerified: boolean; priorIdentityHold: boolean; updatedAt: string; title: string }
type Journal = { kind: typeof KIND; createdAt: string; sellerId: string; ownerId: string; rows: JournalRow[] }

const APPLY = process.argv.includes('--apply')
const argAfter = (flag: string): string | null | undefined => {
  const at = process.argv.indexOf(flag)
  if (at < 0) return undefined
  const v = process.argv[at + 1]
  return v && !v.startsWith('--') ? v : null
}
const ROLLBACK = argAfter('--rollback')
const RETOMBSTONE = argAfter('--retombstone')
const JOURNAL_DIR = argAfter('--journal-dir')
if (ROLLBACK === null) { console.error('--rollback needs a journal path'); process.exit(1) }
if (RETOMBSTONE === null) { console.error('--retombstone needs a journal path'); process.exit(1) }
if (!ROLLBACK && !RETOMBSTONE && APPLY && !JOURNAL_DIR) {
  console.error('--apply needs --journal-dir <durable dir outside the repo> — the journal is the only way back'); process.exit(1)
}

const connectionString = process.env.DIRECT_URL || process.env.DATABASE_URL
if (!connectionString) { console.error('DIRECT_URL (or DATABASE_URL) is not set — source .env first'); process.exit(1) }
const WRITES = APPLY || !!RETOMBSTONE
const db = new PrismaClient({
  adapter: new PrismaPg({ connectionString, ...(WRITES ? {} : { options: '-c default_transaction_read_only=on' }) }),
  log: ['warn', 'error'],
})

/** The one predicate for "a seller could put it back": the snapshot reads it and the re-scan after --apply counts it. */
const HIDEABLE = `(l.status IN ('active','sold','expired') OR (l.status = 'hidden' AND l.verified))`
/** Still this storefront, still owned by the pinned account. Interpolated constants only (checked shapes above). */
const PINNED = `l."sellerId" = '${SELLER_ID}' AND s.id = l."sellerId" AND s."ownerId"::text = '${OWNER_ID}'`
const SNAPSHOT_SQL =
  `SELECT l.id, l.status, l.verified, l."identityHold", l."updatedAt"::text AS "updatedAt", left(l.title, 140) AS title ` +
  `FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" ` +
  `WHERE ${PINNED} AND ${HIDEABLE} ORDER BY l.id`
const J = `unnest($1::text[], $2::text[], $3::text[], $4::boolean[]) AS j(id, prior, upd, ver)`
const HIDE_SQL =
  `UPDATE "Listing" l SET status = 'hidden', verified = false, ` +
  `"verificationNotes" = CASE WHEN l."verificationNotes" = '${LICENCE_HELD_NOTE}' THEN NULL ELSE l."verificationNotes" END FROM "Seller" s, ${J} ` +
  `WHERE l.id = j.id AND ${PINNED} AND l.status = j.prior AND l."updatedAt"::text = j.upd RETURNING l.id`
/**
 * `$5` is the journal's createdAt, an ISO string ending in Z. compliance_audit."occurredAt" is `timestamp without time zone`
 * holding UTC (Prisma), and a `::timestamp` cast ignores the Z, so the two compare in UTC whatever the session's zone
 * (checked 2026-12-16; src/lib/journaled-hide.ts compares the same way).
 */
const RESTORABLE =
  `l.id = j.id AND ${PINNED} AND l.status = 'hidden' AND l.verified = false AND l."updatedAt"::text = j.upd AND ${licenceClearedSql('l.')} ` +
  `AND NOT EXISTS (SELECT 1 FROM compliance_audit a WHERE a."subjectType" = 'listing' AND a."subjectId" = l.id AND a."occurredAt" >= $5::timestamp)`
const RESTORABLE_SQL = `SELECT l.id FROM "Listing" l, "Seller" s, ${J} WHERE ${RESTORABLE}`
const RESTORE_SQL =
  `UPDATE "Listing" l SET status = j.prior, verified = j.ver, "verificationNotes" = CASE WHEN j.ver THEN NULL ELSE l."verificationNotes" END ` +
  `FROM "Seller" s, ${J} WHERE ${RESTORABLE} RETURNING l.id`

const chunks = <T>(xs: readonly T[]): T[][] => {
  const out: T[][] = []
  for (let i = 0; i < xs.length; i += CHUNK) out.push(xs.slice(i, i + CHUNK))
  return out
}
const cols = (rows: readonly JournalRow[]) =>
  [rows.map((r) => r.id), rows.map((r) => r.priorStatus), rows.map((r) => r.updatedAt), rows.map((r) => r.priorVerified)] as const

/** The handle "goplus" must still name the pinned storefront, owned by the pinned account — or nothing runs. */
async function checkStorefront(): Promise<void> {
  if (!/^[0-9a-f-]{36}$/.test(SELLER_ID) || !/^[0-9a-f-]{36}$/.test(OWNER_ID)) throw new Error('pinned ids malformed')
  const h = await db.handle.findUnique({ where: { handle: GOPLUS_HANDLE }, select: { sellerId: true } })
  const s = h?.sellerId ? await db.seller.findUnique({ where: { id: h.sellerId }, select: { id: true, ownerId: true, name: true } }) : null
  if (!s || s.id !== SELLER_ID || s.ownerId !== OWNER_ID) {
    throw new Error(`handle "${GOPLUS_HANDLE}" names ${s ? `${s.id} owned by ${s.ownerId}` : 'nothing'}, not the pinned ${SELLER_ID} / ${OWNER_ID} — refusing`)
  }
  console.log(`storefront: ${s.name} (${s.id}), handle "${GOPLUS_HANDLE}", owner ${s.ownerId}`)
}

function readJournal(path: string): Journal {
  const j = JSON.parse(readFileSync(path, 'utf8')) as Journal
  if (j.kind !== KIND || j.sellerId !== SELLER_ID || j.ownerId !== OWNER_ID || !Array.isArray(j.rows) || typeof j.createdAt !== 'string') {
    throw new Error(`${path} is not a ${KIND} journal for ${SELLER_ID}`)
  }
  return j
}

/** Tombstone `ids` (en + vi) and FAIL unless every page got its tags — a silent miss keeps a hidden room's page up for 30 days. */
async function tombstoneAll(ids: readonly string[]): Promise<void> {
  let tags = 0
  for (const part of chunks(ids)) {
    const msg = await tombstonePdps(db, part)
    const n = Number(/^(\d+) tags/.exec(msg)?.[1] ?? NaN)
    if (n !== part.length * 2) throw new Error(`tombstones incomplete (${msg}) for ${part.length} pages — re-run with --retombstone <journal>`)
    tags += n
  }
  console.log(`PDP tombstones: ${tags} tags (${ids.length} pages × en/vi)`)
}

async function leftToHide(): Promise<number> {
  const [{ n }] = await db.$queryRawUnsafe<{ n: number }[]>(`SELECT count(*)::int AS n FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE ${PINNED} AND ${HIDEABLE}`)
  return n
}

async function hide() {
  console.log(`${APPLY ? 'APPLY — WRITES TO THE DATABASE' : 'DRY RUN (read-only session)'} — every live GoPlus room\n`)
  await checkStorefront()
  const byStatus = await db.listing.groupBy({ by: ['status'], where: { sellerId: SELLER_ID }, _count: { _all: true } })
  console.log(`rows by status now: ${byStatus.map((b) => `${b.status} ${b._count._all}`).join(' · ')}`)
  const snap = await db.$queryRawUnsafe<{ id: string; status: string; verified: boolean; identityHold: boolean; updatedAt: string; title: string }[]>(SNAPSHOT_SQL)
  const rows: JournalRow[] = snap.map((r) => ({ id: r.id, priorStatus: r.status, priorVerified: r.verified, priorIdentityHold: r.identityHold, updatedAt: r.updatedAt, title: r.title }))
  console.log(`to hide: ${rows.length} (active ${rows.filter((r) => r.priorStatus === 'active').length} · sold ${rows.filter((r) => r.priorStatus === 'sold').length} · expired ${rows.filter((r) => r.priorStatus === 'expired').length} · verified ${rows.filter((r) => r.priorVerified).length} · identity-held ${rows.filter((r) => r.priorIdentityHold).length})`)
  if (!APPLY) {
    // The dry run's session is read-only, so the writes cannot run — but EXPLAIN plans them without executing (allowed in a
    // read-only transaction), which proves their SQL and parameter types against the real schema before an --apply needs them.
    const [{ t }] = await db.$queryRawUnsafe<{ t: string | null }[]>(`select to_regclass('public.next_cache_tag')::text as t`)
    console.log(`ISR tag table: ${t ?? 'MISSING — --apply would hide rows whose pages keep serving; do not run it here'}`)
    if (rows.length) {
      const one = cols(rows.slice(0, 1))
      await db.$queryRawUnsafe(`EXPLAIN ${HIDE_SQL}`, ...one)
      await db.$queryRawUnsafe(`EXPLAIN ${RESTORE_SQL}`, ...one, new Date().toISOString())
      console.log('write SQL: the hide and the restore both plan against the live schema (EXPLAIN, nothing executed)')
    }
    console.log(`\nDRY RUN — nothing written. --apply would hide ${rows.length} rows.`)
    return
  }
  if (!rows.length) { console.log('\nnothing to hide.'); return }

  const journal: Journal = { kind: KIND, createdAt: new Date().toISOString(), sellerId: SELLER_ID, ownerId: OWNER_ID, rows }
  const journalPath = join(resolve(JOURNAL_DIR!), `${KIND}-${journal.createdAt.replace(/[:.]/g, '-')}.json`)
  // ⛔ ON DISK BEFORE A SINGLE ROW CHANGES — a failed write throws here and nothing is hidden.
  mkdirSync(resolve(JOURNAL_DIR!), { recursive: true })
  writeFileSync(journalPath, JSON.stringify(journal, null, 2))
  console.log(`journal written: ${journalPath} (${rows.length} rows)`)
  console.log(`ROLLBACK: npx tsx scripts/hide-goplus.ts --rollback ${journalPath} --apply`)

  const hidden: string[] = []
  try {
    for (const part of chunks(rows)) hidden.push(...(await db.$queryRawUnsafe<{ id: string }[]>(HIDE_SQL, ...cols(part))).map((r) => r.id))
  } catch (e) {
    // A chunk failed after earlier ones were hidden: their pages still need their tombstones, or they serve for 30 days.
    console.error(`HIDE FAILED after ${hidden.length} rows: ${(e as Error).message}`)
    if (hidden.length) await tombstoneAll(hidden).catch((t) => console.error(`and their tombstones failed too (${(t as Error).message})`))
    console.error(`Retry the tombstones with: npx tsx scripts/hide-goplus.ts --retombstone ${journalPath} — then re-run --apply (a fresh journal).`)
    throw e
  }
  console.log(`HIDDEN ${hidden.length} of ${rows.length}.`)
  // ⛔ ORDER: nothing that can throw sits between the hide and its tombstones; the mirror copy comes after, non-fatally.
  await tombstoneAll(hidden)
  console.log(`journal sha256 ${createHash('sha256').update(readFileSync(journalPath)).digest('hex')}`)
  try {
    const mirror = join(MIRROR_DIR, basename(journalPath))
    if (resolve(mirror) !== resolve(journalPath)) { mkdirSync(MIRROR_DIR, { recursive: true }); copyFileSync(journalPath, mirror); console.log(`journal copy: ${mirror}`) }
  } catch (e) { console.warn(`⚠️ journal copy to ${MIRROR_DIR} failed (${(e as Error).message}) — copy ${journalPath} by hand`) }
  const left = await leftToHide()
  console.log(`re-scan: ${left} GoPlus row(s) a seller could still put back`)
  if (hidden.length !== rows.length || left !== 0) {
    console.error(`INCOMPLETE — ${rows.length - hidden.length} row(s) changed between the snapshot and the write. Re-run --apply (a fresh journal) until the re-scan reads 0.`)
    process.exitCode = 2
    return
  }
  console.log('NEXT: Cloudflare tag purge of eno-html,eno-public on the eno.vn zone (never purge_everything).')
}

async function rollback(path: string) {
  const j = readJournal(path)
  await checkStorefront()
  // A hold or suspension of GoPlus's account since the hide pulls its listings for a reason this journal knows nothing about.
  const owner = await db.profile.findUnique({ where: { id: OWNER_ID }, select: { enforcementState: true } })
  const state = normalizeEnforcementState(owner?.enforcementState)
  if (blocksPosting(state)) throw new Error(`the GoPlus account is ${state} — a rollback would republish its rooms; settle the account first`)
  const stamped = j.rows.filter((r) => typeof r.updatedAt === 'string' && r.updatedAt.length > 0 && typeof r.priorVerified === 'boolean')
  const restorable: string[] = []
  const restored: string[] = []
  for (const part of chunks(stamped)) {
    const args = [...cols(part), j.createdAt] as const
    restorable.push(...(await db.$queryRawUnsafe<{ id: string }[]>(RESTORABLE_SQL, ...args)).map((r) => r.id))
    if (APPLY) restored.push(...(await db.$queryRawUnsafe<{ id: string }[]>(RESTORE_SQL, ...args)).map((r) => r.id))
  }
  console.log(`journal ${path}: ${j.rows.length} rows hidden at ${j.createdAt}`)
  console.log(`  ${restorable.length} still exactly as the hide left them → restorable`)
  console.log(`  ${j.rows.length - restorable.length} changed since (or unstamped) → LEFT ALONE`)
  if (!APPLY) { console.log('\nDRY RUN — nothing written. Re-run with --apply to restore.'); return }
  console.log(`\nRESTORED ${restored.length} rows.`)
  await tombstoneAll(restored)
}

async function retombstone(path: string) {
  const j = readJournal(path)
  // EVERY journal id, whatever its status now: a tombstone only forces a re-render — right after a hide (the page must 404)
  // and after a rollback (the page must stop serving its cached 404).
  console.log(`journal ${path}: ${j.rows.length} rows → tombstoning every one`)
  await tombstoneAll(j.rows.map((r) => r.id))
}

;(ROLLBACK ? rollback(ROLLBACK) : RETOMBSTONE ? retombstone(RETOMBSTONE) : hide())
  .catch((e) => { console.error(e); process.exitCode = 1 })
  .finally(() => db.$disconnect())
