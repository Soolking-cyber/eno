import { existsSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { VI_PILOT_MARKETPLACE, type ViPilot } from '@/lib/lang-pinned'

/**
 * ⛔ THE PROXY AND THE LANGUAGE FOLDERS (src/lib/lang-pinned.ts LIVE_FOLDERS). A live folder's page renders its language for
 * everyone — cookie and Accept-Language play no part — at the internal `[lang]` = the folder; a folder path without a copy,
 * or a folder that is not live, ends on the same 404 as before. The lists are injected, except where the shipped state is asked.
 */
const pilot = vi.hoisted(() => ({ lists: null as null | import('@/lib/lang-pinned').ViPilot }))
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...real, pinnedRoute: (p: string, l?: Parameters<typeof real.pinnedRoute>[1]) => real.pinnedRoute(p, l ?? pilot.lists ?? real.VI_PILOT_MARKETPLACE) }
})
afterEach(() => { vi.unstubAllEnvs(); pilot.lists = null })

const run = async (path: string, headers: Record<string, string> = {}, host = 'eno.vn') => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  const { NextRequest } = await import('next/server')
  const { proxy } = await import('./proxy')
  const res = proxy(new NextRequest(`https://${host}${path}`, { headers: { host, ...headers } }))
  const target = res.headers.get('x-middleware-rewrite')
  return { status: res.status, rewrite: target ? new URL(target).pathname + new URL(target).search : null, contentLanguage: res.headers.get('content-language'), location: res.headers.get('location'), cacheControl: res.headers.get('cache-control') }
}

const ON: ViPilot = { ...VI_PILOT_MARKETPLACE, folders: ['ko', 'zh-Hans'] }

describe('language folders in the proxy', () => {
  it('off: `/ko/c/rentals` renders nothing new — the visitor\'s variant, where no route matches', async () => {
    pilot.lists = { ...VI_PILOT_MARKETPLACE, folders: [] }
    expect(await run('/ko/c/rentals', { cookie: 'lang=ko' })).toMatchObject({ rewrite: '/en/ko/c/rentals', contentLanguage: 'en' })
    expect((await run('/ko', { 'accept-language': 'vi' })).rewrite).toBe('/vi/ko')
  })

  it('as shipped: every language folder renders (all live since 2026-12-04), and another spelling does not', async () => {
    for (const f of ['ko', 'ru', 'ja', 'zh-hans', 'ar']) {
      expect(await run(`/${f}/c/rentals`, { cookie: 'lang=en' })).toMatchObject({ rewrite: `/${f}/c/rentals`, contentLanguage: f })
    }
    expect((await run('/zh-Hans/c/rentals', { cookie: 'lang=en' })).rewrite).toBe('/en/zh-Hans/c/rentals')
    expect((await run('/xx/c/rentals', { cookie: 'lang=en' })).rewrite).toBe('/en/xx/c/rentals')
  })

  it('on: the folder\'s language for everyone, at the plain path, query kept', async () => {
    pilot.lists = ON
    const each: Record<string, string>[] = [{}, { cookie: 'lang=vi' }, { 'accept-language': 'en-US' }, { cookie: 'lang=fr', 'accept-language': 'vi' }]
    for (const headers of each) {
      expect(await run('/ko/c/rentals?sort=new', headers)).toMatchObject({ rewrite: '/ko/c/rentals?sort=new', contentLanguage: 'ko' })
    }
    expect(await run('/zh-hans')).toMatchObject({ rewrite: '/zh-hans', contentLanguage: 'zh-hans' })
    expect((await run('/zh-hans/help/help-how-to-post')).rewrite).toBe('/zh-hans/help/help-how-to-post')
  })

  it('on: a path without a folder copy, a folder not live, or another spelling is not a folder page', async () => {
    pilot.lists = ON
    expect((await run('/ko/listings/abc/edit', { cookie: 'lang=en' })).rewrite).toBe('/en/ko/listings/abc/edit')
    // A listing's own page is one, in every folder (2026-12-27); which languages it has words in is the page's to say.
    expect((await run('/ko/listings/abc', { cookie: 'lang=en' })).rewrite).toBe('/ko/listings/abc')
    expect((await run('/ko/terms', { cookie: 'lang=en' })).rewrite).toBe('/en/ko/terms')
    expect((await run('/ja/c/rentals', { cookie: 'lang=en' })).rewrite).toBe('/en/ja/c/rentals')
    expect((await run('/zh-Hans/c/rentals', { cookie: 'lang=en' })).rewrite).toBe('/en/zh-Hans/c/rentals')
    // Plain URLs keep negotiating: a Korean cookie is still the English variant (the client swaps it), never a redirect.
    expect(await run('/c/rentals', { cookie: 'lang=ko' })).toMatchObject({ rewrite: '/en/c/rentals', status: 200, location: null })
  })

  it('as shipped: an English phone guide\'s folder copy renders in its folder where its translation is committed, else goes to the English page (307, never kept); a Vietnamese pair has none', async () => {
    // Step 2 of the phone-guides plan (2026-12-15) shipped dark; the carry of 2026-12-16 committed complete translations only, and some languages were refused.
    const has = (lang: string, slug: string) => existsSync(`src/content/i18n/${lang}/phone-guides/${slug}.json`)
    let live = 0
    // The folder's segment is the rewrite's `[lang]` and the Content-Language as the proxy sends it (zh-hans: a tag is read without case).
    for (const [f, lang] of [['ko', 'ko'], ['ru', 'ru'], ['zh-hans', 'zh-Hans'], ['ar', 'ar']]) {
      for (const [slug, headers] of [['vat-refund-phone-vietnam', { cookie: 'lang=en' }], ['best-place-to-buy-iphone-vietnam', { 'accept-language': 'vi' }]] as const) {
        const r = await run(`/${f}/${slug}?x=1`, headers)
        if (has(lang, slug)) { live++; expect(r, `${f} ${slug}`).toMatchObject({ status: 200, rewrite: `/${f}/${slug}?x=1`, contentLanguage: f, location: null }) }
        else expect(r, `${f} ${slug}`).toMatchObject({ status: 307, rewrite: null, location: `https://eno.vn/${slug}?x=1`, cacheControl: 'private, no-store' })
      }
      // Never Vietnamese as a folder: the same 404 as any path without a folder copy.
      expect((await run(`/${f}/hoan-thue-vat-mua-dien-thoai`, { cookie: 'lang=en' })).rewrite).toBe(`/en/${f}/hoan-thue-vat-mua-dien-thoai`)
    }
    expect(live).toBeGreaterThan(0)
    // A copy whose translation is missing goes to English (injected, whatever is committed).
    const missing = VI_PILOT_MARKETPLACE.folderMissing ?? {}
    pilot.lists = { ...VI_PILOT_MARKETPLACE, folderMissing: { ...missing, ko: [...(missing.ko ?? []), '/vat-refund-phone-vietnam'] } }
    expect(await run('/ko/vat-refund-phone-vietnam?x=1', { cookie: 'lang=ko' })).toMatchObject({ status: 307, rewrite: null, location: 'https://eno.vn/vat-refund-phone-vietnam?x=1', cacheControl: 'private, no-store' })
    pilot.lists = null
    // The plain pages are as before: English for everyone.
    expect(await run('/vat-refund-phone-vietnam', { cookie: 'lang=ko' })).toMatchObject({ rewrite: '/en/vat-refund-phone-vietnam', status: 200 })
  })

  it('on: a shop\'s host sends a folder page to the apex, like any page but its own `/`', async () => {
    pilot.lists = ON
    const r = await run('/ko/c/rentals', {}, 'apple.eno.vn')
    expect(r.status).toBe(301)
    expect(r.location).toBe('https://eno.vn/ko/c/rentals')
  })
})
