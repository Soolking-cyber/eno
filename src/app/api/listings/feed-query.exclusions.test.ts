import { describe, expect, it, vi } from 'vitest'

/**
 * `-word` in q (Netlify AXIS, 2026-12-10): out of the text before anything reads it, and one structural AND element
 * that leaves those rows out — not part of `pgTextFilter`, so the semantic path (which drops the text filter) keeps it.
 */
vi.mock('@/lib/db', () => ({
  db: {
    listing: { groupBy: vi.fn(async () => []), findFirst: vi.fn(async () => ({ id: 'x' })) },
    category: { findUnique: vi.fn(async () => null) },
  },
}))
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: any) => w,
  marketplaceListingScope: async () => ({}),
  teacherExclusion: async () => null,
}))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (r: any) => r }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: any) => l }))

import { buildFeedFilters } from './feed-query'
import { exclusionPredicate, textPredicate } from '@/lib/search-match'
import { fold } from '@/lib/fold'

const build = (q: string, extra = '') => buildFeedFilters(new URLSearchParams(`q=${encodeURIComponent(q)}${extra}`))
const has = (andFilters: unknown[], clause: unknown) => andFilters.some((f) => JSON.stringify(f) === JSON.stringify(clause))

describe('buildFeedFilters — exclusions', () => {
  it('"iPhone 15 Pro 128GB used -Max" searches the words and leaves out every row holding "max"', async () => {
    const a = await build('iPhone 15 Pro 128GB used -Max')
    const b = await build('iPhone 15 Pro 128GB used')
    expect(a.q).toBe('iPhone 15 Pro 128GB')
    expect(a.pgTextFilter).toEqual(b.pgTextFilter)
    expect(has(a.andFilters, exclusionPredicate(['max']))).toBe(true)
    // The text filter never asks for "max" at all (the bug: every row had to contain "-max").
    expect(JSON.stringify(a.pgTextFilter)).not.toContain('max')
    // Exactly one more element than the same search without the exclusion.
    expect(a.andFilters).toHaveLength(b.andFilters.length + 1)
  })

  it('the exclusion is not the text filter: dropping pgTextFilter (the semantic path) keeps it', async () => {
    const f = await build('sofa -leather')
    expect(f.pgTextFilter).not.toBeNull()
    expect(has(f.andFilters.filter((c) => c !== f.pgTextFilter), exclusionPredicate(['leather']))).toBe(true)
  })

  it('a query of exclusions only browses everything but them; a district stays a district', async () => {
    const only = await build('-max')
    expect(only.q).toBeUndefined()
    expect(only.pgTextFilter).toBeNull()
    expect(has(only.andFilters, exclusionPredicate(['max']))).toBe(true)
    const d = await build('căn hộ quận 7 -studio')
    expect(d.inferredDistrict).toBe('d7')
    expect(d.q).toBe('căn hộ')
    expect(has(d.andFilters, exclusionPredicate(['studio']))).toBe(true)
  })

  it('a query without an exclusion builds exactly what it built before: the public scope and its text filter, nothing else', async () => {
    const f = await build('t-shirt -')
    expect(f.q).toBe('t-shirt -')
    expect(f.andFilters).toEqual([{ verified: true }, { status: 'active' }, textPredicate(fold('t-shirt -'))])
  })
})
