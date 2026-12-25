#!/usr/bin/env bun
/**
 * Both apps at work on the same rows: the same answers, the same locks, one shared rate limit, one key-value store.
 *   bun scripts/db-gate/both-apps.mjs eno_gate_test        (after make-db.sh and `cargo build --release` in rust/db-tests)
 */
import assert from 'node:assert/strict'
import { makeParams, owner, startPrisma, startRust } from './bench/workers.mjs'

const database = process.argv[2] ?? 'eno_gate_test'
const sql = await owner(database)
const { params, file } = await makeParams(sql)
const [ts, rs] = await Promise.all([startPrisma(database, file), startRust(database, file)])
const ok = (text) => console.log(`ok  ${text}`)

async function equalRows(count = 200) {
  for (const name of ['listing', 'cards', 'seller', 'category']) {
    let rows = 0
    for (let k = 0; k < count; k++) {
      const [a, b] = await Promise.all([ts.ask({ op: 'rows', case: name, k }), rs.ask({ op: 'rows', case: name, k })])
      // `cards` has no ORDER BY: the caller puts them in the ranker's order.
      const order = (r) => (name === 'cards' ? [...r].sort((x, y) => (x.id < y.id ? -1 : 1)) : [r].flat())
      const [x, y] = [order(a.rows), order(b.rows)]
      assert.equal(x.length, y.length, `${name} ${k}`)
      x.forEach((row, i) => {
        // Prisma has no key at all under a relation that is null; the Rust row has the keys with null.
        const keys = new Set([...Object.keys(row), ...Object.keys(y[i])])
        for (const key of keys) {
          const absent = !(key in row) && y[i][key] === null
          const nullRelation = !(key in y[i]) && row[key] === null
          if (!absent && !nullRelation) assert.deepEqual(row[key], y[i][key], `${name} ${k} ${row.id} ${key}`)
        }
      })
      rows += x.length
    }
    assert.ok(rows >= count, `${name}: only ${rows} rows`)
    ok(`${name}: ${count} inputs, ${rows} rows, same order, every column equal`)
  }
}

/** Outlines read by both, and stored by each: a new row, and over an old one. */
async function outlines(count = 200) {
  let read = 0
  for (const name of ['outline', 'districts', 'wards-rows']) {
    // The routes look the rows up by key, and the single read does not repeat the key it was given.
    const plain = (rows) => (name === 'outline' ? rows.map(({ geojson, found }) => ({ geojson, found })) : [...rows].map(({ key, geojson, found }) => ({ key, geojson, found })).sort((x, y) => (x.key < y.key ? -1 : 1)))
    for (let k = 0; k < count; k++) {
      const [a, b] = await Promise.all([ts, rs].map((app) => app.ask({ op: 'rows', case: name, k })))
      assert.equal(JSON.stringify(plain(b.rows)), JSON.stringify(plain(a.rows)), `${name} ${k}`)
      read += a.rows.length
    }
  }
  for (let k = 0; k < count; k++) {
    const [a, b] = await Promise.all([ts, rs].map((app) => app.ask({ op: 'rows', case: 'wards', k })))
    const sorted = (rows) => rows.filter(Boolean).map((r) => JSON.stringify(r)).sort()
    assert.deepEqual(sorted(b.rows), sorted(a.rows), `circles ${k}`)
  }
  assert.ok(read > count * 10, `only ${read} rows`)
  for (const app of [ts, rs]) {
    for (let k = 0; k < 40; k++) {
      const [key, text] = params.keep[k]
      await sql.query(k % 2 ? `DELETE FROM "GeoBoundary" WHERE key = $1` : `UPDATE "GeoBoundary" SET geojson = '"old"', found = NOT found, "fetchedAt" = now() - interval '9 days' WHERE key = $1`, [key])
      await app.ask({ op: 'run', case: 'keep', from: k, n: 1 })
      const { rows } = await sql.query(`SELECT geojson::text AS outline, found, now() - "fetchedAt" < interval '1 minute' AS fresh FROM "GeoBoundary" WHERE key = $1`, [key])
      assert.deepEqual(rows, [{ outline: text, found: text !== null, fresh: true }], `${app.name} ${k}`)
    }
  }
  ok(`outlines: ${count * 3} reads, ${read} rows and their circles equal; 40 rows stored by each app, new ones and over old ones`)
}

async function locks() {
  for (const [holder, other] of [[ts, rs], [rs, ts]]) {
    for (const extended of [false, true]) {
      const key = `teacher:${holder.name}:${extended}`
      const done = (holder.send({ op: 'hold', key, extended, ms: 700 }), await holder.read())
      assert.ok(done.held)
      assert.equal((await other.ask({ op: 'try-lock', key, extended })).got, false, 'held by the other app')
      assert.equal((await other.ask({ op: 'try-lock', key, extended: !extended })).got, true, 'the other hash is another lock')
      await holder.read()
      assert.equal((await other.ask({ op: 'try-lock', key, extended })).got, true, 'free after commit')
    }
  }
  ok('both lock forms shut out the other app, in both directions')

  const count = async (lock) => {
    const id = params.listing[0]
    await sql.query(`UPDATE "Listing" SET views = 0 WHERE id = $1`, [id])
    await Promise.all([ts.ask({ op: 'bump', id, times: 150, lock }), rs.ask({ op: 'bump', id, times: 150, lock })])
    return (await sql.query(`SELECT views FROM "Listing" WHERE id = $1`, [id])).rows[0].views
  }
  assert.equal(await count(true), 300)
  const unlocked = await count(false)
  assert.ok(unlocked < 300, 'without the lock updates must get lost, or this test proves nothing')
  ok(`300 read-then-write steps from both apps: 300 kept with the lock, ${unlocked} without`)
}

async function limiter() {
  const key = `shared-${Date.now()}`
  const seen = []
  for (let i = 0; i < 8; i++) seen.push(await (i % 2 ? ts : rs).ask({ op: 'limit', key, limit: 6 }))
  assert.deepEqual(seen.map((r) => r.success), [true, true, true, true, true, true, false, false])
  assert.deepEqual(seen.map((r) => r.remaining), [5, 4, 3, 2, 1, 0, 0, 0])
  assert.deepEqual(Object.keys(seen[0]).sort(), Object.keys(seen[1]).sort())
  assert.ok(Math.abs(seen[6].resetSec - seen[7].resetSec) <= 2 && seen[6].windowSec === seen[7].windowSec)
  ok('one budget: calls 1 to 6 pass, 7 and 8 are refused, whichever app asks')
}

async function keyValue() {
  for (const value of [{ a: 1, b: [2.5, 'Quận 1', null], c: { d: true } }, 'off', 0, [], 1e21, 0.1]) {
    for (const [writer, reader] of [[ts, rs], [rs, ts]]) {
      await writer.ask({ op: 'kv-set', key: 'db-gate:v', value })
      assert.deepEqual((await reader.ask({ op: 'kv-get', key: 'db-gate:v' })).value, value)
    }
  }
  const text = async () => (await sql.query(`SELECT value::text FROM kv_store WHERE key = 'db-gate:v'`)).rows[0].value
  await ts.ask({ op: 'kv-set', key: 'db-gate:v', value: 5 })
  const fromTs = await text()
  await rs.ask({ op: 'kv-set', key: 'db-gate:v', value: 5 })
  assert.equal(await text(), fromTs)
  assert.equal((await ts.ask({ op: 'kv-incr', key: 'db-gate:v', by: 2 })).value, 7)
  assert.equal((await rs.ask({ op: 'kv-incr', key: 'db-gate:v', by: 3 })).value, 10)
  ok('values written by one app read back equal in the other, counters add up')
}

/** The same edit from each app leaves the same row and the same history. */
async function writes() {
  const read = async (id) => ({
    listing: (await sql.query(`SELECT to_jsonb(l) - 'updatedAt' - 'priceDropAt' - 'id' AS row, extract(microseconds FROM "updatedAt")::int % 1000 AS us, "updatedAt" = "priceDropAt" AS same,
        abs(extract(epoch FROM "updatedAt" - (now() AT TIME ZONE 'UTC'))) < 60 AS fresh FROM "Listing" l WHERE id = $1`, [id])).rows[0],
    change: (await sql.query(`SELECT id, "oldPrice", "newPrice" FROM "PriceChange" WHERE "listingId" = $1 ORDER BY "createdAt" DESC LIMIT 1`, [id])).rows[0],
  })
  for (let k = 0; k < 20; k++) {
    const id = params.write[k][0]
    await ts.ask({ op: 'run', case: 'write', from: k, n: 1 })
    const a = await read(id)
    await sql.query(`UPDATE "Listing" SET price = $2, "previousPrice" = NULL WHERE id = $1`, [id, params.write[k][1]])
    await rs.ask({ op: 'run', case: 'write', from: k, n: 1 })
    const b = await read(id)
    assert.deepEqual(b.listing.row, a.listing.row)
    assert.ok(a.listing.fresh && b.listing.fresh && b.listing.us === 0 && b.listing.same)
    assert.deepEqual([b.change.oldPrice, b.change.newPrice], [a.change.oldPrice, a.change.newPrice])
    assert.match(a.change.id, /^c[a-z0-9]{24}$/)
    assert.match(b.change.id, /^c[a-z0-9]{24}$/)
    assert.equal(a.change.id.slice(0, 4), b.change.id.slice(0, 4), 'the time part starts alike')
  }
  ok('20 edits: the same row and history from either app, ids of one shape')
}

await equalRows()
await outlines()
await locks()
await limiter()
await keyValue()
await writes()
await Promise.all([ts.stop(), rs.stop()])
await sql.end()
