import { parseJson, show, type Json } from './json'

export type Answer = { status: number; headers: [string, string][]; body: Buffer }

/** What a value that may differ must look like on BOTH sides. There is no "anything goes". */
export type Shape = 'iso-time' | 'http-date' | 'unix-seconds' | 'uuid' | 'integer'
const SHAPES: Record<Shape, RegExp> = {
  'iso-time': /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/,
  'http-date': /^(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), \d\d [A-Z][a-z]{2} \d{4} \d\d:\d\d:\d\d GMT$/,
  'unix-seconds': /^1\d{9}$/,
  uuid: /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i,
  integer: /^-?\d+$/,
}
/**
 * One explained difference. `at`: `$.updated`, `$.rows[*].id` (JSON body), `header:<name>`, `cookie:<name>` (its value only).
 * For a text body, `at: "text"` with a `pattern`: every match, on both sides, is read as the same.
 */
export type Allow = { at: string; as?: Shape | 'short-browser-life'; pattern?: string; why: string }
/**
 * `header:cache-control` as Rust sends it in its first weeks: at most a minute in a browser and nothing stale there. What A says goes to
 * the edge in a header of Cloudflare's own. Only exactly that is allowed, both together.
 */
export const shortBrowserLife = (value: string): string =>
  value.replace(/(^|, )max-age=(\d+)/, (_all, before: string, secs: string) => `${before}max-age=${Math.min(60, Number(secs))}`).replace(/, stale-while-revalidate=\d+/, '')
const EDGE_ONLY = 'cloudflare-cdn-cache-control'
export type Rules = { allow: Allow[]; ignoreHeaders: { name: string; why: string }[]; bytes: boolean }

/** Set by the connection or by whatever stands in front of the server, never by a route. */
export const TRANSPORT = new Set(['date', 'connection', 'keep-alive', 'transfer-encoding', 'content-length', 'server', 'alt-svc', 'cf-ray', 'cf-cache-status', 'nel', 'report-to', 'server-timing', 'speculation-rules'])

const cut = (s: string) => (s.length > 200 ? `${s.slice(0, 200)}… (${s.length} characters)` : s)

export function compare(a: Answer, b: Answer, rules: Rules): string[] {
  const out: string[] = []
  const diff = (where: string, x: string, y: string) => out.push(`${where}\n      A: ${cut(x)}\n      B: ${cut(y)}`)
  if (a.status !== b.status) diff('status', String(a.status), String(b.status))
  headers(a, b, rules, diff)
  cookies(a, b, rules, diff)
  body(a, b, rules, diff)
  return out
}

type Diff = (where: string, a: string, b: string) => void
const allowed = (rules: Rules, at: string, a: string, b: string): boolean =>
  rules.allow.some((r) => matches(r.at, at) && r.as !== undefined && (r.as === 'short-browser-life' ? b === shortBrowserLife(a) : SHAPES[r.as].test(a) && SHAPES[r.as].test(b)))

function matches(rule: string, at: string): boolean {
  const re = rule.split('[*]').map((s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('\\[\\d+\\]')
  return new RegExp(`^${re}$`).test(at)
}

function headers(a: Answer, b: Answer, rules: Rules, diff: Diff): void {
  const skip = new Set(rules.ignoreHeaders.map((h) => h.name.toLowerCase()))
  const read = (x: Answer) => {
    const m = new Map<string, string>()
    for (const [k, v] of x.headers) {
      const n = k.toLowerCase()
      if (n === 'set-cookie' || TRANSPORT.has(n) || skip.has(n)) continue
      m.set(n, m.has(n) ? `${m.get(n)}, ${v}` : v)
    }
    return m
  }
  const x = read(a), y = read(b)
  const life = x.get('cache-control'), short = rules.allow.some((r) => r.as === 'short-browser-life') && life !== undefined && y.get('cache-control') !== life
  const edgeOnly = short ? life : undefined
  if (edgeOnly !== undefined && !y.has(EDGE_ONLY)) diff(`header ${EDGE_ONLY}`, `(absent, and B shortened) ${edgeOnly}`, '(absent)')
  for (const n of [...new Set([...x.keys(), ...y.keys()])].sort()) {
    const p = x.get(n), q = y.get(n)
    if (n === EDGE_ONLY && p === undefined && q !== undefined && edgeOnly !== undefined && q === edgeOnly) continue
    if (p === q || (p !== undefined && q !== undefined && allowed(rules, `header:${n}`, p, q))) continue
    diff(`header ${n}`, p ?? '(absent)', q ?? '(absent)')
  }
}

function cookies(a: Answer, b: Answer, rules: Rules, diff: Diff): void {
  const read = (x: Answer) => x.headers.filter(([k]) => k.toLowerCase() === 'set-cookie').map(([, v]) => {
    const [pair, ...attrs] = v.split(/;\s*/)
    const eq = pair.indexOf('=')
    return { name: pair.slice(0, eq), value: pair.slice(eq + 1), attrs: attrs.map((t) => t.replace(/^[^=]+/, (n) => n.toLowerCase())).sort().join('; '), raw: v }
  })
  const x = read(a), y = read(b)
  // The order counts: with two cookies of one name the browser keeps the last.
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const p = x[i], q = y[i]
    if (!p || !q || p.name !== q.name) { diff(`set-cookie #${i + 1}`, p?.raw ?? '(absent)', q?.raw ?? '(absent)'); continue }
    if (p.attrs !== q.attrs) diff(`set-cookie ${p.name}, attributes`, p.attrs, q.attrs)
    if (p.value !== q.value && !allowed(rules, `cookie:${p.name}`, p.value, q.value)) diff(`set-cookie ${p.name}, value`, p.value, q.value)
  }
}

const isJson = (x: Answer) => /^application\/(?:[\w.-]+\+)?json\b/i.test(x.headers.find(([k]) => k.toLowerCase() === 'content-type')?.[1] ?? '')

function body(a: Answer, b: Answer, rules: Rules, diff: Diff): void {
  if (a.body.equals(b.body)) return
  if (isJson(a) && isJson(b) && a.body.length && b.body.length) {
    let x: Json, y: Json
    try { x = parseJson(a.body.toString('utf8')) } catch (e) { return diff('body', (e as Error).message, b.body.toString('utf8')) }
    try { y = parseJson(b.body.toString('utf8')) } catch (e) { return diff('body', a.body.toString('utf8'), (e as Error).message) }
    let n = 0
    const each: Diff = (w, p, q) => { if (++n <= 20) diff(w, p, q) }
    json(x, y, '$', rules, each)
    if (n > 20) diff('body', `${n - 20} more differences`, 'not shown')
    if (n === 0 && rules.bytes && !rules.allow.some((r) => r.at.startsWith('$'))) firstByte(a.body, b.body, diff, 'body: same JSON, written differently,')
    return
  }
  let p = a.body, q = b.body
  const masks = rules.allow.filter((r) => r.at === 'text' && r.pattern)
  if (masks.length) {
    const mask = (t: Buffer) => Buffer.from(masks.reduce((s, m) => s.replace(new RegExp(m.pattern as string, 'g'), '⟨allowed⟩'), t.toString('utf8')))
    p = mask(p); q = mask(q)
    if (p.equals(q)) return
  }
  firstByte(p, q, diff, 'body')
}

function firstByte(a: Buffer, b: Buffer, diff: Diff, what: string): void {
  let i = 0
  while (i < a.length && a[i] === b[i]) i++
  const line = a.subarray(0, i).toString('utf8').split('\n').length
  const near = (x: Buffer) => (i >= x.length ? '(ends)' : JSON.stringify(x.subarray(Math.max(0, i - 30), i + 60).toString('utf8')))
  diff(`${what} at byte ${i} (line ${line}); lengths ${a.length} and ${b.length}`, near(a), near(b))
}

function json(a: Json, b: Json, at: string, rules: Rules, diff: Diff): void {
  if (a.t !== b.t) return diff(at, show(a), show(b))
  if (a.t === 'object' && b.t === 'object') {
    const ka = a.entries.map(([k]) => k), kb = b.entries.map(([k]) => k)
    const key = (k: string) => (/^[A-Za-z_]\w*$/.test(k) ? `${at}.${k}` : `${at}[${JSON.stringify(k)}]`)
    const find = (o: typeof a, k: string) => o.entries.find(([n]) => n === k)?.[1]
    const inOrder = ka.length === kb.length && ka.every((k, i) => k === kb[i])
    if (inOrder) return a.entries.forEach(([k, v], i) => json(v, b.entries[i][1], key(k), rules, diff))
    let missing = false
    for (const k of new Set([...ka, ...kb])) {
      const v = find(a, k), w = find(b, k)
      if (v && w) json(v, w, key(k), rules, diff)
      else { missing = true; diff(key(k), v ? show(v) : '(absent)', w ? show(w) : '(absent)') }
    }
    if (!missing) diff(`${at}, key order`, ka.join(', '), kb.join(', '))
    return
  }
  if (a.t === 'array' && b.t === 'array') {
    if (a.items.length !== b.items.length) diff(`${at}, length`, String(a.items.length), String(b.items.length))
    for (let i = 0; i < Math.min(a.items.length, b.items.length); i++) json(a.items[i], b.items[i], `${at}[${i}]`, rules, diff)
    return
  }
  const text = (v: Json) => (v.t === 'string' ? v.value : show(v))
  const equal = a.t === 'number' && b.t === 'number' ? Object.is(a.value, b.value) : show(a) === show(b)
  if (!equal && !allowed(rules, at, text(a), text(b))) diff(at, show(a), show(b))
}
