#!/usr/bin/env bun
/**
 * The speed gate: the app's Prisma 7 client against `eno-db`, same rows, same Postgres, one after the other in short turns.
 *   bun scripts/db-gate/bench/run.mjs <eno_gate_… database> [--rounds 100] [--block 20] [--cases a,b] [--out file.json]
 *
 * Three clocks, because the Docker port adds the same delay to both apps and a busy Mac hides small differences: the
 * wall clock of each call, the client's processor time, and the time Postgres itself spent (pg_stat_statements).
 *
 * Every round gives each arm one block per case, in a new random order, so a busy moment on the machine hits all arms
 * alike. The intervals come from resampling whole rounds. Nothing here decides which queries look good: the cases are the
 * app's own calls (prisma-worker.ts) and were fixed before the first run.
 */
import { writeFileSync } from 'node:fs'
import { loadavg } from 'node:os'
import { makeParams, owner, startPrisma, startRust } from './workers.mjs'

const args = process.argv.slice(2)
const option = (name, fallback) => (args.includes(name) ? args[args.indexOf(name) + 1] : fallback)
const database = args[0]
const ROUNDS = Number(option('--rounds', 100))
const BLOCK = Number(option('--block', 20))
// `trip` asks for nothing: it is the delay of one round trip through Docker's port, to be taken off the others.
const CASES = option('--cases', 'trip,listing,cards,seller,category,limiter,write').split(',')
const sql = await owner(database)
const { params, file } = await makeParams(sql)

const quantile = (list, q) => { const s = Float64Array.from(list).sort(); const i = (s.length - 1) * q; const lo = Math.floor(i); return s[lo] + (s[Math.min(lo + 1, s.length - 1)] - s[lo]) * (i - lo) }
function shuffled(list) { const a = [...list]; for (let i = a.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [a[i], a[j]] = [a[j], a[i]] } return a }

/** Milliseconds Postgres has spent planning and running, and statements it has run, in this database. */
await sql.query('CREATE EXTENSION IF NOT EXISTS pg_stat_statements WITH SCHEMA extensions')
const server = async () => (await sql.query(`SELECT coalesce(sum(total_plan_time + total_exec_time), 0)::float8 AS ms, coalesce(sum(calls), 0)::int AS calls
  FROM extensions.pg_stat_statements WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) AND query NOT LIKE '%pg_stat_statements%'`)).rows[0]

/** 95% interval of a/b for one quantile, resampling rounds. */
function interval(a, b, q) {
  const ratios = []
  for (let n = 0; n < 1000; n++) {
    const pick = Array.from({ length: a.length }, () => Math.floor(Math.random() * a.length))
    ratios.push(quantile(pick.flatMap((i) => a[i]), q) / quantile(pick.flatMap((i) => b[i]), q))
  }
  return [quantile(ratios, 0.025), quantile(ratios, 0.975)]
}

const arms = [await startPrisma(database, file), await startRust(database, file), await startRust(database, file, { plan: 'auto' })]
// In a process of its own: a connection that has kept the same text once goes on using it.
const unnamed = await startRust(database, file, { plan: 'auto' })
const result = { database, rounds: ROUNDS, block: BLOCK, version: (await sql.query('SHOW server_version')).rows[0].server_version, load: [loadavg()[0]], cases: {}, concurrent: {}, plans: {} }

// Bun compiles hot code as it runs, and both need warm connections and caches.
for (const arm of arms) for (const name of CASES) await arm.ask({ op: 'run', case: name, from: 0, n: 300 })
await arms[1].ask({ op: 'run', case: 'cards-split', from: 0, n: 300 })
await unnamed.ask({ op: 'run', case: 'category-unnamed', from: 0, n: 300 })

for (const name of CASES) {
  const work = arms.map((arm) => ({ arm, label: arm.name, case: name }))
  if (name === 'cards') work.push({ arm: arms[1], label: 'sqlx, Prisma\'s four statements', case: 'cards-split' })
  // `auto` with a statement that is not kept is planned afresh each time, which is what Prisma's unnamed ones get.
  if (name === 'category') work.push({ arm: unnamed, label: 'sqlx auto, statement not kept', case: 'category-unnamed' })
  const got = Object.fromEntries(work.map((w) => [w.label, { rounds: [], cpu: 0, server: 0, calls: 0 }]))
  for (let r = 0; r < ROUNDS; r++) {
    for (const w of shuffled(work)) {
      const before = await server()
      const reply = await w.arm.ask({ op: 'run', case: w.case, from: r * BLOCK, n: BLOCK })
      const after = await server()
      got[w.label].server += (after.ms - before.ms) * 1000
      got[w.label].calls += after.calls - before.calls
      got[w.label].rounds.push(reply.us)
      got[w.label].cpu += reply.cpuUs
    }
  }
  result.load.push(loadavg()[0])
  const base = got.prisma.rounds
  result.cases[name] = Object.fromEntries(Object.entries(got).map(([label, g]) => {
    const all = g.rounds.flat()
    return [label, {
      n: all.length, p50: quantile(all, 0.5), p95: quantile(all, 0.95), cpu: g.cpu / all.length, server: g.server / all.length, statements: g.calls / all.length,
      ...(label === 'prisma' ? {} : {
        p50Ratio: interval(g.rounds, base, 0.5), p95Ratio: interval(g.rounds, base, 0.95),
        roundsFaster: g.rounds.filter((r, i) => quantile(r, 0.5) < quantile(base[i], 0.5)).length / ROUNDS,
      }),
    }]
  }))
  console.error(name, JSON.stringify(result.cases[name], (_, v) => (typeof v === 'number' ? Math.round(v * 100) / 100 : v)))
}

// Eight requests at once: what a busy moment costs, in time and in processor.
for (const name of CASES) {
  const got = Object.fromEntries(arms.slice(0, 2).map((a) => [a.name, { us: [], cpu: 0, wall: 0 }]))
  for (let r = 0; r < Math.ceil(ROUNDS / 5); r++) {
    for (const arm of shuffled(arms.slice(0, 2))) {
      const reply = await arm.ask({ op: 'load', case: name, from: r * 100, n: 100, width: 8 })
      got[arm.name].us.push(...reply.us); got[arm.name].cpu += reply.cpuUs; got[arm.name].wall += reply.wallUs
    }
  }
  result.concurrent[name] = Object.fromEntries(Object.entries(got).map(([label, g]) => [label, { n: g.us.length, p50: quantile(g.us, 0.5), p95: quantile(g.us, 0.95), cpu: g.cpu / g.us.length, perSecond: g.us.length / (g.wall / 1e6) }]))
}
result.connections = (await sql.query(`SELECT usename AS login, count(*)::int AS n FROM pg_stat_activity WHERE datname = $1 AND pid <> pg_backend_pid() GROUP BY 1`, [database])).rows
await Promise.all([...arms, unnamed].map((a) => a.stop()))

// ── Plans, as each app's statements really ran (auto_explain), on the 1st and the 10th run of one connection ──
const log = 'log/gate.log'
const size = async () => (await sql.query('SELECT size::int FROM pg_stat_file($1)', [log])).rows[0].size
const settings = { session_preload_libraries: 'auto_explain', 'auto_explain.log_min_duration': '0', 'auto_explain.log_analyze': 'on', 'auto_explain.log_timing': 'off', 'auto_explain.log_format': 'json', 'auto_explain.log_nested_statements': 'off' }
await sql.query(`LOAD 'auto_explain'`)
for (const [k, v] of Object.entries(settings)) await sql.query(`ALTER DATABASE ${database} SET ${k} = '${v}'`)
try {
  for (const start of [() => startPrisma(database, file), () => startRust(database, file), () => startRust(database, file, { plan: 'auto' })]) {
    const arm = await start()
    for (const name of CASES) {
      const runs = []
      for (let i = 0; i < 10; i++) {
        const from = await size()
        await arm.ask({ op: 'run', case: name, from: 7, n: 1 })
        await Bun.sleep(100)
        const text = (await sql.query('SELECT pg_read_binary_file($1, $2, $3) AS part', [log, from, (await size()) - from])).rows[0].part.toString()
        const plans = [...text.matchAll(/duration: [\d.]+ ms  plan:\n([\s\S]*?\n\t\})/g)].map((m) => JSON.parse(m[1]))
        const nodes = []
        const walk = (n) => { nodes.push([n['Node Type'], n['Index Name']].filter(Boolean).join(' ')); for (const c of n.Plans ?? []) walk(c) }
        plans.forEach((p) => walk(p.Plan))
        runs.push({ statements: plans.length, rows: plans.map((p) => p.Plan['Actual Rows']), nodes, cost: plans.reduce((s, p) => s + p.Plan['Total Cost'], 0) })
      }
      ;(result.plans[name] ??= {})[arm.name] = { first: runs[0], tenth: runs[9] }
    }
    await arm.stop()
  }
} finally {
  await sql.query(`ALTER DATABASE ${database} RESET ALL`)
  await sql.end()
}
result.load.push(loadavg()[0])
const out = option('--out', null)
if (out) writeFileSync(out, JSON.stringify(result, null, 1))
else console.log(JSON.stringify(result, null, 1))
