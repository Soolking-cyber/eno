/**
 * A SMALLER OPENAPI DOCUMENT CUT FROM THE FULL ONE (2026-12-10, Netlify AXIS: a Claude agent's fetch tool cut the 221 KB
 * Partner API document off before its /sandbox paths). `openapiSubset` keeps the chosen paths exactly as the full document
 * has them, plus every component they reach through a `$ref` (followed transitively) and every security scheme they name,
 * so the subset cannot drift from the source: there is no second copy to edit. Pure and synchronous: it runs once, when
 * the route module loads.
 */
type Obj = Record<string, unknown>

const REF_RE = /^#\/components\/([^/]+)\/([^/]+)$/
const unescape = (s: string) => s.replace(/~1/g, '/').replace(/~0/g, '~')

/** Every `#/components/<kind>/<name>` that `value` reaches, followed through the components themselves. */
export function reachableComponents(value: unknown, components: Record<string, Obj>): Record<string, Obj> {
  const out: Record<string, Obj> = {}
  const seen = new Set<string>()
  const walk = (v: unknown): void => {
    if (Array.isArray(v)) {
      v.forEach(walk)
      return
    }
    if (!v || typeof v !== 'object') return
    for (const [k, x] of Object.entries(v as Obj)) {
      if (k === '$ref' && typeof x === 'string') {
        const m = REF_RE.exec(x)
        if (!m || seen.has(x)) continue
        seen.add(x)
        const [kind, name] = [unescape(m[1]), unescape(m[2])]
        const target = components[kind]?.[name]
        if (target === undefined) throw new Error(`openapiSubset: ${x} names no component`)
        ;(out[kind] ??= {})[name] = target
        walk(target)
      } else {
        walk(x)
      }
    }
  }
  walk(value)
  return out
}

/** The security scheme names each operation's `security` (and the root `security`) requires. */
function schemeNames(paths: Obj, rootSecurity: Obj[]): Set<string> {
  const names = new Set<string>()
  const add = (reqs: unknown) => {
    if (Array.isArray(reqs)) for (const r of reqs) for (const n of Object.keys((r ?? {}) as Obj)) names.add(n)
  }
  add(rootSecurity)
  for (const item of Object.values(paths)) for (const op of Object.values((item ?? {}) as Obj)) add((op as Obj | null)?.security)
  return names
}

export type SubsetOptions = {
  /** The subset's own `info` (title, description); `version` stays the full document's. */
  info: { title: string; summary?: string; description: string }
  /** The root fallback `security`: the full document's names schemes the subset may not carry. */
  security: Obj[]
  externalDocs?: { description: string; url: string }
}

/** The paths `keep` accepts, with the components and security schemes they use; everything else from `spec` is left out. */
export function openapiSubset(spec: Obj, keep: (path: string) => boolean, opts: SubsetOptions): Obj {
  const allPaths = (spec.paths ?? {}) as Obj
  const paths = Object.fromEntries(Object.entries(allPaths).filter(([p]) => keep(p)))
  const components = (spec.components ?? {}) as Record<string, Obj>
  const reached = reachableComponents(paths, components)
  const allSchemes = (components.securitySchemes ?? {}) as Obj
  const securitySchemes: Obj = {}
  for (const n of schemeNames(paths, opts.security)) {
    if (!(n in allSchemes)) throw new Error(`openapiSubset: security scheme ${n} is not in the document`)
    securitySchemes[n] = allSchemes[n]
  }
  // Component kinds in the source document's order, so the subset reads like the full document.
  const ordered: Obj = {}
  for (const kind of Object.keys(components)) {
    if (kind === 'securitySchemes' && Object.keys(securitySchemes).length) ordered[kind] = securitySchemes
    else if (reached[kind]) ordered[kind] = Object.fromEntries(Object.keys(components[kind]).filter((n) => n in reached[kind]).map((n) => [n, reached[kind][n]]))
  }
  const info = spec.info as Obj
  return {
    openapi: spec.openapi,
    info: { title: opts.info.title, version: info.version, ...(opts.info.summary ? { summary: opts.info.summary } : {}), description: opts.info.description, ...(info.contact ? { contact: info.contact } : {}) },
    servers: spec.servers,
    ...(opts.externalDocs ? { externalDocs: opts.externalDocs } : {}),
    security: opts.security,
    components: ordered,
    paths,
  }
}

/** The `## <heading>` block of a Markdown description, up to the next `## `, or null when it is not there. */
export function markdownSection(description: string, heading: string): string | null {
  const lines = description.split('\n')
  const start = lines.indexOf(`## ${heading}`)
  if (start < 0) return null
  const end = lines.findIndex((l, i) => i > start && l.startsWith('## '))
  return lines.slice(start, end < 0 ? undefined : end).join('\n').trimEnd()
}
