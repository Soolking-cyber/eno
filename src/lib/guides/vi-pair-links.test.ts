import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { FIXED_LANG } from '@/lib/lang-pinned'
import { parseInline, type InlineToken } from '@/lib/teach-guides/inline'
import { GUIDES, guideEntry } from './registry'
import { viPairHref } from './vi-pair-links'

describe('viPairHref: a Vietnamese guide links the Vietnamese pair of an English page', () => {
  it('an English root page with a pair goes to the pair; its #section is dropped', () => {
    expect(viPairHref('/motorbike-rental-ho-chi-minh-city', 'thuê xe máy ở TP.HCM', '.')).toBe('/thue-xe-may-tphcm')
    expect(viPairHref('/car-rental-ho-chi-minh-city#prices', 'thuê ô tô', ', và')).toBe('/thue-xe-tu-lai-tphcm')
    expect(viPairHref('/esim-vietnam-guide', 'SIM và eSIM', ' cho người mới đến.')).toBe('/esim-viettel-vinaphone-mobifone')
  })

  it('a link the text marks as English stays: "tiếng Anh" in its words, or a bracket right after it that says so', () => {
    expect(viPairHref('/motorbike-rental-ho-chi-minh-city', 'hướng dẫn thuê xe máy bằng tiếng Anh', '.')).toBe('/motorbike-rental-ho-chi-minh-city')
    expect(viPairHref('/esim-vietnam-guide', 'SIM và eSIM ở Việt Nam', ' (tiếng Anh).')).toBe('/esim-vietnam-guide')
    expect(viPairHref('/esim-vietnam-guide', 'SIM và eSIM', ' (bản tiếng Anh) dành cho người nước ngoài')).toBe('/esim-vietnam-guide')
    expect(viPairHref('/esim-vietnam-guide', 'SIM và eSIM', ' (Tiếng Anh)')).toBe('/esim-vietnam-guide')
    // The same words in decomposed Unicode (NFD) read the same.
    expect(viPairHref('/esim-vietnam-guide', 'SIM', ' (tiếng Anh)'.normalize('NFD'))).toBe('/esim-vietnam-guide')
    // "tiếng Anh" further on, outside a bracket that opens right after the link, is the sentence's, not the link's.
    expect(viPairHref('/esim-vietnam-guide', 'SIM và eSIM', ' giúp bạn, kể cả khi chỉ nói tiếng Anh.')).toBe('/esim-viettel-vinaphone-mobifone')
  })

  it('every other address is left as it is', () => {
    for (const href of ['/thue-xe-may-tphcm', '/guides/rent-car-motorbike-hanoi', '/huong-dan/x', '/c/furniture-appliances', '/no-such-page', '/', '/motorbike-rental-ho-chi-minh-city/x', '/motorbike-rental-ho-chi-minh-city?a=1', 'https://example.org/esim-vietnam-guide'])
      expect(viPairHref(href, 'x', '.'), href).toBe(href)
    // An English page FIXED_LANG pins without a pair has nowhere to go.
    const lone = Object.entries(FIXED_LANG).find(([, e]) => e.lang === 'en' && !e.pair)![0]
    expect(viPairHref(`/${lone}`, 'x', '.')).toBe(`/${lone}`)
    // Every pair it can send to is a Vietnamese page that names the English one back.
    for (const [slug, e] of Object.entries(FIXED_LANG)) if (e.lang === 'en' && e.pair) expect(FIXED_LANG[e.pair], slug).toEqual({ lang: 'vi', pair: slug })
  })

  it('on the committed guides: the Hanoi rental guide links the Saigon pages in Vietnamese; the links written as English stay English', () => {
    const links = (slug: string) => {
      const s = readFileSync(`src/content/guides/${slug}.json`, 'utf8')
      return [...s.matchAll(/\[([^\]]+)\]\((\/[^)\s]*)\)([^"[]{0,40})/g)].map((m) => ({ label: m[1], href: m[2], after: m[3], to: viPairHref(m[2], m[1], m[3]) }))
    }
    const vi = (slug: string) => guideEntry(slug)?.lang
    expect(vi('thue-xe-may-o-to-tu-lai-ha-noi')).toBe('vi')
    const hanoi = links('thue-xe-may-o-to-tu-lai-ha-noi').filter((l) => /ho-chi-minh-city/.test(l.href))
    expect(hanoi.length).toBeGreaterThan(0)
    for (const l of hanoi) expect(l.to, l.href).toMatch(/^\/thue-xe-(may|tu-lai)-tphcm$/)
    // Written as English on purpose: "(tiếng Anh)" after it, or "bằng tiếng Anh" in its words.
    for (const [slug, href] of [['mua-sofa-cu-tphcm', '/secondhand-furniture-ho-chi-minh-city'], ['thue-xe-may-sai-gon-kinh-nghiem', '/motorbike-rental-ho-chi-minh-city']] as const) {
      expect(vi(slug), slug).toBe('vi')
      const english = links(slug).filter((l) => l.href === href && /tiếng Anh/.test(l.label + l.after))
      expect(english.length, slug).toBeGreaterThan(0)
      for (const l of english) expect(l.to, `${slug} ${l.label}`).toBe(href)
    }
  })

  it('on every committed Vietnamese guide, the parsed links the page draws agree with the text: kept exactly where "tiếng Anh" marks them', () => {
    const strings: string[] = []
    const walk = (x: unknown) => { if (typeof x === 'string') strings.push(x); else if (Array.isArray(x)) x.forEach(walk); else if (x && typeof x === 'object') Object.values(x).forEach(walk) }
    const plain = (ts: InlineToken[]): string => ts.map((t) => (t.t === 'text' ? t.v : t.t === 'money' ? t.text : t.t === 'bold' ? plain(t.children) : t.label)).join('')
    let mapped = 0, kept = 0
    for (const e of GUIDES.filter((g) => g.lang === 'vi')) {
      strings.length = 0
      walk(JSON.parse(readFileSync(`src/content/guides/${e.slug}.json`, 'utf8')))
      for (const s of strings) {
        if (!s.includes('](/')) continue
        let tokens: InlineToken[]
        try { tokens = parseInline(s, 'vi') } catch { continue } // a plain field: never drawn as a link
        // The raw links in order, one per link token (a link never sits inside bold: inline.ts refuses it).
        const raw = [...s.matchAll(/\[([^\]]*)\]\(([^)]*)\)/g)]
        expect(raw.length, e.slug).toBe(tokens.filter((t) => t.t === 'link').length)
        let n = 0
        tokens.forEach((t, i) => {
          if (t.t !== 'link') return
          const m = raw[n++]
          if (t.external) return
          const slug = /^\/([a-z0-9-]+)(?:#|$)/.exec(t.href)?.[1]
          if (!slug || FIXED_LANG[slug]?.lang !== 'en' || !FIXED_LANG[slug].pair) return
          const to = viPairHref(t.href, t.label, plain(tokens.slice(i + 1)))
          // The text right after THIS link's markup, its bold marks dropped.
          const rest = s.slice(m.index! + m[0].length).replace(/^(\s*)\*\*/, '$1')
          const english = /tiếng anh/i.test(t.label) || /^\s*\([^)]*tiếng anh/i.test(rest)
          expect(to === t.href, `${e.slug}: [${t.label}](${t.href})`).toBe(english)
          if (english) kept++
          else mapped++
        })
      }
    }
    expect(mapped).toBeGreaterThan(0)
    expect(kept).toBeGreaterThan(0)
  })
})
