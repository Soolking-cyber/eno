import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { isNativeVoiceUserAgent } from '@/lib/app-review-gates'

/**
 * ⛔ THE BINARY SAYS IT CAN HEAR ONLY WHEN IT CAN (owner, 2026-10-29: "also ios android apps add the live concierge to them
 * too"). The site opens the voice guide in an app only for a user agent carrying `EnoVoice/1` (app-review-gates.ts). That
 * token rides in capacitor.config.ts — so every binary built with it must also carry Android's RECORD_AUDIO (Capacitor
 * denies the WebView's microphone without it) and an iOS microphone purpose string that names the guide (App Store
 * 5.1.1(ii)). The three are held together here; a binary with the token and without either would open a guide that cannot
 * hear, or ask for the microphone in words that do not say why.
 */
const read = (p: string) => readFileSync(p, 'utf8')
const config = read('capacitor.config.ts')
const manifest = read('android/app/src/main/AndroidManifest.xml')
const strings = (p: string) => /"NSMicrophoneUsageDescription" = "([^"]*)";/.exec(read(p))?.[1] ?? ''
const plistMic = /<key>NSMicrophoneUsageDescription<\/key>\s*<string>([^<]*)<\/string>/.exec(read('ios/App/App/Info.plist'))?.[1] ?? ''

describe('the voice guide\'s capability token travels with the microphone it needs', () => {
  const ua = /appendUserAgent: '([^']*)'/.exec(config)?.[1] ?? ''

  it('the shells append EnoVoice/1 beside EnoNativeApp/1 — and the site reads that as a binary built for the guide', () => {
    // EnoAds/1 since 1.4 / versionCode 8 (2026-11-30): see the ads block at the end of this file.
    expect(ua).toBe('EnoNativeApp/1 EnoVoice/1 EnoAds/1')
    expect(isNativeVoiceUserAgent(`Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/130 Mobile Safari/537.36 ${ua}`)).toBe(true)
    expect(isNativeVoiceUserAgent(`Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 ${ua}`)).toBe(true)
  })

  it('⛔ every binary on the stores today (EnoNativeApp/1 alone) is not one — nor a browser, nor the shelved SwiftUI app, carrying the token (opus)', () => {
    expect(isNativeVoiceUserAgent('Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 EnoNativeApp/1')).toBe(false)
    expect(isNativeVoiceUserAgent('Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/130 Mobile Safari/537.36 EnoNativeApp/1')).toBe(false)
    expect(isNativeVoiceUserAgent('Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1 EnoVoice/1')).toBe(false)
    expect(isNativeVoiceUserAgent('Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 EnoNativeTabs/1 EnoVoice/1')).toBe(false)
  })

  it('Android declares both permissions Capacitor asks for (it denies the whole request unless both are granted), the microphone optional', () => {
    expect(manifest).toMatch(/<uses-permission android:name="android\.permission\.RECORD_AUDIO" \/>/)
    expect(manifest).toMatch(/<uses-permission android:name="android\.permission\.MODIFY_AUDIO_SETTINGS" \/>/)
    expect(manifest).toMatch(/<uses-feature android:name="android\.hardware\.microphone" android:required="false" \/>/)
  })

  it('iOS asks for the microphone naming the voice guide — and still the videos it was for (Info.plist = en.lproj)', () => {
    expect(plistMic).toContain('voice guide')
    expect(plistMic).toContain('teacher profile')
    expect(strings('ios/App/App/en.lproj/InfoPlist.strings')).toBe(plistMic)
    expect(strings('ios/App/App/vi.lproj/InfoPlist.strings')).toContain('trợ lý giọng nói')
    expect(strings('ios/App/App/vi.lproj/InfoPlist.strings')).toContain('hồ sơ giáo viên')
  })

  // 8 / 1.0.6 since 2026-11-30 (the website's ads: Google Mobile Ads SDK + EnoAds/1). 7 / 1.0.5 is on Play production (the
  // sideways-aware pull-to-refresh, 2026-11-23); 6 / 1.0.4 carried the voice guide's microphone; 5 was built and never
  // uploaded, so no build may name it again.
  it('Play: versionCode 8, 1.0.6 — after 7 / 1.0.5, never 5', () => {
    const gradle = read('android/app/build.gradle')
    expect(gradle).toMatch(/^\s*versionCode 8$/m)
    expect(gradle).toMatch(/^\s*versionName "1\.0\.6"$/m)
  })
})

describe('⛔ Android App Links never claim the classroom or the guide\'s window (the classroom is web-only)', () => {
  // The ONE filter that opens https links: its <data> merge into scheme × host × path, so its prefixes are what it claims.
  const appLinks = /<intent-filter android:autoVerify="true">([\s\S]*?)<\/intent-filter>/.exec(manifest)?.[1] ?? ''
  const prefixes = [...appLinks.matchAll(/android:pathPrefix="([^"]*)"/g)].map((m) => m[1])

  it('one verified filter claims web links — https on eno.vn, by path prefix only (codex: no other matcher, no other filter)', () => {
    expect(manifest.match(/<intent-filter android:autoVerify="true">/g)).toHaveLength(1)
    expect(appLinks).toContain('<data android:scheme="https" />')
    expect([...appLinks.matchAll(/android:host="([^"]*)"/g)].map((m) => m[1])).toEqual(['eno.vn'])
    expect(appLinks).not.toMatch(/android:(path|pathPattern|pathSuffix|pathAdvancedPattern)=/)
    expect(manifest.replace(appLinks, '')).not.toMatch(/android:scheme="https?"|android:host=/)
  })

  it('no path prefix matches /classroom or /concierge (a prefix is a STRING prefix: "/c" claimed both)', () => {
    expect(prefixes.length).toBeGreaterThan(0)
    for (const path of ['/classroom', '/classroom/join/AB12CD', '/concierge']) {
      expect(prefixes.filter((p) => path.startsWith(p)), path).toEqual([])
    }
  })

  it('the pages the old "/c" was kept for still open in the app: category pages (Vietnamese ones too), checkout, contact', () => {
    for (const path of ['/c/rentals', '/vi/c/rentals', '/checkout', '/contact', '/listings/abc', '/brands/apple']) {
      expect(prefixes.some((p) => path.startsWith(p)), path).toBe(true)
    }
  })
})

/**
 * ⛔ THE BINARY SAYS IT CAN SHOW ADS ONLY WHEN IT CAN (owner, 2026-11-30: "ios and android apps next they should show ads too" →
 * the website's AdSense slots, non-personalised, no tracking prompt). AdSense allows ads inside an app's web view only through
 * Google's WebView API for Ads: the app carries the Google Mobile Ads SDK and registers its web view. The site draws its slots
 * in an app only for a user agent carrying `EnoAds/1` — so every binary appending that token must also carry the SDK, a valid
 * AdMob app id and the registration of its ONE main web view. A token without them would ask Google for ads in an
 * unregistered web view (an AdSense policy breach); the registration without the token would show nothing.
 */
describe('the ads token travels with the SDK and the main web view\'s registration', () => {
  const ua = /appendUserAgent: '([^']*)'/.exec(config)?.[1] ?? ''
  const ADMOB_APP_ID = /^ca-app-pub-\d{16}~\d{10}$/
  const SAMPLE_APP_ID = 'ca-app-pub-3940256099942544~'
  const java = read('android/app/src/main/java/vn/eno/app/MainActivity.java')
  const gradle = read('android/app/build.gradle')
  const vc = read('ios/App/App/MainViewController.swift')
  const plist = read('ios/App/App/Info.plist')
  const pbx = read('ios/App/App.xcodeproj/project.pbxproj')
  const count = (s: string, needle: string) => s.split(needle).length - 1

  it('the shells append EnoAds/1, once', () => {
    expect(ua.split(' ').filter((t) => /^EnoAds\//.test(t))).toEqual(['EnoAds/1'])
  })

  it('Android: play-services-ads, the AdMob id from a gradle property that fails a bad build, and ONE registration in onCreate', () => {
    expect(gradle).toContain('implementation "com.google.android.gms:play-services-ads:$playServicesAdsVersion"')
    expect(read('android/variables.gradle')).toMatch(/^\s*playServicesAdsVersion = '25\.5\.0'$/m)
    expect(manifest).toMatch(/<meta-data\s+android:name="com\.google\.android\.gms\.ads\.APPLICATION_ID"\s+android:value="\$\{admobAppId\}" \/>/)
    expect(gradle).toContain('manifestPlaceholders = [admobAppId: admobAppId]')
    expect(gradle).toContain("def admobAppIdValid = admobAppId ==~ /^ca-app-pub-\\d{16}~\\d{10}$/")
    expect(gradle).toContain('throw new GradleException(')
    const id = /^ENO_ADMOB_APP_ID=(.*)$/m.exec(read('android/gradle.properties'))?.[1] ?? ''
    expect(id).toMatch(ADMOB_APP_ID)
    expect(count(java, 'MobileAds.registerWebView(')).toBe(1)
    expect(java).toContain('MobileAds.registerWebView(webView);')
    // Registered in onCreate, in the same turn as the EnoNative bridge — before the first document exists.
    expect(java).toMatch(/webView\.addJavascriptInterface\(new EnoNativeBridge\(\), "EnoNative"\);[\s\S]{0,400}?installAds\(webView\);/)
    expect(count(java, 'installAds(')).toBe(2) // the call and the method
  })

  it('iOS: GoogleMobileAds 13.13.0 pinned, the AdMob id a build setting that fails a bad Release, and ONE registration before the first load', () => {
    expect(pbx).toMatch(/repositoryURL = "https:\/\/github\.com\/googleads\/swift-package-manager-google-mobile-ads\.git";\s*requirement = \{\s*kind = exactVersion;\s*version = 13\.13\.0;/)
    expect(pbx).toContain('/* GoogleMobileAds in Frameworks */ = {isa = PBXBuildFile; productRef = ')
    const resolved = JSON.parse(read('ios/App/App.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved'))
    const pin = (resolved.pins as { identity: string; state: { version?: string } }[]).find((p) => p.identity === 'swift-package-manager-google-mobile-ads')
    expect(pin?.state.version).toBe('13.13.0')
    expect(plist).toMatch(/<key>GADApplicationIdentifier<\/key>\s*<string>\$\(ENO_ADMOB_APP_ID\)<\/string>/)
    const ids = [...pbx.matchAll(/ENO_ADMOB_APP_ID = "([^"]*)";/g)].map((m) => m[1])
    expect(ids).toHaveLength(2) // the App target's Debug and Release
    for (const id of ids) expect(id).toMatch(ADMOB_APP_ID)
    // The build phase runs first in the App target and fails EVERY configuration on an empty or malformed id: with the SDK
    // linked, an empty GADApplicationIdentifier crashes the app at launch (measured on the simulator), Debug included.
    expect(pbx).toMatch(/buildPhases = \(\s*\w+ \/\* Check AdMob app ID \*\/,\s*504EC3001FED79650016851F \/\* Sources \*\//)
    const script = /\/\* Check AdMob app ID \*\/ = \{[\s\S]*?shellScript = "((?:[^"\\]|\\.)*)";/.exec(pbx)?.[1] ?? ''
    expect(script).toContain(String.raw`grep -Eq '^ca-app-pub-[0-9]{16}~[0-9]{10}$'`)
    expect(script).toMatch(/exit 1\\n$/)
    expect(script).not.toContain('CONFIGURATION')
    expect(count(vc, 'MobileAds.shared.register(')).toBe(1)
    expect(vc).toContain('MobileAds.shared.register(wv)')
    expect(vc).toMatch(/private func installAds\(\) \{\s*guard let wv = webView else \{ return \}/)
    expect(plist).toContain('<string>cstr6suwn9.skadnetwork</string>') // Google's own SKAdNetwork id
  })

  it('⛔ non-personalised only: no tracking prompt, no tracking declared — and never Google\'s sample app id', () => {
    expect(plist).not.toContain('NSUserTrackingUsageDescription')
    expect(read('ios/App/App/PrivacyInfo.xcprivacy')).toMatch(/<key>NSPrivacyTracking<\/key>\s*<false\/>/)
    expect(vc).not.toContain('ATTrackingManager')
    for (const f of [gradle, read('android/gradle.properties'), manifest, pbx, plist, vc, java]) expect(f).not.toContain(SAMPLE_APP_ID)
  })
})

/**
 * ⛔ AN AD MUST NEVER REACH A NATIVE PLUGIN (1.4). WebKit hands every script message handler messages from EVERY frame, ad
 * iframes included, and Capacitor's `bridge` handler checks neither frame nor origin. So every handler the app installs answers
 * only the main frame at the app's own origin (MainViewController.swift AppMessageGate), and the ads refuse to start without it.
 */
describe('iOS: every script message handler answers only the app\'s own top-level page', () => {
  const vc = read('ios/App/App/MainViewController.swift')
  const shell = read('ios/App/App/EnoShell.swift')
  const sources = { 'MainViewController.swift': vc, 'EnoShell.swift': shell }

  it('Capacitor\'s handler is still named "bridge" — the name the gate swaps out', () => {
    const capacitor = read('node_modules/@capacitor/ios/Capacitor/Capacitor/WebViewDelegationHandler.swift')
    expect(capacitor).toContain('private let handlerName = "bridge"')
    expect(capacitor).toContain('contentController.add(self, name: handlerName)')
  })

  it('the gate replaces Capacitor\'s bridge handler with the gated proxy, first in capacitorDidLoad, and the ads need it', () => {
    expect(vc).toMatch(/override func capacitorDidLoad\(\) \{\s*installMessageGate\(\)/)
    expect(vc).toMatch(/ucc\.removeScriptMessageHandler\(forName: "bridge"\)\s*ucc\.add\(GatedBridgeHandler\(capacitorHandler\), name: "bridge"\)\s*messageGateInstalled = true/)
    expect(vc).toMatch(/private func installAds\(\) \{\s*guard let wv = webView else \{ return \}\s*guard messageGateInstalled else \{/)
    expect(vc).toMatch(/guard AppMessageGate\.allowsBridge\(message\) else \{ AppMessageGate\.refused\(message\); return \}\s*inner\?\.userContentController\(userContentController, didReceive: message\)/)
  })

  it('the rule: main frame only, https on the app\'s hosts at the default port — or, for the bridge only, Capacitor\'s local origin', () => {
    expect(vc).toMatch(/static func allowsApp\(_ message: WKScriptMessage\) -> Bool \{\s*let frame = message\.frameInfo\s*guard frame\.isMainFrame else \{ return false \}/)
    expect(vc).toContain('guard NavigationFailureFilter.appHosts.contains(host) else { return false }')
    expect(vc).toContain('return origin.protocol.lowercased() == "https" && (origin.port == 0 || origin.port == 443)')
    expect(vc).toMatch(/var hosts: Set<String> = \["eno\.vn", "www\.eno\.vn"\]\s*#if DEBUG/) // NavigationFailureFilter.appHosts
    expect(vc).toMatch(/static func allowsBridge\(_ message: WKScriptMessage\) -> Bool \{\s*if allowsApp\(message\) \{ return true \}\s*guard message\.frameInfo\.isMainFrame, let local = localOrigin,/)
    expect(vc).toContain('AppMessageGate.localOrigin = bridge?.config.localURL')
  })

  it('every handler body starts at the gate, or is a weak forwarder to one that does', () => {
    for (const [name, src] of Object.entries(sources)) {
      const bodies = [...src.matchAll(/didReceive message: WKScriptMessage\) \{\n((?:\s*\/\/[^\n]*\n)*)\s*([^\n]+)/g)].map((m) => m[2].trim())
      expect(bodies.length, name).toBeGreaterThan(0)
      for (const first of bodies) {
        expect(first.startsWith('guard AppMessageGate.') || first === 'target?.userContentController(userContentController, didReceive: message)', `${name}: ${first}`).toBe(true)
      }
    }
    // Every handler the app adds is one of these: the gated bridge proxy, or a weak forwarder to a gated receiver.
    const adds = Object.values(sources).flatMap((src) => [...src.matchAll(/\.add\((\w+)\((\w+)\), name: ([^)]+)\)/g)].map((m) => `${m[1]}(${m[2]}) ${m[3]}`))
    expect(adds.sort()).toEqual(['GatedBridgeHandler(capacitorHandler) "bridge"', 'WeakHandler(self) name', 'WeakScriptMessageHandler(self) "enoRefreshDone"'])
  })
})
