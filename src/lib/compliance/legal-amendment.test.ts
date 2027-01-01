import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { AMENDED, LEGAL_AMENDMENT, MIN_NOTICE_DAYS, PROHIBITED_AMENDED, PROHIBITED_AMENDMENT, REGULATIONS_AMENDED, REGULATIONS_AMENDMENT, amendmentDatesProblem, dateEn, dateVi, daysBetween } from './legal-amendment'

const ROOT = join(__dirname, '..', '..', '..')

describe('legal-amendment', () => {
  it('the amendments typed in the module pass their own rule', () => {
    expect(amendmentDatesProblem(LEGAL_AMENDMENT)).toBeNull()
    expect(amendmentDatesProblem(REGULATIONS_AMENDMENT)).toBeNull()
    expect(amendmentDatesProblem(PROHIBITED_AMENDMENT)).toBeNull()
  })

  // Civil Code 2015 Art 147–148: the publication day is not counted, so "at least 5 days" needs the
  // in-force date to be at least publication + 6 calendar days — THE DEFAULT for every amendment.
  it('by default leaves at least the promised notice, with the publication day not counted', () => {
    expect(MIN_NOTICE_DAYS).toBe(5)
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-10-07' })).toBeNull()
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-10-06' })).toMatch(/only 5 day\(s\)/)
    // Across a month and a year boundary — calendar days, not string arithmetic.
    expect(amendmentDatesProblem({ published: '2026-12-29', inForce: '2027-01-04' })).toBeNull()
    expect(amendmentDatesProblem({ published: '2026-12-29', inForce: '2027-01-03' })).not.toBeNull()
  })

  it('allows EQUAL dates only for an owner-decided immediate amendment', () => {
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-10-01' })).toMatch(/only 0 day\(s\)/)
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-10-01', immediate: true })).toBeNull()
    // immediate means "in force the day it is published" — never a later date, and never an earlier one.
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-10-07', immediate: true })).toMatch(/must equal published/)
    expect(amendmentDatesProblem({ published: '2026-10-01', inForce: '2026-09-30', immediate: true })).toMatch(/must equal published/)
  })

  // ⛔ Owner, 2026-11-29 ("remove eno.forum mentions from eno.vn everywhere"; asked when it should take effect: "Immediately
  // (Recommended)"). The Terms' version 5 (the `related` section, which named eno.forum, withdrawn) re-uses the record as an
  // IMMEDIATE amendment — in force on its publication day, no window, no announcement: the 2026-10-01, 2026-10-07 and
  // 2026-11-25 precedents. The window tests elsewhere run on fixtures.
  it('the Terms’ version 5 is immediate: published and in force 29/11/2026', () => {
    expect(LEGAL_AMENDMENT).toEqual({ published: '2026-11-29', inForce: '2026-11-29', immediate: true })
    expect(AMENDED).toEqual({ publishedVi: '29/11/2026', publishedEn: '29 November 2026', inForceVi: '29/11/2026', inForceEn: '29 November 2026' })
  })

  // ⛔ Owner, 2026-11-25: "update legal pages no need to warn users". The Terms' version 4 (the availability check withdrawn)
  // held the record before version 5; its dates are literals in legal-archive.ts now, where its change note and the
  // archives read them.
  it('the Terms’ version 4 keeps its dates, as literals: published and in force 25/11/2026', async () => {
    const { TERMS_V3_SUPERSEDED, TERMS_V3_SUPERSEDED_BY } = await import('./legal-archive')
    expect(TERMS_V3_SUPERSEDED_BY).toEqual({ version: '4', published: '2026-11-25', inForce: '2026-11-25' })
    expect(TERMS_V3_SUPERSEDED.inForceVi).toBe('25/11/2026')
    expect(TERMS_V3_SUPERSEDED.inForceEn).toBe('25 November 2026')
  })

  // ⛔ Owner, 2026-10-07: "Immediately (Recommended)". The Terms' version 3 (App Store Guideline 1.2 — D8) held the record
  // before version 4; its dates are literals in legal-archive.ts now, where its change note and the archives read them.
  it('the Terms’ version 3 keeps its dates, as literals: published and in force 07/10/2026', async () => {
    const { TERMS_V2_SUPERSEDED, TERMS_V2_SUPERSEDED_BY } = await import('./legal-archive')
    expect(TERMS_V2_SUPERSEDED_BY).toEqual({ version: '3', published: '2026-10-07', inForce: '2026-10-07' })
    expect(TERMS_V2_SUPERSEDED.inForceVi).toBe('07/10/2026')
    expect(TERMS_V2_SUPERSEDED.inForceEn).toBe('7 October 2026')
  })

  // ⛔ Owner, 2026-10-01: "just change now we dont have users so its safe to implement just new terms no
  // need for announcement". The October 2026 amendment was in force from its publication day — its dates
  // now literals in legal-archive.ts, where every text it dated and version 3 did not change reads them.
  it('the October 2026 amendment keeps its dates, as literals: published and in force 01/10/2026', async () => {
    const { V1_SUPERSEDED, V1_SUPERSEDED_BY } = await import('./legal-archive')
    expect(V1_SUPERSEDED_BY).toEqual({ version: '2', published: '2026-10-01', inForce: '2026-10-01' })
    expect(V1_SUPERSEDED.inForceVi).toBe('01/10/2026')
    expect(V1_SUPERSEDED.inForceEn).toBe('1 October 2026')
  })

  // ⛔ A Terms-only amendment re-dates the Terms and /privacy only. Every other text the October amendment dated
  // reads its literals now (legal-archive.ts V1_SUPERSEDED): a page still importing LEGAL_AMENDMENT or AMENDED
  // would print 7 or 13 October for an October-1 change (/returns, /regulations, the archives). /prohibited reads
  // its own record since 2026-10-14 (PROHIBITED_AMENDMENT, below).
  // So the readers are a closed list — a new one is a decision about which amendment dates it.
  it('is read by exactly the texts and machinery the Terms’ newest amendment dates', () => {
    const readers: string[] = []
    const walk = (dir: string) => {
      for (const name of readdirSync(join(ROOT, dir))) {
        const rel = `${dir}/${name}`
        if (statSync(join(ROOT, rel)).isDirectory()) { if (name !== 'generated') walk(rel); continue }
        if (!/\.tsx?$/.test(name) || /\.test\.tsx?$/.test(name)) continue
        for (const m of readFileSync(join(ROOT, rel), 'utf8').matchAll(/import\s*\{([^}]*)\}\s*from\s*'(?:@\/lib\/compliance|\.)\/legal-amendment'/g)) {
          if (/\b(LEGAL_AMENDMENT|AMENDED)\b/.test(m[1])) readers.push(rel)
        }
      }
    }
    walk('src')
    expect(readers.sort()).toEqual([
      'src/app/[lang]/privacy/page.tsx', // "Last updated" — versions 3, 4 and 5 changed /privacy
      'src/app/[lang]/terms/page.tsx',
      'src/app/md/terms/route.ts',
      'src/components/marketplace/tos-change-notice.tsx', // the strip
      'src/lib/compliance/legal-amendment-notice.ts', // the bell notice
      'src/lib/compliance/legal-archive.ts', // TERMS_V4_SUPERSEDED_BY — /terms/v4's banner
      'src/lib/site-legal.ts', // the runtime switch
    ])
  })

  // The strip is the announcement; an immediate amendment has none, a windowed one must have it. A source
  // check, because the mount is one line in providers.tsx that nothing else would notice missing. Two records
  // can have a window now — the Terms' and /prohibited's (2026-10-14) — so the strip is mounted while either does.
  it('mounts the site-wide strip exactly when some amendment has a notice window', () => {
    // Comments out first (the providers.tsx note names the component), then ANY JSX use counts as a
    // mount: `<TosChangeNotice/>`, with props, or conditional (`{x && <TosChangeNotice />}`).
    const providers = readFileSync(join(ROOT, 'src/app/[lang]/providers.tsx'), 'utf8')
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/^\s*\/\/.*$/gm, '')
    const mounted = /<TosChangeNotice\b/.test(providers)
    const windowed = !LEGAL_AMENDMENT.immediate || !PROHIBITED_AMENDMENT.immediate
    expect(mounted, windowed
      ? 'an amendment with a notice window must be announced: mount <TosChangeNotice /> in providers.tsx'
      : 'immediate amendments announce nothing: remove <TosChangeNotice /> from providers.tsx').toBe(windowed)
  })

  it('formats both languages from the one ISO date', () => {
    expect(dateVi('2026-10-07')).toBe('07/10/2026')
    expect(dateEn('2026-10-07')).toBe('7 October 2026')
    expect(AMENDED.inForceVi).toBe(dateVi(LEGAL_AMENDMENT.inForce))
    expect(AMENDED.publishedEn).toBe(dateEn(LEGAL_AMENDMENT.published))
    expect(REGULATIONS_AMENDED.inForceVi).toBe(dateVi(REGULATIONS_AMENDMENT.inForce))
    expect(REGULATIONS_AMENDED.publishedEn).toBe(dateEn(REGULATIONS_AMENDMENT.published))
    expect(PROHIBITED_AMENDED.inForceVi).toBe(dateVi(PROHIBITED_AMENDMENT.inForce))
    expect(PROHIBITED_AMENDED.publishedEn).toBe(dateEn(PROHIBITED_AMENDMENT.published))
    expect(() => dateVi('07/10/2026')).toThrow()
  })

  // ⛔ Owner, 2026-10-28 (AskUserQuestion → "Immediately (Recommended)"): the Quy chế's version 4 (Article 14 — the home
  // page shows only listings contacted through the platform) follows the 5 Oct and 15 Oct precedents: in force the day it is
  // published, no window, no announcement. A Quy chế-only amendment: the Terms' record keeps its dates. (Version 3,
  // 05/10/2026 — owner: "apply best recommended" — was the record's previous use; its dates are literals in
  // legal-archive.ts V2_SUPERSEDED_BY now.)
  // ⛔ Owner, 2026-11-25 ("update legal pages no need to warn users"): the record was the Quy chế's version 6 (Article 7's free
  // availability check withdrawn), shipped in the same deploy as the Terms' version 4; its dates are literals since.
  // ⛔ Owner, 2026-11-29 ("remove eno.forum mentions from eno.vn everywhere"; "Immediately (Recommended)"): the record was the
  // Quy chế's version 7 (Article 2's affiliation paragraph withdrawn), shipped in the same deploy as the Terms' version 5; its
  // dates are literals since.
  // ⛔ Owner, 2026-11-29 (Google AdSense — "Only with Advertising consent (Recommended)"; asked when: "Immediate, same as today
  // (Recommended)"): the record was the Quy chế's version 8 (Article 14), a Quy chế-only amendment; its dates are literals since.
  // ⛔ Owner, 2026-11-30 ("no need to ask just serve everyone"): the record was the Quy chế's version 9 (Article 14 — Google's ads
  // for every website visitor), immediate like version 8 and ON VERSION 8'S DAY — the first same-day successor; its dates are
  // literals since.
  // ⛔ Owner, 2026-11-30 ("ios and android apps next they should show ads too"; legal "Immediate"): the record was the Quy chế's
  // version 10 (Article 14 — Google's ads in the eno apps too), immediate and ON THE SAME DAY AGAIN; its dates are literals since.
  // ⛔ Owner, 2026-11-30 ("… no more than 1 ad per 10 products scrolled" → "a 2-card-wide native ad card"): the record is the
  // Quy chế's version 11 (Article 14 — the feeds' native ad placements), immediate and ON THE SAME DAY ONCE MORE, so it is held
  // to "on or after" versions 8 to 10, strictly after every version before them. The Terms' record keeps version 5's day.
  // ⛔ Owner, 2026-12-02 ("make it a year only info no photos" → "same day"): the record is the Quy chế's version 12 (Articles 4 and
  // 13 — retention), immediate, on its own later day; version 11's dates are literals since.
  // ⛔ Owner, 2026-12-03 ("also double the frequency of adds", "look for more creative places to place ads"): the record is the Quy
  // chế's version 13 (Article 14), immediate (the owner, asked: "1 yes"), on its own later day; version 12's dates are literals
  // since.
  // ⛔ Owner, 2026-12-08 ("both go now"): the record is the Quy chế's version 14 (Articles 6 and 7 — who may review a seller),
  // immediate — the timing is to be confirmed with the owner before the deploy — on its own later day; version 13's dates are
  // literals since.
  // Since 2027-01-01 it is version 16 (Article 14: fewer of Google's ads in the feeds; version 15 was the same day); their dates are literals.
  describe('the Quy chế’s own amendment record (version 16, REGULATIONS_AMENDMENT)', () => {
    it('is immediate: published and in force on one day, after every version before it', async () => {
      const { V1_SUPERSEDED_BY, V2_SUPERSEDED_BY, V3_SUPERSEDED_BY, V4_SUPERSEDED_BY, V5_SUPERSEDED_BY, V6_SUPERSEDED_BY, V7_SUPERSEDED_BY, V8_SUPERSEDED_BY, V9_SUPERSEDED_BY, V10_SUPERSEDED_BY, V11_SUPERSEDED_BY, V12_SUPERSEDED_BY, V13_SUPERSEDED_BY } = await import('./legal-archive')
      expect(REGULATIONS_AMENDMENT.immediate).toBe(true)
      expect(REGULATIONS_AMENDMENT.inForce).toBe(REGULATIONS_AMENDMENT.published)
      expect(REGULATIONS_AMENDMENT.published > V1_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V2_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V3_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V4_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V5_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V6_SUPERSEDED_BY.published).toBe(true)
      // Version 8 (30/11/2026): the same day is allowed — version 9 shipped on it — an earlier one never.
      expect(REGULATIONS_AMENDMENT.published >= V7_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.inForce >= V7_SUPERSEDED_BY.inForce).toBe(true)
      // Version 9 (30/11/2026): the same again — version 10 shipped on it too.
      expect(REGULATIONS_AMENDMENT.published >= V8_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.inForce >= V8_SUPERSEDED_BY.inForce).toBe(true)
      // Version 10 (30/11/2026): the same once more — version 11 shipped on it too.
      expect(REGULATIONS_AMENDMENT.published >= V9_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.inForce >= V9_SUPERSEDED_BY.inForce).toBe(true)
      // Versions 11 (30/11/2026), 12 (02/12/2026) and 13 (03/12/2026): strictly before this one.
      expect(REGULATIONS_AMENDMENT.published > V10_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V11_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V12_SUPERSEDED_BY.published).toBe(true)
      expect(REGULATIONS_AMENDMENT.published > V13_SUPERSEDED_BY.published).toBe(true)
      // The placeholder the deployer replaces with the real deploy day (the gate holds it there).
      expect(REGULATIONS_AMENDMENT.published).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    })

    // Two records, two days: the Quy chế's versions 8 to 11 are Quy chế-only amendments, so the record moved on alone; the
    // Terms' version 5 keeps the day it shipped with the Quy chế's version 7 (29/11/2026, legal-archive.ts V6_SUPERSEDED_BY's
    // literal). Versions 8's to 10's own days are V7_SUPERSEDED_BY's to V9_SUPERSEDED_BY's literals now — this record's day.
    it('is its own record, on its own day, while the Terms keep version 5’s', async () => {
      const { V6_SUPERSEDED_BY, V7_SUPERSEDED_BY, V8_SUPERSEDED_BY, V9_SUPERSEDED_BY } = await import('./legal-archive')
      expect(REGULATIONS_AMENDMENT).toEqual({ published: '2027-01-01', inForce: '2027-01-01', immediate: true })
      expect(LEGAL_AMENDMENT).toEqual({ published: '2026-11-29', inForce: '2026-11-29', immediate: true })
      expect(V6_SUPERSEDED_BY).toEqual({ version: '7', published: LEGAL_AMENDMENT.published, inForce: LEGAL_AMENDMENT.inForce })
      expect(V7_SUPERSEDED_BY).toEqual({ version: '8', published: '2026-11-30', inForce: '2026-11-30' })
      expect(V8_SUPERSEDED_BY).toEqual({ version: '9', published: '2026-11-30', inForce: '2026-11-30' })
      expect(V9_SUPERSEDED_BY).toEqual({ version: '10', published: '2026-11-30', inForce: '2026-11-30' })
      expect(REGULATIONS_AMENDMENT).not.toBe(LEGAL_AMENDMENT)
    })

    // Versions 8 to 11 changed /legal/ranking in their deploys; version 12 (retention) did not; version 13 did; version 14 (who may
    // review a seller) does not, so the page kept version 13's day, a literal — until 2026-12-10's "Teachers and job posts" and
    // 2026-12-11's and 2026-12-22's search paragraphs, which changed the page with no amendment and so carry their own deploy day.
    // Version 15 (twice the places for Google's ads) changes the page again, on its own day.
    it('dates /legal/ranking with this amendment, which changes it', async () => {
      const { RANKING_DISCLOSURE_UPDATED } = await import('./ranking-disclosure')
      expect(RANKING_DISCLOSURE_UPDATED).toBe(REGULATIONS_AMENDMENT.published)
    })

    // ⚠️ The strip (tos-change-notice.tsx) and the bell notice (legal-amendment-notice.ts) read LEGAL_AMENDMENT
    // only. A Quy chế-only amendment WITH a window would therefore be announced by nothing — the very notice
    // Article 15 promises. Until they learn this record, it is immediate or it IS October's amendment.
    it('is never a windowed amendment the announcement machinery cannot see', () => {
      const sameAsTerms = REGULATIONS_AMENDMENT.published === LEGAL_AMENDMENT.published &&
        REGULATIONS_AMENDMENT.inForce === LEGAL_AMENDMENT.inForce &&
        REGULATIONS_AMENDMENT.immediate === LEGAL_AMENDMENT.immediate
      expect(REGULATIONS_AMENDMENT.immediate === true || sameAsTerms,
        'a windowed Quy chế-only amendment needs its own strip + bell notice first (tos-change-notice.tsx, legal-amendment-notice.ts)').toBe(true)
    })
  })

  // ⛔ Owner, 2026-10-14: "eno.vn's /prohibited gets the same visa rules (dated amendment, 5-day notice)". /prohibited's
  // OWN record — windowed, announced by the strip (eno.vn) and the bell — moving neither the Terms' switch nor the
  // Quy chế's record.
  describe('the /prohibited amendment (PROHIBITED_AMENDMENT)', () => {
    // ⛔ Owner, 2026-10-15 — the day it went live with a window to 21/10: "also remove this warning … apply from now
    // no need for warning". Immediate: in force on its publication day, nothing announced (no strip, no bell).
    it('is immediate since the owner’s “apply from now”: published and in force 15/10/2026', () => {
      expect(PROHIBITED_AMENDMENT).toEqual({ published: '2026-10-15', inForce: '2026-10-15', immediate: true })
      expect(amendmentDatesProblem(PROHIBITED_AMENDMENT)).toBeNull()
      expect(daysBetween(PROHIBITED_AMENDMENT.published, PROHIBITED_AMENDMENT.inForce)).toBe(0)
    })

    it('moves neither the Terms’ runtime switch nor the Quy chế’s record', () => {
      expect(LEGAL_AMENDMENT).toEqual({ published: '2026-11-29', inForce: '2026-11-29', immediate: true })
      expect(REGULATIONS_AMENDMENT).toEqual({ published: '2027-01-01', inForce: '2027-01-01', immediate: true })
      expect(PROHIBITED_AMENDMENT.published).not.toBe(LEGAL_AMENDMENT.published)
    })

    // A closed list, like LEGAL_AMENDMENT's: a new reader is a decision about which amendment dates it.
    it('is read by exactly /prohibited, eno.vn’s Article 17 entry, the strip and the bell', () => {
      const readers: string[] = []
      const walk = (dir: string) => {
        for (const name of readdirSync(join(ROOT, dir))) {
          const rel = `${dir}/${name}`
          if (statSync(join(ROOT, rel)).isDirectory()) { if (name !== 'generated') walk(rel); continue }
          if (!/\.tsx?$/.test(name) || /\.test\.tsx?$/.test(name)) continue
          for (const m of readFileSync(join(ROOT, rel), 'utf8').matchAll(/import\s*\{([^}]*)\}\s*from\s*'(?:@\/lib\/compliance|\.)\/legal-amendment'/g)) {
            if (/\b(PROHIBITED_AMENDMENT|PROHIBITED_AMENDED)\b/.test(m[1])) readers.push(rel)
          }
        }
      }
      walk('src')
      expect(readers.sort()).toEqual([
        'src/app/[lang]/prohibited/page.tsx',
        'src/app/[lang]/regulations/change-log.ts', // Article 17's entry for it (eno.vn)
        'src/components/marketplace/tos-change-notice.tsx',
        'src/lib/compliance/legal-amendment-notice.ts',
      ])
    })

    it('the strip announces it on eno.vn only, in the window the bell is sent in, linking the e-Visa section', () => {
      const strip = readFileSync(join(ROOT, 'src/components/marketplace/tos-change-notice.tsx'), 'utf8')
      expect(strip).toContain('IS_MARKETPLACE && noticeSendable(new Date(), PROHIBITED_AMENDMENT).ok')
      expect(strip).toContain('href={PROHIBITED_NOTICE_PATH}')
      expect(readFileSync(join(ROOT, 'src/app/[lang]/prohibited/page.tsx'), 'utf8')).toContain('<ContentSection id="visa-services"')
    })
  })
})
