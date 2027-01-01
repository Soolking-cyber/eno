import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { REGULATIONS_VERSION } from '@/lib/site-legal'

/**
 * /regulations FITS AN AI READER'S WINDOW, AND STAYS THAT WAY (owner, 2026-12-04: "make it fit so in future it wont go over").
 * ora.ai's "Page token budget" is about 100,000 characters of extracted text; the header and the footer take about 3,000.
 * ⛔ FAILING? Move text to a page of its own, as Article 17 has (change-log.ts). Never raise the limit, and never shorten or drop a
 * word of the legal text: that is an amendment (Article 15).
 */
const MAX_CHARS = 95_000

vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/content-rail', () => ({ ContentRail: () => null }))
vi.mock('@/context/language-context', () => ({ Tr: ({ text }: { text?: string | null }) => text ?? null, useLanguage: () => ({ lang: 'en', tr: (e: string) => e }) }))
vi.mock('@/components/marketplace/bilingual', () => ({ Bilingual: ({ en }: { en: string }) => en }))

const plain = (html: string) => html.replace(/<[^>]+>/g, ' ').replace(/&#x27;/g, "'").replace(/&amp;/g, '&').replace(/&quot;/g, '"').replace(/\s+/g, ' ').trim()
const squash = (t: string) => t.replace(/\s+/g, ' ').replace(/ (?=[.,;:)])/g, '').trim()

async function load(edition: 'marketplace' | 'services') {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
  vi.stubEnv('NEXT_PUBLIC_APP_URL', edition === 'marketplace' ? 'https://eno.vn' : 'https://www.eno.forum')
  vi.resetModules()
  const [main, log, view] = await Promise.all([import('./regulations/page'), import('./regulations/change-log'), import('./regulations/change-log-page')])
  return { main: renderToStaticMarkup(main.default()), log, parts: log.changeLogParts().map((_, i) => renderToStaticMarkup(<view.ChangeLogPage n={i + 1} />)) }
}
afterEach(() => vi.unstubAllEnvs())
vi.setConfig({ testTimeout: 60_000 })

describe.each(['marketplace', 'services'] as const)('/regulations on %s', (edition) => {
  it('every page of it is under the limit', async () => {
    const { main, parts } = await load(edition)
    for (const [i, html] of [main, ...parts].entries()) expect(plain(html).length, i === 0 ? '/regulations' : `change log part ${i}`).toBeLessThan(MAX_CHARS)
  })

  it('/regulations prints the entry of the version in force and says, in both languages, where Article 17 continues', async () => {
    const { main, log } = await load(edition)
    const art17 = main.match(/<section id="changelog"[\s\S]*?<\/section>/)![0]
    const now = log.CHANGE_LOG.find((e) => e.version === REGULATIONS_VERSION)!
    for (const l of ['vi', 'en'] as const) expect(squash(plain(art17))).toContain(squash(now[l]))
    expect(art17).toMatch(new RegExp(`Toàn văn Điều 17 được đăng tại <a href="/regulations/changes"[^>]*>/regulations/changes</a> và là một phần của phiên bản ${REGULATIONS_VERSION}\\.`))
    expect(art17).toMatch(new RegExp(`Article 17 in full is published at <a href="/regulations/changes"[^>]*>/regulations/changes</a> and is part of version ${REGULATIONS_VERSION}\\.`))
    expect(art17).toContain('Full change history</a>')
  })

  it('the change log pages print every entry, in order, word for word, and link back', async () => {
    const { parts, log } = await load(edition)
    const all = squash(parts.map(plain).join(' '))
    let at = -1
    for (const e of log.CHANGE_LOG) for (const l of ['vi', 'en'] as const) {
      const i = all.indexOf(squash(e[l]))
      expect(i, e[l].slice(0, 80)).toBeGreaterThan(at)
      at = i
    }
    for (const html of parts) {
      expect(html).toContain('<a href="/regulations" class')
      expect(plain(html)).toContain(`phiên bản ${REGULATIONS_VERSION}`)
    }
  })
})

describe('the log divides itself', () => {
  it('a page that is full never changes: a new entry goes on the last page or on a new one', async () => {
    const { changeLogParts, CHANGE_LOG_PER_PAGE } = (await load('marketplace')).log
    expect(CHANGE_LOG_PER_PAGE).toBe(20)
    const log = Array.from({ length: 65 }, (_, i) => ({ version: String(i), vi: 'v', en: `e${i}` }))
    let before: ReturnType<typeof changeLogParts> = []
    for (let n = 1; n <= log.length; n++) {
      const parts = changeLogParts(log.slice(0, n))
      expect(parts.flat()).toEqual(log.slice(0, n))
      expect(parts.slice(0, Math.max(0, before.length - 1))).toEqual(before.slice(0, -1))
      before = parts
    }
    expect(before.map((p) => p.length)).toEqual([20, 20, 20, 5])
  })

  it('a second page prints the rest, says which page it is, and links both ways; other numbers are a 404', async () => {
    const { log } = await load('marketplace')
    const { ChangeLogPage } = await import('./regulations/change-log-page')
    const part = await import('./regulations/changes/[part]/page')
    // A log of exactly 30 entries, whatever the real one holds by then: pages of 20 and 10.
    const real = log.CHANGE_LOG.splice(0)
    log.CHANGE_LOG.push(...Array.from({ length: 30 }, (_, i) => ({ version: `x${i}`, vi: `Mục ${i}`, en: `Entry ${i}` })))
    try {
      const [one, two] = [1, 2].map((n) => renderToStaticMarkup(<ChangeLogPage n={n} />))
      expect(one).toContain('<a href="/regulations/changes/2"')
      expect(plain(one)).toContain('Page 1 of 2.')
      expect(two).toContain('<a href="/regulations/changes" class')
      expect(plain(two)).toContain('Trang 2/2.')
      expect(plain(two)).toContain('Entry 29')
      expect(plain(two)).not.toContain('Entry 19 ')
      expect(plain(one)).toContain('Entry 19 ')
      expect(part.generateStaticParams()).toEqual([{ part: '2' }])
      const at = (p: string) => part.default({ params: Promise.resolve({ part: p }) })
      expect(renderToStaticMarkup(await at('2'))).toBe(two)
      for (const bad of ['1', '3', '02', '2e0', 'x', '']) await expect(at(bad), bad).rejects.toThrow()
    } finally {
      log.CHANGE_LOG.splice(0, Infinity, ...real)
    }
  })

  it('an archived version prints every entry up to its own, word for word (change-log.ts: never only the live page\'s one)', async () => {
    const { log } = await load('marketplace')
    const { existsSync, readdirSync } = await import('node:fs')
    const archived = readdirSync('src/app/[lang]/regulations').map((d) => /^v(\d+)$/.exec(d)?.[1]).filter((v): v is string => !!v && Number(v) >= 13)
    for (const v of archived) {
      expect(existsSync(`src/app/[lang]/regulations/v${v}/page.tsx`)).toBe(true)
      const mod = await import(/* @vite-ignore */ `./regulations/v${v}/page`)
      const html = squash(plain(renderToStaticMarkup(mod.default())))
      const upTo = log.CHANGE_LOG.findIndex((e) => e.version === v)
      for (const e of log.CHANGE_LOG.slice(0, upTo + 1)) for (const l of ['vi', 'en'] as const) expect(html, `v${v}: ${e[l].slice(0, 60)}`).toContain(squash(e[l]))
    }
  })

  it('the published entries keep their order: later ones only follow', async () => {
    const { CHANGE_LOG } = (await load('marketplace')).log
    expect(CHANGE_LOG.slice(0, 16).map((e) => e.version)).toEqual(['2', '3', null, '4', '5', '6', '7', '8', '9', '10', '11', '12', '13', '14', '15', '16'])
  })

  it('the entry /regulations prints is found by its version, with any later one, and must exist', async () => {
    const { changeLogSince } = (await load('marketplace')).log
    const log = [{ version: '2', vi: 'a', en: 'a' }, { version: '3', vi: 'b', en: 'b' }, { version: null, vi: 'c', en: 'c' }]
    expect(changeLogSince('3', log).map((e) => e.vi)).toEqual(['b', 'c'])
    expect(() => changeLogSince('4', log)).toThrow('no entry for version 4')
  })
})
