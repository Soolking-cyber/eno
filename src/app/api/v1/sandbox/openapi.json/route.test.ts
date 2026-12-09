import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

/**
 * /api/v1/sandbox/openapi.json (2026-12-10, Netlify AXIS): the sandbox operations cut from the full Partner API document,
 * small enough that a fetch tool reads it whole. The three things that make it worth serving: it is a valid document on its
 * own (every reference resolves inside it), it carries the sandbox and nothing else, and it is the full document's own
 * objects, so the two cannot drift.
 */
type Obj = Record<string, any>
const load = async () => {
  vi.resetModules()
  const full = await import('@/app/api/v1/openapi.json/route')
  const route = await import('./route')
  return { SPEC: full.SPEC as unknown as Obj, SUB: full.SANDBOX_SPEC as Obj, route }
}
beforeEach(() => { vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn'); vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace') })
afterEach(() => vi.unstubAllEnvs())

const isSandboxPath = (p: string) => p === '/sandbox' || p.startsWith('/sandbox/')
const METHODS = new Set(['get', 'put', 'post', 'delete', 'options', 'head', 'patch', 'trace'])
const operations = (doc: Obj) => Object.entries(doc.paths as Obj).flatMap(([p, item]) => Object.entries(item as Obj).filter(([m]) => METHODS.has(m)).map(([m, op]) => ({ path: p, method: m, op: op as Obj })))
/** Every `$ref` string anywhere in a value. */
const refsIn = (v: unknown, out: string[] = []): string[] => {
  if (Array.isArray(v)) v.forEach((x) => refsIn(x, out))
  else if (v && typeof v === 'object') {
    for (const [k, x] of Object.entries(v)) {
      if (k === '$ref' && typeof x === 'string') out.push(x)
      else refsIn(x, out)
    }
  }
  return out
}
const resolve = (doc: Obj, ref: string): unknown => ref.slice(2).split('/').map((s) => s.replace(/~1/g, '/').replace(/~0/g, '~')).reduce<any>((n, k) => n?.[k], doc)

describe('/api/v1/sandbox/openapi.json', () => {
  it('serves the subset as JSON, far smaller than the full document', async () => {
    const { SPEC, SUB, route } = await load()
    const res = route.GET()
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toMatch(/^application\/json/)
    const text = await res.text()
    expect(JSON.parse(text)).toEqual(JSON.parse(JSON.stringify(SUB)))
    // The point of it: a fetch tool that cut the full document off (~220 KB) reads this whole (~46 KB on 2026-12-10, the
    // response objects inline as in the full document). A sandbox operation that grows it past this is worth a look first.
    expect(text.length).toBeLessThan(50_000)
    expect(text.length * 4).toBeLessThan(JSON.stringify(SPEC).length)
  })

  it('is a valid OpenAPI 3.1 document on its own: every $ref resolves inside it, every scheme it requires is declared', async () => {
    const { SUB } = await load()
    expect(SUB.openapi).toBe('3.1.0')
    expect(SUB.info).toMatchObject({ title: expect.stringContaining('sandbox'), version: expect.any(String), description: expect.any(String) })
    expect(SUB.servers[0].url).toBe('https://eno.vn/api/v1')
    const refs = refsIn(SUB)
    expect(refs.length).toBeGreaterThan(0)
    for (const ref of refs) {
      expect(ref, ref).toMatch(/^#\/components\//)
      expect(resolve(SUB, ref), `${ref} resolves`).toBeDefined()
    }
    const ops = operations(SUB)
    const ids = ops.map((o) => o.op.operationId)
    expect(new Set(ids).size).toBe(ops.length)
    for (const { path, method, op } of ops) {
      expect(op.responses, `${method} ${path}`).toBeTruthy()
      for (const req of op.security ?? SUB.security) for (const name of Object.keys(req)) expect(SUB.components.securitySchemes, name).toHaveProperty(name)
    }
    for (const req of SUB.security) for (const name of Object.keys(req)) expect(SUB.components.securitySchemes).toHaveProperty(name)
    // Path templates name only parameters the operation declares.
    for (const { path, op } of ops) {
      for (const [, name] of path.matchAll(/\{([^}]+)\}/g)) expect((op.parameters ?? []).some((p: Obj) => p.in === 'path' && p.name === name), `${path} {${name}}`).toBe(true)
    }
  })

  it('carries the sandbox and nothing else: no live operation, no live credential scheme', async () => {
    const { SUB } = await load()
    expect(Object.keys(SUB.paths).every(isSandboxPath)).toBe(true)
    expect(Object.keys(SUB.components.securitySchemes)).toEqual(['sandboxKey'])
    expect(SUB.security).toEqual([{ sandboxKey: [] }])
    for (const { op } of operations(SUB)) {
      for (const req of op.security) expect(Object.keys(req).every((k) => k === 'sandboxKey')).toBe(true)
    }
    const text = JSON.stringify(SUB)
    // (`POST /oauth/token` is named once, in the shared `Link` header's description, as the one operation without it.)
    for (const live of ['bearerAuth', 'oauth2', 'listings:write', 'tokenUrl', 'eno_live_']) expect(text, live).not.toContain(live)
    // It says how to start, and where the whole document is.
    expect(SUB.info.description).toContain('`createSandboxKey`')
    expect(SUB.info.description).toContain('https://eno.vn/openapi.json')
    // Both sections cut from the full description are there: a renamed heading must not drop one silently.
    for (const h of ['## Sandbox', '## Long-running operations', '## Errors']) expect(SUB.info.description).toContain(h)
    expect(SUB.externalDocs.url).toBe('https://eno.vn/developers#sandbox')
  })

  it('⛔ stays in sync with the full document: the same sandbox paths, and exactly the components they reach, unchanged', async () => {
    const { SPEC, SUB } = await load()
    const fullSandbox = Object.fromEntries(Object.entries(SPEC.paths as Obj).filter(([p]) => isSandboxPath(p)))
    expect(Object.keys(fullSandbox).length).toBe(7)
    expect(SUB.paths).toEqual(fullSandbox)
    expect(SUB.servers).toEqual(SPEC.servers)
    expect(SUB.info.version).toBe(SPEC.info.version)
    // Every component in the subset is the full document's own, and each one is reached from a sandbox path: no extras.
    const reached = new Set(refsIn(SUB))
    for (const [kind, entries] of Object.entries(SUB.components as Obj)) {
      for (const [name, value] of Object.entries(entries as Obj)) {
        expect(value, `${kind}.${name}`).toEqual(SPEC.components[kind][name])
        if (kind !== 'securitySchemes') expect(reached.has(`#/components/${kind}/${name}`), `${kind}.${name} is used`).toBe(true)
      }
    }
    // And the Sandbox section of its description is the full document's, word for word.
    const section = (d: string) => d.split('\n## ').find((s) => s.startsWith('Sandbox\n'))
    expect(section(SUB.info.description)).toBe(section(SPEC.info.description))
  })

  it('⛔ the full document names this one near its top, where a fetch tool that truncates still reads it', async () => {
    const { SPEC } = await load()
    const text = JSON.stringify(SPEC)
    const at = text.indexOf('https://eno.vn/api/v1/sandbox/openapi.json')
    expect(at).toBeGreaterThan(0)
    expect(at).toBeLessThan(10_000)
  })
})
