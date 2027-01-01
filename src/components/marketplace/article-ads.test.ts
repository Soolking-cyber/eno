import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { articleAdSections } from './seo-article'
import { hubBlocks } from './library-guide'

const ids = (n: number) => Array.from({ length: n }, (_, i) => String(i))
const at = (n: number) => [...articleAdSections(ids(n))].map(Number)

describe('articleAdSections (owner 2027-01-01: "double the amount of ads everywhere")', () => {
  it('a typical guide has twice the two it had', () => {
    expect(at(6)).toEqual([1, 2, 3, 4])
  })
  it('⛔ never more than the six the Quy chế states, never after the first or last section, never two together', () => {
    for (let n = 3; n <= 30; n++) {
      const a = at(n)
      expect(a.length, `n=${n}`).toBeLessThanOrEqual(6)
      expect(new Set(a).size).toBe(a.length)
      expect(a[0], `n=${n}`).toBe(1)
      expect(a[a.length - 1], `n=${n}`).toBeLessThan(n - 1)
      // At least what it had before (after the second, fifth and eighth section).
      expect(a.length, `n=${n}`).toBeGreaterThanOrEqual([1, 4, 7].filter((i) => i < n - 1).length)
    }
  })
  it('⛔ a page that states fewer keeps to it (a vehicle hub four, the guides list four with its own two)', () => {
    for (let n = 3; n <= 30; n++) for (const max of [2, 4]) expect(articleAdSections(ids(n), max).size, `n=${n}`).toBeLessThanOrEqual(max)
    const src = (f: string) => readFileSync(`src/components/marketplace/${f}`, 'utf8')
    expect(src('seo-article.tsx')).toContain('content.sections.map((s) => s.id), content.adsMax)')
    expect(src('seo-article.tsx')).toContain('!content.railAfter && !content.listing && <AdSenseSlot kind="side"') // the side ad is an article's only
    expect(src('vehicle-hub.tsx')).toContain('adsMax: 4,')
    expect(src('library-guide.tsx')).toContain('adsMax: 4 - HUB_ADS,')
  })
  it('short articles: none for one section, one for two', () => {
    expect(at(0)).toEqual([])
    expect(at(1)).toEqual([])
    expect(at(2)).toEqual([1])
  })
})

describe('hubBlocks — the guides list', () => {
  it('cuts after each ten, twice at most, and keeps every guide in order', () => {
    for (const n of [1, 10, 11, 20, 21, 95]) {
      const blocks = hubBlocks(ids(n))
      expect(blocks.flat()).toEqual(ids(n))
      expect(blocks.length, `n=${n}`).toBe(Math.min(3, Math.ceil(n / 10)))
      expect(blocks.every((b) => b.length > 0)).toBe(true)
    }
  })
})

describe('the sign-in reminder is for articles (owner 2027-01-01: "people who read the articles")', () => {
  const src = (f: string) => readFileSync(`src/components/marketplace/${f}`, 'utf8')
  it('SeoArticle marks its root, except on the guides list and the vehicle hubs', () => {
    expect(src('seo-article.tsx')).toContain("data-article={content.listing ? undefined : ''}")
    expect(src('library-guide.tsx').match(/listing: true/g)).toHaveLength(1)
    expect(src('vehicle-hub.tsx')).toContain('listing: true')
  })
})
