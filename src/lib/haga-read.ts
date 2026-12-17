/**
 * READING hagasmartech.com FOR THE NIGHTLY SYNC (src/lib/haga-sync.ts) — its two catalogue lists and its product pages.
 * Pure parsing plus one list walk over an injected fetch: no database, no clock, no network of its own.
 *
 * ⚠️ THE LISTS ARE ASP.NET POSTBACK-PAGED (measured 2026-12-17; the 2026-11-25 research read an older pager): page 1 is a GET,
 * every other page a POST of page 1's own __VIEWSTATE with `__EVENTTARGET=ctl00$MainContent$PQTPager1` and the page's 0-based
 * index as `__EVENTARGUMENT`. No cookie and no __EVENTVALIDATION are needed: any index can be asked for from page 1's state.
 * ⛔ A WALK IS COMPLETE ONLY WHEN IT PROVES IT (walkHagaList): page 1 names the last index, every page answers 200 and says
 * it is the page asked for, every page but the last holds page 1's count, the last holds 1..that many, the last index never
 * moves and no product appears twice. Anything else is an INCOMPLETE read, and the sync writes nothing on one.
 * ⚠️ THE ENGLISH PAGE is the VI page's own `hreflang="en"` alternate (/en/<english slug>.html since December 2026; the
 * research's `?lang=EN` now answers a 301 to it).
 * ⚠️ parseHagaPage is the research's parse_products.py (~/eno-haga-partner-2026-11-25) in TypeScript, regex for regex, so a
 * page reads into the same HagaPage the 2026-11-25 import was built from (haga-read.test.ts holds the two equal on a saved page).
 */
import { decodeEntities } from './feed-text'
import type { HagaPage } from './haga-partner'

export const HAGA_LIST_PATHS = { used: '/san-pham-cu/', service: '/dich-vu-sua-chua/' } as const
/** An honest name, in the importer's style (scripts/import-haga.ts read these pages as "eno.vn partner import"). */
export const HAGA_UA = 'Mozilla/5.0 (compatible; eno.vn partner sync; +https://eno.vn)'
const PAGER_TARGET = 'ctl00$MainContent$PQTPager1'

/** The few names HTML has that feed-text's table does not, seen on HAGA's pages ("&minus;", "&Prime;", "&asymp;"). */
const EXTRA_NAMED: Record<string, string> = { minus: '−', Prime: '″', prime: '′', asymp: '≈', plusmn: '±', le: '≤', ge: '≥', ne: '≠' }
export const unescapeHtml = (s: string) => decodeEntities(s.replace(/&(minus|Prime|prime|asymp|plusmn|le|ge|ne);/g, (_, n: string) => EXTRA_NAMED[n]))

/** One product card: its page, its Vietnamese name, its price in đồng (null for "Liên hệ" — ask), its small image. */
export type HagaListItem = { path: string; name: string; price: number | null; thumb: string | null }
export type HagaListPage = {
  items: HagaListItem[]
  /** `class="b03_item"` blocks on the page: more than `items` means a block this parser could not read. */
  blocks: number
  /** The page the pager says this is (1-based), and the last page's 0-based index; null when the pager is not there. */
  current: number | null
  lastIndex: number | null
  form: Record<string, string> | null
}

const field = (html: string, id: string) => {
  const m = new RegExp(`id="${id}" value="([^"]*)"`).exec(html)
  return m ? unescapeHtml(m[1]) : null
}

/** "11.700.000đ" → 11700000: the card's current price (`<span class='new'>`), or its only price; "Liên hệ" → null. */
function cardPrice(html: string): number | null {
  const read = (s: string) => [...s.replace(/<[^>]+>/g, ' ').matchAll(/(\d{1,3}(?:\.\d{3})+)\s*đ/g)].map((m) => Number(m[1].replace(/\./g, '')))
  const current = /<span class='new'>([\s\S]*?)<\/span>/.exec(html)
  const all = read(current ? current[1] : html)
  return all.length === 1 ? all[0] : null
}

export function parseHagaList(html: string): HagaListPage {
  const items: HagaListItem[] = []
  const ITEM = /<div class="b03_item">\s*<a href='([^']+)'>([\s\S]*?)<h3 class="b03_itm_ttl">([\s\S]*?)<\/h3>[\s\S]*?<span class="price">([\s\S]*?)<\/span>\s*<\/p>/g
  for (const m of html.matchAll(ITEM)) {
    const img = /(?:data-src|src)='([^']+)'/.exec(m[2].replace(/src="data:[^"]*"/g, ''))
    items.push({ path: m[1], name: unescapeHtml(m[3]).replace(/\s+/g, ' ').trim(), price: cardPrice(m[4]), thumb: img ? img[1] : null })
  }
  const pager = /<ul id="ctl00_MainContent_div_page" class="pager">([\s\S]*?)<\/ul>/.exec(html)?.[1] ?? null
  const current = pager ? Number(/<strong>(\d+)<\/strong>/.exec(pager)?.[1] ?? NaN) : NaN
  const args = pager ? [...pager.replace(/&#39;/g, "'").matchAll(/__doPostBack\('ctl00\$MainContent\$PQTPager1','(\d+)'\)/g)].map((m) => Number(m[1])) : []
  const ok = Number.isInteger(current) && current >= 1
  const viewState = field(html, '__VIEWSTATE')
  const form: Record<string, string> | null = viewState === null ? null : {
    __EVENTTARGET: PAGER_TARGET, __EVENTARGUMENT: '', __VIEWSTATE: viewState,
    ...(field(html, '__VIEWSTATEGENERATOR') !== null ? { __VIEWSTATEGENERATOR: field(html, '__VIEWSTATEGENERATOR')! } : {}),
    ...(field(html, '__EVENTVALIDATION') !== null ? { __EVENTVALIDATION: field(html, '__EVENTVALIDATION')! } : {}),
  }
  return {
    items,
    blocks: (html.match(/class="b03_item"/g) ?? []).length,
    current: ok ? current : null,
    // The ›› link names the last page; on the last page itself only earlier pages are linked.
    lastIndex: ok ? Math.max(current - 1, ...args) : null,
    form,
  }
}

/** The POST body that asks for page `index` (0-based) from page 1's own form state. */
export function hagaPageBody(form: Record<string, string>, index: number): string {
  return new URLSearchParams({ ...form, __EVENTTARGET: PAGER_TARGET, __EVENTARGUMENT: String(index) }).toString()
}

export type HagaFetch = (url: string, init?: { method?: 'POST'; body?: string }) => Promise<{ status: number; text: string; url: string }>
export type HagaWalk = { complete: true; items: HagaListItem[]; pages: number } | { complete: false; why: string; items: HagaListItem[]; pages: number }

/** Every page of one list, one request at a time `paceMs` apart; complete only when it proves it (header). Never throws. */
export async function walkHagaList(site: string, path: string, get: HagaFetch, sleep: (ms: number) => Promise<void>, paceMs: number): Promise<HagaWalk> {
  const items: HagaListItem[] = []
  const fail = (why: string, pages: number): HagaWalk => ({ complete: false, why: `${path}: ${why}`, items, pages })
  let first: HagaListPage
  try {
    const r = await get(`${site}${path}`)
    if (r.status !== 200) return fail(`page 1 answered ${r.status}`, 0)
    first = parseHagaList(r.text)
  } catch (e) { return fail(`page 1: ${(e as Error).message}`, 0) }
  if (first.current !== 1 || first.lastIndex === null || !first.form) return fail('page 1 has no pager or form', 1)
  if (!first.items.length || first.items.length !== first.blocks) return fail(`page 1 read ${first.items.length} of ${first.blocks} products`, 1)
  const size = first.items.length
  items.push(...first.items)
  for (let index = 1; index <= first.lastIndex; index++) {
    await sleep(paceMs)
    let p: HagaListPage
    try {
      const r = await get(`${site}${path}`, { method: 'POST', body: hagaPageBody(first.form, index) })
      if (r.status !== 200) return fail(`page ${index + 1} answered ${r.status}`, index)
      p = parseHagaList(r.text)
    } catch (e) { return fail(`page ${index + 1}: ${(e as Error).message}`, index) }
    if (p.current !== index + 1) return fail(`asked for page ${index + 1}, got ${p.current ?? 'no pager'}`, index)
    if (p.lastIndex !== first.lastIndex) return fail(`the list changed size during the walk (last page ${first.lastIndex + 1} → ${(p.lastIndex ?? -1) + 1})`, index)
    if (p.items.length !== p.blocks) return fail(`page ${index + 1} read ${p.items.length} of ${p.blocks} products`, index)
    const last = index === first.lastIndex
    if (last ? p.items.length < 1 || p.items.length > size : p.items.length !== size) return fail(`page ${index + 1} holds ${p.items.length} products (page 1: ${size})`, index)
    items.push(...p.items)
  }
  // A product on two pages means the order moved under the walk: another one may then have been on none.
  const seen = new Set<string>()
  for (const it of items) { if (seen.has(it.path)) return fail(`${it.path} appears twice`, first.lastIndex + 1); seen.add(it.path) }
  return { complete: true, items, pages: first.lastIndex + 1 }
}

// ─── one product page ───────────────────────────────────────────────────────────────────────────

/** parse_products.py text_of: block HTML → lines, headings as "# …", list items as "- …". */
export function hagaTextOf(fragment: string): string {
  let f = fragment.replace(/<(script|style)[^>]*>[\s\S]*?<\/\1>/g, '')
  f = f.replace(/<br\s*\/?>/g, '\n')
  f = f.replace(/<h[1-6][^>]*>/g, '\n# ')
  f = f.replace(/<li[^>]*>/g, '\n- ')
  f = f.replace(/<\/(p|h[1-6]|li|ul|ol|div|tr)>/g, '\n')
  f = f.replace(/<hr[^>]*>/g, '\n')
  f = f.replace(/<[^>]+>/g, '')
  f = unescapeHtml(f).replace(/ /g, ' ')
  const out: string[] = []
  for (const raw of f.split('\n')) {
    let l = raw.replace(/[ \t]+/g, ' ').trim()
    if (!l || l === '-' || l === '#') continue
    if (l.startsWith('# - ')) l = l.slice(2)
    out.push(l)
  }
  return out.join('\n')
}

const one = (t: string, re: RegExp) => { const m = re.exec(t); return m ? unescapeHtml(m[1]).trim() : null }
const digits = (s: string | null) => { const d = (s ?? '').replace(/[^\d]/g, ''); return d ? Number(d) : null }

/** What a product page says it is, by HAGA's own first breadcrumb. */
export type HagaPageKind = 'used' | 'service' | 'discontinued' | 'other'
export type HagaPageRead = HagaPage & { kind: HagaPageKind; enUrl: string | null }

/** One product page (either language), or null when the page is not a product page at all. */
export function parseHagaPage(html: string): HagaPageRead | null {
  const title = one(html, /id="ctl00_MainContent_lblTitle">([\s\S]*?)<\/span>/)
  if (!title) return null
  // As parse_products.py: the intro is unescaped and trimmed BEFORE text_of (and an empty one is no intro).
  const intro = one(html, /<div class="pro-txt">([\s\S]*?)<\/div>/)
  const bc = /<ul class="topic-path">([\s\S]*?)<\/ul>/.exec(html)?.[1] ?? ''
  const crumbs = [...bc.matchAll(/<li><a href='[^']+'>([^<]+)<\/a><\/li>/g)].map((m) => unescapeHtml(m[1]).trim())
  const desc = /<div class="xvnet-content[^"]*">([\s\S]*?)<\/div>\s*<\/div>\s*<div class=" pro-tab-main/.exec(html)?.[1]
  const head = (crumbs[0] ?? '').toLowerCase()
  return {
    title,
    sku: one(html, /id="ctl00_MainContent_Lbl_Model">([\s\S]*?)<\/span>/),
    price: digits(one(html, /id="ctl00_MainContent_hdn_price" value="([^"]*)"/)),
    stock: digits(one(html, /id="ctl00_MainContent_Lbl_StockQty">([\s\S]*?)<\/span>/)),
    intro: intro ? hagaTextOf(intro) : null,
    image: one(html, /id="ctl00_MainContent_imgBig"[^>]*data-zoom-image="([^"]+)"/),
    gallery: [...new Set([...html.matchAll(/data-zoom-image="([^"]+)"/g)].map((m) => m[1]))].sort(),
    crumbs,
    description: desc !== undefined ? hagaTextOf(desc) : null,
    kind: /ngừng kinh doanh|discontinued/.test(head) ? 'discontinued'
      : head === 'sản phẩm cũ' || head === 'pre-owned products' ? 'used'
      : head === 'dịch vụ sửa chữa' || head === 'repair service' ? 'service' : 'other',
    enUrl: /<link rel="alternate" hreflang="en" href="([^"]+)"/.exec(html)?.[1] ?? null,
  }
}
