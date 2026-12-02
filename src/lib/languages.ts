export type Language =
  | 'en'
  | 'vi'
  | 'zh-Hans'
  | 'ko'
  | 'ja'
  | 'ru'
  | 'km'
  | 'ms'
  | 'th'
  | 'fr'
  | 'hi'
  | 'zh-Hant'
  | 'fil'
  | 'id'
  | 'lo'
  | 'de'
  | 'pl'
  | 'ta'
  | 'es'
  | 'my'
  | 'tr'
  | 'ar'
  | 'he'

export const LANGUAGES: ReadonlyArray<{ code: Language; label: string; native: string; name: string; locale: string }> = [
  { code: 'en', label: 'EN', native: 'English', name: 'English', locale: 'en-GB' },
  { code: 'vi', label: 'VI', native: 'Tiếng Việt', name: 'Vietnamese', locale: 'vi-VN' },
  { code: 'zh-Hans', label: 'ZH', native: '简体中文', name: 'Simplified Chinese', locale: 'zh-Hans-CN' },
  { code: 'zh-Hant', label: 'ZH-TW', native: '繁體中文', name: 'Traditional Chinese (Taiwan)', locale: 'zh-Hant-TW' },
  { code: 'ko', label: 'KO', native: '한국어', name: 'Korean', locale: 'ko-KR' },
  { code: 'ja', label: 'JA', native: '日本語', name: 'Japanese', locale: 'ja-JP' },
  { code: 'ru', label: 'RU', native: 'Русский', name: 'Russian', locale: 'ru-RU' },
  { code: 'km', label: 'KM', native: 'ភាសាខ្មែរ', name: 'Khmer', locale: 'km-KH' },
  { code: 'ms', label: 'MS', native: 'Bahasa Melayu', name: 'Malay', locale: 'ms-MY' },
  { code: 'th', label: 'TH', native: 'ไทย', name: 'Thai', locale: 'th-TH' },
  { code: 'fr', label: 'FR', native: 'Français', name: 'French', locale: 'fr-FR' },
  { code: 'hi', label: 'HI', native: 'हिन्दी', name: 'Hindi', locale: 'hi-IN' },
  { code: 'fil', label: 'FIL', native: 'Filipino', name: 'Filipino', locale: 'fil-PH' },
  { code: 'id', label: 'ID', native: 'Bahasa Indonesia', name: 'Indonesian', locale: 'id-ID' },
  { code: 'lo', label: 'LO', native: 'ລາວ', name: 'Lao', locale: 'lo-LA' },
  { code: 'de', label: 'DE', native: 'Deutsch', name: 'German', locale: 'de-DE' },
  { code: 'pl', label: 'PL', native: 'Polski', name: 'Polish', locale: 'pl-PL' },
  { code: 'ta', label: 'TA', native: 'தமிழ்', name: 'Tamil', locale: 'ta-IN' },
  { code: 'es', label: 'ES', native: 'Español', name: 'Spanish', locale: 'es-ES' },
  { code: 'my', label: 'MY', native: 'မြန်မာ', name: 'Burmese', locale: 'my-MM' },
  { code: 'tr', label: 'TR', native: 'Türkçe', name: 'Turkish', locale: 'tr-TR' },
  { code: 'ar', label: 'AR', native: 'العربية', name: 'Arabic', locale: 'ar' },
  { code: 'he', label: 'HE', native: 'עברית', name: 'Hebrew', locale: 'he-IL' },
]

export const LANGUAGE_CODES = LANGUAGES.map(({ code }) => code) as Language[]

export function isLanguage(value: unknown): value is Language {
  return typeof value === 'string' && LANGUAGE_CODES.includes(value as Language)
}

export function languageName(language: Language): string {
  return LANGUAGES.find(({ code }) => code === language)?.name || 'English'
}

export function localeForLanguage(language: Language): string {
  return LANGUAGES.find(({ code }) => code === language)?.locale || 'en-GB'
}

/**
 * A device / browser tag → a language. ⛔ THE RULES ARE src/lib/i18n/langs.ts LANG_TAG_TABLE's (Chinese by script, then region;
 * tl → fil, iw → he, in → id), written out here because this file is a byte-identical sync pair with apps/forum
 * (src/lib/sync-pairs.test.ts), which has no langs.ts to import; langs.test.ts runs this matcher over the same tags.
 */
export function matchDeviceLanguage(raw: string): Language | null {
  const parts = raw.trim().toLowerCase().split('_').join('-').split('-')
  const head = parts[0]
  if (!head) return null
  if (head === 'zh' || head === 'yue') {
    if (parts.indexOf('hant') > -1) return 'zh-Hant'
    if (parts.indexOf('hans') > -1) return 'zh-Hans'
    return head === 'yue' || parts.some((p) => p === 'tw' || p === 'hk' || p === 'mo') ? 'zh-Hant' : 'zh-Hans'
  }
  const alias: Record<string, string> = { tl: 'fil', iw: 'he', in: 'id' }
  const code = Object.prototype.hasOwnProperty.call(alias, head) ? alias[head] : head
  return LANGUAGES.find((l) => l.code === code)?.code || null
}
