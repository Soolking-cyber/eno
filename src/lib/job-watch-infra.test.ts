import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

/**
 * infra/vn-node/job-watch — emails support@eno.vn when a scheduled job on the box fails. Its own tests run here whenever a
 * python3 ≥ 3.10 is on the PATH, so CI runs them too (as job-mailbox-infra.test.ts does for the job mailbox).
 */
const DIR = join(__dirname, '../../infra/vn-node/job-watch')
const read = (f: string) => readFileSync(join(DIR, f), 'utf8')
const PYTHON = ['python3', 'python'].find((bin) =>
  spawnSync(bin, ['-c', 'import sys; print(sys.version_info >= (3, 10))'], { encoding: 'utf8', timeout: 10_000 }).stdout?.trim() === 'True')

describe('infra/vn-node/job-watch', () => {
  it.skipIf(!PYTHON)('passes its own tests (no network, no systemd, no docker)', () => {
    const r = spawnSync(PYTHON!, ['-B', join(DIR, 'test_eno_job_watch.py')], { encoding: 'utf8', timeout: 60_000 })
    expect(r.status, `${r.stdout}\n${r.stderr}`).toBe(0)
    expect(r.stderr).toMatch(/^OK$/m)
  }, 60_000)

  it('runs the installed copy, and writes to one address only', () => {
    expect(read('eno-job-watch.service')).toMatch(/^ExecStart=\/usr\/bin\/python3 -I \/opt\/eno\/bin\/eno-job-watch\.py$/m)
    expect(read('eno-job-watch.py').match(/[\w.-]+@eno\.vn/g)!.filter((a) => a !== 'support@eno.vn')).toEqual(['no-reply@eno.vn'])
  })
})
