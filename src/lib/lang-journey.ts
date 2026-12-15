import { LANGS, type Language } from '@/lib/i18n/langs'
import { LANG_COOKIE } from '@/lib/lang-variant'
import { liveFolderOf, pinnedVariant } from '@/lib/lang-pinned'

/**
 * ⛔ A SHOPPER KEEPS THE LANGUAGE THEY ARE SHOPPING IN (P04, 2026-12-15). A listing's address has no language: it follows the `lang`
 * cookie, else the device. So a reader on a phone set to English opened a Vietnamese list, tapped a card and got an English page
 * (10 of the audit's 20 journeys changed language). A page whose ADDRESS says its language — `/vi…`, a Vietnamese guide, a language
 * folder — now sets that language for the pages after it, until an English address ends it or the browser closes.
 * ⛔ A CHOICE ALWAYS WINS: with a language picked in the menu, nothing here is written (language-context.tsx asks first), and picking one
 * ends the journey. The account's notification language never follows it.
 * ⚠️ SESSION COOKIES, and `lang` itself, not a new name: it is what src/proxy.ts and the edge Worker already key on, so no cached page
 * of one language can answer for the other. ⚠️ `lang-journey` says the value was followed and not detected, so the device's language
 * does not overrule it on the next page (that is a reload).
 */
export const LANG_JOURNEY_COOKIE = 'lang-journey'

/** What an address says: its language, `end` for a page pinned to English, null when it follows the reader. */
export function journeyAt(pathname: string): Language | 'end' | null {
  const folder = liveFolderOf(pathname.split('/')[1] ?? '')
  if (folder) return folder as Language
  const pinned = pinnedVariant(pathname)
  return pinned === 'vi' ? 'vi' : pinned === 'en' ? 'end' : null
}

const read = (name: string) => (typeof document === 'undefined' ? null : document.cookie.match(new RegExp(`(?:^|; )${name}=([^;]*)`))?.[1] ?? null)

export function journeyLanguage(): Language | null {
  const v = read(LANG_JOURNEY_COOKIE)
  return v && (LANGS as string[]).includes(v) ? (v as Language) : null
}
export function endJourney() {
  if (journeyLanguage()) document.cookie = `${LANG_JOURNEY_COOKIE}=;path=/;max-age=0;samesite=lax`
}

/** On each page of a reader with no chosen language. `device` is what their device asks for. True when this page ended a journey. */
export function followJourney(pathname: string, device: Language): boolean {
  const here = journeyAt(pathname)
  if (here === null) return false
  if (here === 'end' || here === device) {
    if (!journeyLanguage()) return false
    endJourney()
    document.cookie = `${LANG_COOKIE}=${device};path=/;max-age=31536000;samesite=lax`
    return true
  }
  document.cookie = `${LANG_COOKIE}=${here};path=/;samesite=lax`
  document.cookie = `${LANG_JOURNEY_COOKIE}=${here};path=/;samesite=lax`
  return false
}
