import { isValidElement, type ReactNode } from 'react'

// ── How far apart the ads inside a text stand (owner, 2027-01-01: "why ads are not placed nicely why 1 after another … not too
// annoying but best practices as many as possible") ─────────────────────────────────────────────────────────────────────────
// Until then an ad stood after every so many SECTIONS, and a section can be one short paragraph: on a topic page two ads were 225px
// apart. Now it is the TEXT between two ads that counts, so an ad never shares a reader's screen with the next one.

/** Characters of text between two ads: measured on all 337 article pages, never less than a phone's screen apart. */
export const AD_GAP_CHARS = 1_500
/** Characters before the first ad (and always two sections). */
export const AD_FIRST_CHARS = 600

/** Chinese, Japanese and Korean characters take twice a Latin letter's room. */
const WIDE_RE = /[ᄀ-ᇿ⺀-鿿가-힯豈-﫿＀-｠]/g
const measure = (s: string) => s.length + (s.match(WIDE_RE)?.length ?? 0)
/** Props that are never read as words. */
const NOT_WORDS = new Set(['className', 'href', 'src', 'id', 'style', 'lang', 'srcSet', 'sizes', 'rel', 'target', 'key'])

/** The characters a reader sees in `node`, near enough to space ads by: the words of elements and of the components inside it. */
export function readingLength(node: ReactNode | unknown, depth = 0): number {
  if (depth > 40 || node === null || node === undefined || typeof node === 'boolean') return 0
  if (typeof node === 'string') return measure(node)
  if (typeof node === 'number') return String(node).length
  if (Array.isArray(node)) return node.reduce<number>((n, x) => n + readingLength(x, depth + 1), 0)
  if (isValidElement(node)) {
    let n = 0
    const props = node.props as Record<string, unknown>
    for (const [k, v] of Object.entries(props)) {
      if (k === 'vi' && 'en' in props) continue // the same words in the other language
      if (NOT_WORDS.has(k) || (k !== 'children' && typeof v !== 'object' && !(typeof v === 'string' && v.includes(' ')))) continue
      n += readingLength(v, depth + 1)
    }
    return n
  }
  // `{ en, vi }` copy handed to a component: one language is shown.
  if (typeof node === 'object' && Object.getPrototypeOf(node) === Object.prototype) {
    return Math.max(0, ...Object.values(node).map((v) => (typeof v === 'object' || (typeof v === 'string' && v.includes(' ')) ? readingLength(v, depth + 1) : 0)))
  }
  return 0
}

/**
 * After which blocks of a text an ad stands, given each block's length: after the second at the earliest, then wherever
 * AD_GAP_CHARS have been read since the last one, `max` in all. Never after the last block (what follows is the page's end or its
 * own links) unless there are only two, or `afterLast`.
 */
export function adPlaces(lengths: readonly number[], max: number, afterLast = lengths.length === 2): number[] {
  const out: number[] = []
  let read = 0
  for (let i = 0; i < lengths.length - (afterLast ? 0 : 1) && out.length < max; i++) {
    read += lengths[i]
    if (i < 1 || read < (out.length ? AD_GAP_CHARS : AD_FIRST_CHARS)) continue
    out.push(i)
    read = 0
  }
  return out
}
