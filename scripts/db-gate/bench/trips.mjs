#!/usr/bin/env bun
/**
 * How often each case waits for the network: both apps through a relay that holds every message to Postgres back for a
 * while. The time a call grows by, divided by the hold, is its number of round trips one after the other.
 *   bun scripts/db-gate/bench/trips.mjs <eno_gate_… database> [--out file.json]
 */
import { writeFileSync } from 'node:fs'
import { connect, createServer } from 'node:net'
import { makeParams, owner, PORT, startPrisma, startRust } from './workers.mjs'

const database = process.argv[2]
const out = process.argv.includes('--out') ? process.argv[process.argv.indexOf('--out') + 1] : null
const CASES = ['trip', 'listing', 'cards', 'cards-split', 'seller', 'category', 'limiter', 'write']
let hold = 0
const relay = createServer((near) => {
  const far = connect({ host: '127.0.0.1', port: Number(PORT), noDelay: true })
  near.setNoDelay(true)
  near.on('data', (part) => { if (hold) setTimeout(() => far.write(part), hold); else far.write(part) })
  far.on('data', (part) => near.write(part))
  for (const [a, b] of [[near, far], [far, near]]) { a.on('close', () => b.destroy()); a.on('error', () => b.destroy()) }
})
await new Promise((resolve) => relay.listen(0, '127.0.0.1', resolve))
const { port } = relay.address()

const sql = await owner(database)
const { file } = await makeParams(sql)
await sql.end()
const median = (list) => list.sort((a, b) => a - b)[list.length >> 1]
const HOLDS = [0, 10, 20]
const result = {}
for (const arm of [await startPrisma(database, file, { port }), await startRust(database, file, { port })]) {
  for (const name of CASES) {
    if (name === 'cards-split' && arm.name === 'prisma') continue
    hold = 0
    await arm.ask({ op: 'run', case: name, from: 0, n: 60 })
    const at = {}
    for (const ms of [...HOLDS, ...HOLDS]) { hold = ms; (at[ms] ??= []).push(...(await arm.ask({ op: 'run', case: name, from: 0, n: 20 })).us) }
    // `trip` is one round trip by definition, so it also says how long a hold really is.
    const grown = (median(at[20]) - median(at[0])) / 1000
    ;(result[name] ??= {})[arm.name] = name === 'trip' ? { grown } : { grown, trips: grown / result.trip[arm.name].grown }
  }
  hold = 0
  await arm.stop()
}
relay.close()
if (out) writeFileSync(out, JSON.stringify(result, null, 1))
console.log(JSON.stringify(result, (_, v) => (typeof v === 'number' ? Math.round(v * 100) / 100 : v), 1))
process.exit(0)
