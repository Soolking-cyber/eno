'use client'

import { useEffect, useState } from 'react'
import { localizeLineHead, localizeSystemLine } from '@/lib/chat-lines'
import Link from 'next/link'
import { Bell, MessageSquare, Tag, Clock, Search, Sparkles, Scale, TrendingDown, ShieldCheck, Handshake, GraduationCap } from "@/components/ui/icons"
import { STROKE_NAV } from '@/lib/icon-tokens'
import { useNotifications } from '@/context/notifications-context'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { CloseButton } from '@/components/ui/close-button'
import { Popover, PopoverContent, PopoverHeader, PopoverTrigger, useInPopoverSheet } from '@/components/ui/popover'
import { Tooltip } from '@/components/ui/tooltip'
import { useAuth } from '@/context/auth-context'
import { useLanguage, Tr } from '@/context/language-context'
import { timeAgo } from '@/lib/types'
import { hrefHere } from '@/lib/lang-pinned'
import { cn } from '@/lib/utils'
import { notificationTextAsWritten } from '@/lib/notification-text'
import { handleExternalClick } from '@/lib/native-browser'
import { localizeOfferLine, offerLineKind } from '@/lib/offer-lines'
import { moneyLocale } from '@/lib/vnd'

/** Notification bell for the header (desktop + mobile). Badge shows unread count.
 *  Unread float to the top and stay highlighted; each row is marked read when
 *  opened (or all at once via "Mark all read"). Each row deep-links to the thread/listing.
 *
 *  Base UI Popover (ui/popover) owns the floating layer: it gives the trigger
 *  aria-expanded/haspopup/controls, Escape-to-close, focus move-in + return, portaling
 *  (so the panel escapes the sticky header's stacking context), outside-dismiss, and the
 *  exit animation — all of which the old hand-rolled useState + document-mousedown panel
 *  lacked.
 *
 *  ⛔ ON A PHONE IT IS A BOTTOM SHEET (`mobileSheet`, owner 2026-10-18: "also mobile all dropdowns should
 *  be bottom up card style like the filter card"): the filter card titled "Notifications", with Mark all
 *  read / Clear all beside the title and the list filling the body. The panel's own header row is a
 *  `PopoverHeader`, which the sheet drops (it draws its own). */
/**
 * A row's body. A line eno wrote (an offer answer, a missed call, a teacher alert — src/lib/chat-phrases.ts) shows the
 * reader's own half, never both and never a machine's (owner 2026-11-25: "each person in their languages"); anything
 * else keeps the as-written / <Tr> rule below.
 */
function bellBody(type: string, url: string | null | undefined, body: string, lang: string): React.ReactNode {
  // The amount is regrouped on the stored line first (localizeOfferLine reads its bilingual opening), then halved. An
  // offer row is shown as written (never translated), so its head alone is swapped and the offerer's note kept.
  const own = type === 'offer' ? localizeLineHead(localizeOfferLine(body, moneyLocale(lang)), lang) : localizeSystemLine(body, lang)
  if (own !== null) return own
  return notificationTextAsWritten(type, url, 'body') ? (type === 'offer' ? localizeOfferLine(body, moneyLocale(lang)) : body) : <Tr text={body} />
}

export function NotificationBell({ quiet = false }: {
  /**
   * The home route's phone header (owner-approved 2026-11-15 (build 8), cook r08 home — header.tsx `homeRoute`): below `sm`
   * the glyph steps back to the muted ink (6.48:1 on white) at 22px. Every other route keeps r05's 24px ink bell
   * (owner-approved 2026-11-14); round 13 (2026-11-17) left both as they were. An unread bell keeps its brand fill — that is
   * the user's own state, not chrome.
   */
  quiet?: boolean
} = {}) {
  const { user, openSignIn } = useAuth()
  const { items, unread, markRead, markAllRead, remove, clearAll } = useNotifications()
  const { tr, lang } = useLanguage()
  // An 'offer' row is a new offer OR the answer to one (actOnOffer writes the same type, with its stored line as the
  // body — the seller's 'offer' rows feed sale-loop's thread list, so no new type). Headline it by what it is: an
  // accepted offer read "New offer" over "✅ Đã chấp nhận · Offer accepted".
  const offerHeadline = (body: string | null | undefined) => {
    const k = offerLineKind(body)
    return k === 'accepted' ? tr('Offer accepted', 'Đã chấp nhận trả giá') : k === 'declined' ? tr('Offer declined', 'Đã từ chối trả giá') : tr('New offer', 'Đề nghị mới')
  }
  const [open, setOpen] = useState(false)
  const [confirmClear, setConfirmClear] = useState(false) // 2-tap guard on "Clear all"

  // Unread float to the top (newest first), read sink below — like an inbox. Opening
  // the panel does NOT mark everything read (so the distinction survives); each item
  // is marked read when opened, or all at once via "Mark all read".
  const sorted = [...items].sort((a, b) => {
    if (a.read !== b.read) return a.read ? 1 : -1
    return new Date(b.createdAt).getTime() - new Date(a.createdAt).getTime()
  })

  // Reset the clear-all confirm whenever the panel closes (avoids a stale armed state).
  useEffect(() => { if (!open) setConfirmClear(false) }, [open])

  // The panel's two actions — in its header row on the popover, beside the title on the phone sheet.
  const actions = (unread > 0 || items.length > 0) ? (
    <div className="flex shrink-0 items-center gap-3">
      {unread > 0 && (
        <Button
          variant="bare"
          size="none"
          onClick={() => markAllRead()}
          className="text-xs font-semibold text-ink-4 transition-colors hover:text-accent-foreground cursor-pointer"
        >
          {tr('Mark all read', 'Đánh dấu đã đọc')}
        </Button>
      )}
      {items.length > 0 && (
        <Button
          variant="bare"
          size="none"
          onClick={() => { if (confirmClear) { clearAll(); setConfirmClear(false) } else setConfirmClear(true) }}
          className={cn('text-xs font-semibold transition-colors cursor-pointer', confirmClear ? 'text-destructive' : 'text-ink-4 hover:text-accent-foreground')}
        >
          {confirmClear ? tr('Tap to delete all', 'Nhấn để xóa hết') : tr('Clear all', 'Xóa tất cả')}
        </Button>
      )}
    </div>
  ) : null

  return (
    <Popover
      mobileSheet
      open={open}
      // Auth gate lives here, not on a trigger onClick: when a signed-out visitor presses
      // the bell, Base UI asks to open (next === true) — we send them to sign-in instead and
      // never flip `open`, so the popover stays closed. Signed-in taps toggle normally.
      onOpenChange={(next) => {
        // The note says what the bell is FOR, so the card is not a bare "Sign in" (SignInContext.note).
        if (next && !user) { openSignIn({ note: tr('Sign in to get replies, offers and price drops here.', 'Đăng nhập để nhận phản hồi, lời trả giá và thông báo giảm giá tại đây.') }); return }
        setOpen(next)
      }}
    >
      {/* A hover / keyboard-focus hint (ui/tooltip; UI climb 2026-11-09: the header's icon-only controls read as unexplained
          to a first-time visitor). Off while the panel is open — the panel is the answer, and the hint would sit over it. */}
      <Tooltip content={open ? null : tr('Notifications', 'Thông báo')} side="bottom">
      <PopoverTrigger
        render={
          <IconButton
            size="lg"
            aria-label={user && unread > 0 ? tr('Notifications, {n} unread', 'Thông báo, {n} chưa đọc').replace('{n}', String(unread)) : tr('Notifications', 'Thông báo')}
            // active:scale-[0.96] is safe on this popover anchor: Base UI opens on `click` (fires after
            // pointerup, i.e. after :active releases), so floating-ui measures the rect at scale-100
            // and autoUpdate never re-reads on a transform — the panel is never placed off a pressed rect.
            // ⛔ `max-sm:focus-visible:-outline-offset-2!` — THE KEYBOARD RING INSIDE THE BUTTON ON A PHONE (round 13, 2026-11-17).
            // Below `sm` the header's actions row overhangs the bar's 12px gutter so the glyph keeps the mark's edge (header.tsx,
            // the note on that row): this 40px box ends 1–2px from the screen edge, and the app-wide ring (globals.css
            // `button:focus-visible`, 2px at a +2px offset) lost its right side off the screen. At −2px the whole 2px ring is
            // drawn just inside the box's own edge. `!` because that rule is unlayered (and its `[tabindex]` arm, which this
            // Base UI button matches, is (0,6,0)): a layered utility cannot outrank it any other way.
            // ⛔ `max-sm:before:-translate-x-px` ON THE QUIET BELL: its 22px glyph sits 1px further inside the 40px box than the
            // 24px one, so the header overhangs the home route's row 1px more (11px, header.tsx) and the box ends 1px from the
            // screen edge. The centred 44px hit area (`tap-44`, globals.css — unlayered, so it is nudged with `translate`, which
            // composes with its `transform`, never overridden) then ran 1px off the screen and the page scrolled sideways by 1px
            // (measured: scrollWidth 391 at 390). Moved 1px left it ends exactly on the edge and still starts 1px after the ✨'s.
            className={cn('text-foreground transition-[background-color,color,scale] duration-100 hover:bg-accent hover:text-accent-foreground active:scale-[0.96] max-sm:focus-visible:-outline-offset-2!', quiet && 'max-sm:text-muted-foreground max-sm:before:-translate-x-px')}
          >
            {/* 28px from sm up — the Saved/Messages action icons on desktop (one consistent nav scale); 24px ink on a
                phone (owner-approved 2026-11-14), 22px muted when `quiet` — the home route's (build 8, 2026-11-15).
                STROKE_NAV: the bell is h-7 header chrome (§2 — it was the one chrome
                glyph in the header still on lucide's default 2). The solid fill-brand
                when unread is USER-state (§5) — something is yours/waiting. */}
            <Bell className={cn('h-7 w-7 max-sm:h-6 max-sm:w-6', quiet && 'max-sm:size-5.5', user && unread > 0 && 'fill-brand text-brand')} strokeWidth={STROKE_NAV} />
            {user && unread > 0 && (
              // `zoom-in-90`, never a bare `zoom-in`: in tw-animate that is --tw-enter-scale: 0, so the
              // counter grew out of NOTHING on every page load. From 0.9 with a fade, on the snappy
              // spring (a keyframe does not inherit the house default curve).
              <Badge aria-hidden variant="counter" size="count" className="absolute right-1 top-1 animate-in fade-in zoom-in-90 duration-200 ease-spring-snappy">
                {unread > 9 ? '9+' : unread}
              </Badge>
            )}
          </IconButton>
        }
      />
      </Tooltip>

      {/* side=bottom align=end anchors the dropdown under the bell — from `sm` up only: below it the
          content opens in the phone sheet instead (`mobileSheet`), which retired the full-bleed
          `w-[calc(100vw-1rem)]` card this used to fake a sheet with. p-0/gap-0 + overflow-hidden
          restore the edge-to-edge rows and clip them to the rounded corners. In the sheet the rows
          keep their own gutter (`px-0` body) and the sheet's header carries the title + actions. */}
      <PopoverContent
        side="bottom"
        align="end"
        sideOffset={8}
        aria-label={tr('Notifications', 'Thông báo')}
        className="w-80 gap-0 overflow-hidden p-0 shadow-pop ring-0"
        sheetTitle={tr('Notifications', 'Thông báo')}
        sheetMeta={actions}
        sheetBodyClassName="px-0 pt-1"
      >
        <PopoverHeader className="flex-row items-center justify-between gap-3 px-4 py-3">
          <span className="text-sm font-bold text-foreground">{tr('Notifications', 'Thông báo')}</span>
          {actions}
        </PopoverHeader>
        <PanelScroll>
          {items.length === 0 ? (
            // Compact designed empty state (popover-scale) — says what lands here
            // and points somewhere useful, instead of a bare one-liner.
            <div className="px-6 py-10 text-center">
              {/* The chrome coin (§6) at popover scale — same brand-50 disc as ui/empty-state's
                  badge, so "nothing here yet" stays in the blue family instead of a gray void.
                  20px glyph keeps the UI stroke (display-tier 1.5 only thins h-8+ artwork). */}
              <span className="mx-auto flex h-10 w-10 items-center justify-center rounded-full bg-brand-50 text-brand">
                <Bell className="h-5 w-5" />
              </span>
              <p className="mx-auto mt-3 max-w-[15rem] text-sm text-ink-4">
                {tr('Alerts for saved searches, offers and replies land here', 'Thông báo tìm kiếm đã lưu, trả giá và phản hồi sẽ hiện ở đây')}
              </p>
              <Link
                href="/saved"
                onClick={() => setOpen(false)}
                className="mt-3 inline-block text-xs font-semibold text-accent-foreground hover:underline"
              >
                {tr('View saved items', 'Xem tin đã lưu')}
              </Link>
            </div>
          ) : (
            sorted.map((n) => {
              // `hrefHere`: a Vietnamese recipient's saved-search alert is stored as `/vi?…` (the cron runs on
              // eno.vn, A1-LANG); read on eno.forum, which has no `/vi`, it opens the plain `/?…` instead.
              const href = n.url ? hrefHere(n.url) : n.type === 'reminder' ? '/dashboard/availability' : n.conversationId ? `/messages/${n.conversationId}` : n.listingId ? `/listings/${n.listingId}` : '#'
              // 'system' = an official admin→user message, i.e. eno itself speaking — a genuine
              // first-party moment, so it carries the eno seal (icon-language §0b: the signature
              // echo, reserved for first-party trust; every other type keeps its lucide verb).
              // 'verification' (KYC / business outcomes) is eno speaking too — split from 'system' only so its
              // reviewer note is never machine-translated (src/lib/notification-text.ts).
              // 'sale_confirm' = a seller named this person as who bought something (src/lib/core/sale-loop.ts):
              // the handshake, the same glyph the question itself wears in the thread (sale-confirm-prompt.tsx).
              // The teacher rows — a message about the profile, the jobs desk's jobs, the job-messages invite — wear the cap.
              const Icon = n.type === 'system' || n.type === 'verification' ? ShieldCheck : n.type === 'offer' ? Tag : n.type === 'price_drop' ? TrendingDown : n.type === 'reminder' ? Clock : n.type === 'saved_search' ? Search : n.type === 'milestone' ? Sparkles : n.type === 'dispute' ? Scale : n.type === 'sale_confirm' || n.type === 'deal_request' || n.type === 'deal_request_reminder' ? Handshake : n.type === 'teacher_message' || n.type === 'teacher_jobs' || n.type === 'teacher_jobs_invite' || n.type === 'teacher_checkin' || n.type === 'teacher_zalo_seen' || n.type === 'teacher_zalo_invite' ? GraduationCap : MessageSquare
              return (
                // Unread = brand-tinted with a dot; read = plain. Opening a notification marks
                // just it read (so it sinks below on next view).
                //
                // ⚠️ THE LEFT RAIL IS GONE ON PURPOSE (owner, 2026-08-13: "remove this blue line on
                // notif dropdown") — it was a `w-1 bg-accent-foreground` bar down the row's left
                // edge. Unread is still carried twice over, by the row's `bg-accent/60` tint and by
                // the dot beside the title, so removing the third mark costs no signal: a full-bleed
                // saturated bar is simply louder than "you have not read this yet" needs to be, and
                // it fought the tint it sat on. `relative` stays — the row still positions the
                // dismiss control at `pr-10`.
                <div key={n.id} className={cn('group relative transition-colors', n.read ? 'hover:bg-muted' : 'bg-accent/60 hover:bg-accent')}>
                  <Link
                    href={href}
                    // The Trustpilot invite (src/lib/trustpilot-invite.ts) leaves eno: a new tab on the web, the in-app
                    // browser in the iOS/Android shell (handleExternalClick); `noreferrer` sends Trustpilot no eno path.
                    {...(n.type === 'trustpilot_invite' ? { target: '_blank', rel: 'noopener noreferrer' } : {})}
                    onClick={(e) => {
                      markRead(n.id); setOpen(false)
                      if (n.type === 'trustpilot_invite') { handleExternalClick(e); return }
                      // Home-filter deep-links (saved-search alerts → `/?<filters>`) are a
                      // soft nav the in-page explorer can't see when we're already on `/`;
                      // tell it to apply the filters. Harmless on other routes (no listener).
                      // `/vi?…` too: a Vietnamese recipient's alert links the `/vi` home twin (A1-LANG).
                      if (href.startsWith('/?') || href.startsWith('/vi?')) window.dispatchEvent(new CustomEvent('eno:apply-url', { detail: { url: href } }))
                    }}
                    className="flex gap-3 px-4 py-3 pr-10"
                  >
                    <span className={cn('mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full', n.read ? 'bg-muted text-ink-4' : 'bg-accent text-accent-foreground')}>
                      <Icon className="h-4 w-4" />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <span className={cn('flex min-w-0 items-center gap-1.5 truncate text-sm', n.read ? 'font-medium text-body' : 'font-bold text-foreground')}>
                          {!n.read && <span aria-hidden className="h-2 w-2 shrink-0 rounded-full bg-accent-foreground" />}
                          <span className="truncate">{n.type === 'offer' ? offerHeadline(n.body) : n.type === 'price_drop' ? tr('Price drop', 'Giảm giá') : n.type === 'milestone' ? tr('First interested buyer!', 'Người mua đầu tiên quan tâm!') : n.type === 'sale_confirm' ? tr('Did you buy this?', 'Bạn đã mua món này chưa?') : n.type === 'deal_request' ? tr('A buyer asked you to confirm', 'Người mua nhờ bạn xác nhận') : n.type === 'deal_request_reminder' ? tr('A buyer is still waiting for you to confirm', 'Người mua vẫn đang chờ bạn xác nhận') : n.type === 'teacher_message' ? tr('New message about your teacher profile', 'Tin nhắn mới về hồ sơ giáo viên') : n.type === 'teacher_jobs' ? tr('Jobs that match your profile', 'Việc làm phù hợp với bạn') : n.type === 'teacher_jobs_invite' ? tr('Get matching jobs in eno chat', 'Nhận việc làm phù hợp qua tin nhắn eno') : n.type === 'teacher_checkin' ? tr('Your teacher profile: weekly check-in', 'Hồ sơ giáo viên: kiểm tra hằng tuần') : n.type === 'teacher_zalo_seen' ? tr('A school saw your Zalo number', 'Một trường đã xem số Zalo của bạn') : n.type === 'teacher_zalo_invite' ? tr('Zalo for urgent cover', 'Zalo cho dạy thay khẩn') : n.type === 'trustpilot_invite' ? tr('Review eno on Trustpilot?', 'Đánh giá eno trên Trustpilot?') : notificationTextAsWritten(n.type, n.url, 'title') ? n.title : <Tr text={n.title} />}</span>
                        </span>
                        <span className="shrink-0 text-3xs text-ink-4">{timeAgo(n.createdAt, lang)}</span>
                      </div>
                      {/* ⛔ ONLY eno's OWN COPY AND PUBLIC TEXT GO THROUGH <Tr> (an allowlist that fails closed): an offer's
                          body is the offerer's own note and an availability request's names the person asking, so they —
                          and any type not on the list — are shown AS WRITTEN, title and body, on both sites. <Tr> would
                          send them to /api/translate (Microsoft) and the shared Translation cache. src/lib/notification-text.ts. */}
                      {n.body && <p className={cn('text-xs', n.type === 'system' || n.type === 'verification' ? 'line-clamp-3 whitespace-pre-wrap' : 'truncate', n.read ? 'text-muted-foreground' : 'text-body')}>{bellBody(n.type, n.url, n.body, lang)}</p>}
                    </div>
                  </Link>
                  {/* Delete — reveals on hover (desktop); always visible on touch.
                      ⚠️ GATED ON THE POINTER, NOT THE SCREEN WIDTH. It was `opacity-0 … max-sm:opacity-100`,
                      and `group-hover` only ever matches on a hover device — so on an iPad, or a phone
                      in landscape (≥640px, no hover), the ✕ sat invisible over the row's right edge
                      with its 44px hit area live, and a tap there deleted the notification with no
                      undo. Now it hides only where a fine pointer can hover it back; every rule rides
                      the same `hover-pointer:` prefix so keyboard focus still reveals it. And while
                      hidden it is also UNPRESSABLE: a touchscreen laptop counts as a hover device,
                      so a tap there could still land on the invisible ✕. */}
                  <CloseButton
                    size="xs"
                    onClick={(e) => { e.preventDefault(); e.stopPropagation(); remove(n.id) }}
                    label={tr('Delete notification', 'Xóa thông báo')}
                    className="absolute right-2 top-1/2 -translate-y-1/2 transition-opacity hover:bg-accent hover-pointer:pointer-events-none hover-pointer:opacity-0 hover-pointer:group-hover:pointer-events-auto hover-pointer:group-hover:opacity-100 hover-pointer:focus-visible:pointer-events-auto hover-pointer:focus-visible:opacity-100"
                  />
                </div>
              )
            })
          )}
        </PanelScroll>
      </PopoverContent>
    </Popover>
  )
}

/** The list's own scroller on the popover; in the phone sheet the sheet's body scrolls, so it steps aside. */
function PanelScroll({ children }: { children: React.ReactNode }) {
  const inSheet = useInPopoverSheet()
  // data-clarity-mask: Microsoft Clarity hides the notifications — they quote messages and offers (src/lib/clarity.ts). On
  // this wrapper, not on PopoverContent: on a phone the content renders as a sheet, which does not forward extra props.
  return <div data-clarity-mask="true" className={inSheet ? undefined : 'max-h-[60vh] overflow-y-auto scroll-thin'}>{children}</div>
}
