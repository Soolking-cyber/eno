import assert from 'node:assert/strict'
import { readdirSync } from 'node:fs'
import { test } from 'node:test'
import { calls, faults, ran, split, units } from './parts.mjs'

const target = (kind, name, src, more = {}) => ({ kind: [kind], name, src_path: `/r/${src}`, test: true, doctest: false, ...more })
/** As cargo would list the folder as it is. */
const files = readdirSync(new URL('../../rust/db-tests/tests', import.meta.url)).filter((name) => name.endsWith('.rs'))
const metadata = (more = []) => ({
  packages: [{
    manifest_path: '/r/Cargo.toml',
    targets: [target('lib', 'eno_db_tests', 'src/lib.rs', { doctest: true }), target('bin', 'worker', 'src/bin/worker.rs'), ...files.map((f) => target('test', f.slice(0, -3), `tests/${f}`)), ...more],
  }],
})
const all = units(metadata())
const names = (list) => list.map((u) => u.file)
const log = (list) => list.map((u) => (u.file === 'doc' ? '   Doc-tests eno_db_tests' : `     Running ${u.file.startsWith('src') ? 'unittests ' : ''}${u.file} (target/x)`)).join('\n')

test('every file is in one part, however many parts there are', () => {
  assert.equal(all.length, files.length + 3)
  for (const parts of [1, 2, 4, 7]) {
    const lists = split(all, parts)
    assert.deepEqual(names(lists.flat()).sort(), names(all).sort())
    assert.deepEqual(split([...all].reverse(), parts), lists)
  }
})

test('a new file is in a part without being named here, and its absence is seen', () => {
  const grown = units(metadata([target('test', 'brand_new', 'tests/brand_new/main.rs')]))
  assert.ok(split(grown, 4).some((part) => calls(part).join(' ').includes('--test brand_new')))
  assert.deepEqual(faults(grown, split(all, 4).map((part) => ran(log(part))), 4), ['tests/brand_new/main.rs ran in no part'])
})

test('the proof reads what ran, not what was planned', () => {
  const lists = split(all, 4).map((part) => ran(log(part)))
  assert.deepEqual(faults(all, lists, 4), [])
  assert.deepEqual(faults(all, lists.slice(1), 4), ['3 lists of 4 parts', ...names(all).filter((name) => lists[0].includes(name)).map((name) => `${name} ran in no part`)])
  assert.deepEqual(faults(all, [...lists.slice(1), [...lists[0], lists[1][0]]], 4), [`${lists[1][0]} ran more than once`])
  assert.deepEqual(faults(all, [...lists.slice(1), [...lists[0], 'tests/gone.rs']], 4), ['tests/gone.rs is no test of rust/db-tests'])
  assert.deepEqual(ran('\x1b[1m\x1b[32m     Running\x1b[0m tests/a.rs (target/a)\ntest Running ... ok'), ['tests/a.rs'])
})

test('the examples in comments are a call of their own, and an unknown kind is refused', () => {
  assert.deepEqual(calls([{ file: 'doc', args: ['--doc'] }, { file: 'src/lib.rs', args: ['--lib'] }]), ['--lib', '--doc'])
  assert.throws(() => units(metadata([target('example', 'x', 'examples/x.rs')])), /does not know/)
})
