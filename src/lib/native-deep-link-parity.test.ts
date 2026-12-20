import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { canonicalAppPath } from './deep-link'
import attackTable from './deep-link-attack-table.json'

/**
 * ⛔ NO CI JOB COMPILES THE NATIVE SHELLS, so this is what keeps their deep-link validators and the web's in step
 * (speed plan item 11, 2026-10-17). AppDelegate.isRoutablePath (iOS) and MainActivity.isRoutablePath (Android) decide
 * which links reach the WebView at all; src/lib/deep-link.ts canonicalAppPath decides again on the web. All three refuse
 * the same prefixes, check every decoded spelling, decode leniently and fail closed — a drift compiles fine and shows
 * only on a device, or never (GHSA-rvm3-566m-v7fv: a path under "/_" reaches Capacitor's HTTP proxy on ≤8.4.2).
 * It also pins Capacitor itself: 8.4.3 carries the complete fix, 8.5.x is deferred (#8623 double safe-area padding on
 * Android ≤14 with our CSS) — a caret range would float to 8.5.x on the next install without anyone deciding it.
 * ⚠️ This reads the native code; it cannot run it. `node scripts/native-deep-link-check.mjs` EXECUTES both validators
 * (swift + a JDK, macOS) against the attack table — run it before every native release.
 */
const ROOT = join(__dirname, '..', '..')
const read = (path: string) => readFileSync(join(ROOT, path), 'utf8')

/** The body of the first `<signature> … { … }` block found after `marker` (brace-matched). */
const block = (src: string, marker: string): string => {
  const start = src.indexOf(marker)
  if (start < 0) throw new Error(`${marker} not found`)
  const open = src.indexOf('{', start)
  let end = open
  for (let depth = 0; end < src.length; end++) {
    if (src[end] === '{') depth++
    else if (src[end] === '}' && --depth === 0) break
  }
  return src.slice(open, end + 1)
}

const swift = read('ios/App/App/AppDelegate.swift')
const java = read('android/app/src/main/java/vn/eno/app/MainActivity.java')

const shells = [
  {
    name: 'iOS AppDelegate',
    path: block(swift, 'private static func isRoutablePath('),
    spelling: block(swift, 'private static func isRoutableSpelling('),
    prefix: 'hasPrefix',
    decoder: 'decodedLeniently(probe)',
    strictDecoder: 'removingPercentEncoding',
  },
  {
    name: 'Android MainActivity',
    path: block(java, 'private static boolean settlesRoutable('),
    spelling: block(java, 'private static boolean isRoutableSpelling('),
    prefix: 'startsWith',
    decoder: 'decodedLeniently(probe)',
    strictDecoder: 'URLDecoder',
  },
]

describe.each(shells)('$name deep-link validator', ({ path, spelling, prefix, decoder, strictDecoder }) => {
  it('refuses the prefixes canonicalAppPath refuses: /_ (framework), // (origin escape), /auth, /signin', () => {
    for (const p of ['/_', '//', '/auth', '/signin']) expect(spelling).toContain(`lower.${prefix}("${p}")`)
  })

  it('refuses dot segments and parser-splitting characters', () => {
    expect(spelling).toContain('hasParserSplitChars(spelling)')
    expect(spelling).toMatch(/"\.\."/)
  })

  it('checks EVERY spelling, decodes leniently, and fails closed when the path never settles', () => {
    // Each round checks the current spelling before decoding it again…
    expect(path.indexOf('isRoutableSpelling(probe)')).toBeGreaterThan(-1)
    expect(path.indexOf('isRoutableSpelling(probe)')).toBeLessThan(path.indexOf(decoder))
    // …with a decoder that never gives up on the whole string (a `%ZZ` must not hide the readable `%5F` beside it)…
    expect(path).not.toContain(strictDecoder)
    // …and a path still changing after the last round is refused, not waved through.
    expect(path).toMatch(/return false;?\s*\}$/)
  })
})

describe('Android: a path meets two decoders, and must settle routable under both', () => {
  it('isRoutablePath runs the Chromium-style chain AND the Uri.decode chain', () => {
    expect(block(java, 'private static boolean isRoutablePath(')).toMatch(/settlesRoutable\(rawPath, true\) && settlesRoutable\(rawPath, false\)/)
    expect(block(java, 'private static boolean settlesRoutable(')).toContain('chromium ? decodedLeniently(probe) : Uri.decode(probe)')
  })
})

describe('…and the web validator gives the same answer on every row of the shared attack table', () => {
  // The native validators run the same rows in scripts/native-deep-link-check.mjs (they need swift and a JDK).
  it.each(attackTable.cases)('$path → routable $routable ($why)', ({ path, routable }) => {
    expect(canonicalAppPath(path, { blockAuthPaths: true }) !== null).toBe(routable)
  })
})

/**
 * GHSA-rvm3-566m-v7fv (critical, 2026-10-05): a frame navigation to the internal HTTP proxy path loaded remote content at the
 * app's own origin. Fixed in 8.4.3 / 8.5.1; the 9.x line carries a broader guard (checked 2026-12-20 in 9.2.0's source: iOS
 * WebViewDelegationHandler cancels any navigation where CapacitorBridge.isInternalProxyPath is true, file proxy included; Android
 * WebViewLocalServer refuses an internal proxy path unless it is a sub-resource at the app's origin). Capacitor 9 builds the iOS
 * runtime from the npm install (CapApp-SPM/symlinks/capacitor-ios → node_modules/@capacitor/ios), so the npm pin IS the Swift pin.
 */
describe('Capacitor is pinned to a release that carries the GHSA-rvm3-566m-v7fv fix', () => {
  // The release whose source was read for the fix (2026-12-20). Moving it means reading the new release's guards first.
  const CHECKED = '9.2.0'
  it(`package.json pins core, ios and android to exactly ${CHECKED} — no range that could float`, () => {
    const deps = JSON.parse(read('package.json')).dependencies as Record<string, string>
    for (const name of ['@capacitor/core', '@capacitor/ios', '@capacitor/android']) expect(deps[name], name).toBe(CHECKED)
  })

  it('the INSTALLED @capacitor/ios is that release — iOS compiles whatever node_modules holds', () => {
    expect(JSON.parse(read('node_modules/@capacitor/ios/package.json')).version).toBe(CHECKED)
  })

  it('iOS builds Capacitor from that npm install, not from a git tag that could drift from it', () => {
    const manifest = read('ios/App/CapApp-SPM/Package.swift')
    expect(manifest).toContain('.package(name: "capacitor-ios", path: "symlinks/capacitor-ios")')
    expect(manifest).not.toContain('capacitor-swift-pm')
    const resolved = JSON.parse(read('ios/App/App.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved'))
    expect((resolved.pins as { identity: string }[]).map((p) => p.identity)).not.toContain('capacitor-swift-pm')
  })
})
