import { NextResponse } from 'next/server'
import { route } from '@/lib/api/handler'
import { sellerPublishDecision } from '@/lib/compliance/seller-publish-gate'
import { db } from '@/lib/db'
import { deskSellerIds } from '@/lib/edition-scope'
import { HAGA_UA, type HagaFetch } from '@/lib/haga-read'
import { HAGA_PHOTO_FLOOR, runHagaSync, type HagaSyncDb } from '@/lib/haga-sync'
import { makeImageHost } from '@/lib/host-product-image'
import { HOST_EDGE, imageVerdict, measureImage } from '@/lib/import-photo-check'
import { enqueuePhotoChecks } from '@/lib/listing-photo-queue'
import { kv } from '@/lib/ratelimit'
import { revalidatePublicPath } from '@/lib/revalidate-lang'
import { LISTINGS_BUCKET, getSupabaseAdmin } from '@/lib/supabase-admin'

/**
 * A response body, at most `max` bytes: a bigger one is refused, never buffered whole (a page is ~180 KB, a photo < 2 MB).
 */
async function capped(res: Response, max: number): Promise<Buffer> {
  if (Number(res.headers.get('content-length') ?? 0) > max) {
    await res.body?.cancel()
    throw new Error(`response over ${max} bytes`)
  }
  if (!res.body) return Buffer.alloc(0)
  const reader = res.body.getReader()
  const parts: Uint8Array[] = []
  let size = 0
  for (;;) {
    const { done, value } = await reader.read()
    if (done) break
    size += value.byteLength
    if (size > max) {
      await reader.cancel()
      throw new Error(`response over ${max} bytes`)
    }
    parts.push(value)
  }
  return Buffer.concat(parts)
}
const PAGE_MAX = 4 * 1024 * 1024
const PHOTO_MAX = 20 * 1024 * 1024

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 900

/**
 * NIGHTLY: HAGA SMARTECH's catalogue onto /hagasmartech — new devices created, prices moved, sold devices marked sold, the
 * repair tables kept current (owner, 2026-12-17: "make it a daily fetch for products prices sold new etc"). The rules, the
 * caps and the floors are in src/lib/haga-sync.ts; the reading in src/lib/haga-read.ts.
 *
 * ⚠️ CALLED ON 127.0.0.1 WITH A Host HEADER, NOT THROUGH CLOUDFLARE (which cuts at 100 s): install-cron-timers.sh `haga-sync`,
 * 19:40 UTC = 02:40 ICT, eno-cron.sh's 900 s curl; the night's own budget stops its optional reads at 9 minutes.
 * `?dryRun=1` reads HAGA and answers the plan — nothing written, nothing uploaded (how it is read: src/lib/api/dry-run.ts).
 * Answers 200 `{ ok, totals, …, journal }` — the journal is every write with what it replaced (the unit keeps each answer
 * under /var/lib/eno/cron-journals); 502 when the night could not trust its read (nothing written), 500 when a write failed
 * or the identity gate refused what was due.
 */
export const GET = route({ auth: 'cron', dryRun: true }, async ({ dryRun }) => {
  // ⛔ NO REDIRECT IS FOLLOWED: a 3xx answers as itself (no page; never evidence of a sale, haga-sync.ts goneVerdict), so a
  // request never leaves HAGA's site (haga-sync.ts hagaUrl builds every URL from HAGA's own origin).
  const get: HagaFetch = async (url, init) => {
    const res = await fetch(url, {
      method: init?.method ?? 'GET',
      headers: { 'user-agent': HAGA_UA, ...(init?.body ? { 'content-type': 'application/x-www-form-urlencoded' } : {}) },
      body: init?.body,
      redirect: 'manual',
      signal: AbortSignal.timeout(30_000),
    })
    if (res.status !== 200) {
      await res.body?.cancel()
      return { status: res.status, text: '', url: res.url }
    }
    return { status: res.status, text: (await capped(res, PAGE_MAX)).toString('utf8'), url: res.url }
  }
  const getBytes = async (url: string) => {
    const res = await fetch(encodeURI(url), { headers: { 'user-agent': HAGA_UA }, redirect: 'manual', signal: AbortSignal.timeout(30_000) })
    if (!res.ok) {
      await res.body?.cancel()
      return null
    }
    return capped(res, PHOTO_MAX)
  }
  // Built only for an applied night: a dry run uploads nothing (and needs no storage key).
  const storageUrl = process.env.NEXT_PUBLIC_SUPABASE_URL ?? ''
  const host = dryRun ? null : makeImageHost({ storage: getSupabaseAdmin().storage.from(LISTINGS_BUCKET), storageUrl, bucket: LISTINGS_BUCKET, edge: HOST_EDGE, quality: 82, mark: 'overlay' })

  let touched = false
  const run = runHagaSync({
    db: db as unknown as HagaSyncDb,
    get,
    getBytes,
    sleep: (ms) => new Promise<void>((resolve) => setTimeout(resolve, ms)),
    now: () => Date.now(),
    kv,
    publishDecision: (ownerId) => sellerPublishDecision({ ownerId }),
    desk: () => deskSellerIds(),
    photoVerdict: async (body) => imageVerdict(await measureImage(body), HAGA_PHOTO_FLOOR),
    upload: async (body, slug) => (host ? host.fromBuffer(body, slug) : null),
    queuePhotos: (ids) => enqueuePhotoChecks(db, ids),
    // The write is not the ship: a listing page is ISR for thirty days (partner-stock's lesson). Home, search and the category
    // pages' first paint are ISR too.
    revalidate: (ids) => {
      for (const id of new Set(ids)) revalidatePublicPath(`/listings/${id}`)
      revalidatePublicPath('/')
      revalidatePublicPath('/search')
      touched = true
    },
    log: (line) => console.log(`[haga-sync] ${line}`),
  }, { apply: !dryRun })
  // Once, when the run ends — by an error too: the pattern covers every category page. 'layout', as purge-request.ts has it: the
  // page file sits in a route group, so the 'page' tag of this path names no page.
  const r = await run.finally(() => { if (touched) revalidatePublicPath('/c/[category]', 'layout') })
  return NextResponse.json(r.body, { status: r.status })
})
