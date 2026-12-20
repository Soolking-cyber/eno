import 'server-only'
import { db8 } from './db8'
import { Prisma } from '@/generated/prisma/client'
import {
  FEED_DIVERSITY_WINDOW, GOODS_CATEGORY_SLUGS, GOODS_SEAT_ROWS, SHARED_SEAT_SELLERS, SHARED_SEAT_SUBCATEGORIES,
  diversifyBySeller, isSecondHandGoods, mergeRoundRobin, splitRepeatedCovers, type Diversifiable, type SeatOptions,
} from './feed-diversity'
import { scopedListingWhere } from './edition-scope'
import { LISTING_CARD_SELECT } from './serialize'
import { where8From7 } from './where8/from7'
import { orderBy8From7 } from './where8/order7'
import { select8From7 } from './where8/select7'

/**
 * THE DEFAULT FEED'S WINDOW, SELECTED SO IT CONTAINS MORE THAN ONE SELLER.
 *
 * ⛔ THE OLD WINDOW WAS "TOP 60 BY rankScore", AND THAT IS WHY THE FRONT PAGE BECAME ONE SHOP.
 * `diversifyBySeller` can only interleave sellers who are already in the window it is handed.
 * Measured on production 2026-09-08 — 10,215 listings, seven sellers — one seller's 152 imported
 * rows carried an identical rankScore of 0.5772, took all 60 slots, and the round-robin returned
 * them untouched because there was nothing to interleave. All 48 cards of the first page were one
 * catalogue.
 *
 * ⛔ AND THE FIX IS NOT A BIGGER NUMBER. `feed-diversity.ts` says so in its own words: "Do not
 * simply raise this to keep up with the catalogue." A larger window buys a little time and fails
 * again at the next import. What is needed is each seller's BEST rows, then a merge.
 *
 * ⚠️ PRISMA, NOT RAW SQL, AND THAT IS A SAFETY DECISION RATHER THAN A STYLE ONE. The file's note
 * proposes `ROW_NUMBER() OVER (PARTITION BY "sellerId" …)` as the ORDER BY, which is the right
 * shape — but expressing it means rebuilding the whole `where` in SQL, and that `where` is what
 * `scopedListingWhere` puts the LICENSING BOUNDARY into. A hand-written SQL predicate that drifts
 * from it puts e-visa listings on a licensed sàn TMĐT. One query per seller costs a few round trips
 * and keeps the caller's `where` intact, byte for byte.
 *
 * ⚠️ IT COMPOSES WITH `AND`, NEVER BY SPREADING. `{ ...where, sellerId }` would overwrite a
 * `sellerId` the scope had already set — the exact trap `feed-query.ts` and the storefront page
 * both carry warnings about. `{ AND: [where, { sellerId }] }` can only ever narrow.
 */

/**
 * ⛔ THE FAN-OUT IS BOUNDED, AND THE FIRST CUT SET IT AT 40 — which is 41 queries on the busiest
 * public endpoint in the app. A reviewer priced it correctly: one anonymous feed read became up to
 * 42 database round trips. Twelve is enough to fill a 60-row window with five rows each and keep
 * the cost inside one digit; sellers past the twelfth are still reachable through natural order
 * below the window.
 */
const MAX_SELLER_FANOUT = 12

/**
 * ⛔ THE WINDOW IS MEMOIZED — A FAST PATH, AND THE COMMENT USED TO CALL IT A GUARANTEE. It is not
 * one, and four reviewers were right to refuse that wording.
 *
 * WHAT IT IS FOR: the diverse path now owns every offset (see the route), and the window depends on
 * neither `offset` nor `limit` — it is a pure function of the predicate. Recomputing it per page
 * made a reader's fifth page pay the groupBy + up-to-12 fan-out + top-up a fifth time, on the app's
 * busiest unauthenticated endpoint. One computation, reused, is the whole point.
 *
 * WHAT IT IS NOT: it is NOT what makes pages agree with each other. That comes from the window
 * being DETERMINISTIC — the database ranks and caps the sellers (see the groupBy below), the merge
 * is pure, and the top-up is ordered — so two computations over the same data give the same head
 * whether or not either was cached. What the memo adds is that a reader's scroll does not have to
 * re-derive it.
 *
 * ⚠️ THE RESIDUAL, STATED PLAINLY: a reader whose later page is built from a DIFFERENT head than
 * their first — because the data moved, the entry expired or was evicted, or a deploy swapped the
 * process — can see a row twice. That is not a new exposure: plain `skip`/`take` over changing data
 * has always repeated and skipped rows the same way, which is why every sort here ends in a unique
 * `id` tiebreaker. Closing it properly needs a cursor or a client-sent seen-set, not a longer TTL.
 *
 * ⚠️ THE IN-FLIGHT PROMISE IS CACHED, NOT JUST THE RESULT. The home page's server render and the
 * client explorer's first fetch land together; caching only on completion lets both miss and both
 * fan out. TTL matches the feed's own `s-maxage=60`, so a memoized head is never staler than the
 * edge copy of the page it feeds.
 *
 * ⚠️ AND IT ADDS TAKEDOWN LATENCY, WHICH IS THE PRICE AND IS WORTH STATING. Head rows are served
 * from memory without re-checking `status`/`verified`, so a listing the seller hid or an admin
 * removed can stay on the first pages for up to a minute BEYOND the edge TTL — roughly doubling the
 * old window. Accepted deliberately: the tail is always live, and anything needing immediate
 * removal goes through the seller's own hide/delete, which the TAIL reflects immediately.
 *
 * ⛔ AND A CLOUDFLARE PURGE DOES NOT CLEAR THIS — an earlier draft of this note said it did, which
 * was simply wrong. The memo is PROCESS-LOCAL: a purge empties the edge, the next origin request
 * refills it from whatever the memo still holds, and only the 60s expiry or a container restart
 * clears it. So the true bound on a takedown is the memo TTL plus the edge TTL, not the edge alone.
 * If a listing must vanish faster than that, restart the container — that is the honest answer.
 *
 * ⚠️ AND A FALLBACK WINDOW IS NEVER CACHED — see `buildWindow`'s `diverse` flag. A transient
 * groupBy or fan-out failure yields the natural top 60, which is a DIFFERENT head; storing it for a
 * minute would make every following page exclude a set the reader never saw. Two reviewers found
 * this independently. A failure now costs one uncached request, not a minute of mismatched pages.
 */
const WINDOW_TTL = 60_000
const WINDOW_CACHE_MAX = 32
/**
 * ⛔ PRISMA 8, IN TWO PHASES (docs/prisma8-move.md, "The feed engine", plans v1–v2 and their two reviews, 2026-12-21).
 * Prisma 8 pays per row × column, and most per included relation, so the window is DECIDED on narrow rows — only the
 * columns a rule here reads (`DECIDE`: the fan-out's seller, seatOrder's price, splitRepeatedCovers' images and
 * varyCovers' title, isSecondHandGoods' type, condition and category) — and the CARDS are read once, for the final
 * ids, at the end of the build (`windowCards`). A rule that reads a column must find it in `DECIDE`: a missing one raises
 * nothing, the rule just stops (review 1 found three).
 *
 * The engine serves ONE projection, the card (`LISTING_CARD_SELECT`, every caller's), so the memo holds card rows and
 * its key no longer carries a `select`.
 */
export type FeedCardRow = Prisma.ListingGetPayload<{ select: typeof LISTING_CARD_SELECT }>
const DECIDE = ['id', 'sellerId', 'subcategorySlug', 'listingType', 'condition', 'categoryId', 'price', 'title', 'images'] as const
type DecideRow = Pick<Prisma.ListingGetPayload<{ select: Record<(typeof DECIDE)[number], true> }>, (typeof DECIDE)[number]>
/** A built window and whether it may be memoized — see `buildWindow`. */
type WindowBuild = { rows: DecideRow[]; diverse: boolean }
const windowCache = new Map<string, { at: number; rows: Promise<FeedCardRow[]> }>()

/**
 * ⛔ THIS FUNCTION RANKS SELLER GROUPS BY `rankScore`, SO IT SERVES ONLY THE SORT THAT ORDERS BY IT.
 * `diversityAppliesTo()` gates the call sites to the default sort today, and this assertion is what
 * keeps that true if anyone widens it: on any other ordering the group ranking would be computed
 * from a field the rows are not sorted by, silently. Falling back to the single-query window is the
 * honest answer — no diversity, but an order that matches what the caller asked for.
 */
function ranksByRankScoreDesc(orderBy: Prisma.ListingOrderByWithRelationInput[]): boolean {
  const first = orderBy[0] as Record<string, unknown> | undefined
  return !!first && first.rankScore === 'desc'
}

type WindowOptions = SeatOptions & {
  /**
   * Keep teacher profiles in the window — ONLY for a caller whose `where` already made the teacher
   * decision (/c/teachers, the API under `category=teachers`). Omitted, the default exclusion applies
   * exactly as before (home, storefronts): re-applying the scope without it emptied /c/teachers even
   * though the page passed `{ teachers: true }` to its own scopedListingWhere (disc-03 / rentals-01).
   */
  teachers?: boolean
  /**
   * ⛔ SKIP THE MEMO — READ AND WRITE (2026-10-15): build this window from the database, and neither take an entry nor
   * leave one. ONLY for an ISR page whose rows carry a public claim a purge must be able to withdraw: the two teacher
   * pages (/c/teachers and its district pages: the trust score and the order a live identity moves, and — with the
   * identity mark — a consent-bound tick).
   * The memo is PROCESS-LOCAL and no purge clears it (the note above), so a purged teacher page regenerating within
   * 60s of an earlier build baked the OLD rows back in for its 6h / 24h ISR window — and each edition runs its own
   * process, so even a purge that cleared one memo would leave the other. The cost: one window build per regeneration
   * of those two pages, which ISR bounds to one per purge or per window. /api/listings keeps the memo (s-maxage 60,
   * SWR 300 — it lags a purge by minutes, and cannot be purged by path anyway). Seat rules, scope and build: unchanged.
   */
  fresh?: boolean
}

/** The window's card rows (FeedCardRow), memoized for a minute unless `fresh`. */
export async function diverseFeedWindow(
  where: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  opts?: WindowOptions,
): Promise<FeedCardRow[]> {
  /**
   * ⛔ THE SCOPE IS RE-APPLIED HERE, NOT ASSUMED FROM THE CALLER — and `edition-lint` is why. Both
   * call sites already pass a `where` built by `scopedListingWhere`, so these reads were in fact
   * safe; the lint could not see that and failed the build, which is the correct outcome for a rule
   * guarding a licensing boundary. An ALLOW entry was the alternative, and a reviewer has already
   * rejected that reasoning once on `catalogue-seller.ts`: an ALLOW key is a FILE PATH, i.e. a
   * permanent promise about code that will change.
   *
   * ⚠️ APPLYING IT TWICE IS A NO-OP. `scopedListingWhere` returns the predicate untouched (services
   * edition) or `{ AND: [predicate, { sellerId: { notIn } }] }`, so a second application nests one
   * more AND with the same exclusion.
   *
   * ⚠️ IT IS ALSO PART OF THE CACHE KEY, WHICH IS THE POINT OF COMPUTING IT BEFORE THE LOOKUP. The
   * two editions differ ONLY by this exclusion, so keying on the caller's raw `where` would let the
   * marketplace serve a window built for the services edition — a licensing breach out of a cache.
   */
  const scoped = await scopedListingWhere(where, opts?.teachers ? { teachers: true } : undefined)
  /**
   * The projection is fixed (the card) since the Prisma 8 move, so the key carries none. While callers chose it, a
   * `select` left out of the key let one caller be served another's shape — three reviewers named that defect.
   */
  // ⚠️ The seat rules are part of the key: the same predicate with and without shared seats (or the
  // goods seats' candidates) is two different windows, and the SSR head must match the API head for
  // the SAME rules (sharedSeatsFor, goodsSeatsFor).
  const sharedSeats = !!opts?.sharedSeats
  const goodsSeats = !!opts?.goodsSeats
  const key = JSON.stringify([scoped, orderBy, sharedSeats, goodsSeats])
  // ⛔ A `fresh` window neither reads nor writes the memo (WindowOptions.fresh): it would otherwise serve, or leave
  // behind, rows a purge has just withdrawn. Not part of the key — a fresh call simply never touches the cache.
  const fresh = !!opts?.fresh
  const hit = fresh ? undefined : windowCache.get(key)
  /**
   * ⚠️ EVERY CALLER GETS ITS OWN ARRAY. The memo holds one array that would otherwise be handed by
   * reference to every concurrent request and to the home render — the old route pointedly passed
   * `rows.slice(0, 60)` for exactly this reason. `diversifyBySeller` is pure (readonly in, new array
   * out) so nothing mutates it today; a one-element-per-row copy is cheap enough that the invariant
   * should not depend on that staying true. The ROWS are still shared, and are read-only by
   * contract — `serializeListingCard` and `localizeListingTitles` both build new objects.
   */
  if (hit && Date.now() - hit.at < WINDOW_TTL) {
    // ⚠️ A HIT MOVES THE KEY BUT DOES NOT REFRESH `at`. Re-inserting makes eviction least-recently-
    // USED rather than least-recently-written, so a crawler rotating filter params can no longer
    // evict the root feed's window just by arriving 32 times; keeping `at` means a hit still cannot
    // extend a window's life past its TTL, which is what bounds how stale a served row can be.
    windowCache.delete(key)
    windowCache.set(key, hit)
    return hit.rows.then((r) => r.slice())
  }
  // Phase 2 runs ONCE, last, inside `built`: a failure there rejects the build, which deletes the memo entry below.
  const built: Promise<{ rows: FeedCardRow[]; diverse: boolean }> = buildWindow(scoped, orderBy, sharedSeats)
    .then((w) => varyCovers(w, scoped, orderBy))
    .then((w) => (goodsSeats ? withGoodsCandidates(w, scoped, orderBy) : w))
    .then(async (w) => ({ rows: await windowCards(w.rows.map((r) => r.id), scoped), diverse: w.diverse }))
  const rows = built.then((r) => r.rows)
  // A fresh build stored nothing, and must not delete a memoized caller's entry under the same key either.
  if (fresh) return rows
  // Neither a rejection nor a fallback window may stay cached — the next request must be free to
  // try again rather than inherit a head that no other page agrees with.
  built.then((r) => { if (!r.diverse) windowCache.delete(key) }, () => windowCache.delete(key))
  // ⚠️ DELETE BEFORE SET, OR THE HOTTEST ENTRY IS EVICTED FIRST. `Map.set` on an existing key keeps
  // its ORIGINAL insertion slot, so the root feed — inserted first and refreshed every minute —
  // would be the first thing dropped once 32 filtered predicates arrive. Re-inserting makes the
  // eviction order least-recently-REFRESHED, which is what "evict oldest" was meant to say.
  windowCache.delete(key)
  if (windowCache.size >= WINDOW_CACHE_MAX) windowCache.delete(windowCache.keys().next().value!)
  windowCache.set(key, { at: Date.now(), rows })
  return rows
}

/**
 * PHASE 2 — THE CARDS, for the window's final ids, in the window's order. Columns and includes come from
 * LISTING_CARD_SELECT itself (select8From7). Exported for its test only.
 *
 * ⛔ TWO READS AT ONCE, AND A CARD IS KEPT ONLY IF BOTH RETURN IT. (1) The SCOPE: the same `scoped` predicate as every
 * phase-1 read (teacher decision included) AND-ed with the ids, ids only. (2) The CARDS: by id alone, with the includes.
 * A row that stopped matching between the phases is DROPPED, never shown and never shifting another (the head may be one
 * card short; feedPagePlan takes any head length, and the tail excludes only what the head holds).
 * ⚠️ The two reads run on separate snapshots: an edit committing in the milliseconds between them can pair a passing scope
 * verdict with the edited card (gate 2026-12-21). It is served for at most the memo's minute, or until the page's purge —
 * the staleness the memo already allows any row edited just after its read; Prisma 7 read predicate and columns together.
 * Why not one read: measured 2026-12-21 on the production-shaped bench, Prisma 8 RC spends ~14 ms of CLIENT time on a
 * query that has both the scope's large predicate and nested includes (24 ms; the same SQL through raw pg: 8–10 ms;
 * includes on `id in` alone: 9 ms; the predicate without includes: 6.5 ms). Concurrent, the pair costs the slower one.
 */
export async function windowCards(ids: readonly string[], scoped: Prisma.ListingWhereInput): Promise<FeedCardRow[]> {
  if (!ids.length) return []
  // ⚠️ A FAILURE HERE FAILS THE REQUEST (gate 2026-12-21): there is no card-less window to serve, so the pair is tried
  // TWICE (a connection blip costs a retry, not the page); a second failure rejects the build, the memo keeps nothing and
  // the next request builds again (feed-window.test.ts, "a failed card read").
  const read = () => Promise.all([
    // edition-lint-allow: `scoped` — the value diverseFeedWindow resolved from scopedListingWhere(where), AND-ed with ids.
    Promise.resolve(db8.orm.public.Listing.where(where8From7('Listing', { AND: [scoped, { id: { in: [...ids] } }] })).select('id').all()),
    // edition-lint-allow: phase-1 ids, each read on `scoped`; only those the scope read beside this one returns are kept.
    Promise.resolve(select8From7('Listing', db8.orm.public.Listing.where((l) => l.id.in([...ids])), LISTING_CARD_SELECT).all()) as unknown as Promise<FeedCardRow[]>,
  ])
  const [live, rows] = await read().catch((e: unknown) => {
    // ⚠️ A STALL IS NOT RETRIED (gate 2026-12-21): a pool or statement timeout means the database is short, and a second
    // wait would double the visitor's and add load where there is least room. Only a blip (a reset connection) is.
    if (/time(d)?\s?out|canceling statement/i.test(e instanceof Error ? e.message : String(e))) throw e
    console.error('[feed-window] card read failed — trying once more', e)
    return read()
  })
  const inScope = new Set(live.map((r) => r.id))
  const byId = new Map(rows.map((r) => [r.id, r]))
  return ids.flatMap((id) => (inScope.has(id) ? byId.get(id) ?? [] : []))
}

/**
 * THE DEFAULT FEED'S HEAD — the window, dealt by the seat rules (diversifyBySeller: the seller
 * round-robin, the shared seats and, on the home feed, the goods seats).
 *
 * ⛔ ONE FUNCTION FOR THE HOME PAGE'S SERVER RENDER AND FOR /api/listings. The home page renders the
 * head's first twelve and the explorer fetches page 2 from the API, which cuts it from ITS head; if the
 * two heads were assembled by two copies of "window, then diversify", one copy gaining a rule (the goods
 * seats did) would make page 2 repeat a card the server rendered and skip another. Same function, same
 * rules (HOME_FEED_SEATS there, sharedSeatsFor + goodsSeatsFor here), same head.
 * ⚠️ `diversifyBySeller` STILL RUNS OVER A WINDOW THAT IS ALREADY A ROUND-ROBIN, AND IT IS NOT
 * REDUNDANT: the window decides WHICH rows (each seller's best, merged); this deals whatever came back,
 * which matters on the fallback paths inside it — a groupBy failure, one seller, or a window the fan-out
 * under-filled all return the plain top-N — and it is where the goods seats are reserved.
 */
export async function diverseFeedHead(
  where: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  opts?: WindowOptions,
): Promise<FeedCardRow[]> {
  const win = await diverseFeedWindow(where, orderBy, opts)
  // The seat rules read only id / sellerId / subcategorySlug / listingType / condition / category.slug — all on the
  // card; the rows themselves come back untouched, in a new order.
  const seats: SeatOptions = { sharedSeats: !!opts?.sharedSeats, goodsSeats: !!opts?.goodsSeats }
  return diversifyBySeller(win as unknown as Diversifiable[], seats) as unknown as typeof win
}

/**
 * ⛔ A READ WITH A FALLBACK COMPILES ITS FILTER INSIDE ITS PROMISE (gate 2026-12-21). `where8From7` runs while a query is
 * BUILT, and it throws on a shape it does not cover; called inline in an argument list, that throw is synchronous and
 * skips the `.catch` the read hangs its fallback on — a refused filter in the cover top-up took the whole build down
 * instead of costing the variety. `later(() => read)` turns it into a rejection, which the fallback handles. Reads with no
 * fallback (single(), windowCards, the tail) sit in async functions, where the same throw already rejects. A refusal of
 * the CALLER'S filter fails every read alike — single() compiles it too — so what guards that is parity on the callers'
 * real filters (feed-window.pg8.test.ts).
 */
const later = <T,>(read: () => PromiseLike<T>): Promise<T> => Promise.resolve().then(read)

/**
 * GROUPS RANKED BY THEIR BEST `rankScore`, BEST FIRST, `sellerId` DESC ON A TIE — what Prisma 7's
 * `groupBy({ _max: { rankScore }, orderBy: [{ _max: { rankScore: 'desc' } }, { sellerId: 'desc' }], take })` returned.
 * Prisma 8 cannot order groups by an aggregate, so it reads every group (one row per seller in scope — 289 in production
 * on 2026-12-21) and sorts here. It can differ from the SQL order only on a tie at the box's 15 float digits, or on a
 * seller-id pair the en_US collation orders unlike code units (none of production's 376 ids, measured 2026-12-21) —
 * deterministic either way, so the SSR render and the API still pick the same groups. `rankScore` is NOT NULL, so a
 * group's best is never null.
 */
function topGroups(groups: ReadonlyArray<{ sellerId: string; best: number | null }>, take: number) {
  return [...groups]
    .sort((a, b) => ((b.best ?? -Infinity) - (a.best ?? -Infinity)) || (a.sellerId < b.sellerId ? 1 : a.sellerId > b.sellerId ? -1 : 0))
    .slice(0, take)
}

/** `diverse: false` marks a fallback window — a natural top-60, which must never be memoized. */
async function buildWindow(
  scoped: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  sharedSeats = false,
): Promise<WindowBuild> {
  const size = FEED_DIVERSITY_WINDOW
  const ord = orderBy8From7('Listing', orderBy)
  // edition-lint-allow: every read in this function uses `scoped` — the value the exported
  // wrapper above produced from scopedListingWhere(where) before it computed the cache key.
  // Rule A counts guard MENTIONS against reads; this file deliberately resolves the scope ONCE
  // so that the cache key and every query are provably the same predicate. Extra calls would
  // exist only to satisfy a count, and a second resolution is the thing that could drift.
  const single = async () => ({ rows: await db8.orm.public.Listing.where(where8From7('Listing', scoped)).orderBy(ord).limit(size).select(...DECIDE).all() as DecideRow[], diverse: false })
  if (!ranksByRankScoreDesc(orderBy)) return single()

  /**
   * SHARED SEATS (feed-diversity.ts, SHARED_SEAT_SUBCATEGORIES and SHARED_SEAT_SELLERS): a shared
   * catalogue's rows never take a SELLER seat — nine carriers, or eighteen job boards, would otherwise
   * take most of the twelve — and each catalogue comes back below as ONE group. ⚠️ `subcategorySlug:
   * null` is named explicitly: SQL `NULL NOT IN ('esim')` is NULL, so a bare `notIn` would silently
   * drop every listing that has no subcategory from the fan-out. (`sellerId` is never null.)
   * With the rule off, `sellerScope` IS `scoped`, `seatDefs` is empty, and every query below is
   * exactly what it was.
   */
  const sharedSellerIds = Object.values(SHARED_SEAT_SELLERS).flat()
  const sellerScope: Prisma.ListingWhereInput = sharedSeats
    ? { AND: [scoped, { OR: [{ subcategorySlug: null }, { subcategorySlug: { notIn: [...SHARED_SEAT_SUBCATEGORIES] } }] }, { sellerId: { notIn: sharedSellerIds } }] }
    : scoped
  /**
   * One definition per shared seat: the eSIM aisle, then each seller set. `freeFirst` is the eSIM
   * seat's inner order (seatOrder: the free tourist plan leads, owner 2026-09-27); on a job a price of
   * 0 means "Salary: see details", not free, so the boards take plain turns.
   */
  const seatDefs: { where: Prisma.ListingWhereInput; freeFirst: boolean }[] = sharedSeats
    ? [
        { where: { subcategorySlug: { in: [...SHARED_SEAT_SUBCATEGORIES] } }, freeFirst: true },
        ...Object.values(SHARED_SEAT_SELLERS).map((ids) => ({ where: { sellerId: { in: [...ids] } }, freeFirst: false })),
      ]
    : []

  /**
   * ⛔ THE SELLERS ARE PICKED BY THEIR BEST `rankScore`, THEN CUT — the first cut asked for every seller
   * unordered and then took `slice(0, 12)` of whatever Postgres happened to return. Two defects in one line,
   * both found by all four reviewers. (1) `groupBy` carries NO ordering guarantee, so with a
   * thirteenth seller the site's top-ranked listing could be dropped from the window entirely
   * because its seller landed thirteenth, and the SSR render and the API call could select
   * DIFFERENT twelve — a head that differs between the two is the hydration reshuffle this window
   * exists to prevent. (2) The groups were then re-sorted in JS by `row[0].rankScore`, a field
   * `LISTING_CARD_SELECT` does not select: measured, it is `undefined` on every row, so `?? 0` made
   * every group tie and the entire ordering silently collapsed to ascending `id`.
   *
   * The MAX `rankScore` per seller answers both: the twelve sellers kept are the twelve whose BEST
   * listing ranks highest — the intended selection, not merely a deterministic one — and no comparator
   * reads a field that is not on the row. `sellerId` breaks ties so the order is total. Since the Prisma 8
   * move the database computes the maxima and `topGroups` sorts and cuts them (Prisma 8 cannot order
   * groups by an aggregate): the order is still total and the same on every render.
   */
  // edition-lint-allow: `scoped`, as above — this aggregate reads the same predicate.
  const sellers = await later(() => db8.orm.public.Listing.where(where8From7('Listing', sellerScope)).groupBy('sellerId')
    .aggregate((a) => ({ best: a.max('rankScore') })))
    .then((groups) => topGroups(groups as Array<{ sellerId: string; best: number | null }>, MAX_SELLER_FANOUT)).catch((e: unknown) => {
    // ⚠️ LOUD, BECAUSE THIS CATCH HIDES PERMANENT FAILURES AS READILY AS TRANSIENT ONES. A Prisma
    // validation error on the `_max` ordering would send every request down `single()` for ever —
    // the seller monopoly back, with no signal anywhere. Falling back is right; doing it silently
    // is what made the original bug survive a month.
    console.error('[feed-window] seller groupBy failed — serving the undiversified window', e)
    return null
  })
  // A groupBy failure must not take the home page down — fall back to the behaviour that shipped.
  if (!sellers) return single()

  // Each shared seat, when the rule is on: its best rank (to place it among the sellers) and its rows.
  // edition-lint-allow: `scoped` AND-ed with the seat's own clause — narrowing only.
  // Prisma 8's max over no rows is `null`, as Prisma 7's `_max` (measured 2026-12-21): an empty seat stays `null`.
  const seatBests = await Promise.all(seatDefs.map((def) =>
    // edition-lint-allow: `scoped` AND-ed with the seat's own clause — narrowing only.
    later(() => db8.orm.public.Listing.where(where8From7('Listing', { AND: [scoped, def.where] })).aggregate((a) => ({ best: a.max('rankScore') })))
      .then((a) => a.best as number | null, (e: unknown) => {
        console.error('[feed-window] catalogue aggregate failed — serving the undiversified window', e)
        return undefined
      })))
  // `undefined` = the read FAILED (fall back, like a failed fan-out); `null` = no rows in that seat.
  if (seatBests.some((b) => b === undefined)) return single()
  const liveSeats = seatDefs.flatMap((def, i) => (seatBests[i] != null ? [{ ...def, best: seatBests[i] as number }] : []))
  const seats = sellers.length + liveSeats.length
  if (seats < 2) return single()

  const perSeller = Math.max(1, Math.ceil(size / seats) + 2)
  /**
   * ⚠️ A PARTIAL FAN-OUT IS NOT A WINDOW. `Promise.all` rejects on the first failure, and a
   * per-query `.catch(() => [])` would be worse than the rejection: it would silently drop a seller
   * and hand back a head that no other request agrees with, which is exactly the exclusion-set
   * mismatch above. All twelve or none — and "none" means the single-query window, not an error.
   */
  // edition-lint-allow: `scoped` AND-ed with one sellerId — narrowing only, never widening.
  const candidates = await Promise.all([
    ...sellers.map((s) =>
      // edition-lint-allow: `scoped` (inside sellerScope) AND-ed with one sellerId — narrowing only.
      later(() => db8.orm.public.Listing.where(where8From7('Listing', { AND: [sellerScope, { sellerId: s.sellerId }] })).orderBy(ord).limit(perSeller).select(...DECIDE).all()) as Promise<DecideRow[]>),
    ...liveSeats.map((seat) => catalogueGroup({ AND: [scoped, seat.where] }, orderBy, perSeller, seat.freeFirst)),
  ]).catch((e: unknown) => {
    console.error('[feed-window] seller fan-out failed — serving the undiversified window', e)
    return null
  })
  if (!candidates) return single()

  // Groups keep the order the database ranked their sellers in — see the groupBy note above. Each
  // shared seat is placed by its best row among them: a STABLE sort by best rank, sellers first on a
  // tie, seats in definition order — so a seat leads exactly when its best listing would have led, and
  // with one seat this is the splice it replaced (before the first seller whose best ranks BELOW it).
  const ordered = liveSeats.length
    ? [
        ...sellers.map((s, i) => ({ best: s.best ?? -Infinity, rows: candidates[i] })),
        ...liveSeats.map((seat, i) => ({ best: seat.best, rows: candidates[sellers.length + i] })),
      ].sort((a, b) => (a.best === b.best ? 0 : b.best > a.best ? 1 : -1)).map((g) => g.rows)
    : candidates
  const groups = ordered.filter((g) => g.length > 0)
  const merged = mergeRoundRobin(groups)
  /**
   * ⛔ AN UNDER-FILLED WINDOW IS TOPPED UP, NOT ABANDONED. The first cut fell back to `single()`
   * whenever the fan-out returned fewer than `size` rows — which, with one deep seller and eight
   * shallow ones, meant returning sixty consecutive rows from the deep seller and reinstating the
   * exact monopoly this function exists to remove. Three reviewers found it. Topping up from
   * natural order keeps the diverse head and fills the tail with what would have been there anyway.
   */
  /**
   * ⛔ `groups.length >= 2`, NOT `true` — this return said `true` unconditionally while its sibling
   * below tested the groups, and a reviewer caught the asymmetry. If the groupBy names several
   * sellers but only one of them actually yields rows, `merged` is sixty rows of ONE catalogue: the
   * monopoly this function exists to break, flagged as diverse and then memoized for a minute.
   * A window earns the flag by containing more than one seller, on both paths.
   */
  if (merged.length >= size) return { rows: merged.slice(0, size), diverse: groups.length >= 2 }
  const have = new Set(merged.map((r) => r.id))
  // edition-lint-allow: `scoped` again — the top-up shares the one scopedListingWhere computed by
  // the caller above, and additionally excludes ids already merged. Same constraint as the groupBy
  // above: the scope is computed once for every read in this file.
  const top = await db8.orm.public.Listing.where(where8From7('Listing', { AND: [scoped, { id: { notIn: [...have] } }] }))
    .orderBy(ord).limit(size - merged.length).select(...DECIDE).all() as DecideRow[]
  /**
   * ⛔ `diverse` IS NOT UNCONDITIONALLY TRUE HERE. If every fan-out came back empty, `merged` is
   * empty and this window is 60 rows of pure natural order — a fallback wearing the diverse flag,
   * which would then be memoized for a minute and make the following pages exclude a head no
   * reader ever saw. That is the 23-repeat regression, reintroduced by the cache meant to prevent
   * it. A window is diverse only if the round-robin actually contributed more than one seller.
   */
  return { rows: [...merged, ...top], diverse: groups.length >= 2 }
}

/** Below this many repeats from one seller the seller's rows are only reordered, with no extra query. */
const COVER_REPEATS_WORTH_A_QUERY = 6

/**
 * EACH SELLER SHOWS DIFFERENT PHOTOS BEFORE REPEATING ONE, INSIDE THE SEATS THAT SELLER ALREADY HOLDS (splitRepeatedCovers).
 * ⛔ PER SELLER, NEVER ACROSS SELLERS: the window's fairness comes from the fan-out above, and a global "distinct first" pushed a
 * small seller's second row behind dozens of a big seller's, or off the window altogether (review, 2026-11-05). So every row
 * keeps a position belonging to its own seller, and only which of that seller's rows sits there changes.
 * When a seller's repeats are enough to be a wall, that seller's next-ranked rows under other titles come ahead of them. The
 * repeats are never lost: rows pushed off the end of the window reach the feed through the tail, which continues in rank order
 * excluding only what the window served. A failed top-up costs the variety, not the feed.
 */
async function varyCovers(
  win: WindowBuild,
  scoped: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
): Promise<WindowBuild> {
  type Row = DecideRow
  const rows = win.rows
  const keyOf = (r: Row) => r.sellerId ?? `row:${r.id}`
  const bySeller = new Map<string, Row[]>()
  for (const r of rows) {
    const list = bySeller.get(keyOf(r))
    if (list) list.push(r)
    else bySeller.set(keyOf(r), [r])
  }
  const split = new Map([...bySeller].map(([k, list]) => [k, splitRepeatedCovers(list)] as const))
  if (![...split.values()].some((v) => v.repeats.length > 0)) return win

  // Not a shared seat's sellers: their rows are dealt as one catalogue (feed-diversity.ts), so a top-up by seller could not keep that deal.
  const sharedSellers = new Set(Object.values(SHARED_SEAT_SELLERS).flat())
  const walls = [...split].filter(([k, v]) => v.repeats.length >= COVER_REPEATS_WORTH_A_QUERY && !sharedSellers.has(k))
  let more: Row[] = []
  if (walls.length > 0) {
    // One query per wall seller, each with its own exclusions and its own quota: a global `take` let one seller use up another's, and one
    // seller's "Studio" says nothing about another's. Walls are rare (usually one seller), and this runs once per memoized window.
    const found = await Promise.all(walls.map(([k, v]) =>
      // edition-lint-allow: `scoped` — the value the exported wrapper resolved from scopedListingWhere(where).
      later(() => db8.orm.public.Listing.where(where8From7('Listing', {
        AND: [scoped, { id: { notIn: rows.map((r) => r.id) } }, { sellerId: k }, { title: { notIn: [...new Set(v.repeats.flatMap((r) => (r.title ? [r.title] : [])))] } }],
      })).orderBy(orderBy8From7('Listing', orderBy)).limit(v.repeats.length).select(...DECIDE).all()).catch((e: unknown) => {
        console.error('[feed-window] cover top-up failed — serving the reordered window', e)
        return []
      }) as Promise<Row[]>))
    more = found.flat()
  }

  const queue = new Map([...split].map(([k, v]) => {
    const extra = more.filter((r) => keyOf(r) === k).slice(0, v.repeats.length)
    // A top-up row can carry a cover already shown under another title (a building's duplex and commercial unit share one
    // photo), so this seller's whole candidate list is split again: every distinct cover leads, whichever query found it.
    const final = splitRepeatedCovers([...v.distinct, ...extra])
    return [k, [...final.distinct, ...final.repeats, ...v.repeats].slice(0, bySeller.get(k)!.length)] as const
  }))
  return { ...win, rows: rows.map((r) => queue.get(keyOf(r))!.shift()!) }
}

/**
 * `categoryId` → slug, for isSecondHandGoods on phase-1 rows (which carry the id, not the relation). Remembered for ten
 * minutes per process (gate 2026-12-21): read per window build, it put a query on EVERY full home window — production's
 * usual case, where the window already offers goods from four shops, read nothing before. A category's slug changes about
 * never; when it does, the goods seats classify by the old one for at most ten minutes.
 * ⛔ ONLY A MAP THAT WAS READ IS KEPT, never the read in flight (gate 2026-12-21): a shared pending read that hung would
 * hold every later build for the whole ten minutes. Builds that start while it is unread each read it — the table is
 * small, and the window memo already makes that one read a minute per window.
 */
const SLUG_TTL = 10 * 60_000
let slugMemo: { at: number; map: Map<string, string> } | null = null
async function categorySlugs(): Promise<Map<string, string>> {
  if (slugMemo && Date.now() - slugMemo.at < SLUG_TTL) return slugMemo.map
  const rows = await later(() => db8.orm.public.Category.select('id', 'slug').all())
  const map = new Map(rows.map((c) => [c.id, c.slug]))
  slugMemo = { at: Date.now(), map }
  return map
}

/** The goods seats' rows as a predicate — feed-diversity.ts isSecondHandGoods: used, for sale, in a category of things. */
const GOODS_WHERE: Prisma.ListingWhereInput = { listingType: 'sell', condition: 'used', category: { slug: { in: [...GOODS_CATEGORY_SLUGS] } } }


/**
 * THE GOODS SEATS' CANDIDATES (feed-diversity.ts GOODS_SEATS, home feed only). reserveGoodsSeats can only
 * move goods rows the window holds, and the window is the twelve best-ranked SELLERS — on a day the rental
 * importers, the job employers and the shared catalogues hold the top of the ranking it can hold no
 * second-hand goods at all, and the seats would stay empty while thousands of goods rows wait below it.
 *
 * So a window offering goods from fewer than GOODS_SEAT_ROWS sellers gets the best goods row of each
 * best-ranked goods seller it lacks — ONE per seller, so four seats can be four shops (the round-robin's
 * own rule; a tie-clustered top-N would hand all four to one importer) — and, while that still makes fewer
 * than GOODS_SEAT_ROWS goods rows (a catalogue with one or two goods sellers), the next goods rows in rank
 * order. ⚠️ APPENDED, NEVER SPLICED: the window's own rows keep their order; diversifyBySeller deals the
 * newcomers into their sellers' turns and the reservation lifts only what a seat needs. The head can
 * therefore run a few rows past FEED_DIVERSITY_WINDOW — feedPagePlan takes any head length, and the API's
 * tail excludes every head row, so nothing is served twice.
 * ⚠️ USUALLY NO QUERY AT ALL: measured read-only 2026-10-05, seven of the window's twelve sellers sell goods,
 * so this returns before reading anything — but the category slugs (categorySlugs), remembered for ten minutes, so
 * one read per ten minutes per process. Otherwise a groupBy and at most five reads — once per memoized window,
 * never per page — all narrowing the one `scoped` predicate.
 * ⚠️ A FAILED READ IS NOT A SMALLER WINDOW TO KEEP: it marks the window `diverse: false`, which the memo
 * refuses, exactly like a failed fan-out — the next request builds the real one.
 */
async function withGoodsCandidates(
  base: WindowBuild,
  scoped: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
): Promise<WindowBuild> {
  const rows = base.rows
  // A window short of FEED_DIVERSITY_WINDOW is the whole catalogue — the top-up (or the single query)
  // ran dry — so every goods row is already in it and there is nothing to fetch.
  if (rows.length < FEED_DIVERSITY_WINDOW) return base
  // Phase-1 rows carry `categoryId`, and isSecondHandGoods reads `category.slug` — mapped through the remembered category
  // slugs (categorySlugs). A category is not edition-scoped: it only classifies rows already in scope.
  let slugOf: Map<string, string>
  try {
    slugOf = await categorySlugs()
  } catch (e) {
    console.error('[feed-window] goods-seat candidates failed — serving the window without them, unmemoized', e)
    return { rows: base.rows, diverse: false }
  }
  const isGoods = (r: DecideRow) => isSecondHandGoods({ ...r, category: { slug: slugOf.get(r.categoryId) ?? null } } as Diversifiable)
  const inWindow = rows.filter(isGoods)
  const sellers = new Set(inWindow.map((r) => r.sellerId))
  if (sellers.size >= GOODS_SEAT_ROWS) return base
  const goodsScope: Prisma.ListingWhereInput = { AND: [scoped, GOODS_WHERE] }
  const ord = orderBy8From7('Listing', orderBy)
  try {
    // edition-lint-allow: `scoped` AND-ed with the goods clause — narrowing only, like the seats above.
    const top = topGroups(await db8.orm.public.Listing.where(where8From7('Listing', goodsScope)).groupBy('sellerId')
      .aggregate((a) => ({ best: a.max('rankScore') })) as Array<{ sellerId: string; best: number | null }>, GOODS_SEAT_ROWS + sellers.size)
    const lacking = top.map((g) => g.sellerId).filter((s) => !sellers.has(s)).slice(0, GOODS_SEAT_ROWS - sellers.size)
    // ⚠️ `notIn` the window even here, where no row SHOULD match it: a listing re-typed to goods between the
    // window's read and this one (it was in the window as a rental) would otherwise be appended a second
    // time — one card twice, memoized for a minute or baked into the 6h ISR home (review, 2026-10-05).
    const windowIds = rows.map((r) => r.id)
    const firsts = (await Promise.all(lacking.map((sellerId) =>
      // edition-lint-allow: the goods scope AND-ed with one sellerId — narrowing only.
      Promise.resolve(db8.orm.public.Listing.where(where8From7('Listing', { AND: [goodsScope, { sellerId }, { id: { notIn: windowIds } }] })).orderBy(ord).limit(1).select(...DECIDE).all()) as Promise<DecideRow[]>))).flat()
    const short = GOODS_SEAT_ROWS - inWindow.length - firsts.length
    if (short <= 0) return { rows: [...base.rows, ...firsts], diverse: base.diverse }
    const held = [...windowIds, ...firsts.map((r) => r.id)]
    // edition-lint-allow: the goods scope minus the rows already held — narrowing only.
    const more = await db8.orm.public.Listing.where(where8From7('Listing', { AND: [goodsScope, { id: { notIn: held } }] })).orderBy(ord).limit(short).select(...DECIDE).all() as DecideRow[]
    return { rows: [...base.rows, ...firsts, ...more], diverse: base.diverse }
  } catch (e) {
    console.error('[feed-window] goods-seat candidates failed — serving the window without them, unmemoized', e)
    return { rows: base.rows, diverse: false }
  }
}

/**
 * The shared seat's rows: the catalogue's best, INTERLEAVED BY SELLER inside the seat, so the seat's
 * first card is one carrier's best, its second another carrier's, and so on — not seven plans from
 * whichever carrier's ids sort first when their scores tie (nine carriers imported together all score
 * the same). Fetches the catalogue (up to CATALOGUE_FETCH), interleaves it, keeps one seat's worth.
 * Deterministic: same rows in, same order out, on the SSR render and the API call.
 */
/** Upper bound on the rows ONE shared seat interleaves (the eSIM catalogue is 63 today). */
const CATALOGUE_FETCH = 240

async function catalogueGroup(
  where: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  take: number,
  freeFirst = true,
) {
  // edition-lint-allow: `where` is `scoped` AND-ed with one shared seat's clause (buildWindow).
  // ⛔ NOT `take * 4`. Rows imported together tie on rankScore and then sort by id, i.e. in CLUSTERS
  // of one seller: with 9 carriers x 7 plans, the first 28 rows were the four most recently imported
  // carriers, and the other five could never reach the window (a reviewer's catch). The whole
  // catalogue slice is fetched — bounded, card-sized rows, once per memoized window — so every seller
  // gets its turn inside the seat.
  // edition-lint-allow: `where` is `scoped` AND-ed with one shared seat's clause (buildWindow).
  const rows = await db8.orm.public.Listing.where(where8From7('Listing', where)).orderBy(orderBy8From7('Listing', orderBy)).limit(CATALOGUE_FETCH).select(...DECIDE).all() as DecideRow[]
  return seatOrder(rows, { freeFirst }).slice(0, take)
}

/**
 * The order INSIDE the shared seat: still one turn per seller, but a seller with a FREE plan takes its
 * turn first and leads with that plan. ⛔ Owner, 2026-09-27: "remove sim fpt from homepage and show
 * mobifone free 10gb instead" — the seat is the feed's first card whenever the catalogue holds the top
 * rankScore, and nine carriers imported together tie on it, so card one went to whichever carrier's ids
 * sorted first (SIM FPT). A free tourist eSIM is the most useful first card for this audience. Free rows
 * stay inside the round-robin, so several free plans from one carrier cannot take the seat's first
 * turns. Only the seat's INNER order changes: its place in the feed and every rankScore are untouched.
 * `price` is a Float in the card select, so `=== 0` holds. Pure, so SSR and API agree.
 */
export function seatOrder<R extends { id: string; sellerId?: string | null; price?: number | null }>(
  rows: readonly R[],
  { freeFirst = true }: { freeFirst?: boolean } = {},
): R[] {
  const isFree = (r: R) => freeFirst && r.price === 0
  const bySeller = new Map<string, R[]>()
  for (const r of rows) {
    const k = r.sellerId ?? r.id
    const b = bySeller.get(k)
    if (b) b.push(r)
    else bySeller.set(k, [r])
  }
  // Stable sorts: rank order survives among the free and among the rest.
  const groups = [...bySeller.values()].map((g) => [...g.filter(isFree), ...g.filter((r) => !isFree(r))])
  const withFree = groups.filter((g) => isFree(g[0]))
  return mergeRoundRobin([...withFree, ...groups.filter((g) => !isFree(g[0]))])
}

/**
 * ⛔ THE PAGE ARITHMETIC, EXTRACTED SO IT CAN BE TESTED — because two of the three measured defects
 * in this whole change lived here, in route code no test could reach.
 *
 * ⛔ DEFECT ONE: the offset was counted TWICE. The first cut fetched the tail at `skip: offset - 60`
 * and then indexed `[...head, ...tail].slice(offset, …)`, which serves rows 120-179 where 60-119
 * belong. Measured before and after that attempt: 240 rows holding 217 distinct listings, 23
 * repeats, unchanged. The head and the tail are TWO INDEX SPACES and only one may carry the offset.
 *
 * ⛔ DEFECT TWO: pages past the window took a plain `findMany` with no exclusion, re-serving the
 * rows the window had pulled UP from below rank 60 — the same 23 repeats, this time between page 1
 * and pages 3-4 while page 2 stayed clean, which is precisely how it hid.
 *
 * The contract: `fromHead` is a half-open range into the ALREADY-REORDERED head, `tailSkip` is
 * measured from the END of the head (the head's rows are excluded from that query, so the two
 * spaces line up), and `tailTake` is whatever the head could not supply.
 */
export function feedPagePlan(headLength: number, offset: number, limit: number) {
  if (offset >= headLength) {
    return { fromHead: null, tailSkip: offset - headLength, tailTake: limit }
  }
  const end = Math.min(offset + limit, headLength)
  const fromHead = { start: offset, end }
  const taken = end - offset
  // Straddles the boundary: the remainder is the very START of the tail, never `offset` into it.
  return { fromHead, tailSkip: 0, tailTake: limit - taken }
}

/**
 * ONE PAGE OF THE DEFAULT FEED AT ANY OFFSET, CUT FROM A HEAD THE SEAT RULES HAVE ALREADY DEALT (diverseFeedHead, or the window +
 * diversifyBySeller a category page renders its first page from) — what /api/listings serves for Show more
 * (src/app/api/listings/feed-payload.ts, the `diversityAppliesTo(sort)` branch, calls this): rows inside the head are sliced from it, rows
 * past it come from a tail query in the same order that EXCLUDES the head (feedPagePlan has both defects that ruled out
 * anything simpler). A server-rendered `?page=N` (src/lib/category-pages.ts) is therefore the API's own offset (N−1)×size,
 * so Show more from it continues the same sequence, as it does from page 1.
 * `teachers`: the teacher decision the caller's `where` already made (the API's `teachersIn`; the category and district pages'
 * `{ teachers: true }`), passed to the tail's scope as given.
 */
export async function feedPageAfterHead(
  head: readonly FeedCardRow[],
  where: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  page: { offset: number; limit: number },
  opts?: { teachers?: boolean },
): Promise<FeedCardRow[]> {
  const plan = feedPagePlan(head.length, page.offset, page.limit)
  const fromHead = plan.fromHead ? head.slice(plan.fromHead.start, plan.fromHead.end) : []
  if (plan.tailTake <= 0) return fromHead
  // ⛔ TWO READS, NOT ONE (gate 2026-12-21, MEASURED — review 1 had kept it one): the scope predicate together with the
  // card's nested includes costs Prisma 8 ~14 ms of client time. Electronics past the head, warm memo, 25 interleaved
  // rounds: Prisma 7 8.8 ms, one read 24.7, these two 13.0 (real estate 41.7 / 45.9 / 38.8, home 90.1 / 92.6 / 66.1;
  // the same ids in all three). The first read decides the page — scoped, ordered, cut — and the second reads its cards
  // by id, in that order — through windowCards, the window's own card read (gate 2026-12-21): it re-checks the scope
  // beside the cards, so a row taken down between the reads is DROPPED rather than shown edited, and tries the pair twice.
  // A dropped row makes a page one short; the explorer ends the feed only on an EMPTY page.
  const scoped = await scopedListingWhere(where, opts)
  const tailWhere = where8From7('Listing', { AND: [scoped, { id: { notIn: head.map((r) => r.id) } }] })
  const picked = await db8.orm.public.Listing.where(tailWhere).orderBy(orderBy8From7('Listing', orderBy)).offset(plan.tailSkip).limit(plan.tailTake).select('id').all()
  return [...fromHead, ...(await windowCards(picked.map((r) => r.id), scoped))]
}

/** Testing seam: the window is memoized for a minute, which a test must be able to reset. */
export function __resetFeedWindowCache() {
  windowCache.clear()
  slugMemo = null
}
