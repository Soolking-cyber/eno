#!/usr/bin/env bun
// A large set of the cases in rust/contract/geo-cases.json, for one run and never committed:
//   bun scripts/contract/geo-cases.ts <file> <cases per route>
//   ENO_GEO_CASES=<file> cargo test --release -p eno-geo --test cases
import { writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { cleanRun } from './lib/env'

cleanRun(fileURLToPath(import.meta.url))
const [file, count] = process.argv.slice(2)
if (!file || !(Number(count) > 0)) { console.error('usage: bun scripts/contract/geo-cases.ts <file> <cases per route>'); process.exit(2) }
await import('./lib/stubs')
const { geoCases } = await import('./lib/geo-cases')
writeFileSync(file, JSON.stringify(await geoCases(Number(count))))
