/**
 * HAGA SMARTECH, EVERY NIGHT (owner, 2026-12-17: "make it a daily fetch for products prices sold new etc") — /api/cron/haga-sync.
 * The 2026-11-25 import (scripts/import-haga.ts, src/lib/haga-partner.ts) wrote /hagasmartech once; this keeps it current:
 *
 *   · NEW used devices are CREATED, as the import created them: the same row builder (mapHagaUsed), both languages from HAGA's
 *     own two pages, one manufacturer photo through the same size floor, the photo check's queue, the staff source link, every
 *     field the existing rows carry (brand and model as the catalogue spells them). ⛔ THE FIRST NIGHTLY JOB ON eno.vn THAT
 *     CREATES LISTINGS, so it is bounded and journaled: at most HAGA_SYNC.createCap a night (the rest wait for the next), only
 *     on HAGA's own storefront (hagaSellerRefusal), only when the seller identity gate says the owner may publish, and every
 *     create is in the answer's `journal` (and the container log, one line each, before it is made).
 *   · PRICES follow HAGA's list. ⛔ THE TEXT ONLY WHILE IT IS STILL EXACTLY WHAT ENO WROTE (the journal-and-unedited rule):
 *     a row's four texts must hash to what the import wrote (src/lib/haga-import-baseline.ts) or to what this job last wrote
 *     (kv HAGA_SYNC_KV.text); then its dated price line moves with the price. An edited row gets the price alone and is
 *     reported (`priceOnly`) — an admin's words are never overwritten. A move of more than half the price is held and reported.
 *   · SOLD: a live device missing from a COMPLETE list walk is `sold` once its own page confirms it — a 404/410, a page
 *     HAGA filed under "Ngừng kinh doanh" (discontinued; measured 2026-12-17: that is what HAGA does with a sold unit, the page
 *     stays up). A page still filed as a used product, or one that redirects, is left live and reported (`goneUnconfirmed`).
 *     ⛔ HAGA's stock counter is NOT read: it read 0 on laptops its cart still sold (2026-11-25), and is gone from the pages.
 *     A device THIS JOB sold (its own record) that HAGA lists again comes back (`revived`) through the identity gate and the
 *     restock screen; any other sold row HAGA lists again is left to a person (`relistedHeld`).
 *   · REPAIRS stay GROUPED (SERVICE_GROUPS) and are NEVER sold: a group's table is rebuilt from every repair HAGA lists, and
 *     written under the same unedited rule. The table needs each repair's own two pages (English title, warranty, device), too
 *     many for one night, so they are read into a cache (kv HAGA_SYNC_KV.services) as the budget allows, oldest first; a group
 *     is rebuilt only once EVERY listed repair has been read (`servicesWaiting` until then), never from half a catalogue.
 *
 * ⛔ A NIGHT THAT CANNOT TRUST ITS READ WRITES NOTHING (502, the unit fails): a list walk that is not complete (haga-read.ts
 * walkHagaList), a walk that matched too few of the live devices (partner-fetch.ts mayReconcile), more devices missing at once
 * than retireCap, a repair list that shrank by half, a storefront that is not HAGA's. Nothing is half-written on such a night.
 * ⚠️ POLITE: one request at a time, HAGA_SYNC.paceMs apart, an honest user agent (haga-read.ts HAGA_UA); the optional reads
 * (new devices, repair pages) stop at HAGA_SYNC.readBudgetMs so the answer reaches eno-cron.sh inside its 900 s.
 * `apply: false` (?dryRun=1) reads everything and writes nothing — no row, no upload, no kv.
 */
import { createHash } from 'node:crypto'
import { inferBrand } from './brand-infer'
import { HAGA_IMPORT_TEXT } from './haga-import-baseline'
import {
  HAGA, HAGA_EXTERNAL_PREFIX, SERVICE_GROUPS, groupHagaServices, hagaReadOn, hagaSellerRefusal, hagaUsedPriceBlock, mapHagaServiceGroup,
  mapHagaUsed, type HagaPlan, type HagaRead, type HagaRecord, type HagaSeller,
} from './haga-partner'
import { HAGA_LIST_PATHS, parseHagaPage, walkHagaList, type HagaFetch, type HagaListItem, type HagaPageRead } from './haga-read'
import { licenceClearedWhere } from './licence-stamp'
import { nhatotStartingRank } from './nhatot-listing'
import { mayReconcile } from './partner-fetch'
import { partnerSourceUrlOk } from './partner-source-link'
import { restockReport, screenRestock, type RestockDb } from './restock-screen'
import { titleModel } from './title-model'

export const HAGA_SYNC = {
  /** Between two requests to HAGA (partner-fetch.ts DELAY_MS). */
  paceMs: 1_200,
  /** The optional reads — new devices, repair pages, photos — start only before this much of the night has gone. */
  readBudgetMs: 9 * 60_000,
  /** No create starts after this: the answer must reach eno-cron.sh's 900 s curl with the writes behind it. */
  createDeadlineMs: 12 * 60_000,
  /** Listings created in one night (new devices and new repair groups together); the rest wait for the next night. */
  createCap: 25,
  /** Repair pages read in one night (each is two requests). */
  serviceReadCap: 120,
  /** A repair page read longer ago than this is read again, oldest first, when the night has room. */
  rotateAfterMs: 14 * 86_400_000,
  /** mayReconcile's floors (partner-stock's): a walk must account for this many / this share of the live devices. */
  minRows: 20,
  minFraction: 0.5,
  /** A price that moves by more than this share is held for a person (a typo on HAGA's side is likelier than a halving). */
  priceMoveMax: 0.5,
  /** A repair table that would lose more than this share of its lines in one night is held. */
  groupShrinkMax: 0.5,
} as const

export const HAGA_SYNC_KV = { lock: 'haga-sync:v1:lock', text: 'haga-sync:v1:text', services: 'haga-sync:v1:services', sold: 'haga-sync:v1:sold' } as const
/** Bump when what a cached repair page holds changes shape: the cache is then read afresh over the next nights. */
const SERVICES_CACHE_V = 1
/** The import's photo floor (scripts/import-haga.ts PHOTO_FLOOR). */
export const HAGA_PHOTO_FLOOR = { minShortEdge: 300 } as const
const DESCRIPTION_MAX = 5000

// ─── rows and the unedited rule ─────────────────────────────────────────────────────────────────

export type HagaRow = {
  id: string
  externalId: string
  status: string
  price: number
  title: string
  titleVi: string | null
  description: string
  descriptionVi: string | null
  soldChannel: string | null
  soldAt: Date | null
}
type Texts = Pick<HagaRow, 'title' | 'titleVi' | 'description' | 'descriptionVi'>

/** The record of a row's four texts (haga-import-baseline.ts holds the import's). */
export const textSha = (t: Texts) =>
  createHash('sha256').update([t.title, t.titleVi ?? '', t.description, t.descriptionVi ?? ''].join('\u0000')).digest('hex').slice(0, 24)

/** True while the row's text is exactly what eno last wrote: this job's own record first, else the import's. */
export function uneditedText(row: HagaRow, kept: Readonly<Record<string, string>>): boolean {
  const base = Object.prototype.hasOwnProperty.call(kept, row.id) ? kept[row.id] : HAGA_IMPORT_TEXT[row.externalId.slice(HAGA_EXTERNAL_PREFIX.length)]
  return !!base && textSha(row) === base
}

const GROUP_IDS = new Set(SERVICE_GROUPS.map((g) => `${HAGA_EXTERNAL_PREFIX}service-${g.key}`))
/** A product path as HAGA's lists print it. A list path of any other shape is never fetched. */
export const HAGA_PRODUCT_PATH = /^\/([a-z0-9][a-z0-9-]*)\.html$/i
const HAGA_ORIGIN = new URL(HAGA.site).origin
/**
 * The URL of a path HAGA's own HTML printed (an image, a product), or null — ⛔ only ever HAGA's own site: a path that would
 * resolve anywhere else ("//host", "/\\host", "@host/…") is never fetched.
 */
export function hagaUrl(path: string): string | null {
  if (!path.startsWith('/')) return null
  try { return new URL(path, HAGA.site).origin === HAGA_ORIGIN ? `${HAGA.site}${path}` : null } catch { return null }
}
/** A used device's externalId from its list path ("/iphone-13-128gb-cu-dep.html" → "hagasmartech:iphone-13-128gb-cu-dep"). */
export function usedExternalId(path: string): string | null {
  const m = HAGA_PRODUCT_PATH.exec(path)
  return m && !GROUP_IDS.has(`${HAGA_EXTERNAL_PREFIX}${m[1]}`) ? `${HAGA_EXTERNAL_PREFIX}${m[1]}` : null
}
export const usedPathOf = (externalId: string) => `/${externalId.slice(HAGA_EXTERNAL_PREFIX.length)}.html`

const READ_AT = {
  used: { en: /^# Price\n- .+, as HAGA publishes it \(read (.+)\)\.$/m, vi: /^# Giá\n- .+, theo giá HAGA công bố \(cập nhật (.+)\)\.$/m },
  service: { en: /Prices as HAGA publishes them \(read ([^)]+)\)\./, vi: /Giá theo bảng giá HAGA công bố \(cập nhật ([^)]+)\)\./ },
}
/** The day a row's prices were read, as its own text prints it; null when the text carries no such line. */
export function readOf(row: Texts, kind: 'used' | 'service'): HagaRead | null {
  const en = READ_AT[kind].en.exec(row.description)?.[1]
  const vi = READ_AT[kind].vi.exec(row.descriptionVi ?? '')?.[1]
  return en && vi ? { en, vi } : null
}

/**
 * A used device's text at a new price: its dated price block swapped for the new one, nothing else touched. Only for a text
 * uneditedText vouches for — there the block is the builder's own (hagaUsedPriceBlock) at the row's price, exactly once.
 */
export function swapUsedPrice(row: HagaRow, to: number, read: HagaRead): { description: string; descriptionVi: string } | { why: string } {
  const was = readOf(row, 'used')
  if (!was || row.descriptionVi === null) return { why: 'no dated price line' }
  const next: string[] = []
  for (const [text, lang] of [[row.description, 'en'], [row.descriptionVi, 'vi']] as const) {
    const parts = text.split(hagaUsedPriceBlock(row.price, was, lang))
    if (parts.length !== 2) return { why: `the ${lang} price line is not the row's price, once` }
    const t = parts.join(hagaUsedPriceBlock(to, read, lang))
    if (t.length > DESCRIPTION_MAX) return { why: 'over 5,000 characters' }
    next.push(t)
  }
  return { description: next[0], descriptionVi: next[1] }
}

// ─── used devices: the diff and the floors ──────────────────────────────────────────────────────

export type UsedPlan = {
  activeHeld: number
  matched: number
  price: { row: HagaRow; to: number }[]
  priceHeld: { row: HagaRow; to: number }[]
  gone: HagaRow[]
  relisted: { row: HagaRow; to: number }[]
  fresh: HagaListItem[]
  unpriced: number
  unreadable: string[]
}

const plausible = (from: number, to: number) => to >= from * (1 - HAGA_SYNC.priceMoveMax) && to <= from * (1 + HAGA_SYNC.priceMoveMax)

/** HAGA's used list (a complete walk) against the rows: what moved, what is new, what is missing. Pure. */
export function planUsed(rows: HagaRow[], items: HagaListItem[]): UsedPlan {
  const used = rows.filter((r) => !GROUP_IDS.has(r.externalId))
  const byId = new Map(used.map((r) => [r.externalId, r]))
  const listed = new Set<string>()
  const plan: UsedPlan = { activeHeld: 0, matched: 0, price: [], priceHeld: [], gone: [], relisted: [], fresh: [], unpriced: 0, unreadable: [] }
  for (const it of items) {
    const ext = usedExternalId(it.path)
    if (!ext) { plan.unreadable.push(it.path); continue }
    listed.add(ext)
    const row = byId.get(ext)
    if (!row) { if (it.price) plan.fresh.push(it); else plan.unpriced++; continue }
    if (row.status === 'active') {
      plan.matched++
      if (it.price && it.price !== row.price) (plausible(row.price, it.price) ? plan.price : plan.priceHeld).push({ row, to: it.price })
    } else if (row.status === 'sold' && row.soldChannel === null && row.soldAt === null && it.price) {
      // Only a row this job (or a stock job) sold: a sale a person recorded carries soldAt or soldChannel.
      plan.relisted.push({ row, to: it.price })
    }
    // Any other status (hidden, removed, a person's sale…) is a person's decision: left alone.
  }
  const active = used.filter((r) => r.status === 'active')
  plan.activeHeld = active.length
  plan.gone = active.filter((r) => !listed.has(r.externalId))
  return plan
}

/** At most a third of the live devices may go in one night (at least three): more is a broken read far more often than a fact. */
export const retireCap = (active: number) => Math.max(3, Math.floor(active / 3))

/** Why tonight's used list may not be acted on, or null. */
export function usedRefusal(plan: UsedPlan): string | null {
  if (plan.activeHeld && !mayReconcile({ matched: plan.matched, activeHeld: plan.activeHeld, complete: true }, { minRows: HAGA_SYNC.minRows, minFraction: HAGA_SYNC.minFraction })) {
    return `the used list accounts for ${plan.matched} of ${plan.activeHeld} live devices`
  }
  if (plan.gone.length > retireCap(plan.activeHeld)) return `${plan.gone.length} of ${plan.activeHeld} live devices are missing from the used list (at most ${retireCap(plan.activeHeld)} a night)`
  return null
}

/**
 * What a missing device's own page says: gone (sell it), still listed as used (keep it), or nothing certain (keep it, report
 * it). ⛔ A REDIRECT IS NOTHING CERTAIN: a page HAGA renamed would be sold here and listed again under its new name.
 */
export function goneVerdict(r: { status: number; page: HagaPageRead | null; movedAway: boolean }): 'gone' | 'live' | 'unknown' {
  if (r.status === 404 || r.status === 410) return 'gone'
  if (r.status !== 200 || r.movedAway || !r.page) return 'unknown'
  if (r.page.kind === 'discontinued') return 'gone'
  if (r.page.kind === 'used') return 'live'
  return 'unknown'
}

// ─── repairs: the page cache and the groups ─────────────────────────────────────────────────────

export type SvcPage = { at: string; titleVi: string; titleEn: string; introVi: string | null; introEn: string | null; image: string | null; crumbsVi: string[] }
export type SvcEntry = SvcPage | { at: string; refused: string }
export type SvcCache = { v: number; listed: number; items: Record<string, SvcEntry> }
export const emptySvcCache = (): SvcCache => ({ v: SERVICES_CACHE_V, listed: 0, items: {} })
export const svcCacheOf = (raw: SvcCache | null): SvcCache => (raw && raw.v === SERVICES_CACHE_V && raw.items ? raw : emptySvcCache())

/** Tonight's repair pages to read: never read first (in HAGA's order), then the stalest past rotateAfterMs; at most `cap`. */
export function servicesToRead(listed: string[], cache: SvcCache, now: number, cap: number): string[] {
  const has = (p: string) => Object.prototype.hasOwnProperty.call(cache.items, p)
  const at = (p: string) => Date.parse(cache.items[p].at)
  const stale = listed.filter((p) => has(p) && !(now - at(p) <= HAGA_SYNC.rotateAfterMs)).sort((a, b) => at(a) - at(b))
  return [...listed.filter((p) => !has(p)), ...stale].slice(0, cap)
}

/** One repair's two pages → its cache entry (or why it cannot be placed: that is cached too, and read again in rotation). */
export function serviceEntry(vi: HagaPageRead | null, en: HagaPageRead | null, at: string): SvcEntry {
  if (!vi) return { at, refused: 'no page' }
  if (vi.kind !== 'service') return { at, refused: `filed as ${vi.kind}` }
  if (!en) return { at, refused: 'no English page' }
  return { at, titleVi: vi.title!, titleEn: en.title!, introVi: vi.intro, introEn: en.intro, image: vi.image, crumbsVi: vi.crumbs }
}

/** A listed repair as the import's HagaRecord: tonight's list price in both languages, the rest from its cached pages. */
export function serviceRecord(it: HagaListItem, e: SvcPage): HagaRecord {
  const page = (title: string, intro: string | null, crumbs: string[]) => ({ title, sku: null, price: it.price, stock: null, intro, image: e.image, gallery: [], crumbs, description: null })
  return {
    slug: it.path.replace(/^\//, ''), url: `${HAGA.site}${it.path}`, kind: 'service', listName: it.name, listPrices: it.price ? [it.price] : [],
    vi: page(e.titleVi, e.introVi, e.crumbsVi), en: page(e.titleEn, e.introEn, []),
  }
}

const sameText = (a: Texts, b: Texts) => a.title === b.title && a.titleVi === b.titleVi && a.description === b.description && a.descriptionVi === b.descriptionVi
/** Lines in a group's English table. */
export const tableLines = (description: string) => (description.split('# Prices by model\n')[1] ?? '').split('\n').filter((l) => l.startsWith('- ')).length

export type GroupAction =
  | { key: string; act: 'same'; row: HagaRow }
  | { key: string; act: 'write'; row: HagaRow; plan: HagaPlan; lines: number }
  | { key: string; act: 'priceOnly'; row: HagaRow; to: number; lines: number }
  | { key: string; act: 'hold'; row: HagaRow | null; why: string }
  | { key: string; act: 'create'; plan: HagaPlan; lines: number }

/**
 * Every repair group against HAGA's list and the page cache. `waiting` while a listed, priced repair is not cached yet: a
 * table built without it could drop its line (or file it nowhere). Pure.
 */
export function planGroups(rows: HagaRow[], items: HagaListItem[], cache: SvcCache, read: HagaRead, kept: Readonly<Record<string, string>>):
  { waiting: number } | { actions: GroupAction[]; refused: { slug: string; reason: string }[] } {
  const priced = items.filter((i) => i.price !== null)
  const waiting = priced.filter((i) => !Object.prototype.hasOwnProperty.call(cache.items, i.path)).length
  if (waiting) return { waiting }
  const records = priced.flatMap((i) => { const e = cache.items[i.path]; return 'refused' in e ? [] : [serviceRecord(i, e)] })
  const { groups, refused } = groupHagaServices(records)
  const actions: GroupAction[] = []
  for (const g of SERVICE_GROUPS) {
    const row = rows.find((r) => r.externalId === `${HAGA_EXTERNAL_PREFIX}service-${g.key}`) ?? null
    const its = groups.find((x) => x.group.key === g.key)?.items ?? []
    // ⛔ A repair group is never sold: one HAGA no longer offers is held for a person, exactly as it is.
    if (!its.length) { if (row) actions.push({ key: g.key, act: 'hold', row, why: 'HAGA lists no repair for it tonight' }); continue }
    if (!row) {
      const m = mapHagaServiceGroup(g, its, read)
      actions.push(m.ok ? { key: g.key, act: 'create', plan: m.plan, lines: its.length } : { key: g.key, act: 'hold', row: null, why: `${m.reason}: ${m.detail}` })
      continue
    }
    if (row.status !== 'active') { actions.push({ key: g.key, act: 'hold', row, why: `the listing is ${row.status}` }); continue }
    // Unchanged when the table rebuilt on the row's own day reads exactly as the row does: no new day is printed for nothing.
    const was = readOf(row, 'service')
    const same = was ? mapHagaServiceGroup(g, its, was) : null
    if (same?.ok && sameText(same.plan.row, row) && same.plan.row.price === row.price) { actions.push({ key: g.key, act: 'same', row }); continue }
    const next = mapHagaServiceGroup(g, its, read)
    if (!next.ok) { actions.push({ key: g.key, act: 'hold', row, why: `${next.reason}: ${next.detail}` }); continue }
    const before = tableLines(row.description)
    if (its.length < before * (1 - HAGA_SYNC.groupShrinkMax)) { actions.push({ key: g.key, act: 'hold', row, why: `the table would shrink from ${before} to ${its.length} lines` }); continue }
    if (uneditedText(row, kept)) actions.push({ key: g.key, act: 'write', row, plan: next.plan, lines: its.length })
    else if (next.plan.row.price !== row.price) actions.push({ key: g.key, act: 'priceOnly', row, to: next.plan.row.price, lines: its.length })
    else actions.push({ key: g.key, act: 'hold', row, why: 'edited since eno wrote it: its table is left as it is' })
  }
  return { actions, refused }
}

// ─── the night ──────────────────────────────────────────────────────────────────────────────────

type Where = Record<string, unknown>
/** The database the night uses — a PrismaClient satisfies it (the route passes `db`). */
export type HagaSyncDb = {
  handle: { findUnique(a: { where: { handle: string }; select: { sellerId: true } }): Promise<{ sellerId: string | null } | null> }
  seller: { findUnique(a: { where: { id: string }; select: Where }): Promise<{ id: string; ownerId: string | null; officialPartner: boolean; trustScore: number; owner: { email: string | null } | null } | null> }
  listing: {
    findMany(a: { where: Where; select: Where }): Promise<HagaRow[]>
    updateMany(a: { where: Where; data: Where }): Promise<{ count: number }>
    create(a: { data: Where; select: { id: true } }): Promise<{ id: string }>
  }
  brand: { findMany(a: { select: { slug: true } }): Promise<{ slug: string }[]> }
  category: { findMany(a: { where: Where; select: { id: true; slug: true } }): Promise<{ id: string; slug: string }[]> }
  $executeRaw(q: TemplateStringsArray, ...v: unknown[]): Promise<number>
}

export type HagaSyncDeps = {
  db: HagaSyncDb
  get: HagaFetch
  getBytes: (url: string) => Promise<Buffer | null>
  sleep: (ms: number) => Promise<void>
  /** Milliseconds, the night's clock. */
  now: () => number
  kv: { get<T>(key: string): Promise<T | null>; set(key: string, value: unknown, opts?: { nx?: boolean; ex?: number }): Promise<'OK' | null>; del(key: string): Promise<void> }
  /** The seller identity gate for the storefront's owner (compliance/seller-publish-gate.ts sellerPublishDecision). */
  publishDecision: (ownerId: string) => Promise<{ ok: true } | { ok: false; code: string }>
  /** eno's own desk storefronts, for the licence guard on a revive (edition-scope.ts deskSellerIds). */
  desk: () => Promise<string[]>
  /** The photo's verdict under the import's floor (import-photo-check.ts imageVerdict(measureImage(…))). */
  photoVerdict: (body: Buffer) => Promise<string>
  /** Resize, mark and store a photo; its public URL or null (host-product-image.ts, as the import). */
  upload: (body: Buffer, slug: string) => Promise<string | null>
  queuePhotos: (ids: string[]) => Promise<unknown>
  revalidate: (ids: string[]) => void
  log: (line: string) => void
}

/**
 * One write, logged BEFORE it is made (the container log keeps the intent if the night dies mid-write) and settled after it:
 * `applied` true when it changed the row, false when the row had changed meanwhile and the write matched nothing (nothing to
 * undo), absent when the write failed (counted in writeErrors).
 */
export type HagaJournal = { op: 'sold' | 'price' | 'priceOnly' | 'revive' | 'group' | 'groupPrice' | 'create'; id?: string; externalId: string; before?: Record<string, unknown>; after: Record<string, unknown>; applied?: boolean }
export type HagaSyncResult = { ok: boolean; apply: boolean; status: number; body: Record<string, unknown> }

const sha1 = (b: Buffer) => createHash('sha1').update(b).digest('hex')
const ROW_SELECT = { id: true, externalId: true, status: true, price: true, title: true, titleVi: true, description: true, descriptionVi: true, soldChannel: true, soldAt: true } as const

export async function runHagaSync(deps: HagaSyncDeps, opts: { apply: boolean }): Promise<HagaSyncResult> {
  const { db } = deps
  const { apply } = opts
  const t0 = deps.now()
  const nowIso = new Date(t0).toISOString()
  const read = hagaReadOn(new Date(t0))
  let requests = 0
  const get: HagaFetch = async (url, init) => { requests++; return deps.get(url, init) }
  const pace = () => deps.sleep(HAGA_SYNC.paceMs)
  const inBudget = () => deps.now() - t0 < HAGA_SYNC.readBudgetMs
  const red = (why: string, extra: Record<string, unknown> = {}): HagaSyncResult => {
    deps.log(`RED — nothing written: ${why}`)
    return { ok: false, apply, status: 502, body: { ok: false, apply, red: why, wrote: 0, requests, elapsedMs: deps.now() - t0, ...extra } }
  }

  if (apply && (await deps.kv.set(HAGA_SYNC_KV.lock, nowIso, { nx: true, ex: 1800 })) !== 'OK') {
    return { ok: true, apply, status: 200, body: { ok: true, apply, skipped: 'another run holds the lock' } }
  }
  try {
    // ── the storefront: HAGA's own, eno-held, official (as the import) ──
    const h = await db.handle.findUnique({ where: { handle: HAGA.handle }, select: { sellerId: true } })
    // edition-lint-allow: the ONE HAGA storefront by its handle, re-checked by hagaSellerRefusal below; never rendered.
    const s = h?.sellerId ? await db.seller.findUnique({ where: { id: h.sellerId }, select: { id: true, ownerId: true, officialPartner: true, trustScore: true, owner: { select: { email: true } } } }) : null
    const seller: HagaSeller | null = s ? { id: s.id, ownerId: s.ownerId, ownerEmail: s.owner?.email ?? null, officialPartner: s.officialPartner, trustScore: s.trustScore } : null
    const refusal = hagaSellerRefusal(seller)
    if (refusal || !seller) return red(refusal ?? 'no storefront')
    // edition-lint-allow: a write job's read of its own rows on the one HAGA storefront (sellerId above); never rendered.
    const rows = await db.listing.findMany({ where: { sellerId: seller.id, externalId: { startsWith: HAGA_EXTERNAL_PREFIX } }, select: ROW_SELECT })

    // ── the two lists, whole, or nothing ──
    const usedWalk = await walkHagaList(HAGA.site, HAGA_LIST_PATHS.used, get, deps.sleep, HAGA_SYNC.paceMs)
    if (!usedWalk.complete) return red(`incomplete read: ${usedWalk.why}`)
    await pace()
    const svcWalk = await walkHagaList(HAGA.site, HAGA_LIST_PATHS.service, get, deps.sleep, HAGA_SYNC.paceMs)
    if (!svcWalk.complete) return red(`incomplete read: ${svcWalk.why}`)
    const used = planUsed(rows, usedWalk.items)
    const usedWhy = usedRefusal(used)
    if (usedWhy) return red(usedWhy, { gone: used.gone.map((r) => r.externalId) })
    const cache = svcCacheOf(await deps.kv.get<SvcCache>(HAGA_SYNC_KV.services))
    const svcItems = svcWalk.items.filter((i) => HAGA_PRODUCT_PATH.test(i.path))
    const svcPriced = svcItems.filter((i) => i.price !== null)
    if (cache.listed >= HAGA_SYNC.minRows && svcPriced.length < cache.listed * HAGA_SYNC.minFraction) return red(`the repair list shrank from ${cache.listed} to ${svcPriced.length} priced repairs`)
    const kept = { ...((await deps.kv.get<Record<string, string>>(HAGA_SYNC_KV.text)) ?? {}) }

    const page = async (url: string) => {
      await pace()
      try {
        const r = await get(url)
        const movedAway = r.status === 200 && !!r.url && new URL(r.url).pathname !== new URL(url).pathname
        return { status: r.status, page: r.status === 200 ? parseHagaPage(r.text) : null, movedAway }
      } catch { return { status: 0, page: null, movedAway: false } }
    }
    /** The page's English twin (its own hreflang link, on HAGA's site only); `definite` false when it did not answer. */
    const english = async (vi: HagaPageRead): Promise<{ page: HagaPageRead | null; definite: boolean }> => {
      let u: URL | null = null
      try { u = vi.enUrl ? new URL(vi.enUrl) : null } catch { u = null }
      if (!u || u.protocol !== 'https:' || !partnerSourceUrlOk(HAGA.handle, u.href)) return { page: null, definite: true }
      // A page HAGA has not translated yet points its English link at the English home page (measured 2026-12-17): no twin.
      if (!/^\/en\/[^/]+\.html$/.test(u.pathname)) return { page: null, definite: true }
      const r = await page(u.href)
      return { page: r.page && !r.movedAway ? r.page : null, definite: r.status === 200 || r.status === 404 || r.status === 410 }
    }

    // ── a missing device is sold only on its own page's word ──
    const goneSold: HagaRow[] = []
    const goneUnconfirmed: { externalId: string; why: string }[] = []
    for (const row of used.gone) {
      if (!inBudget()) { goneUnconfirmed.push({ externalId: row.externalId, why: 'out of time' }); continue }
      const r = await page(`${HAGA.site}${usedPathOf(row.externalId)}`)
      const v = goneVerdict(r)
      if (v === 'gone') goneSold.push(row)
      else goneUnconfirmed.push({ externalId: row.externalId, why: v === 'live' ? 'its page is still filed as a used product' : r.status !== 200 ? `its page answered ${r.status}` : r.page ? `its page is filed as ${r.page.kind}` : 'its page did not read' })
    }

    // ── new devices: their two pages and their photo, up to the night's cap ──
    type Draft = { plan: HagaPlan; photos: Buffer[] }
    const drafts: Draft[] = []
    const refusedNew: { path: string; why: string }[] = []
    let deferred = 0
    for (const it of used.fresh) {
      if (drafts.length >= HAGA_SYNC.createCap || !inBudget()) { deferred++; continue }
      const vi = await page(`${HAGA.site}${it.path}`)
      // On HAGA's COMPLETE used list is what makes a device used — the import's own rule; HAGA files its iMacs and Mac minis
      // under "MacBook & iMac", not "Sản phẩm cũ" (measured 2026-12-17). Only a page filed as sold or as a repair is refused.
      if (!vi.page || vi.movedAway || vi.page.kind === 'discontinued' || vi.page.kind === 'service') { refusedNew.push({ path: it.path, why: vi.page ? `filed as ${vi.page.kind}` : `page answered ${vi.status}` }); continue }
      if (vi.page.price !== it.price) { refusedNew.push({ path: it.path, why: `page price ${vi.page.price} ≠ list price ${it.price}` }); continue }
      const record: HagaRecord = { slug: it.path.slice(1), url: `${HAGA.site}${it.path}`, kind: 'used', listName: it.name, listPrices: [it.price!], vi: vi.page, en: (await english(vi.page)).page }
      const m = mapHagaUsed(record, read)
      if (!m.ok) { refusedNew.push({ path: it.path, why: `${m.reason}: ${m.detail}` }); continue }
      const cover = hagaUrl(m.plan.images[0])
      if (!cover) { refusedNew.push({ path: it.path, why: 'photo not on HAGA\'s site' }); continue }
      await pace()
      const body = await deps.getBytes(cover).catch(() => null)
      requests++
      const verdict = body ? await deps.photoVerdict(body) : 'fetchFailed'
      if (!body || verdict === 'undecodable' || verdict === 'tooSmall' || verdict === 'fetchFailed') { refusedNew.push({ path: it.path, why: `photo ${verdict}` }); continue }
      drafts.push({ plan: m.plan, photos: [body] })
    }

    // ── repair pages into the cache, then the groups ──
    let svcRead = 0
    for (const path of servicesToRead(svcPriced.map((i) => i.path), cache, t0, HAGA_SYNC.serviceReadCap)) {
      if (!inBudget()) break
      const vi = await page(hagaUrl(path)!)
      // ⛔ Only a DEFINITE answer is cached (a cached refusal leaves the repair out of its table for weeks): a page, either
      // language, that did not load is tried again the next night.
      if (vi.status !== 200 && vi.status !== 404 && vi.status !== 410) continue
      const en = vi.page && !vi.movedAway && vi.page.kind === 'service' ? await english(vi.page) : { page: null, definite: true }
      if (!en.definite) continue
      cache.items[path] = serviceEntry(vi.movedAway ? null : vi.page, en.page, nowIso)
      svcRead++
    }
    const listedNow = new Set(svcItems.map((i) => i.path))
    for (const p of Object.keys(cache.items)) if (!listedNow.has(p)) delete cache.items[p]
    cache.listed = svcPriced.length
    const groups = planGroups(rows, svcItems, cache, read, kept)
    const groupActions = 'actions' in groups ? groups.actions : []
    const groupCreates = groupActions.filter((a): a is Extract<GroupAction, { act: 'create' }> => a.act === 'create')
    // A new group's photos: its own HAGA images, distinct, the cover first (as the import).
    const groupDrafts: Draft[] = []
    for (const a of groupCreates) {
      if (drafts.length + groupDrafts.length >= HAGA_SYNC.createCap || !inBudget()) { deferred++; continue }
      const photos: Buffer[] = []
      for (const [i, img] of a.plan.images.entries()) {
        const url = hagaUrl(img)
        if (url) await pace()
        const body = url ? await deps.getBytes(url).catch(() => null) : null
        if (url) requests++
        const v = body ? await deps.photoVerdict(body) : 'fetchFailed'
        const ok = !!body && v !== 'undecodable' && v !== 'tooSmall' && v !== 'fetchFailed'
        if (!ok && i === 0) break
        if (ok && !photos.some((p) => sha1(p) === sha1(body!))) photos.push(body!)
      }
      if (photos.length) groupDrafts.push({ plan: a.plan, photos })
      else refusedNew.push({ path: a.plan.row.externalId, why: 'the cover photo did not pass' })
    }

    // ── a device HAGA lists again: back only if THIS JOB sold it (its own record, kv HAGA_SYNC_KV.sold) at a plausible price ──
    // ⛔ Never a sale a person recorded: the dashboard, the availability review and the partner API all write 'sold' with no
    // soldAt, so the row's own columns cannot tell. A lost record (kv is unlogged) only leaves rows to a person (reported).
    const soldByJob = new Set((await deps.kv.get<string[]>(HAGA_SYNC_KV.sold)) ?? [])
    const revivable = used.relisted.filter(({ row, to }) => soldByJob.has(row.id) && plausible(row.price, to))
    const relistedHeld = used.relisted.filter((r) => !revivable.includes(r)).map(({ row, to }) => ({
      externalId: row.externalId, from: row.price, to, why: soldByJob.has(row.id) ? 'the price moved by more than half' : 'not sold by this job',
    }))

    // ── the gate: creates and revives publish, so the owner must be allowed to ──
    const needsGate = drafts.length + groupDrafts.length + revivable.length > 0
    const gate = needsGate && seller.ownerId ? await deps.publishDecision(seller.ownerId) : { ok: true as const }
    const gateCode = gate.ok ? null : gate.code

    const journal: HagaJournal[] = []
    const note = (e: HagaJournal) => { journal.push(e); deps.log(`journal ${JSON.stringify(e)}`); return e }
    const settle = (e: HagaJournal, applied: boolean) => { e.applied = applied; deps.log(`journal ${e.op} ${e.id ?? e.externalId}: ${applied ? 'applied' : 'not applied — the row changed meanwhile'}`) }
    const touched: string[] = []
    let writeErrors = 0
    const tally = { sold: 0, priced: 0, priceOnly: 0, revived: 0, created: 0, groupsWritten: 0, groupsPriced: 0 }
    let restock: ReturnType<typeof restockReport> = {}
    const priceOnly: { externalId: string; why: string }[] = []
    const attempt = async (what: string, fn: () => Promise<void>) => {
      try { await fn() } catch (e) { writeErrors++; deps.log(`write failed (${what}): ${(e as Error).message}`) }
    }

    if (apply) {
      for (const row of goneSold) {
        await attempt(`sold ${row.externalId}`, async () => {
          const e = note({ op: 'sold', id: row.id, externalId: row.externalId, before: { status: 'active' }, after: { status: 'sold' } })
          const { count } = await db.listing.updateMany({ where: { id: row.id, status: 'active' }, data: { status: 'sold' } })
          settle(e, count > 0)
          if (count) { tally.sold++; touched.push(row.id); soldByJob.add(row.id) }
        })
      }
      for (const { row, to } of used.price) {
        await attempt(`price ${row.externalId}`, async () => {
          const swap = uneditedText(row, kept) ? swapUsedPrice(row, to, read) : { why: 'edited since eno wrote it' }
          if ('why' in swap) {
            const e = note({ op: 'priceOnly', id: row.id, externalId: row.externalId, before: { price: row.price }, after: { price: to, textHeld: swap.why } })
            const { count } = await db.listing.updateMany({ where: { id: row.id, status: 'active', price: row.price }, data: { price: to } })
            settle(e, count > 0)
            if (count) { tally.priceOnly++; touched.push(row.id); priceOnly.push({ externalId: row.externalId, why: swap.why }) }
            return
          }
          const e = note({ op: 'price', id: row.id, externalId: row.externalId, before: { price: row.price, description: row.description, descriptionVi: row.descriptionVi }, after: { price: to, read } })
          // Conditional on the text it read: an admin's edit landing meanwhile wins.
          const { count } = await db.listing.updateMany({
            where: { id: row.id, status: 'active', price: row.price, title: row.title, titleVi: row.titleVi, description: row.description, descriptionVi: row.descriptionVi },
            data: { price: to, description: swap.description, descriptionVi: swap.descriptionVi },
          })
          settle(e, count > 0)
          if (count) { tally.priced++; touched.push(row.id); kept[row.id] = textSha({ ...row, ...swap }) }
        })
      }
      // ⛔ A REVIVE PUBLISHES: the identity gate first, then the restock screen (a banned text stays down, hidden).
      if (revivable.length && !gateCode) {
        let screened: { desk: string[]; ids: string[] } | null = null
        await attempt('revive screen', async () => {
          const screen = await screenRestock(db as unknown as RestockDb, revivable.map((r) => r.row.id), HAGA.name)
          restock = restockReport(screen)
          screened = { desk: await deps.desk(), ids: screen.restock }
        })
        const ok = screened as { desk: string[]; ids: string[] } | null
        for (const { row, to } of ok ? revivable.filter((r) => ok.ids.includes(r.row.id)) : []) {
          await attempt(`revive ${row.externalId}`, async () => {
            const swap = uneditedText(row, kept) && to !== row.price ? swapUsedPrice(row, to, read) : null
            const text = swap && !('why' in swap) ? swap : null
            const e = note({ op: 'revive', id: row.id, externalId: row.externalId, before: { status: 'sold', price: row.price, ...(text ? { description: row.description, descriptionVi: row.descriptionVi } : {}) }, after: { status: 'active', price: to } })
            const { count } = await db.listing.updateMany({
              where: { AND: [{ id: row.id, status: 'sold', soldChannel: null, soldAt: null, description: row.description }, licenceClearedWhere(ok!.desk)] },
              data: { status: 'active', price: to, ...(text ?? {}) },
            })
            settle(e, count > 0)
            if (count) { tally.revived++; touched.push(row.id); soldByJob.delete(row.id); if (text) kept[row.id] = textSha({ ...row, ...text }) }
          })
        }
      }
      for (const a of groupActions) {
        if (a.act === 'write') {
          await attempt(`group ${a.key}`, async () => {
            const r = a.plan.row
            const e = note({ op: 'group', id: a.row.id, externalId: a.row.externalId, before: { price: a.row.price, title: a.row.title, titleVi: a.row.titleVi, description: a.row.description, descriptionVi: a.row.descriptionVi }, after: { price: r.price, lines: a.lines, read } })
            const { count } = await db.listing.updateMany({
              where: { id: a.row.id, status: 'active', price: a.row.price, title: a.row.title, titleVi: a.row.titleVi, description: a.row.description, descriptionVi: a.row.descriptionVi },
              data: { title: r.title, titleVi: r.titleVi, description: r.description, descriptionVi: r.descriptionVi, price: r.price, searchText: r.searchText },
            })
            settle(e, count > 0)
            if (count) { tally.groupsWritten++; touched.push(a.row.id); kept[a.row.id] = textSha(r) }
          })
        } else if (a.act === 'priceOnly') {
          await attempt(`group price ${a.key}`, async () => {
            const e = note({ op: 'groupPrice', id: a.row.id, externalId: a.row.externalId, before: { price: a.row.price }, after: { price: a.to, textHeld: 'edited since eno wrote it' } })
            const { count } = await db.listing.updateMany({ where: { id: a.row.id, status: 'active', price: a.row.price }, data: { price: a.to } })
            settle(e, count > 0)
            if (count) { tally.groupsPriced++; touched.push(a.row.id) }
          })
        }
      }
      // ⛔ THE CREATES: gated, capped, journaled before and after, each with its photo queued and its staff link.
      if (!gateCode && (drafts.length || groupDrafts.length)) {
        const categories = await db.category.findMany({ where: { slug: { in: ['electronics', 'services'] } }, select: { id: true, slug: true } })
        const knownBrands = (await db.brand.findMany({ select: { slug: true } })).map((b) => b.slug)
        const created: string[] = []
        for (const d of [...drafts, ...groupDrafts]) {
          if (deps.now() - t0 > HAGA_SYNC.createDeadlineMs) { deferred++; continue }
          await attempt(`create ${d.plan.row.externalId}`, async () => {
            const { categorySlug, ...fields } = d.plan.row
            const categoryId = categories.find((c) => c.slug === categorySlug)?.id
            if (!categoryId) throw new Error(`no ${categorySlug} category`)
            const urls: string[] = []
            for (const [i, body] of d.photos.entries()) {
              const url = await deps.upload(body, `${HAGA.handle}-${sha1(body).slice(0, 16)}`)
              if (url) urls.push(url)
              else if (i === 0) break
            }
            if (!urls.length) throw new Error('the cover did not upload')
            // Brand and model as the catalogue spells them (UCP: a real Brand row, the model without its make).
            // (scripts/fill-title-models.ts's rule: the title's model only under the same make; a make only with its Brand row.)
            const inferred = categorySlug === 'electronics' ? inferBrand(fields.title, fields.titleVi, fields.subcategorySlug, knownBrands) : null
            const named = categorySlug === 'electronics' ? titleModel(fields.title, fields.subcategorySlug) : null
            const brandSlug = inferred ?? (named && knownBrands.includes(named.brandSlug) ? named.brandSlug : null)
            const model = named && brandSlug === named.brandSlug ? named.model : null
            const now = new Date(deps.now())
            const e = note({ op: 'create', externalId: fields.externalId, after: { price: fields.price, photos: urls.length, source: d.plan.sourceUrl } })
            const made = await db.listing.create({
              data: {
                ...fields, brandSlug, model,
                categoryId, sellerId: seller.id,
                // ⛔ `verified` is the publication gate: asked above (the identity gate), as the import asked it.
                status: 'active', verified: true,
                images: JSON.stringify([...new Set(urls)]),
                postedAt: now, availabilityConfirmedAt: now,
                sellerTrustScore: seller.trustScore,
                rankScore: nhatotStartingRank(now, seller.trustScore, now.getTime()),
              },
              select: { id: true },
            })
            created.push(made.id); touched.push(made.id); tally.created++
            kept[made.id] = textSha(fields)
            e.id = made.id
            settle(e, true)
            if (partnerSourceUrlOk(HAGA.handle, d.plan.sourceUrl)) {
              await db.$executeRaw`INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt") VALUES (${made.id}, ${d.plan.sourceUrl}, (now() AT TIME ZONE 'UTC')) ON CONFLICT ("listingId") DO NOTHING`
            }
          })
        }
        if (created.length) await deps.queuePhotos(created).catch((e) => { writeErrors++; deps.log(`photo check NOT queued for ${created.join(', ')}: ${(e as Error).message}`) })
      }
      if (touched.length) deps.revalidate(touched)
      // The records the next night reads. A lost record only makes rows read as edited (price alone, reported): the safe side.
      await deps.kv.set(HAGA_SYNC_KV.text, kept).catch((e) => { writeErrors++; deps.log(`text record not kept: ${(e as Error).message}`) })
      await deps.kv.set(HAGA_SYNC_KV.services, cache).catch((e) => { writeErrors++; deps.log(`repair cache not kept: ${(e as Error).message}`) })
      await deps.kv.set(HAGA_SYNC_KV.sold, [...soldByJob]).catch((e) => { writeErrors++; deps.log(`sold record not kept: ${(e as Error).message}`) })
    }

    const gateBlocked = !!gateCode && needsGate
    const ok = writeErrors === 0 && !gateBlocked
    const body = {
      ok, apply,
      ...(gateBlocked ? { gateRefused: gateCode } : {}),
      writeErrors,
      ...restock,
      totals: {
        ...tally,
        priceHeld: used.priceHeld.length, goneUnconfirmed: goneUnconfirmed.length,
        newPlanned: drafts.length + groupDrafts.length, newDeferred: deferred, newRefused: refusedNew.length,
        servicesRead: svcRead, servicesWaiting: 'waiting' in groups ? groups.waiting : 0,
      },
      read: { usedListed: usedWalk.items.length, usedPages: usedWalk.pages, repairsListed: svcWalk.items.length, repairsUnreadable: svcWalk.items.length - svcItems.length, repairPages: svcWalk.pages, requests, elapsedMs: deps.now() - t0 },
      used: {
        activeHeld: used.activeHeld, matched: used.matched, unpriced: used.unpriced, unreadable: used.unreadable,
        ...(apply ? {} : {
          wouldSell: goneSold.map((r) => r.externalId),
          wouldPrice: used.price.map(({ row, to }) => ({ externalId: row.externalId, from: row.price, to, text: uneditedText(row, kept) ? 'moves with it' : 'held (edited)' })),
          wouldRevive: revivable.map(({ row, to }) => ({ externalId: row.externalId, to })),
          wouldCreate: [...drafts, ...groupDrafts].map((d) => ({ externalId: d.plan.row.externalId, price: d.plan.row.price, title: d.plan.row.title })),
        }),
        priceOnly, priceHeld: used.priceHeld.map(({ row, to }) => ({ externalId: row.externalId, from: row.price, to })),
        goneUnconfirmed, relistedHeld, refusedNew,
      },
      groups: 'waiting' in groups
        ? { waiting: groups.waiting }
        : {
            actions: groupActions.map((a) => ({ key: a.key, act: a.act, ...('lines' in a ? { lines: a.lines } : {}), ...('why' in a ? { why: a.why } : {}), ...('plan' in a ? { price: a.plan.row.price } : {}) })),
            // Repairs no group takes (HAGA's iPad, Apple Watch and laptop repairs have none: noDevice), by reason.
            refused: groups.refused.reduce<Record<string, number>>((n, r) => { const k = r.reason.split(' ')[0]; n[k] = (n[k] ?? 0) + 1; return n }, {}),
          },
      journal,
    }
    return { ok, apply, status: ok ? 200 : 500, body }
  } finally {
    // A lock that could not be released expires on its own (30 minutes): the next night is not blocked.
    if (apply) await deps.kv.del(HAGA_SYNC_KV.lock).catch((e: unknown) => deps.log(`lock not released (expires in 30 min): ${(e as Error).message}`))
  }
}
