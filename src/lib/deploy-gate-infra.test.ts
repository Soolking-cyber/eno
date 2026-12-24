import { spawnSync } from 'node:child_process'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

/**
 * infra/vn-node/deploy-gate — the CI gate, the nightly-crawl window and the 15-minute watch of eno-deploy.sh. Its own tests run
 * the real script against stubs, here whenever a python3 ≥ 3.10 is on the PATH (as job-watch-infra.test.ts does).
 */
const DIR = join(__dirname, '../../infra/vn-node/deploy-gate')
const PYTHON = ['python3', 'python'].find((bin) =>
  spawnSync(bin, ['-c', 'import sys; print(sys.version_info >= (3, 10))'], { encoding: 'utf8', timeout: 10_000 }).stdout?.trim() === 'True')

describe('infra/vn-node/deploy-gate', () => {
  it.skipIf(!PYTHON)('passes its own tests (no network, no systemd, no docker)', () => {
    const r = spawnSync(PYTHON!, ['-B', join(DIR, 'test_deploy_gate.py')], { encoding: 'utf8', timeout: 280_000 })
    expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0)
    expect(r.stderr).toMatch(/^OK$/m)
  }, 300_000)
})
