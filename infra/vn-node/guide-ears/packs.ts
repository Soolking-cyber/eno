/** The guide's ten languages (src/lib/concierge/i18n SPOKEN_LANGUAGES) -> the package that hears each, and its own code there. */
export const PACK: Record<string, [file: string, code: string]> = {
  en: ['en-ru-uk', 'en'], ru: ['en-ru-uk', 'ru'], vi: ['vi', 'vi'], zh: ['zh', 'zh-Hans'], ko: ['ko', 'ko'],
  ja: ['ja', 'ja'], ms: ['id-ms', 'ms'], th: ['th-lo', 'th'], fr: ['fr-de', 'fr'], hi: ['hi-mr-ur', 'hi-Deva'],
}
