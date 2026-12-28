// The cases the Rust server is tested with (rust/crates/eno-calls/src/telemetry.rs).
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { CallTelemetrySummary, containsIpLikeString } from './telemetry'

type Case = [at: string, put: string | null, kept: string | null]
const cases = JSON.parse(readFileSync(join(process.cwd(), 'rust/contract/call-telemetry-cases.json'), 'utf8')) as {
  base: Record<string, unknown>; fields: Case[]; bodies: [string, string | null][]; ipLike: [string, boolean][]
}
const stored = (body: unknown) => {
  const parsed = CallTelemetrySummary.safeParse(body)
  return parsed.success ? JSON.stringify(parsed.data) : null
}
/** `put` null takes the key out. */
const changed = (at: string, put: string | null) => {
  const body = structuredClone(cases.base)
  const path = at.split('.')
  const key = path.pop() as string
  const place = path.reduce((o, k) => o[k] as Record<string, unknown>, body)
  if (put === null) delete place[key]
  else place[key] = JSON.parse(put)
  return body
}

describe('call telemetry: the cases shared with the Rust server', () => {
  it('judges each field as recorded', () => {
    expect(cases.fields.length).toBeGreaterThan(700)
    for (const [at, put, kept] of cases.fields) {
      expect(stored(changed(at, put)), `${at} ${put}`).toBe(kept === null ? null : JSON.stringify(changed(at, kept)))
    }
  })
  it('judges whole bodies as recorded', () => {
    for (const [body, kept] of cases.bodies) expect(stored(JSON.parse(body)), body).toBe(kept)
  })
  it('finds addresses as recorded', () => {
    for (const [text, found] of cases.ipLike) expect(containsIpLikeString(text), text).toBe(found)
  })
})
