import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('server-only', () => ({}))
vi.mock('@/lib/log', () => ({ logError: vi.fn(), logInfo: vi.fn() }))
import { offerProbability, offerText } from './offer-check'

const answer = (noul: unknown, ok = true) => vi.fn(async (_url: string, _init: RequestInit) => ({ ok, status: ok ? 200 : 500, json: async () => ({ answers: { offer: { noul } } }) }))

describe('the last look at a job post (offer-check.ts)', () => {
  beforeEach(() => { vi.stubEnv('TYPESAFE_API_KEY', 'k') })
  afterEach(() => { vi.unstubAllEnvs(); vi.unstubAllGlobals() })

  it('leaves nothing to reach anyone by: no digit, no address, no link — and pay still reads as pay', () => {
    expect(offerText('Teacher needed 18:00-19:30, 450.000 VND/hour, D7. Zalo 0901 234 567, hr@school.edu.vn https://fb.com/x www.school.vn'))
      .toBe('Teacher needed ##:##-##:##, ###.### VND/hour, D#. Zalo #### ### ###, [link] [link] [link]')
    for (const c of ['fb.com/jane.doe', 'm.me/jane', 'zalo.me/g/abc', 't.me/x', 'bit.ly/x', 'school.edu.vn', 'myschool.app', 'jane.doe@gmail.com', '@janedoe'])
      expect(offerText(`Contact ${c} now`), c).toBe('Contact [link] now')
    for (const c of ['LH.0901 234 567', '090–123–4567', '+84 (0)90 123', '379 010 535', '٠٩٠١٢٣']) expect(offerText(c), c).not.toMatch(/\p{Nd}/u)
    expect(offerText('a '.repeat(2000)).length).toBeLessThanOrEqual(1200)
    expect(offerText('a'.repeat(1199) + '😀').isWellFormed()).toBe(true)
  })

  it('asks the pinned model one question, and never sends a contact detail', async () => {
    const f = answer(0.9); vi.stubGlobal('fetch', f)
    expect(await offerProbability('Tutor wanted, call 0901234567')).toBe(0.9)
    const body = JSON.parse(String(f.mock.calls[0][1].body))
    expect(body.model).toBe('jev-1.14.0')
    expect(Object.keys(body.questions)).toEqual(['offer'])
    expect(JSON.stringify(body)).not.toContain('0901234567')
  })

  it('fails open: no key, an error status, a wrong shape or a dropped connection is "not checked"', async () => {
    for (const f of [answer(0.1, false), answer('no'), answer(7), vi.fn(async () => { throw new Error('down') })]) {
      vi.stubGlobal('fetch', f)
      expect(await offerProbability('x')).toBeNull()
    }
    vi.stubEnv('TYPESAFE_API_KEY', '')
    const f = answer(0.1); vi.stubGlobal('fetch', f)
    expect(await offerProbability('x')).toBeNull()
    expect(f).not.toHaveBeenCalled()
  })
})
