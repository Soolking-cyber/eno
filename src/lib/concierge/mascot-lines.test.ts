import { describe, expect, it } from 'vitest'
import { dueLine, type MascotLine } from './mascot-lines'

const due = (at: Partial<Parameters<typeof dueLine>[0]> = {}) => dueLine({ cookieCard: null, signedIn: false, path: '/', filling: false, said: [], ...at })

describe('which line the mascot says', () => {
  it('a visit without the cookie card, signed out: welcome, then the sign-in offer, then nothing', () => {
    expect(due()).toBe('welcome')
    expect(due({ said: ['welcome'] })).toBe('sign-in')
    expect(due({ said: ['welcome', 'sign-in'] })).toBeNull()
  })
  it('signed in: welcome, then what a tap does, never the sign-in offer', () => {
    expect(due({ signedIn: true })).toBe('welcome')
    expect(due({ signedIn: true, said: ['welcome'] })).toBe('tap')
    expect(due({ signedIn: true, said: ['welcome', 'tap'] })).toBeNull()
  })
  it('not known yet who it is: it waits after the welcome', () => {
    expect(due({ signedIn: null, said: ['welcome'] })).toBeNull()
  })
  it('⛔ the cookie card up: its line once, and nothing else on top of it', () => {
    const all: MascotLine[][] = [['cookies'], ['cookies', 'welcome']]
    for (const signedIn of [true, false, null]) {
      expect(due({ cookieCard: 'first', signedIn })).toBe('cookies')
      expect(due({ cookieCard: 'first', signedIn, said: ['welcome'] })).toBe('cookies')
      for (const said of all) expect(due({ cookieCard: 'first', signedIn, said })).toBeNull()
    }
    expect(due({ said: ['cookies'] })).toBe('welcome') // answered: on it goes
  })
  it('⛔ the card opened over an earlier answer: nothing, since what is on is the visitor\'s own choice', () => {
    for (const signedIn of [true, false, null]) expect(due({ cookieCard: 'again', signedIn })).toBeNull()
  })
  it('⛔ a page being filled in: the welcome and the cookie line, no offer that leads away from it', () => {
    for (const signedIn of [true, false]) {
      expect(due({ filling: true, signedIn })).toBe('welcome')
      expect(due({ filling: true, signedIn, said: ['welcome'] })).toBeNull()
      expect(due({ filling: true, signedIn, cookieCard: 'first' })).toBe('cookies')
    }
  })
  it.each(['/signin', '/auth/callback', '/onboard'])('no offer to sign in on %s', (path) => {
    expect(due({ path, said: ['welcome'] })).toBeNull()
  })
})
