import { describe, expect, it } from 'vitest'
import { regexSourceText } from './regex-source'

describe('regexSourceText: a regex literal\'s source with its letters back, whatever runtime wrote it', () => {
  it('turns the escapes Bun writes for non-ASCII letters back into the letters (the form Node and Turbopack keep)', () => {
    // Strings, not literals, so this test reads the same under every runtime and runner.
    expect(regexSourceText('\\u8A8D\\u8A3C\\u6E08\\u307F|\\u0103\\u00E2\\u0111')).toBe('認証済み|ăâđ')
    expect(regexSourceText('認証済み|ăâđ')).toBe('認証済み|ăâđ')
    expect(regexSourceText('\\uD83D\\uDE00 \\u{1F600}', 'u')).toBe('😀 😀')
    expect(regexSourceText('a\\u{80}', '')).toBe('a\\u{80}') // no u flag: "u" 80 times, not an escape
  })

  it('never changes what the pattern means: ASCII escapes and escaped backslashes stay as written', () => {
    expect(regexSourceText('a\\u002Eb')).toBe('a\\u002Eb') // a literal dot stays a literal dot
    expect(regexSourceText('\\\\u0103')).toBe('\\\\u0103') // a backslash, then the letters "u0103"
    expect(regexSourceText('\\\\\\u0103')).toBe('\\\\ă') // a backslash, then an escaped ă
    for (const s of ['\\u8A8D\\u8A3C', '(?:\\u0111\\u00E3) x', '[\\u0103-\\u1EF9]+', '\\u{1F600}']) {
      const a = new RegExp(s, 'u'), b = new RegExp(regexSourceText(s, 'u'), 'u')
      for (const t of ['認証', 'đã x', 'ăằ', 'abc']) expect(b.test(t), `${s} on ${t}`).toBe(a.test(t))
    }
  })

  it('under the runtime running this test, a literal\'s source comes back as its letters', () => {
    expect(regexSourceText(/認証|ăâđ/u.source, 'u')).toBe('認証|ăâđ')
  })
})
