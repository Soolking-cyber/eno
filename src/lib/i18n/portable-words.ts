/**
 * WORDS THE BROWSER MAY NOT HAVE (2026-12-15). Chrome ships no Khmer, Lao or Burmese locale data at all, and its Tamil (like Safari's
 * Chinese for Taiwan) abbreviates "4 hours ago" differently from Node's. The server then wrote "27.99 លាន đ · 4 ម៉ោង មុន", the browser
 * "27.99M đ · 4 hr. ago": React threw the server's page away and drew it again (error #418), and the reader got English. en and vi have
 * always been written by hand for this reason (types.ts timeAgo, vnd.ts); these are the same thing for the other languages that differ.
 * ⚠️ THE WORDS ARE CLDR's, copied from Node's Intl, never invented: portable-words.test.ts compares every one with it. Digits are Latin
 * (as in INTL_LOCALE's `-u-nu-latn`) and no-break marks are left out.
 */
type Unit = 'minute' | 'hour' | 'day' | 'month' | 'year'
/** `#` is the number. `1` and `2` are the language's own words for one and two units back ("yesterday"), where it has them. */
type Ago = Record<Unit, { n: string; 1?: string; 2?: string }> & { now: string }

const AGO: Record<string, Ago> = {
  km: { now: 'ឥឡូវ', minute: { n: '# នាទីមុន' }, hour: { n: '# ម៉ោងមុន' }, day: { n: '# ថ្ងៃមុន', 1: 'ម្សិលមិញ', 2: 'ម្សិលម៉្ងៃ' }, month: { n: '# ខែមុន', 1: 'ខែមុន' }, year: { n: '# ឆ្នាំមុន', 1: 'ឆ្នាំមុន' } },
  lo: { now: 'ຕອນນີ້', minute: { n: '# ນທ. ກ່ອນ' }, hour: { n: '# ຊມ. ກ່ອນ' }, day: { n: '# ມື້ກ່ອນ', 1: 'ມື້ວານ', 2: 'ມື້ກ່ອນ' }, month: { n: '# ດ. ກ່ອນ', 1: 'ເດືອນແລ້ວ' }, year: { n: '# ປີກ່ອນ', 1: 'ປີກາຍ' } },
  my: { now: 'ယခု', minute: { n: 'ပြီးခဲ့သည့် # မိနစ်' }, hour: { n: 'ပြီးခဲ့သည့် # နာရီ' }, day: { n: 'ပြီးခဲ့သည့် # ရက်', 1: 'မနေ့က', 2: 'တစ်နေ့က' }, month: { n: 'ပြီးခဲ့သည့် # လ', 1: 'ပြီးခဲ့သည့်လ' }, year: { n: 'ပြီးခဲ့သည့် # နှစ်', 1: 'ယမန်နှစ်' } },
  ta: { now: 'இப்போது', minute: { n: '# நிமி. முன்' }, hour: { n: '# ம. முன்' }, day: { n: '# நாட்களுக்கு முன்', 1: 'நேற்று', 2: 'நேற்று முன்தினம்' }, month: { n: '# மாத. முன்', 1: 'கடந்த மாதம்' }, year: { n: '# ஆண்டுகளுக்கு முன்', 1: 'கடந்த ஆண்டு' } },
  'zh-Hant': { now: '現在', minute: { n: '# 分鐘前' }, hour: { n: '# 小時前' }, day: { n: '# 天前', 1: '昨天', 2: '前天' }, month: { n: '# 個月前', 1: '上個月' }, year: { n: '# 年前', 1: '去年' } },
}

/** "4 hours ago" in `lang`, or null when Intl is the same on both sides (every other language). `n` 0 is "now". */
export function portableAgo(lang: string, n: number, unit: Unit | 'second'): string | null {
  const w = Object.prototype.hasOwnProperty.call(AGO, lang) ? AGO[lang] : undefined
  if (!w) return null
  if (unit === 'second' || n < 1) return w.now
  const u = w[unit]
  return (n === 1 ? u[1] : n === 2 ? u[2] : undefined) ?? u.n.replace('#', String(n))
}

/** [from, divisor, word glued to or spaced from the figure], largest first. `long` is for a tỷ and up (vnd.ts hugeVnd). */
type Scale = [number, string][]
const SCALE: Record<string, { short: Scale; long: Scale; comma?: true }> = {
  km: { short: [[1e6, ' លាន']], long: [[1e9, ' ប៊ីលាន']] },
  lo: { short: [[1e6, ' ລ້ານ']], long: [[1e9, ' ຕື້']], comma: true },
  // Burmese counts ten millions (ကုဋေ) above one million (သန်း).
  my: { short: [[1e7, ' ကုဋေ'], [1e6, ' သန်း']], long: [[1e7, ' ကုဋေ']] },
  ta: { short: [[1e6, 'மி']], long: [[1e9, ' பில்லியன்']] },
}
const POINT = new Intl.NumberFormat('en-US', { maximumFractionDigits: 6 })
const COMMA = new Intl.NumberFormat('vi-VN', { maximumFractionDigits: 6 })

/** "27.99 លាន" / "1.25 ប៊ីលាន" for an amount the scale reaches, or null when Intl is safe or the amount is below the scale. */
export function portableCompact(lang: string, n: number, form: 'short' | 'long'): string | null {
  const s = Object.prototype.hasOwnProperty.call(SCALE, lang) ? SCALE[lang] : undefined
  const tier = s?.[form].find(([from]) => n >= from)
  return s && tier ? `${(s.comma ? COMMA : POINT).format(n / tier[0])}${tier[1]}` : null
}

/**
 * Month names. A card's first paint is its day and month, so a word or an order that differs shows on every card: Chrome writes the
 * Tamil month before the day, Safari spells Russian March, June and July and Hindi October differently and gives Arabic a comma before
 * the year. `year`: how the year follows ("#"), where it is not a space. `inDate`: the month's form inside a date only (Russian).
 * `monthDay`: a day without its year is written month first (Tamil since CLDR 48, Node 24.22: "ஜன. 14", but "14 ஜன., 2026").
 */
const MONTHS: Record<string, { long?: string[]; short?: string[]; yearFirst?: true; year?: string; inDate?: true; monthDay?: true }> = {
  km: { long: 'មករា|កុម្ភៈ|មីនា|មេសា|ឧសភា|មិថុនា|កក្កដា|សីហា|កញ្ញា|តុលា|វិច្ឆិកា|ធ្នូ'.split('|') },
  lo: { long: 'ມັງກອນ|ກຸມພາ|ມີນາ|ເມສາ|ພຶດສະພາ|ມິຖຸນາ|ກໍລະກົດ|ສິງຫາ|ກັນຍາ|ຕຸລາ|ພະຈິກ|ທັນວາ'.split('|'), short: 'ມ.ກ.|ກ.ພ.|ມ.ນ.|ມ.ສ.|ພ.ພ.|ມິ.ຖ.|ກ.ລ.|ສ.ຫ.|ກ.ຍ.|ຕ.ລ.|ພ.ຈ.|ທ.ວ.'.split('|') },
  my: { long: 'ဇန်နဝါရီ|ဖေဖော်ဝါရီ|မတ်|ဧပြီ|မေ|ဇွန်|ဇူလိုင်|ဩဂုတ်|စက်တင်ဘာ|အောက်တိုဘာ|နိုဝင်ဘာ|ဒီဇင်ဘာ'.split('|'), short: 'ဇန်|ဖေ|မတ်|ဧ|မေ|ဇွန်|ဇူ|ဩ|စက်|အောက်|နို|ဒီ'.split('|'), yearFirst: true },
  ar: { long: 'يناير|فبراير|مارس|أبريل|مايو|يونيو|يوليو|أغسطس|سبتمبر|أكتوبر|نوفمبر|ديسمبر'.split('|') },
  ta: { short: 'ஜன.|பிப்.|மார்.|ஏப்.|மே|ஜூன்|ஜூலை|ஆக.|செப்.|அக்.|நவ.|டிச.'.split('|'), year: ', #', monthDay: true },
  ru: { short: 'янв.|февр.|мар.|апр.|мая|июн.|июл.|авг.|сент.|окт.|нояб.|дек.'.split('|'), year: ' # г.', inDate: true },
  hi: { short: 'जन॰|फ़र॰|मार्च|अप्रैल|मई|जून|जुल॰|अग॰|सित॰|अक्टू॰|नव॰|दिस॰'.split('|') },
}

/** "4 មករា 2026" from plain calendar numbers (`y` / `d` left out when not wanted), or null when Intl is safe. */
export function portableDate(lang: string, at: { y?: number; m: number; d?: number }, month: 'long' | 'short'): string | null {
  const w = Object.prototype.hasOwnProperty.call(MONTHS, lang) ? MONTHS[lang] : undefined
  // ar and km write one form for both; ta, ru and hi need only the short one.
  const names = month === 'short' ? w?.short ?? w?.long : w?.long
  if (!w || !names || (w.inDate && at.d === undefined)) return null
  const name = names[at.m - 1]
  if (w.yearFirst) return [at.y, name, at.d].filter((x) => x !== undefined).join(' ')
  const day = at.d === undefined ? name : w.monthDay && at.y === undefined ? `${name} ${at.d}` : `${at.d} ${name}`
  return at.y === undefined ? day : `${day}${(at.d === undefined ? ' #' : w.year ?? ' #').replace('#', String(at.y))}`
}
