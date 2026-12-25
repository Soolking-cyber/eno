import { beforeEach, expect, it, vi } from 'vitest'

// Merging two brands: every write in one transaction (the database mocked).
const h = vi.hoisted(() => ({ outside: [] as string[], inside: [] as string[], orderBy: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => ({ id: 'a1', email: 'admin@example.com' }), getCurrentProfile: async () => null, getCurrentProfileId: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true }) }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: () => {} }))
vi.mock('@/lib/db', () => {
  const client = (log: string[]) => ({
    $queryRaw: async (s: TemplateStringsArray) => { log.push(/ORDER BY "id" FOR UPDATE$/.test(s.join('?')) ? 'lock' : 'read'); return [] },
    listing: { updateMany: async () => { log.push('listing.updateMany') }, count: async () => 3 },
    brand: {
      findMany: async (q: { orderBy: unknown[] }) => { h.orderBy = q.orderBy; return [] },
      findUnique: async ({ where }: { where: { id: string } }) => log.push('brand.findUnique') && ({ id: where.id, slug: where.id, normalized: where.id, aliases: '[]' }),
      update: async () => { log.push('brand.update') },
      delete: async () => { log.push('brand.delete') },
    },
  })
  return { db: { ...client(h.outside), $transaction: async (fn: (tx: unknown) => Promise<unknown>) => fn(client(h.inside)) } }
})

const { GET, POST } = await import('./route')

beforeEach(() => { h.outside.length = 0; h.inside.length = 0 })

it('locks both brands, then reads, moves, folds and deletes in one transaction', async () => {
  const res = await POST(new Request('https://eno.vn/api/admin/brands', { method: 'POST', body: JSON.stringify({ action: 'merge', sourceId: 'hawei', targetId: 'huawei' }) }))
  expect(res.status).toBe(200)
  expect(h.outside).toEqual([])
  expect(h.inside).toEqual(['lock', 'brand.findUnique', 'brand.findUnique', 'listing.updateMany', 'brand.update', 'brand.delete'])
})

it('lists the brands nobody has checked yet first', async () => {
  await GET(new Request('https://eno.vn/api/admin/brands'))
  expect(h.orderBy[0]).toEqual({ curatedAt: { sort: 'asc', nulls: 'first' } })
})
