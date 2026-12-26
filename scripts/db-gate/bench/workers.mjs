/** Starts the two apps' workers on one gate database and talks to them line by line. */
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'
import { fileURLToPath } from 'node:url'
import pg from 'pg'

export const ROOT = fileURLToPath(new URL('../../..', import.meta.url))
const PORT = process.env.ENO_DB_GATE_PORT ?? '5517'
export { PORT }
export const url = (database, user = 'postgres', port = PORT) => `postgresql://${user}@127.0.0.1:${port}/${database}`

export async function owner(database) {
  if (!/^eno_gate_\w+$/.test(database)) throw new Error('a gate database is called eno_gate_…')
  const client = new pg.Client({ connectionString: url(database) })
  await client.connect()
  return client
}

/** The same inputs for both, drawn from the seeded rows and written once. */
export async function makeParams(client, count = 200) {
  const rows = async (text, values) => (await client.query(text, values)).rows
  const live = `verified AND status = 'active'`
  const teachers = (await rows(`SELECT id FROM "Category" WHERE slug = 'teachers'`))[0].id
  const sellers = await rows(`SELECT "sellerId" AS id, count(*)::int AS n FROM "Listing" WHERE ${live} GROUP BY 1 ORDER BY 2 DESC, 1`)
  const desk = [sellers.at(-1).id]
  const pick = (await rows(`SELECT id, price FROM "Listing" WHERE ${live} AND "sellerId" <> $1 AND "categoryId" <> $2 ORDER BY md5(id || 'pick') LIMIT $3`, [desk[0], teachers, count * 26]))
  const categories = await rows(`SELECT "categoryId" AS id, "listingType" AS kind, count(*)::int AS n FROM "Listing" WHERE ${live} AND "categoryId" <> $1 GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 12`, [teachers])
  const bands = [[0, 1e12], [1e6, 1e8], [2e5, 5e6], [1e7, 1e9]]
  const areas = await rows(`SELECT key, geojson::text AS outline FROM "GeoBoundary" ORDER BY md5(key || 'pick')`)
  const wards = areas.filter((a) => a.key.startsWith('ward|'))
  const params = {
    outline: areas.slice(0, count).map((a) => a.key),
    // One request each: every curated district, and a map page's wards.
    districts: [areas.filter((a) => a.key.startsWith('district|')).map((a) => a.key)],
    wards: Array.from({ length: count }, (_, i) => Array.from({ length: 1 + (i % 40) }, (_, k) => wards[(i * 41 + k) % wards.length].key)),
    keep: wards.slice(0, count).map((a) => [a.key, a.outline]),
    desk, teachers,
    listing: pick.slice(0, count).map((r) => r.id),
    cards: Array.from({ length: count }, (_, i) => pick.slice(count + i * 24, count + (i + 1) * 24).map((r) => r.id)),
    // Pages are asked for by the number of listings a shop has, so the big one comes often.
    seller: Array.from({ length: count }, (_, i) => (i % 4 === 0 ? sellers[0] : sellers[(i * 13) % (sellers.length - 1)]).id),
    category: Array.from({ length: count }, (_, i) => [categories[i % categories.length].id, categories[i % categories.length].kind, ...bands[Math.floor(i / 12) % bands.length]]),
    limiter: Array.from({ length: count }, (_, i) => `192.0.2.${i}`),
    write: pick.slice(-count).map((r) => [r.id, Number(r.price), Number(r.price) + 1000]),
  }
  const dir = join(process.env.ENO_DB_GATE_HOME ?? join(homedir(), '.eno-db-gate'), 'run')
  mkdirSync(dir, { recursive: true })
  const file = join(dir, 'params.json')
  writeFileSync(file, JSON.stringify(params))
  return { params, file }
}

function worker(name, command, args, env, cwd) {
  const child = spawn(command, args, { cwd, env: { PATH: process.env.PATH, HOME: process.env.HOME, ...env }, stdio: ['pipe', 'pipe', 'pipe'] })
  let errors = ''
  child.stderr.on('data', (d) => { errors = (errors + d).slice(-4000) })
  const waiting = []
  const early = []
  createInterface({ input: child.stdout }).on('line', (line) => {
    if (!line.startsWith('{')) return
    const value = JSON.parse(line)
    const next = waiting.shift()
    if (next) next.resolve(value)
    else early.push(value)
  })
  child.on('exit', (code) => { for (const w of waiting.splice(0)) w.reject(new Error(`${name} ended (${code}): ${errors}`)) })
  const read = () => (early.length ? Promise.resolve(early.shift()) : new Promise((resolve, reject) => waiting.push({ resolve, reject })))
  return {
    name,
    read,
    send: (command) => { child.stdin.write(`${JSON.stringify(command)}\n`) },
    async ask(command) {
      this.send(command)
      const reply = await read()
      if (reply.error) throw new Error(`${name} ${command.op} ${command.case ?? ''}: ${reply.error}\n${errors}`)
      return reply
    },
    stop: () => new Promise((resolve) => { child.on('exit', resolve); child.stdin.end() }),
  }
}

/** The TypeScript app's login bypasses row security, as in production. */
export async function startPrisma(database, params, { port = PORT } = {}) {
  const w = worker('prisma', 'bun', ['--preload', './scripts/db-gate/bench/server-only.ts', 'scripts/db-gate/bench/prisma-worker.ts'],
    { DATABASE_URL: url(database, 'postgres', port), NODE_ENV: 'production', NEXT_RUNTIME: 'nodejs', ENO_GATE_PARAMS: params }, ROOT)
  await w.read()
  return w
}

export async function startRust(database, params, { plan = 'force_custom_plan', user = 'eno_rust_bench', port = PORT } = {}) {
  const bin = join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'rust/db-tests/target'), 'release/worker')
  if (!existsSync(bin)) throw new Error(`build it first: ${bin}`)
  const w = worker(`sqlx ${plan}`, bin, [], { ENO_GATE_URL: url(database, user, port), ENO_GATE_PARAMS: params, ENO_GATE_PLAN: plan === 'auto' ? 'auto' : 'custom', ENO_GATE_ANY_ROLE: user === 'postgres' ? '1' : '' }, ROOT)
  await w.read()
  return w
}
