import { inEveryLanguage, type Language } from './langs'

/**
 * THE SAVED TRANSLATION OF A NEW LISTING'S TEXT, FOR A READER OF ONE OF THE TWELVE NEW LANGUAGES (langs.ts UI_ONLY_LANGS). What they see today
 * is drawn at once and never waits for this; the row, when it comes, takes its place.
 * ⛔ IT ONLY EVER READS ROWS: every request says `cachedOnly`, which /api/translate answers from the database alone — no provider, no bill.
 * One request carries every text asked within 60 ms. A text is asked once a visit; a miss or a failure changes nothing and is not retried.
 */
const rows = new Map<string, string>() // `${lang} ${text}` → its row
const asked = new Set<string>()
const queue = new Map<Language, string[]>()
const readers = new Set<() => void>()
/** The most texts one call may carry (/api/translate). */
export const SAVED_TEXTS_PER_CALL = 200

/** A listing posted before the new languages has no rows in them, unless its shop's have: its card asks for none. (`postedAt` is never before the creation date.) */
export const mayHaveSavedRow = (postedAt: string, sellerId: string | null | undefined) => inEveryLanguage(Date.parse(postedAt), sellerId)

export const savedRow = (text: string, lang: Language): string | undefined => rows.get(`${lang} ${text}`)
export function subscribeSaved(cb: () => void): () => void {
  readers.add(cb)
  return () => { readers.delete(cb) }
}

export function askSaved(text: string, lang: Language): void {
  const key = `${lang} ${text}`
  if (asked.has(key)) return
  asked.add(key)
  const waiting = queue.get(lang)
  if (waiting) { waiting.push(text); return }
  queue.set(lang, [text])
  setTimeout(() => {
    const texts = queue.get(lang)!
    queue.delete(lang)
    while (texts.length) void read(texts.splice(0, SAVED_TEXTS_PER_CALL), lang)
  }, 60)
}

async function read(texts: string[], lang: Language): Promise<void> {
  try {
    const res = await fetch('/api/translate', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ texts, target: lang, cachedOnly: true }) })
    const { translations } = (await res.json()) as { translations?: unknown }
    if (!res.ok || !Array.isArray(translations) || translations.length !== texts.length) return
    texts.forEach((t, i) => { if (typeof translations[i] === 'string' && translations[i]) rows.set(`${lang} ${t}`, translations[i]) })
    readers.forEach((r) => r())
  } catch { /* today's text stays */ }
}

/** Tests only. */
export function __resetSavedForTests(): void {
  for (const m of [rows, asked, queue, readers]) m.clear()
}
