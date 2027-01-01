import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { LEGAL_AMENDMENT, REGULATIONS_AMENDMENT } from './legal-amendment'
import { TERMS_V2_SUPERSEDED_BY, TERMS_V3_SUPERSEDED_BY, TERMS_V4_SUPERSEDED_BY, V1, V1_PATHS, V1_SUPERSEDED_BY, V2, V2_PATHS, V2_SUPERSEDED_BY, V3, V3_PATHS, V3_SUPERSEDED_BY, V4, V4_PATHS, V4_SUPERSEDED_BY, V5, V5_PATHS, V5_SUPERSEDED_BY, V6, V6_PATHS, V6_SUPERSEDED_BY, V7, V7_PATHS, V7_SUPERSEDED_BY, V8, V8_PATHS, V8_SUPERSEDED_BY, V9, V9_PATHS, V9_SUPERSEDED_BY, V10, V10_PATHS, V10_SUPERSEDED_BY, V11, V11_PATHS, V11_SUPERSEDED_BY, V12, V12_PATHS, V12_SUPERSEDED_BY, V13, V13_PATHS, V13_SUPERSEDED_BY, V14, V14_PATHS, V14_SUPERSEDED_BY, archivedPath, V15, V15_PATHS, V15_SUPERSEDED_BY } from './legal-archive'
import { REGULATIONS_PREVIOUS_VERSION, REGULATIONS_VERSION, TOS_PREVIOUS_VERSION, TOS_VERSION } from '@/lib/site-legal'

/**
 * The archived Terms / Quy chế versions (src/lib/compliance/legal-archive.ts). Quy chế Article 15 promises the
 * version in force is always published under /regulations with its number, and everyone stamped
 * Profile.tosVersion = '1' must be able to read what they accepted — so the version a notice-window line
 * calls "still in force" has to exist as a page, and an archive must never start quoting the next
 * amendment's dates as its own.
 */
const ROOT = join(__dirname, '..', '..', '..')
const pageFile = (doc: 'terms' | 'regulations', v: string) => join(ROOT, 'src/app/[lang]', doc, `v${v}`, 'page.tsx')
const SRC = () => readFileSync(join(ROOT, 'src/lib/compliance/legal-archive.ts'), 'utf8')
/** The source of one `export const <name> = {` … `} as const` block. */
const block = (name: string) => SRC().match(new RegExp(`export const ${name} = \\{[\\s\\S]*?\\n\\} as const`))?.[0] ?? ''

describe('legal archive', () => {
  it('publishes each document for the version a notice window says is still in force', () => {
    expect(existsSync(pageFile('terms', TOS_PREVIOUS_VERSION))).toBe(true)
    expect(archivedPath('terms', TOS_PREVIOUS_VERSION)).toBe(`/terms/v${TOS_PREVIOUS_VERSION}`)
    // The Quy chế counts its own versions since its version 3 (2026-10-05): its previous one is published too.
    expect(existsSync(pageFile('regulations', REGULATIONS_PREVIOUS_VERSION))).toBe(true)
  })

  it('keeps version 1 published, permanently — acceptance records name it', () => {
    expect(V1).toBe('1')
    expect(V1_PATHS).toEqual({ terms: '/terms/v1', regulations: '/regulations/v1' })
    expect(existsSync(pageFile('terms', V1))).toBe(true)
    expect(existsSync(pageFile('regulations', V1))).toBe(true)
  })

  it('keeps the Quy chế’s version 2 published, permanently — the Terms accepted from 01/10/2026 incorporate it', () => {
    expect(V2).toBe('2')
    expect(V2_PATHS.regulations).toBe('/regulations/v2')
    expect(existsSync(pageFile('regulations', V2))).toBe(true)
  })

  // The Quy chế's version 4 (2026-10-29 — Article 14's home-page rule) replaced version 3: the text in force from
  // 05/10/2026 until that day, which the Terms accepted in the period incorporate.
  it('keeps the Quy chế’s version 3 published, permanently — the Terms accepted from 05/10/2026 incorporate it', () => {
    expect(V3).toBe('3')
    expect(V3_PATHS.regulations).toBe('/regulations/v3')
    expect(existsSync(pageFile('regulations', V3))).toBe(true)
  })

  // The Quy chế's version 5 (2026-11-03 — partner services and their fees) replaced version 4: the text in force from
  // 29/10/2026 until that day, which the Terms accepted in the period incorporate.
  it('keeps the Quy chế’s version 4 published, permanently — the Terms accepted from 29/10/2026 incorporate it', () => {
    expect(V4).toBe('4')
    expect(V4_PATHS.regulations).toBe('/regulations/v4')
    expect(existsSync(pageFile('regulations', V4))).toBe(true)
  })

  // The Quy chế's version 6 (2026-11-25 — Article 7's free availability check withdrawn) replaced version 5: the text in
  // force from 03/11/2026 until that day, which the Terms accepted in the period incorporate.
  it('keeps the Quy chế’s version 5 published, permanently — the Terms accepted from 03/11/2026 incorporate it', () => {
    expect(V5).toBe('5')
    expect(V5_PATHS).toEqual({ regulations: '/regulations/v5' })
    expect(existsSync(pageFile('regulations', V5))).toBe(true)
  })

  // The Quy chế's version 7 (2026-11-29 — Article 2's paragraph naming eno.forum withdrawn) replaced version 6: the text in
  // force from 25/11/2026 until that day, which the Terms accepted in the period incorporate.
  it('keeps the Quy chế’s version 6 published, permanently — the Terms accepted from 25/11/2026 incorporate it', () => {
    expect(V6).toBe('6')
    expect(V6_PATHS).toEqual({ regulations: '/regulations/v6' })
    expect(existsSync(pageFile('regulations', V6))).toBe(true)
  })

  // The Quy chế's version 8 (2026-11-30 — Article 14: the Google AdSense display ads, a Quy chế-only amendment) replaced
  // version 7: the text in force from 29/11/2026 until that day, which the Terms accepted in the period incorporate.
  it('keeps the Quy chế’s version 7 published, permanently — the Terms accepted from 29/11/2026 incorporate it', () => {
    expect(V7).toBe('7')
    expect(V7_PATHS).toEqual({ regulations: '/regulations/v7' })
    expect(existsSync(pageFile('regulations', V7))).toBe(true)
  })

  // The Quy chế's version 9 (2026-11-30, THE SAME DAY — Article 14: Google's ads for every website visitor, personalised only
  // with Advertising; a Quy chế-only amendment) replaced version 8: the text in force on 30/11/2026 until version 9's deploy,
  // which the Terms accepted in that window incorporate. A same-day successor makes it no less a text that was in force.
  it('keeps the Quy chế’s version 8 published, permanently — even though version 9 replaced it the same day', () => {
    expect(V8).toBe('8')
    expect(V8_PATHS).toEqual({ regulations: '/regulations/v8' })
    expect(existsSync(pageFile('regulations', V8))).toBe(true)
  })

  // The Quy chế's version 10 (2026-11-30, THE SAME DAY AGAIN — Article 14: Google's ads also in the eno apps from iOS 1.4 and
  // Android 1.0.6, always non-personalised; a Quy chế-only amendment) replaced version 9: the text in force on 30/11/2026 until
  // version 10's deploy, which the Terms accepted in that window incorporate.
  it('keeps the Quy chế’s version 9 published, permanently — even though version 10 replaced it the same day', () => {
    expect(V9).toBe('9')
    expect(V9_PATHS).toEqual({ regulations: '/regulations/v9' })
    expect(existsSync(pageFile('regulations', V9))).toBe(true)
  })

  // The Quy chế's version 11 (2026-11-30, THE SAME DAY ONCE MORE — Article 14: the feeds' native ad placements; a Quy chế-only
  // amendment) replaced version 10: the text in force on 30/11/2026 until version 11's deploy, which the Terms accepted in that
  // window incorporate.
  it('keeps the Quy chế’s version 10 published, permanently — even though version 11 replaced it the same day', () => {
    expect(V10).toBe('10')
    expect(V10_PATHS).toEqual({ regulations: '/regulations/v10' })
    expect(existsSync(pageFile('regulations', V10))).toBe(true)
  })

  // The Quy chế's version 12 (2026-12-02 — Articles 4 and 13: removed listings' information kept one year; Quy chế-only)
  // replaced version 11: the text in force from 30/11/2026 until version 12's deploy.
  it('keeps the Quy chế’s version 11 published, permanently', () => {
    expect(V11).toBe('11')
    expect(V11_PATHS).toEqual({ regulations: '/regulations/v11' })
    expect(existsSync(pageFile('regulations', V11))).toBe(true)
  })

  // The Quy chế's version 13 (2026-12-03 — Article 14: more places for Google's ads, and "Remove ads"; Quy chế-only) replaced
  // version 12: the text in force from 02/12/2026 until version 13's deploy.
  it('keeps the Quy chế’s version 12 published, permanently', () => {
    expect(V12).toBe('12')
    expect(V12_PATHS).toEqual({ regulations: '/regulations/v12' })
    expect(existsSync(pageFile('regulations', V12))).toBe(true)
  })

  // The Quy chế's version 14 (2026-12-08 — Articles 6 and 7: who may review a seller, and when; Quy chế-only) replaced version 13:
  // the text in force from 03/12/2026 until version 14's deploy.
  it('keeps the Quy chế’s version 13 published, permanently', () => {
    expect(V13).toBe('13')
    expect(V13_PATHS).toEqual({ regulations: '/regulations/v13' })
    expect(existsSync(pageFile('regulations', V13))).toBe(true)
    // A Quy chế-only amendment: the Terms stay at their version 5, on their own record.
    expect(TOS_VERSION).toBe('5')
  })

  // Version 15 (2027-01-01 — Article 14: twice the places for Google's ads; Quy chế-only) replaced version 14.
  it('keeps the Quy chế’s version 14 published, permanently', () => {
    expect(V14).toBe('14')
    expect(V14_PATHS).toEqual({ regulations: '/regulations/v14' })
    expect(existsSync(pageFile('regulations', V14))).toBe(true)
  })

  // Version 16 (2027-01-01, the same day — Article 14: fewer of Google's ads in the feeds; Quy chế-only) replaced version 15.
  it('keeps the Quy chế’s version 15 published, permanently — even though version 16 replaced it the same day', () => {
    expect(V15).toBe('15')
    expect(REGULATIONS_VERSION).toBe('16')
    expect(REGULATIONS_PREVIOUS_VERSION).toBe(V15)
    expect(V15_PATHS).toEqual({ regulations: '/regulations/v15' })
    expect(existsSync(pageFile('regulations', V15))).toBe(true)
  })

  // The Terms' version 3 (2026-10-07) replaced the Terms' version 2 — the text everyone accepted from 01/10/2026
  // until version 3's in-force instant, and the text in force during its notice window.
  it('keeps the Terms’ version 2 published, permanently — acceptance records name it', () => {
    expect(V2_PATHS).toEqual({ terms: '/terms/v2', regulations: '/regulations/v2' })
    expect(existsSync(pageFile('terms', V2))).toBe(true)
  })

  // The Terms' version 4 (2026-11-25 — the renters' free availability check withdrawn) replaced the Terms' version 3 — the
  // text everyone accepted from 07/10/2026 until version 4's in-force instant.
  it('keeps the Terms’ version 3 published, permanently — acceptance records name it', () => {
    expect(V3_PATHS).toEqual({ terms: '/terms/v3', regulations: '/regulations/v3' })
    expect(existsSync(pageFile('terms', V3))).toBe(true)
  })

  // The Terms' version 5 (2026-11-29 — the `related` section, which named eno.forum, withdrawn) replaced the Terms' version
  // 4 — the text everyone accepted from 25/11/2026 until version 5's in-force instant.
  it('keeps the Terms’ version 4 published, permanently — acceptance records name it', () => {
    expect(TOS_VERSION).toBe('5')
    expect(TOS_PREVIOUS_VERSION).toBe(V4)
    expect(V4_PATHS).toEqual({ terms: '/terms/v4', regulations: '/regulations/v4' })
    expect(existsSync(pageFile('terms', V4))).toBe(true)
  })

  it('borrows LEGAL_AMENDMENT for version 1’s successor ONLY while LEGAL_AMENDMENT still describes it', () => {
    expect(block('V1_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '2'")
    // Widened: the two are literal types, and TypeScript refuses a comparison it can already decide.
    if ((TOS_VERSION as string) === V1_SUPERSEDED_BY.version) {
      expect(V1_SUPERSEDED_BY.published).toBe(LEGAL_AMENDMENT.published)
      expect(V1_SUPERSEDED_BY.inForce).toBe(LEGAL_AMENDMENT.inForce)
    } else {
      // A later amendment re-used LEGAL_AMENDMENT: version 2's real dates must be literals by now, or the
      // version-1 archive prints the newer amendment's dates as version 2's.
      expect(block('V1_SUPERSEDED_BY'), 'type version 2’s real publication and in-force dates into V1_SUPERSEDED_BY').not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since the Terms' version 3 re-used the record: the October 2026 amendment's real dates, typed once.
  it('types version 2’s real dates — published and in force 01/10/2026 — now that LEGAL_AMENDMENT moved on', () => {
    expect(V1_SUPERSEDED_BY).toEqual({ version: '2', published: '2026-10-01', inForce: '2026-10-01' })
    expect(LEGAL_AMENDMENT.published).not.toBe(V1_SUPERSEDED_BY.published)
  })

  it('borrows LEGAL_AMENDMENT for the Terms’ version 3 ONLY while that record still describes it', () => {
    expect(block('TERMS_V2_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '3'")
    if ((TOS_VERSION as string) === TERMS_V2_SUPERSEDED_BY.version) {
      expect(TERMS_V2_SUPERSEDED_BY.published).toBe(LEGAL_AMENDMENT.published)
      expect(TERMS_V2_SUPERSEDED_BY.inForce).toBe(LEGAL_AMENDMENT.inForce)
    } else {
      // A version 4 re-used LEGAL_AMENDMENT: version 3's real dates must be literals by now, or the version-2
      // archive prints the newer amendment's dates as version 3's.
      expect(block('TERMS_V2_SUPERSEDED_BY'), 'type version 3’s real publication and in-force dates into TERMS_V2_SUPERSEDED_BY').not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since the Terms' version 4 re-used the record (2026-11-25): version 3's real dates, typed once.
  it('types the Terms’ version 3’s real dates — published and in force 07/10/2026 — now that LEGAL_AMENDMENT moved on', () => {
    expect(TERMS_V2_SUPERSEDED_BY).toEqual({ version: '3', published: '2026-10-07', inForce: '2026-10-07' })
    expect(block('TERMS_V2_SUPERSEDED_BY')).not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    expect(LEGAL_AMENDMENT.published).not.toBe(TERMS_V2_SUPERSEDED_BY.published)
  })

  it('borrows LEGAL_AMENDMENT for the Terms’ version 4 ONLY while that record still describes it', () => {
    expect(block('TERMS_V3_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '4'")
    if ((TOS_VERSION as string) === TERMS_V3_SUPERSEDED_BY.version) {
      expect(TERMS_V3_SUPERSEDED_BY.published).toBe(LEGAL_AMENDMENT.published)
      expect(TERMS_V3_SUPERSEDED_BY.inForce).toBe(LEGAL_AMENDMENT.inForce)
    } else {
      // A version 5 re-used LEGAL_AMENDMENT: version 4's real dates must be literals by now, or the version-3 archive
      // prints the newer amendment's dates as version 4's.
      expect(block('TERMS_V3_SUPERSEDED_BY'), 'type version 4’s real publication and in-force dates into TERMS_V3_SUPERSEDED_BY').not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since the Terms' version 5 re-used the record (2026-11-29): version 4's real dates, typed once.
  it('types the Terms’ version 4’s real dates — published and in force 25/11/2026 — now that LEGAL_AMENDMENT moved on', () => {
    expect(TERMS_V3_SUPERSEDED_BY).toEqual({ version: '4', published: '2026-11-25', inForce: '2026-11-25' })
    expect(block('TERMS_V3_SUPERSEDED_BY')).not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    expect(LEGAL_AMENDMENT.published).not.toBe(TERMS_V3_SUPERSEDED_BY.published)
  })

  it('borrows LEGAL_AMENDMENT for the Terms’ version 5 ONLY while that record still describes it', () => {
    expect(block('TERMS_V4_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '5'")
    if ((TOS_VERSION as string) === TERMS_V4_SUPERSEDED_BY.version) {
      expect(TERMS_V4_SUPERSEDED_BY.published).toBe(LEGAL_AMENDMENT.published)
      expect(TERMS_V4_SUPERSEDED_BY.inForce).toBe(LEGAL_AMENDMENT.inForce)
    } else {
      // A version 6 re-used LEGAL_AMENDMENT: version 5's real dates must be literals by now, or the version-4 archive
      // prints the newer amendment's dates as version 5's.
      expect(block('TERMS_V4_SUPERSEDED_BY'), 'type version 5’s real publication and in-force dates into TERMS_V4_SUPERSEDED_BY').not.toMatch(/LEGAL_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 3 ONLY while that record still describes it', () => {
    expect(block('V2_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '3'")
    // Widened: the two are literal types, and TypeScript refuses a comparison it can already decide.
    if ((REGULATIONS_VERSION as string) === V2_SUPERSEDED_BY.version) {
      expect(V2_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V2_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 4 re-used REGULATIONS_AMENDMENT: version 3's real dates must be literals by now, or the
      // version-2 archive (and version 3's Article 17 entry) print the newer amendment's dates.
      expect(block('V2_SUPERSEDED_BY'), 'type version 3’s real publication and in-force dates into V2_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since version 4 re-used the record (2026-10-29): version 3's real dates, typed once.
  it('types the Quy chế’s version 3’s real dates — published and in force 05/10/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V2_SUPERSEDED_BY).toEqual({ version: '3', published: '2026-10-05', inForce: '2026-10-05' })
    expect(REGULATIONS_AMENDMENT.published).not.toBe(V2_SUPERSEDED_BY.published)
  })

  // ⛔ Since version 5 re-used the record (2026-11-03): version 4's real dates, typed once.
  it('types the Quy chế’s version 4’s real dates — published and in force 29/10/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V3_SUPERSEDED_BY).toEqual({ version: '4', published: '2026-10-29', inForce: '2026-10-29' })
    expect(block('V3_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published).not.toBe(V3_SUPERSEDED_BY.published)
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 5 ONLY while that record still describes it', () => {
    expect(block('V4_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '5'")
    if ((REGULATIONS_VERSION as string) === V4_SUPERSEDED_BY.version) {
      expect(V4_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V4_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 6 re-used REGULATIONS_AMENDMENT: version 5's real dates must be literals by now.
      expect(block('V4_SUPERSEDED_BY'), 'type version 5’s real publication and in-force dates into V4_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since version 6 re-used the record (2026-11-25): version 5's real dates, typed once.
  it('types the Quy chế’s version 5’s real dates — published and in force 03/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V4_SUPERSEDED_BY).toEqual({ version: '5', published: '2026-11-03', inForce: '2026-11-03' })
    expect(REGULATIONS_AMENDMENT.published).not.toBe(V4_SUPERSEDED_BY.published)
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 6 ONLY while that record still describes it', () => {
    expect(block('V5_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '6'")
    if ((REGULATIONS_VERSION as string) === V5_SUPERSEDED_BY.version) {
      expect(V5_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V5_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 7 re-used REGULATIONS_AMENDMENT: version 6's real dates must be literals by now.
      expect(block('V5_SUPERSEDED_BY'), 'type version 6’s real publication and in-force dates into V5_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since version 7 re-used the record (2026-11-29): version 6's real dates, typed once.
  it('types the Quy chế’s version 6’s real dates — published and in force 25/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V5_SUPERSEDED_BY).toEqual({ version: '6', published: '2026-11-25', inForce: '2026-11-25' })
    expect(block('V5_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published).not.toBe(V5_SUPERSEDED_BY.published)
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 7 ONLY while that record still describes it', () => {
    expect(block('V6_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '7'")
    if ((REGULATIONS_VERSION as string) === V6_SUPERSEDED_BY.version) {
      expect(V6_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V6_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 8 re-used REGULATIONS_AMENDMENT: version 7's real dates must be literals by now.
      expect(block('V6_SUPERSEDED_BY'), 'type version 7’s real publication and in-force dates into V6_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  // ⛔ Since version 8 re-used the record (2026-11-30): version 7's real dates, typed once.
  it('types the Quy chế’s version 7’s real dates — published and in force 29/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V6_SUPERSEDED_BY).toEqual({ version: '7', published: '2026-11-29', inForce: '2026-11-29' })
    expect(block('V6_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published).not.toBe(V6_SUPERSEDED_BY.published)
    // The Terms' version 5 shipped with version 7 and keeps that day: the Quy chế moved on alone.
    expect(LEGAL_AMENDMENT.published).toBe(V6_SUPERSEDED_BY.published)
  })

  // ⛔ Since version 9 re-used the record (2026-11-30, the same day): version 8's real dates, typed once. They EQUAL the record's
  // today — a same-day successor — so the test reads the source, not the values, to know they are literals.
  it('types the Quy chế’s version 8’s real dates — published and in force 30/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V7_SUPERSEDED_BY).toEqual({ version: '8', published: '2026-11-30', inForce: '2026-11-30' })
    expect(block('V7_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    // Same day or later, never earlier: a later version is never dated before the one it replaced.
    expect(REGULATIONS_AMENDMENT.published >= V7_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce >= V7_SUPERSEDED_BY.inForce).toBe(true)
  })

  // ⛔ Since version 10 re-used the record (2026-11-30, the same day again): version 9's real dates, typed once — read from the
  // source, as version 8's are, because they EQUAL the record's today.
  it('types the Quy chế’s version 9’s real dates — published and in force 30/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V8_SUPERSEDED_BY).toEqual({ version: '9', published: '2026-11-30', inForce: '2026-11-30' })
    expect(block('V8_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published >= V8_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce >= V8_SUPERSEDED_BY.inForce).toBe(true)
  })

  // ⛔ Since version 11 re-used the record (2026-11-30, the same day once more): version 10's real dates, typed once — read from
  // the source, as versions 8's and 9's are, because they EQUAL the record's today.
  it('types the Quy chế’s version 10’s real dates — published and in force 30/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V9_SUPERSEDED_BY).toEqual({ version: '10', published: '2026-11-30', inForce: '2026-11-30' })
    expect(block('V9_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published >= V9_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce >= V9_SUPERSEDED_BY.inForce).toBe(true)
  })

  // ⛔ Since version 12 re-used the record (2026-12-02): version 11's real dates, typed once.
  it('types the Quy chế’s version 11’s real dates — published and in force 30/11/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V10_SUPERSEDED_BY).toEqual({ version: '11', published: '2026-11-30', inForce: '2026-11-30' })
    expect(block('V10_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published > V10_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce > V10_SUPERSEDED_BY.inForce).toBe(true)
  })

  // ⛔ Since version 13 re-used the record (2026-12-03): version 12's real dates, typed once.
  it('types the Quy chế’s version 12’s real dates — published and in force 02/12/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V11_SUPERSEDED_BY).toEqual({ version: '12', published: '2026-12-02', inForce: '2026-12-02' })
    expect(block('V11_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published > V11_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce > V11_SUPERSEDED_BY.inForce).toBe(true)
  })

  // ⛔ Since version 14 re-used the record (2026-12-08): version 13's real dates, typed once.
  it('types the Quy chế’s version 13’s real dates — published and in force 03/12/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V12_SUPERSEDED_BY).toEqual({ version: '13', published: '2026-12-03', inForce: '2026-12-03' })
    expect(block('V12_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published > V12_SUPERSEDED_BY.published).toBe(true)
    expect(REGULATIONS_AMENDMENT.inForce > V12_SUPERSEDED_BY.inForce).toBe(true)
  })

  it('types the Quy chế’s version 14’s real dates — published and in force 09/12/2026 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V13_SUPERSEDED_BY).toEqual({ version: '14', published: '2026-12-09', inForce: '2026-12-09' })
    expect(REGULATIONS_AMENDMENT.published > V13_SUPERSEDED_BY.published).toBe(true)
  })

  // ⛔ Since version 16 re-used the record (2027-01-01, the same day): version 15's real dates, typed once — read from the source,
  // because they EQUAL the record's today.
  it('types the Quy chế’s version 15’s real dates — published and in force 01/01/2027 — now that REGULATIONS_AMENDMENT moved on', () => {
    expect(V14_SUPERSEDED_BY).toEqual({ version: '15', published: '2027-01-01', inForce: '2027-01-01' })
    expect(block('V14_SUPERSEDED_BY')).not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    expect(REGULATIONS_AMENDMENT.published >= V14_SUPERSEDED_BY.published).toBe(true)
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 16 ONLY while that record still describes it', () => {
    expect(block('V15_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '16'")
    if ((REGULATIONS_VERSION as string) === V15_SUPERSEDED_BY.version) {
      expect(V15_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V15_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      expect(block('V15_SUPERSEDED_BY'), 'type version 16’s real dates into V15_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 15 ONLY while that record still describes it', () => {
    expect(block('V14_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '15'")
    if ((REGULATIONS_VERSION as string) === V14_SUPERSEDED_BY.version) {
      expect(V14_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V14_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      expect(block('V14_SUPERSEDED_BY'), 'type version 15’s real dates into V14_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 14 ONLY while that record still describes it', () => {
    expect(block('V13_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '14'")
    if ((REGULATIONS_VERSION as string) === V13_SUPERSEDED_BY.version) {
      expect(V13_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V13_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 15 re-used REGULATIONS_AMENDMENT: version 14's real dates must be literals by now.
      expect(block('V13_SUPERSEDED_BY'), 'type version 14’s real publication and in-force dates into V13_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 13 ONLY while that record still describes it', () => {
    expect(block('V12_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '13'")
    if ((REGULATIONS_VERSION as string) === V12_SUPERSEDED_BY.version) {
      expect(V12_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V12_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 14 re-used REGULATIONS_AMENDMENT: version 13's real dates must be literals by now.
      expect(block('V12_SUPERSEDED_BY'), 'type version 13’s real publication and in-force dates into V12_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 12 ONLY while that record still describes it', () => {
    expect(block('V11_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '12'")
    if ((REGULATIONS_VERSION as string) === V11_SUPERSEDED_BY.version) {
      expect(V11_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V11_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 13 re-used REGULATIONS_AMENDMENT: version 12's real dates must be literals by now.
      expect(block('V11_SUPERSEDED_BY'), 'type version 12’s real publication and in-force dates into V11_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 11 ONLY while that record still describes it', () => {
    expect(block('V10_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '11'")
    if ((REGULATIONS_VERSION as string) === V10_SUPERSEDED_BY.version) {
      expect(V10_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V10_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 12 re-used REGULATIONS_AMENDMENT: version 11's real dates must be literals by now.
      expect(block('V10_SUPERSEDED_BY'), 'type version 11’s real publication and in-force dates into V10_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 10 ONLY while that record still describes it', () => {
    expect(block('V9_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '10'")
    if ((REGULATIONS_VERSION as string) === V9_SUPERSEDED_BY.version) {
      expect(V9_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V9_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 11 re-used REGULATIONS_AMENDMENT: version 10's real dates must be literals by now.
      expect(block('V9_SUPERSEDED_BY'), 'type version 10’s real publication and in-force dates into V9_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 9 ONLY while that record still describes it', () => {
    expect(block('V8_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '9'")
    if ((REGULATIONS_VERSION as string) === V8_SUPERSEDED_BY.version) {
      expect(V8_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V8_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 10 re-used REGULATIONS_AMENDMENT: version 9's real dates must be literals by now.
      expect(block('V8_SUPERSEDED_BY'), 'type version 9’s real publication and in-force dates into V8_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  // Every Quy chế version replaced its predecessor on the same day or a later one — never an earlier one (version 9 is the
  // first same-day successor: 30/11/2026, like version 8; version 10 the second).
  it('dates every Quy chế version on or after the one it replaced', () => {
    const chain = [V1_SUPERSEDED_BY, V2_SUPERSEDED_BY, V3_SUPERSEDED_BY, V4_SUPERSEDED_BY, V5_SUPERSEDED_BY, V6_SUPERSEDED_BY, V7_SUPERSEDED_BY, V8_SUPERSEDED_BY, V9_SUPERSEDED_BY, V10_SUPERSEDED_BY, V11_SUPERSEDED_BY, V12_SUPERSEDED_BY, V13_SUPERSEDED_BY, V14_SUPERSEDED_BY, V15_SUPERSEDED_BY]
    for (let i = 1; i < chain.length; i++) {
      expect(chain[i].published >= chain[i - 1].published, `${chain[i].version} after ${chain[i - 1].version}`).toBe(true)
      expect(chain[i].inForce >= chain[i - 1].inForce, `${chain[i].version} after ${chain[i - 1].version}`).toBe(true)
    }
  })

  it('the Quy chế v14 archive freezes its people, dates and values, keeps the ad places it had, and prints Article 17 whole', () => {
    const src = readFileSync(pageFile('regulations', V14), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src).not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'|from '\.\/change-log'|from '\.\.\/change-log'|CHANGES_V15|V14_PATHS/)
    expect(src).toContain('const CHANGES_V14: Para[] = [')
    // Version 14's words: its reviews (Article 6), and the ad places version 15 replaced.
    expect(src).toContain('Chatted with this seller')
    expect(src).toContain('one ad card after each block of 6 listings')
    expect(src).not.toContain('sau mỗi nhóm 4 tin đăng')
  })

  it('the Quy chế v15 archive freezes its people, dates and values, keeps the ad places it had, and prints Article 17 whole', () => {
    const src = readFileSync(pageFile('regulations', V15), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src).not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'|from '\.\/change-log'|from '\.\.\/change-log'|CHANGES_V16|V15_PATHS/)
    expect(src).toContain('const CHANGES_V15: Para[] = [')
    // Version 15's words: the ad places version 16 replaced.
    expect(src).toContain('Chatted with this seller')
    expect(src).toContain('one full-width ad row after each block of 4 listings')
    expect(src).not.toContain('6 tin đăng trên điện thoại')
  })

  it('the Quy chế v13 archive freezes its people, dates and values, reads no live amendment record, keeps the review rule it had, and prints Article 17 whole', () => {
    const src = readFileSync(pageFile('regulations', V13), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V13 / V12, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src, 'Article 17 typed into the file, never the live change log').not.toMatch(/from '@\/lib\/feed-diversity'|from '\.\/change-log'|from '\.\.\/change-log'|CHANGES_V14|V13_PATHS/)
    expect(src).toContain('const CHANGES_V13: Para[] = [')
    // Version 13's Articles 6 and 7 words version 14 replaced, word for word.
    expect(src).toContain('được đánh giá người bán sau khi giao dịch hoàn tất;')
    expect(src).toContain('may review a seller after a completed transaction;')
    expect(src).toContain('Bước 6 — Sau giao dịch: người bán đánh dấu tin đã bán; người mua có thể đánh giá người bán; mọi vướng mắc được xử lý theo Điều 12.')
    expect(src).not.toMatch(/Đã trò chuyện với người bán|Chatted with this seller/)
  })

  it('the Quy chế v12 archive freezes its people, dates and values, reads no live amendment record, and keeps the ten listings', () => {
    const src = readFileSync(pageFile('regulations', V12), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V12 / V11, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'|CHANGES_V13|V12_PATHS/)
    // Version 12's Article 14 words version 13 replaced, word for word.
    expect(src).toContain('một thẻ quảng cáo rộng bằng hai thẻ tin đăng (rộng hết màn hình trên điện thoại) ở đầu mỗi nhóm 10 tin đăng, để giữa hai quảng cáo luôn có ít nhất 10 tin đăng; ở chế độ xem danh sách, một hàng sau mỗi 10 tin đăng;')
    expect(src).toContain('trang trường học và trang giá theo mẫu sản phẩm — một vị trí trên mỗi trang.')
    expect(src).not.toMatch(/sau mỗi nhóm 6 tin đăng|nút “Tắt quảng cáo”/)
  })

  it('the Quy chế v11 archive freezes its people, dates and values, reads no live amendment record, and keeps the 3 years', () => {
    const src = readFileSync(pageFile('regulations', V11), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V11 / V10, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'|CHANGES_V12/)
    expect(src).toContain('Hồ sơ, chứng từ liên quan đến hoạt động của sàn được lưu trữ tối thiểu 3 năm kể từ ngày phát sinh theo quy định.')
  })

  it('the Quy chế v8 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V8), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v7 archive's: a live record or constant read here would rewrite what version 8 printed. ⛔ And it keeps version
  // 8's consent-only AdSense rule — version 9's "every visitor" is not in it.
  it('the Quy chế v8 archive freezes its dates and values, reads no live amendment record, and keeps the consent-only rule', () => {
    const src = readFileSync(pageFile('regulations', V8), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V8 / V7, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'/)
    expect(src).not.toMatch(/import\s*\{[^}]*\bAFFILIATION\b[^}]*\}\s*from/)
    expect(src).not.toMatch(/CHANGES_V9|V8_PATHS/)
    // Version 8's Article 14 sentence version 9 replaced, word for word.
    expect(src).toContain('Mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense; lựa chọn đưa ra theo nội dung thông báo trước đó không được tính.')
    expect(src).not.toContain('Quảng cáo của Google được hiển thị cho mọi người truy cập website')
  })

  it('the Quy chế v9 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V9), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v8 archive's: a live record or constant read here would rewrite what version 9 printed. ⛔ And it keeps version
  // 9's website-only AdSense rule — version 10's apps are not in it.
  it('the Quy chế v9 archive freezes its dates and values, reads no live amendment record, and keeps the website-only rule', () => {
    const src = readFileSync(pageFile('regulations', V9), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V9 / V8, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'/)
    expect(src).not.toMatch(/import\s*\{[^}]*\bAFFILIATION\b[^}]*\}\s*from/)
    expect(src).not.toMatch(/CHANGES_V10|V9_PATHS/)
    // Version 9's Article 14 sentence version 10 replaced, word for word.
    expect(src).toContain('Quảng cáo này chỉ xuất hiện trên website, không xuất hiện trong ứng dụng di động của sàn, và chỉ tại các vị trí cố định, có kích thước cố định:')
    expect(src).not.toContain('từ phiên bản 1.4 của ứng dụng iOS')
  })

  it('the Quy chế v10 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V10), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v9 archive's: a live record or constant read here would rewrite what version 10 printed. ⛔ And it keeps version
  // 10's feed row "at the end of each page of 12 cards" — version 11's in-feed placements are not in it.
  it('the Quy chế v10 archive freezes its dates and values, reads no live amendment record, and keeps the row per page of 12', () => {
    const src = readFileSync(pageFile('regulations', V10), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V10 / V9, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'/)
    expect(src).not.toMatch(/import\s*\{[^}]*\bAFFILIATION\b[^}]*\}\s*from/)
    expect(src).not.toMatch(/CHANGES_V11|V10_PATHS/)
    // Version 10's Article 14 words version 11 replaced, word for word.
    expect(src).toContain('quảng cáo này chỉ xuất hiện tại các vị trí cố định, có kích thước cố định: trong danh sách tin đăng ở trang chủ, trang danh mục và trang kết quả tìm kiếm, một hàng riêng ở cuối mỗi trang gồm 12 thẻ;')
    expect(src).not.toContain('ở đầu mỗi nhóm 10 tin đăng')
  })

  it('borrows REGULATIONS_AMENDMENT for the Quy chế’s version 8 ONLY while that record still describes it', () => {
    expect(block('V7_SUPERSEDED_BY'), 'the anchor below must find the block').toContain("version: '8'")
    if ((REGULATIONS_VERSION as string) === V7_SUPERSEDED_BY.version) {
      expect(V7_SUPERSEDED_BY.published).toBe(REGULATIONS_AMENDMENT.published)
      expect(V7_SUPERSEDED_BY.inForce).toBe(REGULATIONS_AMENDMENT.inForce)
    } else {
      // A version 9 re-used REGULATIONS_AMENDMENT: version 8's real dates must be literals by now.
      expect(block('V7_SUPERSEDED_BY'), 'type version 8’s real publication and in-force dates into V7_SUPERSEDED_BY').not.toMatch(/REGULATIONS_AMENDMENT\.(published|inForce)/)
    }
  })

  it('the Quy chế v7 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V7), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v6 archive's: a live record or constant read here would rewrite what version 7 printed. ⛔ And it prints no
  // AFFILIATION (version 7 removed it) and no Google AdSense paragraph (version 8 added it).
  it('the Quy chế v7 archive freezes its dates and values, reads no live amendment record, and knows no AdSense', () => {
    const src = readFileSync(pageFile('regulations', V7), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V7 / V6, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'/)
    // Version 7's own comments name AFFILIATION (copied verbatim); what matters is that nothing imports or prints it.
    expect(src).not.toMatch(/import\s*\{[^}]*\bAFFILIATION\b[^}]*\}\s*from/)
    expect(src).not.toContain('AFFILIATION.vi')
    expect(src).not.toMatch(/ADVERTISING_LAW|CHANGES_V8/)
    // Version 7's Article 14 sentence the amendment replaced, word for word.
    expect(src).toContain('Hiện không có vị trí hiển thị nào được bán hay trả phí để nâng thứ hạng; nếu sau này có, vị trí đó được gắn nhãn “Quảng cáo” hoặc “Tin ưu tiên” ngay tại chỗ hiển thị.')
  })

  it('the Quy chế v6 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V6), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v5 archive's: a live record or constant read here would rewrite what version 6 printed. ⛔ And it still prints
  // AFFILIATION in Article 2 — the paragraph version 7 removed — read from site-legal.ts, whose words never change.
  it('the Quy chế v6 archive freezes its dates and values, reads no live amendment record, and keeps Article 2’s affiliation paragraph', () => {
    const src = readFileSync(pageFile('regulations', V6), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V6 / V5, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).not.toMatch(/from '@\/lib\/feed-diversity'/)
    expect(src).toContain('{ vi: AFFILIATION.vi, en: AFFILIATION.en },')
  })

  // The Terms' v4 archive: version 4's dates as it printed them, never the live records — and its `related` section, the one
  // version 5 removed.
  it('the Terms v4 archive freezes its dates, reads no live amendment record, and keeps its `related` section', () => {
    const src = readFileSync(pageFile('terms', V4), 'utf8')
    expect(src).toContain('const AMENDED = TERMS_V3_SUPERSEDED')
    expect(src).not.toMatch(/from '@\/lib\/compliance\/legal-amendment'/)
    // Version 4's own comments name TOS_VERSION (copied verbatim); what matters is that nothing imports the live switch.
    expect(src).not.toMatch(/import\s*\{[^}]*\b(tosVersionInForce|TOS_VERSION|TOS_PREVIOUS_VERSION)\b[^}]*\}\s*from/)
    expect(src).toContain("    id: 'related',\n    title: 'Related sites',\n    titleVi: 'Các website liên quan',\n    paras: [{ en: AFFILIATION.en, vi: AFFILIATION.vi }],")
  })

  it('the Quy chế v5 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V5), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Like the v3 archive's: a live record or constant read here would rewrite what version 5 printed.
  it('the Quy chế v5 archive freezes its dates and values and reads no live amendment record', () => {
    const src = readFileSync(pageFile('regulations', V5), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V5 / V4, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).toContain('const RENTAL_CHECK_MAX_ITEMS = 5')
    expect(src).not.toMatch(/from '@\/lib\/(rental-check\/shared|feed-diversity)'/)
  })

  // The Terms' v3 archive: version 3's dates and the check's limit as it printed them, never the live records.
  it('the Terms v3 archive freezes its dates and the check’s limit and reads no live amendment record', () => {
    const src = readFileSync(pageFile('terms', V3), 'utf8')
    expect(src).toContain('const AMENDED = TERMS_V2_SUPERSEDED')
    expect(src).toContain('const RENTAL_CHECK_MAX_ITEMS = 5')
    expect(src).not.toMatch(/from '@\/lib\/compliance\/legal-amendment'/)
    expect(src).not.toMatch(/from '@\/lib\/rental-check\/shared'/)
    // Version 3's own comments name TOS_VERSION (copied verbatim); what matters is that nothing imports the live switch.
    expect(src).not.toMatch(/import\s*\{[^}]*\b(tosVersionInForce|TOS_VERSION|TOS_PREVIOUS_VERSION)\b[^}]*\}\s*from/)
  })

  it('the Quy chế v4 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V4), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  it('the Quy chế v3 archive keeps the legal representative it printed when replaced — on eno.vn only', () => {
    const src = readFileSync(pageFile('regulations', V3), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Nguyễn Quốc Lập', contentManager: 'Nguyễn Quốc Lập' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })

  // Its Article 17 /prohibited entry is frozen too: the live PROHIBITED_AMENDMENT is re-used by the next /prohibited
  // amendment, and an archive that read it would print that one's dates.
  it('the Quy chế v3 archive freezes its /prohibited entry’s dates and reads no live amendment record', () => {
    const src = readFileSync(pageFile('regulations', V3), 'utf8')
    expect(src).toContain("const PROHIBITED_AMENDMENT: LegalAmendment = { published: '2026-10-15', inForce: '2026-10-15', immediate: true }")
    expect(src).not.toMatch(/import\s*\{[^}]*\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED|REGULATIONS_AMENDMENT|REGULATIONS_AMENDED|LEGAL_AMENDMENT)\b[^}]*\}\s*from/)
    expect(src, 'the version numbers it prints are V3 / V2, never the live REGULATIONS_* constants').not.toMatch(/\$\{REGULATIONS_|archivedPath\('/)
    expect(src).toContain('const FEED_DIVERSITY_WINDOW = 60')
    expect(src).toContain('const RENTAL_CHECK_MAX_ITEMS = 5')
  })

  it('the Quy chế v2 archive keeps the legal representative it printed — on eno.vn only', () => {
    // The amended certificate (28/09/2026) moved eno.vn's legal representative to Nguyễn Quốc Lập; version 2 printed
    // Trần Văn Chương. Its archive pins that, gated to the marketplace: eno.forum's operator is another entity.
    const src = readFileSync(pageFile('regulations', V2), 'utf8')
    expect(src).toContain("const COMPANY = IS_MARKETPLACE ? { ...LIVE_COMPANY, legalRep: 'Trần Văn Chương', contentManager: 'Trần Văn Chương' } : LIVE_COMPANY")
    expect(src).toMatch(/COMPANY as LIVE_COMPANY/)
  })
  it('only these files read the legal representative or the content manager — any new archive reader must pin', () => {
    // An archive that read them live would name, after the 28/09/2026 change, a representative it never printed.
    const readers: string[] = []
    const walk = (dir: string) => {
      for (const name of readdirSync(dir)) {
        const f = join(dir, name)
        if (statSync(f).isDirectory()) walk(f)
        else if (/\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name) && /\.(legalRep|contentManager)\b/.test(readFileSync(f, 'utf8'))) readers.push(f.slice(ROOT.length + 1))
      }
    }
    walk(join(ROOT, 'src'))
    expect(readers.sort()).toEqual([
      'src/app/[lang]/contact/page.tsx', // live
      'src/app/[lang]/regulations/page.tsx', // live
      'src/app/[lang]/regulations/v10/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v11/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v12/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v13/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v14/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v15/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v2/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v3/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v4/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v5/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v6/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v7/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v8/page.tsx', // archive — pinned above
      'src/app/[lang]/regulations/v9/page.tsx', // archive — pinned above
      'src/app/md/privacy/route.ts', // live
      'src/components/marketplace/footer.tsx', // live
    ])
  })
  it('archives are noindex and canonical to themselves', () => {
    for (const [doc, v] of [['terms', V1], ['terms', V2], ['terms', V3], ['terms', V4], ['regulations', V1], ['regulations', V2], ['regulations', V3], ['regulations', V4], ['regulations', V5], ['regulations', V6], ['regulations', V7], ['regulations', V8], ['regulations', V9], ['regulations', V10], ['regulations', V11], ['regulations', V12], ['regulations', V13], ['regulations', V14], ['regulations', V15]] as const) {
      const src = readFileSync(pageFile(doc, v), 'utf8')
      expect(src, `${doc}/v${v}`).toContain('robots: { index: false, follow: true }')
      expect(src, `${doc}/v${v}`).toContain(`canonical: '/${doc}/v${v}'`)
    }
  })
})
