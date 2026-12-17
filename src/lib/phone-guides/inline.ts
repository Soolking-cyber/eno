import { checkHref, type InlineToken } from '@/lib/teach-guides/inline'

/**
 * THE INLINE GRAMMAR OF A PHONE GUIDE (src/content/phone-guides/*.json) — the Teach in Vietnam grammar
 * (src/lib/teach-guides/inline.ts) minus its money token, plus literal square brackets:
 *
 *   **bold text**                         → bold (phone-guide.tsx draws it: <strong>, or a bold span — see there)
 *   [link text](/internal/path)           → an in-site link (HereLink)
 *   [link text](https://example.org/x)    → an outbound link (OfficialLink: noopener nofollow)
 *   [placeholder]                         → the text "[placeholder]" itself, when the "]" is NOT followed by "("
 *
 * ⚠️ WHY THE LITERAL BRACKETS. Two guides tell the reader to open "Settings › [name]" / "Cài đặt › [tên]" — the account row that
 * carries the owner's name. The teach grammar has no way to print a "[", and changing the words was not this move's to make
 * (2026-12-15, step 1 of the phone-guides plan: the pages render exactly as before). So a bracket pair whose "]" is not followed by
 * "(" is text — only letters, digits and spaces may sit inside it, and it may not be followed by " (", so a broken link
 * ("[text] (href)", "[**x**]") still throws instead of printing.
 *
 * ⛔ NO MONEY TOKEN: the phone guides type their đồng ("2,000,000 ₫" in English, "2.000.000 đ" in Vietnamese), and
 * article-money-format.test.ts keeps the English ones in English grouping. A "{{…}}" throws.
 *
 * ⛔ STRICT, AND IT THROWS, like the teach parser: an unclosed "**", a "[" with no "]", a stray "]" or a bad href fail the schema
 * (schema.ts), which the loader (content.ts) runs at module load — a malformed guide fails `next build`.
 */

/**
 * ⚠️ THE EXPLORER'S BROWSE LINK, the one query-string address a phone guide links (the two eSIM guides' "eSIM and data plans", which
 * the pages built with seoBrowseHref and now type: `/?category=services&subcategory=esim`, 2026-12-17). Exactly that address and
 * nothing else with a "?" in it: a guide cannot link another category's browse page (a new one is a decision to make here).
 */
const BROWSE_HREF = /^\/\?category=services&subcategory=esim$/

/** What may sit inside literal brackets: a placeholder word or two ("name", "tên"), nothing that could be markup or a URL. */
const LITERAL_BRACKET = /^[\p{L}\p{N}][\p{L}\p{N} ]*$/u

function fail(src: string, msg: string): never {
  throw new Error(`phone-guides inline: ${msg} in: ${JSON.stringify(src.length > 160 ? `${src.slice(0, 160)}…` : src)}`)
}

export function parsePhoneInline(src: string): InlineToken[] {
  const out: InlineToken[] = []
  let i = 0
  let text = ''
  const flush = () => {
    if (text) out.push({ t: 'text', v: text })
    text = ''
  }
  while (i < src.length) {
    if (src.startsWith('**', i)) {
      const end = src.indexOf('**', i + 2)
      if (end < 0) fail(src, 'unclosed **bold**')
      const inner = src.slice(i + 2, end)
      if (!inner.trim()) fail(src, 'empty **bold**')
      flush()
      // Bold holds text (and literal brackets), never a link or another bold — the teach rule.
      const children = parsePhoneInline(inner)
      if (children.some((c) => c.t !== 'text')) fail(src, 'a link or bold inside **bold**')
      out.push({ t: 'bold', children })
      i = end + 2
      continue
    }
    if (src[i] === '[') {
      const close = src.indexOf(']', i + 1)
      if (close < 0) fail(src, 'a "[" with no "]"')
      const label = src.slice(i + 1, close)
      if (src[close + 1] !== '(') {
        // "[text] (href)" — a link with a space in the wrong place — must not print as text either.
        if (!LITERAL_BRACKET.test(label) || /^\s+\(/.test(src.slice(close + 1))) fail(src, `"[${label}]" is neither a [text](href) link nor a plain placeholder`)
        text += src.slice(i, close + 1)
        i = close + 1
        continue
      }
      const end = src.indexOf(')', close + 2)
      if (end < 0) fail(src, 'a link with no closing ")"')
      if (!label.trim() || /[[\]*{}]/.test(label)) fail(src, `bad link text "${label}"`)
      const target = src.slice(close + 2, end)
      const { href, external } = BROWSE_HREF.test(target) ? { href: target, external: false } : checkHref(target, src)
      flush()
      out.push({ t: 'link', href, label, external })
      i = end + 1
      continue
    }
    if (src.startsWith('{{', i) || src.startsWith('}}', i)) fail(src, 'a {{token}} (phone guides type their money)')
    if (src[i] === ']') fail(src, 'stray "]"')
    text += src[i]
    i += 1
  }
  flush()
  return out
}

/** The plain text a reader sees (bold and links as their words) — for the guards that read the words. */
export function phoneInlineText(src: string): string {
  const walk = (ts: InlineToken[]): string => ts.map((t) => (t.t === 'text' ? t.v : t.t === 'link' ? t.label : t.t === 'bold' ? walk(t.children) : t.text)).join('')
  return walk(parsePhoneInline(src))
}

/** Every href in an inline string, for the link guards. */
export function phoneInlineHrefs(src: string): { href: string; external: boolean }[] {
  return parsePhoneInline(src).flatMap((t) => (t.t === 'link' ? [{ href: t.href, external: t.external }] : []))
}
