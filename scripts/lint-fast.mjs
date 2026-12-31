#!/usr/bin/env bun
/**
 * `bun run lint:fast [paths…]`: the ESLint rules on oxlint (Rust), for the loop while editing. ESLint stays the gate
 * (`bun run lint`, CI): oxlint's JS plugins are alpha and a few Next rules have no oxlint version yet.
 *
 * base.json = the preset rules: `bunx @oxlint/migrate@1.100.0 eslint.config.mjs --output-file scripts/oxlint/base.json`, then delete its
 * `react/jsx-no-literals` override (plugin.mjs has the exact one). Redo it when a preset rule or an ignore changes there.
 * `no-restricted-syntax` and `react/jsx-no-literals` (OWN) are read from eslint.config.mjs on every run.
 * oxlint has no `ignores` inside an override, so a later override puts back what the previous block set. That holds while each
 * block with `ignores` follows the block that covers its files, as today.
 */
import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import eslintConfig from '../eslint.config.mjs'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const config = JSON.parse(readFileSync(join(root, 'scripts/oxlint/base.json'), 'utf8'))
const plugin = join(root, 'scripts/oxlint/plugin.mjs')
const OWN = { 'no-restricted-syntax': 'eno/no-restricted-syntax', 'react/jsx-no-literals': 'eno/jsx-no-literals' }
const glob = (p) => p.replaceAll('\\[', '[[]').replaceAll('\\]', '[]]')

config.jsPlugins = [plugin]
config.overrides ??= []
const before = {}
for (const block of eslintConfig) {
  const rules = Object.fromEntries(Object.entries(OWN).filter(([k]) => block.rules?.[k]).map(([k, v]) => [v, block.rules[k]]))
  if (!Object.keys(rules).length) continue
  if (block.files) {
    config.overrides.push({ files: block.files.map(glob), jsPlugins: [plugin], rules })
    if (block.ignores) {
      const restore = Object.fromEntries(Object.keys(rules).map((k) => [k, before[k] ?? 'off']))
      config.overrides.push({ files: block.ignores.map(glob), jsPlugins: [plugin], rules: restore })
    }
  } else Object.assign((config.rules ??= {}), rules)
  Object.assign(before, rules)
}

// In the root because oxlint matches `files` and `ignorePatterns` from the config's own folder (gitignored).
const file = join(root, '.oxlintrc.generated.json')
writeFileSync(file, JSON.stringify(config))
const args = process.argv.slice(2)
const bin = process.env.OXLINT_BIN || join(root, 'node_modules/.bin/oxlint')
const r = spawnSync(process.execPath, ['--bun', bin, '-c', file, '--quiet', ...(args.length ? args : ['.'])], { cwd: root, stdio: 'inherit' })
process.exit(r.status ?? 1)
