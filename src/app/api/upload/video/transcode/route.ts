import { NextResponse } from 'next/server'
import { after } from 'next/server'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { createWriteStream } from 'node:fs'
import { mkdtemp, rm, stat } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { kv } from '@/lib/ratelimit'
import { ApiError, route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { getSupabaseAdmin, LISTING_VIDEOS_BUCKET } from '@/lib/supabase-admin'
import { VIDEO_PATH_RE, VIDEO_MAX_BYTES } from '@/lib/core/media'
import { TRANSCODE_PLAN, transcodeToMp4 } from '@/lib/core/video-transcode'
import { logError } from '@/lib/log'
import { recordVideoOwner, videoOwner } from '@/lib/core/video-owner'
import { createSharedSlots } from '@/lib/job-semaphore'
import { isVideoUploadKind, type VideoUploadKind } from '@/lib/video-length'

export const runtime = 'nodejs'
export const maxDuration = 300 // Vercel Pro ceiling, from the Vercel days — nothing enforces it on the box; the encode's own wall does (TRANSCODE_PLAN)

// Third step of the video upload (self-hosted transcode). After the raw clip is verified in the
// bucket (/complete), this downloads it server-side, re-encodes to a lean, universally-playable
// H.264 MP4 (fixes HEVC-plays-black; cuts egress), uploads the result, deletes the raw, and
// exposes the compressed URL.
//
// SUBMIT-THEN-POLL (GCP migration, 2026-07-19): the synchronous form ran to ~210s, which any
// ~100s proxy budget (Cloudflare's orange cloud at cutover) would sever mid-flight. POST
// CLAIMS the job (kv NX lease), runs the encode via after() — the Cloud Run service keeps
// CPU allocated post-response, and Vercel honors maxDuration — and returns 202
// {status:'running'}; the client polls GET ?path= until done/failed. If the claim write
// itself errors it falls back to the old synchronous form, and the client handles both shapes.
//
// Fail policy (computed server-side into the job's final state): for an H.264 source, a failure
// FALLS OPEN to the raw clip (already compatible — never block a publish on an ffmpeg hiccup).
// For an HEVC source it FAILS CLOSED — the raw clip plays black on most Android buyers, so we
// surface a retry instead. The `hevc` flag is the client's fourcc probe. A teacher's intro video
// FAILS CLOSED on any failure, whatever its codec — never published raw (gate review, 2026-10-18):
// the raw may be the over-long clip the encode exists to refuse (`too_long`), and its own length
// cannot be trusted to say — ffmpeg reads a WebKit recording's header as 7,158,338 s for 60 s
// (src/lib/core/video-transcode.ts) — so the teacher is asked to try again instead. An intro
// video never runs synchronously (below). ⛔ No slot queue (gate rounds 2–5
// found a new edge in each, every round — see TRANSCODE_PLAN): an account's share is this route's
// strict 30/h, each encode's wall, and nice.
//
// KINDS (owner, 2026-10-18 — a teacher's intro video up to five minutes): the body's `kind` picks
// what the encode keeps (src/lib/core/video-transcode.ts TRANSCODE_PLAN) — a listing's clip is cut
// at 62 s as before; an intro video at 330 s, on four threads at nice 10. The client names
// the kind, and that is enough: the cut never held a listing to a minute — a listing save takes
// any canonical listing-videos URL (src/lib/core/listings.ts parseVideoField → media.ts
// isCanonicalVideoUrl: a minted name is all it asks), and the sign route mints a raw upload's name
// the same way, so a client that skips this route keeps a raw clip of any length today. A caller
// naming 'teacher_intro' gains only a longer encode of the same ≤50 MB file — under this route's
// strict 60/h, on four threads at nice 10 (TRANSCODE_PLAN).

type JobState =
  | { state: 'running'; startedAt: number; token?: string }
  | { state: 'done'; url: string; fallback?: boolean }
  | { state: 'failed'; reason?: 'too_long' }

// ⛔ AT MOST THREE LISTING CLIPS (TWO OF ONE ACCOUNT) AND TWO INTRO VIDEOS AT ONCE ON THIS SERVER (2026-12-27): each takes several cores the pages are
// served from. NOT the slot queue the header warns about: nothing waits here and nothing is written. A full server answers 503
// `retry` BEFORE the job is claimed, so no "busy" can stick to an upload, and the client asks again. The slot is held until the
// encode ends (after()), whatever its outcome.
const slots = createSharedSlots(3, 2)
/** Intro videos wait for each other only: one may take nine minutes, longer than a seller's upload keeps asking. */
const introSlots = createSharedSlots(2, 1)

const jobKey = (path: string) => `xc:${path}`
// > the encode wall + a download/upload margin; a crashed job frees in ≤6 min (a listing's clip) or 11.5 min (an intro
// video's — inside the client's 12-minute wait, so its poll gets a definite 404 rather than giving up first).
const claimTtlS = (kind: VideoUploadKind) => TRANSCODE_PLAN[kind].wallMs / 1000 + 150
const DONE_TTL_S = 7200

// `persist` (async mode only) durably records the final state BEFORE the raw source is
// deleted: if the state write fails or the container dies right after the delete, a
// re-submit would re-fetch an already-deleted path and the seller's clip would be lost
// with no usable replacement (external review, 2026-07-19). Raw kept on persist failure —
// the GC cron sweeps it later; a resubmit then simply re-encodes.
async function runTranscode(path: string, hevc: boolean, persist?: (s: JobState) => Promise<boolean>, owner?: string | null, kind: VideoUploadKind = 'listing'): Promise<JobState> {
  const admin = getSupabaseAdmin()
  const rawUrl = admin.storage.from(LISTING_VIDEOS_BUCKET).getPublicUrl(path).data.publicUrl

  // H.264 falls open to the raw playable clip; HEVC fails closed, and so does an intro video, always (see header comment).
  const fallback = (): JobState => (hevc || kind === 'teacher_intro' ? { state: 'failed' } : { state: 'done', url: rawUrl, fallback: true })

  // STREAM the raw object to a temp file (never the whole ≤50MB clip on the heap — an
  // arrayBuffer() would double-copy it and risk OOM alongside the ffmpeg child).
  const dir = await mkdtemp(join(tmpdir(), 'xin-'))
  const inPath = join(dir, 'in')
  try {
    const res = await fetch(rawUrl, { signal: AbortSignal.timeout(120_000) }) // the job holds a slot: it may not hang
    if (!res.ok || !res.body) return fallback()
    await pipeline(Readable.fromWeb(res.body as import('stream/web').ReadableStream), createWriteStream(inPath))
    const { size } = await stat(inPath)
    if (size === 0 || size > VIDEO_MAX_BYTES) return fallback()

    const out = await transcodeToMp4(inPath, kind)
    if (out === 'too_long') return { state: 'failed', reason: 'too_long' }
    if (!out) return fallback()

    const newPath = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}.mp4`
    const { error: upErr } = await admin.storage
      .from(LISTING_VIDEOS_BUCKET)
      .upload(newPath, out, { contentType: 'video/mp4', upsert: false, cacheControl: '31536000' })
    if (upErr) { console.error('[transcode] upload', upErr.message); return fallback() }
    // The output inherits the raw upload's owner — only when the raw upload was the caller's (src/lib/core/video-owner.ts).
    if (owner) await recordVideoOwner(newPath, owner)

    const done: JobState = { state: 'done', url: admin.storage.from(LISTING_VIDEOS_BUCKET).getPublicUrl(newPath).data.publicUrl }
    // State durability BEFORE the destructive step (see persist doc above). Sync mode
    // (no persist) responds in the same request, so deletion can proceed directly.
    const recorded = persist ? await persist(done) : true
    if (recorded) {
      // Compressed clip is live — evict the raw source (best-effort; the GC cron is the backstop).
      // ⚠️ CHECK THE RETURNED `error`, DO NOT `.catch()` IT. supabase-js does not reject on an API
      // failure: StorageFileApi.handleOperation catches internally and returns `{ data: null, error }`
      // unless `shouldThrowOnError` is set (verified in
      // node_modules/@supabase/storage-js/dist/index.mjs). So a `.catch()` here is DEAD CODE for the
      // realistic failure — a permissions or bucket error — and an earlier version of this line had
      // exactly that, which is worse than the bare swallow it replaced because it looks handled.
      const { error: rmErr } = await admin.storage.from(LISTING_VIDEOS_BUCKET).remove([path])
      if (rmErr) logError(rmErr, { op: 'transcode.evictRawSource', bucket: LISTING_VIDEOS_BUCKET })
    }
    return done
  } catch (e) {
    console.error('[transcode] job', e)
    return fallback()
  } finally {
    await rm(dir, { recursive: true, force: true }).catch((e) => logError(e, { op: 'transcode.rm' }))
  }
}

const respond = (job: JobState) =>
  job.state === 'running'
    ? NextResponse.json({ status: 'running' }, { status: 202 })
    : job.state === 'failed'
      ? job.reason === 'too_long'
        ? NextResponse.json({ error: 'video_too_long' }, { status: 422 })
        : NextResponse.json({ error: 'transcode_failed' }, { status: 422 })
      : NextResponse.json({ url: job.url, ...(job.fallback ? { fallback: true } : {}) })

// ⚠️ WS6 MIGRATION (POST) — auth AND the rate limit are both wrapper options: the old preamble ran in
// exactly route()'s order (auth → limit → body), and `profileId` was used for NOTHING but the limiter
// key, which route() keys identically. `auth: 'userId'` is the same getCurrentProfileId() it called.
// `strict: true` is carried over verbatim — see the fail-closed reasoning below, which is the whole
// reason this bucket exists.
//
// ⚠️ NO `body:` SCHEMA — `req.json().catch(() => ({}))` means a missing/malformed body succeeds into
// the `bad_path` 400, and a schema would answer a different code there.
//
// ⚠️ THE try/catch STAYS, so every throw still answers `transcode_failed` 500 rather than
// `internal_error` — this handler is byte-identical on every branch. It also means a thrown ApiError
// would be rewritten to `transcode_failed`: keep returning responses explicitly here (the GET below
// has no catch and therefore CAN use ApiError).
export const POST = route(
  {
    auth: 'userId',
    // ⚠️ strict: FAIL CLOSED. This is the most expensive request in the app — up to 50MB of billed
    // egress plus ~210s of full-CPU Cloud Run per call (an intro video's: up to 540 s on four
    // threads). Video is optional on a listing and the wizard already tolerates a transcode
    // failure, so failing closed costs an optional attachment during a limiter outage rather than
    // an unbounded compute bill.
    rateLimit: { bucket: 'upload-video-transcode', limit: 60, window: '1 h', strict: true },
  },
  async ({ req, userId }) => {
    try {
      const body = (await req.json().catch(() => ({}))) as { path?: unknown; hevc?: unknown; kind?: unknown }
      const path = String(body.path || '')
      const hevc = body.hevc === true
      const kind: VideoUploadKind = isVideoUploadKind(body.kind) ? body.kind : 'listing'
      if (!VIDEO_PATH_RE.test(path)) return NextResponse.json({ error: 'bad_path' }, { status: 400 })

      const admin = getSupabaseAdmin()
      const rawUrl = admin.storage.from(LISTING_VIDEOS_BUCKET).getPublicUrl(path).data.publicUrl

      // OWNERSHIP GATE. The client supplies `path`, and the job DELETES it after transcoding.
      // A listing's video URL is public, so a malicious caller could pass another listing's path
      // and destroy its clip. Refuse any path already referenced by a listing: a legitimate raw
      // upload is transcoded BEFORE its listing is created, so it's referenced by nothing (count
      // 0); a live video is referenced (count > 0) and must never be touched here. Fresh
      // unreferenced paths aren't discoverable (the URL isn't exposed until a listing exists +
      // the name carries 6 random chars), so this both blocks the delete and the arbitrary fetch.
      const referenced = await db.listing.count({ where: { video: rawUrl } })
      if (referenced > 0) return NextResponse.json({ error: 'already_in_use' }, { status: 409 })
      // Whose output this will be: the caller's only if the raw upload is (never claimable by knowing a path).
      const owner = (await videoOwner(path)) === userId ? userId : null
      // ⛔ ONLY THE UPLOADER MAY TRANSCODE — AND SO DELETE — A RAW UPLOAD (security review 2026-10-22, item 32d). The job
      // deletes the raw source when it succeeds, and the referenced-by-a-listing check above only protects LIVE videos: a
      // fresh, unreferenced upload of someone else's could be transcoded away by anyone who learned its path. Every raw
      // upload's uploader is recorded by the sign route (the only way to get an upload URL), so a real caller always passes;
      // an expired record reads as "not yours" by design (video-owner.ts) — the upload is re-done, never adopted.
      if (!owner) return NextResponse.json({ error: 'forbidden' }, { status: 403 })

      // A job that runs or is done answers without a slot of its own: a second tap must not be told "busy".
      const before = await kv.get<string | JobState>(jobKey(path)).catch(() => null)
      const standing = typeof before === 'string' ? (JSON.parse(before) as JobState) : before
      if (standing && (standing.state !== 'failed' || standing.reason)) return respond(standing)
      const release = (kind === 'teacher_intro' ? introSlots : slots).take(userId)
      if (!release) return NextResponse.json({ error: 'retry' }, { status: 503 })
      let handedOver = false // to after(), which then owns the release
      try {
        // Claim the job. NX means a double-submit (retry, double-tap) attaches to the running
        // job instead of racing a second encode against the same source. The token FENCES the
        // worker: if the lease somehow expires mid-job and a successor claims, the stale worker
        // sees a token mismatch and neither writes state nor deletes the raw (external review).
        const token = `${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
        const claim: JobState = { state: 'running', startedAt: Date.now(), token }
        let won: unknown
        try {
          won = await kv.set(jobKey(path), JSON.stringify(claim), { nx: true, ex: claimTtlS(kind) })
        } catch (e) {
          // A kv outage must not lose the old fail-open behavior — run synchronously instead. (Rare by construction: the strict
          // limiter above reads the same Postgres store and refuses the request when it is down.) Never an intro video: its
          // encode runs minutes, past any proxy's patience (Cloudflare's ~100 s) — the client is told to try again.
          console.error('[transcode] claim', e)
          if (kind === 'teacher_intro') return NextResponse.json({ error: 'retry' }, { status: 503 })
          return respond(await runTranscode(path, hevc, undefined, owner, kind))
        }
        if (won !== 'OK') {
          const existing = await kv.get<string | JobState>(jobKey(path))
          const known = typeof existing === 'string' ? (JSON.parse(existing) as JobState) : existing
          // A failed encode is no lasting answer: this try takes its place (a video that is too long stays too long).
          // One retry at a time: a second one must not delete the claim the first has just made.
          if (known?.state === 'failed' && !known.reason) {
            if ((await kv.set(`${jobKey(path)}:retry`, '1', { nx: true, ex: 15 })) !== 'OK') return NextResponse.json({ error: 'retry' }, { status: 503 })
            await kv.del(jobKey(path))
            won = await kv.set(jobKey(path), JSON.stringify(claim), { nx: true, ex: claimTtlS(kind) })
          } else if (known) return respond(known)
          // Claim raced its own expiry, or another retry — extremely narrow; ask the client to retry.
          if (won !== 'OK') return NextResponse.json({ error: 'retry' }, { status: 503 })
        }

        after(async () => {
          const persist = async (s: JobState) => {
            try {
              // Fence: only the claim holder may write. (GET→SET is a narrow window, but the
              // hazard it guards — a lease lost DURING a job under a TTL 150 s past its wall — needs
              // minutes-scale drift, so best-effort fencing is proportionate here.)
              const cur = await kv.get<string | JobState>(jobKey(path))
              const curJob = cur == null ? null : typeof cur === 'string' ? (JSON.parse(cur) as JobState) : cur
              if (curJob && curJob.state === 'running' && curJob.token !== token) return false
              await kv.set(jobKey(path), JSON.stringify(s), { ex: DONE_TTL_S })
              return true
            } catch (e) { console.error('[transcode] state write', e); return false }
          }
          try {
            const final = await runTranscode(path, hevc, persist, owner, kind)
            // Success already persisted pre-delete (idempotent re-write); this records the
            // failure/fallback outcomes, which have no destructive step to order against.
            await persist(final)
          } finally { release() }
        })
        handedOver = true
        return respond(claim)
      } finally { if (!handedOver) release() }
    } catch (e) {
      console.error('[POST /api/upload/video/transcode]', e)
      return NextResponse.json({ error: 'transcode_failed' }, { status: 500 })
    }
  },
)

// Poll a submitted job. Same auth as POST; 'unknown' (404) covers an expired/never-claimed
// key — the claim TTL outlives any legitimate poll window, so the client treats it as failed.
//
// ⚠️ WS6 MIGRATION (GET) — same shape as POST: auth then limit, in the wrapper's order, with the
// profileId used only as the limiter key. NOT `strict` — polling is cheap and read-only, and the
// original was fail-open; only the POST above pays for an encode.
//
// ⚠️ ONE BRANCH IS NOT BYTE-IDENTICAL, and this GET is the only handler in the file without a
// try/catch: a malformed stored value makes `JSON.parse` throw, which used to be Next's default 500
// and is now `{"error":"internal_error"}` 500. Accepted — a structured code, and never the exception
// text. The kv read itself keeps its own `.catch(() => null)`, so a KV outage still answers 404
// `unknown` exactly as before.
export const GET = route(
  { auth: 'userId', rateLimit: { bucket: 'upload-video-transcode-poll', limit: 600, window: '1 h' } },
  // A full poll window is ≤110 requests for a listing's clip (3 s × 330 s) and ≤144 for an intro video's (5 s × 720 s); 600/h
  // covers several clips per hour.
  async ({ req, userId }) => {
    const path = new URL(req.url).searchParams.get('path') || ''
    if (!VIDEO_PATH_RE.test(path)) throw new ApiError('bad_path', 400)
    // The uploader's own job, as the POST above.
    if ((await videoOwner(path)) !== userId) throw new ApiError('unknown', 404)
    const raw = await kv.get<string | JobState>(jobKey(path)).catch(() => null)
    if (!raw) throw new ApiError('unknown', 404)
    const job = typeof raw === 'string' ? (JSON.parse(raw) as JobState) : raw
    return job.state === 'running'
      ? { status: 'running' }
      : job.state === 'failed'
        ? { status: 'failed', ...(job.reason ? { reason: job.reason } : {}) }
        : { status: 'done', url: job.url, ...(job.fallback ? { fallback: true } : {}) }
  },
)
