import { existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { LIVE_FOLDERS } from '@/lib/lang-pinned'
import { GUIDES, guideEntry } from './registry'
import { MERGE_FOLDERS, MERGED_GUIDES, followMerged, mergedGuideRedirects } from './merged'
import { planCarry } from '../../../scripts/carry-guides.mjs'

const ROOT = join(__dirname, '..', '..', '..')

describe('guides merged into an older page (owner, 2026-12-11)', () => {
  it('the folder list is LIVE_FOLDERS, lower-cased (a literal, because next.config.ts loads merged.ts)', () => {
    expect([...MERGE_FOLDERS].sort()).toEqual(LIVE_FOLDERS.map((f) => f.toLowerCase()).sort())
  })

  it('a merged guide has no registry line, no text and no translation left', () => {
    const i18n = readdirSync(join(ROOT, 'src/content/i18n'))
    for (const slug of Object.keys(MERGED_GUIDES)) {
      expect(guideEntry(slug), slug).toBeNull()
      expect(GUIDES.some((e) => e.pair === slug), `${slug} is still someone's twin`).toBe(false)
      expect(existsSync(join(ROOT, 'src/content/guides', `${slug}.json`)), slug).toBe(false)
      for (const lang of i18n) expect(existsSync(join(ROOT, 'src/content/i18n', lang, 'guides', `${slug}.json`)), `${lang}/${slug}`).toBe(false)
    }
  })

  it('every target is a page that exists: a live guide, or a page route of its own', () => {
    for (const [slug, m] of Object.entries(MERGED_GUIDES)) {
      const guide = m.into.match(/^\/(?:guides|huong-dan)\/([a-z0-9-]+)$/)
      if (guide) {
        const target = guideEntry(guide[1])
        expect(target, `${slug} → ${m.into}`).not.toBeNull()
        expect(target!.lang, `${slug} → ${m.into}: the same language`).toBe(m.lang)
      } else {
        expect(m.into, slug).toMatch(/^\/[a-z0-9-]+$/)
        expect(existsSync(join(ROOT, 'src/app/[lang]', m.into.slice(1), 'page.tsx')), `${slug} → ${m.into}`).toBe(true)
      }
      expect(Object.keys(MERGED_GUIDES), 'no chain: a target is never merged itself').not.toContain(m.into.split('/').pop())
    }
  })

  it('redirects: the English address and each language folder\'s copy, or the Vietnamese address, all permanent, to the plain target', () => {
    const r = mergedGuideRedirects()
    expect(r).toContainEqual({ source: '/guides/buy-iphone-in-vietnam', destination: '/best-place-to-buy-iphone-vietnam', permanent: true })
    expect(r).toContainEqual({ source: `/:folder(${MERGE_FOLDERS.join('|')})/guides/cheapest-phone-in-vietnam`, destination: '/budget-5g-phones-vietnam', permanent: true })
    expect(r).toContainEqual({ source: '/huong-dan/mua-iphone-chinh-hang-o-dau-uy-tin', destination: '/mua-iphone-o-dau-uy-tin', permanent: true })
    expect(r.some((x) => x.source.startsWith('/:folder') && x.source.endsWith('/mua-iphone-chinh-hang-o-dau-uy-tin')), 'a Vietnamese guide has no folder copies').toBe(false)
    const en = Object.values(MERGED_GUIDES).filter((m) => m.lang === 'en').length
    expect(r).toHaveLength(en * 2 + (Object.keys(MERGED_GUIDES).length - en))
  })

  it('a body link to a merged guide follows it to the target, in its own language only; others are untouched', () => {
    expect(followMerged('/guides/buy-iphone-in-vietnam')).toBe('/best-place-to-buy-iphone-vietnam')
    expect(followMerged('/guides/cheap-phones-in-vietnam#which-phone')).toBe('/phones-under-10-million-vietnam')
    expect(followMerged('/huong-dan/gia-iphone-o-viet-nam-co-re-khong')).toBe('/huong-dan/mua-iphone-o-viet-nam-co-re-hon-khong')
    expect(followMerged('/huong-dan/buy-iphone-in-vietnam'), 'the other language\'s address is not this guide').toBe('/huong-dan/buy-iphone-in-vietnam')
    expect(followMerged('/guides/cpo-iphone-meaning')).toBe('/guides/cpo-iphone-meaning')
    expect(followMerged('/guides/buy-iphone-in-vietnam-2')).toBe('/guides/buy-iphone-in-vietnam-2')
  })

  it('⛔ no JSON shares this module\'s name: next.config.ts loads `./src/lib/guides/merged`, and Node tries .json before .ts', () => {
    // A merged.json beside merged.ts made the config loader read the data instead of the code (gate review, 2026-12-11).
    expect(existsSync(join(ROOT, 'src/lib/guides/merged.json'))).toBe(false)
  })

  it('a survivor never keeps a twin that was merged away, even when Reach still names it', () => {
    const entries = [{ slug: 'mua-iphone-o-viet-nam-co-re-hon-khong', lang: 'vi', published: '2026-11-01', reviewed: '2026-11-01', reviewedDigest: 'd', pair: 'is-it-cheaper-to-buy-iphone-in-vietnam' }]
    const rows = [
      { slug: 'mua-iphone-o-viet-nam-co-re-hon-khong', lang: 'vi', status: 'published', pair: 'is-it-cheaper-to-buy-iphone-in-vietnam', doc: {} },
      { slug: 'is-it-cheaper-to-buy-iphone-in-vietnam', lang: 'en', status: 'approved', pair: 'mua-iphone-o-viet-nam-co-re-hon-khong', digest: 'x', approvedOn: '2026-12-11', doc: {} },
    ]
    const plan = planCarry(rows, entries, { today: '2026-12-11', mergedSlugs: new Set(Object.keys(MERGED_GUIDES)) })
    expect(plan.carry).toEqual([])
    expect(plan.entries.find((e: { slug: string }) => e.slug === 'mua-iphone-o-viet-nam-co-re-hon-khong')).not.toHaveProperty('pair')
  })

  it('the carry never brings one back, even when Reach approves it again; it says so instead of stopping', () => {
    const row = { slug: 'buy-iphone-in-vietnam', lang: 'en', status: 'approved', digest: 'x', approvedOn: '2026-12-11', doc: { slug: 'buy-iphone-in-vietnam' } }
    const plan = planCarry([row], [], { today: '2026-12-11', mergedSlugs: new Set(Object.keys(MERGED_GUIDES)) })
    expect(plan.carry).toEqual([])
    expect(plan.problems).toEqual([])
    expect(plan.merged).toEqual(['buy-iphone-in-vietnam'])
  })
})
