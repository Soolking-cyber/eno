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
  // [tag, with every language live, with today's live roster] — the same since all twelve went live (2026-12-02).
  const CASES: [string, string | null, string | null][] = [
    ['zh-TW', 'zh-Hant', 'zh-Hant'], ['zh-HK', 'zh-Hant', 'zh-Hant'], ['zh-MO', 'zh-Hant', 'zh-Hant'],
    ['zh-Hant', 'zh-Hant', 'zh-Hant'], ['zh-Hant-TW', 'zh-Hant', 'zh-Hant'], ['yue', 'zh-Hant', 'zh-Hant'], ['yue-HK', 'zh-Hant', 'zh-Hant'],
    ['zh-Hans-HK', 'zh-Hans', 'zh-Hans'], ['zh-CN', 'zh-Hans', 'zh-Hans'], ['zh-SG', 'zh-Hans', 'zh-Hans'], ['zh', 'zh-Hans', 'zh-Hans'],
    ['zh_TW', 'zh-Hant', 'zh-Hant'], ['ZH-tw', 'zh-Hant', 'zh-Hant'],
    ['fil', 'fil', 'fil'], ['fil-PH', 'fil', 'fil'], ['tl', 'fil', 'fil'], ['tl-PH', 'fil', 'fil'],
    ['id', 'id', 'id'], ['in', 'id', 'id'], ['id-ID', 'id', 'id'],
    ['he', 'he', 'he'], ['iw', 'he', 'he'], ['iw-IL', 'he', 'he'], ['ar-AE', 'ar', 'ar'], ['ar', 'ar', 'ar'],
    ['de-DE', 'de', 'de'], ['de-AT', 'de', 'de'], ['es-419', 'es', 'es'], ['pl', 'pl', 'pl'], ['tr-TR', 'tr', 'tr'],
    ['lo-LA', 'lo', 'lo'], ['ta-IN', 'ta', 'ta'], ['ta-SG', 'ta', 'ta'], ['my-MM', 'my', 'my'],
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
    // Next browser language when the first is not served: a Portuguese reader who also reads English gets English.
    expect(pick(null, null, ['pt-BR', 'en-US'], LANGS)).toBe('en')
    expect(pick(null, null, ['pt', 'ko'], LANGS)).toBe('ko')
    expect(pick(null, null, ['tl', 'ko'], LANGS)).toBe('fil')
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

describe('the twelve that went live on 2026-12-02 (owner: "i dont see language selector reflecting all languages")', () => {
  const TWELVE = ['zh-Hant', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he']

  it('are live, nothing waits staged, and each starts UI-only', () => {
    expect(STAGED_LANGS).toEqual([])
    expect(STAGED_LANGUAGES).toEqual([])
    for (const l of TWELVE) {
      expect((LANGS as string[]).includes(l), l).toBe(true)
      expect(UI_ONLY_LANGS.has(l as never), l).toBe(true)
    }
    expect([...UI_ONLY_LANGS].sort()).toEqual([...TWELVE].sort())
  })

  it('format dates and numbers in their own locale now (Latin digits where the money format needs them)', () => {
    expect(isMtLanguage('de')).toBe(true)
    expect(intlLocale('de')).toBe('de-DE')
    expect(intlLocale('ar')).toBe('ar-u-nu-latn')
    expect(intlLocale('my')).toBe('my-MM-u-nu-latn')
    expect(isMtLanguage('pt')).toBe(false)
    expect(intlLocale('pt')).toBe('en-US')
  })

  it('listings: the eleven older languages are translated; a UI-only one reads a listing as English does', () => {
    expect(LISTING_LANGS).toEqual(LANGS.filter((l) => !TWELVE.includes(l)))
    expect(LISTING_LANGS).toHaveLength(11)
    expect(listingContentLang('ko')).toBe('ko')
    expect(listingContentLang('de')).toBe('en')
    // Traditional Chinese readers keep the Simplified listings they were served before zh-Hant went live — never English.
    expect(listingContentLang('zh-Hant')).toBe('zh-Hans')
  })
})
