import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { describe, expect, it } from 'vitest'
import * as undici from 'undici'

// vitest reaches the same package through vitest.config.ts's alias, as a separate module instance, so this is `bun test`'s check.
describe.skipIf(!!process.env.VITEST)('the bun test preload', () => {
  it('a bare undici import is the installed package the server loads, not Bun\'s built-in stand-in (a no-op Agent)', () => {
    const real = createRequire(import.meta.url)(`${process.cwd()}/node_modules/undici/index.js`) as typeof undici
    expect(undici.Agent).toBe(real.Agent)
  })
})

// Both runners stay live (vitest for `bun run test:vitest` and the opt-in database notes), so their setups must not drift apart.
describe('the bun test preload and vitest.config.ts agree', () => {
  const preload = readFileSync('src/test/bun-preload.ts', 'utf8')
  const vitest = readFileSync('vitest.config.ts', 'utf8')
  it.each(['SUPABASE_SECRET_KEY', 'NEXT_PUBLIC_ENO_EDITION'])('%s is set to the same test value', (key) => {
    const fromPreload = new RegExp(`process\\.env\\.${key} = '([^']+)'`).exec(preload)?.[1]
    const fromVitest = new RegExp(`${key}: '([^']+)'`).exec(vitest)?.[1]
    expect(fromPreload).toBeTruthy()
    expect(fromPreload).toBe(fromVitest)
  })
  it('both send server-only to the same empty module and undici to the installed package', () => {
    expect(vitest).toContain("find: 'server-only', replacement: fileURLToPath(new URL('./src/test/empty-module.ts'")
    expect(preload).toContain("new URL('./empty-module.ts', import.meta.url)")
    expect(vitest).toContain("replacement: fileURLToPath(new URL('./node_modules/undici/index.js'")
    expect(preload).toContain("new URL('../../node_modules/undici/index.js', import.meta.url)")
  })
})
