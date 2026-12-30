import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import http from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join, matchesGlob } from 'node:path'
import { anyGroupOn } from './ci'
import { compare, type Answer, type Rules } from './lib/compare'
import { limitDrift, namedInRust, takePageLists } from './lib/content'
import { baseEnv, OUT, ROOT } from './lib/env'
import { parseJson, show } from './lib/json'
import { withRegex } from './lib/next-rules'
import { isLive, refusal } from './lib/safety'
import { edgeExemptions, limitSites, parseText, type LimitSite } from './lib/source'
import { fingerprint, fingerprintOf, rustPaths } from './lib/sources'
import { startUpstream } from './lib/upstream'
import { checkFile, Refused, runFile, type CaseFile } from './run'

const read = <T>(f: string) => JSON.parse(readFileSync(`${OUT}/${f}`, 'utf8')) as T
const script = (file: string, ...args: string[]) => spawnSync(process.execPath, ['--no-env-file', `scripts/contract/${file}`, ...args], { cwd: ROOT, encoding: 'utf8', env: baseEnv() })
const tmp = mkdtempSync(join(tmpdir(), 'eno-contract-test-'))
afterAll(() => rmSync(tmp, { recursive: true, force: true }))

/** A limit of a bucket no Rust file names today, and the same with another number: which ones are left changes with every ported route. */
function unusedLimit(): [string, string] {
  const rust = namedInRust()
  for (const [site, head, bucket, limit] of readFileSync(`${OUT}/rate-limits.json`, 'utf8').matchAll(/("bucket":"([^"]+)","key":"[^"]*","limit":)(\d+)/g)) {
    if (!rust.has(bucket)) return [site, `${head}${Number(limit) + 1}`]
  }
  throw new Error('Rust names every limit: this case can go')
}

describe('the committed contract', () => {
  it('says what the code does', () => {
    const r = script('export.ts', '--check')
    expect(r.stderr).toBe('')
    expect(r.status).toBe(0)
  }, 180_000)

  const checkWith = (file: string, from: string | RegExp, to: string, ...args: string[]) => {
    cpSync(OUT, tmp, { recursive: true })
    const text = readFileSync(join(tmp, file), 'utf8')
    const changed = text.replace(from, to)
    expect(changed, file).not.toBe(text)
    writeFileSync(join(tmp, file), changed)
    return script('export.ts', '--check', `--dir=${tmp}`, ...args)
  }

  it('a file that no address of the Rust service reads yet is a note, and an error with --strict', () => {
    const change = ['vn-banks.json', '[', '["changed",'] as const
    const r = checkWith(...change)
    expect(r.stdout).toContain('vn-banks.json: differs from the code')
    expect(r.status, r.stderr).toBe(0)
    const strict = checkWith(...change, '--strict')
    expect(strict.stderr).toContain('vn-banks.json differs from the code')
    expect(strict.status).toBe(1)
  }, 180_000)
  it('a group that is on must say which files its routes read', () => {
    const routes = join(tmp, 'routes-new.toml')
    writeFileSync(routes, `${readFileSync(`${ROOT}/rust/routes.toml`, 'utf8')}\n[[group]]\nname = "a-new-group"\non = true\n`)
    const r = script('export.ts', '--check', `--routes=${routes}`)
    expect(r.stderr).toContain('the group a-new-group is on')
    expect(r.status).toBe(1)
  }, 180_000)

  it.each([
    ['guard.json', '"access-control-max-age": "86400"', '"access-control-max-age": "3600"'],
    ['http.json', '"value":"www.eno.vn"', '"value":"ww.eno.vn"'],
    ['errors.json', 'payload_too_large', 'payload_large'],
    ['rate-limits.json', '"bucket":"geocode-search","key":"rateKeyForIp(clientIp(req))","limit":20', '"bucket":"geocode-search","key":"rateKeyForIp(clientIp(req))","limit":21'],
    ['documents.json', '"status":200', '"status":201'],
    ['geo.json', 'Bến Thành', 'Ben Thành'],
    ['geo-cases.json', '"radiusM', '"radiusKm'],
    ['sources.json', /("src\/lib\/geo-boundary\.ts": ?")\w+/g, '$1changed'],
  ])('--check fails on a changed rule and names the file: %s', (file, from, to) => {
    const r = checkWith(file, from, to)
    expect(r.status).toBe(1)
    expect(r.stderr.match(/✗ /g)).toHaveLength(1)
    expect(r.stderr).toContain(file)
  }, 180_000)

  it('says which Rust files follow a changed library file', () => {
    const r = checkWith('sources.json', /("src\/lib\/geo-boundary\.ts": ?")\w+/g, '$1changed')
    expect(r.stderr).toContain('src/lib/geo-boundary.ts changed: rust/crates/eno-geo/src/boundaries.rs, rust/crates/eno-geo/src/ward_areas.rs, rust/crates/eno-geo/src/boundary.rs must do the same')
  }, 180_000)

  it('is checked on every push, whatever file changed: no path filter names all it is made from', () => {
    const ci = readFileSync(`${ROOT}/.github/workflows/ci.yml`, 'utf8')
    expect(ci).toMatch(/^on:\n  push:\n    branches: \[main\]\n  pull_request:\n    branches: \[main\]\n\n/m)
    expect(ci).toMatch(/^        run: bun scripts\/contract\/ci\.ts$/m)
    // Or this test would not run when somebody takes that step out.
    expect(readFileSync(`${ROOT}/.github/workflows/rust.yml`, 'utf8')).toMatch(/^      - '\.github\/workflows\/ci\.yml'$[^]*^      - run: bun scripts\/contract\/export\.ts --check$/m)
  })

  it('rust.yml runs for every file the contract is taken from', () => {
    const yml = readFileSync(`${ROOT}/.github/workflows/rust.yml`, 'utf8')
    const filter = yml.slice(yml.indexOf('paths: &paths'), yml.indexOf('pull_request:')).match(/(?<=^ +- ')[^']+/gm)!
    // As GitHub reads it: the last pattern that fits decides.
    const runs = (file: string) => filter.reduce((on, p) => (matchesGlob(file, p.replace(/^!/, '')) ? !p.startsWith('!') : on), false)
    const sources = JSON.parse(readFileSync(`${ROOT}/rust/contract/sources.json`, 'utf8')) as Record<string, { files: Record<string, string> }>
    const files = [...new Set(Object.values(sources).flatMap((s) => Object.keys(s.files).map((f) => f.split('#')[0]))), 'src/data/vn-units.json']
    expect(files.length).toBeGreaterThan(20)
    expect(files.filter((f) => !runs(f))).toEqual([])
    expect(runs('src/lib/guides/content.ts') || runs('docs/x.md')).toBe(false)
  })

  it('in ci.yml a difference is a warning while no group is on, and an error from the first one', () => {
    checkWith('sources.json', /("src\/lib\/geo-boundary\.ts": ?")\w+/g, '$1changed')
    const routes = readFileSync(`${ROOT}/rust/routes.toml`, 'utf8').replace(/^on = true$/gm, 'on = false')
    const ci = (toml: string) => {
      writeFileSync(join(tmp, 'routes.toml'), toml)
      const r = script('ci.ts', `--dir=${tmp}`, `--routes=${join(tmp, 'routes.toml')}`)
      return { status: r.status, note: r.stdout.split('\n').filter((l) => l.startsWith('::')) }
    }
    const off = ci(routes)
    expect(off.status).toBe(0)
    expect(off.note).toHaveLength(1)
    expect(off.note[0]).toMatch(/^::warning .*Run: bun scripts\/contract\/export\.ts%0A.*geo-boundary\.ts changed: .*TypeScript upgrade/)
    const on = ci(routes.replace(/on = false(?![^]*on = false)/, 'on = true'))
    expect(on.status).toBe(1)
    expect(on.note).toHaveLength(1)
    expect(on.note[0]).toMatch(/^::error .*Run: bun scripts\/contract\/export\.ts%0A/)
  }, 180_000)

  it('takes a group for off only if the file says so', () => {
    expect(anyGroupOn('[[group]]\non = false\n[[group]]\non = false\n')).toBe(false)
    for (const toml of ['[[group]]\non = false\n[[group]]\non=true # why\n', '[[group]]\nname = "x"\n', '', '[[group']) expect(anyGroupOn(toml), toml).toBe(true)
  })

  it('refuses a routes.toml whose paths it cannot read, instead of leaving them out', () => {
    expect(rustPaths('[[group]]\npaths = ["/api/a", "/api/b"]\n')).toEqual(['/api/a', '/api/b'])
    expect(() => rustPaths('[[group]]\npaths = [\n  "/api/a",\n]\n')).toThrow('on one line')
  })

  it('a fingerprint of one function sees that function alone, and one that is gone is an error', () => {
    const print = (text: string) => fingerprintOf(parseText(text), 'f')
    const f = 'export async function f(a: string) { return a }'
    expect(print(`${f}\nconst other = 2`)).toBe(print(`// why\nconst other = 1\n${f}`))
    expect(print(f.replace('{ return', '{ if (!a) throw a; return'))).not.toBe(print(f))
    expect(() => print('const f = 1')).toThrow('has 0 functions f')
  })

  it('a fingerprint sees a new query parameter and changed places, not a comment', () => {
    const route = 'const q = p.get("q")\nawait a(q)\nawait b(q)'
    const print = (text: string) => fingerprint(parseText(text))
    expect(print(`// why\n${route.replaceAll('\n', '\n\n')}`)).toBe(print(route))
    expect(print(`${route}\nconst z = p.get("z")`)).not.toBe(print(route))
    expect(print('const q = p.get("q")\nawait b(q)\nawait a(q)')).not.toBe(print(route))
  })

  it.each([
    ['content-lists.json', /"pageLists": ?\[\s*\[\s*"/, '$&a-page-that-is-gone","'],
    ['rate-limits.json', ...unusedLimit()],
  ])('--check names a change of content, or of a limit Rust does not have, and passes; --strict does not: %s', (file, from, to) => {
    const plain = checkWith(file, from, to)
    expect(plain.stdout + plain.stderr).toContain(file)
    expect(plain.status).toBe(0)
    expect(checkWith(file, from, to, '--strict').status).toBe(1)
  }, 120_000)

  it('a limit counts as a rule once Rust names its bucket, or when the bucket is only known at run time', () => {
    const site = (bucket: LimitSite['bucket'], limit: number) => ({ file: 'x.ts', bucket, key: 'ip', limit, window: '1 m', strict: false }) as unknown as LimitSite
    const sites = (...s: LimitSite[]) => ({ note: '', sites: s })
    expect(limitDrift(sites(site('a', 1), site('b', 1)), sites(site('a', 2), site('c', 1)), new Set(['a']))).toEqual({ used: ['limit a changed'], unused: ['limit b is gone', 'limit c is new'] })
    expect(limitDrift(sites(site({ expr: '`x-${n}`' }, 1)), sites(site({ expr: '`x-${n}`' }, 2)), new Set()).used).toHaveLength(1)
    expect(limitDrift(sites(site('a', 1)), sites(site('a', 1)), new Set(['a']))).toEqual({ used: [], unused: [] })
    expect(namedInRust().has('x-eno-edge') || namedInRust().size > 50).toBe(true)
  })

  it('takes page names out of a pattern and leaves its own alternatives', () => {
    const lists: string[][] = []
    const names = Array.from({ length: 11 }, (_, i) => `page-${i}`).join('|')
    expect(takePageLists({ a: `/:p(?:${names})/(?:en|vi)` }, lists)).toEqual({ a: '/:p(?:<page list 0>)/(?:en|vi)' })
    expect(lists).toEqual([names.split('|')])
  })

  it('has a case for every /.well-known document the app serves', () => {
    const asked = new Set(read<CaseFile>('cases/well-known.json').cases.filter((c) => (c.method ?? 'GET') === 'GET' && c.status === 200).map((c) => c.path))
    const { rewrites } = read<{ rewrites: { afterFiles: { source: string }[] } }>('http.json')
    const files = (dir: string): string[] => readdirSync(join(ROOT, 'public', dir), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(`${dir}/${e.name}`) : [`/${dir}/${e.name}`]))
    const served = [...rewrites.afterFiles.map((r) => r.source.replace('/:path*', '/api/v1')).filter((s) => s.startsWith('/.well-known/')), ...files('.well-known')]
    expect(served.length).toBeGreaterThan(25)
    expect(served.filter((s) => !asked.has(s))).toEqual([])
  })

  it('has well-formed case files, and an answer on file for every upstream they name', () => {
    for (const f of readdirSync(`${OUT}/cases`)) {
      const file = read<CaseFile>(`cases/${f}`)
      expect(checkFile(f, file)).toEqual([])
      for (const c of file.cases) for (const name of Object.values(c.upstream ?? {})) expect(existsSync(`${OUT}/upstream/${name}.json`), name).toBe(true)
    }
  })
})

describe('reading the source', () => {
  it('refuses a rule eno-guard would read wrongly', () => {
    expect(withRegex('redirect', { source: '/a/:b', has: [{ type: 'query', key: 'q' }] }).params).toEqual(['b'])
    expect(() => withRegex('redirect', { source: '/a', statusCode: 301 })).toThrow(/not in rust/)
    expect(() => withRegex('rewrite', { source: '/a', has: [{ type: 'query', key: 'q', value: '1' }] })).toThrow(/not in rust/)
  })
  it('refuses an edge-pin list it does not fully understand', () => {
    const src = (extra: string) => parseText(`function proxy() { if (pathname.startsWith('/api/cron/') || pathname === '/api/mcp'${extra}) return 1 }`)
    expect(edgeExemptions(src(''))).toEqual([{ match: 'prefix', path: '/api/cron/' }, { match: 'exact', path: '/api/mcp' }])
    expect(() => edgeExemptions(src(' || isPartner(pathname)'))).toThrow(/cannot read/)
    expect(() => edgeExemptions(parseText('const a = 1'))).toThrow(/found 0/)
  })
  it('resolves constants, keeps run-time values as text, and sees the wrapper\'s limits', () => {
    const sites = limitSites(parseText(`import { route } from '@/lib/api/handler'
      const PER = { hour: 5 * 4 }
      rateLimit('a', ip, PER.hour, '1 h', { strict: true }); rateLimit(\`b-\${n}\`, id, max, '1 m'); escalatingCooldown('c', phone, [60, 300])
      route({ auth: 'profile', rateLimit: { bucket: 'd', limit: 3, window: '1 d' } }, f)`), 'x.ts')
    expect(sites.map((s) => [s.bucket, s.key, s.limit, s.strict])).toEqual([
      ['a', 'ip', 20, true], [{ expr: '`b-${n}`' }, 'id', { expr: 'max' }, false], ['c', 'phone', { expr: '[60, 300]' }, true], ['d', 'route(): profile id', 3, false]])
  })
})

describe('a limiter call the export would not see', () => {
  it.each(["import { rateLimit as rl } from '@/lib/ratelimit'", "import * as limiter from './ratelimit'", "const { rateLimit: rl } = await import('@/lib/ratelimit')", "export { rateLimit as rl } from './ratelimit'", 'const rl = rateLimit', "import { route as r } from '@/lib/api/handler'"])('%s throws', (line) => {
    expect(() => limitSites(parseText(line), 'x.ts')).toThrow(/under another name/)
  })
  it('a comment is not an import', () => {
    expect(limitSites(parseText("// important: treat this route as a public one\nconst { rateLimit } = await import('@/lib/ratelimit')"), 'x.ts')).toEqual([])
  })
})

describe('a route() option the export cannot see through', () => {
  it.each(['route(OPTS, f)', "route({ ...BASE, auth: 'profile' }, f)", "route({ auth: 'userId', rateLimit: { ...L, limit: 3 } }, f)", "route({ auth: MODE, rateLimit: { bucket: 'x', limit: 3, window: '1 m' } }, f)"])('%s throws', (call) => {
    expect(() => limitSites(parseText(`import { route } from '@/lib/api/handler'\n${call}`), 'x.ts')).toThrow(/cannot read/)
  })
})

describe('JSON as it is written', () => {
  it('keeps number-like keys in place and repeated keys apart, which JSON.parse does not', () => {
    const text = '{"b":1,"79":{"x":[1.50,-0,1e3,"\\u00e1\\n"]},"b":null,"t":true}'
    expect(show(parseJson(text))).toBe('{"b":1,"79":{"x":[1.50,-0,1e3,"á\\n"]},"b":null,"t":true}')
  })
  it('refuses what is not JSON', () => {
    for (const t of ['', '{', '{"a":1,}', '[1,]', '01', "{'a':1}", '1 2', '"\n"', 'nul']) expect(() => parseJson(t), t).toThrow(SyntaxError)
  })
})

const RULES: Rules = { allow: [], ignoreHeaders: [], bytes: false }
const answer = (body: string, headers: [string, string][] = [['Content-Type', 'application/json']], status = 200): Answer => ({ status, headers, body: Buffer.from(body) })
const diff = (a: Answer, b: Answer, rules: Partial<Rules> = {}) => compare(a, b, { ...RULES, ...rules })

describe('one difference, one line', () => {
  it('nothing to report: equal, other header case and order, spaces in the JSON, transport headers', () => {
    expect(diff(answer('{"a":1}', [['Content-Type', 'application/json'], ['X-A', '1'], ['Date', 'x']]), answer('{ "a": 1.0 }', [['x-a', '1'], ['content-type', 'application/json']]))).toEqual([])
  })
  it('a missing, an extra and a changed key; a changed value; a shorter list; another type', () => {
    expect(diff(answer('{"a":1}'), answer('{"b":1}')).map((d) => d.split('\n')[0])).toEqual(['$.a', '$.b'])
    expect(diff(answer('{"a":[1,{"x":"p"}]}'), answer('{"a":[1,{"x":"q"}]}'))).toEqual(['$.a[1].x\n      A: "p"\n      B: "q"'])
    expect(diff(answer('[1,2]'), answer('[1]'))[0]).toContain('$, length')
    expect(diff(answer('{"a":1}'), answer('{"a":"1"}'))).toHaveLength(1)
    expect(diff(answer('{"a":null}'), answer('{}'))).toHaveLength(1)
  })
  it('key order, for number-like keys too, and a repeated key', () => {
    expect(diff(answer('{"b":1,"79":2}'), answer('{"79":2,"b":1}'))).toEqual(['$, key order\n      A: b, 79\n      B: 79, b'])
    expect(diff(answer('{"a":1,"a":2}'), answer('{"a":2}'))).not.toEqual([])
  })
  it('bytes: the same JSON written differently, when the file asks for bytes', () => {
    expect(diff(answer('{"a":1}'), answer('{"a":1.0}'))).toEqual([])
    expect(diff(answer('{"a":1}'), answer('{"a":1.0}'), { bytes: true })[0]).toContain('written differently')
  })
  it('text by bytes, with the place', () => {
    const t: [string, string][] = [['content-type', 'text/plain']]
    expect(diff(answer('one\ntwo', t), answer('one\ntwO', t))[0]).toContain('byte 6 (line 2)')
    expect(diff(answer('a', t), answer('a\n', t))).toHaveLength(1)
  })
  it('Set-Cookie: value, attribute, order, a missing one', () => {
    const c = (...v: string[]) => answer('', v.map((x) => ['Set-Cookie', x]))
    expect(diff(c('a=1; Path=/; HttpOnly'), c('a=1; httponly; path=/'))).toEqual([])
    expect(diff(c('a=1; Path=/; HttpOnly'), c('a=1; Path=/'))[0]).toContain('attributes')
    expect(diff(c('a=1; Path=/'), c('a=2; Path=/'))[0]).toContain('value')
    expect(diff(c('a=1', 'b=1'), c('b=1', 'a=1'))).toHaveLength(2)
    expect(diff(c('a=1'), c())).toHaveLength(1)
  })
  it('an allowance covers one place and one shape, on both sides', () => {
    const allow = [{ at: '$.rows[*].at', as: 'iso-time' as const, why: 'made at request time' }]
    const at = (v: string) => answer(`{"rows":[{"id":1,"at":${JSON.stringify(v)}}]}`)
    expect(diff(at('2026-12-25T00:00:00Z'), at('2026-12-25T00:00:01.5Z'), { allow })).toEqual([])
    expect(diff(at('2026-12-25T00:00:00Z'), at('yesterday'), { allow })).toHaveLength(1)
    expect(diff(answer('{"rows":[],"at":"2026-12-25T00:00:00Z"}'), answer('{"rows":[],"at":"2026-12-25T00:00:01Z"}'), { allow })).toHaveLength(1)
  })
})

describe('the short life in browsers', () => {
  const next = 'public, max-age=3600, s-maxage=86400, stale-while-revalidate=604800', short = 'public, max-age=60, s-maxage=86400'
  const answer = (life: string, edge?: string): Answer => ({ status: 200, headers: [['cache-control', life], ...(edge ? [['cloudflare-cdn-cache-control', edge] as [string, string]] : [])], body: Buffer.from('') })
  const rules = { ...RULES, allow: [{ at: 'header:cache-control', as: 'short-browser-life' as const, why: 'test' }] }

  it('is allowed by name, with what Next says in the edge\'s own header', () => {
    expect(compare(answer(next), answer(short, next), rules)).toEqual([])
    expect(compare(answer(next), answer(next), rules)).toEqual([])
    expect(compare(answer(next), answer(short, next), RULES)).toHaveLength(2)
  })

  it.each([
    ['without the edge header', short, undefined],
    ['with another life at the edge', short, 'public, max-age=3600, s-maxage=86400'],
    ['with another s-maxage', 'public, max-age=60, s-maxage=86401', next],
    ['with a longer life', 'public, max-age=61, s-maxage=86400', next],
    ['with the edge header and nothing shortened', next, next],
  ])('is a difference %s', (_name, life, edge) => {
    expect(compare(answer(next), answer(life, edge), rules)).not.toEqual([])
  })
})

// The whole runner, over HTTP: B is A with exactly one thing changed.
describe('planted differences', () => {
  type Plant = { status?: number; headers?: Record<string, string | string[]>; body?: string; asks?: string }
  const servers: http.Server[] = []
  let good = ''
  const HEADERS = { 'content-type': 'application/json', 'cache-control': 'public, max-age=3600', 'set-cookie': ['s=1; Path=/; HttpOnly'] }
  const start = async (p: Plant = {}, upstream = '') => {
    const s = http.createServer(async (_req, res) => {
      if (upstream) await fetch(`${upstream}/fx${p.asks ?? '/v6/latest/VND'}`)
      res.writeHead(p.status ?? 200, { ...HEADERS, ...p.headers })
      res.end(p.body ?? '{"wards":[{"code":"79","name":"Sài Gòn"}],"total":1}')
    })
    servers.push(s)
    await new Promise<void>((r) => s.listen(0, '127.0.0.1', r))
    return `http://127.0.0.1:${(s.address() as AddressInfo).port}`
  }
  const cases = join(tmp, 'one.json')
  beforeAll(async () => {
    writeFileSync(cases, JSON.stringify({ cases: [{ name: 'one', path: '/x', status: 200 }] }))
    good = await start()
  })
  afterAll(() => { for (const s of servers) { s.closeAllConnections(); s.close() } })
  // Not spawnSync: the servers live in this process.
  const run = async (b: string) => {
    const { spawn } = await import('node:child_process')
    const p = spawn(process.execPath, ['--no-env-file', 'scripts/contract/run.ts', good, b, cases], { cwd: ROOT, env: baseEnv() })
    let out = ''
    p.stdout.on('data', (d) => { out += d }); p.stderr.on('data', (d) => { out += d })
    const code = await new Promise<number | null>((r) => p.on('close', r))
    return { code, out }
  }

  it('no difference: exit 0', async () => {
    const r = await run(await start())
    expect(r.out).toContain('1 of 1 equal')
    expect(r.code).toBe(0)
  })
  const plants: [string, Plant, string][] = [
    ['status', { status: 201 }, 'status'],
    ['header value', { headers: { 'cache-control': 'public, max-age=3601' } }, 'header cache-control'],
    ['extra header', { headers: { 'x-extra': '1' } }, 'header x-extra'],
    ['Set-Cookie', { headers: { 'set-cookie': ['s=1; Path=/'] } }, 'set-cookie s, attributes'],
    ['key order', { body: '{"wards":[{"name":"Sài Gòn","code":"79"}],"total":1}' }, '$.wards[0], key order'],
    ['body value', { body: '{"wards":[{"code":"79","name":"Sai Gon"}],"total":1}' }, '$.wards[0].name'],
  ]
  it.each(plants)('%s: exit 1, and the line names it alone', async (_name, plant, where) => {
    const r = await run(await start(plant))
    expect(r.code).toBe(1)
    expect(r.out.match(/^ {4}· .*$/gm)).toEqual([`    · ${where}`])
  })
  it('a server that is not there, and two that fail alike, are not a pass', async () => {
    expect((await run('http://127.0.0.1:1')).code).toBe(1)
    const [x, y] = [await start({ status: 500 }), await start({ status: 500 })]
    const [res] = await runFile({ base: x }, { base: y }, { cases: [{ name: 'one', path: '/x', status: 200 }] })
    expect(res.differences[0]).toContain('expects status 200')
  })
  it('the same answer after another question to the outside service', async () => {
    const [ua, ub] = [await startUpstream(), await startUpstream()]
    try {
      const file: CaseFile = { cases: [{ name: 'one', path: '/x', status: 200, upstream: { fx: 'fx.ok' } }] }
      const a = { base: await start({}, ua.url), upstream: ua.url }
      expect((await runFile(a, { base: await start({}, ub.url), upstream: ub.url }, file))[0].differences).toEqual([])
      const [other] = await runFile(a, { base: await start({ asks: '/v6/latest/USD' }, ub.url), upstream: ub.url }, file)
      expect(other.differences).toHaveLength(1)
      expect(other.differences[0]).toContain('calls to outside services')
    } finally { ua.close(); ub.close() }
  })
})

describe('what is never sent to a live server', () => {
  const get = (path: string, headers = {}) => ({ method: 'GET', path, headers })
  it('knows a live server, the box\'s own ports included', () => {
    for (const b of ['https://eno.vn', 'https://www.eno.vn', 'https://apple.eno.vn', 'http://203.0.113.9:3000', 'http://127.0.0.1', 'https://localhost', 'http://[::1]', 'http://127.0.0.1:80', 'https://127.0.0.1:443', 'https://127.0.0.1:80', 'http://127.0.0.1:3001', 'http://localhost:3003', 'http://127.0.0.1:3013', 'https://localhost.evil.com']) expect(isLive(b), b).toBe(true)
    for (const b of ['http://127.0.0.1:4100', 'http://localhost:3000', 'http://[::1]:4100']) expect(isLive(b), b).toBe(false)
  })
  it('refuses writes, sessions, limiter tests, paid and signed-in paths, and other spellings of them', () => {
    const no = [
      { method: 'POST', path: '/api/geo', headers: {} }, { method: 'OPTIONS', path: '/api/geo', headers: {} },
      get('/api/geo', { Cookie: 'x=1' }), get('/api/geo', { authorization: 'Bearer x' }), get('/api/geo', { 'x-eno-edge': 'x' }),
      { ...get('/api/geo'), repeat: 2 }, { ...get('/api/geo'), upstream: {} },
      ...['/api/reverse-geocode?lat=1&lng=1', '/api/geocode/search?q=abc', '/api/geo/boundary?kind=ward', '/api/fx', '/api/auth/x', '/api/cron/daily', '/api/v1/listings', '/api/ai/concierge', '/api/listings/1/contact', '/api/anything-new', '/api',
        '/API/cron/x', '/api//cron/x', '/x/../api/cron/x', '/api/%63ron/x', '/api\\cron', '/api/geo/', '/auth/callback'].map((p) => get(p)),
    ]
    for (const r of no) expect(refusal('https://eno.vn', r), `${r.method} ${r.path}`).not.toBeNull()
  })
  it('lets the documents and the three plain geo routes through, and everything to a local server', () => {
    for (const p of ['/.well-known/ucp', '/.well-known/agent-card.json', '/api/geo?type=wards&province=79', '/api/geo/boundaries?province=H%C3%A0%20N%E1%BB%99i', '/api/geo/ward-areas?w=a%7Cb', '/llms.txt']) expect(refusal('https://eno.vn', get(p)), p).toBeNull()
    expect(refusal('http://127.0.0.1:4100', { method: 'POST', path: '/api/cron/x', headers: { cookie: 'a=1' } })).toBeNull()
  })
  it('refuses the whole run before the first request when one case is refused', async () => {
    let asked = 0
    const s = http.createServer((_q, r) => { asked++; r.end() })
    await new Promise<void>((r) => s.listen(0, '127.0.0.1', r))
    const local = { base: `http://127.0.0.1:${(s.address() as AddressInfo).port}` }
    await expect(runFile(local, { base: 'https://eno.vn' }, { cases: [{ name: 'fine', path: '/.well-known/ucp', status: 200 }, { name: 'not', path: '/api/fx', status: 200 }] })).rejects.toBeInstanceOf(Refused)
    s.close()
    expect(asked).toBe(0)
  })
})
