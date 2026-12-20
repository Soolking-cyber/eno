import { describe, expect, it } from 'vitest'
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'

/**
 * ⛔ GUARDS FOR THE HIDDEN `[lang]` SEGMENT (src/proxy.ts). Each failure below is SILENT in production:
 * nothing errors, a page just stays stale, a route 404s, or eno.vn serves words it may not.
 */

function codeFiles(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === 'generated' || name.startsWith('.')) continue
    const full = join(dir, name)
    if (statSync(full).isDirectory()) codeFiles(full, out)
    else if (/\.(ts|tsx)$/.test(name) && !/\.test\.tsx?$/.test(name)) out.push(full)
  }
  return out
}

describe('the [lang] segment', () => {
  it('⛔ no bare revalidatePath() outside the helper — it would purge a path no cached page has', () => {
    const offenders = codeFiles('src')
      .filter((f) => !f.endsWith('src/lib/revalidate-lang.ts'))
      .flatMap((f) => readFileSync(f, 'utf8').split('\n').map((line, i) => ({ f, i: i + 1, line })))
      .filter(({ line }) => /\brevalidatePath\s*\(/.test(line.replace(/\/\/.*$/, '')) && !/^\s*\*/.test(line))
      .map(({ f, i }) => `${f}:${i}`)
    expect(offenders, 'use revalidatePublicPath() from @/lib/revalidate-lang').toEqual([])
  })

  it('every page tree lives under [lang]; only route handlers and metadata stay at the root', () => {
    // `sitemaps` holds only `.xml` route handlers (/sitemaps/pages.xml, /sitemaps/listings-<k>.xml):
    // every URL under it has a dot, which proxy.ts's matcher already excludes, so no page is lost.
    // `hcmc-rent-index.csv` is the rent index's data file — a dotted route handler, like robots.txt — and
    // `hcmc-teacher-cost-pay-index.csv` the Teacher Cost & Pay Index's (D1), the same shape.
    // `og` holds only `.png` route handlers, like `sitemaps` its `.xml` ones: the teach guides' and the hand-written guides' cards
    // (/og/teach-in-vietnam/<slug>/1200x630.png, /og/guide/<slug>/1200x675.png; src/lib/teach-guides/share-cards.ts, src/lib/guide-cards.ts)
    // and the drawing they share (src/app/og/share-card-draw.tsx, no route); the matcher skips `og/` itself too.
    // `webmcp.js` is the WebMCP script's route handler (src/lib/webmcp-script.ts) — dotted, so the matcher skips it too.
    // `ask` is NLWeb's POST /ask handler (src/app/ask/route.ts) — excluded from the matcher by name, like `app`.
    // `schemamap.xml` and `schema-feed.jsonl` are dotted route handlers like robots.txt: the NLWeb Schema Feeds pair (owner, 2026-11-18).
    // `ads.txt` is AdSense's sellers file (src/app/ads.txt/route.ts, owner 2026-11-27) — a dotted route handler like robots.txt.
    // `app-ads.txt` is the same for the apps' ad inventory (src/app/app-ads.txt/route.ts, owner 2026-11-30).
    // `iphone-prices-vietnam.csv` is the iPhone asking-price data file (src/app/iphone-prices-vietnam.csv/route.ts, 2026-12-11), dotted like the rent index's.
    const ALLOWED = new Set(['[lang]', 'api', 'app', 'ask', 'md', 'llms.txt', 'ads.txt', 'app-ads.txt', 'webmcp.js', 'openapi.json', 'robots.txt', 'sitemap.xml', 'schemamap.xml', 'schema-feed.jsonl', 'feed.xml', 'sitemaps', 'hcmc-rent-index.csv', 'hcmc-teacher-cost-pay-index.csv', 'iphone-prices-vietnam.csv',
      'manifest.ts', 'icon.svg', 'icon1.png', 'icon2.png', 'apple-icon.png', 'favicon.ico', 'global-error.tsx', 'globals.css', 'listing-images', 'og'])
    const extra = readdirSync('src/app').filter((n) => !ALLOWED.has(n))
    // A new root entry either belongs under [lang] (a page) or must be excluded in proxy.ts's matcher.
    expect(extra).toEqual([])
  })

  it('⛔ the Vietnamese dictionary that rides every vi page carries no visa, itinerary or PayPal wording', () => {
    // It is serialised into the HTML of the vi variant on BOTH editions, so eno.vn would publish it in page source.
    const src = readFileSync('src/generated/vi-overrides.ts', 'utf8')
    const hits = src.split('\n').filter((l) => /visa|itinerar|paypal|thị thực|lịch trình|hộ chiếu|xuất nhập cảnh/i.test(l))
    expect(hits).toEqual([])
  })
})
