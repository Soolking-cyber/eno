import { describe, expect, it } from 'vitest'
import { readFileSync } from 'node:fs'
import {
  FOLDER_EXCLUDE, FOLDER_LANGS, LIVE_FOLDERS, VI_PILOT_MARKETPLACE, alternateSet, folderOf, folderPath, folderPrefixed, hasFolderTwin,
  hasViTwin, hreflangOf, languageOfSegment, liveFolderOf, localizedHref, pathInLanguage, pinnedPair, pinnedRoute, pinnedVariant,
  stripViPrefix, viPilotFor, type ViPilot,
} from './lang-pinned'
import { langAlternatesFor } from './lang-alternates'
import { publicPathname } from './lang-variant'
import { langUrlEntries } from './sitemap'
import { isReservedHandle } from './handle-format'
import { folderSitemapEntries, folderSitemapFile } from '@/app/sitemaps/[file]/folder'

/**
 * ⛔ LANGUAGE FOLDERS (owner 2026-12-02, "indexing needs it so we can index it in all these languages fully"). Every helper
 * takes the lists, so this runs the merged state (no folder live) and a state with Korean and Simplified Chinese live.
 */
const OFF: ViPilot = VI_PILOT_MARKETPLACE
const ON: ViPilot = { ...VI_PILOT_MARKETPLACE, folders: ['ko', 'zh-Hans'] }

describe('the merged state: no folder is live, nothing changes', () => {
  it('LIVE_FOLDERS ships empty, and the forum never has folders', () => {
    expect(LIVE_FOLDERS).toEqual([])
    expect(OFF.folders).toEqual([])
    expect(viPilotFor(true, ['/'], [], [], [], ['ko']).folders).toEqual([])
  })

  it('a folder path is not routed, and every helper is the identity on folder input', () => {
    for (const p of ['/ko', '/ko/c/rentals', '/zh-hans/help']) {
      expect(pinnedRoute(p, OFF), p).toBeNull()
      expect(folderPrefixed(p, OFF), p).toBeNull()
    }
    expect(hasFolderTwin('/c/rentals', OFF)).toBe(false)
    expect(localizedHref('/c/rentals', 'ko', OFF)).toBe('/c/rentals')
    expect(localizedHref('/c/rentals', 'vi', OFF)).toBe('/vi/c/rentals')
    expect(alternateSet('/c/rentals', (p) => p, OFF)).toEqual({ en: '/c/rentals', 'vi-VN': '/vi/c/rentals', 'x-default': '/c/rentals' })
    expect(pathInLanguage('/c/rentals', 'ko', OFF)).toBe('/c/rentals')
  })

  it('a twin page\'s sitemap entries are byte-identical to the two-language pair', () => {
    expect(langUrlEntries('https://eno.vn', '/c/rentals', '', OFF)).toEqual([
      '  <url><loc>https://eno.vn/c/rentals</loc><xhtml:link rel="alternate" hreflang="en" href="https://eno.vn/c/rentals"/><xhtml:link rel="alternate" hreflang="vi-VN" href="https://eno.vn/vi/c/rentals"/><xhtml:link rel="alternate" hreflang="x-default" href="https://eno.vn/c/rentals"/></url>\n',
      '  <url><loc>https://eno.vn/vi/c/rentals</loc><xhtml:link rel="alternate" hreflang="en" href="https://eno.vn/c/rentals"/><xhtml:link rel="alternate" hreflang="vi-VN" href="https://eno.vn/vi/c/rentals"/><xhtml:link rel="alternate" hreflang="x-default" href="https://eno.vn/c/rentals"/></url>\n',
    ])
  })

  it('the edge Worker\'s FOLDERS literal is exactly LIVE_FOLDERS, lower case', () => {
    const src = readFileSync(new URL('../../infra/cloudflare/eno-html-edge-cache.js', import.meta.url), 'utf8')
    const literal = /const FOLDERS = (\[[^\]]*\]);/.exec(src)?.[1]
    expect(literal, 'FOLDERS literal not found in the Worker').toBeTruthy()
    expect(JSON.parse(literal!)).toEqual(LIVE_FOLDERS.map(folderOf))
    // A folder is keyed by its path before anything else (the origin renders it for everyone).
    expect(src.indexOf('const folder = folderOfPath(url.pathname);')).toBeLessThan(src.indexOf('if (/^\\/vi(\\/|$)/.test(url.pathname)) return "vi";'))
  })
})

describe('folders on (Korean and Simplified Chinese)', () => {
  it('routes `/<folder>` + a twin path to that language at the plain path; anything else is not a folder page', () => {
    expect(pinnedRoute('/ko', ON)).toEqual({ variant: 'ko', internalPath: '/' })
    expect(pinnedRoute('/ko/c/rentals', ON)).toEqual({ variant: 'ko', internalPath: '/c/rentals' })
    expect(pinnedRoute('/zh-hans/c/rentals/district-1', ON)).toEqual({ variant: 'zh-hans', internalPath: '/c/rentals/district-1' })
    expect(pinnedRoute('/zh-hans/help', ON)).toEqual({ variant: 'zh-hans', internalPath: '/help' })
    for (const p of ['/ko/', '/KO/c/rentals', '/zh-Hans/c/rentals', '/ja/c/rentals', '/ko/listings/abc', '/ko/tools', '/ko/hcmc-rent-index', '/kopi', '/ko/vi/c/rentals']) {
      expect(pinnedRoute(p, ON), p).toBeNull()
    }
    expect(pinnedVariant('/ko/c/rentals', ON)).toBe('ko')
  })

  it('every folder code is lower case and none can be a seller handle (only `fil` has the shape; it is reserved)', () => {
    for (const l of FOLDER_LANGS) expect(folderOf(l)).toBe(l.toLowerCase())
    expect(isReservedHandle('fil')).toBe(true)
  })

  it('FOLDER_EXCLUDE only removes twin families, and they get no folder', () => {
    for (const p of ['/hcmc-rent-index', '/rent-affordability-calculator', '/tools', '/tools/vnd-usd-converter', '/robusta-coffee-price-vietnam']) {
      expect(hasViTwin(p, ON), p).toBe(true)
      expect(FOLDER_EXCLUDE.some((re) => re.test(p)), p).toBe(true)
      expect(hasFolderTwin(p, ON), p).toBe(false)
    }
    for (const p of ['/', '/c/rentals', '/c/rentals/district-1', '/help', '/help/how-to-post', '/schools']) expect(hasFolderTwin(p, ON), p).toBe(true)
  })

  it('links: a folder page (or a live folder\'s reader) links into the folder where the target has a copy', () => {
    expect(localizedHref('/c/rentals?sort=new#top', 'ko', ON)).toBe('/ko/c/rentals?sort=new#top')
    expect(localizedHref('/', 'zh-Hans', ON)).toBe('/zh-hans')
    expect(localizedHref('/?category=jobs', 'zh-hans', ON)).toBe('/zh-hans?category=jobs')
    expect(localizedHref('/listings/abc', 'ko', ON)).toBe('/listings/abc')
    expect(localizedHref('/tools', 'ko', ON)).toBe('/tools')
    expect(localizedHref('https://eno.vn/c/rentals', 'ko', ON)).toBe('https://eno.vn/c/rentals')
    expect(localizedHref('/c/rentals', 'ja', ON)).toBe('/c/rentals')
    expect(localizedHref('/c/rentals', 'en', ON)).toBe('/c/rentals')
    expect(localizedHref('/c/rentals', 'vi', ON)).toBe('/vi/c/rentals')
  })

  it('the picker: each language\'s URL of the page on screen', () => {
    expect(pathInLanguage('/ko/c/rentals', 'en', ON)).toBe('/c/rentals')
    expect(pathInLanguage('/ko/c/rentals', 'vi', ON)).toBe('/vi/c/rentals')
    expect(pathInLanguage('/ko/c/rentals', 'zh-Hans', ON)).toBe('/zh-hans/c/rentals')
    expect(pathInLanguage('/ko/c/rentals', 'fr', ON)).toBe('/c/rentals')
    expect(pathInLanguage('/vi/c/rentals', 'ko', ON)).toBe('/ko/c/rentals')
    expect(pathInLanguage('/c/rentals', 'ko', ON)).toBe('/ko/c/rentals')
    expect(pathInLanguage('/ko', 'en', ON)).toBe('/')
    expect(pathInLanguage('/listings/abc', 'ko', ON)).toBe('/listings/abc')
    expect(pinnedPair('/ko/c/rentals', ON)).toBe('/c/rentals')
    expect(stripViPrefix('/ko/c/rentals', ON)).toBe('/c/rentals')
  })

  it('the segment, the language and the hreflang value', () => {
    expect(languageOfSegment('zh-hans', ON)).toBe('zh-Hans')
    expect(languageOfSegment('ko', ON)).toBe('ko')
    expect(languageOfSegment('vi', ON)).toBe('vi')
    expect(languageOfSegment('en', ON)).toBe('en')
    expect(liveFolderOf('zh-Hans', ON)).toBe('zh-Hans')
    expect(liveFolderOf('zh-hans', ON)).toBe('zh-Hans')
    expect(liveFolderOf('ja', ON)).toBeNull()
    expect(hreflangOf('zh-Hans')).toBe('zh-Hans')
    expect(hreflangOf('vi')).toBe('vi-VN')
    expect(hreflangOf('fil')).toBe('tl') // Google takes ISO 639-1 only
    expect(folderPath('ko', '/')).toBe('/ko')
  })

  it('publicPathname strips a LIVE folder on both sides of the rewrite, and only a live one', () => {
    expect(publicPathname('/zh-hans/c/x', ON)).toBe('/c/x')
    expect(publicPathname('/ko', ON)).toBe('/')
    expect(publicPathname('/ja/c/x', ON)).toBe('/ja/c/x')
    expect(publicPathname('/kopi', ON)).toBe('/kopi')
    expect(publicPathname('/vi/c/x', ON)).toBe('/c/x')
    // Off (as shipped): exactly the old rule — a public `/ko` that 404s is not the home page.
    expect(publicPathname('/ko/c/x', OFF)).toBe('/ko/c/x')
    expect(publicPathname('/ko')).toBe('/ko')
    expect(publicPathname('/en/c/x')).toBe('/c/x')
  })

  it('head: every language lists itself and all the others; the canonical is the rendered language\'s URL', () => {
    const o = 'https://eno.vn'
    const set = {
      en: `${o}/c/rentals`, 'vi-VN': `${o}/vi/c/rentals`, ko: `${o}/ko/c/rentals`, 'zh-Hans': `${o}/zh-hans/c/rentals`, 'x-default': `${o}/c/rentals`,
    }
    expect(Object.keys(alternateSet('/c/rentals', (p) => `${o}${p}`, ON)!)).toEqual(['en', 'vi-VN', 'ko', 'zh-Hans', 'x-default'])
    expect(langAlternatesFor('/c/rentals', 'ko', undefined, o, ON)).toEqual({ canonical: `${o}/ko/c/rentals`, languages: set })
    expect(langAlternatesFor('/c/rentals', 'zh-hans', undefined, o, ON)?.canonical).toBe(`${o}/zh-hans/c/rentals`)
    expect(langAlternatesFor('/c/rentals', 'en', undefined, o, ON)?.canonical).toBe(`${o}/c/rentals`)
    expect(langAlternatesFor('/c/rentals', 'vi', undefined, o, ON)?.canonical).toBe(`${o}/vi/c/rentals`)
    expect(langAlternatesFor('/c/rentals', 'ko', { index: false }, o, ON)).toBeNull()
    // An excluded family keeps its two languages.
    expect(Object.keys(langAlternatesFor('/tools', 'en', undefined, o, ON)!.languages)).toEqual(['en', 'vi-VN', 'x-default'])
  })

  it('sitemap: each language\'s URL once, each with the whole set; the per-folder file keeps only its own', () => {
    const entries = langUrlEntries('https://eno.vn', '/c/rentals', '<lastmod>2026-12-02</lastmod>', ON)
    expect(entries.map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual([
      'https://eno.vn/c/rentals', 'https://eno.vn/vi/c/rentals', 'https://eno.vn/ko/c/rentals', 'https://eno.vn/zh-hans/c/rentals',
    ])
    for (const e of entries) expect(e.match(/xhtml:link/g)).toHaveLength(5)
    const ko = folderSitemapEntries([...entries, ...langUrlEntries('https://eno.vn', '/listings/abc', '', ON)], 'ko', 'https://eno.vn', ON)
    expect(ko.map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual(['https://eno.vn/ko/c/rentals'])
    expect(folderSitemapFile('ko.xml', ON)).toBe('ko')
    expect(folderSitemapFile('zh-hans.xml', ON)).toBe('zh-Hans')
    expect(folderSitemapFile('zh-Hans.xml', ON)).toBeNull()
    expect(folderSitemapFile('ja.xml', ON)).toBeNull()
    expect(folderSitemapFile('ko.xml', OFF)).toBeNull()
  })
})
