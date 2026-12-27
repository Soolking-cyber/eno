// Texts and lists that rust/crates read from the files of rust/contract: each is what the TypeScript itself answers or holds.
import type { WithPrivate } from './stubs'

/** `/robots.txt`, with the site's address left open, a line of the body each. */
async function robotsTxt() {
  const had = process.env.NEXT_PUBLIC_APP_URL
  process.env.NEXT_PUBLIC_APP_URL = '{SITE_ORIGIN}' // the route reads it when it is loaded, so nothing may import it before this
  const { GET } = await import('../../../src/app/robots.txt/route')
  if (had === undefined) delete process.env.NEXT_PUBLIC_APP_URL
  else process.env.NEXT_PUBLIC_APP_URL = had
  return { lines: (await GET().text()).split('\n') }
}

/** `GET /pricing.md` as the route gives it, with the site's address left open. */
async function pricing() {
  const { GET } = await import('../../../src/app/md/pricing/route')
  const { SITE_ORIGIN } = await import('../../../src/app/md/markdown-response')
  const res = GET()
  return { status: res.status, headers: Object.fromEntries(res.headers), body: (await res.text()).replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}') }
}

/** `GET /auth.md`, with the site's and the MCP server's address left open. */
async function authDocument() {
  const { GET } = await import('../../../src/app/md/auth/route')
  const { SITE_ORIGIN } = await import('../../../src/app/md/markdown-response')
  const { MCP_RESOURCE } = await import('../../../src/lib/api/oauth-grant')
  const res = await GET()
  const body = (await res.text()).replaceAll(MCP_RESOURCE, '{MCP_RESOURCE}').replaceAll(SITE_ORIGIN, '{SITE_ORIGIN}')
  return { status: res.status, headers: Object.fromEntries(res.headers), body }
}

/** The home banner's slides, with what the apps get of them (GET /api/native/promo-slides). */
async function promoSlides() {
  const { PROMO_SLIDES } = await import('../../../src/lib/promo-slides')
  return PROMO_SLIDES.map(({ key, href, art }) => ({ key, href, art: art ? { mobile: art.mobile, alt: art.alt, altVi: art.altVi, partner: art.partner } : null }))
}

/** The words of the page at `/app`, a row for each language. */
async function appPage() {
  const route = await import('../../../src/app/app/route') as unknown as WithPrivate
  const copy = route.__contract.COPY as Record<string, { title: string; body: string }>
  return Object.entries(copy).map(([code, { title, body }]) => ({ code, title, body }))
}

/** Answers that depend on nothing in the request and that Rust builds itself: a test there holds its answer to these. */
async function fixedAnswers() {
  const routes = {
    '/ads.txt': await import('../../../src/app/ads.txt/route'),
    '/app-ads.txt': await import('../../../src/app/app-ads.txt/route'),
    '/schemamap.xml': await import('../../../src/app/schemamap.xml/route'),
  }
  const out: Record<string, { status: number; headers: Record<string, string>; body: string }> = {}
  for (const [path, { GET }] of Object.entries(routes)) {
    if (GET.length) throw new Error(`${path}: GET reads the request, so its answer is no fixed document`)
    const res = GET()
    out[path] = { status: res.status, headers: Object.fromEntries(res.headers), body: await res.text() }
  }
  return out
}

/** What POST /api/translate reads of src/lib/i18n (the code lists are in languages.json). */
async function i18n() {
  const L = await import('../../../src/lib/i18n/langs')
  const places = await import('../../../src/lib/i18n/place-names') as typeof import('../../../src/lib/i18n/place-names') & WithPrivate
  const { translationInstruction } = await import('../../../src/lib/i18n/gemini-translate')
  const P = places.__contract
  const sets = ['SAFE_SINGLE_EN', 'ANY_CASE', 'FOLD_SAFE', 'RUN_TOGETHER_EN', 'NO_EN_TO_VI', 'AMBIGUOUS', 'AMBIGUOUS_UNMARKED', 'LOCATIVES', 'HONORIFICS', 'EN_PLACE_WORDS', 'ONE_READING_VI']
  return {
    geminiInstructions: Object.fromEntries(L.LANGS.map((l) => [l, translationInstruction(l)])),
    places: {
      terms: places.PLACE_TERMS,
      toneSwaps: P.TONE_SWAPS,
      samePlace: P.SAME_PLACE,
      ...Object.fromEntries(sets.map((n) => [n, [...(P[n] as Iterable<string>)]])),
    },
  }
}

export async function tables(): Promise<Record<string, unknown>> {
  return {
    'robots-txt.json': await robotsTxt(),
    'openapi.json': (await import('../../../src/app/api/v1/openapi.json/route')).SPEC,
    'pricing-md.json': await pricing(),
    'auth-md.json': await authDocument(),
    'promo-slides.json': await promoSlides(),
    'app-page.json': await appPage(),
    'fixed-answers.json': await fixedAnswers(),
    'i18n.json': await i18n(),
  }
}
