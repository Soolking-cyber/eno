import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * The dead-stock lane's batched photo sweep (src/lib/core/dead-stock-media.ts, owner 2026-12-02). Pinned: the reference read,
 * EXECUTED in PGlite — every column that can name an object, whatever the query string, never a longer name — and the run:
 * what a live row names is dropped, a refreshed row is left, a failure removes nothing more.
 */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ due: [] as Row[][], held: [] as string[], refreshed: [] as string[], adsHeld: [] as string[], removed: [] as { bucket: string; paths: string[] }[], deleted: [] as string[], removeError: null as string | null, refFails: false, sql: [] as string[] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('@/lib/listing-image', () => ({ STORAGE_HOST: 'https://sb.eno.vn' }))
vi.mock('@/lib/core/storage-purge', () => ({ isStillReferenced: async (u: string) => h.adsHeld.some((p) => u.endsWith(p)) }))
vi.mock('@/lib/supabase-admin', () => ({
  LISTINGS_BUCKET: 'listings', LISTING_VIDEOS_BUCKET: 'listing-videos',
  getSupabaseAdmin: () => ({ storage: { from: (bucket: string) => ({ remove: async (paths: string[]) => {
    if (h.removeError) return { error: { message: h.removeError } }
    h.removed.push({ bucket, paths }); return { error: null }
  } }) } }),
}))
vi.mock('@/lib/db', () => {
  let claimed: Row[] = []
  return { db: {
    $queryRaw: async (strings: TemplateStringsArray, ...values: unknown[]) => {
      const text = strings.join('?') + values.map((v) => (v as { sql?: string })?.sql ?? '').join(' ')
      h.sql.push(text)
      if (/skip locked/.test(text)) { claimed = h.due.shift() ?? []; return claimed }
      if (/with refs/.test(text)) { if (h.refFails) throw new Error('db down'); return h.held.map((k) => ({ k })) }
      const ids = values.find((v): v is string[] => Array.isArray(v))!
      return claimed.filter((t) => ids.includes(t.id) && !h.refreshed.includes(t.id))
    },
    storageTombstone: {
      deleteMany: async ({ where }: { where: { id: { in: string[] } } }) => { h.deleted.push(...where.id.in); return { count: where.id.in.length } },
      count: async () => 0,
    },
  } }
})
const { referencedKeysSql, sweepDeadStockMedia } = await import('./dead-stock-media')
const row = (id: string, path: string, bucket = 'listings') => ({ id, bucket, path })

type Pg = { exec: (sql: string) => Promise<unknown>; query: (sql: string, params?: unknown[]) => Promise<{ rows: Row[] }> }
const pglite = await (async (): Promise<{ PGlite: { create: () => Promise<Pg> } } | null> => {
  const specifier = '@electric-sql/pglite'
  try { return (await import(/* @vite-ignore */ specifier)) as { PGlite: { create: () => Promise<Pg> } } } catch { return null }
})()

describe.skipIf(!pglite)('referencedKeysSql — EXECUTED in PGlite', () => {
  it('finds a key in every column that can name it, and only there', async () => {
    const pg = await pglite!.PGlite.create()
    const U = 'https://sb.eno.vn/storage/v1/object/public/'
    await pg.exec(`create table "Listing" (images text, video text); create table "Seller" ("avatarUrl" text, "bannerUrl" text, "bannerMobileUrl" text); create table "Profile" ("avatarUrl" text);`)
    await pg.query(`insert into "Listing" values ($1, $2), (null, null)`, [JSON.stringify([`${U}listings/a/photo.webp`, `${U}listings/q.webp?v=2`, `${U}listings/longer.webp.bak`, 'https://cdn.partner.vn/x.jpg']), `${U}listing-videos/v.mp4#t=1`])
    await pg.query(`insert into "Seller" values ($1, $2, $3)`, [`${U}listings/avatar.webp`, `${U}listings/banner.webp`, `${U}listings/banner-m.webp`])
    await pg.query(`insert into "Profile" values ($1)`, [`${U}listings/me.webp`])
    const held = ['listings/a/photo.webp', 'listings/q.webp', 'listing-videos/v.mp4', 'listings/avatar.webp', 'listings/banner.webp', 'listings/banner-m.webp', 'listings/me.webp']
    const free = ['listings/longer.webp', 'listings/photo.webp', 'listing-videos/a/photo.webp', 'listings/gone.webp']
    const q = referencedKeysSql([...held, ...free])
    expect((await pg.query(q.text, q.values)).rows.map((r) => r.k).sort()).toEqual([...held].sort())
  }, 60_000)
})

describe('sweepDeadStockMedia', () => {
  beforeEach(() => { Object.assign(h, { due: [], held: [], refreshed: [], adsHeld: [], removed: [], deleted: [], removeError: null, refFails: false, sql: [] }) })

  it('removes what nothing names, in one call per bucket; drops what a live row names; keeps an ad\'s picture', async () => {
    h.due = [[row('1', 'a.webp'), row('2', 'b.webp'), row('3', 'v.mp4', 'listing-videos'), row('4', 'ads/x.webp'), row('5', 'ads/y.webp')]]
    h.held = ['listings/b.webp']
    h.adsHeld = ['ads/x.webp']
    expect(await sweepDeadStockMedia()).toMatchObject({ removed: 3, dropped: 2, failed: 0 })
    expect(h.removed).toEqual([{ bucket: 'listings', paths: ['a.webp', 'ads/y.webp'] }, { bucket: 'listing-videos', paths: ['v.mp4'] }])
    expect(h.deleted.sort()).toEqual(['1', '2', '3', '4', '5'])
  })

  it('⛔ a row a writer refreshed after the claim is left alone', async () => {
    h.due = [[row('1', 'a.webp'), row('2', 'again.webp')]]
    h.refreshed = ['2']
    await sweepDeadStockMedia()
    expect(h.removed).toEqual([{ bucket: 'listings', paths: ['a.webp'] }])
    expect(h.deleted).toEqual(['1'])
  })

  it('⛔ a failed reference read removes nothing and ends the run; a failed removal keeps the rows', async () => {
    h.due = [[row('1', 'a.webp')], [row('2', 'b.webp')]]
    h.refFails = true
    expect(await sweepDeadStockMedia()).toMatchObject({ removed: 0, failed: 1 })
    expect([h.removed, h.deleted, h.due.length]).toEqual([[], [], 1])
    h.refFails = false; h.removeError = 'storage down'; h.due = [[row('1', 'a.webp')]]
    expect(await sweepDeadStockMedia()).toMatchObject({ removed: 0, failed: 1 })
    expect(h.deleted).toEqual([])
  })

  it('claims only due dead_stock rows of the two listing buckets, and stops at its time', async () => {
    await sweepDeadStockMedia()
    expect(h.sql[0]).toMatch(/d\.reason = 'dead_stock' and d\.bucket = any\(/)
    expect(h.sql[0]).toMatch(/for update skip locked/)
    h.sql = []; h.due = [[row('1', 'a.webp')]]
    await sweepDeadStockMedia(new Date(), { budgetMs: -1 })
    expect(h.sql).toEqual([])
  })
})
