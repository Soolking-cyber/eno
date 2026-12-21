/**
 * A regex literal's `.source` with its non-ASCII letters written as letters again.
 *
 * ⛔ BUN WRITES EVERY NON-ASCII LETTER OF A REGEX LITERAL AS AN ESCAPE (measured 2026-12-21, Bun 1.5, in .ts, .mjs, .js and .cjs
 * alike, so also in the built server chunks the live site loads): `/認証/.source` is "\u8A8D\u8A3C" under Bun and "認証" under Node
 * and Turbopack. Matching is the same either way. Text work on `.source` is not: a character map over it (the concierge's
 * Traditional → Simplified, which needs the letters) or a comparison with a file's text.
 * Only escapes of code points ≥ 0x80 are turned back (an ASCII escape may stand for a regex metacharacter, `\u002E` is a literal
 * dot), only an unescaped `\u` (an even run of backslashes before it), and `\u{…}` only when `flags` has u or v, so the
 * pattern's meaning never changes.
 */
export function regexSourceText(source: string, flags = ''): string {
  // `\u{…}` is an escape only under the u or v flag; without them it reads "the letter u, n times", so it stays.
  const braces = /[uv]/.test(flags)
  return source
    .replace(/(?<!\\)((?:\\\\)*)\\u\{([0-9A-Fa-f]{1,6})\}/g, (m, lead: string, hex: string) => {
      if (!braces) return m
      const n = parseInt(hex, 16)
      return n >= 0x80 && n <= 0x10ffff ? lead + String.fromCodePoint(n) : m
    })
    .replace(/(?<!\\)((?:\\\\)*)\\u([0-9A-Fa-f]{4})/g, (m, lead: string, hex: string) => {
      const n = parseInt(hex, 16)
      return n >= 0x80 ? lead + String.fromCharCode(n) : m
    })
}
