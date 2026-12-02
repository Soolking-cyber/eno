import 'server-only'
import { UI_STRINGS } from '@/generated/ui-strings'
import { cachedTranslations } from '@/lib/translate'
import type { FolderLang } from '@/lib/lang-pinned'
import { folderCopy } from './article-text'
import { uiDictSlots, type UiDict, type UiDictThenable } from './ui-dict-slot'

/**
 * ⛔ A LANGUAGE FOLDER'S UI DICTIONARY: every UI string's `Translation` row for that language (one query, the same rows the
 * client's dictionary is built from), kept per process and shared with the SSR pass through ui-dict-slot.ts.
 * - FRESH ENOUGH: a dictionary older than TTL_MS is reloaded in the background while the old one keeps serving; a reload
 *   that fails keeps the old one. Folder pages are ISR copies anyway, so a new row reaches a page at its next regeneration.
 * - ⛔ NO DICTIONARY, NO PAGE: the FIRST load's failure rejects, the layout throws, and Next keeps the last good copy of the
 *   page (or answers an error on a first render) — never an English page cached for hours under `/ko/` (gate review,
 *   2026-12-02). The failed slot is dropped, so the next request tries again.
 * - A string with no row renders English on the server AND in the browser (the browser then asks /api/translate as on
 *   any page), so the page still hydrates as rendered.
 */
const TTL_MS = 15 * 60_000

function settle(p: Promise<UiDict>): UiDictThenable {
  const t = p as UiDictThenable
  t.status = 'pending'
  t.then(
    (v) => { t.status = 'fulfilled'; t.value = v },
    () => { t.status = 'rejected' },
  )
  return t
}

async function load(lang: FolderLang): Promise<UiDict> {
  const rows = await cachedTranslations([...UI_STRINGS], { langs: [lang], strict: true })
  const dict: Record<string, string> = {}
  for (const [en, byLang] of Object.entries(rows)) {
    const v = byLang[lang]
    if (v && v !== en) dict[en] = v
  }
  // Under half the strings is not a language that went live at ~95% (langs.ts): a broken read, not a dictionary.
  if (Object.keys(dict).length < UI_STRINGS.length * 0.5) throw new Error(`[ui-dict] ${lang}: ${Object.keys(dict).length}/${UI_STRINGS.length} strings`)
  // The folder's own copy (tools, two-language lines): a `Translation` row for the same English wins.
  return { ...(await folderCopy(lang)), ...dict }
}

/** Prime (or refresh) the language's slot and resolve with its dictionary. Rejects only when no dictionary was ever loaded. */
export function primeUiDict(lang: FolderLang, now = Date.now()): Promise<UiDict> {
  const slots = uiDictSlots()
  const cur = slots.get(lang)
  if (cur && (now - cur.at < TTL_MS || !cur.settled)) return cur.dict
  const next = settle(load(lang))
  if (!cur) {
    slots.set(lang, { at: now, dict: next })
    next.then(
      (v) => { const s = slots.get(lang); if (s?.dict === next) s.settled = v },
      () => { if (slots.get(lang)?.dict === next) slots.delete(lang) },
    )
    return next
  }
  // A stale dictionary keeps serving until the reload lands; a failed reload keeps it (and retries after another TTL).
  cur.at = now
  next.then(
    (v) => { slots.set(lang, { at: Date.now(), dict: next, settled: v }) },
    () => {},
  )
  return cur.dict
}
