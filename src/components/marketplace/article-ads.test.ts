import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { articleAdSections } from './seo-article'
import { hubBlocks } from './library-guide'

const ids = (n: number) => Array.from({ length: n }, (_, i) => String(i))
/** `n` sections of `len` characters. */
const sections = (n: number, len = 800) => ids(n).map((id) => ({ id, body: 'x'.repeat(len) }))
const at = (n: number, len?: number) => [...articleAdSections(sections(n, len))].map(Number)

describe('articleAdSections (the rule itself: src/lib/ad-spacing.test.ts)', () => {
  it('short sections: two of them stand between two ads; long ones: one', () => {
    expect(at(8)).toEqual([1, 3, 5])
    expect(at(8, 2000)).toEqual([1, 2, 3, 4, 5, 6])
  })
  it('⛔ never more than the six the Quy chế states', () => {
    for (let n = 0; n <= 30; n++) expect(at(n, 3000).length, `n=${n}`).toBeLessThanOrEqual(6)
  })
  it('⛔ a page that states fewer keeps to it (a vehicle hub four, the guides list four with its own two)', () => {
    for (let n = 3; n <= 30; n++) for (const max of [2, 4]) expect(articleAdSections(sections(n, 3000), max).size, `n=${n}`).toBeLessThanOrEqual(max)
    const src = (f: string) => readFileSync(`src/components/marketplace/${f}`, 'utf8')
    expect(src('seo-article.tsx')).toContain('articleAdSections(content.sections, content.adsMax)')
    expect(src('seo-article.tsx')).toContain('!content.railAfter && !content.listing && <AdSenseSlot kind="side"') // the side ad is an article's only
    expect(src('vehicle-hub.tsx')).toContain('adsMax: 4,')
    expect(src('library-guide.tsx')).toContain('adsMax: 4 - HUB_ADS,')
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
