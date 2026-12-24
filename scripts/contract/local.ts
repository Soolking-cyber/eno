#!/usr/bin/env bun
// The TypeScript app on this machine with nothing live behind it, asked every case twice, one server after the other.
//   bun scripts/contract/local.ts                run every case file in rust/contract/cases against TypeScript twice
//   bun scripts/contract/local.ts well-known     only the case files whose name contains this
//   bun scripts/contract/local.ts --guard        check guard-cases.json against the running server instead
//   bun scripts/contract/local.ts --serve        start one TypeScript server and what another server needs, wait for Ctrl-C
// Each side has its own throwaway Postgres database, its own fake upstream and its own process memory, so one side's rate
// limits and caches never answer for the other. No .env is read, no key is real, fetch() reaches only this machine.
import { spawn, spawnSync, type ChildProcess } from 'node:child_process'
import { closeSync, existsSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer, type AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import pg from 'pg'
import { baseEnv, STAND_IN, OUT, PUBLIC_ENV, ROOT } from './lib/env'
import type { Decision, GuardRequest } from './lib/guard-cases'
import { checkFile, collect, judge, report, send, type CaseFile } from './run'
import { startUpstream } from './lib/upstream'

const envFiles = readdirSync(ROOT).filter((f) => /^\.env/.test(f) && f !== '.env.example')
if (envFiles.length) {
  console.error(`refused: ${envFiles.join(', ')} is here and Next would load it. Run this in a checkout without one.`)
  process.exit(2)
}

const dir = mkdtempSync(join(tmpdir(), 'eno-contract-'))
const children: ChildProcess[] = []
const closers: (() => void)[] = []
/** `next dev` adds its own text to AGENTS.md as it starts. Undone as soon as it is up, so that nobody's later edit is touched. */
let putBack = () => {}
let stopped = false
function stop(): void {
  if (stopped) return
  stopped = true
  for (const c of children) if (c.pid && c.exitCode === null) { try { process.kill(-c.pid, 'SIGTERM') } catch { /* already gone */ } }
  for (const f of closers.reverse()) f()
  putBack()
  rmSync(dir, { recursive: true, force: true })
}
process.on('exit', stop)
for (const s of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) process.on(s, () => process.exit(130))

const freePort = () => new Promise<number>((resolve, reject) => {
  const s = createServer()
  s.on('error', reject)
  s.listen(0, '127.0.0.1', () => { const { port } = s.address() as AddressInfo; s.close(() => resolve(port)) })
})

function must(cmd: string, args: string[], env: Record<string, string> = {}): void {
  const r = spawnSync(cmd, args, { encoding: 'utf8', cwd: ROOT, env: baseEnv({ LC_ALL: 'C', ...env }) })
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(' ')} failed: ${r.stderr || r.stdout || r.error?.message}`)
}

async function database(port: number, name: string): Promise<string> {
  const url = `postgresql://contract@127.0.0.1:${port}/${name}`
  const admin = new pg.Client({ connectionString: `postgresql://contract@127.0.0.1:${port}/postgres` })
  await admin.connect()
  await admin.query(`create database ${name}`)
  await admin.end()
  // The app's own SQL, not a copy of it. Its last step needs pg_cron, which a plain Postgres has not: checked below instead.
  spawnSync(process.execPath, ['--no-env-file', 'scripts/rate-limit-pg.mjs'], { cwd: ROOT, env: baseEnv({ DIRECT_URL: url }) })
  must(process.execPath, ['--no-env-file', 'scripts/geo-boundary-ddl.mjs'], { DIRECT_URL: url })
  const db = new pg.Client({ connectionString: url })
  await db.connect()
  await db.query(`select * from rl_check('contract-probe', 'x', 1, 1)`)
  const rows = JSON.parse(readFileSync(`${OUT}/fixtures/geo-boundary.json`, 'utf8')) as { rows: { key: string; geojson: unknown; daysOld: number }[] }
  for (const r of rows.rows) {
    await db.query(`insert into "GeoBoundary" ("key", "geojson", "found", "fetchedAt") values ($1, $2::jsonb, $3, now() - make_interval(days => $4))`, [r.key, r.geojson === null ? null : JSON.stringify(r.geojson), r.geojson !== null, r.daysOld])
  }
  await db.end()
  return url
}

type Side = { name: 'a' | 'b'; distDir: string; upstream: string; database: string }

async function side(name: 'a' | 'b', pgPort: number): Promise<Side> {
  const upstream = await startUpstream()
  closers.push(upstream.close)
  // The two build folders tsconfig.json already names: any other name makes `next dev` rewrite that file.
  return { name, distDir: name === 'a' ? '.next' : '.next-dev', upstream: upstream.url, database: await database(pgPort, `contract_${name}`) }
}

/** ⛔ One at a time: a dev server is heavy, and two of them starve everything else on this machine. */
async function serve({ name, distDir, upstream, database: db }: Side): Promise<{ base: string; end: () => Promise<void> }> {
  if (existsSync(join(ROOT, distDir, 'BUILD_ID'))) throw new Error(`${distDir} holds a production build; this would overwrite it`)
  const agents = join(ROOT, 'AGENTS.md')
  const before = readFileSync(agents, 'utf8')
  putBack = () => { putBack = () => {}; if (readFileSync(agents, 'utf8') !== before) writeFileSync(agents, before) }
  const port = await freePort()
  const log = openSync(join(dir, `next-${name}.log`), 'a')
  const child = spawn('bun', ['--bun', 'node_modules/.bin/next', 'dev', '-H', '127.0.0.1', '-p', String(port)], {
    cwd: ROOT,
    detached: true, // its own process group, so that stopping it also stops what it started
    stdio: ['ignore', log, log],
    env: baseEnv({
      ...PUBLIC_ENV,
      BUN_OPTIONS: `--no-env-file --preload=${ROOT}/scripts/contract/lib/reroute.ts`,
      NEXT_TELEMETRY_DISABLED: '1', NEXT_DIST_DIR: distDir, ENO_DB_POOL_MAX: '3',
      DATABASE_URL: db, DIRECT_URL: db, CONTRACT_UPSTREAM: upstream, PHOTON_URL: `${upstream}/photon`,
      EDGE_SECRET: STAND_IN.edge, CRON_SECRET: STAND_IN.cron, GOOGLE_MAPS_API_KEY: STAND_IN.google, APPLE_TEAM_ID: 'CONTRACT00',
      NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY: STAND_IN.other, SUPABASE_SECRET_KEY: STAND_IN.other,
    }),
  })
  closeSync(log)
  children.push(child)
  const base = `http://127.0.0.1:${port}`
  const tail = () => readFileSync(join(dir, `next-${name}.log`), 'utf8').split('\n').slice(-25).join('\n')
  for (const until = Date.now() + 120_000; ;) {
    if (child.exitCode !== null) throw new Error(`next dev (${name}) stopped:\n${tail()}`)
    if (Date.now() > until) throw new Error(`next dev (${name}) is not ready after 120 s:\n${tail()}`)
    const ok = await send(base, { method: 'GET', path: '/api/geo', headers: { host: 'eno.vn', 'x-eno-edge': STAND_IN.edge } }).then((r) => r.status === 200, () => false)
    if (ok) break
    await new Promise((r) => setTimeout(r, 500))
  }
  putBack()
  const end = async () => {
    const gone = new Promise((r) => child.once('exit', r))
    process.kill(-(child.pid as number), 'SIGTERM')
    await gone
  }
  return { base, end }
}

/**
 * guard-cases.json is made by calling Next's pieces one by one; this asks a whole server the same questions. Only cases that end
 * in the guard are asked: the others go on to a route or a page. The server has the edge secret, so a case made without one
 * carries it here.
 */
async function guardAgainst(base: string): Promise<number> {
  const { cases } = JSON.parse(readFileSync(`${OUT}/guard-cases.json`, 'utf8')) as { cases: { group: string; env: { edgeSecret: boolean; gates: string }; request: GuardRequest; decision: Decision }[] }
  let asked = 0, wrong = 0
  const queue = cases.filter((c) => c.decision.action !== 'pass' && c.decision.action !== 'rewrite' && !c.env.gates && c.request.host !== null)
  const ask = async ({ group, env, request: r, decision: d }: (typeof cases)[number]) => {
    if (r.host === null) return
    asked++
    const res = await send(base, { method: r.method, path: r.path, headers: { host: r.host, ...(env.edgeSecret ? {} : { 'x-eno-edge': STAND_IN.edge }), ...r.headers } })
    const got = new Map(res.headers.map(([k, v]) => [k.toLowerCase(), v]))
    const bad: string[] = []
    if (res.status !== d.status) bad.push(`status ${res.status}, not ${d.status}`)
    const location = got.get('location')
    if (d.target && location !== d.target) bad.push(`location ${location}, not ${d.target}`)
    for (const [k, v] of Object.entries(d.headers)) if (got.get(k) !== v) bad.push(`${k}: ${got.get(k)}, not ${v}`)
    if (d.body !== undefined && r.method !== 'HEAD' && res.body.toString('utf8') !== d.body) bad.push(`body ${res.body.toString('utf8').slice(0, 80)}, not ${d.body}`)
    if (!bad.length) return
    wrong++
    console.log(`  ✗ ${group}: ${r.method} ${r.host}${r.path} ${JSON.stringify(r.headers)}\n    · ${bad.join('\n    · ')}`)
  }
  // Four at a time: a dev server takes a second or more for each answer the guard gives itself.
  await Promise.all(Array.from({ length: 4 }, async () => { for (let c = queue.shift(); c; c = queue.shift()) await ask(c) }))
  console.log(`guard: ${asked - wrong} of ${asked} decisions are what the running server answers`)
  return wrong ? 1 : 0
}

try {
  const only = process.argv.slice(2).filter((a) => !a.startsWith('--'))
  const pgPort = await freePort()
  must('initdb', ['-D', `${dir}/pg`, '-U', 'contract', '-A', 'trust', '-E', 'UTF8', '--locale=C'])
  must('pg_ctl', ['-D', `${dir}/pg`, '-w', '-l', `${dir}/pg.log`, '-o', `-p ${pgPort} -c listen_addresses=127.0.0.1 -c unix_socket_directories= -c fsync=off -c timezone=UTC`, 'start'])
  closers.unshift(() => { spawnSync('pg_ctl', ['-D', `${dir}/pg`, '-w', '-m', 'immediate', 'stop']) })
  const roles = new pg.Client({ connectionString: `postgresql://contract@127.0.0.1:${pgPort}/postgres` })
  await roles.connect()
  await roles.query('create role anon; create role authenticated; create role service_role')
  await roles.end()

  const [a, b] = [await side('a', pgPort), await side('b', pgPort)]
  if (process.argv.includes('--guard')) process.exit(await guardAgainst((await serve(a)).base))
  if (process.argv.includes('--serve')) {
    const { base } = await serve(a)
    console.log(`A ${base}  upstream ${a.upstream}  ${a.database}\nfor B: upstream ${b.upstream}  ${b.database}\nedge secret ${STAND_IN.edge}\nready; Ctrl-C stops everything`)
    await new Promise(() => {})
  }
  const files = readdirSync(`${OUT}/cases`).sort().filter((f) => !only.length || only.some((o) => f.includes(o)))
    .map((f) => ({ name: f, file: JSON.parse(readFileSync(`${OUT}/cases/${f}`, 'utf8')) as CaseFile }))
  const bad = files.flatMap((f) => checkFile(f.name, f.file))
  if (bad.length || !files.length) throw new Error(bad.join('\n') || 'no case file matched')
  const taken: Awaited<ReturnType<typeof collect>>[][] = []
  for (const s of [a, b]) {
    const { base, end } = await serve(s)
    const answers: Awaited<ReturnType<typeof collect>>[] = []
    for (const f of files) answers.push(await collect({ base, upstream: s.upstream }, f.file))
    taken.push(answers)
    await end()
  }
  let ran = 0, red = 0
  files.forEach((f, i) => {
    const results = f.file.cases.map((c, j) => judge(f.file, c, taken[0][i][j], taken[1][i][j]))
    ran += results.length
    red += report(f.name, results)
  })
  console.log(`\n${ran - red} of ${ran} equal${red ? `, ${red} with unexplained differences` : ''}`)
  process.exitCode = red ? 1 : 0
} catch (e) {
  console.error(e instanceof Error ? e.message : e)
  process.exitCode = 2
}
process.exit()
