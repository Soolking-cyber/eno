import { beforeAll, describe, expect, it, vi } from 'vitest'
import type { IncomingMessage } from 'node:http'
import { getPathMatch } from 'next/dist/shared/lib/router/utils/path-match'
import { matchHas, prepareDestination } from 'next/dist/shared/lib/router/utils/prepare-destination'

/**
 * `/search?q=…` (Netlify AXIS, 2026-12-10: eno.vn/search?q=iphone was a 404). Run through Next's OWN matcher, header
 * check and destination compiler, as forum-canonical-redirect.test.ts does: an agent asking for markdown goes to the agent
 * search, everyone else to the site's search on `/`, the query kept; no other path moves.
 */
type Redirect = { source: string; destination: string; has?: Parameters<typeof matchHas>[2]; missing?: Parameters<typeof matchHas>[3]; permanent?: boolean }
let redirects: Redirect[] = []

beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.stubEnv('NEXT_PUBLIC_SUPABASE_URL', 'https://sb.eno.vn') // public: baked into the CSP; next.config refuses without it
  const config = (await import('../../next.config')).default as { redirects: () => Promise<Redirect[]> }
  redirects = await config.redirects()
  vi.unstubAllEnvs()
})

function resolve(path: string, query: Record<string, string>, accept: string): { to: string; query: Record<string, unknown>; permanent?: boolean } | null {
  for (const r of redirects) {
    const params = getPathMatch(r.source, { removeUnnamedParams: true, strict: true })(path)
    if (!params) continue
    const hasParams = matchHas({ headers: { host: 'eno.vn', accept } } as unknown as IncomingMessage, query, r.has, r.missing)
    if (!hasParams) continue
    const { parsedDestination: d } = prepareDestination({ appendParamsToQuery: false, destination: r.destination, params: { ...params, ...hasParams }, query })
    return { to: d.pathname ?? '', query: d.query, permanent: r.permanent }
  }
  return null
}

const BROWSER = 'text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8'
const WEBFETCH = 'text/markdown, text/html;q=0.9, */*;q=0.8'

describe('next.config redirects — /search', () => {
  it('an agent that asks for markdown goes to the agent search, with its query, temporarily', () => {
    expect(resolve('/search', { q: 'iphone' }, WEBFETCH)).toEqual({ to: '/api/agent-search', query: { q: 'iphone' }, permanent: false })
    expect(resolve('/search', { q: 'iphone 15 pro', page: '2' }, 'text/markdown')).toMatchObject({ to: '/api/agent-search', query: { q: 'iphone 15 pro', page: '2' } })
  })

  it('a browser (or an agent refusing markdown) goes to the site\'s own search on `/`, with its query', () => {
    expect(resolve('/search', { q: 'iphone' }, BROWSER)).toEqual({ to: '/', query: { q: 'iphone' }, permanent: false })
    expect(resolve('/search', { q: 'iphone' }, 'text/markdown;q=0, text/html')).toMatchObject({ to: '/' })
    expect(resolve('/search', {}, '*/*')).toMatchObject({ to: '/' })
  })

  it('only the exact path: localized, nested and look-alike paths are untouched', () => {
    for (const p of ['/vi/search', '/ko/search', '/en/search', '/search/x', '/searching', '/api/search/suggest', '/saved-searches']) {
      expect(resolve(p, { q: 'iphone' }, WEBFETCH), p).toBeNull()
      expect(resolve(p, { q: 'iphone' }, BROWSER), p).toBeNull()
    }
  })
})
