import { LANGUAGES } from './langs'
import type { FolderLang } from '@/lib/lang-pinned'

const locale = (lang: FolderLang) => LANGUAGES.find((l) => l.code === lang)?.locale ?? 'en-GB'
const at = (d: Date, lang: FolderLang, o: Intl.DateTimeFormatOptions) => d.toLocaleDateString(locale(lang), { ...o, timeZone: 'Asia/Ho_Chi_Minh' }).replace(/\s?г\.$/, '')

/** "декабрь 2026": the month of a dated page, in a language folder's locale and Vietnam's day. */
export const monthYearIn = (d: Date, lang: FolderLang) => at(d, lang, { month: 'long', year: 'numeric' })
/** "2 декабря 2026". */
export const longDayIn = (d: Date, lang: FolderLang) => at(d, lang, { day: 'numeric', month: 'long', year: 'numeric' })
