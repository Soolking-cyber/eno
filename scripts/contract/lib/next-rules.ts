// next.config's redirects and rewrites, matched by the functions Next's server itself uses (resolve-routes.js), not by
// next/experimental/testing: that helper throws on a path its own two matchers disagree about.
import { buildCustomRoute } from 'next/dist/server/lib/router-utils/filesystem'
import { matchHas, prepareDestination } from 'next/dist/shared/lib/router/utils/prepare-destination'
import { getRedirectStatus, modifyRouteRegex } from 'next/dist/lib/redirect-status'
import { pathToRegexp, type Key } from 'next/dist/compiled/path-to-regexp'
import * as pageInfo from 'next/dist/build/analysis/get-page-static-info'
import { normalizeRepeatedSlashes } from 'next/dist/shared/lib/utils'

export type Rule = { source: string; destination: string; has?: unknown[]; missing?: unknown[]; permanent?: boolean; statusCode?: number; internal?: boolean }
export type Request = { url: string; headers: Record<string, string> }

/** The rule Next adds by itself (lib/load-custom-routes.js) while next.config leaves `trailingSlash` alone. */
export const TRAILING_SLASH: Rule = { source: '/:path+/', destination: '/:path+', permanent: true, internal: true }

type Built = { match: (path: string) => false | Record<string, unknown> }
const built = new Map<Rule, Built>()

/** The first rule that takes the request, with the address it leads to: `/path?query`, or absolute when the rule names a host. */
export function firstMatch(rules: Rule[], kind: 'redirect' | 'rewrite', req: Request): { to: string; status: number } | null {
  const u = new URL(req.url)
  const query: Record<string, string | string[]> = {}
  for (const k of new Set(u.searchParams.keys())) { const all = u.searchParams.getAll(k); query[k] = all.length > 1 ? all : all[0] }
  for (const rule of rules) {
    let b = built.get(rule)
    if (!b) built.set(rule, b = buildCustomRoute(kind, rule as never) as unknown as Built)
    let params = b.match(u.pathname)
    if (params && (rule.has || rule.missing)) {
      const has = matchHas({ headers: req.headers, cookies: {} } as never, query, rule.has as never, rule.missing as never)
      params = has ? { ...params, ...has } : false
    }
    if (!params) continue
    const { parsedDestination: d } = prepareDestination({ appendParamsToQuery: false, destination: rule.destination, params: params as never, query: query as never })
    // The query goes on as the visitor wrote it unless the rule adds to it.
    const own = Object.keys(d.query).some((k) => !(k in query))
    const search = own ? `?${new URLSearchParams(d.query as Record<string, string>)}` : u.search
    const path = `${kind === 'redirect' ? normalizeRepeatedSlashes(d.pathname ?? '') : d.pathname}${search}`
    return { to: d.hostname ? `${d.protocol}//${d.hostname}${path}` : path, status: getRedirectStatus(rule as never) }
  }
  return null
}

export const repeatedSlashes = (path: string): string | null => (/\\|\/\//.test(path.split('?')[0]) ? normalizeRepeatedSlashes(path) : null)

/** A rule with the expression Next's server compiles from its source (filesystem.js buildCustomRoute); it matches without regard to case. */
export function withRegex<T extends { source: string }>(kind: 'header' | 'redirect' | 'rewrite', rule: T): T & { regex: string; params: string[] } {
  // What eno-guard does not read must not reach it unseen.
  const { statusCode, has = [], missing = [] } = rule as Partial<Rule>
  const valued = [...has, ...missing].some((c) => (c as { type: string; value?: string }).type === 'query' && (c as { value?: string }).value !== undefined)
  if (statusCode !== undefined || valued) throw new Error(`${rule.source}: a statusCode, or a query condition with a value, is not in rust/crates/eno-guard yet`)
  const keys: Key[] = []
  const { source } = pathToRegexp(rule.source, keys, { delimiter: '/', sensitive: false, strict: true })
  return { ...rule, regex: modifyRouteRegex(source, kind === 'redirect' ? ['/_next'] : undefined), params: keys.map((k) => String(k.name)) }
}

// Next exports it, but not in its types.
const { getMiddlewareMatchers } = pageInfo as unknown as { getMiddlewareMatchers: (matcher: unknown, config: object) => { regexp: string; has?: unknown[] }[] }

/** The proxy's `config.matcher` as the server runs it; these do look at case. */
export const matcherRegexes = (matcher: unknown) => getMiddlewareMatchers(matcher, {}).map(({ regexp, has }) => ({ regex: regexp, ...(has ? { has } : {}) }))
