import { describe, expect, it } from 'vitest'
import {
  LANGS, LISTING_LANGS, MATCH_LANGUAGE_TAG_JS, STAGED_LANGS, STAGED_LANGUAGES, UI_ONLY_LANGS, intlLocale, isMtLanguage,
  listingContentLang, matchLanguageTag,
} from './langs'
import { APP_LANGUAGE_PICK_JS } from '@/lib/app-home-language'
import { matchSupportedLanguage } from '@/lib/lang-variant'
import { matchDeviceLanguage } from '@/lib/languages'

// The ES5 copy the apps' pre-paint script runs (no module system there): built from the same table, so both must agree.
const es5 = new Function(`return (${MATCH_LANGUAGE_TAG_JS})`)() as (t: string, k: readonly string[]) => string | null
const ALL = [...LANGS, ...STAGED_LANGS]

describe('the browser-tag table (owner 2026-12-01: "each users browser language should be picked up")', () => {
  // [tag, with every language live, with today's live roster]
  const CASES: [string, string | null, string | null][] = [
    ['zh-TW', 'zh-Hant', 'zh-Hans'], ['zh-HK', 'zh-Hant', 'zh-Hans'], ['zh-MO', 'zh-Hant', 'zh-Hans'],
    ['zh-Hant', 'zh-Hant', 'zh-Hans'], ['zh-Hant-TW', 'zh-Hant', 'zh-Hans'], ['yue', 'zh-Hant', 'zh-Hans'], ['yue-HK', 'zh-Hant', 'zh-Hans'],
    ['zh-Hans-HK', 'zh-Hans', 'zh-Hans'], ['zh-CN', 'zh-Hans', 'zh-Hans'], ['zh-SG', 'zh-Hans', 'zh-Hans'], ['zh', 'zh-Hans', 'zh-Hans'],
    ['zh_TW', 'zh-Hant', 'zh-Hans'], ['ZH-tw', 'zh-Hant', 'zh-Hans'],
    ['fil', 'fil', null], ['fil-PH', 'fil', null], ['tl', 'fil', null], ['tl-PH', 'fil', null],
    ['id', 'id', null], ['in', 'id', null], ['id-ID', 'id', null],
    ['he', 'he', null], ['iw', 'he', null], ['iw-IL', 'he', null], ['ar-AE', 'ar', null], ['ar', 'ar', null],
    ['de-DE', 'de', null], ['de-AT', 'de', null], ['es-419', 'es', null], ['pl', 'pl', null], ['tr-TR', 'tr', null],
    ['lo-LA', 'lo', null], ['ta-IN', 'ta', null], ['ta-SG', 'ta', null], ['my-MM', 'my', null],
    ['ms-MY', 'ms', 'ms'], ['en-US', 'en', 'en'], ['vi-VN', 'vi', 'vi'], ['ko-KR', 'ko', 'ko'], ['ja', 'ja', 'ja'], ['fr-CA', 'fr', 'fr'],
    ['xx', null, null], ['', null, null], ['  ', null, null], ['constructor', null, null], ['toString', null, null],
    ['__proto__', null, null], ['hasOwnProperty', null, null], ['en_US', 'en', 'en'], ['zha', null, null],
  ]

  it('maps each tag, the same in TypeScript and in the pre-paint ES5 copy, with everything live and with the live roster', () => {
    for (const [tag, all, live] of CASES) {
      expect(matchLanguageTag(tag, ALL), `${tag} (all)`).toBe(all)
      expect(es5(tag, ALL), `${tag} (all, es5)`).toBe(all)
      expect(matchLanguageTag(tag, LANGS), `${tag} (live)`).toBe(live)
      expect(es5(tag, LANGS), `${tag} (live, es5)`).toBe(live)
    }
  })

  it('every reader of a tag uses it: the server variant, the device match, and the apps\' pick', () => {
    const pick = new Function(`return (${APP_LANGUAGE_PICK_JS})`)() as (st: string | null, ck: string | null, ls: string[], k: readonly string[]) => string | null
    for (const [tag, , live] of CASES) {
      expect(matchSupportedLanguage(tag), tag).toBe(live)
      expect(matchDeviceLanguage(tag), tag).toBe(live)
      expect(pick(null, null, [tag], LANGS), tag).toBe(live)
    }
    // Next browser language when the first is not served: a Filipino reader who also reads English gets English.
    expect(pick(null, null, ['fil-PH', 'en-US'], LANGS)).toBe('en')
    expect(pick(null, null, ['tl', 'ko'], LANGS)).toBe('ko')
  })

  it('the ES5 copy holds no regex and no backslash (it is spliced into a template literal in the layout)', () => {
    expect(MATCH_LANGUAGE_TAG_JS).not.toMatch(/\\/)
    expect(MATCH_LANGUAGE_TAG_JS).not.toContain('${')
    expect(APP_LANGUAGE_PICK_JS).not.toMatch(/\\/)
  })
})

describe('src/lib/languages.ts (a sync pair with apps/forum, so a copy, not an import)', () => {
  it('lists exactly the live roster, in order, with the same labels', async () => {
    const legacy = await import('@/lib/languages')
    const { LANGUAGES } = await import('./langs')
    expect(legacy.LANGUAGES.map((l) => [l.code, l.label, l.native, l.name, l.locale])).toEqual(LANGUAGES.map((l) => [l.code, l.label, l.native, l.name, l.locale]))
  })
})

describe('staged languages are served nowhere until they go live', () => {
  it('none is live, each has a name and a locale, and they start UI-only', () => {
    expect(STAGED_LANGS).toEqual(['zh-Hant', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he'])
    for (const l of STAGED_LANGUAGES) {
      expect((LANGS as string[]).includes(l.code), l.code).toBe(false)
      expect(l.name && l.native && l.locale, l.code).toBeTruthy()
      expect(UI_ONLY_LANGS.has(l.code), l.code).toBe(true)
    }
  })

  it('a raw device locale that happens to be a staged code formats like before (en forms), until it goes live', () => {
    expect(isMtLanguage('de')).toBe(false)
    expect(intlLocale('de')).toBe('en-US')
    expect(isMtLanguage('ko')).toBe(true)
    expect(intlLocale('ko')).toBe('ko-KR')
  })

  it('listings: every live language is translated today; a UI-only one reads a listing as English does', () => {
    expect(LISTING_LANGS).toEqual(LANGS)
    expect(listingContentLang('ko')).toBe('ko')
    expect(listingContentLang('de')).toBe('en')
  })
})
