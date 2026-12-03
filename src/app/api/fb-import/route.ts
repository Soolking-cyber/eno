import { NextResponse } from 'next/server'
import { route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { facebookConnectionState } from '@/lib/auth/facebook-connect'
import { getVerifiedPhone } from '@/lib/admin'
import { logError } from '@/lib/log'
import type { ReportedItem } from '@/lib/fb-import/shared'
import { fbImportOn } from '@/lib/fb-import/available'
import { listingsFromFacebook } from '@/lib/fb-import/known'
import { LISTING_REMOVED } from '@/lib/listing-removed'

/** The folded "Already imported" list, not a page of its own: My listings has them all. */
const ALREADY_SHOWN = 50

export const dynamic = 'force-dynamic'

// My listings › Import from Facebook: the latest import, its drafts (only what isn't on eno.vn yet, new ones first), and what already is.
export const GET = route({ auth: 'userId' }, async ({ userId }) => {
  const on = await fbImportOn()
  const [job, olderDrafts, conn, seller, verifiedPhone, found] = await Promise.all([
    db.facebookImportJob.findFirst({ where: { profileId: userId }, orderBy: { createdAt: 'desc' }, select: { id: true, status: true, createdAt: true, items: { orderBy: { createdAt: 'asc' } } } }),
    // An import that found nothing must not hide what the seller already edited from the last one.
    db.facebookImportItem.findMany({ where: { status: 'draft', job: { profileId: userId } }, orderBy: { createdAt: 'desc' } }),
    facebookConnectionState(userId).catch((e: unknown) => { logError(e, { op: 'fb-import.state' }); return { connected: false } }),
    db.seller.findUnique({ where: { ownerId: userId }, select: { phone: true } }),
    getVerifiedPhone().catch(() => null),
    // A failed lookup costs the folded list, never the drafts.
    listingsFromFacebook(userId).catch((e: unknown) => { logError(e, { op: 'fb-import.known' }); return null }),
  ])
  const imported = found ?? []
  // ⛔ NEVER OFFER WHAT IS ALREADY HERE (owner, 2026-12-03): publishing such a draft would only point at the listing it already is. A published one keeps its row: it says the import had something.
  const known = new Set(imported.map((l) => l.fbItemId))
  const open = (i: { status: string; fbItemId: string }) => !((i.status === 'draft' || i.status === 'raw') && known.has(i.fbItemId))
  // Newest import's copy wins, then the newest of the older ones: one draft per Facebook listing.
  const seen = new Set((job?.items ?? []).map((i) => i.fbItemId))
  const older = olderDrafts.filter((d) => d.jobId !== job?.id && !seen.has(d.fbItemId) && !!seen.add(d.fbItemId)).filter(open)
  // Read for the first time in this import; the rest are drafts from before, kept with the seller's edits.
  const isNew = (i: { jobId: string; createdAt: Date }) => !!job && i.jobId === job.id && i.createdAt >= job.createdAt
  const items = job ? [...job.items.filter(open).sort((a, b) => Number(isNew(b)) - Number(isNew(a))), ...older] : []
  return NextResponse.json({
    on,
    connected: conn.connected,
    // Their own number, already on file: nothing to type at Publish.
    phone: seller?.phone || verifiedPhone || null,
    // Hidden and sold ones too: the owner's link says why it isn't live, with Edit. One eno took down is only in `known`.
    already: imported.filter((l) => l.status !== LISTING_REMOVED).slice(0, ALREADY_SHOWN).map(({ id, title, titleVi }) => ({ id, title, titleVi })),
    alreadyCount: imported.filter((l) => l.status !== LISTING_REMOVED).length,
    // null: not known this time, so the page claims nothing about it.
    known: found ? known.size : null,
    job: job && {
      id: job.id,
      status: job.status,
      createdAt: job.createdAt,
      items: items.map((i) => {
        const raw = i.raw as unknown as ReportedItem
        return { id: i.id, status: i.status, title: i.title ?? (i.titleVi != null ? null : raw.title), description: i.description ?? (i.descriptionVi != null ? null : raw.description ?? ''), titleVi: i.titleVi, descriptionVi: i.descriptionVi, fbTitle: raw.title, fresh: i.jobId === job.id, price: i.price, fbPrice: raw.currency === 'VND' && raw.priceAmount && i.price != null && Number(raw.priceAmount) !== i.price ? raw.priceAmount : null, district: i.district, city: i.city, categorySlug: i.categorySlug, subcategorySlug: i.subcategorySlug, listingType: i.listingType, condition: i.condition, attributes: i.attributes, reason: i.reason, listingId: i.listingId, photo: raw.photos?.[0] ?? null, photoCount: raw.photos?.length ?? 0 }
      }),
    },
  }, { headers: { 'Cache-Control': 'no-store' } })
})
