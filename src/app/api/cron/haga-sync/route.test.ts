import { beforeEach, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ purged: [] as unknown[][], touch: 2, fails: false }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true }), kv: null }))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/edition-scope', () => ({ deskSellerIds: async () => [] }))
vi.mock('@/lib/compliance/seller-publish-gate', () => ({ sellerPublishDecision: async () => ({}) }))
vi.mock('@/lib/listing-photo-queue', () => ({ enqueuePhotoChecks: async () => {} }))
vi.mock('@/lib/import-photo-check', () => ({ HOST_EDGE: 1, imageVerdict: () => null, measureImage: async () => null }))
vi.mock('@/lib/host-product-image', () => ({ makeImageHost: () => null }))
vi.mock('@/lib/supabase-admin', () => ({ LISTINGS_BUCKET: 'b', getSupabaseAdmin: () => ({ storage: { from: () => null } }) }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (...a: unknown[]) => { h.purged.push(a) } }))
vi.mock('@/lib/haga-sync', () => ({
  HAGA_PHOTO_FLOOR: {},
  runHagaSync: async (deps: { revalidate: (ids: string[]) => void }) => { for (let i = 1; i <= h.touch; i++) deps.revalidate([`l${i}`]); if (h.fails) throw new Error('connection lost'); return { status: 200, body: { ok: true } } },
}))

const { GET } = await import('./route')

const call = () => GET(new Request('https://eno.vn/api/cron/haga-sync', { headers: { authorization: 'Bearer cron-secret' } }))
const CATEGORIES = ['/c/[category]', 'layout']
beforeEach(() => { process.env.CRON_SECRET = 'cron-secret'; h.purged = []; h.touch = 2; h.fails = false })

it('changed devices refresh their pages, home and search, and at the end every category page once — by the layout tag, the one they carry', async () => {
  expect((await call()).status).toBe(200)
  expect(h.purged).toEqual([['/listings/l1'], ['/'], ['/search'], ['/listings/l2'], ['/'], ['/search'], CATEGORIES])
})
it('a run that fails after its changes still refreshes them; one that changed nothing refreshes nothing', async () => {
  h.fails = true
  expect((await call()).status).toBe(500)
  expect(h.purged.filter((x) => x[0] === '/c/[category]')).toEqual([CATEGORIES])
  h.purged = []; h.touch = 0; h.fails = false
  await call()
  expect(h.purged).toEqual([])
})
