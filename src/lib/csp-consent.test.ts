import { readFileSync } from 'node:fs'
import ts from 'typescript'
import { describe, expect, it } from 'vitest'

/**
 * The CSP is also a consent control: a host it does not admit cannot track anyone, whatever a zone or a
 * tag manager injects. Cloudflare Web Analytics and the Meta pixel hosts were taken out on 2026-10-01
 * and must not drift back in.
 *
 * Reads the SOURCE (comments stripped), for the reason src/lib/image-config.test.ts gives: next.config.ts
 * evaluates the env and the edition machinery at load, so importing it per edition is its own hazard.
 */
// ⚠️ COMMENTS ARE STRIPPED BY TYPESCRIPT'S OWN PRINTER, NOT A REGEX (2026-10-17). A regex cannot tell a comment from
// `/*` inside `https://*.googleusercontent.com` or `listings/**`: it deleted everything up to the next `*/` — whole
// directives — so a host there escaped every check below (measured: a Meta pixel host added to img-src passed).
const code = ts
  .createPrinter({ removeComments: true })
  .printFile(ts.createSourceFile('next.config.ts', readFileSync('next.config.ts', 'utf8'), ts.ScriptTarget.Latest, true, ts.ScriptKind.TS))

describe('CSP — consent-relevant hosts', () => {
  it('⛔ Cloudflare Web Analytics is not admitted anywhere (its beacon runs before any consent answer)', () => {
    expect(code).not.toMatch(/cloudflareinsights/)
  })

  it('⛔ no Meta pixel host on EITHER edition — a paused GTM tag must not be one click from a pre-consent pixel', () => {
    // Nothing in the code loads the pixel; eno.forum's GTM container loads before any consent answer,
    // so admitting the pixel's script (connect.facebook.net) or its image beacon (www.facebook.com)
    // would let a tag switched on in the GTM console track visitors who have not answered.
    expect(code).not.toMatch(/connect\.facebook\.net/)
    expect(code).not.toMatch(/www\.facebook\.com/)
    expect(code).not.toMatch(/metaPixelHost/)
  })

  it('admits GA4\'s own collectors (971342f56) but never www.google.com — in the template or the fragment appended to it', () => {
    const connect = code.match(/`connect-src [^`]*`/)?.[0] ?? ''
    const gsi = code.match(/const gsiConnect = [^;]*;/)?.[0] ?? ''
    expect(connect).toContain('https://analytics.google.com')
    expect(connect).toContain('https://region1.analytics.google.com')
    expect(gsi).toContain('accounts.google.com/gsi/')
    // Neither the host nor a wildcard over it (`https://*.google.com` admits www.google.com too).
    for (const part of [connect, gsi]) expect(part).not.toMatch(/www\.google\.|\*\.google\./)
  })

  it('keeps Turnstile and Google Tag Manager (both still load)', () => {
    expect(code).toContain('https://challenges.cloudflare.com')
    expect(code).toContain('https://www.googletagmanager.com')
  })

  it('admits Microsoft Clarity\'s tag, script and collectors — and ⛔ never its ad cookie-sync pixel (img-src)', () => {
    const script = code.match(/const clarityScript = [^;]*;/)?.[0] ?? ''
    const connect = code.match(/const clarityConnect = [^;]*;/)?.[0] ?? ''
    expect(script).toContain('https://www.clarity.ms')
    expect(script).toContain('https://scripts.clarity.ms')
    expect(connect).toContain('https://*.clarity.ms')
    // Both script-src lines (enforced + report-only) take the ONE host list since 2026-11-30 (csp-script-hosts.test.ts).
    expect(code.match(/const scriptHosts = [^;]*;/)?.[0]).toMatch(/\+ clarityScript\b/)
    expect(code.match(/"script-src [^"]*" \+ scriptHosts/g)).toHaveLength(2)
    expect(code).toMatch(/`connect-src [^`]*` \+ clarityConnect/)
    const img = code.match(/`img-src [^`]*`/)?.[0] ?? ''
    expect(img).not.toMatch(/clarity|bing\.com/)
    expect(code).not.toMatch(/c\.bing\.com/)
  })
})

describe('Google AdSense (owner 2026-11-29; src/lib/adsense.ts)', () => {
  it('admits its exact hosts — the tag, its ad frames, Google\'s ad-quality checks — and still ⛔ never www.google.com in connect-src', () => {
    for (const host of ['https://pagead2.googlesyndication.com', 'https://tpc.googlesyndication.com', 'https://googleads.g.doubleclick.net', 'https://*.safeframe.googlesyndication.com', 'https://ep1.adtrafficquality.google', 'https://ep2.adtrafficquality.google']) {
      expect(code).toContain(host)
    }
    const adsenseConnect = code.match(/const adsenseConnect = "([^"]*)"/)?.[1] ?? ''
    expect(adsenseConnect).not.toMatch(/www\.google\.|\*\.google\b/)
    expect(code).toMatch(/connect-src[^\n]*adsenseConnect/)
    expect(code.match(/const adsenseFrame = "([^"]*)"/)?.[1]).toContain('https://www.google.com')
  })
})
