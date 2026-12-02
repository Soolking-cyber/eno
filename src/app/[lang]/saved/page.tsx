'use client'

import { useRouter } from 'next/navigation'
import Link from 'next/link'
import { AlertTriangle } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { EmptyState } from '@/components/ui/empty-state'
import { PageHeader } from '@/components/ui/page-header'
import { Alert } from '@/components/ui/alert'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { ListingCard } from '@/components/marketplace/listing-card'
import { SavedSearches } from '@/components/marketplace/saved-searches'
import { PriceAlertsButton } from '@/components/marketplace/price-alerts-button'
import { SavedUnavailableSection } from '@/components/marketplace/saved-unavailable'
import { Mascot } from '@/components/marketplace/mascot'
import { useFavorites } from '@/context/favorites-context'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { localizedHref } from '@/lib/lang-pinned'
import { ListingCardSkeleton, SAVED_SKELETON_COUNT } from '@/components/marketplace/listing-card-skeleton'
import { LISTING_GRID } from '@/components/marketplace/listing-grid'

export default function SavedPage() {
  const { count, saved, savedUnavailable, savedError, retrySaved, synced } = useFavorites()
  const { user, loading: authLoading, openSignIn } = useAuth()
  const { tr, lang } = useLanguage()
  // A Vietnamese page goes to the `/vi` home twin, never the English-pinned `/` (A1-LANG).
  // The reader's language: links follow a live language folder's reader into it (src/lib/lang-pinned.ts localizedHref).
  const variant = lang
  const router = useRouter()
  // Preloaded + cached in FavoritesContext — instant, no fetch-on-open.
  const list = saved ?? []
  const loading = saved === null
  // ⛔ A READ THAT FAILED WITH NOTHING ON SCREEN IS A FAULT, NOT "NO SAVED LISTINGS YET" (best-practice gap 2026-11-10). A signed-in
  // account whose first read failed settles with an empty list (saved-sync.ts `failed` + `ready`), as does a list loaded empty
  // whose next fetch failed after a new heart: the page said "0 saved listings", "Some saved listings couldn't be loaded" and
  // "No saved listings yet" at once — a reader told their saves are gone re-saves or gives up. With nothing loaded the page
  // shows the fault block alone; the warning row stays the caution over a PARTLY loaded grid (or "No longer available").
  const failedEmpty = savedError && !loading && list.length === 0 && savedUnavailable.length === 0
  // …and the header does not count what it could not read: "0 saved listings" is a guess when the account's list never came.
  const countUnknown = failedEmpty && count === 0

  return (
    <div className="flex min-h-page flex-col blob-bg">
      <Header />
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-6 pb-12">
        {/* ⚠️ WHERE THESE SAVES LIVE, SAID ONLY WHEN IT IS TRUE (saves across devices, owner 2026-11-09: "3 ok").
            A signed-in account's saves are on the server (favorites-context.tsx `synced`): nothing to say. A signed-out
            reader's live in this browser only — and signing in now DOES keep them (they move into the account at sign-in,
            src/lib/saved-sync.ts), so the line says so and opens the ONE sign-in popup (owner 2026-08-28), in the same
            row, no new one. Signed in but the account list unavailable here (the table missing, a failed first read): "on
            this device only", true again. While auth is still booting (lazily), only the count — the reader may well be
            signed in.
            Price-drop alerts (owner 2026-11-17, Reverb study): a header action, never a row — the account's saves only; a guest's
            hearts are on the device and get no alerts. */}
        <PageHeader
          className="mb-6"
          title={tr('Saved', 'Tin đã lưu')}
          meta={
            <>
              {/* The line keeps its height when it has nothing else to say: an empty line would collapse and lift the page. */}
              {countUnknown ? (synced || authLoading ? '\u00a0' : null) : <>{count} {tr(count === 1 ? 'saved listing' : 'saved listings', 'tin đã lưu')}</>}
              {!synced && !authLoading && (
                <span className="text-ink-4">
                  {!countUnknown && ' · '}{tr('on this device only', 'chỉ trên thiết bị này')}
                  {!user && count > 0 && (
                    <>
                      {' · '}
                      <Button variant="link" size="none" onClick={() => openSignIn({ gate: 'other' })} className="font-semibold text-accent-foreground underline-offset-2">
                        {tr('Sign in to keep them', 'Đăng nhập để giữ lại')}
                      </Button>
                    </>
                  )}
                </span>
              )}
            </>
          }
          actions={synced ? <PriceAlertsButton hasSaves={count > 0} /> : undefined}
        />

        {/* Saved searches (alerts on new matches) — hidden when signed out / none */}
        <SavedSearches />

        {/* A partial load must say so. With the saved set chunked across several requests, one
            failing chunk leaves a shorter grid that is indistinguishable from having unsaved
            things — the one reading a user acts on by re-saving what they already had.
            ⚠️ AN ALERT ROW, NOT THE FAULT BLOCK: the cards that DID load are right below it, so
            this is a caution over content (ui/alert warning, flat), not a page that failed. The
            hand-rolled row it replaces painted `bg-surface`, a colour no token defines — it drew
            nothing (D-STATES / D-TOKENS, 2026-09-29). */}
        {savedError && !loading && !failedEmpty ? (
          <Alert
            tone="warning"
            appearance="flat"
            className="mb-4"
            icon={<AlertTriangle className="h-4 w-4" />}
            action={
              <Button variant="cta" size="sm" onClick={retrySaved}>
                {tr('Try again', 'Thử lại')}
              </Button>
            }
          >
            {tr("Some saved listings couldn't be loaded.", 'Một số tin đã lưu không tải được.')}
          </Alert>
        ) : null}

        {(loading && savedError) || failedEmpty ? (
          // Fetch failed with no cache — an error must NOT read as endless loading. The FAULT coin
          // (neutral disc, destructive ink), never the brand's warm "nothing here yet" one: the
          // product let the reader down here (icon-language §6). `bare`: the flat canon, no box.
          // The empty state's phone box (below): the footer must not rise when the skeletons give way (0.28, 2026-11-05).
          // ⚠️ THE APP'S ERROR PAGE, NOT A BARE LINE (blind judges, UI climb 2026-11-10: the bare block lost to the old, false
          // "No saved listings yet" on warmth and a way forward). What failed, that nothing was lost — a failed read removes
          // nothing — and two ways on, as [lang]/error.tsx: Try again, and the browsing the empty state offers.
          <EmptyState
            tone="bare"
            variant="fault"
            size="lg"
            className="py-8 sm:py-20 max-sm:min-h-[calc(100dvh-8rem)] max-sm:justify-start"
            icon={AlertTriangle}
            title={<span role="alert">{tr("Couldn't load your saved listings.", 'Không tải được tin đã lưu.')}</span>}
            subtitle={tr('Nothing you saved was removed. Try again, or keep browsing meanwhile.', 'Không tin nào bạn đã lưu bị xóa. Hãy thử lại, hoặc xem tiếp các tin khác trong lúc chờ.')}
            action={
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button variant="cta" onClick={retrySaved}>
                  {tr('Try again', 'Thử lại')}
                </Button>
                <Button asChild variant="outline">
                  <Link href={localizedHref('/', variant)}>{tr('Browse listings', 'Khám phá tin đăng')}</Link>
                </Button>
              </div>
            }
          />
        ) : loading ? (
          // Reserve the REAL grid height while loading: one placeholder per saved item
          // (count is known from the saved set — the device's or the account's — which loads before the
          // listings fetch), each matching a card's height — so no layout shift (CLS)
          // when the actual cards swap in.
          // ⚠️ THE FLOOR IS SAVED_SKELETON_COUNT, NOT 2, AND IT IS SHARED WITH
          // saved/loading.tsx. FavoritesContext fills `ids` in an effect, so on a HARD load
          // of this route `count` is 0 for the first client render — the old floor of 2 made
          // that paint two cards directly under the route skeleton's eight, then grow to the
          // real number. Three stages, two jumps, from two hand-typed literals. Reading the
          // same constant means the pre-hydration paint is identical to the route skeleton
          // and only the real count moves anything.
          <div className={LISTING_GRID}>
            {Array.from({ length: count > 0 ? Math.min(count, 24) : SAVED_SKELETON_COUNT }).map((_, i) => (
              <ListingCardSkeleton key={i} />
            ))}
          </div>
        ) : list.length === 0 && savedUnavailable.length === 0 ? (
          // ⚠️ BOTH lists, not the grid alone: with every save sold or expired the grid is empty while the
          // header still counts them, and "No saved listings yet" under "3 saved listings" contradicts
          // itself — they are listed under "No longer available" below instead.
          // The shared mascot-led empty state (tone="bare") — same treatment as the
          // messenger's placeholder, so the two quiet surfaces speak with one voice.
          <EmptyState
            tone="bare"
            size="lg"
            // The phone's stack sits high, but the box still fills the screen: the footer rising into view when the skeleton
            // gave way was a 0.28 layout shift (measured 2026-11-05).
            className="py-8 sm:py-20 max-sm:min-h-[calc(100dvh-8rem)] max-sm:justify-start"
            // The art's empty ground band (a fifth of its box, under the feet) taken back, so the title sits with the drawing
            // (2026-11-06 audit: 48–57px of air read as two things). Sizes unchanged; the phone box keeps its measured min-height.
            media={<Mascot name="saved" className="-mb-6 h-40 w-40 sm:-mb-8 sm:h-52 sm:w-52" />}
            title={tr('No saved listings yet', 'Chưa có tin nào được lưu')}
            // Pointer-neutral ("Tap" is wrong on a desktop); the Vietnamese "Nhấn" already is.
            subtitle={tr(
              'Save a listing with the heart and it will wait for you here.',
              'Nhấn vào biểu tượng trái tim trên tin đăng để lưu lại xem sau.',
            )}
            action={
              <Button asChild variant="cta" size="none">
                <Link href={localizedHref('/', variant)} className="px-5 py-2.5">
                  {tr('Browse listings', 'Khám phá tin đăng')}
                </Link>
              </Button>
            }
          />
        ) : (
          <>
            {list.length > 0 && (
              <div className={LISTING_GRID}>
                {list.map((l, i) => (
                  <div key={l.id} data-sid={l.sellerId} onMouseEnter={() => router.prefetch(`/listings/${l.id}`)} onTouchStart={() => router.prefetch(`/listings/${l.id}`)}>
                    <ListingCard listing={l} onOpen={() => router.push(`/listings/${l.id}`)} onLocate={() => router.push(localizedHref(`/?focus=${l.id}`, variant))} priority={i < 4} />
                  </div>
                ))}
              </div>
            )}
            {/* Saves whose listing sold or expired: kept, apart from the grid (saved-unavailable.tsx). */}
            <SavedUnavailableSection items={savedUnavailable} />
          </>
        )}
      </main>
      {/* Compact, as on every tool page (2026-11-07 audit: the full footer outweighed this short page four rounds running).
          /saved is noindex, nofollow (next.config.ts), so its link columns carried no crawl weight; the legal block, language,
          currency, legal links and Help center stay. loading.tsx draws the same footer, so the skeleton swap keeps its height. */}
      <Footer compact />
    </div>
  )
}
