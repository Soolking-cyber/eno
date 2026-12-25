#!/usr/bin/env bun
// Sends the same requests to two servers and reports every difference that the case file does not explain.
//   bun scripts/contract/run.ts <base A> <base B> <cases.json>… [--only=<text>] [--upstream-a=<url> --upstream-b=<url>]
// A is the server that is right (TypeScript), B the one under test. Exit 0: no unexplained difference; 1: differences; 2: not run.
// Redirects are never followed. What may differ, and why, is written in the case file. rust/contract/README.md has the format.
import { readFileSync } from 'node:fs'
import http from 'node:http'
import https from 'node:https'
import { compare, type Allow, type Answer } from './lib/compare'
import { refusal } from './lib/safety'

export type RunCase = {
  name: string
  method?: string
  path: string
  headers?: Record<string, string>
  body?: string
  /** Send it this often, one after another; only the last answer is compared. */
  repeat?: number
  /** Wait first (a limiter window, a circuit breaker). */
  pauseMs?: number
  /** What the fake upstream answers during this case: service → recorded answer. Both sides must also make the same calls. */
  upstream?: Record<string, string>
  /** How many outside calls A must make, where the point of the case is that it asks, or does not. */
  calls?: number
  /**
   * The service hangs up here, and Bun asks once more if it had used that connection before, so the same call twice in a row counts as
   * one for A. Rust asks our own container once more too ('both'), but a service that counts our questions never ('A').
   */
  repeats?: 'A' | 'both'
  allow?: Allow[]
  /** The status A must answer with, so that two servers failing the same way are not a pass. */
  status: number
}
export type CaseFile = {
  note?: string
  host?: string
  bytes?: boolean
  /** `local.ts` starts the server with a database address that nobody answers at. */
  database?: 'away'
  /** … and without GOOGLE_MAPS_API_KEY. */
  google?: 'no key'
  headers?: Record<string, string>
  allow?: Allow[]
  ignoreHeaders?: { name: string; why: string }[]
  cases: RunCase[]
}

const TIMEOUT_MS = 90_000 // a dev server compiles a route on its first request

export function send(base: string, r: { method: string; path: string; headers: Record<string, string>; body?: string }): Promise<Answer> {
  const u = new URL(base)
  const lib = u.protocol === 'https:' ? https : http
  return new Promise((resolve, reject) => {
    // `path` goes out as written: a URL object would clean it first. No Accept-Encoding, so nothing is compressed.
    const req = lib.request({ hostname: u.hostname.replace(/^\[|\]$/g, ''), port: u.port || undefined, method: r.method, path: r.path, headers: { host: u.host, ...r.headers }, agent: false, timeout: TIMEOUT_MS }, (res) => {
      const chunks: Buffer[] = []
      res.on('data', (c: Buffer) => chunks.push(c))
      res.on('error', reject)
      res.on('end', () => {
        const headers: [string, string][] = []
        for (let i = 0; i < res.rawHeaders.length; i += 2) headers.push([res.rawHeaders[i], res.rawHeaders[i + 1]])
        resolve({ status: res.statusCode ?? 0, headers, body: Buffer.concat(chunks) })
      })
    })
    req.on('timeout', () => req.destroy(new Error(`no answer within ${TIMEOUT_MS / 1000} s`)))
    req.on('error', reject)
    req.end(r.body)
  })
}

async function control(upstream: string, path: string, body?: unknown): Promise<string> {
  const res = await fetch(`${upstream}${path}`, body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) })
  if (!res.ok) throw new Error(`fake upstream ${path}: ${res.status} ${await res.text()}`)
  return res.text()
}

export type Target = { base: string; upstream?: string }
export type Result = { name: string; differences: string[] }

/** What one server answered to one case, or why it did not. */
type Taken = { answer: Answer; calls: string } | { failed: string }

const full = (file: CaseFile, c: RunCase) => ({ method: c.method ?? 'GET', path: c.path, headers: { ...(file.host ? { host: file.host } : {}), ...file.headers, ...c.headers }, body: c.body, repeat: c.repeat, upstream: c.upstream })

function guardRun(targets: Target[], file: CaseFile, cases: RunCase[]): void {
  const no = targets.flatMap((t) => cases.flatMap((c) => refusal(t.base, full(file, c)) ?? (c.upstream && !t.upstream ? `${c.name}: needs --upstream-a and --upstream-b` : [])))
  if (no.length) throw new Refused(no)
}

async function take(t: Target, file: CaseFile, c: RunCase): Promise<Taken> {
  try {
    if (t.upstream) await control(t.upstream, '/__scenario', c.upstream ?? {})
    const r = full(file, c)
    let answer = await send(t.base, r)
    for (let i = 1; i < (c.repeat ?? 1); i++) answer = await send(t.base, r)
    return { answer, calls: t.upstream ? await control(t.upstream, '/__calls') : '' }
  } catch (e) {
    return { failed: (e as Error).message }
  }
}

const pause = (c: RunCase) => new Promise((r) => setTimeout(r, c.pauseMs ?? 0))

/** Asks one server every case, for a comparison later: the two servers then need not run at the same time. */
export async function collect(t: Target, file: CaseFile): Promise<Taken[]> {
  guardRun([t], file, file.cases)
  const out: Taken[] = []
  for (const c of file.cases) { await pause(c); out.push(await take(t, file, c)) }
  return out
}

export function judge(file: CaseFile, c: RunCase, x: Taken, y: Taken): Result {
  const failed = [x, y].flatMap((s, i) => ('failed' in s ? [`${'AB'[i]} did not answer: ${s.failed}`] : []))
  if ('failed' in x || 'failed' in y) return { name: c.name, differences: failed }
  const differences = compare(x.answer, y.answer, { allow: [...(file.allow ?? []), ...(c.allow ?? [])], ignoreHeaders: file.ignoreHeaders ?? [], bytes: file.bytes ?? false })
  if (x.answer.status !== c.status) differences.unshift(`the case expects status ${c.status} from A, A answered ${x.answer.status}: ${x.answer.body.toString('utf8').slice(0, 200)}`)
  const once = (calls: string) => (calls ? JSON.stringify((JSON.parse(calls) as string[]).filter((call, i, all) => call !== all[i - 1])) : calls)
  ;[x, y] = [{ ...x, calls: c.repeats ? once(x.calls) : x.calls }, { ...y, calls: c.repeats === 'both' ? once(y.calls) : y.calls }]
  const asked = x.calls ? (JSON.parse(x.calls) as string[]).length : 0
  if (c.calls !== undefined && asked !== c.calls) differences.push(`the case expects ${c.calls} outside calls from A, A made ${asked}`)
  if (x.calls !== y.calls) differences.push(`calls to outside services\n      A: ${x.calls}\n      B: ${y.calls}`)
  return { name: c.name, differences }
}

export async function runFile(a: Target, b: Target, file: CaseFile, only = ''): Promise<Result[]> {
  const cases = file.cases.filter((c) => c.name.includes(only))
  guardRun([a, b], file, cases)
  const results: Result[] = []
  for (const c of cases) {
    await pause(c)
    const [x, y] = await Promise.all([take(a, file, c), take(b, file, c)])
    results.push(judge(file, c, x, y))
  }
  return results
}

/** Prints the results; the number of cases with an unexplained difference. */
export function report(name: string, results: Result[]): number {
  console.log(`\n${name}`)
  for (const r of results) {
    console.log(`  ${r.differences.length ? '✗' : '✓'} ${r.name}`)
    for (const d of r.differences) console.log(`    · ${d}`)
  }
  return results.filter((r) => r.differences.length).length
}

export class Refused extends Error {
  constructor(readonly reasons: string[]) { super(reasons.join('\n')) }
}

export function checkFile(name: string, f: CaseFile): string[] {
  const bad: string[] = []
  const names = new Set<string>()
  const known = new Set(['name', 'method', 'path', 'headers', 'body', 'repeat', 'pauseMs', 'upstream', 'calls', 'repeats', 'allow', 'status'])
  if (!Array.isArray(f.cases) || !f.cases.length) return [`${name}: no cases`]
  const rules = (where: string, list: Allow[] = []) => {
    for (const r of list) if (!r.why || !(r.at === 'text' ? r.pattern : r.as)) bad.push(`${where}: an allowance needs \`at\`, a \`why\`, and \`as\` (or \`pattern\` for text)`)
  }
  rules(name, f.allow)
  for (const h of f.ignoreHeaders ?? []) if (!h.why) bad.push(`${name}: ignoring ${h.name} needs a \`why\``)
  for (const c of f.cases) {
    if (names.has(c.name)) bad.push(`${name}: two cases are called ${c.name}`)
    names.add(c.name)
    if (!c.name || !c.path?.startsWith('/') || !Number.isInteger(c.status)) bad.push(`${name}: ${c.name}: needs a name, a path and a status`)
    for (const k of Object.keys(c)) if (!known.has(k)) bad.push(`${name}: ${c.name}: unknown field ${k}`)
    if (c.repeats && c.repeats !== 'A' && c.repeats !== 'both') bad.push(`${name}: ${c.name}: \`repeats\` is A or both`)
    rules(`${name}: ${c.name}`, c.allow)
  }
  return bad
}

if (import.meta.main) {
  const args = process.argv.slice(2)
  const flag = (n: string) => args.find((a) => a.startsWith(`--${n}=`))?.slice(n.length + 3)
  const unknown = args.filter((a) => a.startsWith('--') && !/^--(?:only|upstream-a|upstream-b)=/.test(a))
  const [baseA, baseB, ...files] = args.filter((a) => !a.startsWith('--'))
  if (!files.length || unknown.length) {
    console.error(`${unknown.length ? `unknown option ${unknown.join(' ')}\n` : ''}usage: bun scripts/contract/run.ts <base A> <base B> <cases.json>… [--only=<text>] [--upstream-a=<url> --upstream-b=<url>]`)
    process.exit(2)
  }
  let ran = 0, red = 0
  try {
    const loaded = files.map((f) => ({ name: f, file: JSON.parse(readFileSync(f, 'utf8')) as CaseFile }))
    const bad = loaded.flatMap((l) => checkFile(l.name, l.file))
    if (bad.length) throw new Refused(bad)
    for (const { name, file } of loaded) {
      const results = await runFile({ base: baseA, upstream: flag('upstream-a') }, { base: baseB, upstream: flag('upstream-b') }, file, flag('only'))
      ran += results.length
      red += report(name, results)
    }
  } catch (e) {
    console.error(e instanceof Refused ? `refused, nothing more was sent:\n${e.reasons.map((r) => `  ${r}`).join('\n')}` : e)
    process.exit(2)
  }
  if (!ran) { console.error('no case matched'); process.exit(2) }
  console.log(`\n${ran - red} of ${ran} equal${red ? `, ${red} with unexplained differences` : ''}`)
  process.exit(red ? 1 : 0)
}
