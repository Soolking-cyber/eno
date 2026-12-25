#!/usr/bin/env bun
// `export.ts --check` for ci.yml, which the deploy gate reads: a warning while Next answers everything, an error once rust/routes.toml
// has a group with `on = true`. rust.yml runs export.ts itself and is always strict.
//   --routes=<file>   another routes.toml, for the test; every other argument goes to export.ts
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { ROOT } from './lib/env'

const COMMAND = 'bun scripts/contract/export.ts'

/** Off only if the file says `on = false` once for every group. */
export function anyGroupOn(toml: string): boolean {
  const groups = toml.match(/^\[\[group\]\]/gm)?.length
  return !groups || toml.match(/^on = false\s*(?:#.*)?$/gm)?.length !== groups
}

/** One line for GitHub: the text of an annotation ends at a line break. */
export const annotation = (kind: 'warning' | 'error', text: string): string =>
  `::${kind} title=Contract with the Rust service::${text.replaceAll('%', '%25').replaceAll('\r', '%0D').replaceAll('\n', '%0A')}`

if (import.meta.main) {
  const args = process.argv.slice(2)
  const routes = args.find((a) => a.startsWith('--routes='))?.slice(9) ?? `${ROOT}/rust/routes.toml`
  const r = spawnSync(process.execPath, [fileURLToPath(new URL('./export.ts', import.meta.url)), '--check', ...args.filter((a) => !a.startsWith('--routes='))], { cwd: ROOT, encoding: 'utf8' })
  process.stdout.write(r.stdout)
  process.stderr.write(r.stderr)
  if (r.status !== 0) {
    const on = anyGroupOn(readFileSync(routes, 'utf8'))
    const why = on ? 'The Rust service answers visitors, so this must be repaired first.' : 'No group in rust/routes.toml is on, so nothing is blocked. Before one is:'
    console.log(annotation(on ? 'error' : 'warning', `The Rust service no longer matches the TypeScript code. ${why} Run: ${COMMAND}\n${r.stderr.trim().slice(0, 3000)}`))
    if (on) process.exit(1)
  }
}
