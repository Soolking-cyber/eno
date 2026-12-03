import { NextResponse } from "next/server";
import { IS_MARKETPLACE } from "@/lib/edition";

// NEVER PRERENDERED. APPLE_TEAM_ID is a RUNTIME env (eno-vn.env, read on a container recreate): a build-time
// prerender would bake today's 404 into the image and the owner's env write would change nothing. Same rule
// as src/app/api/indexnow-key/route.ts.
export const dynamic = "force-dynamic";

// Serves /.well-known/apple-app-site-association (via a rewrite in next.config.ts —
// the app router ignores dot-folders, so the file can't live under public/.well-known
// like assetlinks.json does).
//
// 404s until APPLE_TEAM_ID is set: Universal Links require a paid Apple Developer
// team, and serving an AASA with a bogus appID would make Apple's CDN cache a broken
// association against the domain. The owner sets the env once the team exists; until
// then iOS simply falls back to opening links in Safari, which is correct.
//
// ⛔ AND IT IS SERVED ON eno.vn ONLY — the marketplace edition. The iOS app renders
// https://eno.vn and ios/App/App/App.entitlements claims applinks:eno.vn alone (owner,
// 2026-10-06: "ship both with eno.vn"), so APPLE_TEAM_ID belongs in eno-vn.env. The services
// edition answers 404 even if its env carries the key: no eno.forum link may ever open the
// licensed company's app, and a forum association would only wait for someone to re-add a
// forum host to the entitlement.
//
// The components MIRROR the native routing contract (AppDelegate.isRoutablePath +
// native-bootstrap's canonicalAppPath): every first-party path deep-links into the app
// EXCEPT /auth and /signin. Enumerating a handful of prefixes (the old /listings, /c,
// /brands) silently dropped the primary shared surfaces — seller storefronts (/[handle])
// and profiles (/sellers/*) opened Safari instead of the installed app, even though every
// native handler was already ready to route them in-SPA. iOS evaluates `components` top to
// bottom and the FIRST match wins, so the excludes must precede the catch-all.
//
// /auth/* and /signin are DELIBERATELY excluded: the OAuth callback must always complete in
// the browser that started the flow — if Universal Links stole https://eno.vn/auth/callback
// into the native app, the Supabase session cookies would land in the wrong context and
// sign-in would silently fail. (The custom enovn://auth-callback hop is app-internal and
// unaffected by this file.)
// ⚠️ WS6 — NOT MIGRATED: CHURN. All four wrapper options would be empty — public (the caller is
// Apple's CDN, which has no session), no rate limit, no request body — so route() would add an
// import and a closure and change nothing. Two branches also could not survive it anyway: the
// unconfigured case is a BODYLESS `new NextResponse(null, { status: 404 })`, and the 200 carries
// `Cache-Control: public, max-age=3600`, which is what stops Apple re-fetching the association on
// every install. A plain-object return is always JSON and always header-less.
// (WS6 audit, 2026-08-06.)
export async function GET() {
  const team = process.env.APPLE_TEAM_ID;
  // Services edition: always 404 — see the ⛔ note at the top of this file.
  if (!team || !IS_MARKETPLACE) {
    return new NextResponse(null, { status: 404 });
  }
  // The shipped App Store bundle id must match this exactly; overridable so a
  // TestFlight/dev bundle can be associated without a code change.
  const bundle = process.env.APPLE_BUNDLE_ID || "vn.eno.app";
  return NextResponse.json(
    {
      applinks: {
        details: [
          {
            appIDs: [`${team}.${bundle}`],
            components: [
              // Excludes first (first match wins) — keep sign-in/OAuth in the browser. Globs are
              // PREFIX-style to match the native isRoutablePath (hasPrefix "/auth" | "/signin"):
              // `/auth*` (not `/auth/*`) so the bare `/auth` path is excluded too, not just
              // `/auth/callback` — otherwise a bare `/auth` would fall through to `/*` and open the app.
              { "/": "/auth*", exclude: true },
              { "/": "/signin*", exclude: true },
              // Framework paths stay in Safari too — defence in depth for GHSA-rvm3-566m-v7fv (Capacitor ≤8.4.2 proxies any
              // URL from /_capacitor_http_interceptor_ on the app's origin). The guard that counts is canonicalAppPath's
              // mayReachFrameworkPath, which also refuses the ENCODED spellings this literal glob may not match.
              { "/": "/_*", exclude: true },
              // The classroom is web-only (owner, 2026-10-29): its links (a teacher's invite in Zalo, a report email) open the
              // phone's browser, where it works — never the app, which only shows that it is not there yet
              // (classroom-app-notice.tsx). The voice guide's window (/concierge) lives inside a page, never as a link's target.
              // Public URLs carry no language segment (src/proxy.ts rewrites to /en|/vi inside; a public /vi/classroom
              // is a 404), so these two cover every classroom link.
              { "/": "/classroom*", exclude: true },
              { "/": "/concierge*", exclude: true },
              // "Remove ads" in the in-app browser (src/lib/preferred-source.ts): Google sends the reader back here, and the page must
              // stay in that browser — the app's own web view is refused by Google's sign-in.
              { "/": "/google-favorites*", exclude: true },
              // Everything else first-party deep-links into the app (storefronts, profiles,
              // dashboard, messages, post, listings, categories, brands …).
              { "/": "/*" },
            ],
          },
        ],
      },
    },
    {
      headers: {
        "Cache-Control": "public, max-age=3600",
      },
    }
  );
}
