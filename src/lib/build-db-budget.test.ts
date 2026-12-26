import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { poolConfig } from './db-pool-config'

/**
 * ⛔ A build on a Mac must leave room on the production database (next.config.ts, 2026-11-02). Uncapped, 45 connections on top of ~60 live went past ~97, and
 * Postgres refused the live apps as well as the build. Capped, the peak measured 12 (lsof on the tunnel, during a build).
 */
describe('a build on a Mac', () => {
  const config = readFileSync('next.config.ts', 'utf8')
  const cpus = Number(config.match(/MAC_BUILD_CPUS = (\d+)/)?.[1])
  const perWorker = poolConfig({ url: 'postgres://x', build: true, server: false }).max as number

  it('is capped on every Mac, with nothing to match first that could miss', () => {
    expect(config).toMatch(/cpus: process\.platform === 'darwin' \? MAC_BUILD_CPUS : Math\.max\(1, Math\.min\(BOX_BUILD_CPUS, availableParallelism\(\) - 1\)\),\n\s+inlineCss/)
  })

  it('stays at the measured cost: raising it needs a new measurement, not a passing sum', () => {
    expect(cpus * perWorker).toBeLessThanOrEqual(12)
  })
})

/** ⛔ The box builds while it serves: on 2026-12-02 a build took it down to 609 MB available (next.config.ts, Dockerfile, tsconfig.build.json). */
describe("a build's memory on the box", () => {
  const read = (f: string) => readFileSync(f, 'utf8')
  it('page workers stay at the number measured (4 workers, ~5 GB)', () => {
    expect(Number(read('next.config.ts').match(/BOX_BUILD_CPUS = (\d+)/)?.[1])).toBeLessThanOrEqual(4)
  })

  it('the build is stopped at a limit the box can spare, without swap: Bun has no heap limit of its own', () => {
    const sh = read('infra/vn-node/eno-build.sh')
    const gb = Number(sh.match(/^MEM=(\d+)g$/m)?.[1])
    expect(gb).toBeGreaterThanOrEqual(6)
    expect(gb).toBeLessThanOrEqual(8)
    const builds = sh.split('\n').filter((l) => /^[^#]*docker build /.test(l))
    expect(builds).toHaveLength(1)
    expect(builds[0]).toContain('--resource "memory=$MEM" --resource "memory-swap=$MEM"')
  })

  it('the image refuses to build without that limit, before the build itself', () => {
    const d = read('Dockerfile')
    const guard = d.indexOf('NO MEMORY LIMIT ON THIS BUILD')
    expect(guard).toBeGreaterThan(d.indexOf(' AS builder'))
    expect(guard).toBeLessThan(d.indexOf('bun run build && \\'))
    expect(d).toContain('ARG ALLOW_UNCAPPED_BUILD=0\n')
    expect(read('infra/vn-node/eno-build.sh')).not.toContain('ALLOW_UNCAPPED_BUILD')
  })

  it('every stage is the same pinned Bun image, and nothing in it runs Node', () => {
    const from = read('Dockerfile').match(/^FROM .+$/gm) ?? []
    expect(from).toHaveLength(3)
    expect(new Set(from.map((l) => l.split(' ')[1])).size).toBe(1)
    expect(from[0]).toMatch(/^FROM oven\/bun:[\d.]+-slim@sha256:[0-9a-f]{64} AS deps$/)
  })

  it('the build leaves out the test files and nothing else; tsc over tsconfig.json still reads them', () => {
    const base = JSON.parse(read('tsconfig.json')) as { exclude: string[] }
    const build = JSON.parse(read('tsconfig.build.json')) as { extends: string; exclude: string[]; include?: string[]; compilerOptions?: object }
    expect(build.extends).toBe('./tsconfig.json')
    expect([build.include, build.compilerOptions]).toEqual([undefined, undefined])
    expect(base.exclude.filter((x) => !build.exclude.includes(x)), 'every base exclude is repeated (an `exclude` replaces the base one)').toEqual([])
    expect(build.exclude.filter((x) => !base.exclude.includes(x))).toEqual(['**/*.test.ts', '**/*.test.tsx', '**/*.spec.ts', '**/*.spec.tsx', 'e2e', 'src/test', 'src/test-helpers'])
    expect(base.exclude.some((x) => /test|spec|e2e/.test(x)), 'the whole-project check keeps the tests').toBe(false)
    expect(read('next.config.ts')).toContain("process.env.NODE_ENV === 'production' ? { tsconfigPath: 'tsconfig.build.json' } : {}")
    // CI's whole-project check: TypeScript 7 since 2026-12-20, through `bun run typecheck`, over tsconfig.json (no -p to the build config).
    expect(read('.github/workflows/ci.yml')).toMatch(/run: bun run typecheck\n/)
    expect((JSON.parse(read('package.json')) as { scripts: Record<string, string> }).scripts.typecheck).toBe('bun node_modules/typescript-native/lib/tsc.js --noEmit')
  })
})

/** ⛔ One type check per build, never none (next.config.ts `typescript`, 2026-12-22): TypeScript 7 native in `bun run build`, then Next skips its own pass. */
describe("the build's one type check", () => {
  const read = (f: string) => readFileSync(f, 'utf8')
  it('the route validator is written, TypeScript 7 checks the build config, and only then is Next told to skip its pass', () => {
    const build = (JSON.parse(read('package.json')) as { scripts: Record<string, string> }).scripts.build
    const steps = build.split(' && ')
    const gen = steps.indexOf('NODE_ENV=production bun --bun next typegen')
    const check = steps.indexOf('bun node_modules/typescript-native/lib/tsc.js --noEmit -p tsconfig.build.json')
    const next = steps.indexOf('ENO_TYPES_CHECKED=native bun --bun next build')
    expect({ gen: gen >= 0, check: check === gen + 1, next: next === check + 1 }).toEqual({ gen: true, check: true, next: true })
    expect(steps.filter((s) => s.includes('next build'))).toEqual(['ENO_TYPES_CHECKED=native bun --bun next build'])
    expect(build.match(/ENO_TYPES_CHECKED/g)).toHaveLength(1)
    expect(read('next.config.ts')).toContain("ignoreBuildErrors: process.env.ENO_TYPES_CHECKED === 'native',")
    // The route validator typegen writes is only checked if the build config reads it: inherited from tsconfig.json, not replaced.
    expect((JSON.parse(read('tsconfig.json')) as { include: string[] }).include).toContain('.next/types/**/*.ts')
    expect((JSON.parse(read('tsconfig.build.json')) as { include?: string[] }).include).toBeUndefined()
  })

  it('nothing else sets the switch, so a bare `next build` still checks for itself', () => {
    for (const f of ['Dockerfile', 'infra/vn-node/eno-build.sh', 'infra/vn-node/eno-deploy.sh', '.github/workflows/ci.yml', 'scripts/preview.mjs', '.env.example']) {
      expect(read(f), f).not.toContain('ENO_TYPES_CHECKED')
    }
  })
})
