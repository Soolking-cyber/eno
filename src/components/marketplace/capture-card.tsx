'use client'

import { Tag, MessageCircle, Bell, Heart } from '@/components/ui/icons'
import { preloadSignIn, useAuth } from '@/context/auth-context'
import { cn } from '@/lib/utils'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { POSTING_IS_FREE } from '@/lib/site-identity'

/**
 * In-grid signup capture (5a #7) — one ROW slotted into the guest feed after its first page.
 * Value-first copy, one tap to the sign-in dialog (Google/phone/email all live there). Renders
 * nothing for signed-in users; the grid simply closes up.
 *
 * ⛔ A FULL-WIDTH ROW, NOT A CELL (E-ORPHAN, 2026-09-29). As one grid cell it made page one 13 cells,
 * so every breakpoint ended on an orphan row, and as a tinted `h-full` box with a bottom-pinned CTA it
 * stretched to the tallest card beside it — a dead band of fill on the one-canvas feed. It now spans
 * the grid (`col-span-full`) under a hairline (flat canon §3b: lines, not boxes), text left and the
 * CTA right from `sm`, stacked on a phone. Its bottom hairline is drawn only when rows follow it
 * (`not-last:`): as the grid's last child the feed footer's own `border-t` ("Browse everything",
 * "Load more", the end line) is the next line, and two parallel hairlines 24px apart read as noise.
 * The explorer places it after the FIRST_PAGE_SIZE-th listing, which keeps every listing row full.
 *
 * ⛔ ONE CTA, AND IT DOES NOT SAY "GOOGLE" (A-GOOGLE, 2026-09-29). It used to offer "Continue with
 * Google" AND "or email · free, 10 seconds" — two controls that both only opened the sign-in popup,
 * the extra-tap anti-pattern the owner removed from the save sheet and the sign-in dialog on
 * 2026-08-28. "Join free" says what the tap does. ⚠️ The card must NOT start Google OAuth itself: the
 * consent line ("18 or older … Terms") lives in the sign-in form, and a one-tap OAuth here would skip
 * it. `onPointerDown` warms the dialog's chunk so the tap opens it at once.
 * ⚠️ "Keep your saved items" went when it was false (saves were device-local for everyone). Since
 * 2026-11-09 an account keeps them on every device — the first-save note says so (save-signup-sheet.tsx);
 * this card does not, as nobody asked for it back. "Post listings for free" is shown only while POSTING_IS_FREE holds —
 * that flag is the one place the day a fee is announced gets decided (src/lib/site-identity.ts).
 * ⛔ A JOB SEEKER IS NOT HUNTING A DEAL (`jobs`, batch 63, 2026-11-11). In the Jobs list the card said "Never miss a deal",
 * "Chat with sellers instantly" and "Price-drop & search alerts", a shop's promise in a list of jobs, most of which are applied
 * for on the employer's own posting (both blind judges named it). There it speaks to a job seeker: what an account gives in
 * Jobs is a saved job on every device and an alert when a saved search gets a new job. Blind A/B with the Salary filter and the
 * job page's quiet salary line: codex 7.09 to 7.30, Opus 7.16 to 7.31.
 */
/**
 * ⛔ `tight` — ONE LINE ON THE RENTALS FEED'S PHONE (owner-approved 2026-11-14, cook r06 rentals-a; listings-explorer.tsx
 * `rentalsWide`). Below `sm` the row is the title and the HOUSE SECONDARY button on one line (white, 1px ink — ui/button
 * `outline`), the three bullets out of the box tree: in a one-column list of homes the brand CTA read as the page's main
 * action, which the feed does not have (it reverses, there, the cta button and the bullet list above). The title takes the
 * h3 role (17/24). The button is rendered twice and a class picks one (`max-sm:hidden` / `sm:hidden`), so each width has ONE
 * in the box tree and the tab order; both open the same sign-in. From `sm` the row is exactly as above.
 */
/**
 * ⛔ `panel` — ONE FIELD PANEL ON THE GOODS GRID'S PHONE (owner-approved 2026-11-15 (build 7), cook r07 goods; listings-explorer.tsx
 * `goodsGrid`). Below `sm` the row is a well of the field grey (`bg-tint`, the canon's "wells that genuinely need to sit apart",
 * 16 radius) with NO hairlines: in a grid of grey photo tiles, two rules across the page read as a section break, a well reads as
 * one more tile. It is still a full-width ROW, never a cell (E-ORPHAN, above).
 * ⛔ ONE CALM ROW (owner-approved 2026-11-15 (build 8), cook r08 goods — it reverses build 7's stacked panel, with its three
 * bullets and its full-width 48px button, and, here as on the rentals feed's `tight` row, the bullet list above): the title (the
 * h3 role, 17/24 — it wraps, never truncates, where a Vietnamese line is long) and "Join free" on ONE line, the bullets out of
 * the box tree. Where the title would get under 96px beside the button (Vietnamese at 320, "Tham gia miễn phí" being 185px) the
 * button takes the next line instead (`flex-wrap`, the title's `min-w-24`) — measured in Open Runde: one row with a two-line title
 * at 360–390 in Vietnamese, one line in English from 320. "Join free" (outlined since lap 2, below) is sized to its words, 44px tall. The panel sits on
 * the page's 12px gutter (`mx-2` inside the grid's 4px bleed — the grid's own padding-back skips it), 12px inside, 16 at its
 * start. The same words, fewer of them. From `sm` the row is exactly as above.
 * ⛔ THE HOUSE SECONDARY BUTTON AT EVERY WIDTH (lap 2, 25 Dec 2026): the ad's blue "Remove ads" pill stands right under this row since
 * December, and two solid blue buttons in a row competed with each other and with the listings.
 */
export function CaptureCard({ jobs = false, tight = false, panel = false }: { jobs?: boolean; tight?: boolean; panel?: boolean }) {
  const { user, loading, openSignIn } = useAuth()
  const { tr } = useLanguage()
  // ⛔ IN THE FIRST PAINT FOR A VISITOR WITH NO SESSION (html.no-session, set before the first paint: speed audit, 2026-11-03). It used to arrive when auth settled, 93-163 px
  // inside the grid, throwing "Browse everything" and the shelves down under a reader put back there by a reload (0.05). While auth is still loading a visitor with a
  // session cookie sees nothing, so a signed-in reader never meets it.
  if (user) return null
  // The bullets' glyphs, in the accent (off a phone only under `tight` and `panel`, where the bullets leave the row).
  const glyph = 'h-3.5 w-3.5 shrink-0 text-accent-foreground'
  return (
    <div data-capture-tight={tight || undefined} data-capture-panel={panel || undefined} className={cn('col-span-full flex-col gap-3 border-t border-border py-4 not-last:border-b sm:flex-row sm:items-center sm:gap-6', tight && 'max-sm:flex-row max-sm:items-center', panel && 'max-sm:mx-2 max-sm:flex-row max-sm:flex-wrap max-sm:items-center max-sm:rounded-2xl max-sm:border-0 max-sm:not-last:border-b-0 max-sm:bg-tint max-sm:py-3 max-sm:pl-4 max-sm:pr-3', loading ? 'hidden no-session:flex' : 'flex')}>
      <div className={cn('min-w-0', (tight || panel) && 'max-sm:flex-1', panel && 'max-sm:min-w-24')}>
        <p className={cn('text-base font-extrabold leading-snug text-foreground', (tight || panel) && 'max-sm:text-t-h3')}>{jobs ? tr('Get new jobs first.', 'Nhận việc làm mới sớm nhất.') : tr('Never miss a deal.', 'Đừng bỏ lỡ món hời.')}</p>
        <ul className={cn('mt-1 flex flex-wrap gap-x-4 gap-y-1 text-xs text-body', (tight || panel) && 'max-sm:hidden')}>
          {POSTING_IS_FREE && (
            <li className="flex items-center gap-1.5"><Tag className={glyph} aria-hidden /> {jobs ? tr('Post a job for free', 'Đăng tin tuyển dụng miễn phí') : tr('Post listings for free', 'Đăng tin miễn phí')}</li>
          )}
          {jobs
            ? <li className="flex items-center gap-1.5"><Heart className={glyph} aria-hidden /> {tr('Save jobs to apply later', 'Lưu việc để ứng tuyển sau')}</li>
            : <li className="flex items-center gap-1.5"><MessageCircle className={glyph} aria-hidden /> {tr('Chat with sellers instantly', 'Nhắn tin ngay với người bán')}</li>}
          <li className="flex items-center gap-1.5"><Bell className={glyph} aria-hidden /> {jobs ? tr('Alerts for new jobs', 'Thông báo khi có việc mới') : tr('Price-drop & search alerts', 'Báo giá giảm & tin mới')}</li>
        </ul>
      </div>
      {/* Full width and 44px on a phone (a thumb target on its own line); content width from `sm`,
          pushed to the row's right edge. `whitespace-nowrap`: "Join free" / "Tham gia miễn phí" is one
          line at every width — the old two-column cell wrapped its label inside a 147px pill.
          In the goods panel (`panel`) the button role (16/20 bold; the primitive's 12 radius), sized to its words at 44px on the
          title's line (build 8; full width at 48 in build 7). */}
      <Button
        type="button"
        variant="outline"
        size="none"
        onPointerDown={preloadSignIn}
        onClick={() => openSignIn()}
        className={cn('min-h-11 w-full shrink-0 whitespace-nowrap px-5 py-2.5 text-center active:scale-[0.96] sm:ml-auto sm:w-auto cursor-pointer', tight && 'max-sm:hidden', panel && 'max-sm:w-auto max-sm:text-base/5')}
      >
        {tr('Join free', 'Tham gia miễn phí')}
      </Button>
      {/* `tight`'s phone button: the house secondary (outline), content width, 44px, after the title on its line. */}
      {tight && (
        <Button
          type="button"
          variant="outline"
          size="none"
          onPointerDown={preloadSignIn}
          onClick={() => openSignIn()}
          className="min-h-11 shrink-0 whitespace-nowrap px-5 text-center text-base active:scale-[0.96] sm:hidden cursor-pointer"
        >
          {tr('Join free', 'Tham gia miễn phí')}
        </Button>
      )}
    </div>
  )
}
