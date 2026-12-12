import { describe, expect, it } from 'vitest'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

/**
 * ⛔ THE GROWTH RELEASE CONTROLS ARE PINNED AT BUILD (next.config.ts `env`). Next inlines a NEXT_PUBLIC_ variable only when it is SET at
 * build; unset, server code (and the server render of a client component) reads the RUNNING container's env while the browser bundle reads
 * nothing, so a flag present only at runtime would render the server half of a feature on and its browser half off. Each control is defined
 * in `env` as '1' or '', so every bundle carries the value it was built with.
 * ⚠️ This file checks THE THREE CONTROLS NAMED BELOW. It cannot discover a new one: a new build-time control is added to PINNED, to READ
 * and to next.config.ts together. (Other NEXT_PUBLIC_ variables, the site URL or the edition, are always set at build and need no pin.)
 */
const PINNED = ['NEXT_PUBLIC_RENT_CHECK_JOURNEY', 'NEXT_PUBLIC_SELLER_PRICE_HANDOFF', 'NEXT_PUBLIC_OUTCOME_SESSIONS']
const READ = /process\.env\.(NEXT_PUBLIC_(?:RENT_CHECK_JOURNEY|SELLER_PRICE_HANDOFF|OUTCOME_SESSIONS))(.{0,8})/g

describe('growth release controls', () => {
  const config = readFileSync('next.config.ts', 'utf8')
  it.each(PINNED)('%s is pinned at build for server and browser alike', (name) => {
    expect(config).toContain(`${name}: process.env.${name} === '1' ? '1' : ''`)
  })
  it('every reader in src compares with the string 1 (=== or !==), so anything else is off', () => {
    const readers: string[] = []
    for (const f of readdirSync('src', { recursive: true }) as string[]) {
      if (!/\.tsx?$/.test(f) || /\.test\.tsx?$/.test(f) || f.startsWith('generated')) continue
      const src = readFileSync(join('src', f), 'utf8')
      for (const m of src.matchAll(READ)) {
        readers.push(m[1])
        expect(`${f}: ${m[0]}`).toMatch(/ [!=]== '1'/)
      }
    }
    for (const name of PINNED) expect(readers).toContain(name) // each control is really read somewhere (a renamed flag fails here)
  })
  it('no reader uses a bracket or a destructured read: only the dotted literal is replaced at build', () => {
    const dynamic = /process\.env\s*\[\s*['"`]NEXT_PUBLIC_(?:RENT_CHECK_JOURNEY|SELLER_PRICE_HANDOFF|OUTCOME_SESSIONS)|\{[^}]*NEXT_PUBLIC_(?:RENT_CHECK_JOURNEY|SELLER_PRICE_HANDOFF|OUTCOME_SESSIONS)[^}]*\}\s*=\s*process\.env/
    for (const f of readdirSync('src', { recursive: true }) as string[]) {
      if (!/\.tsx?$/.test(f) || /\.test\.tsx?$/.test(f) || f.startsWith('generated')) continue
      expect(`${f}: ${dynamic.test(readFileSync(join('src', f), 'utf8'))}`).toBe(`${f}: false`)
    }
  })
})
