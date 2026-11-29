import { readFileSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { AMENDED } from '@/lib/compliance/legal-amendment'
import { TOS_EFFECTIVE_AT, TOS_PREVIOUS_VERSION, TOS_VERSION } from '@/lib/site-legal'

/**
 * The machine-readable /terms summary: the version it names is the one IN FORCE at the request (the
 * one onboarding stamps), and the one clause it quotes is quoted, not paraphrased.
 */

/** A notice-window amendment (the dates 110295be shipped) — the default for the next one. */
const WINDOW = { published: '2026-10-01', inForce: '2026-10-07' } as const

async function markdownAt(at: number, amendment?: typeof WINDOW): Promise<string> {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(at)
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  if (amendment) {
    vi.doMock('@/lib/compliance/legal-amendment', async (importOriginal) => {
      const real = await importOriginal<typeof import('@/lib/compliance/legal-amendment')>()
      return { ...real, LEGAL_AMENDMENT: amendment, AMENDED: real.amendedDates(amendment) }
    })
  }
  const { GET } = await import('./route')
  return GET().text()
}

afterEach(() => {
  vi.doUnmock('@/lib/compliance/legal-amendment')
  vi.useRealTimers()
  vi.unstubAllEnvs()
})

describe('/terms as markdown', () => {
  // ⛔ The Terms' version 5 (the `related` section, which named eno.forum, withdrawn) is an IMMEDIATE amendment (owner,
  // 2026-11-29, asked: "Immediately (Recommended)"): in force from midnight Vietnam time on 29/11/2026, its publication day.
  it('names version 5 as in force since 29 November 2026 and links the version it replaced', async () => {
    expect(TOS_VERSION).toBe('5')
    for (const at of ['2026-11-29T00:00:00+07:00', '2026-11-29T18:00:00+07:00', '2026-12-05T00:00:00+07:00']) {
      const md = await markdownAt(Date.parse(at))
      expect(md, at).toContain(`Version in force: ${TOS_VERSION}, since 29 November 2026. The previous version, ${TOS_PREVIOUS_VERSION}, is published at https://eno.vn/terms/v${TOS_PREVIOUS_VERSION}.\n`)
      expect(md, at).toContain('https://eno.vn/terms/v4.')
      expect(md, at).not.toMatch(/takes effect on|remains in force/)
    }
  })

  // ⛔ Version 5 removed the `related` section (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere"): the
  // summary's list of what the full Terms cover follows the page, and names no other site.
  it('no longer lists related sites among the subjects, and names no eno.forum', async () => {
    const md = await markdownAt(TOS_EFFECTIVE_AT)
    expect(md).toContain('suspension and termination · governing law and disputes · how changes are announced.')
    expect(md).not.toMatch(/related sites|eno\.forum/i)
  })

  it('names the new version from the in-force instant', async () => {
    const md = await markdownAt(TOS_EFFECTIVE_AT)
    expect(md).toContain(`Version in force: ${TOS_VERSION}, since ${AMENDED.inForceEn}.`)
    expect(md).not.toContain('takes effect on')
  })

  it('with a notice window, names the PREVIOUS version as in force and when the new one takes effect', async () => {
    const md = await markdownAt(Date.parse('2026-10-06T23:59:59+07:00'), WINDOW)
    expect(md).toContain(`Version in force: ${TOS_PREVIOUS_VERSION}.`)
    expect(md).toContain(`Version ${TOS_VERSION} — the text now published at https://eno.vn/terms — was published on 1 October 2026 and takes effect on 7 October 2026`)
    // The text in force is published, not "write to us for a copy" (src/lib/compliance/legal-archive.ts).
    expect(md).toContain(`its text is published at https://eno.vn/terms/v${TOS_PREVIOUS_VERSION}.`)
    // The whole line, from the publication day on — the shape version 3 would have printed with its window.
    expect(await markdownAt(Date.parse('2026-10-01T18:00:00+07:00'), WINDOW)).toContain(`Version in force: ${TOS_PREVIOUS_VERSION}. Version ${TOS_VERSION} — the text now published at https://eno.vn/terms — was published on 1 October 2026 and takes effect on 7 October 2026; until then version ${TOS_PREVIOUS_VERSION} remains in force, and its text is published at https://eno.vn/terms/v${TOS_PREVIOUS_VERSION}.\n`)
    // …and from its in-force instant, the new version alone.
    const after = await markdownAt(Date.parse('2026-10-07T00:00:00+07:00'), WINDOW)
    expect(after).toContain(`Version in force: ${TOS_VERSION}, since 7 October 2026. The previous version, ${TOS_PREVIOUS_VERSION}, is published at https://eno.vn/terms/v${TOS_PREVIOUS_VERSION}.\n`)
    expect(after).not.toMatch(/takes effect on|remains in force/)
  })

  it('quotes the linked-listings definition word for word and points at the binding clause', async () => {
    const md = await markdownAt(TOS_EFFECTIVE_AT)
    expect(md).toContain('"Many listings on eno.vn are linked listings: copies, for reference, of listings published on another website')
    expect(md).toContain('https://eno.vn/terms#linked')
    // No restated obligations: the clause's later sentences are pointed at, never summarised.
    expect(md).not.toMatch(/labelled as ads|has not vetted|takes no payment/)

    // Source-level identity with /terms: the quoted template must open the `linked` section's English.
    const route = readFileSync('src/app/md/terms/route.ts', 'utf8')
    const quoted = /const LINKED_DEFINITION = `([^`]+)`/.exec(route)?.[1]
    expect(quoted).toBeTruthy()
    expect(readFileSync('src/app/[lang]/terms/page.tsx', 'utf8')).toContain(`en: \`${quoted} We import them`)
  })
})
