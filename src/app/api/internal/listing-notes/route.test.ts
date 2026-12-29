import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/** THE RUST SERVICE'S WORD THAT IT LEFT NOTES ABOUT LISTINGS. What the notes do: src/lib/core/listing-effects.test.ts. */
vi.mock('@/lib/db', () => ({ db: {} }))
const takeListingNotes = vi.hoisted(() => vi.fn(async () => 2))
vi.mock('@/lib/core/listing-effects', () => ({ takeListingNotes }))
import { POST } from './route'

const SECRET = 'for-tests-'.repeat(4)
const call = (headers: Record<string, string> = {}) =>
  POST(new Request('http://127.0.0.1:3001/api/internal/listing-notes', {
    method: 'POST', body: '{}', headers: { host: '127.0.0.1:3001', 'x-eno-internal': SECRET, 'content-type': 'application/json', ...headers },
  }))

beforeEach(() => { vi.clearAllMocks(); vi.stubEnv('ENO_INTERNAL_SECRET', SECRET) })
afterEach(() => vi.unstubAllEnvs())

describe('POST /api/internal/listing-notes', () => {
  it('takes them, and says how many; the answer is never stored', async () => {
    const res = await call()
    expect(await res.json()).toEqual({ taken: 2 })
    expect(res.headers.get('cache-control')).toContain('no-store')
  })
  it('⛔ only for the service on this machine', async () => {
    const strangers: Record<string, string>[] = [{ 'x-eno-internal': 'x' }, { 'x-eno-internal': '' }, { host: 'eno.vn' }]
    for (const headers of strangers) {
      expect((await call(headers)).status, JSON.stringify(headers)).toBeGreaterThanOrEqual(400)
    }
    expect(takeListingNotes).not.toHaveBeenCalled()
  })
  it('answers 500 when they could not be taken, so that it is asked again', async () => {
    takeListingNotes.mockRejectedValueOnce(new Error('down'))
    expect((await call()).status).toBe(500)
  })
})
