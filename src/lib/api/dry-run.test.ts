// @vitest-environment node
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log', () => ({ logError: vi.fn(), logWarn: vi.fn() }))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/admin', () => ({ getAdmin: vi.fn(), getCurrentProfile: vi.fn(), getCurrentProfileId: vi.fn() }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: vi.fn() }))

import { route } from './handler'

let ran: boolean[] = []
const withDry = route({ auth: 'cron', dryRun: true }, async ({ dryRun }) => { ran.push(dryRun) })
const without = route({ auth: 'cron' }, async ({ dryRun }) => { ran.push(dryRun) })
const call = async (h: typeof withDry, q: string) => (await h(new Request(`https://eno.vn/api/cron/x${q}`, { headers: { authorization: 'Bearer s' } }))).status

beforeEach(() => { ran = []; vi.stubEnv('CRON_SECRET', 's') })

describe('the dry-run parameter of a scheduled job', () => {
  it.each(['?dry=1', '?dryRun=1', '?dryRun=true', '?dryRun=YES', '?dryrun=1', '?dry_run=1', '?DRY-RUN=1', '?dryRun=0&dry=1'])('%s: a dry run where one exists, refused where none does', async (q) => {
    expect(await call(withDry, q)).toBe(200)
    expect(ran).toEqual([true])
    expect(await call(without, q)).toBe(400)
    expect(ran).toEqual([true])
  })
  it.each(['', '?max=5', '?dryRun=0', '?dryRun=false', '?dry=no'])('"%s": a real run', async (q) => {
    expect(await call(withDry, q)).toBe(200)
    expect(await call(without, q)).toBe(200)
    expect(ran).toEqual([false, false])
  })
  it.each(['?dryRun=', '?dryRun=2', '?dry=on', '?dryRn=1', '?isDryRun=1', '?dryRun=1&dry=maybe'])('%s: refused, and nothing runs', async (q) => {
    expect(await call(withDry, q)).toBe(400)
    expect(await call(without, q)).toBe(400)
    expect(ran).toEqual([])
  })

  it('every cron route goes through the shared reader, and none reads the parameter itself', () => {
    const dir = join(process.cwd(), 'src/app/api/cron')
    const files = readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).flatMap((d) => readdirSync(join(dir, d)).filter((f) => /^route(\.svc)?\.ts$/.test(f)).map((f) => join(dir, d, f)))
    expect(files.length).toBeGreaterThan(40)
    for (const f of files) {
      const src = readFileSync(f, 'utf8')
      expect(/route\(\{ auth: 'cron'/.test(src) || src.includes('readDryRun(req.url'), f).toBe(true)
      expect(/\.(get|has)\('dry|\^dry/i.test(src), f).toBe(false)
    }
  })
})
