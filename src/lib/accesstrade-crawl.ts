/**
 * HOÀNG HÀ AND SHOPDUNK USED STOCK, READ FROM THE SHOPS' OWN PAGES. Both are AccessTrade campaigns whose
 * datafeed carries no used goods, so the nightly stock/price job and the importer read the used catalogue
 * here instead. This module FETCHES AND PARSES; it never writes (same split as src/lib/partner-fetch.ts).
 *
 * ⛔ COMPLETENESS IS THE WHOLE POINT, SAME PHILOSOPHY AS partner-fetch.ts's ReadLog. The nightly job
 * retires what a read did not see, so a read MUST say when its absences mean nothing:
 *   - `fatal`: an ENUMERATION broke (index, category or model page failed after retries, a walk hit the
 *     page cap, a pager promised a page that added nothing, the deadline cut the walk). We then do not
 *     know WHAT we did not see, and nothing may be retired on the strength of this read.
 *   - per-page rate: individual MODEL pages (ShopDunk) or unit cards (Hoàng Hà) that could not be
 *     read go to `unknown`, never to "gone"; more than 2% of them makes the read incomplete.
 * An empty catalogue is never evidence either: zero products across every category is treated as fatal.
 *
 * ⛔ A REDIRECT IS A FAILURE, NOT A PAGE. Requests use `redirect: 'manual'`: following a 302 lands on a
 * shop's "not found" page with HTTP 200, which would parse as a model with no units (Hoàng Hà) and retire
 * them all. The exceptions are named and narrow: a Hoàng Hà model page that redirects to a category
 * (isHoangHaModelGone), and a 404 for a ShopDunk model that already left the shelf (readShopDunkUsed).
 *
 * ⚠️ POLITENESS: the truthful partner-fetch UA, one request at a time per read, a `delayMs` gap
 * (DELAY_MS by default) before every request after the first, 2 retries with 2 s / 6 s backoff, and five
 * failed pages in a row stops the read (a host that stopped answering is not hammered for 500 more).
 */
import { DELAY_MS, UA, clean } from './partner-fetch'

export type CrawlRow = { sku: string; name: string; price: number; url: string; inStock: boolean; images: string[]; desc: string }
export type CrawlRead = {
  /** Seen AND parsed, in stock or not. */
  rows: Map<string, CrawlRow>
  /** Seen (id known) but not readable: stock/price UNKNOWN — never treat as gone. */
  unknown: Set<string>
  /** Distinct titles that declare NEW goods, left out (see isNewGoodsTitle). */
  skippedNew: number
  /**
   * Their ids — POSITIVE evidence, not an absence (commit gate, codex 2026-11-15): a unit we hold whose title now declares
   * new goods leaves the used shelf through the night's uncapped not-used path, never through the capped absence path.
   */
  newSkus: Set<string>
  complete: boolean
  /**
   * The shelf read matched the shop's own totals, and every sold-out row was confirmed on its model's own page. Such a read is
   * trusted however few models are in stock (soldOutTrusted, accesstrade-crawl-feed.ts).
   */
  shelfProven?: boolean
  log: { pages: number; failed: number; fatal: boolean; reason?: string }
}
export type CrawlOpts = {
  /** Epoch ms. Past it the read stops: complete=false, reason 'deadline'. */
  deadline: number
  /** Read gallery photos (Hoàng Hà: one extra request per unit). */
  withPhotos?: boolean
  /** The ids we show as available now: ShopDunk's read asks the shop about each one that left its shelf (readShopDunkUsed). */
  held?: readonly string[]
  fetchImpl?: typeof fetch
  delayMs?: number
  sleep?: (ms: number) => Promise<void>
}

export const HH_ORIGIN = 'https://hoanghamobile.com'
export const SD_ORIGIN = 'https://shopdunk.com'
/** Waits before the 1st and 2nd retry of a page; a page counts as failed after the 3rd attempt. */
export const RETRY_BACKOFF_MS = [2_000, 6_000] as const
const TIMEOUT_MS = 30_000
const MAX_IMAGES = 5
/** Same tolerance as partner-fetch.ts's MAX_READ_FAILURE_RATE. */
const MAX_FAILURE_RATE = 0.02
/** This many failed pages in a row = the host stopped answering; stop instead of hammering it. */
const MAX_FAILURE_STREAK = 5
/** A walk still finding new entries this deep is broken (Hoàng Hà's longest model had 11 pages). */
const MAX_PAGES = 60
/**
 * More than this share of model pages answering "gone" (a redirect to a category) is not sold-out stock,
 * it is a site that changed or is turning us away. MEASURED: 9 of 525 model pages on 2026-11-14.
 */
const MAX_GONE_MODEL_SHARE = 0.1

/**
 * ⛔ NEW GOODS ARE LEFT OUT. A used-goods listing must not carry a sealed / never-activated device.
 * ⚠️ "Mới 99%", "Like new", "Trôi bảo hành" / "Trôi BH" are USED grades and must NOT match.
 * ⚠️ NFC FIRST: a shop may write titles decomposed (ShopDunk's old site: "Tro&#x302;i BH" = o + U+0302), so "nguyên" arrives as
 * "nguye" + combining circumflex + "n" and a composed pattern would never match it.
 */
// "Mới 99%" / "Like new" / "Máy mới 99%" are used GRADES and stay; these declare new goods (commit gate, codex: + brand new,
// sealed, hàng/máy mới without a grade, full box new).
export const NEW_GOODS_TITLE = /nguyên\s*seal|new\s*seal|\bsealed\b|brand[\s-]*new|chưa\s*kích\s*hoạt|mới\s*100\s*%|(?:hàng|máy)\s*mới(?!\s*(?:\d|về))|fullbox\s*mới|new\s*100\s*%|\bunopened\b|^\s*new\s/iu
export const isNewGoodsTitle = (title: string): boolean => NEW_GOODS_TITLE.test(title.normalize('NFC'))

/** clean() (tags out, entities decoded) and composed, so "Tro&#x302;i" compares equal to "Trôi". */
const text = (html: string): string => clean(html).normalize('NFC')
const digits = (s: string): number => {
  const m = /(\d[\d.]*)\s*(?:đ|₫)/.exec(s) ?? /(\d[\d.]*)/.exec(s)
  const n = m ? Number(m[1].replace(/\./g, '')) : NaN
  return Number.isFinite(n) && n > 0 ? n : 0
}
const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/** An attribute of one opening tag, quoted or not (minified HTML drops the quotes). */
function attr(tag: string, name: string): string | null {
  const m = new RegExp(`\\s${escapeRe(name)}\\s*=\\s*(?:"([^"]*)"|'([^']*)'|([^\\s"'>]+?)(?=\\s|/?>))`, 'i').exec(tag)
  return m ? (m[1] ?? m[2] ?? m[3] ?? '') : null
}
const classes = (tag: string): Set<string> => new Set((attr(tag, 'class') ?? '').split(/\s+/).filter(Boolean))
/** Every non-nested `<name …>inner</name>` element. Fine for a, h3, p, span, dt, dd. */
function elements(html: string, name: string): { tag: string; inner: string }[] {
  const out: { tag: string; inner: string }[] = []
  const re = new RegExp(`(<${name}\\b[^>]*>)([\\s\\S]*?)</${name}>`, 'gi')
  for (let m = re.exec(html); m; m = re.exec(html)) out.push({ tag: m[1], inner: m[2] })
  return out
}
const unique = <T>(xs: T[]): T[] => [...new Set(xs)]
/** html[from…] up to the first `end` after it (or to the end of the page). */
const sliceTo = (html: string, from: number, end: string): string => {
  const e = html.indexOf(end, from)
  return html.slice(from, e < 0 ? undefined : e)
}

// ── Fetching ────────────────────────────────────────────────────────────────────────────────────────

/** Unwinds a read: the deadline passed, or the host stopped answering. */
class StopRead extends Error {
  constructor(readonly why: string) { super(why) }
}

/** `html` is '' when the answer was an accepted redirect (see `get`'s `gone`). */
type Got = { ok: true; html: string } | { ok: false; reason: string }

/** One per read call — never module state (see partner-fetch.ts on the overlapping-runs race). */
class Fetcher {
  pages = 0
  failed = 0
  private streak = 0
  private started = false
  private readonly fetchImpl: typeof fetch
  private readonly sleep: (ms: number) => Promise<void>
  private readonly delayMs: number
  private readonly deadline: number

  constructor(opts: CrawlOpts) {
    this.fetchImpl = opts.fetchImpl ?? fetch
    this.sleep = opts.sleep ?? ((ms) => new Promise((r) => setTimeout(r, ms)))
    this.delayMs = opts.delayMs ?? DELAY_MS
    this.deadline = opts.deadline
  }

  private checkDeadline() {
    if (Date.now() >= this.deadline) throw new StopRead('deadline')
  }

  /**
   * HTTP 200 that `valid` accepts, after up to 2 retries. A 200 that `valid` rejects (a page the parser
   * does not recognise) is retried like a 503 — a half-rendered page must not read as "nothing here".
   * `gone(status, location)` names the one non-200 answer that is a definitive "nothing here": it is
   * returned at once as an empty page, not retried and not a failure.
   */
  async get(
    url: string, valid: (html: string) => boolean = () => true, gone?: (status: number, location: string | null) => boolean,
  ): Promise<Got> {
    this.pages++
    let reason = ''
    for (let attempt = 0; attempt <= RETRY_BACKOFF_MS.length; attempt++) {
      if (this.started) {
        this.checkDeadline()
        await this.sleep(attempt === 0 ? this.delayMs : Math.max(this.delayMs, RETRY_BACKOFF_MS[attempt - 1]))
      }
      this.checkDeadline()
      this.started = true
      try {
        const res = await this.fetchImpl(url, {
          headers: { 'User-Agent': UA, Accept: 'text/html' },
          redirect: 'manual',
          signal: AbortSignal.timeout(TIMEOUT_MS),
        })
        if (res.status !== 200) {
          const loc = res.headers.get('location')
          reason = `HTTP ${res.status}${loc ? ` → ${loc}` : ''}`
          // Free the connection; the body of a page we refuse is never read.
          try { await res.body?.cancel() } catch { /* already closed */ }
          if (gone?.(res.status, loc)) { this.streak = 0; return { ok: true, html: '' } }
          continue
        }
        const html = await res.text()
        if (!valid(html)) { reason = 'HTTP 200 but not the page expected'; continue }
        this.streak = 0
        return { ok: true, html }
      } catch (e) {
        reason = e instanceof Error ? `${e.name}: ${e.message}` : String(e)
      }
    }
    this.failed++
    if (++this.streak >= MAX_FAILURE_STREAK) throw new StopRead(`${this.streak} pages in a row failed, last ${url}: ${reason}`)
    return { ok: false, reason }
  }
}

/**
 * Pages 1, 2, … until a page adds no key (model link, unit id, product id) this walk has not seen —
 * that is the end. Returns null when the walk ended cleanly, else why it did not.
 * ⛔ A PAGER THAT PROMISED MORE IS CHECKED: when page n offered page n+1 ("Xem thêm 188 sản phẩm") and
 * page n+1 adds nothing, that is not the end, it is a broken read. MEASURED 2026-11-15 on Hoàng Hà
 * (viettel-t2-4g, 208 units): ?p=10 offers 11, ?p=11 has 8 cards and no pager, ?p=12 is an empty grid.
 */
async function walk(
  f: Fetcher, label: string, urlFor: (n: number) => string, valid: (html: string) => boolean,
  keysOf: (html: string) => string[], onPage: (html: string) => void, nextOf?: (html: string) => number | null,
  gone?: (status: number, location: string | null) => boolean,
): Promise<string | null> {
  const seen = new Set<string>()
  let offered: number | null = null
  for (let n = 1; n <= MAX_PAGES; n++) {
    const got = await f.get(urlFor(n), valid, gone)
    if (!got.ok) return `${label} page ${n}: ${got.reason}`
    const keys = keysOf(got.html)
    if (!keys.some((k) => !seen.has(k))) {
      return offered === n ? `${label}: page ${n - 1} offered page ${n}, which added nothing` : null
    }
    for (const k of keys) seen.add(k)
    onPage(got.html)
    offered = nextOf?.(got.html) ?? null
  }
  return `${label}: still finding new entries at page ${MAX_PAGES}`
}

const emptyRead = (): CrawlRead => ({
  rows: new Map(), unknown: new Set(), skippedNew: 0, newSkus: new Set(), complete: false, log: { pages: 0, failed: 0, fatal: false },
})

// ── Hoàng Hà ────────────────────────────────────────────────────────────────────────────────────────

/** Index → `/kho-san-pham-cu/<cat>` (one segment). A unit link (`/kho-san-pham-cu/<slug>-p<id>`) is also one segment and is not a category. */
export function parseHoangHaCategoryLinks(html: string): string[] {
  return unique([...html.matchAll(/href="(\/kho-san-pham-cu\/[A-Za-z0-9-]+)"/g)].map((m) => m[1]))
    .filter((h) => !/-p\d+$/.test(h))
}

/** Category page → model links `/kho-san-pham-cu/<cat>/<slug>`. The <cat> segment is often not the category read. */
export function parseHoangHaModelLinks(html: string): string[] {
  return unique([...html.matchAll(/href="(\/kho-san-pham-cu\/[A-Za-z0-9-]+\/[A-Za-z0-9-]+)"/g)].map((m) => m[1]))
}

export function parseHoangHaUnitIds(html: string): string[] {
  return unique([...html.matchAll(/data-used-device-id="(\d+)"/g)].map((m) => m[1]))
}

/** Every Hoàng Hà listing page — category or model, full or empty — carries the product grid. */
export const isHoangHaListing = (html: string): boolean => /\sdata-category-products[\s>]/.test(html)

/** The page the "Xem thêm N sản phẩm" button loads next, or null when there is no such button. */
export function hoangHaNextPage(html: string): number | null {
  const tag = /<button\b[^>]*\sdata-category-more\b[^>]*>/.exec(html)?.[0]
  const n = tag ? Number(attr(tag, 'data-next-page')) : NaN
  return Number.isInteger(n) && n > 1 ? n : null
}

/**
 * ⛔ A MODEL PAGE THAT REDIRECTS TO A CATEGORY IS A MODEL WITH NO UNITS LEFT, not a failed page.
 * MEASURED 2026-11-15: /kho-san-pham-cu/dien-thoai-di-dong/apple-iphone-14-pro-max-512gb-chinh-hang-vn-a,
 * still linked from the dien-thoai category, answers `301 Location: /kho-san-pham-cu/dien-thoai`; the
 * 2026-11-14 recon (curl -L) counted 9 such models as "empty". Only a redirect to the warehouse or one of
 * its categories counts — anywhere else (home, a login, another host) stays a failure, and so does a
 * share of these above MAX_GONE_MODEL_SHARE.
 */
export function isHoangHaModelGone(status: number, location: string | null): boolean {
  if (![301, 302, 303, 307, 308].includes(status) || !location) return false
  let to: URL
  try { to = new URL(location, HH_ORIGIN) } catch { return false }
  return to.origin === HH_ORIGIN && /^\/kho-san-pham-cu(?:\/[A-Za-z0-9-]+)?\/?$/.test(to.pathname)
}

export type HoangHaUnit = {
  sku: string; name: string; price: number; url: string
  badges: string[]; spec: string; warranty: string; store: string; thumb: string | null
}

/** The bare image URL: no `;p=thumb-md` size suffix. */
const hhBare = (u: string) => u.replace(/;.*$/, '')

/**
 * Model page → its unit cards. `unit` is null for a card that would not parse (its id is still known).
 * ⚠️ PRICE = the card's MAIN price (`text-danger-900`), never the struck-through was-price (`line-through`).
 */
/**
 * ⛔ NO DEVICE IDENTIFIER IS PUBLISHED. 184 of 2,446 Hoàng Hà unit titles (measured 2026-11-15) carry the unit's 15-digit
 * IMEI; on an eno listing that is a phone's network identity handed to anyone who opens the page. Removed from the title
 * and the spec line before anything else reads them (the unit id, not the IMEI, is the row's identity).
 */
export function stripImei(s: string): string {
  return s.replace(/(?:\bIMEI\s*[:#]?\s*)?(?<!\d)\d{15}(?!\d)/gi, ' ')
    .replace(/\s*[-_|/]\s*(?=[-_|/]|$)/g, ' ')
    .replace(/\s{2,}/g, ' ').trim()
}

export function parseHoangHaUnits(html: string): { sku: string; unit: HoangHaUnit | null }[] {
  const out: { sku: string; unit: HoangHaUnit | null }[] = []
  for (const { tag, inner } of elements(html, 'article')) {
    const sku = attr(tag, 'data-used-device-id')
    if (!sku || !/^\d+$/.test(sku)) continue
    const href = new RegExp(`href="(/kho-san-pham-cu/[A-Za-z0-9-]+-p${sku})"`).exec(inner)?.[1]
    const h3 = elements(inner, 'h3')[0]
    const name = stripImei(h3 ? text(elements(h3.inner, 'a')[0]?.inner ?? h3.inner) : '')
    const main = elements(inner, 'p').find(({ tag: t }) => {
      const c = classes(t)
      return c.has('text-danger-900') && c.has('font-bold') && !c.has('line-through')
    })
    const price = main ? digits(text(main.inner)) : 0
    const badges = elements(inner, 'span')
      .filter(({ tag: t }) => { const c = classes(t); return c.has('rounded') && c.has('text-[11px]') && c.has('font-semibold') })
      .map(({ inner: i }) => text(i)).filter(Boolean)
    const specP = elements(inner, 'p').find(({ tag: t }) => { const c = classes(t); return c.has('line-clamp-1') && c.has('text-[11px]') })
    let warranty = ''
    let store = ''
    for (const m of inner.matchAll(/<dt\b[^>]*>([\s\S]*?)<\/dt>\s*<dd\b[^>]*>([\s\S]*?)<\/dd>/g)) {
      const label = text(m[1])
      const value = text(m[2])
      if (/^cửa hàng/i.test(label)) store = value
      else if (/^bảo hành/i.test(label)) warranty = value
    }
    const thumbSrc = /<img\b[^>]*\ssrc="(https:\/\/i\.hoanghamobile\.vn\/Uploads\/[^"]+)"/.exec(inner)?.[1]
    const ok = !!href && !!name && price > 0
    out.push({
      sku,
      unit: ok ? {
        sku, name, price, url: HH_ORIGIN + href, badges, spec: specP ? stripImei(text(specP.inner)) : '', warranty, store,
        thumb: thumbSrc ? hhBare(thumbSrc) : null,
      } : null,
    })
  }
  return out
}

/** Vietnamese, one fact per line: badges, the spec line, the warranty line, the store holding the unit. */
export function hoangHaDesc(u: HoangHaUnit): string {
  return [u.badges.join(' · '), u.spec, u.warranty, u.store ? `Cửa hàng: ${u.store}` : '']
    .filter(Boolean).join('\n')
}

const hoangHaRow = (u: HoangHaUnit): CrawlRow => ({
  sku: u.sku, name: u.name, price: u.price, url: u.url, inStock: true, images: u.thumb ? [u.thumb] : [], desc: hoangHaDesc(u),
})

/** Same picture: `;p=<size>` variants, and Hoàng Hà's `<name>_<digits>.<ext>` re-encode of `<name>.<ext>`. */
const hhImageKey = (u: string) => hhBare(u).toLowerCase().replace(/_\d+(\.[a-z0-9]+)$/, '$1')

function hhImages(segment: string): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const m of segment.matchAll(/https:\/\/i\.hoanghamobile\.vn\/Uploads\/[^\s"'<>;]+?\.(?:jpe?g|png|webp)(?![A-Za-z0-9])/gi)) {
    const key = hhImageKey(m[0])
    if (seen.has(key)) continue
    seen.add(key)
    out.push(m[0])
  }
  return out
}

/**
 * Unit page → its gallery photos, bare URLs, deduped, in order, ≤5. [] when the page has no gallery
 * (the caller keeps the card thumbnail).
 * ⚠️ ONLY THE GALLERY PANELS, never the page: a unit page also carries the header promo slider and ten
 * related units' thumbnails. MEASURED 2026-11-15 (unit 69333): 80 Uploads URLs on the page, 4 in the gallery.
 * ⚠️ "ẢNH THỰC TẾ" (THIS UNIT) FIRST, AND ALONE WHEN PRESENT. The second panel, "Ảnh sản phẩm", is the
 * maker's photo of the model new, which the shop itself captions "không phải ảnh của chiếc máy này" (not a
 * photo of this unit) — on a used listing it would hide the unit's condition. It is used only when the
 * unit has no real photos at all.
 */
export function parseHoangHaGallery(html: string): string[] {
  const panel = (name: string) => {
    const a = html.indexOf(`data-used-device-gallery-panel="${name}"`)
    if (a < 0) return ''
    // ⛔ A panel ends at the NEXT panel, or at the first unit card after it, whichever comes first (commit gate, codex): the
    // last panel otherwise ran to the end of the page and could take another unit's thumbnails from the related rail.
    const ends = [html.indexOf('data-used-device-gallery-panel=', a + 1), html.indexOf('<article', a + 1), html.indexOf('data-used-device-id=', a + 1)]
      .filter((x) => x > a)
    return html.slice(a, ends.length ? Math.min(...ends) : Math.min(html.length, a + 20_000))
  }
  const real = hhImages(panel('real'))
  return (real.length ? real : hhImages(panel('source'))).map(hhBare).slice(0, MAX_IMAGES)
}

const hhUrl = (path: string, n: number) => `${HH_ORIGIN}${path}${n > 1 ? `?p=${n}` : ''}`

/**
 * Hoàng Hà's used warehouse, ONE ROW PER UNIT (each unit is its own page and price).
 * index → categories (?p=N) → model pages (?p=N) → unit cards. Every listed unit is in stock.
 * MEASURED 2026-11-15: 24 categories, 525 model pages, 1,093 pages, 52 models paginate, 9 empty, 2,833 units.
 * ⛔ ANY enumeration page failing after retries — a 404 on a model page linked that night included — makes
 * the read fatal: its units are unknown, not gone. A model page with an empty grid, or one that redirects
 * to a category (isHoangHaModelGone), is a valid empty model.
 */
export async function readHoangHaUsed(opts: CrawlOpts): Promise<CrawlRead> {
  const f = new Fetcher(opts)
  const read = emptyRead()
  const skipped = new Set<string>()
  const fatal = (reason: string) => { read.log.fatal = true; read.log.reason ??= reason }
  let enumerated = false
  let stopped = false

  const addUnits = (html: string) => {
    for (const { sku, unit } of parseHoangHaUnits(html)) {
      if (read.rows.has(sku) || skipped.has(sku)) continue // a unit listed on several models: first wins
      if (!unit) { read.unknown.add(sku); continue }
      read.unknown.delete(sku)
      if (isNewGoodsTitle(unit.name)) { skipped.add(sku); continue }
      read.rows.set(sku, hoangHaRow(unit))
    }
  }

  try {
    const index = await f.get(`${HH_ORIGIN}/kho-san-pham-cu`, (h) => parseHoangHaCategoryLinks(h).length > 0)
    if (!index.ok) fatal(`index: ${index.reason}`)
    else {
      const models: string[] = []
      const known = new Set<string>()
      for (const cat of parseHoangHaCategoryLinks(index.html)) {
        const why = await walk(f, cat, (n) => hhUrl(cat, n), isHoangHaListing, parseHoangHaModelLinks, (h) => {
          for (const m of parseHoangHaModelLinks(h)) if (!known.has(m)) { known.add(m); models.push(m) }
        }, hoangHaNextPage)
        if (why) fatal(why)
      }
      if (!models.length) fatal('no model links on any category page')
      let goneModels = 0
      for (const model of models) {
        const why = await walk(f, model, (n) => hhUrl(model, n), isHoangHaListing, parseHoangHaUnitIds, addUnits, hoangHaNextPage,
          (status, location) => isHoangHaModelGone(status, location) && ++goneModels > 0)
        if (why) fatal(why)
      }
      if (goneModels > MAX_GONE_MODEL_SHARE * models.length) fatal(`${goneModels}/${models.length} model pages redirect to a category`)
      if (models.length && !read.rows.size && !read.unknown.size && !skipped.size) fatal('no units on any model page')
      enumerated = true

      if (opts.withPhotos) {
        // ⚠️ Photos are not a completeness signal: a unit page that fails keeps the card thumbnail.
        try {
          for (const row of read.rows.values()) {
            const got = await f.get(row.url)
            const pics = got.ok ? parseHoangHaGallery(got.html) : []
            if (pics.length) row.images = pics
          }
        } catch (e) {
          if (!(e instanceof StopRead) || e.why === 'deadline') throw e
          // the host stopped answering unit pages: the rest keep their thumbnails
        }
      }
    }
  } catch (e) {
    if (!(e instanceof StopRead)) throw e
    stopped = true
    if (!enumerated) read.log.fatal = true
    read.log.reason = e.why
  }

  read.skippedNew = skipped.size
  read.newSkus = new Set(skipped)
  const seen = read.rows.size + read.unknown.size
  const unreadable = seen ? read.unknown.size / seen : 0
  if (unreadable > MAX_FAILURE_RATE) read.log.reason ??= `${read.unknown.size}/${seen} unit cards would not parse`
  read.complete = !read.log.fatal && !stopped && unreadable <= MAX_FAILURE_RATE
  read.log.pages = f.pages
  read.log.failed = f.failed
  return read
}

// ── ShopDunk ────────────────────────────────────────────────────────────────────────────────────────
/**
 * ShopDunk rebuilt its site on 2026-12-04 (Next.js): the used categories, the product pages and the unit lists this read
 * used until then all answer 404, and so do their product ids. MEASURED 2026-12-13, truthful UA:
 *   - `/may-cu[?trang=N]` (24 models a page) carries the shelf as data: the shop's own totals (models, units, pages) and
 *     each model's id, name and unit count. A page past the end answers 200 with its own PageIndex and no items.
 *   - `/may-cu/<model id>` carries the model: its four condition grades (each `SoldOut` or not) and every unit, with the
 *     unit's grade, price, stock code and photo. A model with no used unit answers 404 and is not on the shelf.
 * ONE ROW PER MODEL AND GRADE, id `<model id>-<grade id>` — the shelf's old shape ("iPhone 15 Pro Max | 256GB | Cũ đẹp 95%").
 * ⛔ The dash keeps these apart from the old site's ids, which were plain numbers in the same range.
 */

/** The page's data: every string Next.js streams into it, joined. The markup is not read. */
function flightText(html: string): string {
  let out = ''
  for (const m of html.matchAll(/self\.__next_f\.push\((\[1,[\s\S]*?\])\)<\/script>/g)) {
    try {
      const part = (JSON.parse(m[1]) as unknown[])[1]
      if (typeof part === 'string') out += part
    } catch { /* a cut-off chunk: what it held is missing, and the checks below refuse the page */ }
  }
  return out
}

/** The JSON object opening at `text[from]`, or null when it is cut off or is not JSON. */
function objectAt(text: string, from: number): unknown {
  let depth = 0
  let inString = false
  for (let i = from; i < text.length; i++) {
    const c = text[i]
    if (inString) {
      if (c === '\\') i++
      else if (c === '"') inString = false
    } else if (c === '"') inString = true
    else if (c === '{') depth++
    else if (c === '}' && --depth === 0) {
      try { return JSON.parse(text.slice(from, i + 1)) } catch { return null }
    }
  }
  return null
}

type Json = Record<string, unknown>
const isObject = (x: unknown): x is Json => !!x && typeof x === 'object' && !Array.isArray(x)
const isCount = (x: unknown): x is number => Number.isInteger(x) && (x as number) >= 0
const isId = (x: unknown): x is number => isCount(x) && x > 0
const str = (x: unknown): string => (typeof x === 'string' ? text(x) : '')

/** The first object named `key` in the page's data that `read` accepts. */
function pageData<T>(html: string, key: string, read: (o: Json) => T | null): T | null {
  const data = flightText(html)
  const mark = `"${key}":{`
  for (let at = data.indexOf(mark); at >= 0; at = data.indexOf(mark, at + mark.length)) {
    const o = objectAt(data, at + mark.length - 1)
    const got = isObject(o) ? read(o) : null
    if (got) return got
  }
  return null
}

export const shopDunkShelfUrl = (page: number) => `${SD_ORIGIN}/may-cu${page > 1 ? `?trang=${page}` : ''}`
/**
 * A model's page, opened on one unit: without `may` it opens on the cheapest of ANY grade, so a buyer sent to a 99% phone would
 * meet the 95% one and its price. MEASURED 2026-12-13: a `may` that is gone opens the page as if it were not given.
 */
export const shopDunkModelUrl = (id: string, unit?: number) => `${SD_ORIGIN}/may-cu/${id}${unit ? `?may=${unit}` : ''}`

export type ShopDunkShelf = { totalModels: number; totalUnits: number; totalPages: number; models: { id: string; units: number }[] }

/** Page `page` of the used shelf, or null when it is not that page or one of its models is not understood. */
export function parseShopDunkShelf(html: string, page: number): ShopDunkShelf | null {
  return pageData(html, 'list', (o) => {
    const { TotalModels, TotalUnits, TotalPages, PageIndex, Items } = o
    if (!isCount(TotalModels) || !isCount(TotalUnits) || !isCount(TotalPages) || PageIndex !== page - 1 || !Array.isArray(Items)) return null
    const models: ShopDunkShelf['models'] = []
    for (const item of Items as unknown[]) {
      if (!isObject(item) || !isId(item.ProductId) || !isCount(item.UnitCount)) return null
      models.push({ id: String(item.ProductId), units: item.UnitCount })
    }
    return { totalModels: TotalModels, totalUnits: TotalUnits, totalPages: TotalPages, models }
  })
}

/**
 * ⛔ A UNIT FILED UNDER THE WRONG STORAGE IS NOT THIS MODEL'S. MEASURED 2026-12-13: "iPhone 15 Pro Max 256GB" listed stock
 * code IP15PRM512NT, a 512GB phone at the 512GB price. Alone in its grade it would have been sold here as a 256GB one.
 * Only iPhone codes (IP15PRM256BLU3) name the storage this way; any other code is taken as filed right.
 */
function wrongStorage(code: string, capacity: string): boolean {
  const unit = /^IP\d+[A-Z]*?(64|128|256|512|[12]T)(?!\d)/.exec(code.toUpperCase())
  const model = /^(\d+)\s*(GB|TB)$/i.exec(capacity)
  return !!unit && !!model && unit[1] !== (/^T/i.test(model[2]) ? `${model[1]}T` : model[1])
}

const SD_PHOTO = /^https:\/\/(?:[a-z0-9-]+\.)*shopdunk(?:plus)?\.com\/images\//
const photo = (x: unknown): string[] => (typeof x === 'string' && SD_PHOTO.test(x) ? [x] : [])

/**
 * `units`: how many this grade has, or null when the page contradicts itself about it (UNKNOWN, never sold out).
 * `unit`: the id of the cheapest one nobody has on hold (of any, when all are), whose price is `price`.
 */
export type ShopDunkGrade = { id: string; name: string; units: number | null; price: number; unit?: number; images: string[]; desc: string }
/** `listed`: every unit on the page, whatever its grade or storage. */
export type ShopDunkModel = { name: string; listed: number; grades: ShopDunkGrade[] }

/**
 * Model page → its grades with their stock and price (the cheapest unit's), or null when it is not model `id`'s page.
 * ⛔ THE GRADE'S FLAG AND THE UNIT LIST MUST AGREE: sold out = `SoldOut` and no unit; in stock = not `SoldOut` and a unit with
 * a price. A unit another buyer has on hold still counts as stock (a hold lapses within hours, this is read once a night),
 * but the price and the link are a free unit's whenever there is one.
 */
export function parseShopDunkModel(html: string, id: string): ShopDunkModel | null {
  return pageData(html, 'model', (o) => {
    const name = str(o.Name)
    if (String(o.ProductId) !== id || !name || !Array.isArray(o.Grades) || !o.Grades.length || !Array.isArray(o.Units)) return null
    const units = o.Units as unknown[]
    if (!units.every((u): u is Json => isObject(u) && isId(u.GradeId))) return null
    const grades: ShopDunkGrade[] = []
    for (const g of o.Grades as unknown[]) {
      if (!isObject(g) || !isId(g.Id) || !str(g.Name) || typeof g.SoldOut !== 'boolean') return null
      const listed = units.filter((u) => u.GradeId === g.Id)
      const own = listed.filter((u) => !wrongStorage(str(u.Sku), str(o.Capacity)))
      const priced = own.map((u) => ({ price: Number(u.Price), unit: isId(u.Id) ? u.Id : undefined, held: isObject(u.Hold) && u.Hold.IsHeld === true }))
        .filter((u) => Number.isInteger(u.price) && u.price > 0)
        .sort((a, b) => Number(a.held) - Number(b.held) || a.price - b.price || (a.unit ?? 0) - (b.unit ?? 0))
      const agrees = g.SoldOut === (listed.length === 0) && priced.length === own.length
      // The row outlives any one unit: the model's own picture first, and no unit's colour in the text.
      const picture = photo(o.PictureUrl)
      grades.push({
        id: String(g.Id), name: str(g.Name), units: agrees ? own.length : null, price: priced[0]?.price ?? 0, unit: priced[0]?.unit,
        images: picture.length ? picture : unique(own.flatMap((u) => photo(u.ThumbnailUrl))).slice(0, MAX_IMAGES),
        desc: [
          ['Tình trạng', [str(g.Condition), str(g.Description)].filter(Boolean).join('. ')],
          ['Phụ kiện', str(g.Accessories)], ['Bảo hành', str(g.Warranty)],
        ].filter(([, v]) => v).map(([k, v]) => `${k}: ${v}`).join('\n'),
      })
    }
    // A unit of a grade the page does not describe: the page is not understood, and that grade must not read as sold out.
    if (!units.every((u) => grades.some((g) => g.id === String(u.GradeId)))) return null
    return { name, listed: units.length, grades }
  })
}

/**
 * ShopDunk's used catalogue: the shelf pages, then every model's own page (7 models, 8 requests on 2026-12-13).
 * ⛔ THE SHELF IS CHECKED AGAINST THE SHOP'S OWN TOTALS: the models and units read must add up to what the page says there
 * are, or the read is fatal. An empty shelf is fatal too (never evidence).
 * ⛔ A MODEL WE HOLD THAT LEFT THE SHELF IS ASKED FOR ITSELF (`opts.held`): the shop drops a model with its last unit, and on
 * a shelf this small the night's floors on absence (20 rows matched) would never let it go. Its own page answering 404, or
 * listing that grade as sold out, is the shop saying so — a sold-out row. Any other answer is UNKNOWN, and a page that no
 * longer describes a grade we hold (the grades were renumbered?) fails the read, so a person looks.
 * ⚠️ A 404 cannot tell "no unit left" from "the ids changed again" (made-up ids answer it too): when every row we show goes
 * at once, the night does it and turns red (affiliate-night.ts soldOutAlarm).
 */
export async function readShopDunkUsed(opts: CrawlOpts): Promise<CrawlRead> {
  const f = new Fetcher(opts)
  const read = emptyRead()
  const shelf = new Map<string, number>()
  /** Model id → the rows we hold of it. Ids of any other shape are the old site's: not asked for. */
  const held = new Map<string, string[]>()
  for (const sku of opts.held ?? []) {
    const id = /^(\d+)-\d+$/.exec(sku)?.[1]
    if (id) held.set(id, [...(held.get(id) ?? []), sku])
  }
  const done = new Set<string>()
  const fatal = (reason: string) => { read.log.fatal = true; read.log.reason ??= reason }
  const unknown = (id: string) => { for (const sku of held.get(id) ?? [`${id}-?`]) if (!read.rows.has(sku) && !read.newSkus.has(sku)) read.unknown.add(sku) }
  let modelFailures = 0
  let stopped = false

  try {
    let totals: ShopDunkShelf | null = null
    for (let n = 1; n <= Math.min(totals?.totalPages ?? 1, MAX_PAGES) && !read.log.fatal; n++) {
      const page: { p: ShopDunkShelf | null } = { p: null }
      const got = await f.get(shopDunkShelfUrl(n), (h) => (page.p = parseShopDunkShelf(h, n)) !== null)
      if (!got.ok) { fatal(`shelf page ${n}: ${got.reason}`); break }
      totals = page.p!
      for (const m of totals.models) shelf.set(m.id, m.units)
    }
    const units = [...shelf.values()].reduce((a, b) => a + b, 0)
    if (totals && !read.log.fatal) {
      if (!totals.totalModels || !totals.totalUnits) fatal('the shelf is empty')
      else if (shelf.size !== totals.totalModels || units !== totals.totalUnits) {
        fatal(`the shelf says ${totals.totalModels} models and ${totals.totalUnits} units, ${shelf.size} and ${units} were read`)
      }
    }
    if (!read.log.fatal) {
      read.shelfProven = true
      for (const id of new Set([...shelf.keys(), ...held.keys()])) {
        const page: { m: ShopDunkModel | null } = { m: null }
        // ⛔ A model the shelf has just shown must list a unit: a 404 or an empty page for it is a broken page, never a sale.
        // Only a model that is OFF the shelf may answer 404.
        const onShelf = shelf.has(id)
        const got = await f.get(shopDunkModelUrl(id), (h) => (page.m = parseShopDunkModel(h, id)) !== null && (!onShelf || page.m.listed > 0),
          onShelf ? undefined : (status) => status === 404)
        done.add(id)
        if (!got.ok) { modelFailures++; unknown(id); continue }
        // Fewer units here than the shelf has just counted: one sold in between, or a cut list. No grade is called sold out on it.
        const short = onShelf && page.m!.listed < shelf.get(id)!
        for (const g of page.m?.grades ?? []) {
          const sku = `${id}-${g.id}`
          const name = `${page.m!.name} | ${g.name}`
          if (isNewGoodsTitle(name)) { read.newSkus.add(sku); continue }
          if (g.units === null || (short && !g.units)) { read.unknown.add(sku); continue }
          read.rows.set(sku, { sku, name, price: g.price, url: shopDunkModelUrl(id, g.unit), inStock: g.units > 0, images: g.images, desc: g.desc })
        }
        const left = (held.get(id) ?? []).filter((sku) => !read.rows.has(sku) && !read.unknown.has(sku) && !read.newSkus.has(sku))
        if (page.m && left.length) modelFailures++
        for (const sku of left) {
          if (page.m) read.unknown.add(sku)
          else read.rows.set(sku, { sku, name: '', price: 0, url: shopDunkModelUrl(id), inStock: false, images: [], desc: '' })
        }
      }
    }
  } catch (e) {
    if (!(e instanceof StopRead)) throw e
    stopped = true
    if (!read.shelfProven) read.log.fatal = true
    read.log.reason = e.why
    // ⛔ Not reached is UNKNOWN, never gone.
    for (const id of new Set([...shelf.keys(), ...held.keys()])) if (!done.has(id)) unknown(id)
  }

  read.skippedNew = read.newSkus.size
  const rate = done.size ? modelFailures / done.size : 0
  if (rate > MAX_FAILURE_RATE) read.log.reason ??= `${modelFailures}/${done.size} model pages failed or lack a grade we hold`
  read.complete = !read.log.fatal && !stopped && rate <= MAX_FAILURE_RATE
  read.log.pages = f.pages
  read.log.failed = f.failed
  return read
}
