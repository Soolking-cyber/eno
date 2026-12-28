import 'server-only'
import { randomUUID } from 'node:crypto'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { ACTIVE_JOB_STATUSES, FB_IMPORT_LEASE_MINUTES, FB_IMPORT_MAX_ATTEMPTS, FB_IMPORT_MAX_ITEMS, FB_IMPORT_QUEUE_HOURS, FB_IMPORT_RETENTION_DAYS, priceAfterFacebookChange, vndFromFacebook, type ReportedItem } from './shared'
import { areaFromFacebook } from './area'
import { listingsFromFacebook } from './known'
import { logError } from '@/lib/log'

export type NewJobOutcome = { ok: true; id: string } | { ok: false; reason: 'active' }

export async function createImportJob(profileId: string, fbName: string, pictureShas: string[]): Promise<NewJobOutcome> {
  // One at a time: a second import while one is still reading would read the same page twice. ⛔ NO DAILY CAP FOR NOW (owner, 2026-11-06: "we will put
  // guardrails once everything works remove it for now"): it was 2 a day and counted failed tries, so testing ran out of imports.
  const since = new Date(Date.now() - 24 * 3600_000)
  const recent = await db.facebookImportJob.findMany({ where: { profileId, createdAt: { gte: since } }, select: { status: true } })
  if (recent.some((j) => (ACTIVE_JOB_STATUSES as readonly string[]).includes(j.status))) return { ok: false, reason: 'active' }
  const job = await db.facebookImportJob.create({ data: { profileId, fbName: fbName.slice(0, 200), pictureShas }, select: { id: true } })
  return { ok: true, id: job.id }
}

/** `known`: the Facebook ids already on eno.vn, so the worker doesn't open their pages again. */
export type ClaimedJob = { jobId: string; leaseId: string; name: string; pictureShas: string[]; maxItems: number; known: string[] }

/**
 * The oldest job, for one worker. ⛔ A LEASE THAT RUNS OUT RE-QUEUES ITS JOB WITH A NEW lease id, so a computer waking from sleep can't report into a job it lost (report() fences on the
 * lease). After FB_IMPORT_MAX_ATTEMPTS it fails rather than looping.
 */
export async function claimImportJob(now = new Date()): Promise<ClaimedJob | null> {
  // Out of attempts with listings already read: those are the seller's, so they go on to sorting.
  await db.facebookImportJob.updateMany({ where: { status: 'reading', leaseUntil: { lt: now }, attempts: { gte: FB_IMPORT_MAX_ATTEMPTS }, items: { some: {} } }, data: { status: 'sorting', leaseId: null, leaseUntil: null } })
  await db.facebookImportJob.updateMany({ where: { status: 'reading', leaseUntil: { lt: now }, attempts: { gte: FB_IMPORT_MAX_ATTEMPTS } }, data: { status: 'failed', leaseId: null, leaseUntil: null } })
  await db.facebookImportJob.updateMany({ where: { status: 'reading', leaseUntil: { lt: now } }, data: { status: 'queued', leaseId: null, leaseUntil: null } })
  const leaseId = randomUUID()
  const until = new Date(now.getTime() + FB_IMPORT_LEASE_MINUTES * 60_000)
  const rows = await db.$queryRaw<{ id: string; profileId: string; fbName: string; pictureShas: string[] }[]>(Prisma.sql`
    UPDATE "FacebookImportJob" SET status = 'reading', "leaseId" = ${leaseId}, "leaseUntil" = ${until}, attempts = attempts + 1, "updatedAt" = ${now}
    WHERE id = (SELECT id FROM "FacebookImportJob" WHERE status = 'queued' ORDER BY "createdAt" ASC FOR UPDATE SKIP LOCKED LIMIT 1)
    RETURNING id, "profileId", "fbName", "pictureShas"`)
  const r = rows[0]
  if (!r) return null
  // Only a saving: the job is already leased, and addReportedItems drops them whatever the worker read.
  const known = await listingsFromFacebook(r.profileId).catch((e: unknown) => { logError(e, { op: 'fb-import.known' }); return [] })
  return { jobId: r.id, leaseId, name: r.fbName, pictureShas: r.pictureShas, maxItems: FB_IMPORT_MAX_ITEMS, known: known.map((k) => k.fbItemId) }
}

/** Only the worker holding the current lease, on a job still being read. Extends the lease: a long list is progress. */
async function fence(jobId: string, leaseId: string, now: Date): Promise<boolean> {
  const r = await db.facebookImportJob.updateMany({
    where: { id: jobId, leaseId, status: 'reading', leaseUntil: { gte: now } },
    data: { leaseUntil: new Date(now.getTime() + FB_IMPORT_LEASE_MINUTES * 60_000) },
  })
  return r.count === 1
}

/**
 * Replay-safe: the same item twice is one row. Refuses past the cap across every batch.
 * ⛔ ONLY WHAT IS NEW BECOMES A DRAFT (owner, 2026-12-03): a listing already on eno.vn is left out, and one still waiting as a draft is that draft, moved into this import with the seller's
 * edits (its photo links refreshed: Facebook's expire). Importing again used to put a fresh copy over the edited one.
 */
export async function addReportedItems(jobId: string, leaseId: string, items: ReportedItem[], now = new Date()): Promise<boolean> {
  if (!(await fence(jobId, leaseId, now))) return false
  const job = await db.facebookImportJob.findUnique({ where: { id: jobId }, select: { profileId: true, items: { select: { fbItemId: true } } } })
  if (!job) return false
  const room = Math.max(0, FB_IMPORT_MAX_ITEMS - job.items.length)
  const left = new Set([...job.items.map((i) => i.fbItemId), ...(await listingsFromFacebook(job.profileId)).map((k) => k.fbItemId)])
  const wanted = items.filter((i) => !left.has(i.fbItemId)).slice(0, room)
  if (!wanted.length) return true
  const waiting = new Map<string, WaitingDraft>()
  for (const d of await db.facebookImportItem.findMany({
    // Being published counts: a copy made now would hide the edited draft if that publish fails. keepDraft leaves it alone.
    where: { status: { in: ['draft', 'publishing'] }, jobId: { not: jobId }, job: { profileId: job.profileId }, fbItemId: { in: wanted.map((i) => i.fbItemId) } },
    orderBy: { createdAt: 'desc' },
    select: { id: true, fbItemId: true, raw: true, price: true, reason: true },
  })) if (!waiting.has(d.fbItemId)) waiting.set(d.fbItemId, d)
  for (const i of wanted) { const d = waiting.get(i.fbItemId); if (d) await keepDraft(jobId, d, i) }
  const fresh = wanted.filter((i) => !waiting.has(i.fbItemId))
  if (fresh.length) await db.facebookImportItem.createMany({
    data: fresh.map((i) => ({ jobId, fbItemId: i.fbItemId, raw: i as unknown as Prisma.InputJsonValue, price: vndFromFacebook(i.priceAmount, i.currency), ...areaFromFacebook(i.location) })),
    skipDuplicates: true,
  })
  return true
}

type WaitingDraft = { id: string; fbItemId: string; raw: unknown; price: number | null; reason: string | null }

/** ⛔ STILL A DRAFT, in every WHERE: the seller can publish it or ✕ it while the import runs, and then it is left alone. Only what Facebook owns is written; the words stay the seller's. */
async function keepDraft(jobId: string, draft: WaitingDraft, item: ReportedItem): Promise<void> {
  const data = { jobId, raw: item as unknown as Prisma.InputJsonValue, ...(draft.reason === 'photos_expired' ? { reason: null } : {}) }
  const price = priceAfterFacebookChange(draft.price, draft.raw as ReportedItem, item)
  try {
    // ⛔ THE PRICE WITH THE ROW IT CAME FROM, in one write, and only over the price that was read: one the seller typed a moment ago is theirs.
    if (price !== draft.price && (await db.facebookImportItem.updateMany({ where: { id: draft.id, status: 'draft', price: draft.price }, data: { ...data, price } })).count) return
    await db.facebookImportItem.updateMany({ where: { id: draft.id, status: 'draft' }, data })
  } catch (e) {
    // This import already holds that listing (an older copy of it, moved by an overlapping report): nothing to keep, and no reason to fail the others.
    if ((e as { code?: string }).code !== 'P2002') throw e
  }
}

export type JobEnd = 'finished' | 'not_found' | 'unavailable' | 'error'
const NEXT_STATUS: Record<JobEnd, string> = { finished: 'sorting', not_found: 'not_found', unavailable: 'unavailable', error: 'failed' }

export async function endImportJob(jobId: string, leaseId: string, end: JobEnd, now = new Date()): Promise<boolean> {
  if (!(await fence(jobId, leaseId, now))) return false
  // Stopped part way: what was already read is the seller's, not lost with the job.
  const partial = (end === 'error' || end === 'unavailable') && (await db.facebookImportItem.count({ where: { jobId } })) > 0
  await db.facebookImportJob.update({ where: { id: jobId }, data: { status: partial ? 'sorting' : NEXT_STATUS[end], leaseId: null, leaseUntil: null } })
  return true
}

/** The cron's housekeeping: a queue nobody read says so; old imports leave. A published listing lives on: only the import's own rows go. */
export async function sweepImportJobs(now = new Date()): Promise<{ timedOut: number; deleted: number; unstuck: number }> {
  // One that already holds listings (re-queued after a lost lease) is not that: it is read on, or goes to sorting below.
  const timedOut = await db.facebookImportJob.updateMany({ where: { status: 'queued', createdAt: { lt: new Date(now.getTime() - FB_IMPORT_QUEUE_HOURS * 3600_000) }, items: { none: {} } }, data: { status: 'unavailable' } })
  // A worker that went away leaves its lease unclaimed, and only a claim recovers it: the seller shouldn't read "Reading…" for a week.
  const gone = new Date(now.getTime() - FB_IMPORT_QUEUE_HOURS * 3600_000)
  await db.facebookImportJob.updateMany({ where: { status: { in: ['reading', 'queued'] }, updatedAt: { lt: gone }, items: { some: {} } }, data: { status: 'sorting', leaseId: null, leaseUntil: null } })
  const lost = await db.facebookImportJob.updateMany({ where: { status: 'reading', leaseUntil: { lt: gone } }, data: { status: 'unavailable', leaseId: null, leaseUntil: null } })
  const deleted = await db.facebookImportJob.deleteMany({ where: { createdAt: { lt: new Date(now.getTime() - FB_IMPORT_RETENTION_DAYS * 86400_000) } } })
  // A publish killed half way: back to draft. publish.ts re-checks externalId before posting again.
  const unstuck = await db.facebookImportItem.updateMany({ where: { status: 'publishing', publishingSince: { lt: new Date(now.getTime() - 10 * 60_000) } }, data: { status: 'draft', publishingSince: null } })
  return { timedOut: timedOut.count + lost.count, deleted: deleted.count, unstuck: unstuck.count }
}
