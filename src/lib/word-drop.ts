/**
 * THE ZERO-RESULT WORD DROP — which words a search that found nothing may lose, and in what order (search, 2026-12-11).
 *
 * Measured on production that day: "womens clothes", "motorcycle mechanics" and "sora skin lounge" each found 0 listings,
 * because every word had to be in one listing's text. The feed route (api/listings/route.ts) now answers such a search, after
 * the spelling retry, with the listings for FEWER of its words, and says which through the existing correction line
 * (`correctedQuery`: "Showing results for … · Search instead for …").
 * ⛔ NEVER A WORD THAT CHOOSES THE SCOPE: intent words ("for rent", "jobs"), condition words ("used", "cũ") and `-exclusions`
 * stay in every shorter query — and so does a city's name (cityWordMask) — so the line, "Search instead" and every later page keep the same scope (opus, plan review).
 * ⛔ THE RAREST WORD GOES FIRST — a word that alone matches nothing can never be in a result, and dropping by position took
 * the head noun ("iphone 15" → "15", opus). The route counts each droppable word alone, under the same filters; this module
 * only orders and guards.
 * ⛔ AND NO SHORTER QUERY WITHOUT A WORD OF FOUR LETTERS OR MORE ("15", "xe", "car"): short words match at a word start all
 * over the catalogue, so such a line would read "Showing results for 15".
 * ⛔ ENGLISH-SHAPED QUERIES ONLY (opus, commit gate): Vietnamese is written in syllables, so a whitespace word is a syllable,
 * not a word — "máy giặt sấy" would end as "Showing results for máy". A droppable word with a Vietnamese mark turns the drop
 * off for the whole query (the scope words, "cho thuê", "cũ", never count: they are never dropped).
 * ⛔ AT MOST WORD_DROP_MAX_WORDS DROPPABLE WORDS (opus, commit gate): each is one count, and a pasted paragraph with
 * `spell=1` must not fan out into dozens of them. More words: no drop, the literal zero. Unaccented Vietnamese is caught by
 * its shape: fewer than half its words have four letters (droppableWords).
 * Pure: no db.
 */
import { cityWordMask, conditionWordMask, intentWordMask } from './search-synonyms'
import { modelFor } from './feed-model'
import { fold } from './fold'

/** At most this many shorter queries are tried, each a full feed build. */
export const WORD_DROP_MAX_TRIES = 2
/** At most this many droppable words, each counted once; the feed's text search reads only the first six words anyway. */
export const WORD_DROP_MAX_WORDS = 4

/** The words of a raw query, and which of them the drop may remove — none, when the drop does not apply to the query. */
export function droppableWords(raw: string): { words: string[]; droppable: boolean[] } {
  const words = raw.normalize('NFC').trim().split(/\s+/).filter(Boolean)
  const condition = conditionWordMask(words)
  const intent = intentWordMask(words).mask
  const city = cityWordMask(words)
  const droppable = words.map((w, i) => !condition[i] && !intent[i] && !city[i] && !w.startsWith('-'))
  const candidates = words.filter((_, i) => droppable[i])
  const letters = (w: string) => w.replace(/[^\p{L}]/gu, '')
  const vietnamese = candidates.some((w) => /[^\x00-\x7F]/.test(letters(w)))
  // Vietnamese typed WITHOUT marks ("ban lam viec go") is syllables too: most of its words are under four letters, where
  // an English query that finds nothing ("womens clothes", "sora skin lounge") is mostly longer words.
  const syllables = candidates.filter((w) => letters(w).length >= 4).length * 2 < candidates.length
  if (vietnamese || syllables || candidates.length > WORD_DROP_MAX_WORDS) return { words, droppable: words.map(() => false) }
  return { words, droppable }
}

/** A shorter query is worth serving only if a word it keeps is a real word: four letters or more, not a number. */
function hasRealWord(words: readonly string[]): boolean {
  return words.some((w) => (w.match(/\p{L}/gu)?.length ?? 0) >= 4)
}

/**
 * The shorter queries to try, in order. `counts[i]` is how many listings word i matches alone (only droppable words are read).
 * Every word that matches nothing alone goes at once; then, while queries remain to try, the rarest remaining droppable word.
 * Needs two droppable words or more; [] when there is nothing honest to offer.
 */
export function wordDropCandidates(words: readonly string[], droppable: readonly boolean[], counts: readonly number[]): string[] {
  const idx = words.map((_, i) => i).filter((i) => droppable[i])
  if (idx.length < 2) return []
  let keep = new Set(idx.filter((i) => counts[i] > 0))
  const out: string[] = []
  const emit = () => {
    const kept = idx.filter((i) => keep.has(i))
    if (!kept.length || !hasRealWord(kept.map((i) => words[i]))) return
    const q = words.filter((_, i) => !droppable[i] || keep.has(i)).join(' ')
    if (q !== words.join(' ') && !out.includes(q)) out.push(q)
  }
  if (keep.size < idx.length) emit()
  while (out.length < WORD_DROP_MAX_TRIES && keep.size >= 2) {
    const rarest = [...keep].sort((a, b) => counts[a] - counts[b] || b - a)[0]
    keep = new Set([...keep].filter((i) => i !== rarest))
    emit()
  }
  return out.slice(0, WORD_DROP_MAX_TRIES)
}

/**
 * ⛔ WORDS THAT SAY THE SEARCH IS NOT FOR THE DEVICE ITSELF: an accessory, a part or a repair for it. Dropping one would answer
 * "galaxy s26 ultra glitter case" with phones. Folded, whole words ("ốp" → "op", "sạc" → "sac").
 */
const NOT_THE_DEVICE = new Set([
  'case', 'cases', 'cover', 'covers', 'bumper', 'protector', 'glass', 'film', 'charger', 'cable', 'adapter', 'strap', 'band', 'battery', 'screen', 'display', 'lens',
  'part', 'parts', 'repair', 'replacement', 'fix', 'box', 'stand', 'holder', 'keyboard', 'pencil', 'pen', 'spen',
  'op', 'bao', 'kinh', 'dan', 'sac', 'cap', 'day', 'pin', 'man', 'sua', 'thay', 'hop', 'linh', 'kien', 'phu', 'but', 'loa',
  'headphone', 'headphones', 'earphone', 'earphones', 'airpods', 'mount', 'dock', 'hub', 'skin', 'tempered',
])
/** …and the two-word ones, whose single words say too little ("giá" is a price, "bàn" a table, "tai" an ear). */
const NOT_THE_DEVICE_PHRASE = /(^|[^a-z0-9])(gia (do|treo|kep|ke)|ban phim|cuong luc|tai nghe|chan de|de ke|vo (lung|may))(?=[^a-z0-9]|$)/
/** English names an accessory after its device ("iPhone 15 Pro Max Silicone Case"). ⚠️ Only words no phone's own title ends on:
 *  "70W charger", "full box" and "pin 100%" come with the device. */
const ACCESSORY_AFTER = /(^|\s)(cases?|covers?|bumper|protector|strap|holder|stand|skin|tempered)(?=\s|$)/
const COMES_WITH = /(^|\s)(with|and|plus|free|incl|includes|including|kem|tang|full)(?=\s|$)/
const fitsTheDevice = (folded: string) => NOT_THE_DEVICE_PHRASE.test(folded) || folded.split(/[^a-z0-9]+/).some((w) => NOT_THE_DEVICE.has(w))
const TIER = new Set(['pro', 'max', 'plus', 'ultra', 'fe', 'lite', 'mini'])
const flat = (s: string) => fold(s).replace(/[^a-z0-9]/g, '')
/** "How much is it" — words a price search adds, two of which spell an accessory once folded ("giá bao nhiêu" is not "bao da"). */
const PRICE_WORDS = /(^|\s)(gia\s+)?bao\s+nhieu(\s+tien)?(?=\s|$)/g

/**
 * ⛔ THE WORDS THAT MAY BE DROPPED BESIDE A MODEL ARE A LIST, NOT "EVERYTHING ELSE" (2026-12-14): a colour, a size, a condition, the
 * maker, the price question. One word outside it ("camera sau", "sleeve", "dưới 5 triệu", "đà nẵng", "trả góp") asks for something
 * else, and the search stays as it was. Folded, so "đỏ" and "đỡ" are one word here: `fitsTheDevice` is asked first.
 */
const DESCRIBES = new Set((
  'black white blue red green yellow purple pink gold golden silver gray grey orange violet lavender mint sage teal cream beige bronze brown navy cyan coral rose '
  + 'titanium titan natural desert cosmic midnight starlight sierra alpine graphite phantom cobalt icy ice jet space pacific ultramarine deep light dark sky mist cloud shadow product '
  + 'aluminium aluminum steel stainless ceramic '
  + 'mau den trang xanh do vang tim hong bac xam cam nau kem be la duong reu ngoc dam nhat tu nhien sa mac vu tru '
  + 'used new second hand secondhand like likenew preowned pre owned refurbished unlocked sealed good condition '
  + 'cu moi zin keng dep tot nguyen seal lock quoc te chinh hang vn vna ll za a '
  + 'phone phones smartphone mobile laptop tablet watch dien thoai di dong may tinh bang dong ho '
  + 'price cheap cheapest best buy for sale how much is the in vietnam viet nam gia re nhat bao nhieu tien mua ban o dau '
  + 'gb tb ram rom ssd inch mm 5g 4g lte esim sim dual wifi cellular gps '
  + 'apple samsung galaxy xiaomi iphone ipad macbook'
).split(' '))
const SPEC = /^(?:[1-9]|1\d|2[0-4]|32|64|128|256|512|1024|9[5-9]|100)(?:gb|tb|g|t)?$|^\d{2}mm$/

/**
 * THE MODEL A SEARCH NAMES, AS ITS OWN SHORTER SEARCH (2026-12-14). "galaxy s26 ultra cobalt violet" found 0 beside ten Galaxy
 * S26 Ultra: five words is past the word drop's cap, and "iphone 13 giá bao nhiêu" is Vietnamese, where it stays off. A device
 * model is the one run of words that is safe to keep whatever surrounds it, in either language and at any length: the rule
 * that reads it is the importer's own (feed-model.ts modelFor), so the words kept are a model eno files listings under.
 * Returns `q`, the typed words that spell the model plus the scope words (word-drop's ⛔: "cũ", "for rent" and `-exclusions` are
 * never dropped), and `device`, the model alone — or null: no model, nothing to drop, or a search for something that fits the
 * model (NOT_THE_DEVICE) or with any other word of its own (DESCRIBES). ⚠️ The caller serves `q` only when `isDevice` says the first listing IS that model: every word of
 * "redmi note 13" is in a Redmi Note 15 with a 13MP camera.
 */
export function modelQuery(raw: string): { q: string; device: string } | null {
  const words = raw.normalize('NFC').trim().split(/\s+/).filter(Boolean)
  if (words.length < 2 || words.length > 20) return null
  if (fitsTheDevice(fold(raw).replace(PRICE_WORDS, ' '))) return null
  /** The run of typed words that spells `model`, as [from, to). */
  const run = (model: string | null): [number, number] | null => {
    if (!model) return null
    const want = flat(model)
    for (let i = 0; i < words.length; i++) for (let j = i + 1; j <= words.length && j - i <= 6; j++) if (flat(words.slice(i, j).join('')) === want) return [i, j]
    return null
  }
  let at = run(modelFor(words.join(' ')))
  // "s25 ultra cũ giá bao nhiêu": Galaxy S phones are searched without the word Galaxy.
  if (!at) {
    const s = words.findIndex((w) => /^s\d{2}$/i.test(w))
    const model = s === -1 ? null : modelFor(`Galaxy ${words.slice(s).join(' ')}`)
    if (model) at = run(model.replace(/^Galaxy\s+/, ''))
  }
  if (!at) return null
  const from = at[0]
  let to = at[1]
  // "xiaomi 14t pro": the importer's rule stops at 14T, and the Pro is another phone.
  while (to < words.length && TIER.has(fold(words[to]))) to++
  const condition = conditionWordMask(words)
  const intent = intentWordMask(words).mask
  const known = (w: string) => fold(w).split(/[^a-z0-9]+/).every((x) => !x || DESCRIBES.has(x) || SPEC.test(x))
  if (words.some((w, i) => (i < from || i >= to) && !condition[i] && !intent[i] && !w.startsWith('-') && !known(w))) return null
  const kept = words.filter((w, i) => (i >= from && i < to) || condition[i] || intent[i] || w.startsWith('-'))
  return kept.length < words.length ? { q: kept.join(' '), device: words.slice(from, to).join(' ') } : null
}

/**
 * Is this listing the device `modelQuery` named? One of its titles spells the model in whole words ("iPhone 16e" is no iPhone
 * 16), and neither title is of a thing that fits it: an accessory named before the model ("Ốp lưng iPhone 16") or, in English,
 * after it ("iPhone 16 Silicone Case"; "iPhone 16, with case" is the phone). ⚠️ A longer name of the same line passes ("iPhone
 * 16 Pro" for "iphone 16"): that is what the shorter search itself finds, and the page says which search it answered.
 */
export function isDevice(device: string, listing: { title?: string | null; titleVi?: string | null } | undefined): boolean {
  const want = flat(device)
  if (!want || !listing) return false
  /** null: the model is not in this title; else whether the title is of the device. */
  const read = (title: string | null | undefined): boolean | null => {
    // "MacBook Air 13-inch M2": the size sits inside the name.
    const words = fold(title ?? '').replace(/\b\d{1,2}([.,]\d)?[\s-]*(inch|")/g, ' ').split(/[^a-z0-9]+/).filter(Boolean)
    for (let i = 0; i < words.length; i++) {
      for (let j = i, run = ''; j < words.length && run.length < want.length; j++) {
        run += words[j]
        if (run !== want) continue
        const after = words.slice(j + 1).join(' ')
        const fit = ACCESSORY_AFTER.exec(after)
        return !fitsTheDevice(words.slice(0, i).join(' ')) && !(fit && !COMES_WITH.test(after.slice(0, fit.index)))
      }
    }
    return null
  }
  const said = [read(listing.title), read(listing.titleVi)]
  return said.includes(true) && !said.includes(false)
}
