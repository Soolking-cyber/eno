import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * ucp.<base> — "eno for business" (2026-12-09, src/lib/ucp-host.ts): ONE page in every language. `/` negotiates en|vi, `/vi`
 * and `/<folder>` are that language for everyone, `/en` → `/`, every other page path 301s to the apex, a page write is a 405,
 * `/api/*` passes, the site's own files go to the apex, and `eno.vn/ucp` 308s here.
 */
const ed = vi.hoisted(() => ({ services: false }))
vi.mock('@/lib/edition', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/edition')>()
  return { ...real, get IS_SERVICES() { return ed.services }, get IS_MARKETPLACE() { return !ed.services } }
})
afterEach(() => { vi.unstubAllEnvs(); ed.services = false })

const run = async (path: string, init: { method?: string; host?: string; headers?: Record<string, string> } = {}) => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  const { NextRequest } = await import('next/server')
  const { proxy } = await import('./proxy')
  const host = init.host ?? 'ucp.eno.vn'
  const res = proxy(new NextRequest(`https://${host}${path}`, { method: init.method ?? 'GET', headers: { host, ...init.headers } }))
  const target = res.headers.get('x-middleware-rewrite')
  return { status: res.status, rewrite: target ? new URL(target).pathname : null, lang: res.headers.get('content-language'), location: res.headers.get('location') }
}

describe('ucp.<base>', () => {
  it('`/` renders the page in the visitor’s variant; `/vi` and a folder in their language for everyone', async () => {
    expect(await run('/', { headers: { 'accept-language': 'en-US' } })).toMatchObject({ rewrite: '/en/ucp', lang: 'en' })
    expect(await run('/', { headers: { 'accept-language': 'vi-VN,vi;q=0.9' } })).toMatchObject({ rewrite: '/vi/ucp', lang: 'vi' })
    expect(await run('/vi', { headers: { cookie: 'lang=en' } })).toMatchObject({ rewrite: '/vi/ucp', lang: 'vi' })
    expect(await run('/ko', { headers: { cookie: 'lang=en' } })).toMatchObject({ rewrite: '/ko/ucp', lang: 'ko' })
    expect(await run('/zh-hans')).toMatchObject({ rewrite: '/zh-hans/ucp' })
    expect((await run('/', { method: 'HEAD' })).rewrite).toBe('/en/ucp')
  })

  it('`/en` is the English page’s other spelling: back to `/`', async () => {
    expect(await run('/en?utm_source=x')).toMatchObject({ status: 308, location: 'https://ucp.eno.vn/?utm_source=x' })
  })

  it('every other page path is the apex’s: 301, path and query kept, never off the domain', async () => {
    expect(await run('/c/rentals?q=1')).toMatchObject({ status: 301, location: 'https://eno.vn/c/rentals?q=1' })
    expect(await run('/zh-Hans')).toMatchObject({ status: 301, location: 'https://eno.vn/zh-Hans' })
    expect(await run('/ko/c/rentals')).toMatchObject({ status: 301, location: 'https://eno.vn/ko/c/rentals' })
    const r = await run('//evil.example/x')
    expect(new URL(r.location!).host).toBe('eno.vn')
  })

  it('a page write is refused; /api/* passes to its route', async () => {
    // A browser's write meets the cross-origin guard first (403); a non-browser one, the host's own refusal (405).
    expect((await run('/', { method: 'POST', headers: { origin: 'https://ucp.eno.vn' } })).status).toBe(403)
    expect((await run('/', { method: 'POST' })).status).toBe(405)
    const api = await run('/api/business-intake', { method: 'POST', headers: { origin: 'https://ucp.eno.vn', 'content-type': 'application/json' } })
    expect(api.status).not.toBe(403)
    expect(api.status).not.toBe(405)
    expect(api.rewrite).toBeNull()
  })

  it('⛔ the form may post from its own host only: another shop-shaped host or origin is still refused', async () => {
    expect((await run('/api/business-intake', { method: 'POST', headers: { origin: 'https://evil.example' } })).status).toBe(403)
    expect((await run('/api/feedback', { method: 'POST', headers: { origin: 'https://ucp.eno.vn' } })).status).toBe(403)
  })

  it('the site’s own files are eno.vn’s: `/.well-known/ucp` and `/llms.txt` 301 to the apex', async () => {
    expect(await run('/.well-known/ucp')).toMatchObject({ status: 301, location: 'https://eno.vn/.well-known/ucp' })
    expect(await run('/llms.txt')).toMatchObject({ status: 301, location: 'https://eno.vn/llms.txt' })
  })

  it('`eno.vn/ucp` is the address people guess: 308 to the page’s one home', async () => {
    expect(await run('/ucp?ref=a', { host: 'eno.vn' })).toMatchObject({ status: 308, location: 'https://ucp.eno.vn/?ref=a' })
    expect(await run('/ucp/', { host: 'www.eno.vn' })).toMatchObject({ status: 308, location: 'https://ucp.eno.vn/' })
  })

  it('is never a shop, and other hosts are untouched', async () => {
    const { storefrontHandleFromHost } = await import('@/lib/storefront-host')
    expect(storefrontHandleFromHost('ucp.eno.vn', 'eno.vn')).toBeNull()
    const { isReservedHandle } = await import('@/lib/handle-format')
    expect(isReservedHandle('ucp')).toBe(true)
    expect((await run('/', { host: 'ucpx.eno.vn' })).rewrite).not.toBe('/en/ucp')
    expect((await run('/', { host: 'ucp.eno.vn.evil.example' })).rewrite).not.toBe('/en/ucp')
  })
})
