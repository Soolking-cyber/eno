// The guard every /api and /.well-known request passes, as data: a request goes in, the decision that comes out is made by running
// next.config's redirects, Next's own proxy matcher, the real proxy() and next.config's rewrites, in the order Next runs them.
// The requests are chosen here (they follow the API half of src/proxy*.test.ts); no decision is written by hand.
import { parse as parseQuery } from 'node:querystring'
import type { NextRequest } from 'next/server'
import { adapter } from 'next/dist/server/web/adapter'
import { urlQueryToSearchParams } from 'next/dist/shared/lib/router/utils/querystring'
import { unstable_doesMiddlewareMatch } from 'next/experimental/testing/server'
import { readdirSync } from 'node:fs'
import { STAND_IN, ROOT } from './env'
import { firstMatch, repeatedSlashes, TRAILING_SLASH, type Rule } from './next-rules'
import { edgeExemptions, parse } from './source'
import { SUBDOMAIN_SELF_WRITES } from '../../../src/proxy'
import { clientIp } from '../../../src/lib/client-ip'
import { rateKeyForIp } from '../../../src/lib/ip-key'

export type GuardRequest = { method: string; host: string | null; path: string; headers: Record<string, string> }
export type Decision = {
  by: 'next.config' | 'proxy'
  /** pass = goes on to its route; rewrite = goes on as `target`. */
  action: 'pass' | 'rewrite' | 'redirect' | 'respond'
  status?: number
  target?: string
  headers: Record<string, string>
  body?: string
  /** Where next.config sends it when no route or file answers the path. */
  ifNoRoute?: string
}
type Env = { edgeSecret: boolean; gates: string }
type Case = { group: string; env: Env; request: GuardRequest }
type Rules = { redirects: () => Promise<Rule[]>; rewrites: () => Promise<{ beforeFiles: Rule[]; afterFiles: Rule[]; fallback: Rule[] }> }

const EVIL = 'https://evil.example'
const APEX = 'https://eno.vn'
const IOS = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 EnoNativeApp/1'
const ANDROID = 'Mozilla/5.0 (Linux; Android 15; Pixel 9; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/140.0.0.0 Mobile Safari/537.36 EnoNativeApp/1'
const SAFARI = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.4 Mobile/15E148 Safari/604.1'
const INTERNAL = 'http://127.0.0.1:3001'
const EDGE = { 'x-eno-edge': STAND_IN.edge }

function requests(): Case[] {
  const out: Case[] = []
  const add = (group: string, method: string, host: string | null, path: string, headers: Record<string, string> = {}, env: Partial<Env> = {}) =>
    out.push({ group, env: { edgeSecret: env.edgeSecret ?? false, gates: env.gates ?? '' }, request: { method, host, path, headers } })

  // ── write origin
  const W = 'write origin'
  for (const method of ['GET', 'HEAD', 'OPTIONS', 'POST', 'PUT', 'PATCH', 'DELETE']) for (const origin of [null, APEX, EVIL]) add(W, method, 'eno.vn', '/api/listings', origin ? { origin } : {})
  for (const origin of ['https://www.eno.vn', 'http://eno.vn', 'https://eno.vn:443', 'https://eno.vn/', 'https://ENO.vn', 'null', '', 'https://eno.vn.evil.com', 'https://www.eno.forum', 'capacitor://localhost', 'https://localhost', 'http://localhost', 'https://localhost:3000']) add(W, 'POST', 'eno.vn', '/api/listings', { origin })
  for (const [host, origin] of [['localhost:3101', 'http://localhost:3101'], ['localhost:3101', 'http://127.0.0.1:3000'], ['127.0.0.1:3000', 'http://127.0.0.1:3000'], ['[::1]:3000', 'http://[::1]:3000'], ['localhost.evil.com', 'https://localhost.evil.com'], ['eno.vn', 'http://localhost:3101'], ['localhost:3101', 'javascript:alert(1)']] as const) add(W, 'POST', host, '/api/listings', { origin })
  for (const path of ['/api/csp-report', '/api/csp-report/', '/api/csp-report/x', '/api/csp-reports', '/API/csp-report']) for (const host of ['eno.vn', 'apple.eno.vn']) add(W, 'POST', host, path, { origin: EVIL })
  for (const method of ['PUT', 'PATCH', 'DELETE']) add(W, method, 'eno.vn', '/api/csp-report', { origin: EVIL })

  // ── a subdomain page's own beacons
  const S = 'own-subdomain beacons'
  for (const path of SUBDOMAIN_SELF_WRITES) {
    for (const host of ['teacher.eno.vn', 'ucp.eno.vn', 'apple.eno.vn', 'eno-trading.eno.vn']) add(S, 'POST', host, path, { origin: `https://${host}` })
    add(S, 'PUT', 'apple.eno.vn', path, { origin: 'https://apple.eno.vn' })
    add(S, 'POST', 'eno.vn', path, { origin: 'https://apple.eno.vn' })
  }
  for (const path of ['/api/listings', '/api/consent/', '/api/consent/x', '/API/consent', '/api/site-stats-x', '/api/feedback']) for (const host of ['teacher.eno.vn', 'apple.eno.vn']) add(S, 'POST', host, path, { origin: `https://${host}` })
  for (const [host, origin] of [['banana.eno.vn', 'https://apple.eno.vn'], ['teacher.eno.vn', 'https://apple.eno.vn'], ['apple.eno.vn', 'https://teacher.eno.vn'], ['www.eno.vn', 'https://apple.eno.vn'],
    ['Apple.ENO.vn', 'https://apple.eno.vn'], ['apple.eno.vn:443', 'https://apple.eno.vn'], ['apple.eno.vn:80', 'https://apple.eno.vn'], ['apple.eno.vn:8443', 'https://apple.eno.vn'],
    ['apple.eno.vn', 'http://apple.eno.vn'], ['apple.eno.vn', 'https://apple.eno.vn:8443'], ['apple.eno.vn', 'https://evil@apple.eno.vn'], ['apple.eno.vn', 'https://apple.eno.vn/'], ['apple.eno.vn', 'https://apple.eno.vn?x'], ['apple.eno.vn', 'null'],
    [null, 'https://teacher.eno.vn']] as const) add(S, 'POST', host, '/api/consent', { origin })
  for (const host of ['sb.eno.vn', 'mail.eno.vn', 'schools.eno.vn', 'classroom.eno.vn', 'docs.eno.vn', 'a.b.eno.vn', 'sdc_store.eno.vn', 'evil-eno.vn', 'eno.vn.evil.com', 'apple.eno.forum']) add(S, 'POST', host, '/api/site-stats', { origin: `https://${host}` })

  // ── the native apps' cross-origin calls
  const C = 'app CORS'
  for (const edgeSecret of [false, true]) {
    for (const origin of ['capacitor://localhost', 'https://localhost', 'http://localhost', APEX, EVIL]) for (const method of ['OPTIONS', 'GET', 'POST']) add(C, method, 'eno.vn', '/api/listings', { origin }, { edgeSecret })
    add(C, 'OPTIONS', 'eno.vn', '/api/listings', {}, { edgeSecret })
    add(C, 'GET', 'eno.vn', '/api/listings', { origin: 'capacitor://localhost', ...EDGE }, { edgeSecret })
  }

  // ── the App Store gates
  const G = 'iOS gates'
  const gated = ['/api/visa/applications', '/api/visa/applications/start', '/api/visa/applications/abc/documents', '/api/visa/cards/m1/act', '/api/seller/identity', '/api/seller/identity/documents', '/api/seller/verification/documents']
  const open = ['/api/visa/applicationsx', '/api/visa/admin/applications/abc/result', '/api/seller/identityx', '/api/conversations']
  for (const gates of ['', 'ios-hide-visa', 'ios-hide-kyc', ' iOS-hide-KYC ,ios-hide-visa']) for (const path of [...gated, ...open]) add(G, 'POST', 'eno.vn', path, { origin: APEX, 'user-agent': IOS }, { gates })
  for (const [method, ua] of [['GET', IOS], ['HEAD', IOS], ['OPTIONS', IOS], ['DELETE', IOS], ['PUT', IOS], ['PATCH', IOS], ['POST', ANDROID], ['POST', SAFARI]]) add(G, method, 'eno.vn', '/api/seller/identity/documents', { 'user-agent': ua }, { gates: 'ios-hide-visa,ios-hide-kyc' })
  add(G, 'POST', 'eno.vn', '/api/seller/identity', { origin: 'capacitor://localhost', 'user-agent': IOS }, { gates: 'ios-hide-kyc' })
  add(G, 'POST', 'eno.vn', '/api/seller/identity', { origin: EVIL, 'user-agent': IOS }, { gates: 'ios-hide-kyc' })

  // ── the edge pin
  const E = 'edge secret'
  const on = { edgeSecret: true }
  for (const [path, headers] of [['/api/listings', {}], ['/api/listings', EDGE], ['/api/listings', { 'x-eno-edge': 'wrong' }], ['/api/listings', { 'x-eno-edge': '' }], ['/api/listings', { 'x-eno-edge': STAND_IN.edge.toUpperCase() }], ['/api', {}], ['/api', EDGE], ['/apix', {}]] as [string, Record<string, string>][]) {
    add(E, 'GET', 'eno.vn', path, headers, on)
    add(E, 'POST', 'eno.vn', path, headers, on)
  }
  for (const r of edgeExemptions(parse(`${ROOT}/src/proxy.ts`))) {
    const paths = r.match === 'exact' ? [r.path, `${r.path}/`, `${r.path}/x`, `${r.path}x`] : [`${r.path}x`, `${r.path}x/y`, r.path, r.path.slice(0, -1), `${r.path.slice(0, -1)}x`]
    for (const path of paths) add(E, r.path === '/api/feeds/' ? 'GET' : 'POST', 'eno.vn', path, {}, on)
  }
  add(E, 'POST', 'eno.vn', '/api/v1/listings', { origin: EVIL }, on)
  add(E, 'POST', 'eno.vn', '/API/cron/x', {}, on)
  add(E, 'GET', 'eno.vn', '/.well-known/ucp', {}, on)

  // ── which host may answer what
  const H = 'hosts'
  const hosts = ['eno.vn', 'ENO.VN', 'eno.vn:443', 'eno.vn.', 'www.eno.vn', 'WWW.eno.vn', 'apple.eno.vn', 'eno-trading.eno.vn', 'random-test-xyz.eno.vn', 'xn--bcher-kva.eno.vn', 'teacher.eno.vn', 'ucp.eno.vn', 'schools.eno.vn', 'classroom.eno.vn', 'docs.eno.vn', 'api.eno.vn',
    'cdn.eno.vn', 'sb.eno.vn', 'help.eno.vn', 'signin.eno.vn', 'sign-in.eno.vn', 'a.b.eno.vn', 'ab.eno.vn', '1shop.eno.vn', 'sdc_store.eno.vn', 'SDC_Store.ENO.VN:443', 'a_b_c_d.eno.vn', 'my_shop-two.eno.vn', 'x_y.eno.vn', 's_b.eno.vn', 'sign_in.eno.vn', 'a.b_c.eno.vn', 'sdc_store.eno.forum',
    'notreallyeno.vn', 'eno.vn.evil.com', 'localhost:3000', '127.0.0.1:3001']
  for (const host of hosts) for (const [method, path] of [['GET', '/api/listings?limit=1'], ['POST', '/api/listings'], ['GET', '/.well-known/ucp?v=1']]) add(H, method, host, path)
  for (const host of ['sdc_store.eno.vn', 'cdn.eno.vn', 'www.eno.vn', 'apple.eno.vn']) for (const path of ['//evil.example/api/x', '/api//listings', '/api/%2e%2e/listings', '/api/listings/', '/api/listings,', '/api/t%C3%ACm', '/api/:path', '/api/:path*/:path']) add(H, 'GET', host, path)
  for (const host of ['cdn.eno.vn', 'apple.eno.vn', 'ucp.eno.vn', 'sdc_store.eno.vn', 'www.eno.vn']) {
    add(H, 'GET', host, '/api/listings', {}, on)
    add(H, 'GET', host, '/api/listings', EDGE, on)
    add(H, 'GET', host, '/api/listings', { origin: 'capacitor://localhost' })
    add(H, 'OPTIONS', host, '/api/listings', { origin: 'capacitor://localhost' })
  }

  // ── the site's own files on a shop's and on the UCP host
  const K = 'well-known and site files'
  const files = ['/.well-known/ucp', '/.well-known/api-catalog', '/.well-known/ai-catalog.json', '/.well-known/oauth-protected-resource/api/mcp', '/.well-known/security.txt', '/.well-known/agent-skills/index.json', '/.well-known/apple-app-site-association', '/.well-known/apple-app-site-association/x', '/.well-known/assetlinks.json', '/.well-known/acme-challenge/tok', '/.well-known/', '/.well-known',
    '/llms.txt', '/llms-full.txt', '/openapi.json', '/sitemap.xml', '/sitemaps/pages.xml', '/schemamap.xml', '/schema-feed.jsonl', '/feeds/facebook-catalog.csv', '/agents.md', '/hcmc-rent-index.csv', '/robots.txt', '/manifest.webmanifest']
  for (const host of ['eno.vn', 'www.eno.vn', 'apple.eno.vn', 'ucp.eno.vn', 'teacher.eno.vn', 'docs.eno.vn', 'cdn.eno.vn', 'sdc_store.eno.vn', 'x_y.eno.vn']) for (const path of files) add(K, 'GET', host, path)
  for (const host of ['apple.eno.vn', 'ucp.eno.vn']) {
    for (const method of ['HEAD', 'POST', 'OPTIONS']) add(K, method, host, '/.well-known/ucp')
    add(K, 'GET', host, '/.well-known/ucp?a=1&b=%20x&a=2&c&d=%C3%A1~*%27')
    add(K, 'GET', host, '/.well-known/ucp', { origin: 'capacitor://localhost' })
    add(K, 'POST', host, '/.well-known/ucp', { origin: EVIL })
    add(K, 'GET', host, '/.well-known/ucp', {}, on)
    add(K, 'GET', host, '/.well-known/ucp/')
  }

  // ── Accept: text/markdown
  const M = 'Markdown negotiation'
  const accepts = ['text/markdown', 'TEXT/Markdown', 'text/x-markdown', 'application/markdown', 'text/html, text/markdown;q=0.9', 'text/markdown;q=0', 'text/markdown;q=0.0', 'text/markdown; q=0.1', 'text/markdown;charset=utf-8;q=0', 'text/markdown;q=0, application/markdown', 'text/markdownx', 'text/*', '*/*', 'text/html', '']
  for (const accept of accepts) add(M, 'GET', 'eno.vn', '/', { accept })
  for (const path of ['/privacy', '/terms', '/vi', '/no-such-page', '/search?q=iphone', '/api/geo', '/api/no-such-route', '/.well-known/ucp', '/.well-known/no-such-file']) for (const accept of ['text/markdown', 'text/html']) add(M, 'GET', 'eno.vn', path, { accept })
  add(M, 'POST', 'eno.vn', '/', { accept: 'text/markdown' })
  add(M, 'GET', 'eno.vn', '/', { accept: 'text/markdown', 'accept-language': 'vi' })
  add(M, 'GET', 'eno.vn', '/', { accept: 'text/markdown', cookie: 'lang=vi' })
  for (const host of ['apple.eno.vn', 'ucp.eno.vn', 'cdn.eno.vn', 'www.eno.vn']) add(M, 'GET', host, '/', { accept: 'text/markdown' })

  // ── every /.well-known address of public/ and what serves it on the apex
  for (const f of readdirSync(`${ROOT}/public/.well-known`).sort()) if (/^[^.].*\./.test(f)) add(K, 'GET', 'eno.vn', `/.well-known/${f}?v=1`)
  const seen = new Set<string>()
  return out.filter((c) => { const k = JSON.stringify(c); if (seen.has(k)) return false; seen.add(k); return true })
}

const plain = (h: Headers) => Object.fromEntries([...h].filter(([k]) => !k.startsWith('x-middleware')).sort(([a], [b]) => (a < b ? -1 : 1)))
const pathOf = (url: string) => { const u = new URL(url); return u.pathname + u.search }

export async function guardCases(proxy: (r: NextRequest) => Response, matcher: { matcher: unknown }, config: Rules) {
  const redirects = [TRAILING_SLASH, ...await config.redirects()]
  const { beforeFiles, afterFiles, fallback } = await config.rewrites()

  async function decide(r: GuardRequest): Promise<Decision> {
    const clean = repeatedSlashes(r.path)
    if (clean !== null) return { by: 'next.config', action: 'redirect', status: 308, target: clean, headers: {} }
    // The server's own address when the request names no host, as behind nginx.
    const url = `https://${r.host ?? 'eno.vn'}${r.path}`
    const headers: Record<string, string> = r.host === null ? r.headers : { host: r.host, ...r.headers }
    const moved = firstMatch(redirects, 'redirect', { url, headers })
    if (moved) return { by: 'next.config', action: 'redirect', status: moved.status, target: moved.to, headers: {} }

    let at = url
    let extra: Record<string, string> = {}
    const reached = unstable_doesMiddlewareMatch({ config: matcher as never, url, headers, nextConfig: {} })
    if (reached) {
      // As Next's server calls it (next-server.js runMiddleware): its own address, the public name only in Host, and the query
      // parsed and written again, so `%20` arrives as `+` and a repeated name is grouped. The adapter makes a redirect to the
      // host that was asked a relative one.
      const query = urlQueryToSearchParams(parseQuery(new URL(url).search.slice(1))).toString()
      const { response: res } = await adapter({
        handler: proxy as never,
        page: '/proxy',
        request: { url: `${INTERNAL}${new URL(url).pathname}${query ? `?${query}` : ''}`, method: r.method, headers: { ...headers }, nextConfig: {}, signal: new AbortController().signal },
      })
      extra = plain(res.headers)
      const location = res.headers.get('location')
      if (location) { delete extra.location; return { by: 'proxy', action: 'redirect', status: res.status, target: location, headers: extra } }
      const rewrite = res.headers.get('x-middleware-rewrite')
      if (rewrite) at = new URL(rewrite, INTERNAL).href
      else if (res.headers.get('x-middleware-next') !== '1') return { by: 'proxy', action: 'respond', status: res.status, headers: extra, body: await res.text() }
    }
    const by = reached ? 'proxy' as const : 'next.config' as const
    const to = firstMatch([...beforeFiles, ...afterFiles], 'rewrite', { url: at, headers })
    if (to) return { by, action: 'rewrite', target: to.to, headers: extra }
    const last = firstMatch(fallback, 'rewrite', { url: at, headers })
    const tail = last ? { ifNoRoute: last.to } : {}
    return at === url ? { by, action: 'pass', headers: extra, ...tail } : { by, action: 'rewrite', target: pathOf(at), headers: extra, ...tail }
  }

  const cases: (Case & { decision: Decision })[] = []
  for (const c of requests()) {
    process.env.EDGE_SECRET = c.env.edgeSecret ? STAND_IN.edge : ''
    process.env.NEXT_PUBLIC_APP_REVIEW_GATES = c.env.gates
    cases.push({ group: c.group, env: { edgeSecret: c.env.edgeSecret, gates: c.env.gates }, request: c.request, decision: await decide(c.request) })
  }
  delete process.env.NEXT_PUBLIC_APP_REVIEW_GATES

  const V4 = '203.0.113.7', V6 = '2001:db8:1:2:3:4:5:6'
  const sets: Record<string, string>[] = [{}, { 'cf-connecting-ip': V4 }, { 'cf-connecting-ip': ` ${V4} ` }, { 'x-real-ip': V4 }, { 'x-forwarded-for': `${V4}, 198.51.100.1` }, { 'x-forwarded-for': ' , 198.51.100.1' }, { 'cf-connecting-ip': V4, 'x-real-ip': '198.51.100.1', 'x-forwarded-for': '198.51.100.2' },
    { 'cf-connecting-ip': V6 }, { 'cf-connecting-ip': '2001:DB8::1' }, { 'cf-connecting-ip': '::1' }, { 'cf-connecting-ip': `::ffff:${V4}` }, { 'cf-connecting-ip': '::ffff:cb00:7107' }, { 'cf-connecting-ip': '64:ff9b::cb00:7107' }, { 'cf-connecting-ip': 'fe80::1%eth0' }, { 'cf-connecting-ip': 'not an address' }, { 'cf-connecting-ip': '' }]
  const clientIpCases: { edgeSecret: boolean; headers: Record<string, string>; clientIp: string; rateKeyForIp: string }[] = []
  for (const edgeSecret of [false, true]) for (const proof of [{}, EDGE] as Record<string, string>[]) for (const set of sets) {
    process.env.EDGE_SECRET = edgeSecret ? STAND_IN.edge : ''
    const headers = { ...set, ...proof }
    const ip = clientIp(new Headers(headers))
    clientIpCases.push({ edgeSecret, headers, clientIp: ip, rateKeyForIp: rateKeyForIp(ip) })
  }
  delete process.env.EDGE_SECRET

  return {
    note: 'Made by scripts/contract/export.ts from the running code; do not edit. appUrl is https://eno.vn, edition marketplace. `headers` are the ones the decision itself sets; security headers (http.json) come on top.',
    edgeSecret: STAND_IN.edge,
    cases,
    clientIp: clientIpCases,
  }
}
