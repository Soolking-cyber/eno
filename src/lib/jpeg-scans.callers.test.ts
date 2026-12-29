/**
 * Every function that gives sharp a picture from outside, with a photo it takes and the same photo with 300 scans more.
 * sharp decodes both, so only the check tells them apart. Elsewhere: /api/upload, /api/v1/media, bulk and dispute evidence
 * (core/media.sniff.test.ts), /api/ai/classify and visual-search (api/ai/photo-bytes.test.ts), the Facebook import
 * (fb-import/sort-run.test.ts).
 */
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { NextRequest } from 'next/server'
import sharp from 'sharp'
import { jpegWithScans } from '@/test/jpeg-with-scans'

const h = vi.hoisted(() => ({ asked: [] as unknown[], file: Buffer.alloc(0) as Buffer }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => 'staff@example.test', getCurrentProfile: async () => null, getCurrentProfileId: async () => null }))
vi.mock('@/lib/admin-reports', () => ({ reportContext: async () => ({ reporterById: new Map(), convoByReportId: new Map() }) }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, remaining: 1 }), kv: {} }))
vi.mock('@/lib/ai/claude-first', () => ({ asJudge: (ai: unknown) => ai, asSecondReader: (ai: unknown) => ai }))
vi.mock('@/lib/gemini', () => ({
  GEMINI_MODEL: 'm', GEMINI_MODEL_FALLBACK: 'm2',
  getGemini: () => ({ models: { generateContent: async (q: unknown) => { h.asked.push(q); return { text: '{"outcome":"dismiss"}' } } } }),
}))
vi.mock('@/lib/supabase-admin', () => ({
  EVIDENCE_BUCKET: 'evidence', LISTINGS_BUCKET: 'listings', LISTING_VIDEOS_BUCKET: 'listing-videos',
  getSupabaseAdmin: () => ({ storage: { from: () => ({ download: async () => ({ data: new Blob([new Uint8Array(h.file)]), error: null }) }) } }),
}))
vi.mock('@/lib/db', () => ({
  db: {
    report: {
      findUnique: async () => ({ id: 'r1', reason: 'scam', detail: null, createdAt: new Date(), appealImages: '[]' }),
      count: async () => 0, update: async () => ({}),
    },
    disputeMessage: { findMany: async () => [{ senderRole: 'reporter', body: 'x', images: '["disputes/r1/1.webp"]', createdAt: new Date() }] },
  },
}))

const { moderateListing } = await import('./ai-moderation')
const { photoForCheck: listingPhoto } = await import('./listing-photo-check')
const { photoForCheck: teacherPhoto } = await import('./teachers/photo-check')
const { measureImage } = await import('./import-photo-check')
const { markWindowOf } = await import('./import-photo-mark')
const { makeImageHost } = await import('./host-product-image')
const { normalizeKycImage } = await import('./kyc/image')
const { normalizeVisaImage } = await import('./visa/image-normalization')
const { prepareBackground } = await import('./classroom/backgrounds-upload')
const { readImportFile } = await import('./teachers/import-file')
const { POST: aiReview } = await import('../app/api/admin/ai-review/route')

const shownToTheModel = () => JSON.stringify(h.asked).includes('inlineData')
/** Each: whether the picture got through. */
const CALLERS: Record<string, (photo: Buffer) => Promise<boolean>> = {
  'ai-moderation': async (b) => { await moderateListing({ title: 't', description: 'd', imageUrls: [], imageBuffers: [b] }); return shownToTheModel() },
  'admin/ai-review': async (b) => {
    h.file = b
    const res = await aiReview(new NextRequest('https://eno.vn/api/admin/ai-review', { method: 'POST', body: '{"reportId":"r1"}' }), { params: Promise.resolve({}) } as never)
    expect(res.status).toBe(200)
    return shownToTheModel()
  },
  'listing-photo-check': (b) => listingPhoto(sharp, b).then(() => true, () => false),
  'teachers/photo-check': (b) => teacherPhoto(b).then(() => true, () => false),
  'import-photo-check': async (b) => (await measureImage(b)) !== null,
  'import-photo-mark': async (b) => (await markWindowOf(b, 1600)) !== null,
  'host-product-image': async (b) => {
    const storage = { upload: async () => ({ error: null }) }
    return (await makeImageHost({ storage, storageUrl: 'https://sb.test', bucket: 'listings', mark: 'none' }).fromBuffer(b, 'k')) !== null
  },
  'kyc/image': (b) => normalizeKycImage(b, 'document').then(() => true, (e: Error) => { expect([e.name, e.message]).toEqual(['KycImageError', 'image_decode_failed']); return false }),
  'visa/image-normalization': (b) => normalizeVisaImage(b, 'supporting').then(() => true, (e: Error) => { expect(e.message).toBe('image_decode_failed'); return false }),
  'classroom/backgrounds-upload': (b) => prepareBackground(b).then(() => true, () => false),
  'teachers/import-file': async (b) => (await readImportFile(b)) !== 'import_type',
}

describe('a JPEG with more scans than a photo has', () => {
  let photo: Buffer
  beforeAll(async () => {
    photo = await sharp({ create: { width: 1600, height: 1200, channels: 3, background: '#c87828' } }).jpeg().toBuffer()
  })
  beforeEach(() => { h.asked.length = 0 })
  it.each(Object.keys(CALLERS))('%s takes the photo and refuses that one', async (name) => {
    expect(await CALLERS[name](photo)).toBe(true)
    h.asked.length = 0
    expect(await CALLERS[name](jpegWithScans(photo, 300))).toBe(false)
  }, 30_000)

  it('every file that decodes with sharp asks, but for those whose pictures are the site\'s own', () => {
    const OWN = [
      'app/api/brands/[slug]/logo/route.ts', // an icon of the package simple-icons
      'lib/partner-avatar.ts', // scripts of the staff alone
      'lib/image-hash.ts', // the PNG media.ts has just made
      'lib/listing-photo-verdict.ts', 'lib/teachers/photo-verdict.ts', // through photoForCheck
      'lib/sharp-lazy.ts',
    ]
    const src = join(import.meta.dirname, '..')
    const files = (readdirSync(src, { recursive: true }) as string[]).filter((f) => /\.tsx?$/.test(f) && !/\.test\.|^test\/|^generated\//.test(f))
    const users = files.filter((f) => /from 'sharp'|import\('sharp'\)|getSharp\(/.test(readFileSync(join(src, f), 'utf8').replace(/^\s*(\/\/|\*).*$/gm, '')))
    expect(users.length).toBeGreaterThan(15)
    expect(users.filter((f) => !OWN.includes(f) && !readFileSync(join(src, f), 'utf8').includes('hasTooManyScans('))).toEqual([])
  })
})
