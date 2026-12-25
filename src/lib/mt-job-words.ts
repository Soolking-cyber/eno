import { readsAsVietnamese } from '@/lib/detect-lang'

/**
 * THE WORD LISTS OF THE TWELVE NEW LANGUAGES (src/lib/i18n/langs.ts UI_ONLY_LANGS), for mt-job.ts's checks: how each writes a price ("8
 * Millionen", "8 ລ້ານ", "800萬"), and the words a translation may not add (another currency; visa, itinerary and PayPal wording).
 * Owner, 2026-12-02: "also make sure translation picks up new languages for new listings".
 * ⛔ ONLY FOR THOSE TWELVE. The eleven older languages keep the lists in mt-job.ts, measured on their own rows. (One exception: otherChinese also holds Simplified rows to Simplified.) Pure: no database, no React.
 * ⚠️ FAIL CLOSED, AS THERE: a missing word for a THING costs a refusal, tried again the next day; a missing CURRENCY would publish a wrong price.
 * A currency name that is also an everyday word (Spanish "peso" weight, Lao ບາດ wound, Turkish "yen" sleeve) counts only right after an amount.
 * ⚠️ EVERY PATTERN IS NFKC, because the checked text is: Lao ໝ is two letters there, and a pattern typed the other way never matches.
 */
export const NEW_LISTING_LANGS = ['zh-Hant', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he'] as const
export type NewListingLang = (typeof NEW_LISTING_LANGS)[number]
export const isNewListingLang = (l: string | undefined): l is NewListingLang => (NEW_LISTING_LANGS as readonly string[]).includes(l ?? '')
/** The new languages written in Latin letters: no script to check, so an untranslated answer is caught by its words (mt-job.ts refusal). */
export const NEW_LATIN: ReadonlySet<string> = new Set(['fil', 'id', 'de', 'pl', 'es', 'tr'])

const nfkc = (s: string) => s.normalize('NFKC')
const rx = (source: string, flags = 'iu') => new RegExp(nfkc(source), flags)

// ── Amounts ────────────────────────────────────────────────────────────────────
/**
 * ⛔ A SCALE WORD IS READ BY ITS STEM, WITH ANY ENDING (`~`): "milyarlık", "miliaran", "Milliardenprojekt" — lists of forms missed one each time,
 * and an unread "8 billion" is a bare 8, which passes for 8 million (review 4, 2026-12-02). Scale words in a row multiply ("mil millones",
 * "8千億"). A scale word of another language or an unlisted one is NaN: no amount of the source, so refused (mt-job.ts newNumbers).
 * Without `~` the word ends there: Turkish "bin" is 1,000 and "bina" a building, Arabic الف 1,000 and الفندق the hotel.
 */
type Scale = [string, number]
/** Kept from the source, or English, in any language. (The base table also has words that mean something else here: Spanish "mil" is 1,000.) */
const COMMON: Scale[] = [
  ['ngh[iì]n', 1e3], ['ngàn', 1e3], ['triệu', 1e6], ['tỷ', 1e9], ['tỉ', 1e9], ['thousand~', 1e3], ['million~', 1e6], ['billion~', 1e9], ['bn', 1e9], ['k', 1e3], ['tr', 1e6], ['lakh', 1e5], ['crore', 1e7],
]
const SCALES: Record<NewListingLang, Scale[]> = {
  de: [['tausend~', 1e3], ['tsd', 1e3], ['million~', 1e6], ['mio', 1e6], ['milliard~', 1e9], ['mrd', 1e9], ['billion~', 1e12]],
  pl: [['tysi~', 1e3], ['tys', 1e3], ['milion~', 1e6], ['mln', 1e6], ['miliard~', 1e9], ['mld', 1e9], ['bilion~', 1e12]],
  es: [['mil(?:es)?', 1e3], ['mill[oó]n~', 1e6], ['millard~', 1e9], ['bill[oó]n~', 1e12]],
  tr: [['bin(?:[ei]|in|d[ea]n?|l(?:ik|er)\\p{L}*)?', 1e3], ['milyon~', 1e6], ['mn', 1e6], ['milyar~', 1e9], ['mlr', 1e9], ['trilyon~', 1e12]],
  fil: [['libo~', 1e3], ['milyon~', 1e6], ['bilyon~', 1e9]],
  id: [['ribu~', 1e3], ['rb', 1e3], ['juta~', 1e6], ['jt', 1e6], ['mil[iy]ar~', 1e9], ['triliun~', 1e12]],
  ar: [['ألف~|آلاف~', 1e3], ['الف[اي]?|الاف', 1e3], ['مليون~|ملايين~', 1e6], ['مليار~|بليون~|بلايين~', 1e9], ['تري?ليون~', 1e12]],
  he: [['אל(?:ף|פי|פים)', 1e3], ['מי?ליו[ןנ]~', 1e6], ['מי?ליארד~', 1e9], ['[בט]ר?יליו[ןנ]~', NaN]],
  ta: [['ஆயிர~', 1e3], ['இ?லட்ச~', 1e5], ['மில்லிய~', 1e6], ['கோடி~', 1e7], ['பில்லிய~', 1e9]],
  // Written without spaces: the word itself, whatever follows it.
  'zh-Hant': [['[萬万]', 1e4], ['[億亿]', 1e8], ['兆', 1e12], ['千', 1e3], ['百(?=[千萬万億亿兆])', 100], ['十(?=[千萬万億亿兆])', 10]],
  lo: [['ສິບ', 10], ['ຮ້ອຍ', 100], ['ພັນ', 1e3], ['ໝື່ນ', 1e4], ['ແສນ', 1e5], ['ລ້ານ', 1e6], ['ຕື້', 1e9]],
  my: [['ထောင်', 1e3], ['သောင်း', 1e4], ['သိန်း', 1e5], ['သန်း', 1e6], ['ကုဋေ', 1e7], ['ဘီလ(?:ီယ[ံန]်?|ျံ)', 1e9], ['မီလ(?:ီယ[ံန]်?|ျံ)', 1e6]],
}
/** Burmese also writes the unit first: "သိန်း ၈၀" is 80 × 100,000. */
const UNIT_FIRST: Partial<Record<NewListingLang, RegExp>> = { my: rx(String.raw`(သိန်း|သန်း|ကုဋေ|ဘီလီယံ|သောင်း|ထောင်)(?:ပေါင်း)?\s*$`, 'u') }
const NO_SPACE: ReadonlySet<string> = new Set(['zh-Hant', 'lo', 'my'])
const ANY = String.raw`[\p{L}\p{M}]*`
const spell = (w: string) => nfkc(w).replace(/~/g, ANY)
/** Any language's stem, its abbreviations, or a word shaped like "million / billion": next to a number and not this language's, the scale is unclear. */
const UNCLEAR = new RegExp(String.raw`^[^\S\n]{0,3}[-‐‑–]?(?:${Object.values(SCALES).flat().map(([w]) => w).filter((w) => w.split('|').every((x) => x.endsWith('~'))).map(spell).join('|')}|` +
  String.raw`(?:m[iı]l+[iyj]?[oóu]n|m[iı]l+[iyj]ar|(?:b|tr)[iı]l+[iyj]?[oóu]n)|(?:mln|mld|mlr|mrd|mio|tsd|tys|rb|jt)(?![\p{L}\p{M}]))`, 'iu')
export type Units = { read: (tail: string) => { mult: number; len: number } | null; first: (head: string) => number | null }
function unitsOf(lang: NewListingLang): Units {
  const scales = [...SCALES[lang].map(([w, n]): Scale => [NO_SPACE.has(lang) ? `(?:${w})` : `(?:${w})(?![\\p{L}\\p{M}])`, n]), ...COMMON.map(([w, n]): Scale => [`(?:${w})(?![\\p{L}\\p{M}])`, n])]
  const words = scales.map(([w]) => `(${spell(w)})`).join('|')
  // Between a number and its word: spaces, a hyphen ("150-Millionen-Wohnung"; NFKC writes the non-breaking one as U+2010), "na" ("150 na milyon"), 多 ("8多億"); between two words, "de" ("miles de millones").
  const one = new RegExp(String.raw`^(?:[^\S\n]{0,3}(?:na\s|[多餘余幾几])?|[-‐‑–](?=\p{L}{4}))(?:${words})`, 'iu'), next = new RegExp(String.raw`^\.?[^\S\n]{0,2}(?:(?:de|na|ng|من)\s)?(?:${words})`, 'iu')
  return {
    read: (tail) => {
      let mult = 1, len = 0
      for (let m = one.exec(tail); m; m = next.exec(tail.slice(len))) { mult *= scales[m.slice(1).findIndex((g) => g !== undefined)][1]; len += m[0].length }
      return len ? { mult, len } : UNCLEAR.test(tail) ? { mult: NaN, len: 0 } : null
    },
    first: (head) => { const w = UNIT_FIRST[lang]?.exec(head)?.[1]; return w ? (SCALES[lang].find(([s]) => rx(`^(?:${s})$`).test(w))?.[1] ?? NaN) : null },
  }
}
export const NEW_UNITS = Object.fromEntries(NEW_LISTING_LANGS.map((l) => [l, unitsOf(l)])) as Record<NewListingLang, Units>

// ── Currencies ─────────────────────────────────────────────────────────────────
/** Number words' stems, taken with any ending ("مليوني", "ألفي", "Millionen", "milionów"): what a price can be written in without digits. */
const NUMBER_STEMS: Record<NewListingLang, string> = {
  'zh-Hant': '[〇零一二兩三四五六七八九十百千萬万億亿兆]',
  fil: 'libo|daan|milyon|bilyon|isang|dalawa|tatlo|apat|lima|anim|pito|walo|siyam|sampu',
  id: 'se(?:juta|ribu|ratus)|ribu|juta|mili?ar|milyar|triliun|puluh|ratus|belas|satu|dua|tiga|empat|lima|enam|tujuh|delapan|sembilan',
  de: 'tausend|million|milliard|billion|hundert|zwei|drei|vier|fünf|sechs|sieben|acht|neun|zehn|zwölf|zwanzig|dreißig',
  pl: 'tysi|milion|miliard|bilion|dwa|dwie|trzy|czter|pięć|sześ|sied|osiem|dziew|dziesi|sto(?!\\p{L})',
  es: 'mil(?!\\p{L})|mill[oó]n|bill[oó]n|cien|doscient|trescient|quinient|dos|tres|cuatro|cinco|seis|siete|ocho|nueve|diez|quince|veinte|treinta|cuarenta|cincuenta',
  tr: 'bin(?!\\p{L})|milyon|milyar|trilyon|yüz|iki|üç|dört|beş|altı|yedi|sekiz|dokuz|on(?!\\p{L})|yirmi|otuz|kırk|elli|yarım',
  lo: 'ສູນ|ໜຶ່ງ|ນຶ່ງ|ສອງ|ສາມ|ສີ່|ຫ້າ|ຫົກ|ເຈັດ|ແປດ|ເກົ້າ|ສິບ|ຊາວ|ຮ້ອຍ|ພັນ|ໝື່ນ|ແສນ|ລ້ານ|ຕື້|ເງິນ',
  ta: 'ஆயிர|இலட்ச|லட்ச|மில்லிய|பில்லிய|கோடி|நூறு|நூற்ற|பத்து|ஒரு|இரண்டு|மூன்று|நான்கு|ஐந்து|ஆறு|ஏழு|எட்டு|ஒன்பது',
  my: 'ထောင်|သောင်း|သိန်း|သန်း|ကုဋေ|ဘီလီယံ|ရာ|ဆယ်',
  ar: '[أاآ]ل[فو]|[آا]لاف|ملي(?:ون|ار)|ملايين|بلايين|بليون|مئ[ةا]|مائ[ةت]|مئت|عشر|واحد|اثن|ثلاث|[أا]ربع|خمس|ست[ةو]|سبع|ثمان|تسع',
  he: 'אלפ|אלף|מי?ליו|מי?ליאר|מאה|מאות|מאתיים|עשר|שלוש|ארבע|חמש|שש|שבע|שמונ|תשע|שני|שתי|אחד|אחת',
}
/** Before a number word, joined to it: Arabic "in / the", Hebrew likewise. */
const JOINED: Partial<Record<NewListingLang, string>> = { ar: '[وفبكل]?(?:ال)?', he: '[ושהבלכמ]{0,2}' }
/** Between the amount and its currency: "millones DE pesos", "8 Mio. KOREANISCHE Won". In their own letters any word or two may stand there. */
const JOINING = String.raw`(?:de|na|of|ng|di|sa|the|dalam|(?:süd|sud|sur|south|nord|południowo)?(?:kore|corea|japan|japon|japoń|thai|thail|tayland|tajlandz|tajs|chin|phil|filip|swis|suiz|schwei|szwaj|isvi|i̇svi|schwed|szwedz|sue[ck]|swed|norw|norweg|dän|duń|laot|lao|kamb|camb|mexi|meksy|meksi|brit|bryt|brazi|brasil)\p{L}*)\s+`
/**
 * Right after an amount, for a currency name that is also an everyday word ("won", "yen", Spanish "peso", Arabic بات): a digit or a number word
 * with any ending, then at most a full stop and a joining word. Not a comma: "8 Mio. VND, Yen Hoa" is a price and a ward.
 */
function afterAmount(lang: NewListingLang): string {
  const stems = nfkc(NUMBER_STEMS[lang])
  if (lang === 'zh-Hant') return String.raw`(?<=(?:\d|${stems})\s*[多餘余個整]?)`
  if (NO_SPACE.has(lang)) return String.raw`(?<=(?:\d|${stems})[^\s.,၊။]{0,6}\s*)`
  const units = [...SCALES[lang], ...COMMON].map(([w]) => spell(w)).join('|')
  const number = String.raw`(?:\d[\p{L}\p{M}]*|(?<!\p{L})${JOINED[lang] ?? ''}(?:${stems})[\p{L}\p{M}]*|(?<!\p{L})(?:${units})(?![\p{L}\p{M}]))`
  const between = NEW_LATIN.has(lang) ? `(?:${JOINING}){0,2}` : String.raw`(?:[\p{L}\p{M}]+\s+){0,2}`
  return String.raw`(?<=${number}\.?\s*${between})`
}
/** Burmese names the currency before the amount too: "ကျပ် ၈ သန်း". */
const MY_BEFORE = String.raw`(?=\s*(?:\d|သိန်း|သန်း|သောင်း|ထောင်|ကုဋေ))`
const W = (alternatives: string) => String.raw`(?<!\p{L})(?:${alternatives})(?!\p{L})`
/** One letter script, one word: Arabic with its joined "and / the / with / in", Hebrew likewise, and any ending of up to three letters. */
const AR = (w: string) => String.raw`(?<!\p{L})[وف]?[بكل]?(?:ال|لل)?(?:${w})\p{L}{0,3}(?!\p{L})`
const HE = (w: string) => String.raw`(?<!\p{L})[ושהבלכ]{0,3}(?:${w})(?:ים|ות|ה|י)?(?!\p{L})`
/** A word's beginning, with any ending. */
const L = (w: string) => String.raw`(?<!\p{L})(?:${w})\p{L}*`

export type CurrencyFamily = { kind: string; re: { test(text: string): boolean }[] }
/**
 * ⛔ A SOURCE THAT NAMES NO FOREIGN CURRENCY GETS NONE, IN ANY FORM, ANYWHERE IN THE ANSWER. Every currency but the dong, by its STEM, with the
 * prefixes and endings its language puts on it — never "right after a number": a dual or a number word the list did not know let "مليوني
 * ريال" through (reviews, 2026-12-02). Only a name that is also an everyday word (`near`) needs an amount before it (afterAmount). A refusal
 * costs a reader today's text; a miss publishes a wrong price. `kind` matches mt-job.ts FOREIGN_CURRENCIES, whose words also count as the
 * source naming that currency. Vietnamese names ("đô la") too.
 */
function currenciesOf(lang: NewListingLang): CurrencyFamily[] {
  const A = afterAmount(lang)
  type Per = Partial<Record<NewListingLang, string>>
  // After an amount only. The word alone is looked for first: the amount's pattern is long, and compiled only for a text that has the word.
  const after = (word: string) => {
    // Not from inside a word: Arabic ثلاثين (thirty) and الاثنين (Monday) are no "three yen".
    const alone = rx(word), full = rx(`${A}${NO_SPACE.has(lang) ? '' : String.raw`(?<![\p{L}\p{M}])`}(?:${word})`)
    return { test: (text: string) => alone.test(text) && full.test(text) }
  }
  // `all`: English, codes and symbols, in all twelve (`E`: after an amount only). `only`: the language's own stems. `near`: its own homographs.
  const fam = (kind: string, all: (string | { near: string } | { code: string })[], only: Per = {}, near: Per = {}): CurrencyFamily => ({
    kind,
    re: [...all.map((x) => (typeof x === 'string' ? rx(x) : 'code' in x ? code(x.code) : after(x.near))), ...(only[lang] ? [rx(only[lang])] : []), ...(near[lang] ? [after(near[lang])] : [])],
  })
  const E = (w: string) => ({ near: W(w) }) // an English name that is a word or a surname too
  // ⛔ A CODE COUNTS IN CAPITALS, OR RIGHT BESIDE AN AMOUNT: "Lak" is in Đắk Lắk, Turkish "3. Cad." is a street, "try" and "pen" are words.
  const code = (list: string) => {
    const capitals = new RegExp(String.raw`(?<!\p{L}|[DĐ][AĂẮ]K[\s-])(?:${list.toUpperCase()})(?!\p{L})`, 'u'), before = rx(String.raw`(?<!\p{L})(?:${list})(?=\s?\d[\d.,]{2})`)
    const beside = after(W(list) + (lang === 'tr' ? String.raw`(?!(?<=cad)\.)` : ''))
    return { test: (text: string) => capitals.test(text) || before.test(text) || beside.test(text) }
  }
  const end = String.raw`(?!\p{L})`, mark = String.raw`(?![\p{L}\p{M}])`
  return [
    fam('won', ['₩', { code: 'krw' }, E('wons?'), String.raw`(?<!\p{L})wons?(?=\s*(?:${JOINING})?:?\s*\d)`], {
      'zh-Hant': '韓[元圓圜幣]|韩元', lo: 'ເງິນວອນ', my: `(?:ကိုရီးယား\\s*)ဝမ်(?!း)|ဝမ်(?!း)${MY_BEFORE}`,
    }, {
      lo: 'ວອນ', ta: `வ[ொோ]ன்`, my: 'ဝမ်(?!း)', ar: String.raw`(?:ال)?وون(?:ات|ين|ا)?${end}`, he: String.raw`ה?וו?ון(?:ים)?${end}`,
      pl: `won(?:y|ów|ami|ach|om)?${end}`, es: `wones${end}`, tr: `won(?:u|a|luk|dan|dur)?${end}`,
    }),
    fam('yen', [{ code: 'jpy' }, E('yens?'), String.raw`(?<=\d\s*)yên(?!\p{L}|\s*(?:tĩnh|bình|tâm))|yên nhật`], {
      'zh-Hant': '日[圓元幣]', lo: 'ເງິນເຢນ', my: `ဂျပန်\\s*ယန်း|ယန်း${MY_BEFORE}`, es: L('yenes'),
    }, {
      'zh-Hant': '円', lo: 'ເຢນ', ta: 'யென்', my: 'ယန်း', ar: String.raw`(?:ال)?ين(?:ا|ات)?${end}`, he: String.raw`ה?ין${end}`,
      pl: `jen(?:y|ów|ami|ach|om)?${end}`, tr: String.raw`yen(?:e|lik|den|dir)?${end}|(?<=japon\p{L}*\s+)yeni${end}`,
    }),
    fam('yuan', [W('yuan(?:s|es|lar)?'), { code: 'rmb|cny' }, L('renminbi'), String.raw`nhân dân tệ|(?<=\d\s*)tệ(?!\p{L})`], {
      // 元 / 圓 / 塊 after a number only: 單元 is a flat, 圓桌 a round table, 2塊電池 two batteries (塊 before a thing). The Taiwan dollar (元, 台幣) is here too.
      'zh-Hant': '人民[幣币]|[港臺台新]幣|港元|[港台]币', lo: 'ເງິນຢວນ|ຫຍວນ', ta: 'யுவான்', my: 'ယွမ်', ar: AR('يوان'), he: HE('יואנ?ן?'), tr: L('yuan'),
    }, {
      'zh-Hant': String.raw`元|圓(?![形桌])|[塊块](?=[錢钱多左起每一至到以上半越]|(?!\p{Script=Han}))|(?<=[百千萬万億亿]\s*[多餘余]?)[塊块]`, lo: 'ຢວນ', pl: `juan(?:y|ów|ami|ach|om)?${end}`,
    }),
    // "dollar" with any beginning and ending: Singapurdollar, dólares, dolarów, dolarlık.
    fam('dollar', [String.raw`\$`, { code: 'usd|aud|cad|nzd|sgd|hkd|twd|ntd' }, 'dollar|dólar', L('dolar(?!sa)|dolyar'), String.raw`đô[\s-]?la|(?<=\d\s*)đô(?!\p{L}|\s*thị)`], {
      'zh-Hant': '美元|美金|[加澳紐]幣|[加澳新紐]元', lo: 'ໂດລ|ດອ[ນລ]ລ?າ', ta: 'ட[ாொ]லர', my: 'ဒေါ်လာ', ar: 'دولار', he: 'דולר',
    }),
    // Turkish "baht" is also luck; Filipino, Indonesian and the rest have no such word.
    fam('baht', ['฿', { code: 'thb' }, lang === 'tr' ? E('bahts?') : L('baht'), 'bạt thái'], {
      'zh-Hant': '[泰]?[銖铢]|泰幣', lo: 'ເງິນບາດ|ບາດໄທ', my: `ထိုင်း\\s*ဘတ်|ဘတ်ငွေ|ဘတ်(?!စ်|ဂျက်)${MY_BEFORE}`, he: HE('באהט'),
    }, {
      lo: 'ບາດ(?!ແຜ|ເຈັບ)', ta: `பா(?:ட்|த்|ஹ்ட்)${mark}`, my: 'ဘတ်(?!စ်|ဂျက်)', ar: String.raw`(?:ال)?با(?:ه)?ت${end}`, he: String.raw`ה?ב[אה]{0,2}ט${end}`, pl: `bat(?:y|ów|ami|ach|om)${end}`,
    }),
    fam('rouble', ['₽', L('rouble|rubl|rubel'), W('rúp')], {
      'zh-Hant': '盧布|卢布', lo: '[ຣຮລ]ູເບ', ta: 'ரூபிள்', my: 'ရူဘယ်', ar: AR('روبل'), he: HE('רובל'),
    }),
    fam('rupee', ['₹', { code: 'inr' }, L('rupee'), W('rupi(?:a|as|e|en|i|ę|ą|ach|ami|om|ler|si|ye|lik|den)?'), String.raw`(?<!\p{L})rs\.?\s?(?=\d)`], {
      // ரூ is also the start of ரூம் (room): the short form counts only before a number. Arabic روبيان is shrimp, روبي a ruby.
      'zh-Hant': '盧比|卢比', lo: '[ຣຮ]ູປີ', ta: String.raw`ரூபா(?:ய|வ|${mark})|(?<![\p{L}\p{M}])ரூ\.?\s*(?=\d)`, my: 'ရူပီး', ar: AR('روبي(?:ة|ه|ات|تين|تان)'), he: HE('רופי'),
    }),
    fam('rupiah', [{ code: 'idr' }, L('rupiah'), String.raw`(?<!\p{L})rp\.?\s?(?=\d)`], { 'zh-Hant': '印尼[盾幣]|盧比亞', lo: '[ຣຮ]ູເປຍ', ta: 'ரூபியா', my: 'ရူပီးယား' }),
    fam('ringgit', [{ code: 'myr' }, L('ringgit')], { 'zh-Hant': '令吉|林吉特|馬幣|零吉', lo: '[ຣລ]ິງກິດ', ta: 'ரிங்கிட்', my: 'ရင်းဂစ်', ar: 'ري?ن[جغق]ي?ت', he: 'רינגיט' }),
    { kind: 'ringgit', re: [/(?<![\p{L}\d])RM\s?\d/u] }, // capitals: "rm" is not money
    // Europe is another word everywhere but Tamil and Lao, where it starts the same. Not the Euro plug ("Eurostecker") without an amount.
    fam('euro', ['€', W(String.raw`eur|euro(?:s|l[uy]\p{L}*|y\p{L}*|da\p{L}*|nun)?|avro\p{L}*|euro(?:betr|preis|wert|cent)\p{L}*`)], {
      'zh-Hant': '歐元|欧元', lo: '(?:ເອີໂຣ|ຢູໂ[ຣລຮ])(?![ບປ])', ta: 'யூரோ(?!ப)', my: 'ယူရို', ar: AR('يورو'), he: String.raw`(?<!\p{L})[והבלכמ]{0,2}(?:אירו|יורו)${end}`,
    }),
    // "lb" is here so that a source that says pounds may be translated with the word: in German, Polish, Spanish the weight is the same word.
    fam('pound', ['£', W('pounds?|lbs?'), { code: 'gbp' }, 'sterling|szterling|sterlin', 'bảng anh'], {
      'zh-Hant': '英[鎊镑]', ta: 'பவுண்ட', my: 'စတာလင်|ပေါင်စတာ', ar: AR('جني[هة]') + '|[إا]?سترليني|باوند', he: HE('פאונד') + '|ליש["״]ט|שטרלינג', es: 'esterlina',
    }, {
      lo: 'ປອນ', my: 'ပေါင်(?!း|မုန့်)', de: `pfund${end}`, pl: 'funt', es: `libras?${end}`, fil: `libra${end}`,
    }),
    // Spanish "peso" is weight and "piso" a flat or a floor: pesos only after an amount there. Filipino "piso" is the peso.
    fam('peso', ['₱', W('mxn'), lang === 'es' ? E('pesos?') : L(lang === 'fil' ? 'peso|piso' : 'peso(?!n|t)')], {
      'zh-Hant': '披索|比索', lo: 'ເປໂຊ', ta: 'பெசோ', my: 'ပီဆို', ar: AR('بي[زس]و'),
    }, { he: String.raw`פ[זס]ו${end}` }),
    { kind: 'peso', re: lang === 'fil' ? [/(?<![\p{L}\d])P\s?\d{1,3}(?:[.,]\d{3})+/u] : [] },
    // Polish "złoty" is also golden ("iPhone 15 złoty"): the currency is złotych, złotówka, or any form after millions or thousands.
    fam('zloty', [W('zł'), { code: 'pln' }, L('zlot(?:y|i)')], {
      pl: String.raw`(?<!\p{L})złotych${end}|złotów|(?<=\d\d\s*)złote${end}|(?<=(?:mln|mld|tys|milion\p{L}*|miliard\p{L}*|tysi\p{L}+)\.?\s*)złot\p{L}+`,
      'zh-Hant': '茲羅提', ar: 'زلوتي', he: 'זלוטי',
    }),
    fam('lira', ['₺', lang === 'pl' ? W('lir(?:a|y|ę|ą|ów|ach|ami|om)?') : lang === 'tr' ? L('lira') : W('liras?')], { 'zh-Hant': '里拉', ar: AR('لير(?:ة|ا|ات|تين|تان|ه)'), he: String.raw`(?<!\p{L})[ושהבלכמ]{0,2}ליר(?:ה|ות)${end}`, ta: 'லிரா', lo: 'ລີຣາ', my: 'လီရာ' }),
    { kind: 'lira', re: [/(?<!\p{L})TL(?!\p{L})/u, code('try')] },
    // Hebrew משקל is weight: no joined מ here.
    fam('shekel', ['₪', W('ils|nis'), L('shekel|schekel|szekl|szekel|séquel|şekel')], { he: String.raw`(?<!\p{L})[ושהבלכ]{0,2}שקל(?:ים|י)?${end}|(?<!\p{L})[ושהבלכמ]{0,2}ש["״׳']{1,2}ח${end}`, ar: AR('شيكل|شواكل|شيقل|شواقل'), 'zh-Hant': '謝克爾' }, { he: `שח${end}` }),
    // Arabic "ريال مدريد" is a football club, مونتريال a city; Hebrew ריאלי is realistic.
    fam('gulf', [{ code: 'aed|kwd|sar|omr|qar|bhd|jod|iqd' }, L('dirham|dirhem|dírham|dinar(?!i)|riyal|rial')], {
      ar: AR(String.raw`دراهم|درهم|دنانير|دينار|ريال(?!\s+مدريد)|ریال`), he: HE('די?רהם|די?רהמ') + '|דינרים', 'zh-Hant': '迪拉姆|第納爾|里亞爾|里亚尔', ta: 'திர்ஹ|(?<![\\p{L}\\p{M}])(?:தினார|ரியால)', lo: 'ດີແຮມ', my: 'ဒါဟမ်',
    }, { he: String.raw`(?:דינר|ריאל)(?:ים)?${end}`, my: 'ဒီနာ|ရီယ[ယာ]' }),
    // Spanish "riel" is a rail, "kip" a short word anywhere: after an amount. Lao ກີບ and Burmese ကျပ် are the readers' own money.
    fam('neighbour', ['₭|៛', { code: 'mmk|khr|lak' }, L('kyat'), E('kips?|riels?')], {
      'zh-Hant': '基普|緬元|緬幣|瑞爾', lo: '(?<!ເ)ກີບ', my: `ကျပ်${MY_BEFORE}|(?<!အ)ကျပ်ငွေ|မြန်မာ\\s*ကျပ်`, ta: 'கியாட்',
    }, { my: 'ကျပ်', ar: String.raw`(?:ال)?(?:كيب|كيات)(?!\s+تاون)${end}`, he: String.raw`(?:קיפ|קיאט)${end}`, pl: `kip(?:y|ów)${end}|riel(?:e|i)${end}` }),
    fam('franc', [{ code: 'chf' }, E('francs?|francos?|franken|fran[kg](?:ów|i|a|ı|lık)?')], { 'zh-Hant': '法郎', ar: AR('فرنك'), he: 'פרנקים', ta: 'ஃபிராங்க்', es: 'francos suizos', id: 'franc? swis', de: String.raw`schweizer franken` },
      { lo: 'ຟຣັງ', my: 'ဖရန့်', he: `פרנק${end}` }),
    // The rest a price might be turned into. Crowns, rands, reals and soles are everyday words.
    fam('other', [W('bitcoins?|usdt|tether|manat(?!ili)\\p{L}*|forint\\p{L}*|hryvnia\\p{L}*|hrywn\\p{L}*|hrywien|hrywnja|tenge|bol[ií]var(?:es)?|soles(?=\\s+peruanos)'), E(String.raw`crowns?|rands?|reais|reals?|reales|soles|taka`)], {
      'zh-Hant': '克朗|比特幣|泰達幣|蘭特|福林', ar: 'بيتكوين|تيثر', he: 'ביטקוין', es: W('c[eé]ntimos?|centavos?'), tr: L('kuruş'), fil: L('sentimo|sentimos'), lo: 'ບິດຄອຍ', ta: 'பிட்காயின்', my: 'ဘစ်ကွိုင်',
    }, {
      de: `kronen?${end}|cents?${end}|rand${end}`, pl: String.raw`(?:szwedzkich |norweskich |duńskich |czeskich )?koron(?:y|a)?${end}|cent(?:y|ów)${end}|rand(?:y|ów)${end}`, es: `coronas${end}`, tr: `kron(?:a|u|luk)?${end}|sent${end}`,
      id: `sen${end}`, ar: String.raw`كرون(?:ة|ات)${end}|راند${end}|سنتا?ت?${end}`, he: String.raw`כתר(?:ים)?${end}|סנט(?:ים)?${end}`,
    }),
    { kind: 'other', re: [code('sek|nok|dkk|czk|huf|uah|zar|brl|bdt|kzt|ars|cop|clp|pen|btc')] },
    { kind: '¥', re: [/¥/u] }, // yen or yuan: neither is the dong
  ]
}
export const NEW_CURRENCIES = Object.fromEntries(NEW_LISTING_LANGS.map((l) => [l, currenciesOf(l)])) as Record<NewListingLang, CurrencyFamily[]>

// ── What eno.vn may not offer ──────────────────────────────────────────────────
/**
 * Visa, residence-permit, tenant-registration, itinerary and PayPal wording, per language; mt-job.ts VISA_FAMILIES also applies ("visa", "itinerar…",
 * "paypal" in Latin letters). ⚠️ Every form is tested ALONE, with the everyday words that look like it (mt-job-words.test.ts STAY).
 * ⛔ `register` IS NOT `permit`: registering a tenant with the police ("đăng ký tạm trú") is routine on a rental and may be said when the source
 * says it; a residence permit, permanent residence or immigration only when the source speaks of THOSE (review, 2026-12-02).
 */
const FORBIDDEN: Record<NewListingLang, { visa?: string; permit: string; register: string; itinerary?: string; paypal?: string }> = {
  // 簽 alone is signing: 簽約, 免簽約金, 電子簽名, 續簽一年 (a lease).
  'zh-Hant': { visa: '簽[証證]|(?:免|辦|落地|旅遊|觀光|工作|商務|學生|探親|電子|返)簽(?![約名字署收訂合到章核單])', permit: '居留(?!登記|登錄|申報)|永居|永久居|移民|暫住證|居住證|入境許可', register: '(?:暫住|居留|臨時居住|戶口)(?:登記|登錄|申報)', itinerary: '行程[單規]|旅行行程|旅遊行程|旅程規劃' },
  // "bisa" is Filipino for effect and Indonesian for "can": never the visa.
  fil: { visa: W('visang'), permit: String.raw`(?:permiso|permit|pahintulot) (?:sa|ng|na) (?:pani)?nirahan|permanenteng (?:paninirahan|residen\p{L}*)|(?<!\p{L})[ie]migra(?:syon|nte)\p{L}*`, register: String.raw`rehistro\p{L}* ng (?:pansamantalang )?paninirahan`, itinerary: 'plano ng (?:pag)?(?:lalakbay|biyahe)' },
  id: { visa: W('(?:ber)?visa(?:nya|mu|ku|kah)?'), permit: String.raw`i[zj]in tinggal|penduduk tetap|${W('kitas|kitap')}|(?<!\p{L})(?:ke)?[ie]migra(?:si|n)\p{L}*`, register: String.raw`(?:pendaftaran|pelaporan|registrasi|lapor) (?:domisili|tempat tinggal|tinggal|diri)`, itinerary: '(?:rencana|jadwal) perjalanan' },
  // Not Devisen (foreign money), Visagistin (make-up artist), vis-à-vis; not Aufenthaltsraum (lounge) or Wanderung (hike).
  de: {
    visa: String.raw`visum|(?<!\p{L})(?!devisen|avisen)\p{L}*visen(?!\p{L})|\p{L}{3,}visa(?!\p{L})|(?<!\p{L})visa(?!g|vis)\p{L}+`,
    permit: String.raw`(?:aufenthalts|niederlassungs|einreise)(?:erlaubnis|genehmigung|titel|recht|status|karte|bewilligung|dokument|papier|gestattung)\p{L}*|(?<!\p{L})(?:ein|aus|zu)wander\p{L}*|(?<!\p{L})[ie]m?migr(?:ation|ant|ier)\p{L}*|daueraufenthalt\p{L}*|(?:unbefristet|dauerhaft|ständig)\p{L}* aufenthalt\p{L}*|ausländerbehörde|migrationsbehörde`,
    register: String.raw`(?:wohnsitz|aufenthalts)(?:an)?meld\p{L}*|(?:polizeiliche\p{L}* (?:an)?meld|meldebescheinig)\p{L}*|anmeldung (?:des|vom|eines) (?:wohnsitz|aufenthalt)\p{L}*`,
    itinerary: String.raw`reise(?:plan|planung|route|verlauf|programm)\p{L}*`,
  },
  // "wizyta" (visit), "wizytówka" (card) and "wizja" are other words; "pobyt" alone is a stay.
  pl: {
    visa: String.raw`(?<!\p{L})(?:e-?)?wiz(?:a|y|ę|ą|ie|o|om|ami|ach)?(?!\p{L})|(?<!\p{L})(?:bez|e-?)?wizow\p{L}*`,
    permit: String.raw`(?:zezwole\p{L}*|pozwole\p{L}*) na pobyt|(?:kart|praw|legalizacj)\p{L}* (?:stałego |czasowego )?pobytu|pobyt\p{L}* stał\p{L}*|(?<!\p{L})[ie]migra(?:c|n)\p{L}*`,
    register: String.raw`(?<!\p{L})(?:za)?meldun\p{L}*|(?<!\p{L})zameldowa\p{L}*|(?:rejestrac|zgłosz)\p{L}* (?:czasowego |tymczasowego )?pobytu`,
    itinerary: String.raw`(?:plan\p{L}*|program\p{L}*|trasa|trasy) (?:podróży|wycieczki|wyjazdu)`,
  },
  es: {
    visa: W('visa(?:d[oa]s?|ci[oó]n|ciones|r)'), permit: String.raw`(?:permiso|tarjeta|trámite|solicitud|papel|documento)\p{L}* de (?:residencia|estancia|residente)|residen(?:cia|te)s? permanentes?|(?<!\p{L})(?:inm|em)igra\p{L}*|(?<!\p{L})migratori[oa]s?|extranjería`,
    register: String.raw`empadron\p{L}*|(?:registro|declaración|inscripción) (?:de |del )?(?:residencia|domicilio)`,
    itinerary: 'plan(?:es)? de viaje|programa de viaje',
  },
  tr: { visa: String.raw`(?<!\p{L})e?-?vize\p{L}*`, permit: String.raw`otur(?:ma|um) iz(?:n|in)\p{L}*|ikamet (?:iz(?:n|in)|tezker|kart)\p{L}*|(?:kalıcı|daimi|sürekli) (?:oturum|ikamet)\p{L}*|(?<!\p{L})göç(?:men\p{L}*| idaresi\p{L}*)`, register: String.raw`ikamet (?:kay(?:dı|ıt)|bildirim|belge)\p{L}*|ikametg[aâ]h\p{L}*`, itinerary: String.raw`(?:seyahat|gezi|tur) (?:plan|program|rota)\p{L}*` },
  // ວິຊາ is a school subject; the visa is ວີຊາ, with a long vowel. ທີ່ພັກເຊົາ is a place to stay: only a permit or a card for it counts.
  lo: {
    visa: 'ວີຊ[າ່]', permit: '(?:ໃບອະນຸຍາດ|ບັດ)(?:ການ)?(?:ພັກເຊົາ|ພັກອາໄສ|ຢູ່ອາໄສ|ພຳນັກ|ເຂົ້າເມືອງ)|(?:ພັກເຊົາ|ຢູ່ອາໄສ)ຖາວອນ|ຄົນເຂົ້າເມືອງ', register: '(?:ລົງທະບຽນ|ແຈ້ງ)(?:ການ)?(?:ພັກເຊົາ|ພັກອາໄສ|ຢູ່ອາໄສ)',
    itinerary: '(?:ແຜນ|ແຜນການ|ກຳນົດການ|ໂປຣແກຣມ|ລາຍການ)(?:ການ)?(?:ເດີນທາງ|ທ່ອງທ່ຽວ)', paypal: 'ເພ[ພປ]າວ|ເພເພົາ',
  },
  // விசாலமான is "spacious", விசாரணை "inquiry", விசாகம் a name: விசா alone, with a case ending, or before a joined consonant. குடியேறலாம் is "can move in".
  ta: {
    visa: String.raw`(?:விசா|வீசா)(?:(?![\p{L}\p{M}])|வ|[கபதச]்)`, permit: String.raw`(?:குடியிருப்பு|வதிவிட|வசிப்பிட|தங்கும்)\s?(?:அனுமதி|உரிம|அட்டை)|நிரந்தர\s?(?:குடியிருப்பு|வதிவிட)|குடியேற்ற|குடிவரவு`, register: String.raw`(?:குடியிருப்பு|வதிவிட|வசிப்பிட|தங்கும்)(?:ப்)?\s?பதிவு`,
    itinerary: 'பயணத்\\s?திட்ட|பயண\\s?அட்டவணை', paypal: 'பே\\s?பால்',
  },
  my: { visa: 'ဗီဇာ|ပြည်ဝင်ခွင့်', permit: '(?:ယာယီ|အမြဲတမ်း|အမြဲ)နေထိုင်ခွင့်(?!\\s?မှတ်ပုံတင်)|နေထိုင်ခွင့်\\s?(?:ပါမစ်|ကတ်|လက်မှတ်)|လူဝင်မှုကြီးကြပ်|လဝက', register: 'နေထိုင်(?:ခွင့်|မှု|ရေး)\\s?မှတ်ပုံတင်|ဧည့်စာရင်း', itinerary: 'ခရီးစဉ်', paypal: 'ပေးပ(?:ဲလ်|ယ်)|ပေပ(?:ဲ|ယ်)' },
  // "فيزياء" is physics; "إقامة" alone is a stay.
  ar: {
    visa: String.raw`ت[أاآ]شير(?:ة|ه|ات\p{L}*|ت\p{L}*)(?!\p{L})|(?<!\p{L})(?:[وف]?[بكل]?(?:ال)?|[وف]?لل)فيز(?:ا\p{L}{0,2}|ات|ت\p{L}+|ة)?(?!\p{L})`,
    permit: String.raw`(?:تصريح|تصاريح|بطاق(?:ة|ات)|رخص(?:ة)?|[إا]ذن|كفالة) (?:ال)?[إا]قامة|[إا]قامة (?:ال)?دائمة|${AR('هجرة')}`, register: String.raw`تسجيل (?:ال)?(?:[إا]قامة(?! (?:ال)?دائمة)|سكن)`,
    itinerary: String.raw`خط سير|برنامج (?:ال)?(?:رحلة|رحلات|سفر)|مسار (?:ال)?رحلة`, paypal: 'باي\\s?بال',
  },
  // Joined words ("in the", "to", "from", "that") come before, and a vav after one is written twice: בוויזה. "מאשרת" is "approves", "טלוויזיה" a television.
  he: {
    visa: String.raw`(?<!\p{L})[ושהבלכמ]{0,3}ו?ויז(?:ה|ות|ת)(?!\p{L})|(?<!\p{L})[ושהבלכ]{0,3}אשר(?:ה|ות|ת)(?!\p{L})|(?<!\p{L})[ושהבלכמ]{1,3}אשרה(?!\p{L})`,
    permit: String.raw`(?:אישור|היתר|כרטיס)(?:י|ים)? ה?(?:שה(?:ייה|יה)|תושב)|(?<!רישום ה?ל?)תושבות|תושבות קבע|(?<!\p{L})[ושהבלכמ]{0,3}הגירה|רישיו(?:ן|נות) ישיבה`, register: String.raw`רישום ה?ל?(?:תושבות|מגורים)`,
    itinerary: 'מסלול ה?(?:טיול|נסיעה|מסע)|תוכנית ה?(?:טיול|נסיעה|מסע)|לוח נסיע', paypal: 'פיי?\\s?פאל',
  },
}
/** The same in English, which any of the twelve may keep. */
const ENGLISH: Record<string, string> = {
  permit: String.raw`(?<!\p{L})(?:residen(?:ce|cy|t) (?:permit|card)s?|permanent residen(?:ce|cy|t)s?|(?:im|e)migration)(?!\p{L})`,
  register: String.raw`residen(?:ce|cy) registration|registration of (?:temporary )?residence`,
}
/** A source that speaks of permits, permanent residence or immigration, in Vietnamese, English or another language people post in. Not "tái định cư" (resettlement housing) nor "trc" (trước, before). */
export const PERMIT_SOURCE = [/(?<!\p{L})TRC(?!\p{L})/u, rx(String.raw`(?:thẻ|giấy phép|gia hạn) (?:tạm|thường|cư|lưu) trú|thường trú nhân|(?<!tái[\s-]{1,3})định cư|nhập cư|di trú|nhập cảnh|permanent residen|residen(?:ce|cy|t) (?:permit|card)|(?<!\p{L})(?:im|em|inm)igra` +
  String.raw`|居留[证證許许卡]|永住|永居|在留(?:カード|資格|許可)|移民|暂住证|체류\s?(?:카드|허가|자격)|거주증|영주권|이민|вид на жительство|(?<!\p{L})внж(?!\p{L})|[иэ]мми?грац|ถิ่นที่อยู่ถาวร|ตรวจคนเข้าเมือง|អន្តោប្រវេសន៍|आप्रवास|pas kediaman|imigresen|(?:titre|carte|permis) de séjour`)]
/** …and one that speaks of registering where someone lives: not a vehicle ("pendaftaran", "регистрация"), not a place to stay ("dịch vụ lưu trú"). */
export const REGISTER_SOURCE = rx(String.raw`(?:tạm|thường) trú|(?:đăng k[ýí]|khai báo|thông báo) (?:\p{L}+ ){0,2}(?:cư|lưu) trú|hộ khẩu|residen(?:ce|cy)\s+(?:registration|declaration)|temporary residen|regist(?:er|ration)\p{L}*\s+(?:of\s+|your\s+|the\s+)?(?:temporary\s+)?(?:residen|tenant|stay|guest)|police regist` +
  String.raw`|居住登记|暂住|居留登记|住民登録|전입\s?신고|거주\s?(?:신고|등록)|체류\s?신고|(?:временн|миграционн)\p{L}* регистрац|регистрац\p{L}* (?:по месту|жильц|жител|иностран|гост|прожив|пребыв|арендатор)|прописк|ที่พักอาศัย.{0,12}แจ้ง|แจ้งที่พัก|स्थायी पता पंजीकरण|déclaration de (?:résidence|domicile)|pendaftaran (?:tempat tinggal|domisili|penduduk|penyewa|tetamu)`)
export const NEW_FORBIDDEN = Object.fromEntries(NEW_LISTING_LANGS.map((l) => [l,
  Object.entries(FORBIDDEN[l]).map(([kind, source]): [string, RegExp] => [kind, rx(ENGLISH[kind] ? `${source}|${ENGLISH[kind]}` : source)])])) as Record<NewListingLang, [string, RegExp][]>
/** "Visa" the card brand in these languages: not visa wording (mt-job.ts CARD has the others). */
export const NEW_CARD = new RegExp(nfkc([
  String.raw`(?:kredit)?kart[ey]?n?\s+visa|visa[\s-]*(?:kredit)?kart\p{L}*`, String.raw`kart[aąęy]\p{L}*\s+visa`, String.raw`tarjetas?\s+(?:de\s+(?:cr[eé]dito|d[eé]bito)\s+)?visa`,
  String.raw`kartu\s+(?:kredit\s+|debit\s+)?visa`, String.raw`ບັດ(?:ເຄຣດິດ)?\s*(?:visa|ວີຊາ|ວີຊ່າ)`, String.raw`(?:visa|விசா)\s*(?:அட்டை|கார்டு|கார்ட்)`, String.raw`(?:visa|ဗီဇာ)\s*ကတ်`,
  String.raw`بطاق(?:ة|ات)\s+(?:ائتمان\s+)?(?:فيزا|visa)|فيزا\s*كارد`, String.raw`כרטיסי?\s+(?:אשראי\s+)?(?:ויזה|visa)|ויזה\s*(?:קארד|כרטיס)`, String.raw`(?:visa|維薩)\s*(?:信用)?卡`,
].join('|')), 'giu')

/** Messengers spelled in the language's own letters, read as their Latin names, so one contact rule (mt-job.ts CONTACT) sees them all. */
export const MESSENGERS: [RegExp, string][] = ([
  ['زالو|זאלו|ຊາໂລ|ຊາໂລ້|ஜாலோ|ஸாலோ|ဇာလို', 'zalo'], ['واتس\\s?[اآ]ب|ווטסאפ|וואטסאפ|ວັອດແອັບ|ວັອດແອັບ|வாட்ஸ்\\s?அப்|வாட்ஸப்|ဝပ်စ်အက်ပ်', 'whatsapp'],
  ['تي?ل[يغج]?ي?[غج]رام|טלגרם|ເທເລແກຣມ|டெலிகிராம்|တယ်လီဂရမ်', 'telegram'], ['وي\\s?تشات|וויצ׳אט|וי צאט|ວີແຊັດ|வீசாட்|ဝီချက်', 'wechat'], ['كاكاو\\s?توك|קקאו\\s?טוק|ကာကာအို', 'kakao'],
] as [string, string][]).map(([s, name]) => [rx(s, 'giu'), ` ${name} `])

/**
 * The text as the checks read it: Arabic without its vowel marks and stretch letter, Hebrew without its points, and Turkish İ as i (the
 * `i` flag does not fold it), so a mark in the middle of a word cannot hide it.
 */
export function bareLetters(text: string, lang: string): string {
  if (lang === 'ar') return text.replace(/[\u0640\u064b-\u0652\u0670]/g, '')
  if (lang === 'he') return text.replace(/[\u0591-\u05bd\u05bf\u05c1\u05c2\u05c4\u05c5\u05c7]/g, '')
  if (lang === 'tr') return text.replace(/İ/g, 'i')
  return text
}

// ── Is it the language asked for? ──────────────────────────────────────────────
/**
 * Seen live on 2 December 2026, in Reach's guide translation: Haiku was asked for Traditional Chinese and answered in Vietnamese, and nothing
 * checked. A language with its own letters is held to them (mt-job.ts SCRIPT); these are the cases letters cannot tell.
 */

/**
 * Simplified-only and Traditional-only characters, read from the two old national character sets: one that only GB2312 (mainland) has is
 * Simplified, one that only Big5 (Taiwan) has is Traditional, one that both have says nothing. Built on first use (a few milliseconds).
 * ⚠️ Big5's own rows only: the Hong Kong extension in the same encoding holds Simplified characters.
 */
let chinese: { simplified: ReadonlySet<string>; traditional: ReadonlySet<string> } | null = null
function chineseSets(): NonNullable<typeof chinese> {
  if (chinese) return chinese
  const read = (encoding: string, from: number, to: number, trails: [number, number][]): string[] => {
    const bytes: number[] = []
    for (let lead = from; lead <= to; lead++) for (const [c, d] of trails) for (let trail = c; trail <= d; trail++) bytes.push(lead, trail)
    return new TextDecoder(encoding).decode(new Uint8Array(bytes)).match(/\p{Script=Han}/gu) ?? []
  }
  const gb = new Set(read('gb18030', 0xb0, 0xf7, [[0xa1, 0xfe]]))
  // Level 1 is A440–C67E and level 2 C940–F9D5 (then seven Taiwanese extras, 裏 among them).
  const both: [number, number][] = [[0x40, 0x7e], [0xa1, 0xfe]]
  const big5 = new Set([...read('big5', 0xa4, 0xc5, both), ...read('big5', 0xc6, 0xc6, [[0x40, 0x7e]]), ...read('big5', 0xc9, 0xf9, both)])
  chinese = { simplified: new Set([...gb].filter((c) => !big5.has(c))), traditional: new Set([...big5].filter((c) => !gb.has(c))) }
  return chinese
}
/**
 * Chinese written in the OTHER script: more characters that only the other one has than of its own. What the translation copied from a source
 * that is not itself Chinese (a shop's Chinese name) is not counted.
 */
export function otherChinese(src: string, out: string, target: 'zh-Hans' | 'zh-Hant'): boolean {
  const { simplified, traditional } = chineseSets()
  const han = (t: string) => t.match(/\p{Script=Han}/gu) ?? []
  const kept = new Set(han(src).length * 3 > (src.match(/\p{L}/gu)?.length ?? 0) ? [] : han(src))
  const chars = han(out.normalize('NFC')).filter((c) => !kept.has(c))
  const s = chars.filter((c) => simplified.has(c)).length, t = chars.filter((c) => traditional.has(c)).length
  return target === 'zh-Hant' ? s > t : t > s
}

const set = (words: string) => new Set(words.normalize('NFC').split(' '))
/** The six new languages in Latin letters: their commonest little words, and a listing's own. None is an English word. */
const COMMON_WORDS: Record<string, ReadonlySet<string>> = {
  de: set('der das und ist sind mit für von zu zum zur im ein eine einen einem einer auf nicht bei oder nach ab den dem des wir ich sie ihr ihre nur sehr auch aus vom als über bis ohne inklusive suche wohnung zimmer schlafzimmer vermieten miete verkaufen monat lehrer lehrerin nahe jahre stunde preis neu gebraucht'),
  pl: set('w z na od jest są oraz lub dla po nie się przy bez ze za co pod nad tylko już jak mieszkanie pokój pokoje sypialnia sypialniami sypialnie wynajęcia wynajem sprzedam sprzedaż miesiąc miesięcznie nauczyciel nauczycielka lat lekcja lekcji cena nowy nowe używany blisko apartament kawalerka motocykl skuter'),
  es: set('de la el los las y en con para por del un una es se su mi más sin desde que como muy alquiler alquila venta vende piso habitación habitaciones dormitorio dormitorios mes profesor profesora años clase clases precio nuevo nueva usado cerca casa apartamento departamento estudio moto'),
  tr: set('ve bir bu ile için çok var veya olan ya da kadar göre daire apartman stüdyo motosiklet oda odalı kiralık satılık aylık ay kat yeni ikinci el öğretmen öğretmeni ders yıl dakika fiyat yakın yakını ev tam eşyalı depozito dahil'),
  fil: set('ang ng sa na mga ay para ko mo ito po kung mula hindi ni nang ka ako namin inyong lang din rin paupahan paupahang paupa ibinebenta binebenta kuwarto silid buwan guro taon presyo malapit bago bagong gamit'),
  id: set('dan di yang dengan untuk dari ke ini ada atau tidak pada adalah juga sudah bisa kami saya anda disewakan dijual apartemen kamar tidur sewa bulan guru tahun harga dekat baru bekas rumah lengkap'),
}
/** English's little words that are no word in any of the six… */
const ENGLISH_LITTLE = set('the of for with from and is are this that your you our have or they their it\'s very')
/** …and a listing's everyday English. Not "apartment", "studio", "park": those are names and loanwords. */
const ENGLISH_LISTING = set('rent rental bedroom bedrooms bathroom room rooms house furnished fully spacious cheap near teacher teaching available month monthly price water electricity minutes walk floor clean quiet beautiful new used good condition contact years looking experience motorbike helmet included negotiable please call')
/** Vietnamese words that are in no name of a person, a street or a place, in any capitals… */
const VIETNAMESE_WORDS = set('thuê căn hộ ngủ rẻ đầy đủ tuyển dụng dạy tiếng phí diện tầng đẹp tại và với được không là người làm việc hãng hoặc đến những này rất bạn tôi chúng đã sẽ gồm gọi xem gần máy rộng thoáng tiện nghi')
/** …and the ones that are, in capitals ("Hà Nội", "Lương Định Của", "Thủ Dầu Một", "Tôn Thất Đạm"): only in small letters. Not "học": every university has it ("Đại học Khoa học Xã hội và Nhân văn"). */
const VIETNAMESE_SMALL = set('bán nhà phòng giá mới cũ nước điện tháng lương của một nội thất cần trọ chính mặt tiền cọc liên hệ giáo viên bảo hành từ các')
const VIETNAMESE_UNMARKED = set('thue phong nha tro gan moi dep tien xe chinh chu')
const ENGLISH_ALL = new Set([...ENGLISH_LITTLE, ...ENGLISH_LISTING]), VIETNAMESE_ALL = new Set([...VIETNAMESE_WORDS, ...VIETNAMESE_SMALL, ...VIETNAMESE_UNMARKED])
const WORD = /[\p{L}\p{M}]+(?:['’][\p{L}]+)?/gu

/** French shares Spanish's little words ("de la … en … mes"): no list of ours has it. */
const FRENCH_LITTLE = set('le les des du et est à pour avec une dans sur vous nous')
/** Is the text written in this one of the six: two of its everyday words, one of them no syllable ("de", "la" are Vietnamese without marks too), and more of them than of any other's. */
export function inLatin(text: string, lang: NewListingLang): boolean {
  const words = (text.normalize('NFC').match(WORD) ?? []).map((w) => (w.length === 1 ? w : w.toLowerCase()))
  const hits = (list: ReadonlySet<string>) => words.filter((w) => list.has(w))
  const own = hits(COMMON_WORDS[lang])
  const others = [...Object.entries(COMMON_WORDS).filter(([l]) => l !== lang).map(([, list]) => list), ENGLISH_ALL, VIETNAMESE_ALL, FRENCH_LITTLE]
  return own.length >= 2 && own.some((w) => w.length >= 4) && others.every((list) => hits(list).length < own.length)
}

/**
 * Why an answer in one of the six Latin-letter languages is not in it, or null: Vietnamese or English passed off as the translation, another
 * of the six (two answers swapped), or letters of another script. On the everyday words only: names, streets and "Quận 7" are none of
 * them, so a good translation full of names passes, and a title of names alone is judged by nothing here.
 */
export function wrongLanguage(src: string, out: string, lang: NewListingLang): string | null {
  if (!NEW_LATIN.has(lang)) return null
  const all = out.match(/\p{L}/gu) ?? []
  if (all.filter((c) => /\p{Script=Latin}/u.test(c)).length * 2 < all.length) return 'not in the target script'
  const words = out.normalize('NFC').match(WORD) ?? []
  const source = src.normalize('NFC').match(WORD) ?? []
  const asWritten = new Set(source)
  const hits = (list: ReadonlySet<string>, among: string[] = words) => among.filter((w) => list.has(w.length === 1 ? w : w.toLowerCase())).length
  const own = hits(COMMON_WORDS[lang])
  // A Vietnamese name an English source spells out ("Đại học Khoa học Xã hội và Nhân văn") is copied, not prose.
  const maybeVi = readsAsVietnamese(src) ? words : words.filter((w) => !asWritten.has(w))
  const vietnamese = hits(VIETNAMESE_WORDS, maybeVi) + maybeVi.filter((w) => VIETNAMESE_SMALL.has(w)).length
  if (vietnamese >= 2 && vietnamese > own) return 'still Vietnamese'
  const unmarked = hits(VIETNAMESE_UNMARKED)
  if (unmarked >= 3 && unmarked > own) return 'still Vietnamese'
  // With the language's own words around them, capitals copied from the source are a name ("The River House").
  const maybeEn = own ? words.filter((w) => !(asWritten.has(w) && /^\p{Lu}/u.test(w))) : words
  const little = hits(ENGLISH_LITTLE, maybeEn), english = little + hits(ENGLISH_LISTING, maybeEn)
  // Filipino and Indonesian listings borrow English freely ("fully furnished, 2 bedroom"): there it takes the little words.
  const borrows = lang === 'fil' || lang === 'id'
  if (english >= 2 && english > own && (!borrows || little > own)) return 'returned untranslated'
  if (own === 0 && Object.entries(COMMON_WORDS).some(([l, list]) => l !== lang && hits(list) >= 3)) return 'not the target language'
  // Nothing but words of the source, some of them not names ("English teacher, TEFL" for "English teacher, TEFL, 6 years").
  const had = new Set(source.map((w) => w.toLowerCase()))
  const prose = hits(ENGLISH_LITTLE) + hits(ENGLISH_LISTING) + hits(VIETNAMESE_WORDS)
  if (prose >= 1 && words.length >= 2 && words.every((w) => had.has(w.toLowerCase()))) return 'returned untranslated'
  return null
}
