#!/usr/bin/env bun
/**
 * Which part of the database tests runs what, and the proof that the parts together ran everything, each once.
 *   parts.mjs args 2/4         the arguments of `cargo test` for part 2 of 4, one line for each call
 *   parts.mjs proof <dir> 4    compares what the parts wrote down (test.sh, ENO_GATE_RAN) with everything cargo would run
 *
 * The list is cargo's own, never one kept by hand: a new test file is in it with its first commit. SECONDS only balances the parts; a file it does
 * not name counts as NEW. Without packages, so that it runs before any are installed.
 */
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const DIR = join(dirname(fileURLToPath(import.meta.url)), '../../rust/db-tests')
/** How long a file ran on GitHub on 2026-12-29. */
const SECONDS = {
  'tests/uploads.rs': 61, 'tests/pool.rs': 35, 'tests/translate.rs': 31, 'tests/public_reads.rs': 27, 'tests/partner_reads.rs': 23, 'tests/own_chats.rs': 12,
  'tests/own_writes.rs': 8, 'tests/timers.rs': 7, 'tests/transactions.rs': 7, 'tests/search.rs': 4, 'tests/suggest.rs': 4, 'tests/own_reads.rs': 3, 'tests/role.rs': 2,
  'tests/bodies.rs': 0, 'tests/common_words.rs': 0, 'tests/geo.rs': 0, 'tests/plans.rs': 0, 'tests/values.rs': 0, 'src/lib.rs': 0, 'src/bin/worker.rs': 0, doc: 0,
}
const NEW = 20
/** Each file is a program to link. */
const LINK = 15
/** What the first part does besides: the lints, role-test.sh, prepare.sh and both-apps.mjs. */
const ONCE = 75

/** Everything `cargo test` runs in rust/db-tests: `{ file, args }`, and `doc` for the examples in comments. */
export function units(metadata) {
  const [own, ...others] = metadata.packages
  if (!own || others.length) throw new Error('rust/db-tests is one package')
  const root = dirname(own.manifest_path)
  const found = own.targets.filter((t) => t.test).map((t) => {
    const [kind] = t.kind
    const args = { lib: ['--lib'], bin: ['--bin', t.name], test: ['--test', t.name] }[kind]
    if (!args) throw new Error(`${t.name}: parts.mjs does not know how to run a target of the kind ${kind}`)
    return { file: relative(root, t.src_path), args }
  })
  return own.targets.some((t) => t.doctest) ? [...found, { file: 'doc', args: ['--doc'] }] : found
}

/** Heaviest first, each to the part with the least so far. Every part computes the same. */
export function split(all, parts) {
  const weight = ({ file }) => (SECONDS[file] ?? NEW) + LINK
  const out = Array.from({ length: parts }, (_, i) => ({ sum: i === 0 && parts > 1 ? ONCE : 0, units: [] }))
  for (const unit of [...all].sort((a, b) => weight(b) - weight(a) || (a.file < b.file ? -1 : 1))) {
    const least = out.reduce((a, b) => (b.sum < a.sum ? b : a))
    least.sum += weight(unit)
    least.units.push(unit)
  }
  return out.map((part) => part.units)
}

/** `doc` cannot stand beside another target, so it is a call of its own. */
export function calls(units) {
  const doc = units.filter((u) => u.file === 'doc')
  return [units.filter((u) => u.file !== 'doc'), doc].filter((call) => call.length).map((call) => call.flatMap((u) => u.args).join(' '))
}

/** What cargo's own output says it ran. */
export function ran(log) {
  return log.replace(/\x1b\[[0-9;]*m/g, '').split('\n').flatMap((line) => {
    const file = /^\s+Running (?:unittests )?(\S+\.rs) \(/.exec(line)?.[1]
    return file ? [file] : /^\s+Doc-tests /.test(line) ? ['doc'] : []
  })
}

/** What is wrong with the lists of the parts, or nothing. */
export function faults(all, lists, parts) {
  const names = all.map((u) => u.file)
  const got = lists.flat()
  return [
    ...(lists.length === parts ? [] : [`${lists.length} lists of ${parts} parts`]),
    ...names.filter((name) => !got.includes(name)).map((name) => `${name} ran in no part`),
    ...[...new Set(got)].filter((name) => got.indexOf(name) !== got.lastIndexOf(name)).map((name) => `${name} ran more than once`),
    ...[...new Set(got)].filter((name) => !names.includes(name)).map((name) => `${name} is no test of rust/db-tests`),
  ]
}

const metadata = () => JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], { cwd: DIR, encoding: 'utf8', maxBuffer: 1 << 26 }))

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [what, first, second] = process.argv.slice(2)
  const all = units(metadata())
  if (what === 'args') {
    const [part, parts] = (/^([1-9]\d?)\/([1-9]\d?)$/.exec(first ?? '')?.slice(1) ?? []).map(Number)
    if (!part || part > parts) throw new Error('usage: parts.mjs args <part>/<parts>')
    const mine = split(all, parts)[part - 1]
    if (!mine.length) throw new Error(`part ${part} of ${parts} would run nothing`)
    console.log(calls(mine).join('\n'))
  } else if (what === 'proof') {
    const lists = readdirSync(first).map((name) => ran(readFileSync(join(first, name), 'utf8')))
    const wrong = faults(all, lists, Number(second))
    if (wrong.length) {
      console.error(wrong.join('\n'))
      process.exit(1)
    }
    console.log(`${all.length} of ${all.length}, each in one part: ${lists.map((l) => l.length).join(' + ')}`)
  } else throw new Error('usage: parts.mjs args <part>/<parts> | proof <dir> <parts>')
}
