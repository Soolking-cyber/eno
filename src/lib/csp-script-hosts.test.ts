/**
 * The CSP's report-only twin (next.config.ts `cspEvalProbe`) is the enforced script-src minus 'unsafe-eval' and nothing else.
 * Both read ONE host list: a host added to only one of them made Chrome log a report-only violation on every page that loads
 * it (news.google.com's publisher.js, 2026-11-30) — a DevTools Issue, which Lighthouse counts against Best Practices.
 */
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

const config = readFileSync('next.config.ts', 'utf8')
const scriptSrcLines = [...config.matchAll(/^\s*"script-src [^\n]*$/gm)].map((m) => m[0].trim())

describe('CSP script-src host list', () => {
  it('the enforced policy and the report-only probe are the only script-src directives, and both use scriptHosts', () => {
    expect(scriptSrcLines).toEqual([
      `"script-src 'self' 'unsafe-inline' 'unsafe-eval' 'wasm-unsafe-eval'" + scriptHosts,`,
      `"script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'" + scriptHosts,`,
    ])
  })
  it('scriptHosts carries every script host the features need, including news.google.com', () => {
    const def = /const scriptHosts = ([^;]+);/.exec(config)?.[1] ?? ''
    for (const part of ['https://www.googletagmanager.com', 'https://challenges.cloudflare.com', 'clarityScript', 'gsiScript', 'adsenseScript', 'preferredSource']) {
      expect(def).toContain(part)
    }
  })
})
