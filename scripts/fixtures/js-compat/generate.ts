/** Seeded inputs for the js-compat fixtures: the same seed gives the same inputs on every machine. */

export type Rng = () => number

export function rng(seed: number): Rng {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

/** One seed per function, so adding a function never changes another one's inputs. */
export function seedOf(name: string): number {
  let h = 2166136261
  for (let i = 0; i < name.length; i++) h = Math.imul(h ^ name.charCodeAt(i), 16777619)
  return h >>> 0
}

export const int = (r: Rng, lo: number, hi: number): number => lo + Math.floor(r() * (hi - lo + 1))
export const pick = <T>(r: Rng, xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]
const times = <T>(n: number, f: () => T): T[] => Array.from({ length: n }, f)

const bits = new DataView(new ArrayBuffer(8))
function anyDouble(r: Rng): number {
  bits.setUint32(0, Math.floor(r() * 4294967296))
  bits.setUint32(4, Math.floor(r() * 4294967296))
  return bits.getFloat64(0)
}

const PRICES = [0, 1, 500, 1000, 12_000_000, 8_500_000, 1_234_567, 999_999_999, 1_200_000_000, 1e12]

/** Prices, rates, exact halves and their neighbours, and any bit pattern a double can hold. */
export function num(r: Rng): number {
  const sign = r() < 0.2 ? -1 : 1
  switch (int(r, 0, 9)) {
    case 0: return sign * pick(r, PRICES)
    case 1: return sign * int(r, 0, 2_000_000_000)
    case 2: return sign * (int(r, 0, 100_000) + 0.5)
    case 3: return (sign * int(r, 0, 10_000_000)) / pick(r, [10, 100, 1000, 10_000, 1e6])
    case 4: return sign * r() * pick(r, [1, 10, 1e3, 1e6, 1e9])
    case 5: return (sign * (2 * int(r, 0, 50_000) + 1)) / pick(r, [4, 8, 16, 32, 64])
    case 6: return sign * int(r, 1, 9999) * 10 ** int(r, -12, 24)
    case 7: return sign * (2 ** 53 + int(r, -1000, 1000))
    case 8: {
      const half = sign * (int(r, 0, 1000) + 0.5)
      return half * (1 + int(r, -2, 2) * Number.EPSILON)
    }
    default: return anyDouble(r)
  }
}
export const finite = (r: Rng): number => {
  for (;;) { const x = num(r); if (Number.isFinite(x)) return x }
}

const WORDS = ['Quận 1', 'Đà Nẵng', 'Đống Đa', 'căn hộ', 'nhà nguyên căn', 'thẻ nhớ', 'xe máy', 'Nguyễn', 'điện thoại', 'iPhone 15 Pro',
  'Honda SH 150i', 'apartment', 'Thảo Điền', 'PHÒNG TRỌ', 'ưu đãi', 'Ở', 'ƯƠNG', 'kỹ sư', 'Bình Thạnh', 'STRASSE', 'straße', 'Łódź',
  'ΟΔΟΣ', 'ΣΑΣ', 'İstanbul', 'ışık', 'виза', 'ПРИВЕТ', '签证', '東京', '서울', 'สวัสดี', 'हिन्दी', 'ភាសាខ្មែរ', 'ﬁne', '㎡', '①', 'ｆｕｌｌ', '½']
const EMOJI = ['😀', '❤️', '👍🏽', '👨‍👩‍👧', '🇻🇳', '🏠', '𝒳', '𐐀']
export const SPACES = [' ', '\t', '\n', '\r', '\v', '\f', '\u00a0', '\u1680', '\u2003', '\u2028', '\u2029', '\u202f', '\u205f', '\u3000', '\ufeff']
const NOT_SPACES = ['\u0085', '\u180e', '\u200b', '\u200d', '\u2060', '\u0000', '\u001f', '\u007f']
const MARKS = ['\u0300', '\u0301', '\u0303', '\u0309', '\u0323', '\u0302', '\u031b', '\u0327']
const PUNCT = ['"', '\\', '/', '&', '=', '+', '%', '#', '?', '-', '_', '.', ',', "'", '(', ')', '*', '~', '!', '<', '>', '%20', '%C4%90', '%zz', '%E2%82', '%2B', ';', ':', '@', '$']

function char(r: Rng): string {
  for (;;) {
    const cp = r() < 0.7 ? int(r, 0, 0x24ff) : r() < 0.8 ? int(r, 0x2500, 0xffff) : int(r, 0x10000, 0x1ffff)
    if (cp < 0xd800 || cp > 0xdfff) return String.fromCodePoint(cp)
  }
}
function piece(r: Rng): string {
  const x = r()
  if (x < 0.4) { const w = pick(r, WORDS); return r() < 0.25 ? w.normalize('NFD') : w }
  if (x < 0.5) return pick(r, EMOJI)
  if (x < 0.65) return pick(r, SPACES)
  if (x < 0.7) return pick(r, NOT_SPACES)
  if (x < 0.82) return pick(r, PUNCT)
  if (x < 0.87) return pick(r, ['a', 'e', 'o', 'u', 'đ', 'Σ', 'σ']) + pick(r, MARKS) + (r() < 0.4 ? pick(r, MARKS) : '')
  if (x < 0.93) return String(int(r, 0, 99_999))
  return char(r)
}
/** Always well-formed: a Rust &str cannot hold half a surrogate pair. */
export const text = (r: Rng, max = 8): string => times(int(r, 0, max), () => piece(r)).join('')

const digits = (r: Rng, n: number): string => times(n, () => String(int(r, 0, 9))).join('')
/** Text a caller hands to Number(), parseInt() or parseFloat(). */
export function numericText(r: Rng): string {
  const pad = () => (r() < 0.2 ? pick(r, [...SPACES, ...NOT_SPACES]) : '')
  const sign = pick(r, ['', '', '', '-', '+', '--'])
  const body = (() => {
    switch (int(r, 0, 11)) {
      case 0: return String(int(r, 0, 1e9))
      case 1: return `${digits(r, int(r, 1, 25))}.${digits(r, int(r, 0, 25))}`
      case 2: return `.${digits(r, int(r, 0, 6))}`
      case 3: return `${digits(r, int(r, 1, 4))}${pick(r, ['e', 'E'])}${pick(r, ['', '+', '-', '+-'])}${digits(r, int(r, 0, 3))}`
      case 4: return `${pick(r, ['0x', '0X', '0b', '0o', '0B', '0O'])}${pick(r, ['1', '101', 'ff', '7F', 'g', '', '19', 'dEaD'])}`
      case 5: return pick(r, ['Infinity', 'infinity', 'Infinityx', 'NaN', 'nan', 'inf', 'null', 'true', '1_000', '1e1000', '1e-1000', '5e-324', '00012', '0', '٣', '１'])
      case 6: return `${int(r, 0, 999)}${pick(r, ['px', '%', ' m2', ',5', '.5.5', 'e', 'e+', '.', ' ', '.e3'])}`
      case 7: return String(anyDouble(r))
      case 8: return digits(r, int(r, 15, 40))
      case 9: return times(int(r, 1, 10), () => pick(r, [...'0123456789abcdefABCDEFgz'])).join('')
      case 10: return text(r, 2)
      default: return String(num(r))
    }
  })()
  return pad() + sign + body + pad()
}

/** JSON text as a client could send it: any key order, repeated and number-like keys, every spelling of a number. */
export function jsonText(r: Rng, depth = 3): string {
  const ws = () => (r() < 0.15 ? pick(r, [' ', '\n', '\t', '\r\n  ']) : '')
  const str = () => {
    const s = JSON.stringify(text(r, 3))
    return r() < 0.2 ? s.replace(/[^\x20-\x7e]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`).replace(/\//g, '\\/') : s
  }
  const number = () => {
    const s = String(finite(r))
    if (r() < 0.3 && /^-?\d+$/.test(s)) return `${s}${pick(r, ['.0', '.000', 'e0', 'E+0', '.0e0'])}`
    return r() < 0.05 ? '-0' : r() < 0.05 ? digits(r, 25).replace(/^0*/, '1') : s
  }
  const value = (d: number): string => {
    const x = r()
    if (d > 0 && x < 0.3) {
      const keys = times(int(r, 0, 6), () => (r() < 0.35 ? JSON.stringify(pick(r, ['10', '2', '1', '0', '01', '-1', '1.5', '4294967294', '4294967295', '4294967296', 'id', 'price', 'title', ''])) : str()))
      return `{${ws()}${keys.map((k) => `${k}${ws()}:${ws()}${value(d - 1)}${ws()}`).join(`,${ws()}`)}}`
    }
    if (d > 0 && x < 0.45) return `[${ws()}${times(int(r, 0, 5), () => value(d - 1) + ws()).join(',')}]`
    if (x < 0.7) return number()
    if (x < 0.9) return str()
    return pick(r, ['null', 'true', 'false'])
  }
  return ws() + value(depth) + ws()
}

const two = (n: number) => String(n).padStart(2, '0')
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']
/** The three date forms the server reads: ISO, Postgres text, an HTTP date; sometimes with one character spoiled. */
export function dateText(r: Rng): string {
  const wild = r() < 0.12
  const y = r() < 0.9 ? int(r, 1970, 2099) : int(r, 0, 9999)
  const date = `${String(y).padStart(4, '0')}-${two(int(r, wild ? 0 : 1, wild ? 14 : 12))}-${two(int(r, wild ? 0 : 1, wild ? 33 : 31))}`
  const time = `${two(int(r, 0, wild ? 25 : 23))}:${two(int(r, 0, wild ? 61 : 59))}`
  const seconds = `:${two(int(r, 0, wild ? 61 : 59))}`
  const fraction = r() < 0.5 ? `.${digits(r, int(r, 1, 9))}` : ''
  let s: string
  switch (int(r, 0, 6)) {
    case 0: s = date; break
    case 1: s = pick(r, [date.slice(0, 4), date.slice(0, 7)]); break
    case 2: s = `${date}T${time}${pick(r, ['', seconds + fraction])}${pick(r, ['', 'Z', 'z', '+07:00', '-05:30', '+0700', '+00:00', '+23:59'])}`; break
    case 3: s = `${date}T${time}${seconds}${fraction}Z`; break
    case 4: s = `${date} ${time}${seconds}${fraction}${pick(r, ['+00', '+07', '-03', '+00:00', '+05:30'])}`; break
    case 5: s = `${pick(r, DAYS)}, ${two(int(r, 1, 31))} ${pick(r, MONTHS)} ${int(r, 1970, 2099)} ${time}${seconds} GMT`; break
    default: s = `${pick(r, ['+', '-'])}${String(int(r, 0, 275_760)).padStart(6, '0')}${date.slice(4)}T${time}${seconds}Z`
  }
  if (r() > 0.12) return s
  const at = int(r, 0, s.length)
  return s.slice(0, at) + pick(r, ['', ' ', '0', '7', 'T', 'Z', ':', '-', '+', '.', ',', 'x']) + s.slice(at + int(r, 0, 2))
}
