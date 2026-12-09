import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { SPEC } from '@/app/api/v1/openapi.json/route'
import { DOC_PATHS } from '@/lib/api/discovery-links'
import { checkSandboxListing } from '@/lib/api/sandbox'

/**
 * /developers#sandbox lists every sandbox route, the create's required fields, a create example and the short sandbox
 * OpenAPI document (2026-12-10, Netlify AXIS: an agent writing a client from the docs alone found only the key flow there).
 * Read as source text, like the other developer-page tests: the pages render Header/Footer, which this suite does not mount.
 */
const DEV = readFileSync(fileURLToPath(new URL('../page.tsx', import.meta.url)), 'utf8')
const SANDBOX_PAGE = readFileSync(fileURLToPath(new URL('./page.tsx', import.meta.url)), 'utf8')
const SECTION = (() => {
  const from = DEV.indexOf('<section id="sandbox"')
  return DEV.slice(from, DEV.indexOf('</section>', from))
})()

describe('/developers#sandbox', () => {
  it('lists every sandbox operation the OpenAPI document has below the service document, the key route included', () => {
    expect(SECTION.length).toBeGreaterThan(0)
    const paths = (SPEC as unknown as { paths: Record<string, Record<string, unknown>> }).paths
    const ops = Object.entries(paths)
      .filter(([p]) => p.startsWith('/sandbox/'))
      .flatMap(([p, item]) => Object.keys(item).map((m) => `${m.toUpperCase()} ${p.slice('/sandbox'.length)}`))
    expect(ops.length).toBe(8)
    for (const op of ops) expect(SECTION, op).toContain(op)
  })

  it('names the create\'s required fields, with the categories rendered from the fixture the route checks against', () => {
    for (const field of ['categorySlug', 'title', 'price']) expect(SECTION).toContain(`<C>${field}</C>`)
    expect(SECTION).toContain('{SANDBOX_CATEGORIES.map((c) => c.slug)')
    expect(SECTION).toContain('Nothing is stored')
    expect(SECTION).toContain('(404)')
  })

  it('its create example is a body the sandbox accepts', () => {
    const body = /curl -X POST \$\{BASE\}\/sandbox\/listings[\s\S]*?-d '([^']+)'/.exec(SECTION)?.[1]
    expect(body).toBeTruthy()
    expect(checkSandboxListing(JSON.parse(body!), false)).toMatchObject({ ok: true })
  })

  it('links the sandbox-only OpenAPI document, a real route; so does the sandbox page', () => {
    expect(DOC_PATHS.sandboxOpenapi).toBe('/api/v1/sandbox/openapi.json')
    expect(existsSync(join(process.cwd(), 'src/app', DOC_PATHS.sandboxOpenapi, 'route.ts'))).toBe(true)
    expect(SECTION).toContain('href={DOC_PATHS.sandboxOpenapi}')
    expect(SANDBOX_PAGE).toContain('href={DOC_PATHS.sandboxOpenapi}')
  })
})
