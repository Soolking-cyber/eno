/** Every function js-compat mirrors: the JavaScript it stands for, hand-picked inputs, and a generator for more. */
import { SPACES, dateText, int, jsonText, num, numericText, pick, text, type Rng } from './generate'

type Recorded = {
  /** The JavaScript expression, for the person reading the fixture. */
  js: string
  edges: unknown[][]
  make: (r: Rng) => unknown[]
  /** What it may throw; any other error stops the recording. */
  throws?: ErrorConstructor
  /** More inputs for the full recording only. */
  more?: () => unknown[][]
  run: (...args: any[]) => unknown
}

const VN = 'Asia/Ho_Chi_Minh'
const NUMBERS = [0, -0, 1, -1, 0.1, 0.5, -0.5, 1.5, 2.5, -2.5, 0.49999999999999994, 1.005, 1.255, 10.235, 12_000_000, 8.5, 1e21, 1e20, 123456789012345680000,
  1e-6, 1e-7, 5e-324, 1.7976931348623157e308, 9007199254740993, 4503599627370495.5, NaN, Infinity, -Infinity]
const STRINGS = ['', ' ', 'Căn hộ 2 phòng ngủ', 'Đà Nẵng'.normalize('NFD'), '😀x', 'x😀', '👨‍👩‍👧', '\ufeffx\ufeff', '\u0085x\u0085', '\u180ex', '\u200bx', 'ΑΣ', 'ΑΣ.', 'Σ', 'İ', 'ß', 'ŉ', 'ﬁ',
  'a"b\\c/d', '\b\f\n\r\t\v\u0000\u001f\u007f', '\u2028\u2029', '<script>', 'a b+c%&=?#', "~!*()'-_."]
const DATES = ['', 'x', '2026-12-25', '2026-02-30', '2026-02-32', '2026-13-01', '2026', '2026-12', '2026-12-25T10:00', '2026-12-25T10:00:00Z', '2026-12-25T10:00:00.1239Z',
  '2026-12-25T10:00:00.999999999Z', '2026-12-25T24:00:00Z', '2026-12-25T24:00:01Z', '2026-12-25T10:00:60Z', '2026-12-25t10:00:00z', '2026-12-25T10:00:00+07:00', '2026-12-25T10:00:00+0700',
  '2026-12-25T10:00:00+07', '2026-12-25T10:00:00+24:00', '2026-12-25T', '2026-12-25T10', '2026-12-25T10:0', '+002026-12-25T00:00:00Z', '-000000-01-01T00:00:00Z', '-000001-01-01T00:00:00Z',
  '+275760-09-13T00:00:00Z', '+275760-09-13T00:00:01Z', '2026-12-25 03:57:00.123456+00', '2026-12-25 03:57:00+07', '2026-12-25 03:57:00', '2026-12-25 03:57:00Z', '2026-12-25 03:57:00.5z', '2026-12-25 03:57', 'Fri, 25 Dec 2026 10:00:00 GMT',
  'Mon, 25 Dec 2026 10:00:00 GMT', '2026-12-25T10:00:00.Z', '2026-12-25T10:00Z', '0000-01-01', '0099-01-01', '2026-00-01', '2026-01-00']

/** From 1976: Vietnam's clock has been UTC+7 without a change since 13 June 1975. */
const instant = (r: Rng): number => int(r, 189_302_400_000, 4_102_444_800_000)
const INSTANTS = [[1_798_192_800_000], [1_788_541_199_999], [1_788_541_200_000], [951_782_400_000], [1_735_664_399_999], [1_735_664_400_000]]
const day = (locale: string, options: Intl.DateTimeFormatOptions, timeZone = VN) => {
  const f = new Intl.DateTimeFormat(locale, { ...options, timeZone })
  return (ms: number) => f.format(ms)
}
const LONG = { day: 'numeric', month: 'long', year: 'numeric' } as const
const SHORT = { day: 'numeric', month: 'short' } as const
const PADDED = { day: '2-digit', month: '2-digit', year: 'numeric' } as const
const date = (js: string, run: (ms: number) => unknown): Recorded => ({ js, edges: INSTANTS, make: (r) => [instant(r)], run })

const NAMES = ['Quận 1', 'Quận 10', 'Quận 2', 'quận 2', 'Đống Đa', 'Đà Nẵng', 'Da Nang', 'Đa Kao', 'an', 'ăn', 'ân', 'àn', 'án', 'ản', 'ãn', 'ạn', 'Ấn', 'ấn', 'o', 'ô', 'ơ', 'u', 'ư', 'd', 'đ', 'z',
  'iPhone 9', 'iPhone 13', 'iPhone 13 Pro', 'iPhone-13', '', ' ', '2026-01-02', '2026-01-02T00:00:00Z', 'cmt78nvif0000', 'cmt78nvif0001', '❤️', '👍', '😀', '한국', '日本', 'Honda', 'honda', 'HONDA', 'nhà-trọ', 'nhà trọ', 'nhà_trọ']
const name = (r: Rng): string => {
  const x = r()
  const w = pick(r, NAMES)
  if (x < 0.4) return w
  if (x < 0.7) return `${w}${pick(r, ['', ' ', '-', '_', '/', '.'])}${pick(r, NAMES)}`
  return x < 0.8 ? w.normalize('NFD') : text(r, 3)
}
const compare = (js: string, run: (a: string, b: string) => number): Recorded => ({
  js, edges: [['', ''], ['a', 'A'], ['đ', 'd'], ['đa', 'dz'], ['Quận 2', 'Quận 10'], ['à', 'á'], ['x-1', 'x 1'], ['é', 'e\u0301']],
  make: (r) => [name(r), name(r)], run: (a: string, b: string) => Math.sign(run(a, b)),
})
const number = (locale: string): Recorded => ({
  js: `new Intl.NumberFormat('${locale}', { minimumFractionDigits, maximumFractionDigits }).format(n)`,
  edges: NUMBERS.flatMap((n) => [[n, 0, 0], [n, 0, 3], [n, 1, 1], [n, 0, 2]]),
  make: (r) => { const max = int(r, 0, 6); return [num(r), int(r, 0, max), max] },
  run: (() => {
    const kept = new Map<string, Intl.NumberFormat>()
    return (n: number, min: number, max: number) => {
      const key = `${min}-${max}`
      let f = kept.get(key)
      if (!f) kept.set(key, (f = new Intl.NumberFormat(locale, { minimumFractionDigits: min, maximumFractionDigits: max })))
      return f.format(n)
    }
  })(),
})
const usd = (locale: string): Recorded => {
  const f = new Intl.NumberFormat(locale, { style: 'currency', currency: 'USD' })
  return { js: `new Intl.NumberFormat('${locale}', { style: 'currency', currency: 'USD' }).format(n)`, edges: NUMBERS.map((n) => [n]), make: (r) => [num(r)], run: (n: number) => f.format(n) }
}
const words = (js: string, run: (s: string) => unknown, max = 8): Recorded => ({ js, edges: STRINGS.map((s) => [s]), make: (r) => [text(r, max)], run })
/** Every code point there is, sixteen to a text. */
const everyCharacter = (): unknown[][] => {
  const all: string[] = []
  for (let cp = 0; cp <= 0x10ffff; cp++) if (cp < 0xd800 || cp > 0xdfff) all.push(String.fromCodePoint(cp))
  return Array.from({ length: Math.ceil(all.length / 16) }, (_, i) => [all.slice(i * 16, i * 16 + 16).join(' ')])
}
const letters = (js: string, run: (s: string) => unknown): Recorded => ({ ...words(js, run), more: everyCharacter })
const numeric = (js: string, run: (s: string) => unknown): Recorded => ({
  js, edges: ['', ' ', '0', '-0', '12.50', '1e3', '0x1F', '-0x1F', '0b11', '0o17', 'Infinity', '-Infinity', '12px', '.5', '5.', '.', '+.5e-2', '1e', '1_000', '\ufeff7', '\u00857', '9007199254740993', '1e400'].map((s) => [s]),
  make: (r) => [numericText(r)], run,
})
const pairs = (r: Rng): [string, string][] => Array.from({ length: int(r, 0, 5) }, () => [text(r, 2), text(r, 3)])
const query = (r: Rng): string => Array.from({ length: int(r, 0, 5) }, () => `${text(r, 2)}${pick(r, ['=', '=', '=', '', '=='])}${text(r, 2)}`).join(pick(r, ['&', '&', '&&']))
const base64Text = (r: Rng): string => {
  const s = Buffer.from(text(r, 4)).toString(pick(r, ['base64', 'base64url'] as const))
  if (r() < 0.6) return s
  const at = int(r, 0, s.length)
  return s.slice(0, at) + pick(r, ['=', '\n', ' ', '!', '-', '_', '+', '/', 'é', '==', 'A']) + s.slice(at)
}
const bytes = (b: Buffer): number[] => [...b]

export const FUNCTIONS: Record<string, Recorded> = {
  number_to_string: { js: 'String(n)', edges: NUMBERS.map((n) => [n]), make: (r) => [num(r)], run: (n: number) => String(n) },
  math_round: { js: 'Math.round(n)', edges: NUMBERS.map((n) => [n]), make: (r) => [num(r)], run: (n: number) => Math.round(n) },
  to_fixed: { js: 'n.toFixed(digits)', edges: NUMBERS.flatMap((n) => [[n, 0], [n, 1], [n, 2]]), make: (r) => [num(r), int(r, 0, r() < 0.8 ? 5 : 20)], run: (n: number, d: number) => n.toFixed(d) },
  to_precision: { js: 'n.toPrecision(digits)', edges: NUMBERS.flatMap((n) => [[n, 1], [n, 3], [n, 12]]), make: (r) => [num(r), int(r, 1, 21)], run: (n: number, d: number) => n.toPrecision(d) },
  integer_to_radix: {
    js: 'n.toString(radix)', edges: [[0, 36], [35, 36], [36, 36], [255, 16], [9007199254740991, 36], [9007199254740991, 2]],
    make: (r) => [r() < 0.5 ? int(r, 0, 4294967295) : Math.floor(r() * 2 ** 53), pick(r, [2, 16, 36])], run: (n: number, radix: number) => n.toString(radix),
  },
  number_from_string: numeric('Number(s)', Number),
  parse_float: numeric('parseFloat(s)', parseFloat),
  parse_int: numeric('parseInt(s, 10)', (s) => parseInt(s, 10)),
  parse_int_auto: { ...numeric('parseInt(s)', (s) => parseInt(s)), make: (r) => { for (;;) { const s = numericText(r); if (!/^[\s\S]?[-+]*0x[0-9a-f]{12}/i.test(s)) return [s] } } },
  parse_int_hex: {
    js: 'parseInt(s, 16)', edges: ['', 'ff', '0xff', '-FF', '0x', 'g', ' 1f', 'fffffffffffff', '12.5'].map((s) => [s]),
    make: (r) => [r() < 0.6 ? int(r, 0, 2 ** 48).toString(16) + pick(r, ['', '', 'z', ' ']) : numericText(r).slice(0, 12).toWellFormed()], run: (s: string) => parseInt(s, 16),
  },
  json_stringify: {
    js: 'JSON.stringify(JSON.parse(text))',
    edges: ['{"price":12000000.0,"b":1,"a":2}', '{"10":1,"2":2,"x":3,"1":4}', '{"a":1,"b":2,"a":3}', '-0', '1e21', '0.1', '9007199254740993', '"\\u00e9\\/\\u2028\\u001f\\u007f"', '[]', '{}', '[[],{}]', ' null ', '{"01":1,"-1":2,"0":3}'].map((s) => [s]),
    make: (r) => [jsonText(r)], run: (s: string) => JSON.stringify(JSON.parse(s)),
  },
  json_stringify_pretty: {
    js: 'JSON.stringify(JSON.parse(text), null, 2)', edges: ['{}', '[]', '{"a":[],"b":{},"c":[1,{"d":2.0}]}'].map((s) => [s]),
    make: (r) => [jsonText(r)], run: (s: string) => JSON.stringify(JSON.parse(s), null, 2),
  },
  json_quote: words('JSON.stringify(s)', JSON.stringify),
  utf16_len: words('s.length', (s) => s.length),
  utf16_slice: {
    js: 's.slice(start, end).toWellFormed()', edges: STRINGS.flatMap((s) => [[s, 0, 1], [s, 1, 4], [s, 0, 80], [s, -2, null], [s, 0, -1], [s, 3, 1], [s, 1, 1]]),
    make: (r) => [text(r), int(r, -12, 30), r() < 0.2 ? null : int(r, -12, 40)], run: (s: string, a: number, b: number | null) => s.slice(a, b ?? undefined),
  },
  trim: words('s.trim()', (s) => s.trim()),
  trim_start: words('s.trimStart()', (s) => s.trimStart()),
  trim_end: words('s.trimEnd()', (s) => s.trimEnd()),
  is_space: {
    js: '/^\\s$/.test(s)', edges: [...SPACES, '\u0085', '\u180e', '\u200b', '\u200d', '\u2060', 'a', '\u0000'].map((s) => [s]),
    make: (r) => [String.fromCodePoint(int(r, 0, 0xd7ff))], run: (s: string) => /^\s$/.test(s),
  },
  to_lower_case: letters('s.toLowerCase()', (s) => s.toLowerCase()),
  to_upper_case: letters('s.toUpperCase()', (s) => s.toUpperCase()),
  normalize_nfc: letters("s.normalize('NFC')", (s) => s.normalize('NFC')),
  normalize_nfd: letters("s.normalize('NFD')", (s) => s.normalize('NFD')),
  normalize_nfkc: letters("s.normalize('NFKC')", (s) => s.normalize('NFKC')),
  normalize_nfkd: letters("s.normalize('NFKD')", (s) => s.normalize('NFKD')),
  date_parse: { js: 'Date.parse(s)', edges: DATES.map((s) => [s]), make: (r) => [dateText(r)], run: (s: string) => Date.parse(s) },
  to_iso_string: {
    throws: RangeError,
    js: 'new Date(ms).toISOString()', edges: [0, -1, 1.9, -1.9, 253_402_300_800_000, -62_167_219_200_001, -62_198_755_200_000, 8.64e15, -8.64e15, 8.64e15 + 1, NaN, Infinity].map((n) => [n]),
    make: (r) => [r() < 0.7 ? int(r, 0, 4_102_444_800_000) : int(r, -8.64e15, 8.64e15)], run: (ms: number) => new Date(ms).toISOString(),
  },
  date_utc: {
    js: 'Date.UTC(y, m, d, h, min, s, ms)', edges: [[2026, 1, 30, 0, 0, 0, 0], [2026, 12, 0, 0, 0, 0, 0], [2024, 1, 29, 0, 0, 0, 0], [99, 0, 1, 0, 0, 0, 0], [100, 0, 1, 0, 0, 0, 0], [2026, -1, 1, 25, -1, 61, 1001], [275760, 8, 13, 0, 0, 0, 1], [2026, NaN, 1, 0, 0, 0, 0]],
    make: (r) => [r() < 0.1 ? int(r, -10, 120) : int(r, 1900, 2100), int(r, -30, 30), int(r, -60, 90), int(r, -30, 50), int(r, -90, 90), int(r, -90, 90), int(r, -1500, 1500)],
    run: (y: number, m: number, d: number, h: number, mi: number, s: number, ms: number) => Date.UTC(y, m, d, h, mi, s, ms),
  },
  utc_fields: {
    js: 'getUTCFullYear, getUTCMonth, getUTCDate, getUTCDay, getUTCHours, getUTCMinutes, getUTCSeconds, getUTCMilliseconds', edges: [[0], [-1], [951_782_400_000]],
    make: (r) => [r() < 0.7 ? int(r, 0, 4_102_444_800_000) : int(r, -8.64e15, 8.64e15)],
    run: (ms: number) => { const d = new Date(ms); return [d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCDay(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds(), d.getUTCMilliseconds()] },
  },
  encode_uri_component: words('encodeURIComponent(s)', encodeURIComponent),
  encode_uri: words('encodeURI(s)', encodeURI),
  decode_uri_component: { throws: URIError, ...words('decodeURIComponent(s)', decodeURIComponent), make: (r) => { const s = text(r, 4); return [r() < 0.5 ? encodeURIComponent(s) + (r() < 0.2 ? pick(r, ['%', '%4', '%FF', '%C0%80', '%ED%A0%80', '%F5%80%80%80']) : '') : s] } },
  query_stringify: { js: 'new URLSearchParams(pairs).toString()', edges: [[[]], [[['a', '']]], [[['q', "Đà Nẵng *-._~!'()+"]]]], make: (r) => [pairs(r)], run: (p: string[][]) => new URLSearchParams(p).toString() },
  query_parse: {
    js: '[...new URLSearchParams(s)]', edges: ['', '?a=1', '??a=1', 'a', '=', '&&a=b&', 'a=b=c', 'a+b=%20c', '%zz=%E2%82', 'a=1&a=2', '\ufeffa=1'].map((s) => [s]),
    make: (r) => [(r() < 0.3 ? '?' : '') + query(r)], run: (s: string) => [...new URLSearchParams(s)],
  },
  base64_encode: words("Buffer.from(s).toString('base64')", (s) => Buffer.from(s).toString('base64')),
  base64url_encode: words("Buffer.from(s).toString('base64url')", (s) => Buffer.from(s).toString('base64url')),
  base64_decode: { js: "[...Buffer.from(s, 'base64')]", edges: ['', 'YQ==', 'YQ', 'YWI=', 'Y', 'YQ==YQ==', '-_-_', '+/+/', 'Y Q\n', '===='].map((s) => [s]), make: (r) => [base64Text(r)], run: (s: string) => bytes(Buffer.from(s, 'base64')) },
  base64url_decode: { js: "[...Buffer.from(s, 'base64url')]", edges: ['', 'YQ==', 'YQ', 'YWI', 'Y', '-_-_', '+/+/', 'Y Q\n'].map((s) => [s]), make: (r) => [base64Text(r)], run: (s: string) => bytes(Buffer.from(s, 'base64url')) },
  default_sort: { js: '[...list].sort()', edges: [[['b', 'a', '😀', '\uffee', 'B', '']]], make: (r) => [Array.from({ length: int(r, 0, 8) }, () => text(r, 2))], run: (l: string[]) => [...l].sort() },
  locale_compare: compare('Math.sign(a.localeCompare(b))', (a, b) => a.localeCompare(b)),
  locale_compare_vi: compare("Math.sign(a.localeCompare(b, 'vi'))", (a, b) => a.localeCompare(b, 'vi')),
  locale_compare_numeric: compare("Math.sign(a.localeCompare(b, 'en', { numeric: true }))", (a, b) => a.localeCompare(b, 'en', { numeric: true })),
  format_number_en: number('en-US'),
  format_number_vi: number('vi-VN'),
  format_usd_en: usd('en-US'),
  format_usd_vi: usd('vi-VN'),
  iso_day_vietnam: date("toLocaleDateString('sv-SE', Vietnam) and Intl 'en-CA' year, month, day", (() => {
    const sv = day('sv-SE', {}), ca = day('en-CA', PADDED)
    return (ms) => { const a = sv(ms), b = ca(ms); if (a !== b) throw new Error('the two formats differ'); return a }
  })()),
  long_date_en: date("Intl 'en-GB' day, long month, year, Vietnam", day('en-GB', LONG)),
  long_date_vi: date("Intl 'vi-VN' day, long month, year, Vietnam", day('vi-VN', LONG)),
  short_date_en: date("Intl 'en-GB' day, short month, UTC", day('en-GB', SHORT, 'UTC')),
  short_date_vi: date("Intl 'vi-VN' day, short month, UTC", day('vi-VN', SHORT, 'UTC')),
  padded_date_en: date("Intl 'en-GB' 2-digit day and month, year, Vietnam", day('en-GB', PADDED)),
  numeric_date_en: date("Intl 'en-GB' numeric day, month, year, UTC", day('en-GB', { day: 'numeric', month: 'numeric', year: 'numeric' }, 'UTC')),
  numeric_date_vi: date("Intl 'vi-VN' numeric day, month, year, UTC", day('vi-VN', { day: 'numeric', month: 'numeric', year: 'numeric' }, 'UTC')),
  minute_stamp_en: date("Intl 'en-GB' 2-digit date and 24-hour time, Vietnam, first comma removed", (() => {
    const f = day('en-GB', { ...PADDED, hour: '2-digit', minute: '2-digit', hour12: false })
    return (ms) => f(ms).replace(',', '')
  })()),
}
