import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HOME_FACT_LABELS, HOME_FACT_SEP, areaOf, bathroomsOf } from './home-facts'
import { RENTAL_FACT_LABELS } from './rental-facts'
import { LANGS } from './i18n/langs'
import { templateIntact } from './i18n/placeholders'
import { UI_STRINGS } from '@/generated/ui-strings'

/**
 * ⛔ A HOME'S STORED FACTS ON ONE LINE (owner-approved 2026-12-20, hub questions 43 and 44 — src/lib/home-facts.ts): the words are
 * the listing page's own, the separator is its facts line's, and a count is read from the stored attribute alone.
 */
const PAGE = readFileSync(join(process.cwd(), 'src/app/[lang]/listings/[id]/(pdp)/page.tsx'), 'utf8')

describe('home-facts — the listing page\'s own words', () => {
  it('the bedroom pairs ARE the listing page\'s (RENTAL_FACT_LABELS takes them from here, so the two cannot part)', () => {
    expect(RENTAL_FACT_LABELS.studio).toBe(HOME_FACT_LABELS.studio)
    expect(RENTAL_FACT_LABELS.bedroomOne).toBe(HOME_FACT_LABELS.bedroomOne)
    expect(RENTAL_FACT_LABELS.bedroomsN).toBe(HOME_FACT_LABELS.bedroomsN)
    expect(HOME_FACT_LABELS.bedroomsN).toEqual({ label: '{n} bedrooms', labelVi: '{n} phòng ngủ' })
  })

  it('the bathroom count says the Details row\'s word, one and many, with the template\'s one placeholder', () => {
    expect(HOME_FACT_LABELS.bathroomOne).toEqual({ label: '1 bathroom', labelVi: '1 toilet' })
    expect(HOME_FACT_LABELS.bathroomsN).toEqual({ label: '{n} bathrooms', labelVi: '{n} toilet' })
    expect(templateIntact(HOME_FACT_LABELS.bathroomsN.labelVi, HOME_FACT_LABELS.bathroomsN.label)).toBe(true)
  })

  it('every English word is in the generated UI catalogue (node scripts/gen-ui-strings.mjs), so the other languages are warmed', () => {
    for (const k of ['bedroomOne', 'bedroomsN', 'bathroomOne', 'bathroomsN'] as const) expect(UI_STRINGS).toContain(HOME_FACT_LABELS[k].label)
  })

  it('the bathroom pair has a reviewed translation in every other language the site ships (scripts/glossary-data.json), its placeholder intact', () => {
    const rows = JSON.parse(readFileSync(join(process.cwd(), 'scripts/glossary-data.json'), 'utf8')) as Array<{ en: string; translations: Record<string, string> }>
    for (const en of [HOME_FACT_LABELS.bathroomOne.label, HOME_FACT_LABELS.bathroomsN.label]) {
      const row = rows.find((r) => r.en === en)
      expect(row, en).toBeDefined()
      expect(Object.keys(row!.translations).sort()).toEqual(LANGS.filter((l) => l !== 'en' && l !== 'vi').sort())
      for (const [lang, value] of Object.entries(row!.translations)) {
        expect(value.trim(), `${lang}: ${en}`).not.toBe('')
        expect(templateIntact(value, en), `${lang}: ${en}`).toBe(true)
      }
    }
  })

  it('the separator is the listing page\'s facts-line separator, exactly', () => {
    expect(HOME_FACT_SEP).toBe(' · ')
    expect(PAGE).toContain("const FACT_SEP = '\\u00a0· '")
  })
})

describe('bathroomsOf — the stored count, as the facet stores it', () => {
  it('reads the facet\'s values; its top bucket is "6+"; a larger count an importer wrote prints as written', () => {
    expect(bathroomsOf({ bathrooms: '1' })).toBe('1')
    expect(bathroomsOf({ bathrooms: ' 2 ' })).toBe('2')
    expect(bathroomsOf({ bathrooms: 3 })).toBe('3')
    expect(bathroomsOf({ bathrooms: '6' })).toBe('6+')
    expect(bathroomsOf({ bathrooms: '8' })).toBe('8')
  })
  it('anything else is null: no attribute, zero, a range, a word, a fraction, a list', () => {
    for (const v of ['', '0', '2-3', 'two', '-1', '1.5', '100', null, undefined, ['2']]) expect(bathroomsOf({ bathrooms: v }), JSON.stringify(v)).toBeNull()
    expect(bathroomsOf(null)).toBeNull()
    expect(bathroomsOf({ bedrooms: '2' })).toBeNull()
  })
})

describe('areaOf — the areaM2 column', () => {
  it('a real floor area, else null', () => {
    expect(areaOf(70)).toBe(70)
    expect(areaOf(35.5)).toBe(35.5)
    for (const v of [0, -5, Number.NaN, Number.POSITIVE_INFINITY, null, undefined]) expect(areaOf(v)).toBeNull()
  })
})
