/**
 * Import an AccessTrade campaign's product feed as affiliate listings.
 *
 * ⛔ EVERY CAMPAIGN IS REFUSED UNLESS ALLOW-LISTED, AND tiki_creator AND ben BY NAME (second-hand focus,
 * owner 2026-10-03 — src/lib/retired-imports.ts). Their new goods were hidden by a journaled hide; a re-import
 * would create them again as active. Their nightly PRICE refresh is a separate, narrower job
 * (src/lib/affiliate-price-refresh.ts).
 * ✅ cellphones_cps AND dienthoaivui ARE ALLOW-LISTED AS USED-ONLY SINCE 2026-11-14 (owner: "import all 2nd hand
 * one with comission"): a feed row is created only when usedForShelf calls it second-hand (isUsedTitle, minus trade-in
 * wording — src/lib/accesstrade-restore.ts), as condition 'used';
 * every other row of the feed is skipped (CellphoneS' new goods stay hidden). For these campaigns the importer is
 * CREATE-ONLY: a SKU we already hold is left exactly as it is, live or not — its price is the nightly job's, and a refresh
 * here would bump the `updatedAt` that scripts/restore-accesstrade-used.ts journaled, so that restore could no longer be
 * undone (opus, diff review 2026-11-14). `--apply` needs `--journal-dir`: each created row is journaled as it is created
 * so `scripts/restore-accesstrade-used.ts --undo <journal>` can take them down.
 * ⛔ ONE RUN PER CAMPAIGN AT A TIME: two runs can each journal a SKU the other created, and `--undo` would then list the other run's row (codex, gate round 14). The run book runs them one after the other.
 * ⚠️ Only until something else writes those rows (translate-imported-listings, the nightly reprice, an admin edit): --undo
 * then leaves them, and scripts/hide-accesstrade.ts is the way back (opus, gate round 9).
 *
 *   npx tsx scripts/import-accesstrade.ts --campaign <slug>            # DRY RUN
 *   npx tsx scripts/import-accesstrade.ts --campaign <slug> --limit 20 # small slice
 *   npx tsx scripts/import-accesstrade.ts --campaign <slug> --apply
 *
 * ⚠️ ONLY APPROVED CAMPAIGNS EARN. `datafeeds` with no campaign filter reports 16.7M products
 * across AccessTrade's whole network; their aff_links resolve but pay nothing unless the campaign
 * is approved for this publisher. Run scripts/accesstrade-explore.ts to see which are.
 *
 * ⛔ IDEMPOTENT ON (sellerId, externalId) — THE SCHEMA ALREADY HAD THIS. Listing.externalId exists
 * with `@@unique([sellerId, externalId])` for the Partner API's sync/upsert, and it is exactly the
 * right key here: re-running refreshes prices instead of multiplying a 9,728-product catalogue.
 * ⚠️ Do NOT add a global unique index on externalId — `trip-assistance-anchor` is already stored
 * twice by the trips feature, so a global index cannot be created and is not what the column means.
 *
 * ⚠️ IMAGES ARE FETCHED ONCE. A product that already has an image is left alone, because the
 * expensive half of this job is 9,728 fetch→crop→upload round trips, and a nightly price refresh
 * must not repeat them or the storage volume grows by ~1.2GB every run.
 */
import 'dotenv/config'
import { createClient } from '@supabase/supabase-js'
import { db } from '../src/lib/db'
import { makeImageHost } from '../src/lib/host-product-image'
import { brandSlugify, normalizeBrand } from '../src/lib/brand-normalize'
import { categoryFor, subcategoryFor, brandFor, FEED_BRANDS, refreshPlacement } from '../src/lib/feed-taxonomy'
import { modelFor } from '../src/lib/feed-model'
import { titleModel } from '../src/lib/title-model'
import { buildSearchText } from '../src/lib/fold'
// ⚠️ ONE COPY, SHARED WITH THE NIGHTLY REFRESH. This link repair used to live here; the cron job
// needs exactly the same rule, and two copies of "which aff_link shapes do we trust" is how one
// of them quietly rots. It is unit-tested in src/lib/affiliate-price-refresh.test.ts.
import { accessTradeGet, feedPrice, repairAffLink } from '../src/lib/affiliate-price-refresh'
import { browseRankScore } from '../src/lib/ranking-formula'
// ⛔ Every importer screens a row before it writes it — banned words + advertising-banned goods.
import { ImportScreen } from '../src/lib/import-screen'
// ⛔ Feed text arrives with HTML entities encoded ("Fun &amp; Online"): decoded on the way in, and repaired
// in the stored columns on a refresh (translation audit 2026-10-02, F9). See src/lib/feed-text.ts.
import { crawlDescription, cutText, decodeEntities, entityRepairs, feedDescription } from '../src/lib/feed-text'
import { importableCampaign, retiredImportReason } from '../src/lib/retired-imports'
import { usedForShelf } from '../src/lib/accesstrade-restore'
import { isEnoRunPartner } from '../src/lib/eno-run-partners'
import { CAMPAIGN_SELLER_IDS } from '../src/lib/accesstrade-removal'
import { enqueuePhotoChecks } from '../src/lib/listing-photo-queue'
import { closeSync, openSync, readFileSync, unlinkSync } from 'node:fs'
import { isNewGoodsTitle, readHoangHaUsed, readShopDunkUsed, type CrawlRead, type CrawlRow } from '../src/lib/accesstrade-crawl'
import { trackingLink } from '../src/lib/accesstrade-crawl-feed'
import { merchantNameFor } from '../src/lib/affiliate-price-refresh'
import { mkdirDurably, writeFileDurably } from '../src/lib/durable-file'
import { homedir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { createHash } from 'node:crypto'
/**
 * ⚠️ THE FEED'S aff_links ARE REPAIRED LOCALLY, NOT MINTED PER PRODUCT. `product_link/create`
 * works and would also be correct, but it is one HTTP round trip per product — 9,728 of them for a
 * link whose only defect is a missing campaign id in a known position. The repaired shape was
 * verified end to end: it 302s and resolves 200 at click.accesstrade.vn.
 */

const arg = (n: string) => { const i = process.argv.indexOf(`--${n}`); return i >= 0 ? process.argv[i + 1] : undefined }
// ⛔ BEFORE ANYTHING ELSE, INCLUDING THE DRY RUN: a refused campaign has no preview worth reading. Since
// 2026-10-03 every campaign is refused unless it is on the allow-list (src/lib/retired-imports.ts).
// Unconditional (commit-gate review): a missing or empty --campaign is refused here too, not later.
const campaignArg = arg('campaign')
const retired = retiredImportReason(campaignArg)
if (retired) { console.error(`⛔ refusing --campaign ${campaignArg ?? '(none)'}: ${retired}`); process.exit(1) }
// Non-null: retiredImportReason returns null only for an allow-listed campaign.
const SPEC = importableCampaign(campaignArg)!
const KEY = process.env.ACCESSTRADE_KEY
if (!KEY) { console.error('ACCESSTRADE_KEY missing from .env'); process.exit(1) }
const APPLY = process.argv.includes('--apply')
/**
 * ⛔ A CRAWL CAMPAIGN (retired-imports.ts `source: 'crawl'` — Hoàng Hà, ShopDunk) IS READ FROM THE SHOP'S USED SECTION,
 * NEVER FROM ITS DATAFEED (Hoàng Hà's 2,275 feed rows are all new goods), and a datafeed campaign is never crawled:
 *   --crawl                 read the shop now (src/lib/accesstrade-crawl.ts; with photos on --apply, ~80 min for Hoàng Hà),
 *                           and stage what was read to --crawl-out <file> for review;
 *   --crawl-file <file>     import from a staged read instead (photos are in it only if it was staged with them).
 * ⛔ AND IT IS CHAT ONLY (`chatOnly`): refused unless the storefront — by its FIXED id, never by name — is a pinned eno-run
 * pair, so every row is created with a NULL public link and its tracking link in the staff-only table.
 */
const CRAWL_FILE = arg('crawl-file')
const CRAWL_MODE = process.argv.includes('--crawl') || !!CRAWL_FILE
if ((SPEC.source === 'crawl') !== CRAWL_MODE) {
  console.error(SPEC.source === 'crawl'
    ? `⛔ ${campaignArg} is a crawl campaign: pass --crawl (read the shop) or --crawl-file <staged read> — its datafeed is not its used shelf`
    : `⛔ ${campaignArg} is a datafeed campaign: --crawl / --crawl-file do not apply`)
  process.exit(1)
}
const CRAWL_OUT = arg('crawl-out')
// Trimmed ONCE, here: the allow-list trims, and the merchant match below must see the same name (codex, gate round 9).
const CAMPAIGN = arg('campaign')?.trim()
/**
 * ⛔ THE CREATED IDS ARE JOURNALED, ON DISK, AS THE RUN GOES (2026-11-14 plan review): without them a
 * used-only import has no way back except a guess by createdAt. Rewritten (durably) before and after every
 * create, so a crash mid-run still leaves every id created so far; mirrored like hide-accesstrade.ts' journals.
 */
const JOURNAL_DIR = arg('journal-dir')
if (APPLY && (!JOURNAL_DIR || JOURNAL_DIR.startsWith('--'))) { console.error('--apply needs --journal-dir <durable dir outside the repo> — the created ids are the only way back'); process.exit(1) }
/**
 * ⛔ ONE --apply RUN PER CAMPAIGN AT A TIME, ENFORCED (codex, gate round 15): two runs could each journal a SKU the other
 * created, and `--undo` on the loser would then list the winner's row. An exclusive lock file in the
 * fixed dir (~/eno-journals/accesstrade); a run that died leaves it, and the next one refuses until a human has checked
 * and removed it.
 */
if (APPLY) {
  // A FIXED place, not --journal-dir: a run given another journal dir must still meet the lock (codex, gate round 16).
  // One machine's runs — the run book runs every import from one Mac.
  const lockDir = join(homedir(), 'eno-journals', 'accesstrade')
  const lock = join(lockDir, `import-accesstrade-${(arg('campaign') ?? '').trim()}.lock`)
  try {
    mkdirDurably(lockDir)
    closeSync(openSync(lock, 'wx'))
  } catch (e) {
    if ((e as { code?: string }).code !== 'EEXIST') throw e
    console.error(`another --apply import of this campaign is running, or one died: ${lock} exists. Check, then remove it and re-run.`)
    process.exit(1)
  }
  process.on('exit', () => { try { unlinkSync(lock) } catch { /* already gone */ } })
  // Ctrl-C and a kill end the process without 'exit' (opus, gate round 18): the lock goes with them too.
  for (const sig of ['SIGINT', 'SIGTERM'] as const) process.on(sig, () => process.exit(130))
}
const LIMIT = Number(arg('limit') ?? 0)
const CONCURRENCY = Number(arg('concurrency') ?? 6)
/**
 * Import only feed rows whose NAME matches this pattern (case-insensitive) — and, with --cate, only rows
 * in that feed category. Owner, 2026-09-15: bring in the iPhone 18 phones CellphoneS added after the
 * 2026-08-24 import, and nothing else. Without a filter the only option was the whole campaign: 9,688
 * rows refreshed and every product added since created, when the ask was eight phones.
 * ⚠️ --cate IS WHAT KEEPS ACCESSORIES OUT. Measured on the live feed: /iphone\s*18/ matched 115 rows, 107
 * of them cases and screen protectors ("Ốp lưng iPhone 18 Pro/17 Pro …") in `electronic_accessories`;
 * the 8 phones are exactly the `phone_tablets` rows. A name pattern alone would import the cases too.
 * ⚠️ The whole feed is still paged — the datafeeds API ignores `keyword` (measured: identical totals with
 * and without it), so filtering has to happen here.
 */
const MATCH = arg('match') ? new RegExp(arg('match')!, 'i') : null
const CATE = arg('cate') ?? null
if (!CAMPAIGN) { console.error('--campaign <name> required'); process.exit(1) }

const BUCKET = 'listings'
const EDGE = 1200            // product shots; smaller than a listing photo's 1600 — 9.7k of them
const WEBP_QUALITY = 80

type Feed = { name: string; price: number; discount: number; status_discount: number | string
  image: string; url: string; aff_link: string; sku: string; product_id: string; cate: string; desc: string; domain: string }

/**
 * ⛔ THE TITLE→TAXONOMY RULES MOVED TO src/lib/feed-taxonomy.ts (2026-09-07) — do not re-inline
 * them. Same reason `modelFor` left for src/lib/feed-model.ts: this file imports `../src/lib/db`
 * at module scope, so nothing declared here can be unit-tested, and the rule that stayed inline
 * invented a product ("Apple Watch Ultra 4", from the 49 in "49mm") across 6 live listings before
 * anyone could write a test for it. `categoryFor` / `subcategoryFor` / `brandFor` now have their
 * own tests, and the partner-shop importer shares the exact same mapping rather than a copy that
 * would drift on the next fridge-versus-wardrobe question.
 */

async function feedPage(page: number, limit: number): Promise<{ data: Feed[]; total: number }> {
  const url = `https://api.accesstrade.vn/v1/datafeeds?campaign=${encodeURIComponent(CAMPAIGN!)}&limit=${limit}&page=${page}`
  const res = await accessTradeGet(url, KEY!)
  if (!res.ok) throw new Error(`datafeeds page ${page}: HTTP ${res.status}`)
  return (await res.json()) as { data: Feed[]; total: number }
}

const storageUrl = process.env.NEXT_PUBLIC_SUPABASE_URL?.replace(/\/+$/, '')
const secret = process.env.SUPABASE_SECRET_KEY
if (APPLY && (!storageUrl || !secret)) { console.error('NEXT_PUBLIC_SUPABASE_URL / SUPABASE_SECRET_KEY required'); process.exit(1) }
if (APPLY && /supabase\.co$/.test(new URL(storageUrl!).hostname)) { console.error(`Refusing to upload to ${storageUrl} — retired project`); process.exit(1) }
const storage = APPLY ? createClient(storageUrl!, secret!, { auth: { persistSession: false } }).storage.from(BUCKET) : null

/**
 * ⚠️ MOVED TO src/lib/host-product-image.ts so the enrichment script can use the same one. The
 * behaviour is unchanged — same longest-edge resize, same watermark placement, same bucket path
 * shape. See that file for why there is no square crop and why EXIF orientation is read after
 * `.rotate()`.
 */
const hostImage = makeImageHost({ storage, storageUrl: storageUrl!, bucket: BUCKET, edge: EDGE, quality: WEBP_QUALITY })

async function main() {
  console.log(`${APPLY ? 'APPLY' : 'DRY RUN'} — campaign=${CAMPAIGN}${LIMIT ? ` (first ${LIMIT})` : ''}\n`)

  // ⛔ A chat-only campaign is refused BEFORE a (long) read: its storefront must already be a pinned eno-run pair by id.
  if (SPEC.chatOnly) {
    const fixed = CAMPAIGN_SELLER_IDS.get(CAMPAIGN!)
    const s = fixed ? await db.seller.findUnique({ where: { id: fixed }, select: { id: true, ownerId: true, officialPartner: true } }) : null
    if (!isEnoRunPartner(s)) { console.error(`⛔ ${CAMPAIGN} is chat only and its storefront is ${fixed ? 'not (yet) a pinned eno-run pair' : 'not pinned by id (CAMPAIGN_SELLER_IDS)'} — refusing before any read`); process.exit(1) }
  }
  // A crawl campaign's rows come from the shop's used section, read (or staged) here — see CRAWL_MODE above.
  let crawlFeed: (Feed & { images: string[] })[] | null = null
  if (CRAWL_MODE) {
    let rows: CrawlRow[]
    if (CRAWL_FILE) {
      const staged = JSON.parse(readFileSync(CRAWL_FILE, 'utf8')) as { campaign: string; complete: boolean; rows: CrawlRow[] }
      if (staged.campaign !== CAMPAIGN) { console.error(`⛔ ${CRAWL_FILE} is a read of ${staged.campaign}, not ${CAMPAIGN} — refusing`); process.exit(1) }
      rows = staged.rows
      console.log(`staged read: ${rows.length} rows (complete=${staged.complete})`)
    } else {
      const reader = CAMPAIGN === 'hoanghamobile' ? readHoangHaUsed : CAMPAIGN === 'shopdunk_web' ? readShopDunkUsed : null
      if (!reader) { console.error(`no crawl reader for ${CAMPAIGN}`); process.exit(1) }
      const read: CrawlRead = await reader({ deadline: Date.now() + 150 * 60_000, withPhotos: APPLY })
      rows = [...read.rows.values()]
      console.log(`read: ${rows.length} rows, ${read.unknown.size} unknown, ${read.skippedNew} new-goods titles left out, complete=${read.complete}`, read.log)
      if (CRAWL_OUT) {
        writeFileDurably(dirname(CRAWL_OUT), basename(CRAWL_OUT), JSON.stringify({ campaign: CAMPAIGN, readAt: new Date().toISOString(), complete: read.complete, log: read.log, rows }, null, 1))
        console.log(`staged → ${CRAWL_OUT}`)
      }
    }
    // Only what is IN STOCK is created; the importer never writes a row it would immediately call sold. A title that declares
    // new goods is refused here too — a STAGED read is a file, and the reader's own filter is not re-run on it (codex, gate).
    const declaredNew = rows.filter((r) => isNewGoodsTitle(r.name)).length
    if (declaredNew) console.log(`  ${declaredNew} staged rows declare new goods — left out`)
    crawlFeed = rows.filter((r) => r.inStock && !isNewGoodsTitle(r.name)).map((r) => ({
      name: r.name, price: r.price, discount: 0, status_discount: 0, image: r.images[0] ?? '', images: r.images, url: r.url,
      aff_link: '', sku: r.sku, product_id: r.sku, cate: '', desc: r.desc, domain: new URL(r.url).hostname,
    }))
  }
  const first = crawlFeed ? { total: crawlFeed.length } : await feedPage(1, 1)
  const total = LIMIT || first.total
  console.log(`${crawlFeed ? 'read holds' : 'feed reports'} ${first.total} products; importing ${total}\n`)

  const cats = await db.category.findMany({ select: { id: true, slug: true } })
  const catId = new Map(cats.map((c) => [c.slug, c.id]))
  const catSlug = new Map(cats.map((c) => [c.id, c.slug]))

  // ⛔ IDENTIFIED BY NAME, AND REFUSED IF IT HAS AN OWNER. A storefront with an ownerId belongs to
  // a real person; hanging 9,728 affiliate rows off it would hand them a catalogue they never
  // posted. VinWonders' seeder learned this the same way.
  // The campaign's numeric id, needed to repair every aff_link. Read from the API so this script
  // works for any campaign without a hardcoded table.
  // A non-200 (a 429 past its retries) is said as itself, not read as "no approved campaign" (opus, diff review round 5).
  // A crawl campaign's id is in its allow-list entry (it was approved 2026-11-14; there is no feed to ask).
  const campList = crawlFeed ? { data: [] as { id: string; merchant: string; name?: string }[] } : await (async () => {
    const campRes = await accessTradeGet(`https://api.accesstrade.vn/v1/campaigns?approval=successful&limit=50`, KEY!)
    if (!campRes.ok) throw new Error(`campaigns: HTTP ${campRes.status}`)
    return await campRes.json() as { data: { id: string; merchant: string; name?: string }[] }
  })()
  const campaign = crawlFeed ? { id: SPEC.campaignId!, merchant: CAMPAIGN!, name: merchantNameFor(CAMPAIGN!) } : (campList.data || []).find((c) => c.merchant === CAMPAIGN)
  const campaignId = campaign?.id
  if (!campaignId) {
    // ⛔ Not approved = the links earn nothing. Refuse rather than fill the marketplace with them.
    console.error(`"${CAMPAIGN}" is not an APPROVED campaign for this publisher — refusing.`)
    console.error('Approved:', (campList.data || []).map((c) => c.merchant).join(', ') || '(none)')
    process.exit(1)
  }
  console.log(`campaign id ${campaignId}\n`)

  /**
   * ⛔ THE MERCHANT'S OWN NAME, FROM THE CAMPAIGN — NOT THE SLUG. This read
   * `CAMPAIGN === 'cellphones_cps' ? 'CellphoneS' : CAMPAIGN`, i.e. one hardcoded exception and the
   * raw slug for everyone else. Importing `--campaign ben` would therefore have created a
   * user-facing storefront called "ben" instead of "BỀN COMPUTER".
   * ⚠️ SAFE FOR THE EXISTING CATALOGUE: the API's name for `cellphones_cps` is exactly
   * "CellphoneS", so the 9,726 listings already hanging off that storefront still resolve to the
   * same row by name — verified against the campaigns endpoint before removing the special case.
   * ⚠️ `--name` overrides it, for a merchant whose registered name is not what shoppers should see.
   */
  const merchantName = arg('name') ?? (campaign?.name?.trim() || CAMPAIGN!)
  // The merchant's own city. Only used for the storefront and the listings' fallback map pin.
  const MERCHANT_CITY = arg('city') ?? 'Hồ Chí Minh'
  // By its fixed id where the campaign has one (commit gate, opus): a same-named storefront is never this shop.
  const fixedId = CAMPAIGN_SELLER_IDS.get(CAMPAIGN!)
  let seller = await db.seller.findFirst({ where: fixedId ? { id: fixedId } : { name: merchantName }, select: { id: true, name: true, ownerId: true, trustScore: true, officialPartner: true } })
  // …unless it is a storefront eno itself runs — a PINNED (seller, owner) pair (src/lib/eno-run-partners.ts): its new rows
  // keep the purchase link staff-only (PartnerPurchaseLink), the public column NULL (owner 2026-11-14).
  const ENO_RUN = isEnoRunPartner(seller)
  if (seller?.ownerId && !ENO_RUN) { console.error(`"${merchantName}" is owned by a real account — refusing`); process.exit(1) }
  if (ENO_RUN && !SPEC.usedOnly) { console.error(`"${merchantName}" is eno-run: only a used-only (create-only) import may write it — refusing`); process.exit(1) }
  if (ENO_RUN) console.log(`"${merchantName}" is an eno-run partner: new rows get no public link; their purchase link goes to the staff table`)
  // A fixed-id campaign's storefront exists (it holds the shop's rows): missing, it is never re-created as a duplicate (opus).
  if (!seller && fixedId) { console.error(`storefront ${fixedId} for ${CAMPAIGN} not found — refusing (never a second "${merchantName}")`); process.exit(1) }
  // ⛔ CHAT ONLY (retired-imports.ts): by its FIXED id, and only as a pinned eno-run pair — never a storefront created here.
  if (SPEC.chatOnly && (!fixedId || !ENO_RUN)) {
    console.error(`⛔ ${CAMPAIGN} is chat only: its storefront must be pinned by id (CAMPAIGN_SELLER_IDS) and eno-run (src/lib/eno-run-partners.ts) — ${!fixedId ? 'no fixed id' : 'not eno-run'}; refusing`)
    process.exit(1)
  }
  if (!seller) {
    console.log(`storefront "${merchantName}" does not exist — ${APPLY ? 'creating' : 'would create'}`)
    if (APPLY) {
      seller = await db.seller.create({
        // ⛔ officialPartner IS FALSE AGAIN SINCE 2026-10-01 — OWNER DECISION, REVERSING 2026-09-17
        // ("also give all fetching stores a partner badge"). The badge is kept ONLY for companies with
        // a signed agreement; an imported datafeed shows the neutral "Linked shop" chip
        // (src/lib/linked-seller.ts). That is what this comment said before 2026-09-17 too: "that
        // badge is for negotiated partners; stamping it on an imported datafeed devalues the real
        // one". Granting it is per-seller: scripts/set-official-partner.mjs.
        // ⚠️ Written from the campaign, not hardcoded: this script takes --campaign, so baking
        // CellphoneS's bio and city in would mislabel the next merchant imported through it.
        data: { name: merchantName, bio: `Products are bought and paid for on the ${merchantName} website.`,
                location: MERCHANT_CITY, officialPartner: false, verified: false },
        // ⚠️ `trustScore` is selected because rankScore is computed from it at create — see the
        // note at the field. A new storefront takes the schema default, which is what a brand-new
        // human seller gets too.
        select: { id: true, name: true, ownerId: true, trustScore: true, officialPartner: true },
      })
    }
  }
  if (!seller && !APPLY) console.log('(dry run continues without a storefront)\n')

  if (APPLY) {
    // Create only the brands this feed actually uses often enough to be worth a facet entry.
    const have = new Set((await db.brand.findMany({ select: { slug: true } })).map((b) => b.slug))
    const missing = FEED_BRANDS.map(brandSlugify).filter((b) => !have.has(b))
    for (const slug of missing) {
      // `normalized` is the uniqueness/typo-dedup key (see brand-normalize.ts) — required, and
      // computed with the app's own helper so an imported brand collides with a human-typed one.
      const name = slug.charAt(0).toUpperCase() + slug.slice(1)
      await db.brand.create({ data: { slug, name, normalized: normalizeBrand(name) } }).catch(() => {})
    }
    if (missing.length) console.log(`brands created: ${missing.join(', ')}\n`)
  }

  let seen = 0, matched = 0, created = 0, updated = 0, skipped = 0, imaged = 0, entityRows = 0, carried = 0, notUsed = 0, alreadyHeld = 0
  const claimed = new Set<string>()
  const failures: string[] = []
  /**
   * ⛔ EACH CREATED ROW IS JOURNALED THE MOMENT IT EXISTS, WITH THE STAMP READ RIGHT THEN (codex, diff review): re-reading
   * every id after each page adopted any later edit as ours, so --undo would hide a row a human had changed since. The
   * file is rewritten whole through a temp file and a rename, so it is never torn.
   */
  const createdRows: { id: string; status: string; updatedAt: string }[] = []
  // Rows written with their photos, for the photo check (listing-photo-queue.ts).
  const photoIds = new Set<string>()
  /**
   * ⛔ THE SKU GOES TO DISK BEFORE ITS CREATE (opus, diff review round 2): the database assigns the id, so a crash after
   * the commit — or a failed stamp read — would otherwise leave a live row in no journal. (sellerId, externalId) is
   * unique and this run creates only SKUs it found absent, so `--undo` resolves a pending SKU to its row (created at or
   * after this run's start) and LISTS it for a human; without a stamp it never hides it.
   */
  const pendingExternalIds = new Set<string>()
  const runAt = new Date().toISOString()
  const journalName = `import-accesstrade-created-${CAMPAIGN}-${runAt.replace(/[:.]/g, '-')}.json`
  function writeCreatedJournal() {
    const body = JSON.stringify({ kind: 'import-accesstrade-created', campaign: CAMPAIGN, createdAt: runAt, savedAt: new Date().toISOString(), sellerId: seller?.id ?? null, rows: createdRows, pendingExternalIds: [...pendingExternalIds] }, null, 1)
    for (const dir of [JOURNAL_DIR!, join(homedir(), 'eno-journals', 'accesstrade')]) {
      writeFileDurably(dir, journalName, body)
    }
  }
  /**
   * ⚠️ A DECODED TEXT IS A NEW CACHE KEY. The Translation cache is keyed by sha1 of the exact text, so
   * decoding a stored description would orphan its cached translations: 1,047 of the 1,271 Tiki
   * descriptions that carry an entity have an `en` row, measured on the audit export. Each of those
   * would be paid for again on its first English view. So each row's translations are copied to the
   * decoded key, insert-only (skipDuplicates), with the value decoded too. Nothing is translated.
   */
  const sha1 = (t: string) => createHash('sha1').update(t).digest('hex')
  /** true when every pair was copied (or had nothing to copy). */
  async function carryTranslations(pairs: { from: string; to: string }[]): Promise<boolean> {
    for (const { from, to } of pairs) {
      try {
        const rows = await db.translation.findMany({ where: { hash: sha1(from) }, select: { target: true, value: true } })
        if (!rows.length) continue
        const res = await db.translation.createMany({
          data: rows.map((r) => ({ hash: sha1(to), target: r.target, value: decodeEntities(r.value) })),
          skipDuplicates: true,
        })
        carried += res.count
      } catch (e) {
        failures.push(`carryTranslations: ${(e as Error).message.slice(0, 60)}`)
        return false
      }
    }
    return true
  }
  const screen = new ImportScreen(`accesstrade-${CAMPAIGN}`, { db })
  const PAGE = 200
  try {
    for (let page = 1; seen < total; page++) {
      /**
       * ⛔ THE LIMIT MUST NEVER SHRINK — offsets are limit-relative, so a smaller last page RE-READS
       * the middle of the feed and the tail is never fetched. Measured: with total=9,728 and a
       * `Math.min(200, total - seen)` limit, page 49 asked for limit=128, i.e. offset (49-1)*128 =
       * 6,144 — rows 6,145-6,272 again — while rows 9,601-9,728 were never requested at all, and the
       * progress line still printed "9728/9728". Ask for a full page every time and trim here.
       */
      const { data: raw } = crawlFeed ? { data: crawlFeed.slice((page - 1) * PAGE, page * PAGE) } : await feedPage(page, PAGE)
      if (!raw?.length) break
      const data = raw.slice(0, Math.max(0, total - seen))
      if (!data.length) break

      // Bounded concurrency: the merchant CDN and our storage both dislike 200 parallel round trips.
      for (let i = 0; i < data.length; i += CONCURRENCY) {
        await Promise.all(data.slice(i, i + CONCURRENCY).map(async (p) => {
          seen++
          // The DECODED name everywhere below: rules, brand/model, screening and the stored text all read the same words.
          const name = decodeEntities(p.name)
          // ⛔ THE FIRST PRICED SIGHTING OF A SKU DECIDES IT — here and in the nightly walk (fetchFeedPrices) alike (codex,
          // gate rounds 11–12): a SKU listed twice is one task, judged once, so the import and the nightly reprice can never
          // disagree on whether it is used. (Rows run in feed order: the claim is taken before the first await, and before
          // --match / --cate, so a filtered run still judges a SKU by its first priced row — codex, gate round 13.)
          if (SPEC.usedOnly) {
            const sku = String(p.sku || p.product_id || '').slice(0, 190)
            // feedPrice — the nightly walk's own rule for "priced", so both pick the same twin (opus, gate round 14).
            if (sku && feedPrice(p) != null) { if (claimed.has(sku)) { alreadyHeld++; return } claimed.add(sku) }
          }
          if (MATCH && !MATCH.test(name)) return
          if (CATE && (p as { cate?: string }).cate !== CATE) return
          // ⛔ USED-ONLY (src/lib/retired-imports.ts): a row the shop does not call second-hand is not this import's —
          // not created, and not refreshed either (a live row's price is the nightly job's).
          // (A crawl campaign's section IS the evidence — its titles do not say "cũ"; the reader left out new-goods titles.)
          if (SPEC.usedOnly && !crawlFeed && !usedForShelf(p.name, p.url)) { notUsed++; return }
          matched++
          // feedPrice: the one rule for "priced", the nightly walk's and the SKU claim's (opus, gate round 15).
          const price = feedPrice(p)
          // ⛔ A ZERO PRICE RENDERS AS "Free / Miễn phí" (src/components/marketplace/price.tsx).
          if (price == null) { skipped++; return }
          if (!p.image) { skipped++; return }
          const affiliateUrl = crawlFeed ? (() => { try { return trackingLink(campaignId, p.url) } catch { return null } })() : repairAffLink(p.aff_link, campaignId)
          if (!affiliateUrl) { skipped++; return }
          const slug = categoryFor(name)
          const categoryId = catId.get(slug)
          if (!categoryId) { skipped++; return }
          const externalId = String(p.sku || p.product_id || '').slice(0, 190)
          if (!externalId) { skipped++; return }
          // (One task per SKU per run, claimed above: a twin that hit P2002 after the first had stamped the row would leave
          // that SKU "pending" for good, and `--undo --hide` could be pointed at a row the stamp guard protects — opus, round 11.)
          // ⚠️ The dry run queries too, or it reports every row as "created" forever and can never
          // show that a refresh is an UPDATE — which is the thing worth previewing on a re-run.
          const existing = seller
            // ⚠️ `title`/`description` are read so a REFRESH can keep the text a human or a model
            // wrote (see the searchText build below), not just to decide create-vs-update.
            ? await db.listing.findFirst({ where: { sellerId: seller.id, externalId }, select: { id: true, status: true, images: true, title: true, titleVi: true, description: true, descriptionVi: true, categoryId: true, subcategorySlug: true, brandSlug: true, model: true } })
            : null
          // ⛔ A TOMBSTONE IS LEFT AS IT IS (src/lib/listing-removed.ts): a listing a moderator or admin REMOVED keeps its externalId, so this SKU lands on it — refreshing its text, price or photos would rewrite the record kept as evidence (Law 122/2025). Not refreshed, not recreated.
          if (existing?.status === 'removed') { skipped++; return }
          // ⛔ AND A ROW THAT IS NOT LIVE IS LEFT AS IT IS — hidden (a journaled hide: ad-ban, import screen,
          // the 2026-10-03 new-goods retirement), stale, expired. A Prisma write here bumps `updatedAt`, and a
          // row touched after its hide is one the hide's --rollback refuses; the refresh has no business there.
          if (existing && existing.status !== 'active' && existing.status !== 'sold') { skipped++; return }
          // ⛔ USED-ONLY CAMPAIGNS ARE CREATE-ONLY (see the header): a live row we hold is not touched — not refreshed, not screened.
          if (existing && SPEC.usedOnly) { alreadyHeld++; return }
          // ⛔ CONTENT SCREEN BEFORE ANY WRITE (src/lib/import-screen.ts): a banned word or an
          // advertising-banned product (Tiki's spirits, formula, feeding bottles, NexGard…) is never
          // created; if it is already LIVE it is not refreshed and finish() hides it (journaled). An
          // ambiguous one goes to the review file — and, if already live, is refreshed as normal rather
          // than frozen on a stale price. Runs in the dry run too (which hides nothing).
          // ⛔ Screened DECODED, the form that is stored: an entity-encoded banned word must not pass as "&#…;".
          if (!(await screen.check({ title: name, description: decodeEntities(p.desc ?? ''), category: slug, subcategory: subcategoryFor(slug, name), merchant: merchantName, externalId, url: p.url }, existing ? { id: existing.id, status: existing.status } : null))) {
            skipped++; return
          }
          // Stored text that still prints "&amp;": decoded in place, even in the create-only columns.
          const repairs = existing ? entityRepairs(existing) : {}
          if (!APPLY) { if (Object.keys(repairs).length) entityRows++; existing ? updated++ : created++; return }
          let images = existing?.images
          const hasImage = (() => { try { return JSON.parse(images || '[]').length > 0 } catch { return false } })()
          if (!hasImage) {
            // A crawl row carries its gallery (≤5, the reader's order: the first is the cover); a feed row one image.
            const sources = crawlFeed ? ((p as Feed & { images?: string[] }).images ?? []).slice(0, 5) : [p.image]
            const hosted: string[] = []
            for (const src of sources) { const url = src ? await hostImage(src, slug) : null; if (url) hosted.push(url) }
            if (hosted.length) { images = JSON.stringify(hosted); imaged++ }
          }
          if (!images || images === '[]') { skipped++; return }

          const feedTitle = cutText(name, 180)
          // ⛔ The row's stored category wins over the title rules on a refresh — see refreshPlacement.
          const placed = refreshPlacement(
            existing ? { categorySlug: catSlug.get(existing.categoryId) ?? null, subcategorySlug: existing.subcategorySlug } : null,
            { categorySlug: slug, subcategorySlug: subcategoryFor(slug, name) },
          )
          // ⛔ BRAND AND MODEL ARE SET ON CREATE ONLY (2026-09-14). A refresh used to rewrite them from the title rules, which
          // undid every correction the Gemini pass or `backfill-brands --recheck` made — and "fill when missing" refilled a
          // brand those passes had deliberately cleared (an iPhone case is not Apple's). The refresh keeps the stored values;
          // the title rules name a brand/model only for a product seen for the first time (reviewers, three rounds).
          // A phone, laptop or watch line the two rules above do not know (title-model.ts, 2026-12-14): a first sight too, never a refresh.
          const named = existing ? null : titleModel(name, placed.subcategorySlug)
          const effBrand = existing ? existing.brandSlug : brandFor(name) ?? named?.brandSlug ?? null
          const effModel = existing ? existing.model : modelFor(name) ?? (named && (!effBrand || effBrand === named.brandSlug) ? named.model : null)
          // A crawl row keeps its line breaks (crawlDescription): one fact per line, never "KHÔNG" + "Bảo hành 6 tháng" run together.
          // (Crawl campaigns are used-only = CREATE-ONLY — an existing row returned as alreadyHeld above — so this never rewrites a
          // stored row; the rows imported before it were repaired from the staged crawls, 2026-11-15.)
          const feedDesc = crawlFeed ? crawlDescription(p.desc || p.name) : feedDescription(p.desc || p.name)
          // The row's current text, with any entity decoded: what the searchText blob folds below.
          const cur = existing && {
            title: repairs.title?.to ?? existing.title, titleVi: repairs.titleVi?.to ?? existing.titleVi,
            description: repairs.description?.to ?? existing.description, descriptionVi: repairs.descriptionVi?.to ?? existing.descriptionVi,
          }
          const fields = {
            title: feedTitle, description: feedDesc,
            // ⚠️ THE MERCHANT'S OWN WORDS ALWAYS LIVE IN THE *Vi COLUMNS. `title`/`description` are
            // the PRIMARY (English) slots that translate-imported-listings.ts fills; keeping the
            // source separately is what lets a refresh update the source without destroying the
            // translation, and what lets the translator re-run from a clean original.
            titleVi: feedTitle, descriptionVi: feedDesc,
            /**
             * ⛔ THE SYMBOL '₫', NOT THE ISO STRING 'VND'. Three separate features key on
             * `currency === '₫'` and silently treat anything else as a FOREIGN currency:
             *   · price.tsx skips the "≈ $" dual-currency line entirely (owner, 2026-08-25:
             *     "where equivalent prices in usd gone? for all products") and prints
             *     "VND18,290,000" instead of the đồng format "18.290.000 đ";
             *   · listings/[id]/page.tsx picks the OFFER currency from it;
             *   · api/track/view reports the value to Meta CAPI as USD — so 9,726 products were
             *     sending eighteen-million-DOLLAR view events into ad optimisation.
             * Only 47 pre-existing listings were right and 9,726 imported ones were wrong, which is
             * how a one-character mistake stayed invisible: every page still rendered a price.
             */
            price, priceUnit: '', currency: '₫', negotiable: false, condition: SPEC.usedOnly ? 'used' : 'new',
            images, categoryId: catId.get(placed.categorySlug) ?? categoryId, location: MERCHANT_CITY, city: MERCHANT_CITY,
            // Brand/model: set on create only — see effBrand above.
            subcategorySlug: placed.subcategorySlug, brandSlug: effBrand, model: effModel,
            /**
             * ⛔ WITHOUT THIS EVERY IMPORTED PRODUCT IS INVISIBLE TO SEARCH. feed-query.ts matches
             * keywords against this folded blob, and it is built in core/listings.ts on the POST
             * path — which a direct Prisma write never runs, so the column keeps its @default("").
             * Measured on production: all 9,726 imports had an empty one, and a catalogue holding
             * 1,193 phone cases returned nothing for "iphone case".
             * ⚠️ Built from the FEED's Vietnamese here because that is all this script knows. After
             * translate-imported-listings.ts fills the English slots, run rebuild-search-text.ts —
             * it folds both languages in, which is what makes "ốp lưng" and "case" find one product.
             */
            /**
             * ⛔ FOLD THE ROW'S CURRENT TEXT, NOT ONLY THE FEED'S. `searchText` is in the refresh set,
             * so on every re-import this line decides what the whole catalogue is searchable by. Built
             * from feed values alone it collapses the blob to the merchant's VIETNAMESE title — which
             * silently destroys the bilingual index that exists today (measured: 400/400 sampled rows
             * currently contain every word of their English title) and any description a model wrote.
             * ⚠️ AND THE REPAIR PATH CANNOT SEE IT: scripts/rebuild-search-text.ts selects
             * `where: { searchText: '' }`, and a clobbered blob is wrong, not empty — so nothing in
             * the repo could detect or fix it. Preserving here is cheaper than detecting later.
             * ⚠️ Deliberately NOT solved by making searchText create-only: `titleVi` stays refreshable, so a
             * create-only blob would silently stop matching a renamed product. Brand and model are the row's
             * STORED values (title rules only for a new product), so the blob and columns agree. The CATEGORY token is the row's
             * effective placement (refreshPlacement), never the title rule's guess over a re-filed row.
             */
            // ⚠️ BOTH DESCRIPTION COLUMNS. Folding only the English one dropped the model's
            // VIETNAMESE prose out of the blob on every re-import — silently un-indexing the text
            // most buyers actually read, with nothing to re-select the row afterwards.
            searchText: buildSearchText([
              cur?.title ?? feedTitle, feedTitle,
              cur?.titleVi ?? feedTitle,
              cur?.description ?? feedDesc, feedDesc,
              cur?.descriptionVi ?? feedDesc,
              MERCHANT_CITY, placed.categorySlug, effBrand, effModel,
            ]),
            affiliateUrl, verified: true, status: 'active',
            /**
             * ⛔ WITHOUT THIS EVERY IMPORTED LISTING IS INVISIBLE UNTIL THE NIGHTLY CRON. `rankScore`
             * defaults to 0 in the schema and this importer never set it, so the 152 rows of the
             * first partner import all sat at 0.0000 — dead last in a browse feed ordered by
             * rankScore desc — while every other seller scored 0.48–0.58. Measured on production
             * 2026-09-07, an hour after the import. `recomputeRankScoreAllActive()` in the
             * daily-reminders cron repairs it, but "correct within 24 hours" is not correct for the
             * listings a merchant just handed us.
             *
             * ⚠️ CREATE-ONLY, like `verified` and `status` below. A nightly price refresh must not
             * reset the score — the cron owns re-decay, and `browseRankScore` at age 0 is only the
             * right value at the moment of creation. Same helper the post wizard uses
             * (core/listings.ts), so an imported listing and a human's listing start comparable.
             */
            // ⚠️ `seller?.` NOT `seller!.` — on a DRY RUN for a storefront that does not exist yet, the
            // create is skipped and `seller` is null, so the non-null assertion threw a TypeError and
            // killed the preview on its first row. `!` is a compile-time claim with no runtime effect;
            // a reviewer caught it before it shipped. 100 is the schema default a new seller gets.
            rankScore: browseRankScore({ sellerTrustScore: seller?.trustScore ?? 100, postedAt: new Date(), featured: false }),
          }
          /**
           * ⛔ `status` IS SET ONLY ON CREATE — A REFRESH MUST NOT RESURRECT A MODERATED LISTING.
           * An admin who deactivates one of these (complaint, wrong price, takedown) would otherwise
           * have it silently republished by the next nightly run, with no record that it happened.
           *
           * ⚠️ AND THIS IS AN UPSERT, NOT find-then-create. With CONCURRENCY parallel tasks, a feed
           * that repeats a SKU lets two of them both see `existing === null` and both insert, which
           * violates @@unique([sellerId, externalId]) and rejects the whole Promise.all — killing the
           * run thousands of products in. The compound key makes it one atomic statement.
           */
          /**
           * ⛔ `title`/`description` ARE CREATE-ONLY, AND THIS IS THE EXPENSIVE BUG THE REVIEW CAUGHT.
           * They hold the ENGLISH translation once translate-imported-listings.ts has run. Leaving
           * them in the refresh set meant the next nightly import wrote the merchant's Vietnamese
           * back over the English — while `titleVi` stayed set, so the translator's own idempotency
           * check skipped every one of those rows and could never repair them. Vietnamese in all four
           * slots, English readers seeing Vietnamese, and the translation spend silently lost.
           *
           * ⛔ `verified` AND `status` ARE CREATE-ONLY FOR THE SAME REASON as each other: both are
           * moderation state. An admin who un-verifies or deactivates one of these must not have the
           * next run quietly re-stamp it.
           *
           * A refresh therefore updates: price, images, affiliateUrl, a MISSING category or
           * subcategory (refreshPlacement), and the merchant's own Vietnamese text. Everything a human or a translator decided is left alone.
           */
          /**
           * ⛔ `descriptionVi` IS CREATE-ONLY TOO. It was refreshable, so a re-import overwrote it with
           * the feed's `desc` — which is the title repeated. The damage is invisible and permanent:
           * `description` is create-only so English readers keep the good prose, while `useLocalized`
           * serves `descriptionVi` verbatim to every Vietnamese reader (the dominant traffic), and the
           * describe script's resume predicate is "description still equals title" — which is now
           * false — so it would never re-select the row to repair it.
           */
          // ⛔ `condition` IS CREATE-ONLY TOO (2026-10-03, commit-gate review): this importer hard-codes 'new',
          // and on a refresh that would relabel a row a human marked used — the second-hand focus kept 1,264
          // such CellphoneS rows. Moot for the four refused campaigns; not for the next one added.
          const { status, verified, title, description, descriptionVi, rankScore, condition: _condition, ...refreshable } = fields
          /**
           * ⛔ THE ONE EXCEPTION TO CREATE-ONLY: an entity decode of the STORED value. It keeps every word
           * a translator or a model wrote and only stops "&amp;" printing, so the next refresh repairs the
           * 1,576 live rows without touching what the comment above protects.
           */
          /**
           * ⚠️ THE CACHE IS CARRIED FIRST, AND THE DECODE WAITS FOR IT. Once a stored column is decoded, the old
           * key is gone from the row, and no later run could find it to copy (review). So the copies go in
           * first (insert-only; harmless if the listing write then fails). If one fails, this run leaves the
           * stored text encoded, including titleVi, and the next run tries again.
           * titleVi is refreshed from the feed name anyway. Its old key is carried only when the stored value
           * becomes the decoded old text; a renamed product is a different text, and its translation
           * does not belong to it.
           */
          const carryOk = !Object.keys(repairs).length || await carryTranslations(
            Object.entries(repairs).filter(([k, r]) => k !== 'titleVi' || r!.to === feedTitle).map(([, r]) => r!))
          const decoded = carryOk ? {
            ...(repairs.title ? { title: repairs.title.to } : {}),
            ...(repairs.description ? { description: repairs.description.to } : {}),
            ...(repairs.descriptionVi ? { descriptionVi: repairs.descriptionVi.to } : {}),
          } : (repairs.titleVi ? { titleVi: repairs.titleVi.from } : {})
          /**
           * ⚠️ ONE ROW'S FAILURE MUST NOT KILL A 9,728-ROW RUN. This job talks to the database over
           * an SSH tunnel, and a dropped tunnel surfaces as Prisma `ConnectionClosed` — which,
           * unguarded inside Promise.all, rejected the whole batch and ended the import at 8,354 with
           * a stack trace and no summary. Retry once (the adapter reconnects), then count it as
           * skipped and keep going; the run is idempotent, so a later pass picks it up.
           */
          for (let attempt = 0; attempt < 2; attempt++) {
            try {
              /**
               * ⛔ A REFRESH LANDS ON A LIVE ROW ONLY, RE-CHECKED IN ITS OWN WHERE (2026-10-03, commit-gate
               * review — the same fix as import-partners.ts). The `existing.status` read above can be stale; an
               * upsert's `update` branch is unconditional, so a row hidden in between would be rewritten and
               * its `updatedAt` bumped, which is what a journaled hide's rollback refuses. A create that loses a
               * race to a duplicate SKU falls back to the same conditional write.
               */
              const refresh = () => db.listing.updateMany({
                where: { sellerId: seller!.id, externalId, status: { in: ['active', 'sold'] } },
                data: { ...refreshable, ...decoded },
              })
              // A create that lost the race is counted as the refresh it became, through the same tail.
              let refreshed = !!existing
              if (existing) {
                if (!(await refresh()).count) { skipped++; return }
                photoIds.add(existing.id)
              } else {
                try {
                  pendingExternalIds.add(externalId)
                  writeCreatedJournal()
                  /**
                   * ⛔ THE STAMP IS READ INSIDE THE CREATE'S OWN TRANSACTION (codex, diff review round 4). Read after the create
                   * committed, another writer could change the row in between and the journal would adopt THEIR status and
                   * updatedAt — which --undo would then hide. Uncommitted, the row is invisible to every other session, so the
                   * stamp is exactly what this create wrote. A failed read rolls the create back: the SKU stays pending, no row.
                   */
                  const { id, stamp } = await db.$transaction(async (tx) => {
                    const { id } = await tx.listing.create({ data: { ...fields, ...(ENO_RUN ? { affiliateUrl: null } : {}), sellerId: seller!.id, externalId }, select: { id: true } })
                    // An eno-run partner's link: staff-only, in the create's own transaction (no row is ever public with it).
                    if (ENO_RUN) await tx.partnerPurchaseLink.create({ data: { listingId: id, url: affiliateUrl } })
                    const [stamp] = await tx.$queryRawUnsafe<{ status: string; updatedAt: string }[]>(
                      `SELECT status, "updatedAt"::text AS "updatedAt" FROM "Listing" WHERE id = $1`, id)
                    if (!stamp?.updatedAt) throw new Error(`created ${id} but read no stamp`)
                    return { id, stamp }
                    // Room for a remote database at concurrency 6 (opus, gate round 20): Prisma's 2 s / 5 s defaults turn a
                    // busy pool into P2028s. A failure still rolls back and leaves the SKU pending.
                  }, { maxWait: 15_000, timeout: 30_000 })
                  createdRows.push({ id, status: stamp.status, updatedAt: stamp.updatedAt }); pendingExternalIds.delete(externalId); photoIds.add(id)
                  writeCreatedJournal()
                } catch (e) {
                  // P2002 here can only be Listing_sellerId_externalId_key — Listing's one unique index besides its cuid id.
                  if ((e as { code?: string }).code !== 'P2002') throw e
                  // Another task of THIS run created it first (a SKU twice in one batch): a used-only import never refreshes, so it
                  // is held now. ⛔ The SKU stays pending — it is the other task's row, still ours to undo, and deleting it here
                  // could drop it before that task stamps it (opus, diff review round 3). --undo only lists a pending SKU.
                  if (SPEC.usedOnly) { alreadyHeld++; return }
                  if (!(await refresh()).count) { skipped++; return }
                  refreshed = true
                }
              }
              refreshed ? updated++ : created++
              if (Object.keys(repairs).length && carryOk) entityRows++
              return
            } catch (e) {
              if (attempt === 1) { skipped++; failures.push((e as Error).message.slice(0, 80)); return }
              await new Promise((r) => setTimeout(r, 1500))
            }
          }
        }))
      }
      if (page % 2 === 0 || seen >= total) console.log(`  ${seen}/${total}  matched=${matched} not-used=${notUsed} already-held=${alreadyHeld}  created=${created} updated=${updated} images=${imaged} skipped=${skipped}`)
    }
  } finally {
    // A throw out of the loop still queues the rows already written for the photo check.
    if (APPLY) await enqueuePhotoChecks(db, photoIds)
  }
  console.log(`\n${APPLY ? 'APPLIED' : 'DRY RUN'}: ${created} created, ${updated} updated, ${imaged} images hosted, ${skipped} skipped, ${notUsed} not second-hand (left out), ${alreadyHeld} already held (left as they are)`)
  if (APPLY && (createdRows.length || pendingExternalIds.size)) console.log(`  created rows journaled: ${join(JOURNAL_DIR!, journalName)} (+ ~/eno-journals/accesstrade/)`)
  console.log(`  HTML entities decoded in stored text: ${entityRows} rows${APPLY ? ` · ${carried} cached translations carried to the decoded text` : ' (would be)'}`)
  await screen.finish({ apply: APPLY })
  // ⚠️ Name the failures rather than leaving "skipped" to mean four different things.
  if (failures.length) {
    const kinds: Record<string, number> = {}
    for (const f of failures) kinds[f.split(':')[0]] = (kinds[f.split(':')[0]] || 0) + 1
    console.log(`  write failures: ${JSON.stringify(kinds)}`)
  }
  await db.$disconnect()
}
main().catch((e) => { console.error(e); process.exit(1) })
