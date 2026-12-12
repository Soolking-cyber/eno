import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ calls: [] as { parts: string[]; opts: { revalidate?: number } }[], count: vi.fn(async () => 0) }))
vi.mock('next/cache', () => ({
  unstable_cache: (fn: () => Promise<unknown>, parts: string[], opts: { revalidate?: number }) => { h.calls.push({ parts, opts }); return fn },
}))
vi.mock('@/lib/db', () => ({ db: { listing: { count: h.count, aggregate: async () => ({ _min: { price: null } }) } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/province-match', () => ({ provinceWhere: () => ({}) }))
vi.mock('@/lib/saved-search-where', () => ({ buildListingWhere: async () => ({}) }))

const { stockCacheKey, probeStockCached, STOCK_CACHE_SECONDS } = await import('./rental-journey-stock')
const { confirmedBudget } = await import('./rental-journey')

beforeEach(() => { h.calls.length = 0; h.count.mockClear() })

describe('rental journey stock cache', () => {
  it('one key per normalized state: same pick, same key; nearby order and duplicates do not matter', () => {
    const a = stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_500_000 }, ['d3', 'binh-thanh', 'd3'])
    expect(a).toBe(stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_500_000 }, ['binh-thanh', 'd3']))
    expect(a).not.toBe(stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_600_000 }, ['binh-thanh', 'd3']))
    expect(a).not.toBe(stockCacheKey({ district: 'd1', kind: 'br2', budget: 9_500_000 }, ['binh-thanh', 'd3']))
    expect(stockCacheKey({ district: 'd1', kind: null, budget: null }, null)).not.toBe(stockCacheKey({ district: 'd1', kind: null, budget: null }, []))
    expect(stockCacheKey({ district: null, kind: null, budget: null }, null)).toBe(stockCacheKey({ district: null, kind: null, budget: null }, null))
  })
  it('free-form budgets are bounded: the budget is a 100,000 step (confirmedBudget), and an out-of-range or off-step one is never probed', async () => {
    expect(confirmedBudget(12_049_999)).toBe(12_000_000)
    expect(confirmedBudget(12_050_000)).toBe(12_100_000)
    expect(confirmedBudget(900_000)).toBeNull()
    expect(confirmedBudget(500_000_001)).toBeNull()
    await expect(probeStockCached({ district: 'd1', kind: 'br1', budget: 900_000 }, null)).rejects.toThrow()
    await expect(probeStockCached({ district: 'd1', kind: 'br1', budget: 12_034_567 }, null)).rejects.toThrow() // not a step the UI produces
    expect(h.calls).toHaveLength(0)
    await probeStockCached({ district: 'atlantis', kind: 'br1', budget: 12_000_000 }, null)
    expect(h.calls).toHaveLength(1)
  })
  it('caches for about a minute under that key, and runs the probe through the callback', async () => {
    await probeStockCached({ district: 'atlantis', kind: 'br1', budget: null }, null) // unknown district: no query, still a probe
    expect(h.calls).toHaveLength(1)
    expect(h.calls[0].opts.revalidate).toBe(STOCK_CACHE_SECONDS)
    expect(STOCK_CACHE_SECONDS).toBe(60)
    expect(h.calls[0].parts[1]).toBe(stockCacheKey({ district: 'atlantis', kind: 'br1', budget: null }, null))
  })
  it('the rent-check page skips the probe for crawlers with the repo bot detection (source check)', () => {
    const src = readFileSync(join(__dirname, '../app/[lang]/hcmc-rent-check/page.tsx'), 'utf8')
    expect(src).toContain("import { isBotRequest } from '@/lib/bot-ua'")
    expect(src).toMatch(/!isBotRequest\(\{ headers: await headers\(\) \}\) \? await probeStockCached/)
  })
})
