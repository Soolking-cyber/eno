'use client'

import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState, useCallback, type RefObject } from 'react'
import { TeacherThreadStrip, type TeacherVideoFlags } from '@/components/teachers/teacher-thread-strip'
import { BubbleChrome, longPressHandlers, cancelLongPress } from '@/components/marketplace/message-reactions'
import { PRIMARY_REACTION } from '@/lib/reactions'
import Link from 'next/link'
import Image from 'next/image'

import { useParams, useRouter } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { cn } from '@/lib/utils'
import { contactLinksFor, extractPhoneNumber } from '@/lib/phone'
import { useLanguage } from '@/context/language-context'
import { intlLocale } from '@/lib/i18n/langs'
import { useChat } from '@/context/chat-context'
import { useNotifications } from '@/context/notifications-context'
import { SignInPrompt } from '@/components/marketplace/account-actions'
import { ChevronLeft, Phone, Loader2, Tag, RotateCcw, Sparkles, UserRound, AlertTriangle, Languages, ChevronDown, Check, X, Undo2, ArrowDown } from '@/components/ui/icons'
import { STROKE_NAV } from '@/lib/icon-tokens'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { returnFocusTo } from '@/lib/return-focus'
import { ChatSendButton, MessageBubble } from '@/components/marketplace/chat-parts'
import { routeSend } from '@/lib/chat-send-route'
import { ChatCardMetaProvider } from '@/components/marketplace/chat-card-shell'
import { toast } from 'sonner'
import { refusalToast } from '@/lib/refusal-toast'
import { ACCOUNT_CHANGED, actingAccountHeaders } from '@/lib/api/acting-account'
import { haptic } from '@/lib/haptics'
import { localizeOfferLine } from '@/lib/offer-lines'
import { SERVICE_DEAL, isDealLineKind, localizeDealLine, type DealKind } from '@/lib/service-deal'
import { buyPath } from '@/lib/shop-buy-link'
import { isPartnerBuyMessage, localizePartnerWelcome } from '@/lib/partner-welcome-line'
import { localizeChatText, localizeSystemLine } from '@/lib/chat-phrases'
import { containsPhoneNumber } from '@/lib/phone'
import { PartnerPhoneChip } from '@/components/marketplace/partner-phone-chip'
import { PartnerBuyButton } from '@/components/marketplace/partner-buy-button'
import { formatMoneyFull, groupVnd, moneyLocale } from '@/lib/vnd'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { Skeleton } from '@/components/ui/skeleton'
import { IconButton } from '@/components/ui/icon-button'
import { Input } from '@/components/ui/input'
import { EnoSlider } from '@/components/ui/slider'
import { ReportButton } from '@/components/marketplace/report-button'
import { BlockUserButton } from '@/components/marketplace/block-user-button'
import { GoplusRoomLink } from '@/components/marketplace/goplus-room-link'
import { CallButtons } from '@/components/calls/call-buttons'
import { AllowCallsChip } from '@/components/calls/allow-calls-chip'
import { ClosedThreadBanner } from '@/components/marketplace/closed-thread-banner'
import { OBJECTIONABLE_CONTENT, composerFreeForRefused, objectionableCopy } from '@/lib/ugc-copy'
import { teacherAwaitingReplyMessage } from '@/lib/teachers/dm-limit-copy'
import { openerVoice } from '@/lib/teachers/first-message'
import { TrustMeta } from '@/components/marketplace/trust-meta'
import { QuickReplyChips, MarkSoldPrompt, chipContext, JobsDeskReplyChips, jobsDeskChipsShown } from '@/components/marketplace/quick-reply-chips'
import { isStopReply } from '@/lib/teachers/job-dms/replies'
import { enoMessageLinks, jobsDeskLinks } from '@/lib/chat-links'
import { MarkSoldFlow, soldSheetApplies, type MarkSoldRequest } from '@/components/marketplace/mark-sold-flow'
import { ReviewPrompt } from '@/components/marketplace/review-prompt'
import { DealRequestPrompt } from '@/components/marketplace/deal-request-prompt'
import { SaleQuestions, type SaleQuestionsState } from '@/components/marketplace/sale-questions'
import { ChatComposer, type ChatComposerHandle } from '@/components/marketplace/chat-composer'
import { useSafeBack } from '@/lib/safe-back'
import { FirstContactNote, OfferAcceptedNote, OfferPartiesNote, OffPlatformWarning, PaymentLureWarning, findOffPlatformMessageId, findPaymentLureMessageId, paymentLureKind } from '@/components/marketplace/chat-safety-note'
import { Price } from '@/components/marketplace/price'
import { isListingImageUrl, isMockImageUrl } from '@/lib/listing-image'
import { TEACHER_LISTING_TYPE } from '@/lib/teachers/constants'
import { seenReceipt } from '@/lib/chat-seen'
import { THREAD_HEADER_CLASS, threadStripGates } from '@/lib/thread-chrome'
import { standingDeal } from '@/lib/thread-deal'
import { IS_SERVICES } from '@/lib/edition'
import { ThreadStripSkeleton } from '@/components/marketplace/thread-strip-skeleton'
import {
  VisaCheckoutCard, VisaPickerCard, VisaResendChip, VisaResultCard, VisaStepCard, VisaThreadStrip,
  parseVisaCheckoutMeta, parseVisaPickerMeta, parseVisaResultMeta, parseVisaStepMeta, parseVisaThreadInfo,
  prepareVisaImage, useVisaCase, visaCardFallbackCopy, visaDocToastCopy, visaErrorCopy, visaTypeWords,
  EDITABLE_VISA_STATUSES,
  type VisaQuoteWire,
} from '@/components/marketplace/visa-cards'
import { TripAssistChips, TripQuoteCard, TripRequestCard, TripStatusCard, TripWizardCard, TripWizardLauncher } from '@/components/marketplace/trip-cards'
import { useTripAiConsentCopy } from '@/components/marketplace/trip-ai-consent'
import { aiConsentNeeded, askAiConsent, askAiConsentAnswer } from '@/lib/ai-consent'
import { useVisaPhotoCheckAiCopy } from '@/components/marketplace/visa-ai-consent'
import { useAiConsent } from '@/hooks/use-ai-consent'
import { AvailabilityRequestCard, parseAvailabilityRequestMeta } from '@/components/marketplace/availability-request-card'
import { Avatar } from '@/components/ui/avatar'
import { Checkbox } from '@/components/ui/checkbox'
import { LANGUAGES } from '@/lib/i18n/langs'
import { useChatTranslation } from '@/hooks/use-chat-translation'
import { ChatTranslationNotice } from '@/components/marketplace/chat-translation-notice'
// ⚠️ The ALIASED specifier: on eno.vn this is the stub and the e-Visa sentence never ships.
import { VisaInAppNote } from '@/components/marketplace/visa-start'
import { useIosHideVisa } from '@/hooks/use-ios-hide-visa'
import { iosHideVisaClient } from '@/lib/ios-hide-visa'
import { fmtTime, dayKey } from '@/lib/dates'
import { scrollBehavior } from '@/lib/reduced-motion'
import { useUndoWindow } from '@/hooks/use-undo-window'
import { OfferAnswerButtons } from '@/components/marketplace/offer-answer-buttons'
import { answeredOnServer, choiceFor, offerActFailedCopy, offerChoicesFor, overlayOfferChoices, type OfferAction } from '@/lib/offer-choices'
import { isComposingEnter } from '@/lib/ime-enter'

/** The send route's own cap (api/conversations/[id]/messages MAX_LEN; a first message is cut at 2,000 in api/conversations
 * too): checked here first, so a longer text is never silently cut. */
const MESSAGE_MAX_CHARS = 2000

// `meta` is the structured payload of a CARD message (visa_step / visa_checkout) — the
// thread GET parses and re-validates it server-side (parseMessageMeta), so an unreadable
// blob arrives as null and renders as an inert bubble. Typed `unknown` here on purpose: the
// card renderers own the shape and parse it themselves.
type Tr = (en: string, vi: string) => string

// ── ENO CONCIERGE, IN THE COMPOSER ──────────────────────────────────────────────────
//
// "so there is 2 chips human request Eno AI concierge" (owner). Two chips, side by side,
// mounted by the COMPOSER — the one part of a chat that is always on screen — so neither
// is something you have to scroll up to find.
//
// ⚠️ THE CONCIERGE CHIP ONLY EXISTS IN 'ai' MODE. "ife person requested ai doesnt answer":
// once a person has been asked for (or an admin has taken the thread over) the chip is not
// rendered at all and the server refuses the route with its own code. Two locks, one door —
// the UI rule alone would not be a rule.
function conciergeErrorCopy(code: string | undefined, tr: Tr): string {
  switch (code) {
    case 'human_help_pending':
      return tr('A person has been asked for — Eno concierge stays quiet until they reply.', 'Đã yêu cầu nhân viên — Eno concierge sẽ im lặng cho đến khi họ trả lời.')
    case 'admin_takeover':
      return tr('An eno specialist is in this chat — Eno concierge stays quiet.', 'Chuyên viên eno đang trong cuộc trò chuyện — Eno concierge sẽ im lặng.')
    case 'concierge_unavailable':
      // ⚠️ HONEST, NEVER A GUESS. The server refuses rather than inventing visa guidance, so
      // this sentence has to point at the other chip instead of pretending to answer.
      return tr('Eno concierge cannot answer right now. Tap “Request a person” and someone will reply here.', 'Eno concierge hiện chưa trả lời được. Hãy chạm “Yêu cầu nhân viên” để có người trả lời tại đây.')
    case 'question_required':
      return tr('Type your question first.', 'Hãy nhập câu hỏi trước.')
    default:
      return visaErrorCopy(code, tr)
  }
}

/**
 * The two chips. Rendered only for the APPLICANT and only while the thread is still the
 * assistant's ('ai') — the desk drives its own side, and the other two modes render the
 * existing VisaThreadStrip banner instead.
 */
// ⚠️ EVERY CHIP BUTTON HERE CARRIES `relative`, AND IT IS LOAD-BEARING, NOT COSMETIC.
// `tap-44` grows an absolutely-positioned ::before hit-target sized 100% of its containing
// block (globals.css). Without `relative` on the button, that block is the nearest POSITIONED
// ancestor — and inside a thread `html.chat-locked` makes <body> position:relative, so the
// invisible target blew up to the whole viewport and swallowed every tap and swipe: the chips
// went dead and the message list would not scroll. The compact `display:contents` row made it
// worse by removing the wrapper boxes, so nothing stopped the ::before escaping to body.
// Diagnosed by an external review (GPT-5.6, 2026-07-23) after the symptom was "chips unclickable
// + broken scroll whenever the visa form card was on screen". Do not drop `relative`.
function VisaAssistChips({
  armed, thinking, busy, error, onToggleConcierge, onAskHuman, humanRequested, compact, className,
}: {
  armed: boolean
  thinking: boolean
  busy: boolean
  error: string | null
  onToggleConcierge: () => void
  /** Ask for a person, or switch the assistant back on — the caller passes the direction. */
  onAskHuman: (mode?: 'human' | 'ai') => void | Promise<void>
  /** A person has been asked for: the toggle shows the human side live, not an empty menu. */
  humanRequested: boolean
  /** Buttons only — the caller owns the row and the single explanatory line under it. */
  compact?: boolean
  className?: string
}) {
  const { tr } = useLanguage()
  return (
    <div className={compact ? 'contents' : `flex flex-col gap-1 ${className ?? ''}`}>
      {/* ONE control (owner 2026-07-24: "eno concierge and request a person similar, tap once,
          choose ai or human") — a single Help chip whose menu opens UPWARD (it sits just above the
          composer) to arm the AI concierge or ask a person, instead of two wrapping chips eating a
          phone's vertical space. The trigger reflects the ARMED state so the AI-is-listening cue is
          never lost; the helper line below still carries the armed/thinking sentence. */}
      <div className={compact ? 'contents' : 'flex flex-wrap items-center gap-2'}>
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="soft"
                size="none"
                type="button"
                aria-label={tr('Get help with this application', 'Nhận trợ giúp cho hồ sơ này')}
                className={cn(
                  'relative tap-44 shrink-0 items-center gap-1.5 rounded-full border px-3 py-1.5 text-2xs font-bold',
                  humanRequested ? 'border-warning/50 bg-warning/15 text-warning'
                    : armed ? 'border-brand bg-primary/10 text-accent-foreground'
                    : 'border-line-strong text-foreground',
                )}
              >
                {thinking
                  ? <Loader2 className="size-3.5 shrink-0 animate-spin" aria-hidden />
                  : humanRequested
                    ? <UserRound className="size-3.5 shrink-0" aria-hidden />
                    // Armed = location-active duotone (icon-language §5): same line, plus the
                    // brand-100 wash on the star's one closed region — never a solid fill.
                    : <Sparkles className={cn('size-3.5 shrink-0', armed && '[&>path:first-of-type]:fill-brand-100')} aria-hidden />}
                {humanRequested ? tr('A person', 'Nhân viên') : armed ? tr('Eno concierge', 'Eno concierge') : tr('Get help', 'Trợ giúp')}
                <ChevronDown className="size-3 shrink-0 opacity-60" aria-hidden />
              </Button>
            }
          />
          {/* ⚠️ BOTH OPTIONS, ALWAYS, EACH WITH ITS OWN COLOUR (owner, 2026-07-30). Asking for a
              person used to unmount this whole control — conciergeAvailable went false and a banner
              replaced it — so the assistant "disappeared" with no way back. It is now a two-state
              toggle; the live side is tinted and ticked. `admin` mode is the exception and still
              renders the banner instead: an operator's takeover is not the applicant's to undo. */}
          <DropdownMenuContent side="top" align="start" sideOffset={6} className="min-w-60">
            {/* "name is Eno concierge" (owner) — same string in both languages, not translated. */}
            <DropdownMenuItem
              disabled={thinking}
              // In human mode this switches the assistant back ON (a server round trip); arming the
              // composer against a gate the server has not moved yet would just earn a refusal.
              onClick={() => (humanRequested ? void onAskHuman('ai') : onToggleConcierge())}
              className={cn('rounded-lg', !humanRequested && 'bg-primary/10 text-accent-foreground')}
            >
              <Sparkles /> {tr('Eno concierge', 'Eno concierge')}
              {!humanRequested && armed && <Check className="ml-auto size-4" aria-label={tr('on', 'đang bật')} />}
            </DropdownMenuItem>
            <DropdownMenuItem
              disabled={busy}
              onClick={() => void onAskHuman('human')}
              className={cn('rounded-lg', humanRequested && 'bg-warning/15 text-warning')}
            >
              <UserRound /> {tr('A person', 'Nhân viên')}
              {humanRequested && <Check className="ml-auto size-4" aria-label={tr('on', 'đang bật')} />}
            </DropdownMenuItem>
            {/* State-dependent on purpose: a single fixed line would be wrong in one of the two modes. */}
            <p className="mt-1 max-w-60 border-t border-border px-2 pb-1 pt-2 text-2xs leading-relaxed text-ink-4">
              {humanRequested
                ? tr('A person is answering. Eno concierge stays quiet so it never replies over them — tap it to switch back.',
                     'Nhân viên đang trả lời. Eno concierge tạm im để không trả lời chồng lên — chạm để chuyển lại.')
                : tr('Eno concierge is an AI and can be wrong about your application. Ask for a person any time.',
                     'Eno concierge là AI và có thể trả lời sai về hồ sơ của bạn. Bạn có thể yêu cầu nhân viên bất cứ lúc nào.')}
            </p>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {/* ONE line for the whole row. The idle sentence used to explain what the two buttons
          already say ("Eno concierge is an AI assistant… A person can take over any time"), so
          in compact mode it is dropped entirely — the ACTIVE states still speak, because
          "armed" and "thinking" are states a label cannot show. basis-full keeps it on its own
          line inside the caller's flex row. */}
      {(!compact || thinking || armed) && (
        <p className={cn('text-2xs leading-relaxed text-ink-4', compact && 'basis-full order-last')}>
          {thinking
            ? tr('Eno concierge is reading your application…', 'Eno concierge đang xem hồ sơ của bạn…')
            : armed
              ? tr('Ask below and Eno concierge answers here in the chat.', 'Hãy hỏi bên dưới, Eno concierge sẽ trả lời ngay trong cuộc trò chuyện.')
              : tr('Eno concierge is an AI assistant for this application. A person can take over any time.', 'Eno concierge là trợ lý AI cho hồ sơ này. Nhân viên có thể tiếp nhận bất cứ lúc nào.')}
        </p>
      )}
      {/* role="status" so a screen reader hears the refusal — the chips do not move. */}
      {error && (
        <p role="status" className={cn('flex items-start gap-1.5 text-2xs leading-relaxed text-warning', compact && 'basis-full order-last')}>
          <AlertTriangle className="mt-px h-3.5 w-3.5 shrink-0" aria-hidden />
          {conciergeErrorCopy(error, tr)}
        </p>
      )}
    </div>
  )
}

/**
 * Read one string field out of a trip card's `meta`, which arrives here as `unknown`.
 *
 * Narrowing by VALUE rather than by key: `'requestId' in meta` is rejected for an unknown operand
 * and would still admit a non-string. The server has already re-validated this blob through
 * parseMessageMeta, so this is the last mile — enough to hand a typed prop to the card, and it
 * degrades to the "could not be shown" bubble instead of rendering a card with undefined in it.
 */
/**
 * The message kinds that render as a STRUCTURED CARD rather than a text bubble.
 *
 * ⚠️ IT DECIDES ONE THING: whether the timestamp goes inside the bubble or under the card. It is
 * deliberately NOT the gate for anything else — the reply/copy/delete gates each ask their own
 * question (is there a body? is it mine? is it text?), because a card kind this build cannot read
 * still falls back to a bubble and the answers diverge there.
 * ⚠️ 'trip_help' IS ABSENT ON PURPOSE: it is a state marker with a plain body and renders as an
 * ordinary bubble.
 */
const CARD_KINDS = new Set([
  'offer',
  'visa_step', 'visa_checkout', 'visa_result', 'visa_picker',
  'trip_step', 'trip_quote', 'trip_status', 'trip_request',
  'availability_request',
])

function tripStepNumber(meta: unknown): number | null {
  if (!meta || typeof meta !== 'object') return null
  const value = (meta as Record<string, unknown>).step
  return typeof value === 'number' ? value : null
}

function tripField(meta: unknown, key: 'requestId' | 'status' | 'state' | 'itineraryId'): string | null {
  if (!meta || typeof meta !== 'object') return null
  const value = (meta as Record<string, unknown>)[key]
  return typeof value === 'string' && value ? value : null
}

type Msg ={ id: string; mine: boolean; body: string; createdAt: string; pending?: boolean; failed?: boolean; kind?: string; offerAmount?: number | null; offerStatus?: string | null; meta?: unknown
  // Optional because the localStorage thread cache predates reactions: a thread written by an
  // older build has no such field, and the picker must render against it rather than crash.
  reactions?: { emoji: string; count: number; mine: boolean }[]
  /**
   * Recalled by its sender. The server has already redacted `body` to '' (serializeMessage) —
   * this flag exists so the bubble can say WHY it is empty instead of rendering a blank one.
   * ⚠️ Optional for the same cache reason as `reactions`.
   */
  deleted?: boolean
  /** The message this one replies to. `body` is '' when that message was itself recalled. */
  replyTo?: { id: string; body: string; mine: boolean; deleted: boolean } | null
  /**
   * Written by the jobs desk's operator (the thread GET sets it on a jobs-desk thread only): its links are drawn as links
   * and its newest message carries the teacher's two replies. Optional — a cached thread, a realtime append and my own
   * sends lack it, and absent is plain text, as every message was before.
   */
  fromDesk?: boolean
  /** Written by eno itself — a desk's operator or support (the thread GET): every https link in it is drawn as a link. */
  fromEno?: boolean }

/**
 * What the composer holds while a reply is armed — and what a retry re-attaches.
 *
 * ⚠️ IT IS NOT `Msg['replyTo']`. That type carries `deleted`, which is a fact about the message
 * being quoted at RENDER time; an armed quote has no such state (a quote whose target is recalled
 * mid-compose is refused by the server, not shown as a tombstone in the composer). Reusing the
 * render type here would have forced a meaningless `deleted: false` at every construction site.
 */
type ReplyTarget = { id: string; body: string; mine: boolean }
/** How long a first read may take before the thread says so (readTrouble). */
const THREAD_PATIENCE_MS = 10_000
/** The most any one read may hang. Past it the request is dropped, so a dead connection cannot pile up a request
 *  every 15s for ever; well past any thread that will ever load. */
const THREAD_READ_CEILING_MS = 120_000
/**
 * One thread read, bounded by THREAD_READ_CEILING_MS — the answer and its body (null unless 2xx and JSON), or null
 * when the network or the ceiling ended it. An AbortController and a timer rather than AbortSignal.timeout (Safari
 * 16+), and the timer is let go the moment the read settles: a 15s poll must not leave a two-minute timer behind
 * for every read it made (review).
 */
async function readBounded(url: string): Promise<{ res: Response; data: unknown } | null> {
  const ceiling = typeof AbortController !== 'undefined' ? new AbortController() : null
  const timer = ceiling ? setTimeout(() => ceiling.abort(), THREAD_READ_CEILING_MS) : null
  try {
    const res = await fetch(url, ceiling ? { signal: ceiling.signal } : undefined)
    return { res, data: res.ok ? await res.json().catch(() => null) : null }
  } catch {
    return null
  } finally {
    if (timer) clearTimeout(timer)
  }
}

type Thread = {
  id: string
  me: string // current user's profile id — to tell my messages from incoming
  /**
   * What this thread is ABOUT, from the server's `threadKind` — 'visa' | 'itinerary' | 'listing'.
   * Optional because a cached thread written by an older build has none; treat absent as 'listing'
   * (the fallback threadKind itself fails closed to), never as a desk thread.
   */
  kind?: 'visa' | 'itinerary' | 'listing' | null
  /**
   * The "eno team" desk this listing-less thread is with — 'rental' (the availability check) or 'jobs' (teacher job DMs,
   * "Alex · eno.vn"). Present only on a desk thread; absent on every other one and on a cached thread from an older build.
   */
  desk?: 'rental' | 'jobs' | null
  /** The TEACHER's side of a jobs-desk thread only: their job-messages switch is on — the two quick replies need it. */
  jobMessagesOn?: boolean
  /** App Store gate `ios-hide-visa`: a partner's e-Visa product thread — sent only to the iOS app with the gate on. */
  eVisaProduct?: boolean
  iAmSeller?: boolean // true = I'm the listing's seller → hide "request contact" (I'm the contact)
  // Seller.officialPartner — a partner shares no number by agreement, so the contact strip is not
  // offered at all. ⚠️ OPTIONAL, and that is load-bearing, exactly as it is for iAmSeller above:
  // three writers seed a Thread that is NOT the server payload (the pending-compose stub in
  // messages/pending/page.tsx, the localStorage restore and prefetch in chat-context.tsx), and a
  // payload written by an older build has no such field. Undefined → falsy → the strip shows for a
  // beat until load() lands, which is the pre-change UI and is refused by the server anyway.
  // Do NOT "fix" that by defaulting to hidden: it would hide every ordinary seller's contact strip
  // on a cold open.
  sellerIsPartner?: boolean
  /** The customer's own verified number, present only on a thread with a partner welcome (api/conversations/[id]). */
  myPhone?: string | null
  /** The listing's "Buy now" link (src/lib/partner-buy.ts): an eno-run partner's live listing only, both sides of the thread. */
  buyUrl?: string | null
  hasReviewed?: boolean // buyer side: this conversation already produced a review → no prompt
  mayReviewSale?: boolean // buyer side: the seller named ME as the buyer and I never said "No" (the server's mayReviewDeal)
  mayReviewOffer?: boolean // buyer side: an accepted offer here would count (not taken down; I never said "No")
  /** A (2026-12-08): the buyer may rate the seller from this chat alone ("Chatted with this seller"). Sent on the one-time
   *  open only (`?opened=1`); a poll omits it and fetchThread keeps the open's answer. */
  mayReviewChat?: boolean
  /**
   * THE SERVICE-DEAL LOOP (src/lib/service-deal.ts) — present only on a rental / lesson / service thread, and only on its
   * side: the BUYER gets `mayReviewService` (the seller confirmed it here and the card may open) and `dealKind` (what the
   * card asks about); the SELLER gets `deal` — what the strip's confirm control shows. Absent on every other thread and on
   * a cached / pending payload, which then shows nothing.
   */
  mayReviewService?: boolean
  dealKind?: DealKind | null
  /** B (2026-12-08) — the BUYER's "I bought this": 'available' to ask, 'pending' while the seller has not answered. */
  dealRequest?: 'available' | 'pending'
  /** `requested`: the buyer asked and waits — the strip shows the confirm as a pill, never only inside a menu. */
  deal?: { kind: DealKind; state: 'none' | 'confirmed' | 'reviewed' | 'declined'; confirmsLeft: number; withdrawUntil?: string; requested?: boolean } | null
  // The e-Visa case this thread is bound to + the desk state its cards render against
  // (mode · picked product · server-issued USD quote · live payment providers). Absent on
  // every ordinary conversation.
  visaApplicationId?: string | null
  visa?: unknown
  /**
   * ⛔ NULLABLE, AND THE SERVER HAS ALWAYS BEEN ABLE TO SEND NULL — this type was the lie.
   * `/api/conversations/[id]` emits `listing: convo.listing ? {…} : null` for a SUPPORT thread,
   * which is the one conversation with no anchor listing (see Conversation.listingId). While this
   * field claimed to be non-optional, every `thread.listing.x` below type-checked and would have
   * thrown at runtime the first time a support thread opened.
   * ⚠️ So the guards this change adds are not defensive padding: each one is a crash that was
   * already reachable, listed by tsc the moment the type stopped lying.
   */
  listing: { id: string; title: string; image: string | null; price?: number; currency?: string; priceUnit?: string; negotiable?: boolean; listingType?: string | null; availabilityConfirmedAt?: string | null; status?: string; categorySlug?: string | null; subcategorySlug?: string | null } | null
  /** The other side has read everything here (their unread counter is 0). Optional — a cached thread
   *  predates it, and absent shows no 'Đã xem / Đã gửi' line at all rather than a guess. */
  counterpartSeen?: boolean
  /** The server instant `counterpartSeen` vouches for (src/lib/chat-seen.ts): a message of mine created after
   *  it says 'Đã gửi', whatever path appended it. */
  seenAsOf?: string
  /** Bell notifications the `?opened=1` load just marked read (0 on every poll). */
  notificationsCleared?: number
  /** A thread about a teacher profile (2026-09-30); optional — pending stubs and cached threads omit it. */
  // `hasPhone` reaches the TEACHER side only (A3, 2026-10-08) — what their Share button names; so does `phoneShared`
  // (gate review, 2026-10-09) — whether the standing share included the phone.
  // `teacherIdentityVerified` reaches the SCHOOL side only (2026-10-16) — the teacher's "Identity verified" chip (automatic unless the teacher hid it).
  teacher?: { shared: boolean; live?: boolean; hasPhone?: boolean; phoneShared?: boolean; video?: TeacherVideoFlags | null; writerVerified?: 'business' | 'identity' | 'unverified' | null; teacherIdentityVerified?: boolean } | null
  /**
   * App Store gate `ugc-safety`: the thread is CLOSED by a block between its two people — 'you_blocked'
   * (I blocked them; the banner offers the way back) or 'blocked' (the other side did). Absent while the
   * gate is off, on every open thread, and on a cached/pending thread (treated as open — the server still
   * refuses a send, and the next load() closes it).
   */
  closed?: 'you_blocked' | 'blocked' | null
  counterpart: {
    name: string
    avatarColor: string
    avatarUrl: string | null
    sellerId?: string | null
    // Whether that seller id has a storefront page to link (false for a GONE shop — ownerless with nothing
    // public, src/lib/storefront-gone.ts — whose /sellers/<id> 404s). Optional: a cached thread predates it,
    // and absent keeps the old behaviour (link whenever there is a seller id).
    storefront?: boolean
    // The counterpart's persisted app language (Profile.locale), for the live-translation
    // toggle. Null when they've never synced a locale — then no mismatch is claimed.
    locale?: string | null
    // Trust meta for the header row (only when the counterpart has a seller identity).
    trust?: { trustScore: number; trustTier: string; memberSinceYear: number; isNew: boolean; lastSeenDay?: string | null } | null
  }
  messages: Msg[]
  /**
   * The site-wide most-used reactions, newest-first, from the server's hourly aggregate. Optional
   * because a cached thread predates it; `topReactions()` tops any short list up from the fallback
   * set, so an absent field simply means the bar shows the defaults.
   */
  topReactions?: string[]
}

/**
 * In-app calls: the newest "<name> would like to call you" row from the other person — the one the Allow-calls chip
 * sits under (src/components/calls/allow-calls-chip.tsx). One answer per thread: older requests show no second chip
 * that could disagree with it. Memoised per messages array (a new message is a new array).
 */
const lastCallRequestOf = new WeakMap<Msg[], string | null>()
function lastIncomingCallRequestId(messages: Msg[]): string | null {
  let id = lastCallRequestOf.get(messages)
  if (id === undefined) {
    id = null
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].kind === 'call_request' && !messages[i].mine) { id = messages[i].id; break }
    }
    lastCallRequestOf.set(messages, id)
  }
  return id
}

/**
 * The partner welcome the phone chip sits under (src/components/marketplace/partner-phone-chip.tsx): the NEWEST incoming
 * 'partner_welcome', unless a message of MINE anywhere in the thread (sent or still sending — a failed one does not count)
 * already holds a phone number — before the welcome too ("hi, call me 0901…" as the first message). One chip per thread,
 * and it goes the moment the number is in the thread. Memoised per messages array.
 */
const phoneAskOf = new WeakMap<Msg[], string | null>()
function partnerPhoneAskId(messages: Msg[]): string | null {
  let id = phoneAskOf.get(messages)
  if (id === undefined) {
    id = null
    if (!messages.some((m) => m.mine && !m.failed && containsPhoneNumber(m.body))) {
      for (let i = messages.length - 1; i >= 0; i--) {
        if (messages[i].kind === 'partner_welcome' && !messages[i].mine) { id = messages[i].id; break }
      }
    }
    phoneAskOf.set(messages, id)
  }
  return id
}

/**
 * ⛔ ONE ACCOUNT PER VIEW (F5 — split out of the thread-load review, where codex raised it every round). signOut does
 * not navigate, so this page stays mounted behind its "Sign in" card: the conversation stayed in its state, and the
 * reads it had out still landed. The next account to sign in on the device was then shown the previous one's
 * conversation — until its own read answered, or for good if that read failed (a painted thread is never covered by
 * the load notice). The view is now keyed by the ACCOUNT: another account gets a fresh instance — no thread, no
 * tickets, no composer text — and what the old one had in flight lands in an unmounted component. Unsent offer
 * answers are kept per account (offerChoicesFor), so the next account's reads are never drawn through them. Its cache writes are labelled by the account the server read them for (chat-context), so they are never
 * served to the new one.
 * The key moves only between two DIFFERENT accounts: a cold load (auth settling, nobody → A), a sign-out (A →
 * nobody: the card shows) and the same account signing back in keep the instance — nothing in it is anyone else's.
 */
export default function ThreadPage() {
  const { user } = useAuth()
  const now = user?.id ?? null
  const [view, setView] = useState<{ account: string | null; epoch: number }>({ account: now, epoch: 0 })
  if (now !== null && now !== view.account) setView({ account: now, epoch: view.account === null ? view.epoch : view.epoch + 1 })
  // The account signed in NOW, for work an instance left running (an offer answer landing after the switch): it must
  // follow the account across the remount, which the old instance's own refs cannot — they stop at its unmount. Moved
  // in a LAYOUT effect, at the commit: a passive one leaves the gap before the passive flush, and that gap is exactly
  // where the old instance's late answers are checked against it (F5 review).
  const accountRef = useRef(now)
  useLayoutEffect(() => { accountRef.current = now }, [now])
  return <ThreadView key={view.epoch} accountRef={accountRef} />
}

function ThreadView({ accountRef }: { accountRef: RefObject<string | null> }) {
  const { id } = useParams<{ id: string }>()
  const router = useRouter()
  const { user, loading, accountType } = useAuth()
  const accountId = user?.id ?? null
  const { lang, tr } = useLanguage()
  const locale = moneyLocale(lang) // offer amounts follow the viewer's language
  const { getCachedThread, cacheThread, prefetchThread, refreshUnread, refreshConvos, convos } = useChat()
  const { refresh: refreshNotifications } = useNotifications()
  // Back chevron: pop the thread off the stack rather than pushing /messages on top of it.
  const onBack = useSafeBack('/messages')
  // Paint instantly from the cached thread (e.g. one the offer/Message action just
  // seeded) and revalidate in the background — no blank "loading" flash on open.
  // The cached copy is the server's last word, so an answer still on its way (sent from an earlier
  // visit to this thread, see offerChoicesFor) is laid over it here too — or coming straight
  // back would paint that offer `pending` with live buttons.
  const [thread, setThread] = useState<Thread | null>(() => {
    const cached = getCachedThread(id) as Thread | null
    // Only THIS thread's copy: a cache entry is checked at the read, not trusted downstream.
    return cached && cached.id === id ? { ...cached, messages: overlayOfferChoices(cached.messages ?? [], offerChoicesFor(user?.id ?? null)) } : null
  })

  /**
   * Which message currently has its reaction bar open — one at a time, thread-wide.
   *
   * ⚠️ HELD HERE RATHER THAN PER BUBBLE so opening a second bar closes the first. Per-row state
   * would let a hover and a long-press leave two bars floating over each other, and on a phone the
   * stale one has no pointer to leave and dismiss it.
   */
  const [pickerFor, setPickerFor] = useState<string | null>(null)

  /**
   * TRUE WHILE THE "＋" EMOJI GRID IS OPEN, so pointer-leave on the row does not dismiss it.
   *
   * ⛔ IT IS WHY THE ROW CAN CLOSE ON LEAVE AT ALL. The grid is a Popover rendering through a
   * PORTAL — not a DOM child of the row — so moving the cursor from the bar into the grid fires
   * `pointerleave` on the row. That trap is the reason the row previously had NO leave handler,
   * which a reviewer then correctly called out as the opposite bug: the bar and the action row
   * stayed floating over the thread until something else was hovered or clicked. This flag lets
   * both be true — leave dismisses, except into the one thing that portals away.
   */
  const [pickerLocked, setPickerLocked] = useState(false)

  /**
   * THE GRACE DELAY THAT LETS A MOUSE REACH THE FLOATING CHROME.
   *
   * ⛔ WITHOUT IT THE WHOLE DESKTOP INTERACTION IS DEAD, and it was — measured, not theorised, after
   * a reviewer predicted it: the emoji bar sits 10px above the bubble and the action row 6px below,
   * and the bubble owns the hover, so a pointer walking into either crosses a gap where neither is
   * hovered. `pointerleave` fires mid-flight, the bar goes `pointer-events-none` and opacity-0, and
   * the click lands on nothing. A stepped mouse traverse showed the bar closing every time.
   *
   * ⚠️ THE CANCEL LIVES ON THE WRAPPER, NOT THE BUBBLE. The toolbar, the bar on it and the reaction
   * badge are all DOM descendants of the wrapper even though they are painted outside its box, so
   * entering any of them fires `pointerover` on the wrapper — which is exactly the signal "the pointer
   * is still with this message". The bubble keeps the OPEN, the wrapper keeps the KEEP-OPEN.
   */
  /**
   * The quick-action row's target — a SECOND layer with a SECOND trigger: the toolbar belongs to the
   * bubble's hover, the emoji bar to the toolbar's React button (since 2026-11-27; it was a faded heart
   * on every bubble). One shared boolean could not express that, and trying to made the bar unreachable.
   */
  const [actionsFor, setActionsFor] = useState<string | null>(null)
  /** B's "I bought this" card was ✕'d in this thread (this visit) — the chat review card may take its place (A). */
  const [dealAskDismissedFor, setDealAskDismissedFor] = useState<string | null>(null)

  /**
   * ⛔ ONE CLOSE TIMER PER MESSAGE. There used to be a single anonymous timer for the whole thread:
   * leaving message A scheduled A's close, then crossing message B on the way out cancelled it (B's
   * `onPointerOver`) and B's own leave scheduled a close that only cleared B — so A's toolbar or emoji
   * bar stayed open over the thread until something else was hovered (measured: 1.2s later, still
   * open). Keyed by message, crossing B neither rescues A's close nor cuts it short, and a quick
   * A → B → A inside the 160ms grace still keeps A open.
   */
  const chromeCloseTimers = useRef(new Map<string, number>())
  /** Owner: "quick actions appear with same slight delay". Same 500ms the bar uses. */
  const actionsOpenTimer = useRef<number | null>(null)
  const cancelActionsOpen = useCallback(() => {
    if (actionsOpenTimer.current !== null) { window.clearTimeout(actionsOpenTimer.current); actionsOpenTimer.current = null }
  }, [])
  /** No id = cancel every pending close (unmount). With an id, only that message's own. */
  const cancelChromeClose = useCallback((messageId?: string) => {
    const timers = chromeCloseTimers.current
    if (messageId === undefined) { timers.forEach((t) => window.clearTimeout(t)); timers.clear(); return }
    const t = timers.get(messageId)
    if (t !== undefined) { window.clearTimeout(t); timers.delete(messageId) }
  }, [])
  const scheduleChromeClose = useCallback((messageId: string) => {
    cancelChromeClose(messageId)
    cancelActionsOpen()
    // 160ms: longer than the hand takes to cross the 8px gap, shorter than a deliberate move away.
    chromeCloseTimers.current.set(messageId, window.setTimeout(() => {
      chromeCloseTimers.current.delete(messageId)
      setPickerFor((cur) => (cur === messageId ? null : cur))
      setActionsFor((cur) => (cur === messageId ? null : cur))
    }, 160))
  }, [cancelChromeClose, cancelActionsOpen])
  const scheduleActionsOpen = useCallback((messageId: string) => {
    cancelActionsOpen()
    actionsOpenTimer.current = window.setTimeout(() => {
      actionsOpenTimer.current = null
      setActionsFor(messageId)
    }, 500)
  }, [cancelActionsOpen])
  // A pending timer must not fire into an unmounted thread.
  useEffect(() => () => { cancelChromeClose(); cancelActionsOpen() }, [cancelChromeClose, cancelActionsOpen])

  /**
   * Toggle a reaction, optimistically.
   *
   * ⛔ THE OPTIMISTIC EDIT MUST BE A TOGGLE, NOT AN ADD. The server flips the row, so a client that
   * only ever appends would disagree with it the moment someone taps twice — and the disagreement
   * would survive until a refetch, because the response overwrites with the truth either way.
   *
   * ⚠️ ON FAILURE IT SILENTLY REVERTS AND SAYS NOTHING. A reaction is decoration: a red banner
   * because a heart did not stick would be louder than the thing that failed. The revert is the
   * message.
   */
  const toggleReaction = useCallback(async (messageId: string, emoji: string) => {
    const apply = (list: { emoji: string; count: number; mine: boolean }[] | undefined) => {
      const rows = list ?? []
      const existing = rows.find((r) => r.emoji === emoji)
      if (existing?.mine) {
        return rows
          .map((r) => (r.emoji === emoji ? { ...r, count: r.count - 1, mine: false } : r))
          .filter((r) => r.count > 0)
      }
      /**
       * ⛔ DROP MY PREVIOUS REACTION FIRST — ONE PER PERSON PER MESSAGE. The optimistic update used
       * to append, so reacting ❤️ then 👍 showed both as mine and the new one simply arrived at the
       * end of the row (owner: "new emoji is added from right to left and not swap places with
       * previously selected emoji"). The server now enforces the swap in one transaction; this
       * mirrors it so the UI does not flash two of my reactions and then correct itself on the next
       * poll — an optimistic update that disagrees with the server is worse than none.
       *
       * ⚠️ ONLY MY OWN ROWS ARE TOUCHED. Someone else reacting ❤️ keeps their count; the row
       * survives with `mine: false` and only disappears when its count reaches zero.
       */
      const cleared = rows
        .map((r) => (r.mine && r.emoji !== emoji ? { ...r, count: r.count - 1, mine: false } : r))
        .filter((r) => r.count > 0)
      if (cleared.some((r) => r.emoji === emoji)) {
        return cleared.map((r) => (r.emoji === emoji ? { ...r, count: r.count + 1, mine: true } : r))
      }
      return [...cleared, { emoji, count: 1, mine: true }]
    }
    const edit = (fn: typeof apply) =>
      setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === messageId ? { ...x, reactions: fn(x.reactions) } : x)) } : t))

    /**
     * ⛔ THE REVERT IS A SNAPSHOT, NOT A SECOND TOGGLE. Reviewer-caught: re-applying `apply` on
     * failure only undoes the edit if nothing else changed the row meanwhile — and this thread
     * polls, so a refetch landing mid-flight would make the "undo" toggle the emoji in the wrong
     * direction against newer data. Restoring the exact list we replaced cannot drift.
     */
    let before: { emoji: string; count: number; mine: boolean }[] | undefined
    setThread((t) => {
      before = t?.messages.find((x) => x.id === messageId)?.reactions
      return t
    })

    edit(apply)
    try {
      const res = await fetch(`/api/messages/${messageId}/reactions`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ emoji }),
      })
      if (!res.ok) throw new Error(String(res.status))
      const data = await res.json()
      // The server's count is authoritative — it also carries the other party's reactions, which
      // the optimistic edit above could not know about.
      setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === messageId ? { ...x, reactions: data.reactions } : x)) } : t))
    } catch {
      setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === messageId ? { ...x, reactions: before } : x)) } : t))
    }
  }, [])

  /**
   * THE MESSAGE BEING REPLIED TO, held while the composer is armed. A snapshot rather than an id:
   * the chip has to keep saying what it is quoting even if a poll rewrites the thread underneath,
   * and it must survive the quoted message being recalled mid-compose (the send is then refused
   * server-side and the reply goes out unquoted, which is the honest outcome).
   */
  const [replyTo, setReplyTo] = useState<ReplyTarget | null>(null)
  // The reply armed NOW, for an async path that must not trust its closure's copy — the word filter's refusal,
  // which decides whether a refused message may come back into the composer (composerFreeForRefused).
  const replyToNow = useRef<ReplyTarget | null>(null)
  useEffect(() => { replyToNow.current = replyTo }, [replyTo])
  // ⛔ EVERY CHANGE GOES THROUGH HERE, so the ref is current the moment a reply is armed or cleared — the effect
  // above alone lags a commit, and a refusal landing in that gap read the old target (codex, gate round 11).
  const armReply = (next: ReplyTarget | null | ((r: ReplyTarget | null) => ReplyTarget | null)) => {
    const value = typeof next === 'function' ? next(replyToNow.current) : next
    replyToNow.current = value
    setReplyTo(value)
  }

  /** Which message the per-message report dialog is open for. Null = closed. */
  const [reportFor, setReportFor] = useState<string | null>(null)

  /**
   * COPY ONE MESSAGE.
   *
   * ⚠️ `navigator.clipboard` IS NOT ALWAYS THERE. It is undefined on a non-secure origin and its
   * write can reject when the document is not focused — both are real on a phone, and an unhandled
   * rejection here would be a silent no-op that looks like a broken button. The failure gets its
   * own words instead.
   */
  const copyMessage = useCallback(async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      toast.success(tr('Copied', 'Đã sao chép'))
    } catch {
      toast.error(tr('Could not copy', 'Không sao chép được'))
    }
  }, [tr])


  // A press armed on a bubble must not outlive the thread — see cancelLongPress.
  useEffect(() => cancelLongPress, [])

  /** Long-press opens the same bar hover does — see message-reactions.tsx on why they differ. */
  const longPressProps = useCallback(
    // ⚠️ TOUCH GETS BOTH LAYERS AT ONCE. There is no hover to separate them on a phone, and a
    // long-press that revealed only reactions would leave reply/copy/delete/report unreachable
    // there entirely.
    // DOUBLE-TAP ❤️ (owner 2026-11-27, Messenger): the quick heart on a phone. It only ADDS: armed only on a message
    // that can take a reaction (chromeLive — never a pending, failed or recalled one) and that carries none of yours yet,
    // so it never un-hearts and never swaps your 😂 for ❤️ (commit gate, opus). The badge's picker changes or removes it.
    (messageId: string, canHeart: boolean) => longPressHandlers(
      () => { setPickerFor(messageId); setActionsFor(messageId) },
      canHeart ? () => { void toggleReaction(messageId, PRIMARY_REACTION) } : undefined,
    ),
    [toggleReaction],
  )

  // Live translation of the COUNTERPART's messages into the viewer's language. Server does
  // the by-id, membership-checked, ephemeral translation; this owns the toggle + rendering.
  const translate = useChatTranslation({
    conversationId: id,
    userId: thread?.me,
    myLang: lang,
    counterpartLang: thread?.counterpart.locale ?? null,
    messages: thread?.messages ?? [],
  })
  const myLangNative = LANGUAGES.find((l) => l.code === lang)?.native ?? lang
  // Per-message "show original" reveal (translated messages only). A Set, not the bubble's
  // own state, so it survives the list re-rendering on every poll/realtime append.
  const [revealOriginal, setRevealOriginal] = useState<Set<string>>(new Set())
  const toggleOriginal = useCallback((mid: string) => setRevealOriginal((prev) => {
    const next = new Set(prev)
    if (next.has(mid)) next.delete(mid); else next.add(mid)
    return next
  }), [])
  const [notFound, setNotFound] = useState(false)
  /**
   * ⛔ A THREAD THAT CANNOT LOAD SAYS SO (Emil-skills audit, split out of the 3b send guard). A first read that
   * failed, or never answered, left the skeletons up for good — the poll kept trying in silence.
   *  · ONE page-level patience clock raises "slow": THREAD_PATIENCE_MS of a signed-in reader's wait, restarted
   *    by Try again. Never a timer per read, whose stale ends re-raised the notice after a Try again (the
   *    split-out's lesson).
   *  · A read only raises trouble if it started at or after the last Try again or sign-out (`troubleFrom`); an
   *    older one failing late must not put the notice back over a retry still in flight, or over the next session.
   *  · Nothing is aborted at the notice — a slow thread still loads, and paints over it. Reads are bounded only by
   *    a ceiling (THREAD_READ_CEILING_MS), so a dead connection does not pile up a request every 15s for ever.
   *  · 401 (the session went) asks to sign in; 403/404 stay the not-found screen they were. A read that paints
   *    clears the notice. Only while nothing of THIS thread is on screen: a painted thread keeps its own failure
   *    handling (the send retries, the poll), untouched here.
   *  · The notice takes the skeleton bubbles' place INSIDE the thread's tree (see the message list), never a
   *    screen of its own: swapping the tree out and back would leave what binds to it at mount (the footer's
   *    ResizeObserver) on a detached node once the thread paints.
   */
  const [readTrouble, setReadTrouble] = useState<null | { id: string; kind: 'slow' | 'failed' | 'signed-out' }>(null)
  const [patienceRun, setPatienceRun] = useState(0)
  const paintedFor = useRef<string | null>(thread && thread.id === id ? id : null)
  const troubleFrom = useRef(0)
  const [text, setText] = useState('')
  const [showOffer, setShowOffer] = useState(false) // offer-amount input visible
  const [offerInput, setOfferInput] = useState('')
  const [offerPct, setOfferPct] = useState(10) // slider mode (priced listings): % off asking
  // Countering an incoming offer needs the EXACT-amount text field, not the −% slider (which only
  // expresses a round % off asking and can't represent the number being countered). counterMode
  // forces the text input AND makes submitOffer read offerInput — otherwise the seeded counter
  // amount is shown/sent as nothing and Send silently fires "% off asking" instead.
  const [counterMode, setCounterMode] = useState(false)
  // App Store gate `ugc-safety`: a thread that CLOSES (a block, seen on any poll) disarms the offer composer —
  // offer mode is a moment, not a draft, and must not spring back armed if the thread reopens. The typed
  // text and an armed quote are the user's own draft and stay (codex, gate round 2).
  const threadClosed = thread?.closed
  useEffect(() => {
    if (!threadClosed) return
    setShowOffer(false); setCounterMode(false); setOfferInput('')
  }, [threadClosed])
  const [contact, setContact] = useState<{ phone: string; telHref: string; zaloHref: string } | null>(null)
  const [revealing, setRevealing] = useState(false)
  // The item strip's 'Đã bán' (inbox-03): its confirm dialog, and the POST in flight — one tap, one request.
  const [confirmSoldOpen, setConfirmSoldOpen] = useState(false)
  const [markingSold, setMarkingSold] = useState(false)
  // The seller's service-deal confirm / undo (the strip's 'Xác nhận…'): the dialog works on a SNAPSHOT taken at the tap —
  // the 15s poll can retarget a thread while it is open, and the POST sends the listing it showed (409 listing_changed
  // otherwise) — and one request at a time.
  const [dealDialog, setDealDialog] = useState<{ mode: 'confirm' | 'withdraw'; threadId: string; listingId: string; title: string; name: string; kind: DealKind; confirmsLeft: number } | null>(null)
  const [dealBusy, setDealBusy] = useState(false)
  // Open/closed apart from the snapshot, so the dialog's words stay put through its own close animation.
  const [dealDialogOpen, setDealDialogOpen] = useState(false)
  // ⛔ FOCUS (WCAG 2.4.3, 2026-11-17): the deal menu's rows are `opensLayer` — the closing menu (a sheet on a phone) used to
  // put focus back on this pill BEHIND the dialog the row had opened — and both dialogs give it back here on close. (Its
  // "Who bought it?" branch never runs while the menu is up: a deal listing is never a goods sale, service-deal.ts.)
  const stripMenuRef = useRef<HTMLButtonElement>(null)
  // B6: on a SALE the strip's 'Đã bán', the "Deal!" chip and the post-accept prompt all open "Who bought it?",
  // about the sale as it stood at the tap — thread, listing, agreed price and whether there was a deal (see
  // openSoldSheet).
  const [soldSheetOpen, setSoldSheetOpen] = useState(false)
  const [soldSheet, setSoldSheet] = useState<{ threadId: string; listing: { id: string; title: string; price: number; currency: string }; agreed: number | null; hasDeal: boolean } | null>(null)
  // The BUYER's side of the same loop: what is known about a "did you buy this?" from this seller here
  // (sale-questions.tsx)? The post-deal review card shows only once that is known to be 'none' — one
  // question at a time, the review only once both sides have spoken, and never while the lookup is out or
  // after it failed ('unknown': a question may be open).
  const [saleQuestionState, setSaleQuestionState] = useState<SaleQuestionsState>('unknown')
  // The buyer's answer to "did you buy this?" given HERE, in this visit — the thread's review flags predate it.
  const [saleAnswer, setSaleAnswer] = useState<{ conversationId: string; listingId: string; status: 'confirmed' | 'declined' } | null>(null)
  const onSaleAnswered = useCallback((a: { conversationId: string; listingId: string; status: 'confirmed' | 'declined' }) => setSaleAnswer(a), [])
  useEffect(() => { setSaleQuestionState('unknown'); setSaleAnswer(null) }, [id])
  // Defensive (see `autoPlan` below): a sheet left open must never follow the seller into another conversation,
  // where "this thread's buyer" would be someone else.
  useEffect(() => { setSoldSheetOpen(false) }, [id])
  // The offer THIS seller just accepted in this session → anchors the one-time
  // "Mark as sold?" follow-through under that offer card (never shown to the buyer).
  const [justAcceptedId, setJustAcceptedId] = useState<string | null>(null)
  // …and the listing the thread was about WHEN it was accepted. ⚠️ The prompt is about THAT deal: an
  // accepted offer does not block a retarget (only a pending one does — retargetForListing), so after the
  // buyer asks about another item the thread shows THAT listing, and a prompt keyed on the offer alone
  // offered to mark the new item sold, to this buyer, at the old item's price — pre-picked (review).
  const [justAcceptedListingId, setJustAcceptedListingId] = useState<string | null>(null)
  const bottomRef = useRef<HTMLDivElement>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const footerRef = useRef<HTMLDivElement>(null) // review+quick-replies+composer; lifts to fixed on keyboard
  const openedRef = useRef<string | null>(null) // conversation id already auto-pinned to newest
  const prevCountRef = useRef(0)
  const [newBelow, setNewBelow] = useState(false) // unseen message below the fold
  const composerRef = useRef<ChatComposerHandle>(null)
  // Current user's profile id, in a ref so the realtime handler (a stable closure)
  // can tell an incoming counterpart message from my own echo without re-subscribing.
  const meRef = useRef<string | null>(null)

  /**
   * ANSWERS TO OFFERS THE SERVER HAS NOT HEARD YET live in this account's `offerChoicesFor` map (module-level —
   * the file says why — and per account, F5), from the Accept/Decline tap, through the 5s undo window, until a
   * refetch shows the server agreeing. load() lays them over every payload: without that, the 15s poll or a focus
   * refetch landing inside the window would repaint the offer as `pending` and bring the buttons back
   * under a toast that says "Offer accepted".
   */
  const offerChoices = useMemo(() => offerChoicesFor(user?.id ?? null), [user?.id])
  const undoWindow = useUndoWindow()
  // The deferred POST settles after an await, when this page may have gone — these say whether the
  // thread it answered is still the one on screen (only then is repainting it right).
  const mountedRef = useRef(true)
  const idRef = useRef(id)
  useEffect(() => { idRef.current = id }, [id])
  // …and whether it is still the account that answered: a 409 account_changed puts the card back only for it. The
  // page's own ref (ThreadPage), not this instance's: it keeps following the account after a switch remounts this.
  const userIdRef = accountRef
  // load() reads the copy through a ref so a language switch does not hand it a new identity — its
  // identity feeds the realtime subscription's deps, and re-subscribing for a string is not worth it.
  const trRef = useRef(tr)
  useEffect(() => { trRef.current = tr }, [tr])
  // The bell's refetch, read through a ref for the same reason: fetchThread calls it whenever the server
  // reports it cleared bell rows, and its identity must not reach the realtime subscription's deps.
  const refreshNotificationsRef = useRef(refreshNotifications)
  useEffect(() => { refreshNotificationsRef.current = refreshNotifications }, [refreshNotifications])
  useEffect(() => { mountedRef.current = true; return () => { mountedRef.current = false } }, [])
  // Moving to another thread is leaving this one, even if Next reuses the page instance for it: send
  // what is still waiting (each answer carries its own conversation id) rather than let it ride along.
  useEffect(() => () => undoWindow.flushAll('leave'), [id, undoWindow])

  // ⚠️ THE LATEST REFETCH WINS, NOT THE LAST ONE TO ARRIVE. Several load()s overlap (the 15s poll,
  // focus, the realtime nudge, every post-action reconcile), and on a mobile network an earlier request
  // can land after a later one. Applying it would paint an OLDER server state over a newer one — for an
  // offer, the `pending` from before the answer landed, bringing Accept/Decline back for a second POST
  // (reviewer-caught, panel round 1). Each call takes a ticket; a reply older than the newest one
  // already applied is dropped.
  const loadTicket = useRef(0)
  const appliedTicket = useRef(0)
  // When the newest APPLIED read STARTED: the teacher strip orders this payload against its own actions by it (its
  // `videoReadAt`, gate review 2026-10-08). ⚠️ Never in cacheThread — performance.now() counts from this document's start.
  const [threadReadAt, setThreadReadAt] = useState<number | undefined>(undefined)
  /**
   * ONE READ OF THE THREAD. `opened` adds `?opened=1` (see fetchThread below — which is what decides it).
   * Whenever the server reports it cleared bell rows — on the open or on any later read, even one a newer
   * reply has superseded (the rows are read either way) — the bell refetches now rather than holding a
   * stale "unread" for up to its 45s poll. Resolves to that count and to the server's word on the open
   * (`openCleared`); a failed or superseded read reports neither.
   */
  const readThread = useCallback(async (opened: boolean): Promise<{ cleared: number; openCleared: boolean }> => {
    const none = { cleared: 0, openCleared: false }
    const ticket = ++loadTicket.current
    // Raised only by a read that started at or after the last Try again, the last sign-out AND the last read
    // that raised one — so an older read answering late can never replace a newer one's word (a "session ended"
    // turned back into "couldn't load" by a poll that left before it) — and only while nothing of this thread is
    // on screen (see readTrouble).
    const trouble = (kind: 'failed' | 'signed-out') => {
      if (ticket < troubleFrom.current || paintedFor.current === id) return
      troubleFrom.current = ticket + 1
      setReadTrouble((r) => (r && r.id === id && r.kind === kind ? r : { id, kind }))
    }
    const startedAt = performance.now()
    const got = await readBounded(`/api/conversations/${id}${opened ? '?opened=1' : ''}`)
    // Offline, a dropped connection, or the ceiling: nothing to paint. Said, if nothing is on screen yet.
    if (!got) { trouble('failed'); return none }
    const { res } = got
    // Checked BEFORE any branch that paints — a superseded reply answering 403/404 must not swap a live
    // thread a newer reply already painted for the not-found screen (reviewer-caught, round 2).
    if (ticket < appliedTicket.current) return none
    if (res.status === 404 || res.status === 403) { appliedTicket.current = ticket; setNotFound(true); return none }
    // Applied like 403/404: a session that has ended outranks any OLDER answer still on its way.
    if (res.status === 401) { appliedTicket.current = ticket; trouble('signed-out'); return none }
    if (!res.ok) { trouble('failed'); return none }
    // Validated at the answer: THIS thread's payload, or nothing (an unreadable body is a failed read).
    const data = got.data as (Thread & { notificationsCleared?: unknown; openCleared?: unknown }) | null
    if (!data || data.id !== id) { trouble('failed'); return none }
    // ⛔ …and THIS ACCOUNT's (F5): `me` is the account the server read it for — the JWT `sub` of the cookie it saw
    // (getCurrentProfileId, admin.profile-id.test.ts), which is the client's `user.id`: both are Supabase's auth user id
    // (Profile.id is "= auth.users.id", schema.prisma, held by profile_auth_fk). A read made under another account's
    // cookie is neither painted nor cached. It is said like a 401 — this tab's session is not the one the browser
    // holds any more (switched in another tab, or signed out since); trouble() says so only while nothing of the
    // thread is on screen — and ranked like one: an OLDER answer still on its way cannot replace it (newer ones can).
    if (data.me !== userIdRef.current) { appliedTicket.current = ticket; trouble('signed-out'); return none }
    const cleared = typeof data?.notificationsCleared === 'number' ? data.notificationsCleared : 0
    const openCleared = opened && data?.openCleared === true
    if (cleared > 0) refreshNotificationsRef.current()
    if (ticket < appliedTicket.current) return { cleared, openCleared }
    appliedTicket.current = ticket
    // Painted: the notice about not being able to show it is over.
    paintedFor.current = id
    setReadTrouble(null)
    cacheThread(id, data) // keep the cache warm for an instant paint next time
    // An answer still inside its undo window whose offer the server now reports as ANSWERED (the buyer
    // withdrew or countered, or this user answered on another device): it can no longer be sent — the
    // route would 409 not_actionable — so close the window without sending and say so. Never overlay
    // it: the server's decision is the one that stands.
    for (const mid of answeredOnServer(data.messages as Msg[], [...offerChoices.keys()])) {
      const choice = offerChoices.get(mid)
      offerChoices.delete(mid)
      // A window still open here means the answer was never sent, so this decided status is someone
      // else's. With no window open, the answer was sent and this is the server agreeing: just stop
      // overlaying, nothing to say.
      if (undoWindow.cancel(mid)) toast.error(offerActFailedCopy(choice === 'accepted' ? 'accept' : 'decline', 'not_actionable', trRef.current))
    }
    // Snapshot OUTSIDE the updater — an updater must not read state that can move under it.
    const choices = new Map(offerChoices)
    // Preserve any still-pending optimistic messages so a background poll never
    // makes a just-sent message flicker away before the POST confirms it — but DROP
    // any temp the server already returned (match on mine+body), so a poll landing
    // mid-POST can't render the message twice (server-confirmed wins).
    setThread((prev) => {
      const fresh: Thread = { ...data, messages: overlayOfferChoices(data.messages as Msg[], choices) }
      // A: `mayReviewChat` comes with the one-time open only — a poll of the same thread keeps what the open said.
      if (fresh.mayReviewChat === undefined && prev && prev.id === fresh.id && prev.mayReviewChat !== undefined) fresh.mayReviewChat = prev.mayReviewChat
      if (!prev) return fresh
      const temps = prev.messages.filter((m) => String(m.id).startsWith('temp-'))
      if (!temps.length) return fresh
      // Count-aware: only drop a temp if the server has an UNMATCHED copy of the same
      // (mine, body). Sending "ok" twice → two server rows clear two temps; one temp
      // confirmed + one still pending keeps the pending bubble (no flicker-hide).
      const counts = new Map<string, number>()
      for (const m of fresh.messages) { const k = `${m.mine}|${m.body}`; counts.set(k, (counts.get(k) || 0) + 1) }
      const pending = temps.filter((m) => {
        const k = `${m.mine}|${m.body}`
        const c = counts.get(k) || 0
        if (c > 0) { counts.set(k, c - 1); return false } // server already has this one
        return true
      })
      return pending.length ? { ...fresh, messages: [...fresh.messages, ...pending] } : fresh
    })
    setThreadReadAt(startedAt)
    return { cleared, openCleared }
  }, [id, cacheThread, undoWindow, offerChoices])

  /**
   * THE ONE-TIME OPEN (si-04): `?opened=1` clears this thread's bell notifications server-side even when no
   * message is unread. It is sent until the SERVER CONFIRMS it — `openCleared`: the request carried the flag
   * AND its fail-soft clear succeeded — at most once per conversation per mount:
   *   · ⛔ never marked sent by ASKING: a first load that failed, or whose clear failed on the server, is
   *     retried by the next refetch (poll, focus, realtime), instead of leaving the bell lit for the visit;
   *   · never two at once (`openInFlightFor`): anything that re-runs the open effect, or a refetch landing
   *     while the open is in flight, sends a plain read;
   *   · once confirmed, every refetch is a plain read — polling stays write-free (the server clears the
   *     bell on those only alongside an unread write it is already making, e.g. an offer that arrives while
   *     the thread is open).
   * A confirmation lost to a superseded reply just costs one more (idempotent) open on the next refetch.
   */
  const openConfirmedFor = useRef<string | null>(null)
  const openInFlightFor = useRef<string | null>(null)
  const fetchThread = useCallback(async (): Promise<number> => {
    const opened = openConfirmedFor.current !== id && openInFlightFor.current !== id
    if (opened) openInFlightFor.current = id
    try {
      const r = await readThread(opened)
      if (r.openCleared) openConfirmedFor.current = id
      return r.cleared
    } catch {
      // A dropped request (offline, a tunnel): nothing painted, nothing confirmed — the next poll, focus or
      // realtime refetch tries again, repeating the open if it never landed. Absorbed HERE so no caller (the
      // 15s poll, the realtime nudge, a reconcile) leaves an unhandled rejection behind.
      return 0
    } finally {
      if (opened && openInFlightFor.current === id) openInFlightFor.current = null
    }
  }, [id, readThread])
  // Every refetch (the poll, focus, realtime, post-action reconciles) — fetchThread decides the open. A plain
  // no-argument function on purpose: it is handed to setInterval, which in some engines passes its own
  // argument to the callback.
  const load = useCallback(async () => { await fetchThread() }, [fetchThread])

  // The one patience clock (see readTrouble): a signed-in reader's wait, from the moment there is one, and again
  // from each Try again. Signed out (or still settling) there are no reads to wait for: every notice goes with the
  // session that raised it, and no read started before may raise one later — or the next sign-in would be met
  // with the old session's "couldn't load", or a clock that ran out behind the sign-in card.
  const signedIn = !!user
  useEffect(() => {
    if (!signedIn) {
      troubleFrom.current = loadTicket.current + 1
      setReadTrouble(null)
      return
    }
    if (paintedFor.current === id) return
    const t = setTimeout(() => {
      if (paintedFor.current !== id) setReadTrouble((r) => (r && r.id === id ? r : { id, kind: 'slow' }))
    }, THREAD_PATIENCE_MS)
    return () => clearTimeout(t)
  }, [id, patienceRun, signedIn])
  // Try again: a fresh read now, the clock restarted, and only reads from here on may raise trouble again.
  const retryRead = () => {
    troubleFrom.current = loadTicket.current + 1
    setReadTrouble(null)
    setPatienceRun((n) => n + 1)
    void load()
  }

  /**
   * RECALL ONE OF MY MESSAGES.
   *
   * ⛔ IT IS A RECALL, NOT AN ERASURE, AND THE COPY MUST NOT PROMISE OTHERWISE. The row survives so
   * an admin can still read the thread when adjudicating a dispute (see the route). Telling someone
   * their message is "deleted" when a moderator can still read it would be a lie in the one place
   * it matters, so the confirm says what actually happens.
   *
   * ⚠️ OPTIMISTIC, WITH A SNAPSHOT REVERT — the same discipline as toggleReaction, and for the same
   * reason: this thread polls, so re-deriving the old value on failure could restore whatever a
   * refetch left behind rather than what was there.
   */
  const deleteMessage = useCallback(async (messageId: string) => {
    if (!window.confirm(tr(
      'Remove this message for both of you? It stays available to eno.vn support if this conversation is ever reported.',
      'Gỡ tin nhắn này với cả hai bên? Tin nhắn vẫn được giữ cho bộ phận hỗ trợ eno.vn nếu cuộc trò chuyện bị báo cáo.',
    ))) return

    /**
     * ⚠️ CAPTURED THROUGH AN UPDATER because `thread` is not in this callback's deps and would be
     * stale — the same idiom, for the same reason, as toggleReaction. A reviewer read the queued
     * updater as possibly not having run by the time `catch` fires; in React 18 these setState
     * calls are batched with the click handler and flush before the first `await`, so `before` is
     * assigned. The catch path does not rely on it being right either way: it refetches
     * unconditionally, so a missed snapshot costs a round trip rather than a wrong screen.
     */
    /**
     * ⚠️ THE WHOLE LIST, NOT THE ONE MESSAGE. Reviewer-caught: the optimistic edit below also
     * redacts the quote in every OTHER message that replied to this one, so restoring only the
     * target left those quotes blanked out as tombstones for messages that were never recalled.
     */
    let before: Msg[] | undefined
    setThread((t) => {
      before = t?.messages
      return t
    })
    /**
     * ⛔ THE RECALL HAS TO REACH EVERY QUOTE OF THE MESSAGE, NOT JUST THE MESSAGE. Reviewer-caught,
     * and it is the same leak the server was carefully built to avoid: a reply rendered further
     * down the thread holds its own copy of the quoted text in `replyTo.body`, so redacting only
     * the recalled bubble left the recalled sentence sitting in every reply that quoted it — on
     * screen, until the next poll happened to land. The server already answers this correctly
     * (serializeMessage reads the quote live); this is the optimistic path catching up with it.
     */
    setThread((t) => (t ? {
      ...t,
      messages: t.messages.map((x) => {
        const quoteRedacted = x.replyTo?.id === messageId
          ? { ...x, replyTo: { ...x.replyTo, body: '', deleted: true } }
          : x
        return x.id === messageId
          ? { ...quoteRedacted, body: '', deleted: true, reactions: [] }
          : quoteRedacted
      }),
    } : t))
    // A reply chip pointing at the message just recalled would keep showing its text in the
    // composer — the one place the recall has not reached yet.
    armReply((r) => (r?.id === messageId ? null : r))

    try {
      const res = await fetch(`/api/conversations/${id}/messages/${messageId}`, { method: 'DELETE' })
      if (!res.ok) throw new Error(String(res.status))
      // The inbox row's preview line is denormalized server-side and has just changed.
      refreshConvos()
    } catch {
      setThread((t) => (t && before ? { ...t, messages: before } : t))
      toast.error(tr('Could not remove that message', 'Không gỡ được tin nhắn'))
      /**
       * ⛔ AND THEN ASK THE SERVER, BECAUSE THE REVERT MIGHT BE THE LIE. Reviewer-caught: on VN
       * mobile networks the RESPONSE to a committed request is routinely dropped — the same failure
       * the send path's idempotency ledger exists for. The recall would have landed, and this catch
       * would put the plaintext back on screen for a message that is already gone for the other
       * party. The revert still runs first (a genuine 4xx must restore the message immediately),
       * and the refetch overwrites it with whatever actually happened.
       */
      void load()
    }
  }, [id, tr, refreshConvos, load])

  useEffect(() => {
    if (!user) return
    // Opening the thread zeroes this conversation's unread server-side (the GET in
    // load()). Reconcile the inbox caches ONCE so the header Messages badge + the
    // conversation-list unread pill clear immediately, instead of staying stale for
    // up to the 45s poll (glaring on the desktop two-pane next to the open thread).
    // The first load — fetchThread sends it as the OPEN (`?opened=1`) until the server confirms that once
    // for this conversation, and never again after: a new `user` object (a token refresh) or a re-created
    // callback re-runs this effect without re-sending an open that already landed.
    fetchThread().then(() => { refreshUnread(); refreshConvos() })
  }, [user, fetchThread, id])

  // Realtime: subscribe to this conversation's PRIVATE channel so an incoming
  // message paints the instant it's sent (the same socket the old widget used).
  // A slow poll + focus refetch stay as a backstop if the socket drops.
  // ⛔ BY THE ACCOUNT, NOT `user`: it asks for the session, which can renew it, which brings a new `user` — without end on a computer
  // whose clock is fast (chat-context.tsx). The read above may run again on a renewal; it asks for no session.
  useEffect(() => {
    if (!accountId) return
    // supabase-js (~248 KB) is loaded on demand inside join() rather than imported
    // statically, so opening a thread doesn't pay for realtime before it connects.
    // `typeof import(...)` here is a TYPE-ONLY reference — erased at build, so it
    // adds nothing to the bundle while keeping the client and channel types exact.
    type SupabaseBrowser = ReturnType<typeof import('@/lib/supabase/browser').createSupabaseBrowser>
    let supabase: SupabaseBrowser | null = null
    let channel: ReturnType<SupabaseBrowser['channel']> | null = null
    let retry: ReturnType<typeof setTimeout> | null = null
    let cancelled = false
    let attempts = 0

    // Tear down WITHOUT re-entrancy: null the ref first so the 'CLOSED' status
    // callback can't recurse back into teardown. Guards on `supabase` too: the
    // module may not have loaded yet when cleanup runs on a fast unmount.
    const drop = () => { if (channel && supabase) { const c = channel; channel = null; supabase.removeChannel(c) } }

    const join = async () => {
      if (cancelled) return
      drop()
      if (!supabase) {
        const { createSupabaseBrowser } = await import('@/lib/supabase/browser')
        // Re-check: the thread can unmount while the chunk is in flight.
        if (cancelled) return
        supabase = createSupabaseBrowser()
      }
      // Local alias so the null-narrowing survives the awaits below.
      const client = supabase
      const { data } = await client.auth.getSession()
      if (cancelled || !data.session) return
      await client.realtime.setAuth(data.session.access_token)
      if (cancelled) return
      channel = client
        .channel(`convo:${id}`, { config: { private: true } })
        .on('broadcast', { event: 'new_message' }, ({ payload }) => {
          const p = (payload ?? {}) as { id?: string; senderProfileId?: string; body?: string; createdAt?: string }
          if (!p.id || !p.body) { load(); return }
          // Offers / offer-actions carry structured fields (kind/amount/status) the
          // realtime payload doesn't include — refetch to hydrate the offer card.
          // The shop's "Buy now" line (🛒, kind 'partner_buy') and the partner welcome (👋, its "Buy now" button and phone chip)
          // likewise: they key on the kind, and appended bare they would flash their bilingual body (commit gate, opus).
          if (/^(💰|✅|❌|🛒|👋)/.test(p.body)) { load(); return }
          setThread((t) => {
            if (!t) return t
            if (p.senderProfileId === t.me) return t // my own message: handled by optimistic send + POST
            if (t.messages.some((x) => x.id === p.id)) return t // dedup (poll may have it)
            return { ...t, messages: [...t.messages, { id: p.id!, mine: false, body: p.body!, createdAt: p.createdAt || new Date().toISOString() }] }
          })
          // A counterpart message arrived while this thread is open → mark it read
          // server-side (the GET zeroes this conversation's unread) and reconcile the
          // inbox row + header badge, so they don't drift to "unread" for an already-
          // read thread until the next backstop poll. Skips my own echo.
          if (p.senderProfileId && p.senderProfileId !== meRef.current) {
            void load().then(() => { refreshUnread(); refreshConvos() })
          }
        })
        .on('broadcast', { event: 'message_deleted' }, ({ payload }) => {
          const did = (payload as { id?: string } | null)?.id
          if (did) setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== did) } : t))
        })
        .subscribe((status) => {
          if (status === 'SUBSCRIBED') { attempts = 0; return }
          // Never retry 'CLOSED' (that's our own teardown → would recurse); cap the rest.
          if ((status === 'CHANNEL_ERROR' || status === 'TIMED_OUT') && !cancelled && !retry && attempts < 5) {
            attempts++
            retry = setTimeout(() => { retry = null; join() }, 3000)
          }
        })
    }
    // .catch is load-bearing since the supabase client became a dynamic import: the capped
    // retry ladder above lives inside subscribe()'s status callback, which never fires if the
    // import itself rejects (offline, or a chunk 404 mid-deploy). Without this the thread
    // silently falls back to the 15s poll for its whole lifetime AND raises an unhandled
    // ChunkLoadError. (Integration review, 2026-07-25.)
    join().catch(() => {
      if (!cancelled && !retry && attempts < 5) {
        attempts++
        retry = setTimeout(() => { retry = null; void join() }, 3000)
      }
    })

    // Backstop poll, gated on visibility (audit P2 — the chat-context idiom): a
    // backgrounded tab used to keep polling every 15s indefinitely. Realtime is
    // primary; on return to visibility we refetch once and resume.
    let iv: ReturnType<typeof setInterval> | null = document.visibilityState === 'visible' ? setInterval(load, 15000) : null
    const onVis = () => {
      if (document.visibilityState === 'visible') {
        if (!iv) { load(); iv = setInterval(load, 15000) }
      } else if (iv) { clearInterval(iv); iv = null }
    }
    document.addEventListener('visibilitychange', onVis)
    const onFocus = () => load()
    window.addEventListener('focus', onFocus)
    return () => {
      cancelled = true
      if (retry) clearTimeout(retry)
      drop()
      if (iv) clearInterval(iv)
      document.removeEventListener('visibilitychange', onVis)
      window.removeEventListener('focus', onFocus)
    }
  }, [accountId, load, id])

  // Messenger-standard scroll behavior. The pane (listRef) is the ONLY thing that
  // ever moves — never scrollIntoView, which scrolls every ancestor and yanked the
  // whole page to the top when a conversation opened. Rules: opening a thread pins
  // to the newest message instantly; a message I send follows smoothly; a message
  // that arrives while I'm reading history does NOT move me — it shows the
  // "New messages" pill instead.
  const scrollBottom = useCallback((smooth: boolean) => {
    const el = listRef.current
    // ⚠️ `scrollBehavior()`, not a literal 'smooth': it asks prefers-reduced-motion at call time (the
    // ternary slipped past design-lint's literal-only check). And 'instant', not 'auto' — 'auto' defers
    // to the pane's computed scroll-behavior, so opening a thread would animate if it ever gained one.
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: smooth ? scrollBehavior() : 'instant' })
  }, [])
  const distanceFromBottom = () => {
    const el = listRef.current
    return el ? el.scrollHeight - el.scrollTop - el.clientHeight : 0
  }
  useLayoutEffect(() => {
    const count = thread?.messages.length ?? 0
    const prev = prevCountRef.current
    prevCountRef.current = count
    if (!count) return
    if (openedRef.current !== id) {
      openedRef.current = id
      scrollBottom(false)
      return
    }
    if (count <= prev) return // poll refresh / deletion — hold the reading position
    const last = thread!.messages[count - 1]
    // 240px ≈ "I was at the bottom" even after the new bubble pushed the height.
    if (last?.mine || distanceFromBottom() < 240) scrollBottom(true)
    else setNewBelow(true)
  }, [thread?.messages.length, id, scrollBottom])
  useEffect(() => { setNewBelow(false) }, [id])
  useEffect(() => { meRef.current = thread?.me ?? null }, [thread?.me])

  /**
   * Bring one message back into view and mark it, for a card that has scrolled out of reach.
   *
   * ⚠️ THE PANE MOVES, NOT `scrollIntoView`. The rule stated above this block is load-bearing:
   * scrollIntoView walks every scrollable ancestor and used to yank the whole page to the top when a
   * thread opened. So the offset is measured with rects — `offsetTop` would be wrong here anyway,
   * since the pane is not a positioned ancestor — and written to the pane's own scrollTop.
   *
   * The ring clears itself. A permanent highlight would still be sitting on the card the next time
   * the traveller opened the thread, marking something that is no longer new to them.
   */
  const [revealedId, setRevealedId] = useState<string | null>(null)
  const revealTimer = useRef<number | null>(null)
  /**
   * ⚠️ THE TARGET IS OFTEN NOT ON SCREEN YET, and forgetting that would reintroduce the bug in a
   * quieter form. The chip asks to reveal a card the moment `start` answers, but that answer can
   * name a card the client has never rendered — the page painted from its localStorage cache, and
   * the refresh carrying the card is still in flight. A one-shot querySelector would find nothing,
   * return silently, and leave the traveller at the bottom of the thread with no form: exactly what
   * they tapped the button to avoid. So the request is REMEMBERED and retried on the next render
   * that changes the message list.
   */
  const pendingReveal = useRef<string | null>(null)
  const tryReveal = useCallback(() => {
    const target = pendingReveal.current
    if (!target) return
    const pane = listRef.current
    const node = pane?.querySelector<HTMLElement>(`[data-mid="${CSS.escape(target)}"]`)
    if (!pane || !node) return // not rendered yet — the effect below tries again when the list grows
    pendingReveal.current = null
    const top = node.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop
    pane.scrollTo({ top: Math.max(0, top - 12), behavior: scrollBehavior() })
    setRevealedId(target)
    if (revealTimer.current) window.clearTimeout(revealTimer.current)
    // The ring clears itself. A permanent highlight would still be sitting on the card the next time
    // the traveller opened the thread, marking something that is no longer new to them.
    revealTimer.current = window.setTimeout(() => setRevealedId(null), 2200)
  }, [])
  /**
   * Bring one message back into view and mark it, for a card that has scrolled out of reach.
   *
   * ⚠️ THE PANE MOVES, NOT `scrollIntoView`. The rule stated above this block is load-bearing:
   * scrollIntoView walks every scrollable ancestor and used to yank the whole page to the top when a
   * thread opened. So the offset is measured with rects — `offsetTop` would be wrong here anyway,
   * since the pane is not a positioned ancestor — and written to the pane's own scrollTop.
   *
   * The request EXPIRES. Left armed, a card that never arrives would make some unrelated incoming
   * message minutes later yank the traveller up the thread.
   */
  const revealMessage = useCallback((messageId: string) => {
    pendingReveal.current = messageId
    window.setTimeout(() => { if (pendingReveal.current === messageId) pendingReveal.current = null }, 8000)
    tryReveal()
  }, [tryReveal])
  // Retried here rather than on a timer: the only thing that can make the target appear is a render
  // with more messages in it, and that is precisely what this depends on.
  useEffect(() => { tryReveal() }, [thread?.messages.length, tryReveal])
  useEffect(() => { pendingReveal.current = null }, [id])
  useEffect(() => () => { if (revealTimer.current) window.clearTimeout(revealTimer.current) }, [])

  /**
   * `?plan=1` — "the traveller arrived here by tapping a Plan-my-trip button", so open the wizard
   * rather than making them find a chip and tap again.
   *
   * ⚠️ READ FROM `window`, NOT `useSearchParams`. That hook opts the whole route into a Suspense
   * boundary at build time; this is a client thread page that already reads its id from useParams,
   * and one boolean does not justify changing how the route renders.
   *
   * ⚠️ STRIPPED IMMEDIATELY, so a reload or a shared link does not re-fire it. Re-firing would in
   * fact be harmless — `start` resumes rather than restarting, and only the thread's own traveller
   * can call it — but a URL that keeps re-opening a form is a URL nobody can use to just read the
   * conversation.
   */
  const [autoPlan, setAutoPlan] = useState(false)
  useEffect(() => {
    if (typeof window === 'undefined') return
    const url = new URL(window.location.href)
    const wanted = url.searchParams.get('plan') === '1'
    // ⚠️ ASSIGNED UNCONDITIONALLY, NOT SET-ON-MATCH — defensively. Next 16.3 gives each thread id its own
    // page instance (the [id] segment is keyed by its value, layout-router.js; an earlier one is kept hidden
    // for Back), but were an instance ever handed another `id`, an early `return` when the param is absent
    // would leave `autoPlan` true from the PREVIOUS thread and open a wizard nobody asked for.
    setAutoPlan(wanted)
    if (!wanted) return
    url.searchParams.delete('plan')
    window.history.replaceState(null, '', `${url.pathname}${url.search}${url.hash}`)
  }, [id])

  // Publish the composer footer's live height into --footer-h so the message list can
  // reserve exactly that much bottom padding once the footer lifts to position:fixed
  // (keyboard up) — the last message then always clears it, for a 1-line or grown composer.
  useEffect(() => {
    const el = footerRef.current
    if (!el) return
    const root = document.documentElement
    const set = () => root.style.setProperty('--footer-h', `${el.offsetHeight}px`)
    set()
    const ro = new ResizeObserver(set)
    ro.observe(el)
    return () => { ro.disconnect(); root.style.removeProperty('--footer-h') }
  }, [id])

  // clientId per LOGICAL send (audit P2): a dropped response after a committed POST
  // flips the bubble to retry — the retry reuses the id and the server replays the
  // original message instead of inserting a duplicate.
  const sendClientIds = useRef(new Map<string, string>())
  /** Same idea as sendClientIds, for the quote — so a retry re-attaches the message it replied to. */
  const sendReplyTargets = useRef(new Map<string, ReplyTarget>())
  /** Message ids that must NOT play the `.bubble-in` entrance because the reader already
   *  watched them arrive. Only ever holds the REAL id of a message that replaced one of my
   *  own optimistic bubbles — see the swap in send(). */
  const enteredIds = useRef(new Set<string>())
  /**
   * ⚠️ …AND THE MESSAGE THAT WAS ALREADY LAST WHEN THE THREAD OPENED. `.bubble-in` is bound to the
   * last index, so opening or switching threads mounted that already-read message with the arrival
   * entrance — tens of times a day, an old message rising in as if it had just landed. Seeded ONCE
   * per thread id and only from THAT thread's own data (a stale thread from the previous id must not
   * seed it); everything that arrives after this still animates.
   */
  const seededFor = useRef<string | null>(null)
  if (thread && thread.id === id && seededFor.current !== id) {
    seededFor.current = id
    const openedLast = thread.messages[thread.messages.length - 1]
    if (openedLast) enteredIds.current.add(openedLast.id)
  }
  /**
   * ⛔ SENDING WAITS FOR THE THREAD (Emil-skills audit, 2026-10-06). The optimistic bubble needs a thread to live
   * in. Sent from an uncached thread's skeleton (a notification, a deep link), the composer emptied, no bubble was
   * drawn, and a failed POST had nothing to mark: the words were simply gone. Until the thread is here, every send
   * path (Return, the Send buttons, the offer, a quick reply) does nothing and leaves what was typed where it is,
   * and the Send buttons say so (aria-disabled). Each thread id is its own page instance — Next keys the [id]
   * segment by its value (layout-router.js) — so the thread here is always this id's, and so is the draft; the
   * id check is insurance for the one thing that must never happen if that ever changed: a message drawn into
   * one conversation while it posts to another.
   */
  const canSend = thread !== null && thread.id === id
  const send = async (override?: string, reuseClientId?: string, reuseReplyTo?: ReplyTarget | null) => {
    const body = (override ?? text).trim()
    if (!body) return
    if (!canSend) return // the text stays in the composer — see canSend
    /**
     * ⚠️ OVER THE SERVER'S 2,000 CHARACTERS, SAY SO AND KEEP THE TEXT (sweep, 2026-10-22). The send route cuts at
     * MAX_LEN without a word, and the sender's bubble then quietly became the shortened copy — a pasted address list or a
     * teacher's background lost its end. Returning here, before the composer is emptied, keeps every character.
     */
    if (body.length > MESSAGE_MAX_CHARS) {
      toast.error(tr('Messages can be up to 2,000 characters — this one has {n}. Split it into two.', 'Tin nhắn tối đa 2.000 ký tự — tin này có {n}. Hãy chia thành hai tin.').replace('{n}', String(body.length)))
      return
    }
    /**
     * ⚠️ THE QUOTE IS CAPTURED AND CLEARED IN THE SAME BREATH. Read at the top so an await later in
     * this function cannot see a `replyTo` the user has since changed, and cleared immediately so a
     * second message typed while the first is in flight is not silently sent as another reply to
     * the same thing. A RETRY passes its own — see retry().
     */
    const quoted = reuseReplyTo !== undefined ? reuseReplyTo : replyTo
    if (reuseReplyTo === undefined) armReply(null)
    // Optimistic: show the bubble the instant Send is tapped — the POST swaps in the
    // real message; realtime ignores my own echo, so the UI never waits on the DB.
    const tempId = `temp-${Date.now()}`
    const clientId = reuseClientId ?? crypto.randomUUID()
    sendClientIds.current.set(tempId, clientId)
    if (quoted) sendReplyTargets.current.set(tempId, quoted)
    const optimistic: Msg = {
      id: tempId, mine: true, body, createdAt: new Date().toISOString(), pending: true,
      // The quoted strip draws from the optimistic bubble too, so a reply looks like a reply the
      // instant it is sent rather than after the POST returns.
      replyTo: quoted ? { ...quoted, deleted: false } : null,
    }
    /**
     * ⚠️ ONLY A SEND FROM THE COMPOSER EMPTIES IT (sweep, 2026-10-22). A retry ("Not sent — tap to retry") and a send-on-tap
     * chip carry their own body; emptying the composer for them wiped whatever the user had typed since, unsent and
     * unrecoverable.
     */
    if (override === undefined) {
      setText('')
      composerRef.current?.clear() // empty the contenteditable DOM immediately (no 1-frame lag)
    }
    haptic()
    setThread((t) => (t ? { ...t, messages: [...t.messages, optimistic] } : t))
    try {
      const res = await fetch(`/api/conversations/${id}/messages`, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ body, clientId, replyToId: quoted?.id }),
      })
      if (res.ok) {
        const m = (await res.json()) as Msg
        // Swap the temp for the real message — unless a poll already delivered it.
        // ⚠️ SUPPRESS THE ENTRANCE ON THE REPLACEMENT. The row's React key is `m.id` and the
        // entrance is bound to the last index, so the temp→real swap is a key change: React
        // unmounts the optimistic bubble and mounts a different element in the same place,
        // and `.bubble-in` runs a SECOND time for a message the sender already watched arrive.
        // One send, two entrances. The message is logically the same one appearing once, so
        // the real id inherits the temp's "already entered" state. Incoming messages from the
        // other side are untouched — they still animate, because they genuinely are new.
        enteredIds.current.add(m.id)
        sendClientIds.current.delete(tempId)
        sendReplyTargets.current.delete(tempId)
        setThread((t) => {
          if (!t) return t
          const without = t.messages.filter((x) => x.id !== tempId)
          if (without.some((x) => x.id === m.id)) return { ...t, messages: without }
          // No receipt bookkeeping here: the message is newer than the thread's `seenAsOf`, so its receipt
          // already reads 'Đã gửi' (src/lib/chat-seen.ts — one bound for every path, not a reset per path).
          return { ...t, messages: [...without, m] }
        })
        refreshUnread(); refreshConvos()
      } else {
        // App Store gate `ugc-safety` (R3): a block is not a network blip. "Tap to retry" could never
        // succeed, so the bubble goes and the reason is said (codex, review). Never fires while the gate
        // is off — the route cannot answer `blocked` then.
        const code = res.status === 403 || res.status === 400 || res.status === 429 ? ((await res.json().catch(() => null)) as { error?: string } | null)?.error : undefined
        if (code === 'blocked') {
          sendClientIds.current.delete(tempId)
          sendReplyTargets.current.delete(tempId)
          setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t))
          toast.error(tr('You can no longer message this person.', 'Bạn không thể nhắn tin cho người này nữa.'))
          // The thread payload now says `closed` — reload so the banner replaces the composer at once.
          void load()
        } else if (code === OBJECTIONABLE_CONTENT) {
          // App Store gate `ugc-safety` (R5): the word filter refused it, and the reason is said. The text is
          // never lost: read the composer NOW (not through a state updater) —
          //   · empty → the bubble goes and the text AND its quote come back into the composer to rephrase;
          //   · something new was typed meanwhile → that is never overwritten (nor a later send handed the
          //     refused message's quote; codex, gate round 4), so the refused message stays as a failed
          //     bubble, its words on screen — a retry is refused again, into what is by then an empty
          //     composer (codex, gate round 5);
          //   · ANOTHER reply armed meanwhile, nothing typed → the same: restoring this text under that quote
          //     would send it as a reply to the wrong message (codex, gate round 10).
          if (composerFreeForRefused(composerRef.current?.getValue() ?? '', replyToNow.current?.id, quoted?.id)) {
            sendClientIds.current.delete(tempId)
            sendReplyTargets.current.delete(tempId)
            setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t))
            setText(body)
            if (quoted) armReply(quoted)
          } else {
            markFailed(tempId)
          }
          // 26 words, and the user has to rephrase: long enough to read, not the 4s default (refusal-toast.ts).
          refusalToast(objectionableCopy('message', tr), { id: `chat-refusal:${id}` })
        } else if (code === 'teacher_awaiting_reply') {
          // The teacher DM ladder's "2 until reply" (owner, 2026-10-13): nothing was sent. The words come back into an
          // empty composer — the word filter's rule above — so nothing typed is lost, and the reason is said.
          if (composerFreeForRefused(composerRef.current?.getValue() ?? '', replyToNow.current?.id, quoted?.id)) {
            sendClientIds.current.delete(tempId)
            sendReplyTargets.current.delete(tempId)
            setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t))
            setText(body)
            if (quoted) armReply(quoted)
          } else {
            markFailed(tempId)
          }
          refusalToast(teacherAwaitingReplyMessage(tr), { id: `chat-refusal:${id}` })
        } else {
          markFailed(tempId)
          if (res.status === 401) toast.error(sessionOver())
        }
      }
    } catch {
      markFailed(tempId)
    }
  }

  // Ended elsewhere while this page was open. What was typed stays in its failed bubble.
  const sessionOver = () => tr('Your session may have expired. Sign in again, or try once more.', 'Phiên đăng nhập có thể đã hết hạn. Hãy đăng nhập lại hoặc thử lại lần nữa.')

  // On a failed send, keep the bubble and flip it to a tap-to-retry state instead of
  // silently dropping it (Vietnam's mobile networks drop requests often).
  const markFailed = (tempId: string) =>
    setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === tempId ? { ...x, pending: false, failed: true } : x)) } : t))

  const retry = (m: Msg) => {
    const clientId = sendClientIds.current.get(m.id)
    /**
     * ⚠️ THE RETRY MUST CARRY THE ORIGINAL QUOTE, NOT WHATEVER THE COMPOSER IS ARMED WITH NOW.
     * `send()` defaults to the live `replyTo`, so a failed reply retried while a NEW quote sits in
     * the composer would go out attached to the wrong message. `?? null` (never `undefined`) is
     * what tells send() this is a retry with no quote rather than "use the composer's".
     */
    const quoted: ReplyTarget | null = sendReplyTargets.current.get(m.id)
      ?? (m.replyTo ? { id: m.replyTo.id, body: m.replyTo.body, mine: m.replyTo.mine } : null)
    sendClientIds.current.delete(m.id)
    sendReplyTargets.current.delete(m.id)
    setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== m.id) } : t))
    void send(m.body, clientId, quoted)
  }

  // Reveal the seller's number + Zalo on request (login-gated + rate-limited +
  // logged as a lead by the API). Gated in the UI to AFTER the seller has replied.
  const requestContact = async () => {
    // ⛔ `!thread.listing` IS NOT BELT-AND-BRACES — this reveal is `/api/listings/<id>/contact`,
    // so with no anchor listing the URL would be `/api/listings/undefined/contact`. A support
    // thread has no seller number to reveal in the first place; the strip is hidden below too.
    if (contact || revealing || !thread || !thread.listing) return
    setRevealing(true)
    try {
      const res = await fetch(`/api/listings/${thread.listing.id}/contact`, { method: 'POST' })
      if (res.ok) { setContact(await res.json()); return }
      // Surface WHY instead of silently doing nothing (looks broken otherwise).
      const err = (await res.json().catch(() => null))?.error
      toast.error(
        // An official partner declines the phone by AGREEMENT, so this must not fall through to
        // the "hasn't added a number yet" copy below — that describes an unfinished profile and
        // invites the buyer to keep waiting for something that is never coming.
        err === 'partner_chat_only' ? tr('This is an official eno partner — they handle everything here in chat.', 'Đây là đối tác chính thức của eno — mọi trao đổi đều diễn ra tại đây.')
        : err === 'no_contact' ? tr("This seller hasn't added a phone number yet.", 'Người bán chưa thêm số điện thoại.')
        : err === 'reply_required' ? tr('You can request contact once the seller replies.', 'Bạn có thể xin liên hệ sau khi người bán trả lời.')
        // App Store gate `ugc-safety`: a block closes the reveal too. Names the conversation, never the person.
        : err === 'blocked' ? tr('This conversation is closed — contact details are no longer available here.', 'Cuộc trò chuyện này đã đóng — thông tin liên hệ không còn hiển thị ở đây.')
        : err === 'rate_limited' ? tr('Too many requests — please try again shortly.', 'Quá nhiều yêu cầu — vui lòng thử lại sau.')
        : err === 'auth_required' ? tr('Please sign in to request contact.', 'Vui lòng đăng nhập để xin liên hệ.')
        : tr('Could not get contact — please try again.', 'Không lấy được liên hệ — vui lòng thử lại.'),
      )
    } catch {
      toast.error(tr('Could not get contact — please try again.', 'Không lấy được liên hệ — vui lòng thử lại.'))
    } finally {
      setRevealing(false)
    }
  }

  // Send a structured offer (a message with kind='offer' + amount). Optimistic,
  // then refetch to hydrate the real offer fields + supersede prior offers.
  const lastOfferSend = useRef<{ amount: number; clientId: string } | null>(null)
  const sendOffer = async (amount: number) => {
    const amt = Math.round(amount)
    if (!amt || amt <= 0) return
    // Same amount re-sent (a retry after "not sent", incl. the committed-but-response-
    // dropped case) keeps its clientId → the server replays instead of duplicating.
    const clientId = lastOfferSend.current?.amount === amt ? lastOfferSend.current.clientId : crypto.randomUUID()
    lastOfferSend.current = { amount: amt, clientId }
    const tempId = `temp-${Date.now()}`
    // Body stays empty — the offer card derives its label from offerAmount.
    const optimistic: Msg = { id: tempId, mine: true, body: '', createdAt: new Date().toISOString(), pending: true, kind: 'offer', offerAmount: amt, offerStatus: 'pending' }
    setThread((t) => (t ? { ...t, messages: [...t.messages, optimistic] } : t))
    try {
      const res = await fetch(`/api/conversations/${id}/messages`, {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ offerAmount: amt, clientId }),
      })
      if (res.ok) {
        // SUCCESS clears the reuse slot — a later, genuinely new offer of the same
        // amount must mint a fresh id (only failure-path re-taps replay).
        lastOfferSend.current = null
        // Drop the optimistic temp BEFORE load() — load() re-appends any remaining
        // temps onto fresh server data, which would duplicate the offer card.
        setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t))
        await load(); refreshUnread(); refreshConvos()
      } else {
        setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t))
        // App Store gate `ugc-safety`: a block is not a blip — "try again" could never succeed. Say the
        // thread is closed (never who closed it) and reload so the banner replaces the composer.
        // (An offer from here carries no text — its body stays empty — so the word filter never refuses it.)
        const code = res.status === 403 ? ((await res.json().catch(() => null)) as { error?: string } | null)?.error : undefined
        if (code === 'blocked') {
          lastOfferSend.current = null
          toast.error(tr('This conversation is closed — offers can’t be sent here.', 'Cuộc trò chuyện này đã đóng — không thể gửi đề nghị ở đây.'))
          void load()
        } else {
          toast.error(res.status === 401 ? sessionOver() : tr('Offer not sent — please try again.', 'Chưa gửi được đề nghị — vui lòng thử lại.'))
        }
      }
    } catch {
      setThread((t) => (t ? { ...t, messages: t.messages.filter((x) => x.id !== tempId) } : t)); toast.error(tr('Offer not sent — please try again.', 'Chưa gửi được đề nghị — vui lòng thử lại.'))
    }
  }

  /**
   * ACCEPT / DECLINE A PENDING OFFER (recipient only) — shown at once, sent after a 5s undo window.
   *
   * ⛔ OWNER, 2026-09-25: "Undo toast, 5 seconds". Both answers used to POST on the first tap, from
   * two 24px buttons 6px apart, and neither can be taken back: accepting starts the sale (the mark-sold
   * prompt, the safety line), declining is final. Now the card shows the choice on the tap, a toast
   * offers Undo, and the POST goes out only when the window closes — see useUndoWindow for every way
   * it closes and why none of them drops the answer. The server contract is unchanged; only WHEN the
   * one request is sent moved.
   *
   * ⚠️ `offerChoices` holds the choice past the window and past a successful POST, until a refetch
   * shows the server agreeing: a poll that left before the POST and lands after it still says
   * `pending`, and would otherwise resurrect the buttons for a second POST (reviewer-caught).
   */
  const actOffer = (m: Msg, action: OfferAction) => {
    if (offerChoices.has(m.id)) return // a second tap on an answer already in hand
    // Acting on an offer closes any armed counter composer — otherwise arming "Counter", then
    // Accept/Decline instead, would leave the exact-amount composer live and a stray Send could
    // fire an unintended counter-offer.
    setShowOffer(false); setCounterMode(false); setOfferInput('')
    const choice = choiceFor(action)
    offerChoices.set(m.id, choice)
    setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === m.id ? { ...x, offerStatus: choice } : x)) } : t))
    // Everything the send needs is fixed NOW: the send can run after this page is gone. `listingId` is the
    // listing the offer is being answered ON (see justAcceptedListingId).
    // `actingAccount`: who tapped — the POST names it, and the route refuses it under another account's session.
    const answer = { conversationId: id, messageId: m.id, action, iAmSeller: !!thread?.iAmSeller, listingId: thread?.listing?.id ?? null, actingAccount: user?.id ?? null }
    undoWindow.start(m.id, {
      title: action === 'accept' ? tr('Offer accepted', 'Đã chấp nhận đề nghị') : tr('Offer declined', 'Đã từ chối đề nghị'),
      description: formatMoneyFull(m.offerAmount || 0, '₫', locale),
      undoLabel: tr('Undo', 'Hoàn tác'),
      commit: () => sendOfferAnswer(answer),
      undo: () => {
        offerChoices.delete(m.id)
        // Only a card still showing OUR choice goes back to pending. load() cancels the window the
        // moment the server reports the offer answered, so Undo never overwrites the server's word.
        setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === m.id && x.offerStatus === choice ? { ...x, offerStatus: 'pending' } : x)) } : t))
      },
    })
  }

  // The deferred POST itself.
  // ⚠️ `keepalive` ALWAYS, not only when leaving (reviewer-caught): the window can close on the timer
  // and the user reload or close the tab a moment later, while this request is in flight. A plain
  // fetch is aborted with the page; a keepalive one is delivered. Its body is a few bytes.
  const sendOfferAnswer = async (a: { conversationId: string; messageId: string; action: OfferAction; iAmSeller: boolean; listingId?: string | null; actingAccount: string | null }) => {
    let res: Response | null = null
    try {
      res = await fetch(`/api/conversations/${a.conversationId}/offer`, {
        method: 'POST', headers: { 'Content-Type': 'application/json', ...actingAccountHeaders(a.actingAccount) },
        body: JSON.stringify({ messageId: a.messageId, action: a.action }),
        keepalive: true,
      })
    } catch { /* res stays null: the outcome is unknown, handled below */ }
    const code = res && !res.ok ? await res.json().then((b) => b?.error as string | undefined).catch(() => undefined) : undefined
    // Refused, or unknown: the server's `pending` is the truth, so stop overlaying — BEFORE load(), or
    // the fresh payload would be painted over with the choice again. Accepted by the server: KEEP the
    // overlay until a refetch shows the decided status (load() drops it then) — see actOffer.
    if (!res?.ok) offerChoices.delete(a.messageId)
    // Read AFTER the await: an unmount that triggered this send has finished by now.
    const onScreen = mountedRef.current && idRef.current === a.conversationId
    // ⛔ ANOTHER ACCOUNT HOLDS THIS BROWSER NOW (409 account_changed): nothing was sent, and the reconcile
    // below would read this thread as THAT account. The card goes back to pending here, as Undo does, and the
    // reason is said — only while the page still shows the account that answered (once it has moved, the
    // thread is the other's, and even the toast would tell them what the previous account tried).
    if (code === ACCOUNT_CHANGED) {
      if (userIdRef.current === a.actingAccount) {
        const choice = choiceFor(a.action)
        if (onScreen) setThread((t) => (t ? { ...t, messages: t.messages.map((x) => (x.id === a.messageId && x.offerStatus === choice ? { ...x, offerStatus: 'pending' } : x)) } : t))
        refusalToast(offerActFailedCopy(a.action, code, trRef.current), { id: `offer-refusal:${a.conversationId}:${a.messageId}` })
      }
      return
    }
    // ALWAYS reconcile from the server — on a reject (409/429/403) this reverts the card, so there is
    // never a phantom "Accepted" the server refused. Off-screen, refresh the cached copy instead, so
    // reopening the thread does not paint the answered offer as pending.
    // ⚠️ A FAILED RECONCILE MUST NOT EAT THE VERDICT BELOW (reviewer-caught, round 2): the reconcile
    // GET tends to fail exactly when the POST did (a tunnel, a dead cell), and a throw here used to skip
    // the refusal toast and leave "Accepted" on screen. The next poll or focus refetch reconciles.
    if (onScreen) await load().catch(() => {}); else prefetchThread(a.conversationId)
    if (res?.ok) {
      refreshUnread(); refreshConvos()
      // Seller accepted → offer the natural next step (mark the listing sold). ⚠️ Only if still here: a
      // seller who left inside the window does not get this one-time prompt (reviewer-noted, accepted —
      // it lives in this page's state, and marking sold stays one tap away on the listing itself).
      if (onScreen && a.action === 'accept' && a.iAmSeller) {
        setJustAcceptedId(a.messageId)
        setJustAcceptedListingId(a.listingId ?? null)
      }
      return
    }
    // ⛔ A REFUSAL IS SAID OUT LOUD, even after the user has moved elsewhere in the app (the Toaster is
    // global): the card they last saw said "Accepted", and an answer that quietly did not happen is the
    // one failure this change exists to prevent. ⚠️ NOT after the page itself is gone (reload, tab
    // closed): keepalive delivers the request but no page is left to hear the answer, and the card
    // shows the truth the next time the thread opens. With no response at all the outcome is UNKNOWN
    // (a dropped response on a mobile network can follow a committed write), so that copy claims neither.
    // `tr` re-bound to the language NOW, not at the tap — this can land seconds later. (Named `tr` on
    // purpose: gen-ui-strings collects `tr('…')` calls, and reads `t('…','…')` as the vi-first form.)
    // Only for the account that answered: once this browser has moved to another (signed out, or in as someone
    // else), the refusal — and its way back into a thread that account may not open — is not theirs to see.
    if (userIdRef.current !== a.actingAccount) return
    const tr = trRef.current
    // ⚠️ IT CAN LAND AFTER THE USER HAS LEFT THE THREAD — so then it carries the way back (and stays long enough to
    // reach for it). On the thread itself the card already shows the truth: long enough to read. One toast per answer.
    // Re-checked at the tap too: the toast lives up to 15s. ⚠️ Once this page has unmounted its ref stops following
    // the account, so a switch AFTER leaving is not seen here — bounded by the toast's 15s, and the thread route
    // refuses an account that is not in it (accepted, review 2026-10-07).
    const backToThread = onScreen ? null : { label: tr('Open chat', 'Mở cuộc trò chuyện'), onClick: () => { if (userIdRef.current === a.actingAccount) router.push(`/messages/${a.conversationId}`) } }
    refusalToast(res
      ? offerActFailedCopy(a.action, code, tr)
      : tr('Your answer to the offer may not have been sent — check the chat.', 'Câu trả lời cho đề nghị có thể chưa được gửi — hãy kiểm tra cuộc trò chuyện.'), { id: `offer-refusal:${a.conversationId}:${a.messageId}`, step: backToThread })
  }

  // ── e-VISA IN THE THREAD ────────────────────────────────────────────────────────
  //
  // "one tap e visa service should be available through direct message" — the five-step
  // wizard, the passport uploads and the checkout all happen in these bubbles. The server
  // owns every decision (which step, which price, who may act); this client renders the
  // cards it is sent and calls the frozen routes.
  //
  // ⚠️ NO PII TAKES A DETOUR THROUGH HERE. A card's `meta` carries a step number, an
  // application id and FIELD NAMES. The applicant's answers are fetched by useVisaCase
  // straight into their own browser (the route scopes by user_id, so the desk's session
  // gets a 404 and sees value-free cards), and edits go back out through the encrypted
  // payload path. Nothing applicant-typed is logged or put in a message body.
  const visaInfo = useMemo(() => parseVisaThreadInfo(thread?.visa), [thread?.visa])
  // Only the APPLICANT drives the wizard: acknowledging a passport is their act, and the
  // act route refuses anyone but the thread's buyer.
  const iAmApplicant = !!visaInfo && !thread?.iAmSeller
  /**
   * ⚠️ APP STORE GATE `ios-hide-visa` (D5 = b; src/lib/ios-hide-visa.ts) — off by default, and then `visaElsewhere` is
   * false and this thread is exactly what it was. On, in the iOS app an e-Visa thread is READ-ONLY: the thread IS the
   * application ("the whole application happens inside the thread"), so the cards that take a step (product pick,
   * passport/portrait upload, form, send/pay) become one line each, the chip row and the composer give way to a notice
   * that the application continues in a web browser, and nothing is POSTed on open. The history — and
   * a finished e-Visa's download — stays.
   * useIosHideVisa, not a bare check: it is `false` on the server and through hydration, then right (no mismatch).
   */
  // `eVisaProduct`: a PARTNER's e-Visa product thread (kind 'listing') — the server sets it only for the iOS app with
  // the gate on (api/conversations/[id]/route.ts); that chat is where the partner takes the application.
  // `!iAmSeller`: only the APPLICANT side is read-only — the partner answering, or the desk, keeps its composer (opus,
  // review); the send route refuses the applicant's writes there too.
  const visaElsewhere = useIosHideVisa() && !thread?.iAmSeller && (!!visaInfo || thread?.kind === 'visa' || thread?.eVisaProduct === true)
  const { kase: visaCase, unavailable: visaCaseError, missing: visaCaseMissing, reload: reloadVisaCase } = useVisaCase(visaInfo?.applicationId ?? null, iAmApplicant)
  const [visaBusy, setVisaBusy] = useState(false)

  // One POST helper for the visa routes. Never throws, and never surfaces anything but a
  // CODE — these routes carry passport data, so a refusal names the class of failure and
  // the client turns that into a sentence (visaErrorCopy).
  const visaPost = useCallback(async (path: string, body?: unknown): Promise<{ ok: boolean; error?: string; data: Record<string, unknown> }> => {
    try {
      const isForm = body instanceof FormData
      const res = await fetch(path, {
        method: 'POST',
        headers: isForm ? undefined : { 'Content-Type': 'application/json' },
        body: isForm ? body : JSON.stringify(body ?? {}),
      })
      const data = (await res.json().catch(() => null)) as Record<string, unknown> | null
      const error = typeof data?.error === 'string' ? data.error : undefined
      return { ok: res.ok, error: res.ok ? undefined : error, data: data ?? {} }
    } catch {
      return { ok: false, error: 'network', data: {} }
    }
  }, [])

  // THE LOOP, once per thread open. /advance is idempotent by contract ("make sure the card
  // for the current step exists", never "post one"), so this recovers a flow whose card
  // failed to post and picks up answers the applicant gave on the dashboard instead. NOT on
  // the 15s poll: idempotent is not the same as free.
  const visaAdvancedRef = useRef<string | null>(null)
  useEffect(() => {
    // App Store gate `ios-hide-visa`: an effect only ever runs in the browser, so the platform is read directly here —
    // the hook's value is still `false` on the hydration pass, which would POST /advance (and toast the 403) once.
    if (iosHideVisaClient()) return
    const applicationId = iAmApplicant ? visaInfo?.applicationId : null
    if (!applicationId || visaAdvancedRef.current === applicationId) return
    visaAdvancedRef.current = applicationId
    void visaPost(`/api/visa/applications/${applicationId}/advance`).then((res) => {
      if (res.ok) { void load(); return }
      // SURFACED, not swallowed (external review): a complete case the desk cannot price
      // (FX down, product withdrawn, payments dormant) used to be a SILENT dead-end on
      // thread open — the one toast is the only signal the applicant gets.
      toast.error(visaErrorCopy(res.error, tr))
    })
  }, [iAmApplicant, visaInfo?.applicationId, visaPost, load, tr])

  // Acknowledge / skip / edit. The server recomputes the step FIRST and only then closes the
  // card, so a "skip" that cannot actually be skipped just keeps asking — we simply refetch
  // and let the same card render again.
  // `step` names WHICH step an edit belongs to, for the go-back rail. Omitted = the card's own
  // step, which is what every caller sent before the rail existed. The server bounds it against
  // the card and refuses anything ahead of it, so this is a hint, never an authorisation.
  const actOnVisaCard = async (messageId: string, action: 'acknowledge' | 'skip' | 'edit', fields?: Record<string, string>, step?: number): Promise<boolean> => {
    if (visaBusy) return false
    setVisaBusy(true)
    try {
      const res = await visaPost(`/api/visa/cards/${messageId}/act`, { action, ...(fields ? { fields } : {}), ...(step ? { step } : {}) })
      if (!res.ok) toast.error(visaErrorCopy(res.error, tr))
      await Promise.all([load(), reloadVisaCase()])
      if (res.ok) { refreshUnread(); refreshConvos() }
      return res.ok
    } finally {
      setVisaBusy(false)
    }
  }

  // The passport / portrait upload, IN THE THREAD — the same documents + extract endpoints
  // the dashboard wizard uses (there is deliberately no second uploader), then one /advance
  // so the next card appears without waiting for a poll.
  const uploadVisaDocument = async (kind: 'passport' | 'portrait', file: File) => {
    const applicationId = visaInfo?.applicationId
    if (!applicationId || visaBusy) return
    setVisaBusy(true)
    const toastId = `visa-${kind}`
    try {
      // ⚠️ App Store gate `app-ai-notice` (src/lib/ai-consent.ts, family `document_check`): in the apps, ask before the
      // photos go to Google (Gemini) for the check. "Not now" ⇒ the photo is still saved and goes to the seller unchecked
      // (the extract route calls no model); no answer ⇒ nothing is uploaded. Gate off ⇒ 'on' at once, unchanged.
      const ai = aiConsentNeeded('document_check', user?.id)
        ? await askAiConsentAnswer('document_check', { userId: user?.id, copy: visaAiCopy })
        : 'on'
      if (ai === null) return
      toast.loading(tr('Preparing your photo…', 'Đang chuẩn bị ảnh…'), { id: toastId })
      let prepared: File
      try {
        prepared = await prepareVisaImage(file)
      } catch (e) {
        toast.error(visaErrorCopy((e as Error)?.message, tr), { id: toastId })
        return
      }
      const form = new FormData()
      form.set('kind', kind)
      form.set('file', prepared)
      toast.loading(tr('Sending your photo…', 'Đang gửi ảnh…'), { id: toastId })
      const uploaded = await visaPost(`/api/visa/applications/${applicationId}/documents`, form)
      if (!uploaded.ok) { toast.error(visaErrorCopy(uploaded.error, tr), { id: toastId }); return }
      const documentId = (uploaded.data.document as { id?: string } | undefined)?.id
      // ⚠️ COPY VIA visa-cards, NOT INLINE. next.config.ts aliases that module away on a
      // marketplace build; a literal here ships "Đang đọc hộ chiếu…" in eno.vn's chunk (measured).
      if (ai === 'on') toast.loading(visaDocToastCopy(kind, 'reading', tr), { id: toastId })
      const analyzed = await visaPost(`/api/visa/applications/${applicationId}/extract`, { kind, ...(documentId ? { documentId } : {}), ...(ai === 'off' ? { ai: false } : {}) })
      if (!analyzed.ok) {
        toast.error(visaErrorCopy(analyzed.error, tr), { id: toastId })
      } else if (ai === 'off') {
        toast.success(visaDocToastCopy(kind, 'saved', tr), { id: toastId })
      } else if ((analyzed.data.document as { validationStatus?: string } | undefined)?.validationStatus === 'passed') {
        toast.success(visaDocToastCopy(kind, 'read', tr), { id: toastId })
      } else {
        // The refusal reason is on the document itself; the card lists it in full.
        toast.error(tr('That photo did not pass the check — see the notes below.', 'Ảnh chưa đạt yêu cầu — xem ghi chú bên dưới.'), { id: toastId })
      }
      const advanced = await visaPost(`/api/visa/applications/${applicationId}/advance`)
      // Same surfacing rule as the mount-time advance: a failure here means the NEXT card
      // could not be ensured, and the applicant deserves the sentence, not silence. The
      // upload toasts above already told their own story, so reuse the id.
      if (!advanced.ok) toast.error(visaErrorCopy(advanced.error, tr), { id: toastId })
      await Promise.all([load(), reloadVisaCase()])
    } finally {
      setVisaBusy(false)
    }
  }

  // The step-0 picker's POST: write the case's canonical product choice, then refetch —
  // the server closes the picker card and posts the next card in the same round-trip.
  const selectVisaProduct = async (listingId: string): Promise<boolean> => {
    const applicationId = visaInfo?.applicationId
    if (!applicationId || visaBusy) return false
    setVisaBusy(true)
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/select-product`, { listingId })
      if (!res.ok) toast.error(visaErrorCopy(res.error, tr))
      await Promise.all([load(), reloadVisaCase()])
      if (res.ok) { refreshUnread(); refreshConvos() }
      return res.ok
    } finally {
      setVisaBusy(false)
    }
  }

  // ── ENO CONCIERGE ───────────────────────────────────────────────────────────────
  //
  // "also hook ai gemini 3.5 flash there so it can answer all related latest updates about
  // visa application name is Eno concierge" (owner).
  //
  // The chip ARMS THE COMPOSER rather than opening a second input — the same idiom the offer
  // Tag button already uses in this bar, so a phone keeps one text field and one Send. The
  // question goes to /concierge, and the SERVER writes both messages (the applicant's
  // question, then the answer labelled "✨ Eno concierge"), so the answer survives a reload
  // and the desk can read what the assistant told their applicant.
  //
  // ⚠️ AVAILABLE ONLY IN 'ai' MODE. "ife person requested ai doesnt answer" — asking for a
  // person disarms and un-mounts this immediately; the route refuses it a second time.
  const [conciergeArmed, setConciergeArmed] = useState(false)
  const [conciergeBusy, setConciergeBusy] = useState(false)
  const [conciergeError, setConciergeError] = useState<string | null>(null)
  // ⚠️ THE TOGGLE STAYS MOUNTED IN 'human_requested' TOO (owner, 2026-07-30). This used to be
  // `mode === 'ai'`, so asking for a person unmounted the whole control and swapped in a banner —
  // the assistant "disappeared" with no way back. Only `admin` still yields to the banner: an
  // operator's takeover is theirs to end, not the applicant's.
  // eno.vn: no Eno concierge — its prompt speaks as eno, the e-Visa provider, sends questions to Google AI and is grounded
  // on five steps (src/lib/visa/concierge.ts). "Talk to a person" and the chat itself reach the seller.
  const conciergeAvailable = IS_SERVICES && !!visaInfo && iAmApplicant && (visaInfo.mode === 'ai' || visaInfo.mode === 'human_requested')
  const visaHumanRequested = visaInfo?.mode === 'human_requested'
  // ⚠️ ALSO ON humanRequested, not just on availability. `conciergeAvailable` deliberately stays
  // TRUE in human mode now (the toggle must remain mounted), so this reset stopped firing on the
  // one transition it exists for: the composer would sit armed at an assistant the server refuses,
  // and the next Return would post a question into a 409. askVisaHuman disarms on the tap it
  // handles; this catches every other route into human mode — the desk taking over, a second tab,
  // a reload.
  useEffect(() => {
    if (!conciergeAvailable || visaHumanRequested) setConciergeArmed(false)
  }, [conciergeAvailable, visaHumanRequested])

  // ── THE TRIP DESK'S OWN CONCIERGE ────────────────────────────────────────────────
  // The same two affordances the visa thread has, on the other desk the shared storefront runs
  // (owner, 2026-07-29). Kept as SEPARATE state from the visa pair rather than one generalised
  // "concierge": the two speak to different endpoints, ground on different rows and gate on
  // different facts, and a single armed flag on a thread that is somehow both would point the
  // composer at whichever desk happened to answer last.
  //
  // ⚠️ "A PERSON WAS ASKED FOR" IS DERIVED FROM THE RENDERED ARRAY, not a fetch. A `trip_help`
  // message in the timeline IS that state (src/lib/trips/concierge.ts reads the same fact server
  // side), so the chip and the thread cannot disagree, and there is no second request to go stale
  // — the mistake the trip launcher shipped when it fetched its eligibility once on mount.
  const [tripConciergeArmed, setTripConciergeArmed] = useState(false)
  const [tripBusy, setTripBusy] = useState(false)
  const tripAiCopy = useTripAiConsentCopy() // App Store gate `app-ai-notice` — see askTripConcierge
  const visaAiCopy = useVisaPhotoCheckAiCopy() // App Store gate `app-ai-notice` — see uploadVisaDocument
  const tripHumanRequested = useMemo(() => (thread?.messages ?? []).some((m) => m.kind === 'trip_help'), [thread])
  // Trip chips belong to the traveller on a trip thread, never to the desk seat.
  const tripAssistAvailable = thread?.kind === 'itinerary' && !thread?.iAmSeller
  // App Store gate `app-ai-notice`: trip AI turned off in this app (the notice's "Not now", or Settings) — the concierge
  // must not stay armed, or every Send would toast and disarm again (opus, review). TripAssistChips disables its item.
  const tripAiConsent = useAiConsent('trip')
  const tripAiOff = tripAiConsent.askFirst && tripAiConsent.consent === 'off'
  useEffect(() => {
    if (!tripAssistAvailable || tripHumanRequested || tripAiOff) setTripConciergeArmed(false)
  }, [tripAssistAvailable, tripHumanRequested, tripAiOff])

  const askTripHuman = async (mode: 'human' | 'ai' = 'human') => {
    if (tripBusy) return
    setTripBusy(true)
    // Disarmed either way: asking for a person must not leave the composer pointed at the bot, and
    // switching BACK re-arms only after the server confirms — an armed composer whose server-side
    // gate has not moved yet would send a question straight into a refusal.
    setTripConciergeArmed(false)
    try {
      const res = await fetch('/api/trips/help', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ conversationId: id, mode }),
      })
      if (!res.ok) { toast.error(tr('Could not reach the desk. Please try again.', 'Chưa liên hệ được bộ phận hỗ trợ. Vui lòng thử lại.')); return }
      toast.success(mode === 'human'
        ? tr('Asked for a person — we will reply here.', 'Đã yêu cầu nhân viên — chúng tôi sẽ trả lời tại đây.')
        : tr('Eno concierge is back on.', 'Eno concierge đã bật lại.'))
      await load()
      refreshUnread(); refreshConvos()
    } catch {
      // A rejected fetch (offline, DNS, aborted) never reaches the !res.ok branch, so without this
      // the tap looked like it had worked and said nothing. Flagged in review.
      toast.error(tr('Could not reach the desk. Please try again.', 'Chưa liên hệ được bộ phận hỗ trợ. Vui lòng thử lại.'))
    } finally {
      setTripBusy(false)
    }
  }

  const askTripConcierge = async (raw: string) => {
    const question = raw.trim()
    if (!question || tripBusy) return
    setTripBusy(true)
    // ⚠️ App Store gate `app-ai-notice` (src/lib/ai-consent.ts, the `trip` family): in the apps, ask before the question
    // goes to Google (Gemini). "Not now" ⇒ nothing is sent, the question stays in the composer, and the composer is
    // DISARMED — so Send now puts it in front of the desk's people, which is how this works without AI. tripBusy is set
    // FIRST (codex, review): it disables Send and Return (dispatchSend) while the question is open, so a second tap cannot
    // queue a second question for "Allow" to release. Gate off ⇒ aiConsentNeeded() is false: no await, unchanged.
    if (aiConsentNeeded('trip', user?.id) && !(await askAiConsent('trip', { userId: user?.id, copy: tripAiCopy }))) {
      setTripBusy(false)
      setTripConciergeArmed(false)
      return
    }
    // Clear the field immediately (the send() idiom) — the question comes back from the server as
    // a real message, so there is nothing to keep locally.
    setText('')
    composerRef.current?.clear()
    haptic()
    try {
      const res = await fetch('/api/trips/concierge', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ conversationId: id, question, lang: lang === 'vi' ? 'vi' : 'en' }),
      })
      const data = (await res.json().catch(() => null)) as { error?: string; questionPosted?: boolean } | null
      if (!res.ok) {
        // The question may already be in the thread even on failure — reload either way so the
        // traveller never sees their own message vanish.
        if (data?.questionPosted) await load()
        toast.error(
          data?.error === 'human_help_pending'
            ? tr('A person was already asked for — they will reply here.', 'Bạn đã yêu cầu nhân viên — họ sẽ trả lời tại đây.')
            : tr('Eno concierge could not answer just now.', 'Eno concierge chưa trả lời được lúc này.'),
        )
        return
      }
      await load()
      refreshUnread(); refreshConvos()
    } catch {
      // Same reason as askTripHuman: a network-level rejection skips the !res.ok path entirely,
      // and the traveller's question is already posted, so silence is the wrong answer.
      toast.error(tr('Eno concierge could not answer just now.', 'Eno concierge chưa trả lời được lúc này.'))
      await load().catch(() => {})
    } finally {
      setTripBusy(false)
    }
  }

  const askConcierge = async (raw: string) => {
    const applicationId = visaInfo?.applicationId
    const question = raw.trim()
    if (!applicationId || !question || conciergeBusy) return
    setConciergeBusy(true)
    setConciergeError(null)
    // Clear the field immediately (the send() idiom) — the question comes back from the
    // server as a real message, so there is nothing to keep locally.
    setText('')
    composerRef.current?.clear()
    haptic()
    try {
      // EN/VI only, like every other string on this surface: `lang` is one of ELEVEN
      // interface languages, and the answer is PERSISTED into the thread where the desk has
      // to be able to read it too. The server coerces the same way — this is belt and braces.
      const res = await visaPost(`/api/visa/applications/${applicationId}/concierge`, { question, lang: lang === 'vi' ? 'vi' : 'en' })
      // The refusal sits under the chips the finger is still on, not in a toast that slides
      // away from where they are looking.
      if (!res.ok) setConciergeError(res.error ?? 'internal_error')
      await load()
      // Both messages are somebody else's as far as the scroll rule is concerned (the answer
      // is authored by the desk), so take them to it instead of leaving a "New messages" pill.
      requestAnimationFrame(() => { scrollBottom(true); setNewBelow(false) })
      refreshUnread(); refreshConvos()
    } finally {
      setConciergeBusy(false)
    }
  }

  const toggleConcierge = () => {
    // Arming the concierge closes the offer composer — one composer, one meaning.
    setShowOffer(false); setCounterMode(false); setOfferInput('')
    setConciergeError(null)
    setConciergeArmed((armed) => !armed)
  }

  /**
   * ⛔ THE ONE SEND ACTION — Return AND the tap-Send button both call this. Armed → the same field,
   * a different destination (/concierge instead of the ordinary message POST). They used to carry
   * their own copies of the routing and the tap's copy forgot the TRIP desk: on a phone, where the
   * tap is the primary path, a traveller's question went to the human desk as a plain message while
   * the placeholder said "Ask Eno concierge…". The decision lives in routeSend (pure, tested); do
   * not inline it back into either entry point.
   */
  const dispatchSend = () => {
    // Not before the thread is here (canSend) — for the desks as for a message.
    if (!canSend) return
    // The SAME busy rule as the tap-Send button's `disabled`, here so Return obeys it too: while a
    // desk is answering (or a switch-to-person is in flight) nothing is sent from the composer —
    // otherwise Return during askTripHuman (which disarms first) posted the typed text to the desk.
    if (conciergeBusy || tripBusy) return
    const route = routeSend({ conciergeArmed, tripConciergeArmed })
    if (route === 'concierge') return void askConcierge(text)
    if (route === 'trip') return void askTripConcierge(text)
    return void send()
  }

  // "they can request human intervention or help if needed" — flips the thread's mode and
  // puts the request in front of the desk. The wizard deliberately keeps working while they
  // wait; only an admin TAKEOVER stops the cards.
  const askVisaHuman = async (mode: 'human' | 'ai' = 'human') => {
    const applicationId = visaInfo?.applicationId
    if (!applicationId || visaBusy) return
    setVisaBusy(true)
    // Disarmed the instant a person is asked for, without waiting for the mode to come back
    // on the reload: the composer must not still be pointed at the bot they just declined.
    setConciergeArmed(false)
    setConciergeError(null)
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/help`, { mode: mode === 'human' ? 'human_requested' : 'ai' })
      if (!res.ok) { toast.error(visaErrorCopy(res.error, tr)); return }
      toast.success(mode === 'human'
        ? tr('Asked for a person — we will reply here.', 'Đã yêu cầu nhân viên — chúng tôi sẽ trả lời tại đây.')
        : tr('Eno concierge is back on.', 'Eno concierge đã bật lại.'))
      await load()
      refreshUnread(); refreshConvos()
    } finally {
      setVisaBusy(false)
    }
  }

  // ── THE WAY BACK TO THE FORM ────────────────────────────────────────────────────
  //
  // "also admin can send visa application form from chip if the original one is way up in
  // conversation" (owner). One tap posts the CURRENT card to the bottom of the thread.
  //
  // ⚠️ NOT /advance. That route is idempotent by contract — asked for a card that already
  // exists it hands back the SAME messageId and writes nothing, which is precisely the
  // unreachable card the user is complaining about. /resend is the separate path that
  // deliberately posts one; it changes no step, no answer and no price.
  //
  // The refusal is kept in state rather than thrown at a toast: the chip sits right above the
  // composer, so its own failure sentence belongs under it (a 429 is the expected one — the
  // route caps this per thread on purpose).
  const [visaResendError, setVisaResendError] = useState<string | null>(null)
  // The applicant's OTHER editable cases, for the resend chip's "which form?" picker. A buyer
  // can hold several drafts since applying for a different visa type started minting its own
  // case (2026-07-24), and ONE thread shows one of them at a time — so the chip needs a way to
  // bring a different one down. Applicant-only and lazily fetched: the desk has no "my cases",
  // and a non-visa thread never asks.
  const [visaOtherCases, setVisaOtherCases] = useState<Array<{ id: string; label: string }>>([])
  useEffect(() => {
    if (!iAmApplicant || !visaInfo?.applicationId) { setVisaOtherCases([]); return }
    let cancelled = false
    void (async () => {
      try {
        const res = await fetch('/api/visa/applications', { cache: 'no-store', credentials: 'same-origin' })
        if (!res.ok) return
        const body = (await res.json()) as { applications?: Array<Record<string, unknown>> }
        const rows = (body.applications ?? [])
          .filter((a) => a.id !== visaInfo.applicationId && EDITABLE_VISA_STATUSES.has(String(a.status)))
          .map((a) => ({
            id: String(a.id),
            // Public facts only — the reference and the type. Never a payload value.
            label: [
              typeof a.reference === 'string' && a.reference ? a.reference : null,
              visaTypeWords(a.selectedEntryType, a.selectedSpeed, tr),
            ].filter(Boolean).join(' · ') || tr('Draft', 'Bản nháp'),
          }))
        if (!cancelled) setVisaOtherCases(rows)
      } catch { /* the picker simply does not appear */ }
    })()
    return () => { cancelled = true }
  }, [iAmApplicant, visaInfo?.applicationId, tr])

  /** Bring ANOTHER case's form into this thread: rebind + re-post, then reload. */
  const switchVisaCase = async (applicationId: string) => {
    if (visaBusy) return
    setVisaBusy(true)
    setVisaResendError(null)
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/resume`)
      if (!res.ok) { setVisaResendError(res.error ?? 'internal_error'); return }
      haptic()
      // ⚠️ THE CARD DOES NOT ALWAYS LAND IN THIS THREAD, AND PRETENDING OTHERWISE WAS THE BUG.
      // `Conversation.visaApplicationId` is @unique, so a case lives in exactly ONE thread;
      // `bindVisaThread` returns the thread that already owns it rather than moving it here, and
      // `resendVisaDmCard` then posts the form THERE. This used to call `load()` on the current
      // thread regardless — so an applicant standing in their 1-Hour chat picked another case,
      // saw absolutely nothing happen, and the form appeared in a different conversation they were
      // never taken to (owner, 2026-07-27: "it opens new chat for standard visa and sends form
      // there"). Follow the card: the route tells us where it went, so go there.
      const target = typeof res.data?.conversationId === 'string' ? res.data.conversationId : null
      if (target && target !== id) { router.push(`/messages/${target}`); return }
      await load()
      requestAnimationFrame(() => { scrollBottom(true); setNewBelow(false) })
      refreshUnread(); refreshConvos()
    } catch { setVisaResendError('internal_error') } finally { setVisaBusy(false) }
  }

  /**
   * Re-post a card. `mode: 'review'` asks for the last FORM step instead of whatever the state
   * calls for — the way back from checkout, which otherwise re-posts the pay card forever.
   */
  const resendVisaCard = async (mode?: 'review') => {
    const applicationId = visaInfo?.applicationId
    if (!applicationId || visaBusy) return
    setVisaBusy(true)
    setVisaResendError(null)
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/resend`, mode ? { mode } : {})
      if (!res.ok) { setVisaResendError(res.error ?? 'internal_error'); return }
      haptic()
      await load()
      // The card is authored by the DESK, so to the applicant it arrives as somebody else's
      // message — and the scroll rule then leaves them where they are behind a "New messages"
      // pill, which is the exact problem this chip exists to solve. Take them to it. rAF, not
      // straight after load(): the layout effect that decides "pill or scroll" runs on the
      // commit, and this has to win afterwards.
      requestAnimationFrame(() => { scrollBottom(true); setNewBelow(false) })
      refreshUnread(); refreshConvos()
    } finally {
      setVisaBusy(false)
    }
  }

  /**
   * BEGIN A FRESH CASE IN A THREAD WHOSE CASE WAS DELETED.
   *
   * Owner, 2026-08-19: *"if visa application draft deleted make sure user can apply for new one
   * from chat"*. Deleting a draft removes the `visa_applications` row but leaves
   * `Conversation.visaApplicationId` pointing at it — there is no FK between them (measured), and
   * DELETE does not unbind — so the thread still looks visa-bound and every card action answered
   * 404 for a case that is gone.
   *
   * ⚠️ AN EMPTY BODY IS THE POINT. `/start` with no `listingId` is the storefront's own
   * "traveller has not chosen a product yet" call: it creates the case, binds it, and posts the
   * PICKER card, which is where the visa type gets chosen. Sending a listingId from here would
   * pick on the applicant's behalf.
   *
   * ⚠️ AND IT SELF-HEALS THE DANGLING BINDING, which is why no unbind call is needed here:
   * bindVisaThread rebinds by unbinding first in the SAME transaction (dm-thread.ts), so the dead
   * id is cleared as it claims the new one. The server hands back the conversation it bound —
   * normally this one, and we reload rather than navigate to avoid a pointless route change.
   */
  const startNewVisaCase = async () => {
    if (visaBusy) return
    setVisaBusy(true)
    setVisaResendError(null)
    try {
      const res = await visaPost('/api/visa/applications/start', {})
      if (!res.ok) { setVisaResendError(res.error ?? 'internal_error'); return }
      haptic()
      const nextConversationId = typeof res.data?.conversationId === 'string' ? res.data.conversationId : null
      if (nextConversationId && nextConversationId !== id) { router.push(`/messages/${nextConversationId}`); return }
      await load()
      // ⚠️ RELOAD THE CASE BEFORE RELEASING THE BUTTON. `load()` refreshes the thread, but the
      // chip's "no case" verdict lives in useVisaCase, which only re-runs once the new
      // applicationId reaches it. Waiting here closes the window where the button is enabled again
      // while still believing the case is gone — the double-create two reviewers found, where a
      // second tap mints a second draft and orphans the first.
      await reloadVisaCase()
      requestAnimationFrame(() => { scrollBottom(true); setNewBelow(false) })
      refreshUnread(); refreshConvos()
    } finally {
      setVisaBusy(false)
    }
  }

  // Pay. The body names a PRODUCT and echoes the quote that was on screen — never an amount:
  // the server re-resolves the listing's đồng price, re-issues its own dollar quote, refuses
  // if the two disagree, and charges its own number.
  /**
   * ⛔ HAND THE FINISHED APPLICATION TO THE DESK when this deployment is not the one taking money.
   * eno.vn hosts a licensed partner's visa desk and is not merchant of record, so the checkout card
   * offers no provider — and without this the applicant had a completed form, a consent tick and
   * nothing to press, while the case stayed `draft` and never entered the desk's queue.
   *
   * ⚠️ IT IS THE SAME `/submit` THE PAID PATH REACHES, not a bypass. That route re-checks the
   * pay-before-review gate itself (`visaPaymentsConfig() && !paid_at` → 402), so on a deployment
   * that DOES charge, this cannot skip the fee — it is refused server-side. Both consents ride
   * along because `send_for_review` freezes the applicant's answers exactly as a paid submission
   * does, and the server records both versions.
   */
  const sendVisaToDesk = async (entryDate?: string) => {
    const applicationId = visaInfo?.applicationId
    if (!applicationId || visaBusy) return
    setVisaBusy(true)
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/submit`, {
        action: 'send_for_review', declarationAccepted: true, prefillAuthorized: true,
        // eno.forum quick flow (2026-09-13): the one answer the applicant gives on the send card.
        ...(entryDate ? { intendedEntryDate: entryDate } : {}),
      })
      if (!res.ok) { toast.error(visaErrorCopy(res.error, tr)); return }
      haptic()
      // Re-read both sides: the case status moved, and the desk's acknowledgement lands in the thread.
      await Promise.all([load(), reloadVisaCase()])
      requestAnimationFrame(() => { scrollBottom(true); setNewBelow(false) })
      refreshUnread(); refreshConvos()
    } finally {
      setVisaBusy(false)
    }
  }

  const payVisa = async (provider: 'stripe', quote: VisaQuoteWire) => {
    const applicationId = visaInfo?.applicationId
    const listingId = visaInfo?.product?.listingId
    if (!applicationId || !listingId || visaBusy) return
    setVisaBusy(true)
    let leaving = false
    try {
      const res = await visaPost(`/api/visa/applications/${applicationId}/checkout`, {
        provider, listingId, quote, declarationAccepted: true, prefillAuthorized: true,
      })
      const url = typeof res.data.url === 'string' ? res.data.url : null
      if (res.ok && url) {
        // Leaving for the provider's hosted page — keep the CTA busy so it cannot double-fire.
        leaving = true
        window.location.assign(url)
        return
      }
      toast.error(visaErrorCopy(res.error, tr))
      // The price moved, the desk closed, or an answer went missing: re-read both sides so
      // the card shows what the server is now willing to sell.
      await Promise.all([load(), reloadVisaCase()])
    } finally {
      if (!leaving) setVisaBusy(false)
    }
  }

  // WHICH card is live: the NEWEST visa_step card that speaks for the case this thread is
  // CURRENTLY bound to and is still 'active'. Everything above it — and every card left
  // behind by a previous case (a repeat applicant rebinds the thread) — is history, and
  // history is never a prompt. An admin takeover silences the step cards entirely.
  const liveVisaStepId = useMemo(() => {
    if (!thread || !visaInfo || visaInfo.mode === 'admin') return null
    for (let i = thread.messages.length - 1; i >= 0; i--) {
      const m = thread.messages[i]
      const meta = parseVisaStepMeta(m.kind, m.meta)
      if (!meta) continue
      // Both editions run a SHORT flow: a step 2-4 card a long-flow draft left behind is history, never a live form.
      if (meta.step !== 1) continue
      return meta.state === 'active' && meta.applicationId === visaInfo.applicationId ? m.id : null
    }
    return null
  }, [thread, visaInfo])

  // WHICH picker is live — same rule as the step cards: newest 'active' picker for the
  // bound case, silenced by an admin takeover (a human is driving; the wizard's step-0
  // question would talk over them exactly like a step card would).
  const liveVisaPickerId = useMemo(() => {
    if (!thread || !visaInfo || visaInfo.mode === 'admin') return null
    for (let i = thread.messages.length - 1; i >= 0; i--) {
      const m = thread.messages[i]
      const meta = parseVisaPickerMeta(m.kind, m.meta)
      if (!meta) continue
      return meta.state === 'active' && meta.applicationId === visaInfo.applicationId ? m.id : null
    }
    return null
  }, [thread, visaInfo])

  // The pay card is deliberately NOT silenced by a takeover: an admin who stepped in still
  // needs the applicant to pay, and this card is the only way to ask.
  const liveVisaCheckoutId = useMemo(() => {
    if (!thread || !visaInfo) return null
    for (let i = thread.messages.length - 1; i >= 0; i--) {
      const m = thread.messages[i]
      const meta = parseVisaCheckoutMeta(m.kind, m.meta)
      if (!meta) continue
      return meta.status === 'unpaid' && meta.applicationId === visaInfo.applicationId ? m.id : null
    }
    return null
  }, [thread, visaInfo])

  /**
   * The running trip wizard's card, read off the SAME array the timeline renders.
   *
   * ⚠️ DERIVED HERE RATHER THAN FETCHED BY THE CHIP, and that is the fix for the owner's 2026-07-28
   * report. The launcher used to ask the server separately whether a wizard was running and hide
   * itself when one was — so a card that had scrolled out of view took the only way back to it with
   * it. Reading the rendered list means the chip is never out of step with what is on screen, and
   * "is there a wizard" stops being two answers that can disagree.
   *
   * Newest-first, matching the server's `activeWizardCard`: one thread has one live card, and if an
   * older build ever left two, both agree on which one is live.
   */
  const liveWizardMessageId = useMemo(() => {
    if (!thread) return null
    for (let i = thread.messages.length - 1; i >= 0; i--) {
      const m = thread.messages[i]
      if (m.kind === 'trip_step' && tripField(m.meta, 'state') === 'active') return m.id
    }
    return null
  }, [thread])

  const askingPrice = thread?.listing?.price && thread.listing.price > 0 ? thread.listing.price : null
  const sliderOffer = askingPrice ? Math.round(askingPrice * (1 - offerPct / 100)) : null
  const submitOffer = () => {
    // Not before the thread is here (canSend) — the slider prices off its listing.
    if (!canSend) return
    // counterMode → the typed amount; otherwise the slider wins when the listing has a price.
    const n = counterMode || sliderOffer === null ? Number(offerInput.replace(/\D/g, '')) : sliderOffer
    if (n > 0) { sendOffer(n); setShowOffer(false); setOfferInput(''); setCounterMode(false) }
  }

  // "+000" chip: append three zeros (the ×1,000 VND shortcut) to the current amount.
  const addThousand = () => setOfferInput((v) => {
    const d = v.replace(/\D/g, '')
    if (!d) return v
    return groupVnd((d + '000').slice(0, 12), locale)
  })

  // Opening the offer composer disarms the concierge — one composer, one meaning (the
  // mirror of toggleConcierge closing the offer composer).
  // ⚠️ DROPS AN ARMED REPLY. An offer is a structured message with no place for a quote, and the
  // chip is hidden in offer mode — leaving it armed would silently re-attach it to the next TEXT
  // message the user sent, long after they had forgotten about it.
  const toggleOffer = () => { setShowOffer((s) => !s); setOfferInput(''); setOfferPct(10); setCounterMode(false); setConciergeArmed(false); armReply(null) }

  // Quick-reply chip → INSERT into the composer (never auto-send), cursor at the
  // end so partial templates ("Can meet in ") are completed in one motion.
  const insertQuickReply = (t: string) => {
    setShowOffer(false); setCounterMode(false)
    // REPLACE the composer content — each chip is a complete reply, and appending
    // turned two taps into garbage ("Can meet in Let me think about it"). Last tap
    // wins; anything half-typed is superseded deliberately by the tap.
    setText(t)                       // keep parent state + send-button styling in sync
    // insert() focuses SYNCHRONOUSLY inside the tap gesture (iOS only opens the keyboard
    // for focus in the same call stack as the touch) and drops the caret at the end.
    composerRef.current?.insert(t)
  }

  // Seller-only "Let me think about it" chip appears while the buyer's latest
  // message is a still-pending offer.
  const lastTheirs = thread ? [...thread.messages].reverse().find((m) => !m.mine) : undefined
  const hasPendingBuyerOffer = !!lastTheirs && lastTheirs.kind === 'offer' && lastTheirs.offerStatus === 'pending'

  /**
   * THE ACCEPTED OFFER — the moment this thread agreed a number.
   *
   * ⚠️ READ OFF THE SAME ARRAY THE TIMELINE RENDERS, never a second fetch, for the same reason
   * `liveWizardMessageId` is: two answers to "did this deal close?" can disagree, and the one
   * that would be wrong is the one nobody is looking at. Everything hanging off this moment —
   * the buyer's review prompt and the safety line under the card — then moves together.
   *
   * Newest-first, matching the other live-card derivations above. The server allows only ONE
   * accepted offer per thread (actOnOffer counts before it claims), but threads that predate
   * that check can hold two at different prices, and the deal that stands is the last one.
   */
  const acceptedOfferId = useMemo(() => {
    const msgs = thread?.messages ?? []
    for (let i = msgs.length - 1; i >= 0; i--) {
      const m = msgs[i]
      if (m.kind === 'offer' && m.offerStatus === 'accepted') return m.id
    }
    return null
  }, [thread])

  /**
   * The trade loop's BUYER half (sale-questions.tsx): the seller named this person as who bought something,
   * and the notification + push that sent them brought them HERE — so this is where they answer. Only the
   * buyer side (`=== false`, never a cached thread that does not say), only a marketplace listing thread
   * with a seller identity: never a support thread (no listing), the rental desk (no seller id), or the
   * visa / trip desk (the server never asks there either), and never a thread a block has CLOSED (gate
   * `ugc-safety` — the server lists nothing across a block). The server re-checks all of it.
   */
  const askBuyerAboutSales = !!thread && thread.iAmSeller === false && !!thread.listing && !!thread.counterpart.sellerId &&
    thread.kind !== 'visa' && thread.kind !== 'itinerary' && !thread.closed
  // Buyer-side review prompt: the deal closed (the seller named this buyer as the one they sold to — the server's
  // `mayReviewSale`, never "the listing is sold", which offered the card to everyone who had asked about it — OR an offer
  // here was accepted and the server's `mayReviewOffer` lets it count; a missing flag is a no, and a "No, I did not"
  // given in this visit closes the card) and this conversation hasn't produced a review yet — and, where this thread can carry the
  // seller's "did you buy this?", it is KNOWN that none is waiting (`saleQuestionState === 'none'`): one card
  // at a time, the question first, and nothing assumed while the lookup is out or has failed. Never in a thread
  // a block has closed (`ugc-safety`) — where `askBuyerAboutSales` is false and would otherwise let it through.
  const hasAcceptedOffer = !!acceptedOfferId
  const declinedHere = !!saleAnswer && saleAnswer.status === 'declined' && saleAnswer.conversationId === thread?.id &&
    saleAnswer.listingId === thread?.listing?.id
  // …OR the seller confirmed a rental / lesson / service here (`mayReviewService` — the server's mayReviewServiceDeal); the
  // card then asks "did you…?" first (ReviewPrompt `dealKind`).
  const serviceReview = thread?.mayReviewService === true
  const reviewableDeal = !declinedHere && (thread?.mayReviewSale === true || (hasAcceptedOffer && thread?.mayReviewOffer === true) || serviceReview)
  const showReviewPrompt = !!thread && !thread.iAmSeller && !thread.hasReviewed && !!thread.counterpart.sellerId &&
    reviewableDeal && (!askBuyerAboutSales || saleQuestionState === 'none')
  // ⚠️ NOT gated by a block, on purpose (runbook §6, R3): a seller who could close the thread could otherwise veto the
  // buyer's post-sale review. The block hides the sale QUESTION (askBuyerAboutSales), never the review card.
  /**
   * B (owner 2026-12-08) — the buyer's "I bought this": only while the server offers it, no other card is open (the review
   * card, the seller's "did you buy this?"), no accepted offer (its review card is the way in), the chat is open, and both
   * people have written here — the seller's confirm needs it (SERVICE_DEAL's thresholds; the route refuses otherwise).
   */
  const dealTalk = (mine: boolean) => (thread?.messages ?? []).filter((m) => m.mine === mine && !m.deleted && !m.pending && !m.failed &&
    (!m.kind || m.kind === 'text' || m.kind === 'offer')).length
  const showDealRequest = !!thread && !thread.iAmSeller && thread.dealRequest === 'available' && !!thread.dealKind && !!thread.listing && dealAskDismissedFor !== thread.id &&
    thread.kind === 'listing' && !thread.closed && !showReviewPrompt && !hasAcceptedOffer && !declinedHere &&
    (!askBuyerAboutSales || saleQuestionState === 'none') &&
    dealTalk(true) >= SERVICE_DEAL.MIN_BUYER_MESSAGES && dealTalk(false) >= SERVICE_DEAL.MIN_SELLER_MESSAGES
  /**
   * A (owner 2026-12-08) — "Chatted with this seller": the server's one-time answer (`mayReviewChat`, chat-review.ts), and only
   * while no stronger card is open — the review card, the seller's "did you buy this?", B's "I bought this" (✕ it, and this
   * one may follow) — nor a request waiting on the seller, an accepted offer, a "No" here, or a closed chat. Lowest of all.
   */
  const showChatReview = !!thread && !thread.iAmSeller && thread.mayReviewChat === true && !thread.hasReviewed && !!thread.counterpart.sellerId &&
    thread.kind === 'listing' && !thread.closed && !showReviewPrompt && !showDealRequest && thread.dealRequest !== 'pending' &&
    thread.mayReviewService !== true && !hasAcceptedOffer && !declinedHere && (!askBuyerAboutSales || saleQuestionState === 'none')

  // Safety interjections — pure render-time, no fetch/send involvement. THREE moments now:
  // the thread's first breath, the first off-platform lure, and the moment a price is agreed.
  // First-contact hint: I haven't spoken yet (or the thread barely started).
  // Genuine thread STARTS only — an old unanswered thread (buyer wrote 10 messages
  // weeks ago, seller never replied) is not a 'first chat' and the copy would lie.
  //
  // ⚠️ THE ACCEPTED-OFFER LINE WINS OVER THIS ONE — that is what `!acceptedOfferId` is for.
  // Both notes end on the SAME sentence ("Meet in public, inspect, then pay."), so running both
  // prints one instruction twice on one screen; and "First chat" has stopped being true the
  // moment a number was agreed, so this is also the note that would be lying. The later moment
  // is the one the sentence is about, and it is anchored to the card rather than to the top of
  // a scroller, so it is the one that gets read.
  //
  // The overlap is narrow but real, and it does NOT close itself: accepting posts a "✅ …" line
  // authored by the acceptor, which alone would falsify `!some(m => m.mine)` — except actOffer
  // flips offerStatus OPTIMISTICALLY, so there is a live frame (and, on a dropped response, far
  // longer) where the acceptance is on screen and the confirmation message is not. Deriving the
  // suppression from the rendered array closes that frame instead of trusting a message to land.
  const showFirstContactNote = !!thread && !acceptedOfferId && thread.messages.length <= 3 && !thread.messages.some((m) => m.mine)
  // Off-platform lure: anchor ONE warning under the first suspicious incoming message.
  const offPlatformWarnId = thread ? findOffPlatformMessageId(thread.messages) : null
  // Payment / deposit lure (transfer, deposit, account number, OTP): same contract — incoming only,
  // ONE anchor. The advice follows what is being paid for (paymentLureKind).
  // ⛔ ONLY THE PAYER IS WARNED — the BUYER side (`iAmSeller === false`: the tenant, the buyer, the candidate),
  // about what the SELLER writes. A landlord whose tenant writes "mình đặt cọc nhé", or a seller whose buyer
  // says "chuyển khoản nhé", is being offered money, not asked for it: the warning was for the other side.
  // Explicitly false, never "not true": a payload that does not say which side this is gets no warning.
  const paymentLureWarnId = thread && thread.iAmSeller === false ? findPaymentLureMessageId(thread.messages) : null

  // 'ĐÃ XEM / ĐÃ GỬI' (inbox-07) — under my NEWEST message only, once the server has it, and 'Đã xem' only for
  // a message the server's read could vouch for (created by `seenAsOf`). The rule is src/lib/chat-seen.ts.
  const receipt = thread ? seenReceipt(thread.messages, thread.counterpartSeen, thread.seenAsOf) : null

  /**
   * THE ITEM STRIP (inbox-03) — what this chat is about, priced, with the one action each side came for.
   * ⛔ Every gate (the buyer's 'Trả giá', the seller's 'Đã bán', the contact chip and the composer's tag) is
   * decided in ONE place, threadStripGates (src/lib/thread-chrome.ts), where each is documented and tested:
   * 'Trả giá' carries the composer's own `negotiable !== false` gate plus a live listing; 'Đã bán' only on an
   * ordinary listing thread (never a desk, a job or a teacher). The revealed number and the "once they
   * reply" hint keep their own row under the strip.
   */
  const { strip: showStrip, listingLive, offer: stripOffer, sold: stripSold, contact: stripContact, composerTag, deal: stripDeal } =
    threadStripGates(thread, { contactRevealed: !!contact, showOffer, productThreadStrip: IS_SERVICES })
  const stripTitle = thread?.listing?.title ?? ''
  // A room is rented, not sold: the strip's button, its confirm and its toast use the word its owner would.
  const stripRental = thread?.listing?.categorySlug === 'rentals'
  // The inbox list (already in memory: it is the left pane / the page we came from) says this thread has NO
  // listing — support or the rental desk — so its loading state paints no item-strip placeholder. Unknown
  // (no row, or an older cached row without `listingId`) keeps the placeholder.
  const knownListingless = !thread && !!convos?.some((c) => c.id === id && c.listingId === null)
  // The same POST MarkSoldPrompt makes. Confirmed first (the strip's AlertDialog — ui/alert-dialog, the
  // canon's confirm, never window.confirm): this button sits on every seller thread, not just after an
  // accepted offer, so a stray tap must not take the listing off sale.
  // ⛔ A REFUSED POST IS UNDONE HERE, not left to the reconcile: on the same bad connection that refetch can
  // fail too, and the strip would keep saying "Sold" about a listing that is still on sale. The rollback
  // restores the status from before the tap — only if nothing newer has replaced the optimistic one — and
  // the refetch in `finally` still repaints whatever the server holds.
  const markSoldFromStrip = async () => {
    const l = thread?.listing
    if (!l || markingSold) return
    const before = l.status
    setMarkingSold(true)
    haptic(18)
    setThread((t) => (t && t.listing ? { ...t, listing: { ...t.listing, status: 'sold' } } : t))
    try {
      const res = await fetch(`/api/listings/${l.id}/status`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ status: 'sold' }),
      })
      if (!res.ok) throw new Error('status_failed')
      toast.success(l.categorySlug === 'rentals' ? tr('Marked as rented', 'Đã đánh dấu là đã cho thuê') : tr('Marked as sold', 'Đã đánh dấu là đã bán'))
    } catch {
      setThread((t) => (t && t.listing && t.listing.id === l.id && t.listing.status === 'sold' ? { ...t, listing: { ...t.listing, status: before } } : t))
      toast.error(l.categorySlug === 'rentals' ? tr('Could not mark as rented — please try again.', 'Chưa đánh dấu được — vui lòng thử lại.') : tr('Could not mark as sold — please try again.', 'Chưa đánh dấu được — vui lòng thử lại.'))
    } finally {
      setMarkingSold(false)
      void load()
    }
  }

  /**
   * THE SERVICE-DEAL CONTROL (src/lib/service-deal.ts, owner 2026-11-11) — the SELLER says the rental / lesson / service
   * in this thread happened, which opens the buyer's review card (after their own "did you…?"). It EXTENDS the strip's
   * existing seller slot, never a new row: on a live rental / service listing the 'Đã cho thuê' / 'Đã bán' pill becomes a
   * menu (confirm, then the old mark-rented item, unchanged); on a teacher thread, or a listing already rented, it is a
   * single pill in the same slot. The undo ('Rút lại xác nhận') exists only for the 10 minutes after the confirm
   * (`withdrawUntil`, the server's — spec v3 A2) — after that the confirmation stands, and only then can the buyer review.
   * ⛔ A DECLINED deal (spec v3 A8) keeps the slot but holds only the line "{name} said this didn't happen" — nothing to
   * tap, no other fact about the buyer.
   * markSoldFromStrip's discipline: an optimistic flip, a rollback on refusal (only if nothing newer replaced it), the
   * refusal's own words in a toast, and load() to reconcile.
   */
  const dealKindShown: DealKind = thread?.deal?.kind ?? 'service'
  /** B: the buyer asked ("I bought this — please confirm") and nothing stands yet — the confirm is a pill, not a menu item. */
  const dealAsked = thread?.deal?.state === 'none' && thread.deal.requested === true
  const dealCanUndo = thread?.deal?.state === 'confirmed' && !!thread.deal.withdrawUntil && Date.parse(thread.deal.withdrawUntil) > Date.now()
  const dealName = thread?.counterpart.name ?? ''
  const dealDeclined = thread?.deal?.state === 'declined'
  /** A8 — the declined slot's whole content. A replacer FUNCTION: a name with `$&` in it is not a pattern. */
  const dealDeclinedLine = tr('{name} said this didn’t happen', '{name} cho biết việc này không diễn ra').replace('{name}', () => dealName)
  /** The pill's full label — its accessible name at every width ('Xác nhận' alone is the visible word below sm). */
  const dealPillLabel = dealKindShown === 'rental' ? tr('Confirm rental', 'Xác nhận đã cho thuê')
    : dealKindShown === 'purchase' ? tr('Confirm sale', 'Xác nhận đã bán')
    : dealKindShown === 'lesson' ? tr('Confirm lesson', 'Xác nhận buổi học')
    : tr('Confirm service', 'Xác nhận dịch vụ')
  /** The menu item on a live listing. A replacer FUNCTION: a name with `$&` in it is not a pattern. */
  const dealMenuLabel = (dealKindShown === 'rental' ? tr('Confirm {name} rented it', 'Xác nhận {name} đã thuê')
    : dealKindShown === 'purchase' ? tr('Confirm {name} bought it', 'Xác nhận {name} đã mua')
    : dealKindShown === 'lesson' ? tr('Confirm lesson', 'Xác nhận buổi học')
    : tr('Confirm the service for {name}', 'Xác nhận đã cung cấp dịch vụ cho {name}')).replace('{name}', () => dealName)
  const openDealDialog = (mode: 'confirm' | 'withdraw') => {
    const l = thread?.listing
    if (!thread || !l || !thread.deal) return
    setDealDialog({ mode, threadId: thread.id, listingId: l.id, title: l.title, name: thread.counterpart.name ?? '', kind: thread.deal.kind, confirmsLeft: thread.deal.confirmsLeft })
    setDealDialogOpen(true)
  }
  const dealRefusalCopy = (code: string | undefined, name: string, mode: 'confirm' | 'withdraw'): string => {
    const named = (s: string) => s.replace('{name}', () => name)
    switch (code) {
      case 'too_few_messages': return named(tr('Chat with {name} here first — you can confirm once you have both written in this chat.', 'Hãy nhắn tin với {name} tại đây trước — bạn có thể xác nhận khi cả hai đã nhắn trong cuộc trò chuyện này.'))
      // Generic on purpose (the server's too): never the other person's account age, phone or standing.
      case 'not_yet_confirmable': return tr("This can't be confirmed yet — please try again later.", 'Hiện chưa thể xác nhận — vui lòng thử lại sau.')
      case 'confirm_cap': return tr('You have confirmed a lot in the last 24 hours — please try again later.', 'Bạn đã xác nhận nhiều lần trong 24 giờ qua — vui lòng thử lại sau.')
      case 'confirm_budget_spent': return tr("This chat can't be confirmed again.", 'Không thể xác nhận lại cuộc trò chuyện này.')
      case 'already_reviewed': return named(tr('{name} has already reviewed you, so this can no longer change.', '{name} đã đánh giá bạn nên không thể thay đổi nữa.'))
      case 'deal_declined': return named(tr('{name} said this didn’t happen, so it can’t be confirmed again.', '{name} cho biết việc này không diễn ra nên không thể xác nhận nữa.'))
      case 'blocked': return tr('This conversation is closed.', 'Cuộc trò chuyện này đã đóng.')
      case 'withdraw_window_closed': return tr('The time to undo has passed. To have it removed, report this chat.', 'Đã hết thời gian rút lại. Để gỡ bỏ, hãy báo cáo cuộc trò chuyện này.')
      case 'listing_changed': return tr('This chat is now about another listing — please try again.', 'Cuộc trò chuyện này giờ về một tin khác — vui lòng thử lại.')
      case 'rate_limited': return tr('Too many requests — please try again shortly.', 'Quá nhiều yêu cầu — vui lòng thử lại sau.')
      // Refusals that asking again cannot change get their own words, never "try again" (opus, round 3).
      case 'not_reviewable': return tr("This listing can't take a confirmation now.", 'Tin đăng này hiện không thể xác nhận.')
      case 'migration_pending': return tr("Confirmations aren't available yet.", 'Tính năng xác nhận chưa sẵn sàng.')
      case 'buyer_is_seller': return tr("You can't confirm a deal with yourself.", 'Bạn không thể tự xác nhận với chính mình.')
      case 'not_confirmed': return tr('There is no confirmation to undo.', 'Không có xác nhận nào để rút lại.')
      default: return mode === 'confirm'
        ? tr('Could not confirm — please try again.', 'Chưa xác nhận được — vui lòng thử lại.')
        : tr('Could not withdraw — please try again.', 'Chưa rút lại được — vui lòng thử lại.')
    }
  }
  const actOnDeal = async () => {
    const d = dealDialog
    if (!d || dealBusy) return
    setDealDialogOpen(false)
    setDealBusy(true)
    haptic(18)
    const before = thread?.id === d.threadId ? thread.deal ?? null : null
    const optimistic = d.mode === 'confirm'
      ? { kind: d.kind, state: 'confirmed' as const, confirmsLeft: Math.max(0, d.confirmsLeft - 1), withdrawUntil: new Date(Date.now() + 10 * 60_000).toISOString() }
      : { kind: d.kind, state: 'none' as const, confirmsLeft: d.confirmsLeft }
    setThread((t) => (t && t.id === d.threadId && t.deal ? { ...t, deal: optimistic } : t))
    try {
      const res = await fetch(`/api/conversations/${d.threadId}/deal`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(d.mode === 'confirm' ? { action: 'confirm', listingId: d.listingId } : { action: 'withdraw' }),
      })
      if (!res.ok) {
        const code = (await res.json().catch(() => null))?.error as string | undefined
        throw Object.assign(new Error('deal_failed'), { code })
      }
      toast.success(d.mode === 'withdraw'
        ? tr('Confirmation withdrawn', 'Đã rút lại xác nhận')
        // A2: the review opens only once the 10-minute undo has closed — the toast says when, never "now".
        : (d.kind === 'rental' ? tr('Rental confirmed — {name} can review you in 10 minutes', 'Đã xác nhận cho thuê — {name} có thể đánh giá bạn sau 10 phút')
          : d.kind === 'purchase' ? tr('Sale confirmed — {name} can review you in 10 minutes', 'Đã xác nhận bán — {name} có thể đánh giá bạn sau 10 phút')
          : d.kind === 'lesson' ? tr('Lesson confirmed — {name} can review you in 10 minutes', 'Đã xác nhận buổi học — {name} có thể đánh giá bạn sau 10 phút')
          : tr('Service confirmed — {name} can review you in 10 minutes', 'Đã xác nhận dịch vụ — {name} có thể đánh giá bạn sau 10 phút')).replace('{name}', () => d.name))
    } catch (e) {
      setThread((t) => (t && t.id === d.threadId && t.deal === optimistic ? { ...t, deal: before } : t))
      toast.error(dealRefusalCopy((e as { code?: string }).code, d.name, d.mode))
    } finally {
      setDealBusy(false)
      if (idRef.current === d.threadId) void load()
    }
  }

  /**
   * "Send Buy now" — the shop's side posts the "Buy now" button again (owner 2026-11-23: "the admin can resurface buy now button
   * which will take into affeliate link"). POST /api/conversations/[id]/buy-now writes the fixed line; the reload shows it.
   */
  const sendBuyNow = async () => {
    const tid = thread?.id
    if (!tid) return
    try {
      const res = await fetch(`/api/conversations/${tid}/buy-now`, { method: 'POST' })
      if (!res.ok) throw new Error('buy_now_failed')
    } catch {
      toast.error(tr('Could not send — please try again.', 'Chưa gửi được — vui lòng thử lại.'))
    } finally {
      if (idRef.current === tid) await load()
    }
  }

  /**
   * B6 — "WHO BOUGHT IT?" (mark-sold-flow.tsx) on a SALE, from three doors: the strip's 'Đã bán', the
   * "Deal! Mark as sold?" chip and the post-accept prompt. Anything else (a rental, a service…) keeps the
   * AlertDialog above (soldSheetApplies says why). The doors open only on a live listing (`stripSold`).
   */
  const soldSheetFits = !!thread?.iAmSeller && thread.kind === 'listing' && !!thread.listing &&
    soldSheetApplies({ listingType: thread.listing.listingType, categorySlug: thread.listing.categorySlug })
  // The deal this thread agreed, only while it still stands for the listing shown NOW (src/lib/thread-deal.ts —
  // an accepted offer survives a retarget to another listing). It shows the chip and pre-fills "Agreed price".
  const deal = thread ? standingDeal(thread.messages, thread.listing, !!thread.iAmSeller, (offerId) => offerChoices.has(offerId)) : null
  // ...and not while the one-time prompt under that very card is up: the same question, once.
  const dealChip = stripSold && soldSheetFits && !!deal && justAcceptedId !== deal.offerId
  /**
   * ⚠️ THE SHEET WORKS ON A SNAPSHOT TAKEN AT THE TAP (`soldSheet`: thread, listing, agreed price), never on
   * the live thread. The 15s poll can retarget this thread to another listing while the sheet is open (the
   * buyer asked about a second item), and a buyer's new message ends the standing deal; reading either live
   * would file the sale against an item the seller never chose, or move the price under their eyes. The
   * snapshot also keeps the sheet MOUNTED through its own optimistic flip to 'sold', which closes every
   * door, and its key gives every sale its own sheet, so a write still out for an earlier one cannot land
   * in this one.
   */
  // `agreed` overrides the standing deal's amount: the post-accept prompt knows ITS offer, and opens before the
  // server has confirmed the answer — when `deal` still (deliberately) reads that offer as unconfirmed.
  // ⚠️ `hasDeal` DECIDES WHETHER THE THREAD'S BUYER IS PRE-PICKED (B6 review). Opening the sheet from someone's
  // chat is not evidence they bought it — the strip's 'Đã bán' is there in every seller thread. Only a deal
  // that still stands for this listing (`deal`), or the offer the seller has just accepted (the prompt under
  // it, which passes `agreed`), is; anything else opens with nobody picked.
  const openSoldSheet = (agreed?: number | null) => {
    const l = thread?.listing
    if (!thread || !l) return
    setSoldSheet({ threadId: thread.id, listing: { id: l.id, title: l.title, price: l.price ?? 0, currency: l.currency || '₫' }, agreed: agreed !== undefined ? agreed : deal?.amount ?? null, hasDeal: agreed !== undefined || !!deal })
    setSoldSheetOpen(true)
  }
  // The sheet's write: markSoldFromStrip's optimism and rollback, through POST /sold so the buyer rides
  // along (same setStatusCore transition as /status, plus the attribution). The sheet owns the telling —
  // spinner, inline error, success toast — so nothing is toasted here. Both flips touch the strip only while
  // it still shows the listing being sold, and the reconcile read only runs while this is still the thread.
  const writeSale = async (sale: MarkSoldRequest): Promise<boolean> => {
    const s = soldSheet
    if (!s) return false
    const target = s.listing
    const before = thread?.listing?.id === target.id ? thread.listing.status : undefined
    setThread((t) => (t && t.listing && t.listing.id === target.id ? { ...t, listing: { ...t.listing, status: 'sold' } } : t))
    try {
      const res = await fetch(`/api/listings/${target.id}/sold`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(sale),
      })
      if (!res.ok) throw new Error('sold_failed')
      return true
    } catch {
      setThread((t) => (t && t.listing && t.listing.id === target.id && t.listing.status === 'sold' ? { ...t, listing: { ...t.listing, status: before } } : t))
      return false
    } finally {
      if (idRef.current === s.threadId) void load()
    }
  }

  // The guest and not-found states' own bar, phones only: below lg a conversation thread has no site header
  // (messages/messages-shell.tsx), so without it those screens had no way out but the OS back gesture. Same box as
  // the thread header (THREAD_HEADER_CLASS: the status-bar inset), same safe Back.
  const bareHeader = (
    <div className={cn(THREAD_HEADER_CLASS, 'lg:hidden')}>
      <Link href="/messages" onClick={onBack} aria-label={tr('Back', 'Quay lại')} className="text-muted-foreground hover:text-accent-foreground relative tap-44"><ChevronLeft className="h-6 w-6" strokeWidth={STROKE_NAV} aria-hidden /></Link>
      <span className="min-w-0 truncate text-sm font-bold text-foreground">{tr('Messages', 'Tin nhắn')}</span>
    </div>
  )

  // The read-trouble notice (see readTrouble), drawn in the message list in place of the skeleton bubbles.
  const troubleShown = !thread && readTrouble?.id === id ? readTrouble : null

  return (
    <div className="flex h-full w-full flex-col bg-background">
      {!loading && !user ? (
        <>
          {bareHeader}
          <div className="flex flex-1 items-center justify-center px-3">
            <div className="rounded-2xl bg-popover p-8 text-center shadow-pop">
              <p className="text-sm text-muted-foreground">{tr('Sign in to view this conversation.', 'Đăng nhập để xem cuộc trò chuyện này.')}</p>
              <div className="mt-4"><SignInPrompt /></div>
            </div>
          </div>
        </>
      ) : notFound ? (
        <>
          {bareHeader}
          <div className="flex flex-1 items-center justify-center px-3">
            <p className="text-sm text-muted-foreground">{tr('Conversation not found.', 'Không tìm thấy cuộc trò chuyện.')}</p>
          </div>
        </>
      ) : (
        <div className="flex h-full w-full flex-col overflow-hidden">
          {/* Thread header (back arrow only on mobile — the list is always shown on desktop)
              ⚠️ BELOW lg THIS IS THE TOP OF THE SCREEN NOW (inbox-01): messages/messages-shell.tsx drops the site
              header on a conversation thread, so this header owns the status-bar inset — THREAD_HEADER_CLASS
              (src/lib/thread-chrome.ts says how, and why there is no `:has()`), the same box loading.tsx and
              the guest / not-found bar above wear, so swapping between them never moves on native. */}
          <div className={THREAD_HEADER_CLASS}>
            {/* POPS the thread off the stack (see src/lib/safe-back.ts) and only pushes
                /messages when there's nothing to pop — a push-notification tap, a shared
                link, a cold native start. Pushing unconditionally used to grow the stack,
                so the next hardware-back / edge-swipe re-entered the thread just left. */}
            {/* Back = nav chrome: h-6 at the platform weight (STROKE_NAV), the same box +
                stroke as section-header's back chevron so every "go back" is one glyph. */}
            <Link href="/messages" onClick={onBack} aria-label={tr('Back', 'Quay lại')} className="text-muted-foreground hover:text-accent-foreground lg:hidden relative tap-44"><ChevronLeft className="h-6 w-6" strokeWidth={STROKE_NAV} aria-hidden /></Link>
            <Avatar name={thread?.counterpart.name} url={thread?.counterpart.avatarUrl} color={thread?.counterpart.avatarColor} size="sm" />
            <div className="min-w-0 flex-1 cursor-pointer">
              {thread?.counterpart.sellerId && thread.counterpart.storefront !== false ? (
                <Link href={`/sellers/${thread.counterpart.sellerId}`} className="block truncate text-sm font-bold text-foreground hover:underline lg:text-base">{thread.counterpart.name}</Link>
              ) : (
                <div className="truncate text-sm font-bold text-foreground lg:text-base">{thread?.counterpart.name || '…'}</div>
              )}
              {/* ONE subtitle line: the trust chip and the presence ("Hoạt động hôm nay") share it, and
                  the listing title moved down into the item strip below (inbox-01/03). */}
              {/* Uncached → the same trust-line placeholder loading.tsx paints, so the swap keeps its height. */}
              {!thread && <div aria-hidden className="mt-1"><Skeleton className="h-2.5 w-24" /></div>}
              {thread?.counterpart.trust && (
                <div className="mt-0.5">
                  <TrustMeta
                    singleLine
                    // A partner seller, read by its buyer: the partner plate where the score was — a partner carries no trust score on
                    // any surface (owner, 2026-09-30), and /partners names the chat header (2026-11-07 audit).
                    partner={thread.sellerIsPartner === true && !thread.iAmSeller}
                    trustScore={thread.counterpart.trust.trustScore}
                    trustTier={thread.counterpart.trust.trustTier}
                    memberSinceYear={thread.counterpart.trust.memberSinceYear}
                    isNew={thread.counterpart.trust.isNew}
                    responseBucket={{ key: null, en: '', vi: '' }}
                    lastSeenDay={thread.counterpart.trust.lastSeenDay}
                  />
                </div>
              )}
            </div>
            {/* In-app calls (src/components/calls/call-buttons.tsx): renders nothing unless calls are on for this
                person and this thread can carry one (the server's rule, eligibility.ts — a listing chat, or one with
                eno's rental / jobs desk), never on a visa or itinerary thread, never once closed. */}
            {thread && thread.kind !== 'visa' && thread.kind !== 'itinerary' && !thread.closed && (
              <CallButtons
                conversationId={thread.id}
                peer={{ name: thread.counterpart.name ?? null, avatarUrl: thread.counterpart.avatarUrl ?? null }}
                listing={thread.listing ? { id: thread.listing.id, title: thread.listing.title } : null}
              />
            )}
            {/* Report this conversation (harassment / scam in chat) — the report links
                the thread so an admin can read the exchange. */}
            {thread && <ReportButton conversationId={thread.id} className="shrink-0" />}
            {/* Block (App Store gate `ugc-safety`, renders nothing while it is off). Only on a thread with a
                listing, and not on the e-Visa / trip desk — the other side there is the eno team, which the
                API refuses to block anyway (cannot_block_staff). */}
            {thread?.listing && thread.kind !== 'visa' && thread.kind !== 'itinerary' && thread.closed !== 'you_blocked' && <BlockUserButton conversationId={thread.id} name={thread.counterpart.name} className="shrink-0" onBlocked={() => router.push('/messages')} />}
          </div>

          {/* THE ITEM STRIP (inbox-03; the gates are documented where they are computed, above). Hidden on a
              listing-less thread (support, the rental desk), where there is no item to show. While an
              uncached thread loads, the placeholder loading.tsx also paints — EXCEPT for a thread the inbox
              list already knows has no listing, where a 56px row would only appear to vanish. */}
          {!thread && !knownListingless && <ThreadStripSkeleton />}
          {thread?.listing && showStrip && (
            <div data-item-strip="" className="flex items-center gap-2 border-t border-border bg-background px-4 py-2">
              <Link href={`/listings/${thread.listing.id}`} className="flex min-w-0 flex-1 items-center gap-2.5 rounded-lg">
                {thread.listing.image ? (
                  <Image
                    src={thread.listing.image}
                    alt=""
                    width={40}
                    height={40}
                    quality={60}
                    unoptimized={!isListingImageUrl(thread.listing.image) || isMockImageUrl(thread.listing.image)}
                    className="h-10 w-10 shrink-0 rounded-lg bg-tint object-cover"
                  />
                ) : (
                  <span aria-hidden className="h-10 w-10 shrink-0 rounded-lg bg-tint" />
                )}
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs font-semibold text-foreground">{thread.listing.title}</span>
                  <span className="flex min-w-0 items-center gap-1.5 overflow-hidden">
                    {/* No price on a teacher profile: it carries none, and Price would print "Free". */}
                    {typeof thread.listing.price === 'number' && thread.listing.listingType !== TEACHER_LISTING_TYPE && (
                      <Price
                        price={thread.listing.price}
                        currency={thread.listing.currency || '₫'}
                        priceUnit={thread.listing.priceUnit || 'VND'}
                        listingType={thread.listing.listingType}
                        native
                        compact
                        dual={false}
                        className="truncate text-xs font-bold"
                      />
                    )}
                    {!listingLive && (
                      <Badge variant="neutral" size="sm" className="shrink-0">
                        {thread.listing.status === 'sold' ? tr('Sold', 'Đã bán') : tr('No longer listed', 'Ngừng đăng')}
                      </Badge>
                    )}
                  </span>
                </span>
              </Link>
              {/* ⚠️ BELOW sm THE STRIP'S TITLE + PRICE COME FIRST. Beside the item, the plan's 'Lấy số · Zalo /
                  WhatsApp' and the English "Make an offer" left the title column ~42px at 360. So on a phone the
                  contact chip is the phone glyph alone — its full label stays as screen-reader text
                  (`max-sm:sr-only`), so its accessible name never changes — and the offer reads "Offer" in English
                  ('Trả giá' either way). No native `title=` (design-language §5). */}
              {stripContact && (
                <Button
                  variant="bare"
                  size="none"
                  onClick={requestContact}
                  disabled={revealing}
                  className="relative shrink-0 gap-1.5 rounded-full border border-line-strong px-3 py-1.5 text-xs font-semibold text-foreground hover:bg-muted cursor-pointer tap-44 max-sm:px-2"
                >
                  {revealing ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Phone className="h-3.5 w-3.5" />}
                  <span className="max-sm:sr-only">{tr('Request number · Zalo / WhatsApp', 'Lấy số · Zalo / WhatsApp')}</span>
                </Button>
              )}
              {/* Its accessible name is "Make an offer" / 'Trả giá' at every width (the short visible word is
                  aria-hidden) — and never the composer tag's, which reads 'Back to message' while offer mode is on. */}
              {stripOffer && (
                <Button
                  variant="cta"
                  size="none"
                  onClick={toggleOffer}
                  aria-pressed={showOffer}
                  className="relative shrink-0 rounded-full px-3 py-1.5 text-xs cursor-pointer tap-44"
                >
                  <span aria-hidden className="sm:hidden">{tr('Offer', 'Trả giá')}</span>
                  <span className="max-sm:sr-only">{tr('Make an offer', 'Trả giá')}</span>
                </Button>
              )}
              {stripSold && !stripDeal && (
                <Button
                  variant="cta"
                  size="none"
                  onClick={() => (soldSheetFits ? openSoldSheet() : setConfirmSoldOpen(true))}
                  disabled={markingSold}
                  className="relative shrink-0 rounded-full px-3 py-1.5 text-xs cursor-pointer tap-44"
                >
                  {stripRental ? tr('Mark rented', 'Đã cho thuê') : tr('Mark sold', 'Đã bán')}
                </Button>
              )}
              {/* THE SERVICE DEAL ON A LIVE RENTAL / SERVICE LISTING (stripDeal — see actOnDeal): the SAME pill, now the
                  trigger of a Base UI menu (ui/dropdown-menu — a sheet on phones): the confirm (or, for its 10 minutes,
                  the undo), then the old mark-rented item, which opens the old dialog unchanged. Never a new row. */}
              {stripSold && stripDeal && (
                <DropdownMenu>
                  <DropdownMenuTrigger
                    render={
                      <Button
                        ref={stripMenuRef}
                        // One brand CTA in the strip: while a buyer's request waits, the "Confirm sale" pill beside it is the one.
                        variant={dealAsked ? 'outline' : 'cta'}
                        size="none"
                        // `loading`, not disabled: a dialog's Confirm / Withdraw returns focus here while it saves.
                        loading={markingSold || dealBusy}
                        className="relative shrink-0 gap-1 rounded-full px-3 py-1.5 text-xs cursor-pointer tap-44"
                      >
                        {stripRental ? tr('Mark rented', 'Đã cho thuê') : tr('Mark sold', 'Đã bán')}
                        <ChevronDown className="size-3 shrink-0 opacity-80" aria-hidden />
                      </Button>
                    }
                  />
                  <DropdownMenuContent align="end" sideOffset={6} sheetTitle={stripTitle} className="min-w-60">
                    {/* A8: the buyer said it didn't happen — the deal's place in the menu is that line, disabled; no
                        confirm (a declined deal is never confirmed again). */}
                    {dealAsked ? null : dealDeclined ? (
                      <DropdownMenuItem disabled className="rounded-lg">
                        {dealDeclinedLine}
                      </DropdownMenuItem>
                    ) : thread.deal?.state === 'confirmed' ? (
                      dealCanUndo ? (
                        <DropdownMenuItem opensLayer onClick={() => openDealDialog('withdraw')} className="rounded-lg">
                          <Undo2 /> {tr('Withdraw confirmation', 'Rút lại xác nhận')}
                        </DropdownMenuItem>
                      ) : (
                        <DropdownMenuItem disabled className="rounded-lg">
                          <Check /> {tr('Confirmed', 'Đã xác nhận')}
                        </DropdownMenuItem>
                      )
                    ) : (
                      <DropdownMenuItem opensLayer onClick={() => openDealDialog('confirm')} className="rounded-lg">
                        <Check /> {dealMenuLabel}
                      </DropdownMenuItem>
                    )}
                    <DropdownMenuItem opensLayer onClick={() => (soldSheetFits ? openSoldSheet() : setConfirmSoldOpen(true))} className="rounded-lg">
                      {stripRental ? tr('Mark as rented', 'Đánh dấu đã cho thuê') : tr('Mark as sold', 'Đánh dấu đã bán')}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              )}
              {/* …AND IN THE SAME SLOT WHEN THERE IS NO 'Đã bán': a teacher thread (the sold gate excludes teachers), or a
                  rental / service already rented or hidden. One pill: 'Xác nhận' below sm, its full label as the accessible
                  name at every width (the offer pill's pattern); 'Đã xác nhận' once confirmed — a button only while the
                  undo is open. A8: once the buyer declined, the slot holds only the line "{name} said this didn't
                  happen" — plain text, nothing to tap. */}
              {(!stripSold || dealAsked) && stripDeal && (dealDeclined ? (
                <span className="line-clamp-2 min-w-0 max-w-48 shrink text-xs leading-tight text-muted-foreground [overflow-wrap:anywhere]">
                  {dealDeclinedLine}
                </span>
              ) : thread.deal?.state === 'confirmed' ? (
                dealCanUndo ? (
                  <Button
                    variant="outline"
                    size="none"
                    onClick={() => openDealDialog('withdraw')}
                    disabled={dealBusy}
                    aria-label={`${tr('Confirmed', 'Đã xác nhận')} — ${tr('Withdraw confirmation', 'Rút lại xác nhận')}`}
                    className="relative shrink-0 gap-1 rounded-full px-3 py-1.5 text-xs font-semibold cursor-pointer tap-44"
                  >
                    <Check className="size-3.5 shrink-0" aria-hidden />
                    {tr('Confirmed', 'Đã xác nhận')}
                  </Button>
                ) : (
                  <Badge variant="neutral" size="sm" className="shrink-0 gap-1">
                    <Check className="size-3.5 shrink-0" aria-hidden />
                    {tr('Confirmed', 'Đã xác nhận')}
                  </Badge>
                )
              ) : (
                <Button
                  variant="cta"
                  size="none"
                  onClick={() => openDealDialog('confirm')}
                  disabled={dealBusy}
                  className="relative shrink-0 rounded-full px-3 py-1.5 text-xs cursor-pointer tap-44"
                >
                  <span aria-hidden className="sm:hidden">{tr('Confirm', 'Xác nhận')}</span>
                  <span className="max-sm:sr-only">{dealPillLabel}</span>
                </Button>
              ))}
              {/* The confirm for 'Đã bán' (portalled — where it sits in the tree changes nothing on screen).
                  The action returns nothing, so the dialog closes on the tap and the strip flips at once
                  (markSoldFromStrip is optimistic); a refused POST repaints through its refetch. */}
              <AlertDialog open={confirmSoldOpen} onOpenChange={setConfirmSoldOpen}>
                <AlertDialogContent size="sm" finalFocus={returnFocusTo(stripMenuRef)}>
                  <AlertDialogHeader>
                    {/* A replacer FUNCTION: a string replacement would read `$&` / `$$` in a seller's title as patterns. */}
                    <AlertDialogTitle className="[overflow-wrap:anywhere]">{(stripRental ? tr('Mark "{title}" as rented?', 'Đánh dấu "{title}" là đã cho thuê?') : tr('Mark "{title}" as sold?', 'Đánh dấu "{title}" là đã bán?')).replace('{title}', () => stripTitle)}</AlertDialogTitle>
                    <AlertDialogDescription>{stripRental ? tr('It will no longer be listed for rent. You can relist it from My listings.', 'Tin sẽ không còn được cho thuê. Bạn có thể đăng lại trong Tin của tôi.') : tr('It will no longer be for sale. You can relist it from My listings.', 'Tin sẽ không còn được rao bán. Bạn có thể đăng lại trong Tin của tôi.')}</AlertDialogDescription>
                  </AlertDialogHeader>
                  <AlertDialogFooter>
                    <AlertDialogCancel>{tr('Cancel', 'Hủy')}</AlertDialogCancel>
                    <AlertDialogAction variant="cta" onClick={() => { void markSoldFromStrip() }}>{stripRental ? tr('Mark as rented', 'Đánh dấu đã cho thuê') : tr('Mark as sold', 'Đánh dấu đã bán')}</AlertDialogAction>
                  </AlertDialogFooter>
                </AlertDialogContent>
              </AlertDialog>
              {/* The service deal's confirm and undo (portalled, like the one above). Both render from the snapshot taken at
                  the tap (dealDialog), so a retarget by the poll cannot change what is being confirmed. 'Rút lại xác nhận',
                  never 'Hủy' — that is the dialog's own Cancel. */}
              <AlertDialog open={dealDialogOpen} onOpenChange={setDealDialogOpen}>
                <AlertDialogContent size="sm" finalFocus={returnFocusTo(stripMenuRef)}>
                  {dealDialog?.mode === 'withdraw' ? (
                    <>
                      <AlertDialogHeader>
                        <AlertDialogTitle>{tr('Withdraw your confirmation?', 'Rút lại xác nhận?')}</AlertDialogTitle>
                        <AlertDialogDescription>
                          {(dealDialog.confirmsLeft > 0
                            ? tr('{name} will no longer be able to review you from this chat. You can confirm again once.', '{name} sẽ không thể đánh giá bạn từ cuộc trò chuyện này nữa. Bạn chỉ có thể xác nhận lại một lần.')
                            : tr("{name} will no longer be able to review you from this chat, and it can't be confirmed again.", '{name} sẽ không thể đánh giá bạn từ cuộc trò chuyện này nữa, và bạn sẽ không thể xác nhận lại.')
                          ).replace('{name}', () => dealDialog.name)}
                        </AlertDialogDescription>
                      </AlertDialogHeader>
                      <AlertDialogFooter>
                        <AlertDialogCancel>{tr('Cancel', 'Hủy')}</AlertDialogCancel>
                        <AlertDialogAction variant="cta" onClick={() => { void actOnDeal() }}>{tr('Withdraw', 'Rút lại xác nhận')}</AlertDialogAction>
                      </AlertDialogFooter>
                    </>
                  ) : dealDialog ? (
                    <>
                      <AlertDialogHeader>
                        <AlertDialogTitle className="[overflow-wrap:anywhere]">
                          {(dealDialog.kind === 'rental' ? tr('Confirm {name} rented "{title}"?', 'Xác nhận {name} đã thuê "{title}"?')
                            : dealDialog.kind === 'purchase' ? tr('Confirm {name} bought "{title}"?', 'Xác nhận {name} đã mua "{title}"?')
                            : dealDialog.kind === 'lesson' ? tr('Confirm you taught {name}?', 'Xác nhận bạn đã dạy {name}?')
                            : tr('Confirm you provided "{title}" to {name}?', 'Xác nhận bạn đã cung cấp "{title}" cho {name}?')
                          ).replace('{name}', () => dealDialog.name).replace('{title}', () => dealDialog.title)}
                        </AlertDialogTitle>
                        <AlertDialogDescription>
                          {/* A2: the undo and the review never overlap — say both edges of the 10 minutes. */}
                          {tr('You can undo this in the next 10 minutes; after that {name} can review you.', 'Bạn có thể rút lại xác nhận trong 10 phút tới; sau đó {name} có thể đánh giá bạn.').replace('{name}', () => dealDialog.name)}
                          {dealDialog.kind !== 'lesson' && ` ${tr('Your listing stays up.', 'Tin đăng của bạn vẫn hiển thị.')}`}
                        </AlertDialogDescription>
                      </AlertDialogHeader>
                      <AlertDialogFooter>
                        <AlertDialogCancel>{tr('Cancel', 'Hủy')}</AlertDialogCancel>
                        <AlertDialogAction variant="cta" onClick={() => { void actOnDeal() }}>{tr('Confirm', 'Xác nhận')}</AlertDialogAction>
                      </AlertDialogFooter>
                    </>
                  ) : null}
                </AlertDialogContent>
              </AlertDialog>
            </div>
          )}
          {/* The room's page on goplus.com.vn, for the GoPlus account answering its chat (and an admin in the thread): the
              server decides (api/listings/[id]/goplus-link) and the renter never receives it — owner, 2026-10-30: "in chat
              … admin can quickly link to original on goplus website but user shouldnt see the links". Nothing renders
              until that answer says so, and it follows the room the thread is about now. */}
          {thread?.listing && showStrip && thread.sellerIsPartner === true && (
            <GoplusRoomLink
              listingId={thread.listing.id}
              className="shrink-0 border-t border-border bg-background px-4 py-1.5"
              onSendBuy={thread.iAmSeller && thread.buyUrl && !thread.closed ? sendBuyNow : undefined}
            />
          )}
          {/* "Who bought it?" (B6) — portalled, so its place in the tree changes nothing on screen. Mounted on
              the snapshot taken at the tap (see openSoldSheet), so neither its own optimistic flip nor a
              retarget by the poll can unmount it or change what it sells; keyed on it, so each sale gets
              its own sheet state. */}
          {thread?.iAmSeller && soldSheet && (
            <MarkSoldFlow
              key={`${soldSheet.threadId}:${soldSheet.listing.id}`}
              open={soldSheetOpen}
              onOpenChange={setSoldSheetOpen}
              listing={soldSheet.listing}
              threadConversationId={soldSheet.threadId}
              threadHasDeal={soldSheet.hasDeal}
              threadAcceptedOffer={soldSheet.agreed}
              write={writeSale}
            />
          )}

          {/* App Store gate `app-ai-notice` (R8, D14): in the apps, the FIRST time a translation would
              apply, ask before anything is sent — the notice stands where the strip would be, and the hook
              requests nothing until it is answered. Gate off ⇒ `needsNotice` is always false. */}
          {thread && translate.needsNotice && <ChatTranslationNotice onAnswer={translate.answerNotice} />}
          {/* Live-translation toggle — shown ONLY when the two participants' app languages
              differ (owner ask). Defaults ON on that mismatch; the choice persists per
              conversation. Ticking translates the OTHER party's messages into your language. */}
          {/* `showToggle`: the strip, minus the moment before permission when it would show a ticked box for a
              translation nobody has allowed (gate `app-ai-notice`; the hook says when). Gate off ⇒ `available`. */}
          {thread && translate.showToggle && (
            <div className="flex items-center gap-2 border-t border-border bg-background px-4 py-2">
              <Languages className="h-3.5 w-3.5 shrink-0 text-ink-4" aria-hidden />
              <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-body">
                <Checkbox checked={translate.enabled} onChange={translate.setEnabled} />
                <span>{tr('Translate messages to', 'Dịch tin nhắn sang')} {myLangNative}</span>
              </label>
              <span className="ml-auto shrink-0 text-3xs text-ink-4">{tr('Machine translation', 'Dịch tự động')}</span>
            </div>
          )}

          {/* Contact is requested IN-CHAT, and only once the seller has replied —
              this is what gets sellers logging in daily to answer + keep listings fresh. */}
          {/* Hide the strip for an official partner — but NOT while a number is on screen.
              `contact` is session state set by the reveal POST, so this keeps an in-flight reveal
              from vanishing under the buyer if the seller is promoted mid-session.
              ⚠️ IT DOES NOT SURVIVE A RELOAD, AND THAT IS A DECISION, NOT AN OVERSIGHT. Three
              reviewers pushed for a durable entitlement: remember that this buyer already revealed
              (a `ContactReveal` row exists) and keep serving the number after promotion. Rejected —
              serving it again means bypassing `phoneForSeller`'s partner refusal, which is the
              single hard invariant this whole feature rests on ("a partner's number is never
              served"). Trading a total invariant for a re-serve to one buyer is a bad trade, and an
              invariant with one exception is not an invariant.
              ⚠️ The transition is also not currently reachable: partners are accounts eno CREATES
              as partners, and the only one has no stored phone at all. If ordinary sellers ever get
              promoted in bulk, revisit this — the honest answer then is to tell the buyer in the
              thread that the seller moved to eno chat, not to quietly re-open the reveal. */}
          {/* ⚠️ `thread.listing &&`: the reveal is `/api/listings/<id>/contact`, so on a LISTING-LESS
              thread (support, the rental desk) the strip could only ever be a dead button — and on the
              rental desk the counterpart is the eno team, whose number is not what anyone is asking for. */}
          {/* Teacher threads (2026-09-30): the teacher's own share control / the recruiter's shared
              details replace the product strip — never "Request number", which any reply unlocked.
              ⚠️ The product strip needs `teacher === null` (a FRESH payload saying "not a teacher
              thread"): a cached or pending thread has no `teacher` field and must show neither. */}
          {/* A CLOSED thread (ugc-safety block) offers no contact strip: the server refuses the reveal, a new
              share and the shared-details read, and the banner below already says why. ⚠️ EXCEPT THE
              TEACHER'S OWN STRIP — "Stop sharing" must stay reachable while the block stands (the server still
              accepts an unshare), or a share made before the block would quietly come back with an unblock. */}
          {thread && thread.listing && thread.teacher && (!thread.closed || thread.iAmSeller) && (
            <TeacherThreadStrip conversationId={thread.id} iAmTeacher={!!thread.iAmSeller} shared={thread.teacher.shared} live={thread.teacher.live !== false} shareSignal={(thread.messages ?? []).filter((m) => /^(📇|🔒)/.test(m.body ?? '')).length} closed={!!thread.closed} video={thread.teacher.video ?? null} videoReadAt={threadReadAt} videoSignal={(thread.messages ?? []).filter((m) => /^🎬/.test(m.body ?? '')).length} hasPhone={thread.teacher.hasPhone !== false} phoneShared={thread.teacher.phoneShared !== false} writerVerified={thread.teacher.writerVerified ?? null} teacherIdentityVerified={thread.teacher.teacherIdentityVerified === true} />
          )}
          {/* The REQUEST button itself now lives in the item strip above (stripContact); this row keeps the
              two states that need a row — the revealed number, and the hint before the seller replies. */}
          {thread && thread.listing && thread.teacher === null && !thread.iAmSeller && !thread.closed && (contact || !thread.sellerIsPartner) && (contact || !thread.messages.some((m) => !m.mine)) && (
            <div className="flex items-center gap-2 border-t border-border bg-background px-4 py-2">
              {contact ? (
                <>
                  <a href={contact.telHref} className="press flex items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-bold text-foreground hover:bg-muted">
                    <Phone className="h-3.5 w-3.5" /> {contact.phone}
                  </a>
                  <a href={contact.zaloHref} target="_blank" rel="noreferrer" className="flex items-center gap-1.5 rounded-xl bg-[#0068ff] px-3 py-1.5 text-xs font-bold text-white">
                    Zalo
                  </a>
                  {/* WhatsApp off the SAME number (owner: "request Zalo or Whatsapp in chat
                      top"). A Vietnamese seller lives on Zalo; a foreign buyer usually has only
                      WhatsApp, and one VN mobile reaches both — so pinning both here is the
                      point. The digits come from the revealed number, not a second lookup:
                      contact.zaloHref already ends in the E.164 digits, but extractPhoneNumber
                      re-derives them from the display string so a formatting change to either
                      side can't desync the two links. */}
                  {(() => {
                    const digits = extractPhoneNumber(contact.phone)
                    return digits ? (
                      <a href={contactLinksFor(digits).whatsapp} target="_blank" rel="noreferrer nofollow" className="flex items-center gap-1.5 rounded-xl bg-[#25d366] px-3 py-1.5 text-xs font-bold text-white">
                        WhatsApp
                      </a>
                    ) : null
                  })()}
                </>
              ) : (
                <p className="flex items-center gap-1.5 text-2xs text-body">
                  <Phone className="h-3.5 w-3.5 shrink-0 text-ink-4" />
                  {tr("You can request the seller's number once they reply — one number works for both Zalo and WhatsApp.", 'Bạn có thể xin số sau khi người bán trả lời — một số dùng được cho cả Zalo và WhatsApp.')}
                </p>
              )}
            </div>
          )}

          {/* Messages */}
          <div ref={listRef} onScroll={() => { if (newBelow && distanceFromBottom() < 40) setNewBelow(false) }} role="log" aria-live="polite" aria-relevant="additions" className="chat-scroll flex-1 min-h-0 space-y-2 overflow-y-auto overscroll-contain px-4 py-4 scroll-thin">
            {/* A listing-less thread is with the eno team, not a stranger selling something — the
                "never pay before meeting" line is advice about a counterpart this thread does not have. */}
            {showFirstContactNote && thread?.listing && <FirstContactNote />}
            {thread?.messages.map((m, i, arr) => {
              /**
               * ⚠️ A TRIP CARD HAS NO BUSINESS IN AN e-VISA THREAD, and there are live ones. The
               * visa desk and the trip desk are the SAME Seller row (`Seller.ownerId` is @unique),
               * and before the anchor fix a trip wizard could be authored into a visa conversation:
               * the owner's own thread cmrvk2xnl still carries an ACTIVE trip_step card from
               * 2026-07-26, so an e-Visa chat renders a "Plan your trip" form in the middle of a
               * passport application.
               *
               * ⚠️ A DENY-LIST ('is this a visa thread?'), NOT an allow-list ('is this an itinerary
               * thread?'), and the direction is deliberate. This page paints from its localStorage
               * cache before the server answers, and a cached thread written by an older build has
               * no `kind` at all — so requiring kind === 'itinerary' would hide the live wizard card
               * in the legitimate trip thread on every open, which is the exact failure being fixed
               * here. The visa side is the one that is positively identified, so that is what is
               * tested. (The chips above the composer use the opposite gate for the opposite
               * reason: there, showing something wrongly is the harm.)
               */
              if (thread.kind === 'visa' && (m.kind === 'trip_step' || m.kind === 'trip_quote' || m.kind === 'trip_status' || m.kind === 'trip_request')) return null
              const prev = arr[i - 1]
              const showDay = !prev || dayKey(prev.createdAt) !== dayKey(m.createdAt)
              const dk = dayKey(m.createdAt)
              const dayText = dk === new Date().toDateString() ? tr('Today', 'Hôm nay')
                : dk === new Date(Date.now() - 864e5).toDateString() ? tr('Yesterday', 'Hôm qua')
                // The YEAR once it is not this one (break-ui, 2026-10-05): a three-year-old thread read
                // "12 thg 9" with nothing saying which September.
                : new Date(m.createdAt).toLocaleDateString(intlLocale(lang), new Date(m.createdAt).getFullYear() === new Date().getFullYear() ? { month: 'short', day: 'numeric' } : { month: 'short', day: 'numeric', year: 'numeric' })
              // Only a PENDING offer is surely about the listing shown: a thread moves to the buyer's next item (the
              // conversations route's retarget) only while it holds no pending offer, so an answered one may be about
              // an earlier item — "15% of asking (20,000,000 đ)" under a laptop for a phone's accepted offer.
              const askPct = m.kind === 'offer' && m.offerStatus === 'pending' && thread?.listing?.price && m.offerAmount ? Math.round((m.offerAmount / thread.listing.price) * 100) : null
              // KIND DISPATCH. Each structured kind parses its own metaJson and refuses to
              // render as a live prompt off a blob it cannot read (the server already
              // strict-parses every write, so an unreadable one is a legacy/hand-written row).
              const visaStepMeta = parseVisaStepMeta(m.kind, m.meta)
              const visaCheckoutMeta = parseVisaCheckoutMeta(m.kind, m.meta)
              const visaResultMeta = parseVisaResultMeta(m.kind, m.meta)
              const visaPickerMeta = parseVisaPickerMeta(m.kind, m.meta)

              /**
               * DOES THIS MESSAGE RENDER AS A STRUCTURED CARD, OR AS A TEXT BUBBLE?
               *
               * ⚠️ A KIND CHECK, NOT A RE-EVALUATION OF THE DISPATCH CHAIN BELOW. Mirroring that
               * chain of ternaries in a boolean would be a second copy of it that drifts the first
               * time a kind is added — and the only thing this decides is where the timestamp goes,
               * so the coarse answer is the right one. A card whose meta this build cannot read
               * falls back to a bubble but keeps its card kind, and keeps the timestamp outside
               * with the rest of the cards, which is consistent rather than wrong.
               */
              const isCard = !!m.kind && CARD_KINDS.has(m.kind)
              /**
               * A card drawn by the shared ChatCard shell — everything except the offer card, which
               * is inline JSX below. ⚠️ IT DECIDES THE WRAPPER'S WIDTH: the shell used to size
               * itself `w-[92%] max-w-md`, and that percentage had to move OUT to the wrapper when
               * the wrapper became `relative` and shrink-to-fit. See chat-card-shell.tsx.
               */
              const isShellCard = isCard && m.kind !== 'offer'

              /**
               * THE TIMESTAMP / SENDING / FAILED LINE. Owner, 2026-08-16: "the timer is inside chat
               * bubble at same place under text" — so a text bubble takes it as MessageBubble's
               * `meta`, and a card, which has its own internal layout, keeps it underneath.
               */
              const metaNode = m.mine && m.failed ? (
                // A send that FAILED must be spoken, not just reddened. The scroller above is
                // role="log" aria-relevant="additions", so a pending bubble FLIPPING to failed is a
                // text change it never announces. role="alert" goes on this WRAPPER, never on the
                // Button — overriding a button's role would strip its button semantics and lose the
                // retry affordance.
                <span role="alert">
                  <Button variant="bare" size="none" onClick={() => retry(m)} className="relative gap-1 px-0 text-2xs font-semibold text-destructive hover:underline cursor-pointer tap-44">
                    <RotateCcw className="h-3 w-3" aria-hidden /> {tr('Not sent — tap to retry', 'Chưa gửi — chạm để thử lại')}
                  </Button>
                </span>
              ) : m.mine && m.pending ? (
                <><Loader2 className="h-3 w-3 animate-spin" aria-hidden /> {tr('Sending…', 'Đang gửi…')}</>
              ) : (
                <>{fmtTime(m.createdAt, lang)}</>
              )

              /**
               * THE QUOTED STRIP, inside the bubble above the text. Tapping it scrolls to the
               * original — the same `revealMessage` anchor the trip chips use.
               *
               * ⚠️ THE TOMBSTONE IS NOT COSMETIC. `replyTo.body` is '' when the quoted message was
               * recalled (the server redacts it — see serializeMessage), so without this branch a
               * reply to a recalled message would render an empty quote box with no explanation.
               */
              /**
               * ⚠️ A FAILED BUBBLE IS NOT A "MINE" BUBBLE FOR COLOUR PURPOSES. It swaps its brand-blue
               * fill for a pale `bg-destructive/10`, so every ink chosen by `m.mine` — the quote's
               * white-on-blue set — lands white on pink and disappears. Owner sent a screenshot of
               * exactly that. The failed state paints its own inks, so the quote follows the
               * received-bubble palette there.
               */
              const quoteOnBrand = m.mine && !m.failed
              const quoteNode = m.replyTo ? (
                <button
                  type="button"
                  onClick={() => revealMessage(m.replyTo!.id)}
                  className={cn(
                    // ⛔ NO LEFT STRIPE. Owner, 2026-08-16: "remove gipsy stripe to the left of this
                    // reply bubble have another way to show its a reply maybe solar icon or a line
                    // but not this ai slop". A `border-l-2` quote block is the house style of every
                    // generated chat UI; the reply ARROW says the same thing in this app's own icon
                    // language, and it is the same glyph the quick-action row uses for Reply — so
                    // the mark and the control that made it speak once.
                    // `press` + an active tint: the jump to the quoted message is a real button, but
                    // it only ever changed its hover colour — which a phone never shows.
                    'press mb-1 flex w-full items-start gap-1.5 rounded-lg px-2 py-1 text-left',
                    // On a sent bubble the quote sits on brand blue, so it borrows white at reduced
                    // opacity; on a received one it sits on `tint` and uses the ordinary inks.
                    quoteOnBrand ? 'bg-white/10 hover:bg-white/15 active:bg-white/15' : 'bg-foreground/5 hover:bg-foreground/10 active:bg-foreground/10',
                  )}
                >
                  <Undo2 className={cn('mt-0.5 h-3 w-3 shrink-0', quoteOnBrand ? 'text-white/70' : 'text-ink-4')} aria-hidden />
                  <span className="flex min-w-0 flex-col gap-0.5">
                  <span className={cn('text-2xs font-bold', quoteOnBrand ? 'text-white/85' : 'text-accent-foreground')}>
                    {/* ⚠️ `replyTo.mine` IS ABOUT THE QUOTED MESSAGE, NOT THIS ONE. Reviewer-caught:
                        comparing it against `m.mine` labelled the counterpart's reply to YOUR
                        message with THEIR name, and their reply to their own message with "You".
                        The quote names whoever wrote the quoted line, full stop. */}
                    {m.replyTo.mine ? tr('You', 'Bạn') : thread.counterpart.name}
                  </span>
                  <span className={cn('line-clamp-2 text-2xs', quoteOnBrand ? 'text-white/70' : 'text-ink-4', m.replyTo.deleted && 'italic')}>
                    {m.replyTo.deleted ? tr('Message removed', 'Tin nhắn đã gỡ') : m.replyTo.body}
                  </span>
                  </span>
                </button>
              ) : null

              /**
               * WHAT THIS MESSAGE LETS YOU DO. Every gate is a real constraint, not a preference:
               *  · reply  — needs text to quote, so every card (empty body by design) is out.
               *  · copy   — same.
               *  · delete — yours, and text only. The recall route refuses an offer or a wizard card
               *             (409 not_recallable) because hiding one strands a live flow; offering
               *             the button anyway would just be a button that always fails.
               *  · report — theirs. Reporting your own message is not a thing.
               * ⛔ PENDING **AND FAILED** BOTH DROP THE CHROME, and leaving `failed` out was a real
               * bug both reviewers found independently. A failed send keeps its `temp-…` client id,
               * which no server row matches: reacting 403s, recalling 404s — and the recall's own
               * error path then RESURRECTS the bubble it just hid, so the message became impossible
               * to dismiss. A failed message has exactly one affordance and it is the retry link
               * already in its meta line.
               * ⚠️ A RECALLED message has nothing left to act on either.
               */
              const chromeLive = !m.pending && !m.failed && !m.deleted
              const messageActions = {
                onReply: m.body ? () => { setShowOffer(false); armReply({ id: m.id, body: m.body.slice(0, 160), mine: m.mine }); composerRef.current?.focus() } : undefined,
                /* ⚠️ COPIES WHAT IS ON SCREEN, NOT THE STORED BODY. Reviewer-caught: with live
                   translation on, `m.body` is the counterpart's original language while the bubble
                   shows the translation — so Copy handed over text the user could not read and had
                   not asked for. Same expression the bubble renders from. */
                onCopy: m.body
                  ? () => copyMessage((m.mine ? localizeSystemLine : localizeChatText)(localizeOfferLine(m.body, locale), lang) ?? ((translate.translationFor(m.id) && !revealOriginal.has(m.id) ? translate.translationFor(m.id) : m.body) || m.body))
                  : undefined,
                onDelete: m.mine && (m.kind ?? 'text') === 'text' ? () => deleteMessage(m.id) : undefined,
                onReport: !m.mine ? () => setReportFor(m.id) : undefined,
              }

              return (
              <Fragment key={m.id}>
                {showDay && (
                  <div className="flex justify-center py-1.5">
                    <Badge variant="neutral" className="px-3 text-3xs font-semibold">{dayText}</Badge>
                  </div>
                )}
                {/* Only the NEWEST bubble animates in (each new send/receive), so the
                    history never mass-animates on thread open.

                    ⚠️ `data-mid` IS AN ANCHOR, not decoration: `revealMessage` finds a row by it so
                    a chip can bring an old card back into view. It has to live on the row WRAPPER
                    rather than on each card, because every kind renders a different element and the
                    scroll maths needs one predictable box per message. */}
                <div
                  data-mid={m.id}
                  /* ⚠️ `pb-4` IS GEOMETRY, NOT RHYTHM. The reaction badge (ReactionBadge, owner 2026-11-27) hangs 16px
                     below the bubble's bottom edge, and the scroller's gap between messages is only 8px. Without this
                     it would overlap the message underneath and steal its taps. Kept on EVERY row, reacted or not, so a
                     reaction landing never shifts the thread ("stay in place"). If `-bottom-4` or the badge's height
                     changes in message-reactions.tsx, this changes with it. */
                  className={`flex flex-col pb-4 ${m.mine ? 'items-end' : 'items-start'} ${i === arr.length - 1 && !enteredIds.current.has(m.id) ? 'bubble-in' : ''} ${m.id === revealedId ? 'rounded-2xl ring-2 ring-brand/60 transition-shadow' : ''}`}
                >
                {/* ⛔ THE `relative` WRAPPER IS WHAT THE FLOATING CHROME MEASURES AGAINST. BubbleChrome
                    is `absolute inset-0`, so it takes the size of THIS box — and as a flex child of
                    an items-start/items-end column, this box shrinks to exactly the bubble's width.
                    Move the chrome outside it and the reaction badge anchors to the full thread
                    width instead, landing in the gutter on every short message. */}
                {/**
                  * ⛔ THE WRAPPER CARRIES THE WIDTH, NOT THE BUBBLE — and this cost a rendered-page
                  * measurement to find. BubbleChrome('sunk') is `absolute inset-0`, so it needs a
                  * `relative` parent; but a shrink-to-fit parent resolves a child's PERCENTAGE
                  * max-width against its own max-content width, not the row's. With `max-w-[78%]`
                  * left on the bubble, every text message rendered 214px wide instead of 275px —
                  * 22% narrower, on every message in the app, and invisible to every gate.
                  * So the constraint lives here (a definite percentage of the ROW) and the bubble
                  * takes `max-w-full`. ⚠️ Do not move it back.
                  *
                  * ⚠️ A CARD IS NOT WRAPPED THIS WAY. Card shells are `w-[92%] max-w-md`, which the
                  * same rule would shrink by 8% — so they keep their old zero-size anchor. See the
                  * `variant` prop.
                  */}
                <div
                  className={cn('relative', isShellCard ? 'w-[92%] max-w-md' : 'max-w-[80%]')}
                  /**
                   * ⚠️ `onPointerOver`, NOT `onPointerEnter`, AND THE DIFFERENCE IS THE WHOLE POINT.
                   * `enter` does not bubble and fires only when the pointer crosses INTO this box —
                   * so moving from the bubble to the bar, both descendants, never fired it and the
                   * pending close ran anyway. `over` bubbles, so touching ANY part of this message
                   * (bubble, bar, action row, glyph, hover bridge) reaches here and cancels.
                   */
                  onPointerOver={(e) => { if (e.pointerType === 'mouse') cancelChromeClose(m.id) }}
                  onPointerLeave={(e) => {
                    /* ⚠️ NEVER WHILE THE "＋" GRID IS OPEN — it is a Popover rendered through a
                       PORTAL, i.e. NOT a descendant of this wrapper, so moving the cursor into it
                       fires leave here. See pickerLocked. */
                    if (e.pointerType !== 'mouse' || pickerLocked) return
                    scheduleChromeClose(m.id)
                  }}
                >
                {/**
                  * ⛔ THE HOVER TARGET IS THE BUBBLE, NOT THE ROW, AND NOT THIS WRAPPER'S CHROME.
                  * Owner, 2026-08-16: "popup with more options only when hover on actial bubble not
                  * the space around or empty space to the right or left of the chat bubble", and
                  * then "hover on the defaulet faded emoji no popup … give chance for user to use
                  * default without tricky popup opening".
                  *
                  * This box wraps ONLY the bubble, and the chrome (toolbar, bar, reaction badge) is a
                  * SIBLING of it inside BubbleChrome, not a child — so hovering the empty gutter beside
                  * a short message does nothing. (The faded one-tap heart the second quote is about was
                  * removed on 2026-11-27 for the Messenger badge; the toolbar's React button replaced it.)
                  *
                  * ⚠️ LONG-PRESS MOVED HERE FOR THE SAME REASON. Pressing the empty space beside a
                  * message is not a gesture aimed at that message.
                  */}
                <ChatCardMetaProvider meta={isShellCard ? metaNode : null}>
                <div
                  {...longPressProps(m.id, chromeLive && !(m.reactions ?? []).some((r) => r.mine))}
                  /* `touch-manipulation`: double-tap is ❤️ on this bubble, so it must not ALSO zoom the page in a phone
                     browser (pan and pinch-zoom still work — only double-tap zoom is given up, and only here). */
                  className="touch-manipulation"
                  /* ⚠️ Mouse only. On touch, `pointerenter` fires on tap and would open the bar on
                     every message anyone poked — which is what long-press exists to avoid. */
                  /* ⚠️ THE BUBBLE OWNS THE TOOLBAR; THE EMOJI BAR OPENS FROM THE TOOLBAR'S React BUTTON (see
                     BubbleChrome), a descendant of it, so the pointer never crosses a gap to reach it. */
                  onPointerEnter={(e) => {
                    if (e.pointerType !== 'mouse') return
                    cancelChromeClose(m.id)
                    /* ⚠️ NOT WHILE THE EMOJI BAR IS UP FOR THIS MESSAGE. The bar covers the bubble
                       (owner's call), so a pointer inside it is over the bubble too — without this
                       guard, opening the reactions would arm the action row as a side effect. One
                       layer at a time, like the reference. */
                    if (pickerFor === m.id) return
                    scheduleActionsOpen(m.id)
                  }}
                  /* Leaving the BUBBLE only schedules the close — the wrapper above cancels it if
                     the pointer is on its way to the toolbar or the badge. */
                  onPointerLeave={(e) => {
                    if (e.pointerType !== 'mouse' || pickerLocked) return
                    scheduleChromeClose(m.id)
                  }}
                >
                {m.deleted ? (
                  /**
                   * THE TOMBSTONE. The server sent no body (serializeMessage redacts it), so this is
                   * all there is to render — and it MUST render, rather than the row disappearing:
                   * a message that silently vanishes from the middle of a thread reads as a bug to
                   * the person who did not delete it, and hides the fact that something was said.
                   */
                  <MessageBubble
                    mine={m.mine}
                    className={cn('max-w-full italic', m.mine ? 'text-white/70' : 'text-ink-4')}
                    meta={metaNode}
                  >
                    {tr('Message removed', 'Tin nhắn đã gỡ')}
                  </MessageBubble>
                ) : m.kind === 'offer' ? (
                  <div className={`allow-select w-full rounded-2xl border px-3 py-2.5 [overflow-wrap:anywhere] ${m.mine ? 'border-brand/30 bg-primary/5' : 'border-border bg-tint'}`}>
                    {/* Offer line is DERIVED from the structured offerAmount (tr'd + money
                        format) — never from the stored body. Legacy messages still carry a
                        baked "💰 Offered …₫" body: skip it (rendering it too would double up).
                        Eyebrow leads with the Tag glyph — the same mark as the composer's offer
                        toggle, so entry point and card speak one symbol (was a 💰 emoji). */}
                    {/* §5: a PENDING offer is a live user-state, so its Tag wears the solid
                        fill-brand + text-brand pair (same law as the saved heart) — blind-critic
                        catch 2026-08-07: line-only left the spec's loudest law with no pixel
                        witness on the one card built to show it. Resolved offers return to line. */}
                    <div className="flex items-center gap-1 text-2xs font-bold text-accent-foreground"><Tag className={`h-3 w-3 ${m.offerStatus === 'pending' ? 'fill-brand text-brand' : ''}`} aria-hidden /> {tr('Offer', 'Đề nghị')}</div>
                    <div className="mt-0.5 text-base font-bold text-foreground">{tr('Offered', 'Đã trả giá')} <span className="text-price">{formatMoneyFull(m.offerAmount || 0, '₫', locale)}</span></div>
                    {askPct != null && (
                      <div className="text-2xs font-medium text-ink-4">{askPct}% {tr('of asking', 'của giá rao')} ({formatMoneyFull(thread!.listing!.price!, '₫', locale)})</div>
                    )}
                    {m.body && !m.body.startsWith('💰') && (
                      <div className="mt-1 text-sm leading-relaxed text-foreground">{m.body}</div>
                    )}
                    {m.offerStatus === 'pending' && (
                      <div className="mt-1 inline-flex items-center gap-1 text-xs font-semibold text-warning">
                        <span className="h-1.5 w-1.5 rounded-full bg-warning" /> {tr('Pending', 'Đang chờ')}
                      </div>
                    )}
                    {m.offerStatus && m.offerStatus !== 'pending' && (
                      // Resolved states carry the shared offer-status glyphs (Check/X/Undo2) —
                      // the same trio the conversation list's preview labels use, one vocabulary.
                      <div className={`mt-1 flex items-center gap-1 text-xs font-semibold ${m.offerStatus === 'accepted' ? 'text-success' : m.offerStatus === 'declined' ? 'text-destructive' : 'text-ink-4'}`}>
                        {m.offerStatus === 'accepted' ? <Check className="h-3.5 w-3.5" aria-hidden /> : m.offerStatus === 'declined' ? <X className="h-3.5 w-3.5" aria-hidden /> : <Undo2 className="h-3.5 w-3.5" aria-hidden />}
                        {m.offerStatus === 'accepted' ? tr('Accepted', 'Đã chấp nhận') : m.offerStatus === 'declined' ? tr('Declined', 'Đã từ chối') : tr('Countered', 'Đã trả giá khác')}
                      </div>
                    )}
                    {!m.mine && m.offerStatus === 'pending' && (
                      /* 44px drawn, 12px apart — the geometry and its history live in OfferAnswerButtons.
                         Accept/Decline are deferred behind a 5s undo toast (actOffer). */
                      /* Countering SENDS a new offer, so hide it on a fixed-price listing
                         (Accept/Decline don't send offers and stay). A stale pending offer
                         can outlive a switch to fixed price — the 409 would otherwise reject
                         the counter and, for a buyer, dock trust for a control we showed. */
                      /* ⛔ `thread?.listing &&` FIRST. `thread?.listing.negotiable !== false` reads
                         as "allow unless explicitly non-negotiable", and with NO listing that is
                         `undefined !== false` → true, so a support thread would offer to counter
                         an offer against a product that does not exist. */
                      <OfferAnswerButtons
                        // A CLOSED thread (ugc-safety) offers no Accept: the server refuses it (403 blocked).
                        // Decline stays, so a pending card can always be cleared.
                        canAccept={!thread?.closed}
                        onAccept={() => actOffer(m, 'accept')}
                        onDecline={() => actOffer(m, 'decline')}
                        // …and not on a thread CLOSED by a block (ugc-safety): a counter is a new offer the
                        // server refuses, and the composer it arms is replaced by the banner. Accept is refused
                        // with its own copy; Decline still works, so a card can always be cleared.
                        canCounter={!!thread?.listing && thread.listing.negotiable !== false && !thread.closed}
                        onCounter={() => { setOfferInput(groupVnd(String(m.offerAmount ?? 0), locale)); setCounterMode(true); setShowOffer(true) }}
                      />
                    )}
                    {m.mine && m.offerStatus === 'pending' && (
                      <div className="mt-1 text-xs text-ink-4">{tr('Waiting for a response…', 'Đang chờ phản hồi…')}</div>
                    )}
                    {/* "eno is not a party to this offer" (2026-10-01) — a LABEL, no control: the buyer sees it on a
                        live (pending) offer, either side's. `=== false`, not `!iAmSeller`: an older cached thread
                        carries no iAmSeller, and the note is worded to the buyer ("you and the seller"). */}
                    {m.offerStatus === 'pending' && thread?.iAmSeller === false && <OfferPartiesNote className="mt-1" />}
                    {/* §10.2 — THE SAFETY LINE AT THE MOMENT OF AGREEMENT. Inside the card, to
                        BOTH parties, immediately above the Mark-as-sold action below. The buyer
                        gets the line on its own (there is no sold action on their side, and the
                        instruction is mostly theirs to act on anyway).
                        ⚠️ GATED ON THE ACCEPTED OFFER AND NOTHING ELSE — not on justAcceptedId,
                        not on the listing still being active, not on the sold prompt being
                        unanswered. It has to survive a reload and be there for the party who did
                        NOT tap Accept; a safety line with an off switch is one that goes missing
                        at the moment it exists for. Anchoring to the single derived id (rather
                        than to `m.offerStatus === 'accepted'`) keeps a legacy thread carrying two
                        'accepted' rows down to ONE line. Pending / countered / declined / expired
                        never match: none of them is the id this resolved to.
                        ⚠️ NOT ALSO GATED TO MARKETPLACE THREADS, and that was MEASURED rather than
                        assumed — two reviewers read "meet in public, inspect" on an e-Visa as the
                        obvious hole. A desk thread cannot hold an offer to accept: both desks seed
                        their products `negotiable = false` (seed-visa-shop.mjs, seed-trip-desk.mjs),
                        the composer's offer button is gated on `negotiable !== false`, and the send
                        route refuses one anyway (409 not_negotiable). A `kind === 'listing'` gate
                        here would be dead code that ALSO hid the line on a cold cache paint, where
                        `kind` is absent — the deny-list lesson written out in the timeline map above. */}
                    {m.id === acceptedOfferId && <OfferAcceptedNote />}
                    {/* Seller just accepted THIS offer → follow through to "sold". On a sale it opens
                        "Who bought it?" (B6) — and, since the card then no longer flips itself to
                        "done", it goes once the listing is sold (the sheet's optimistic flip).
                        ⚠️ ONLY WHILE THE THREAD STILL SHOWS THE LISTING IT WAS ACCEPTED ON
                        (justAcceptedListingId): after a retarget the deal is not about what the strip
                        shows, and this door pre-picks the buyer at the accepted price. */}
                    {thread?.iAmSeller && thread.listing && m.id === justAcceptedId && m.offerStatus === 'accepted' &&
                      thread.listing.id === justAcceptedListingId &&
                      (!soldSheetFits || stripSold) && (
                      <MarkSoldPrompt listingId={thread.listing.id} listingTitle={thread.listing.title} onMarkSold={soldSheetFits ? () => openSoldSheet(m.offerAmount ?? null) : undefined} />
                    )}
                    {/* Owner, 2026-08-16: "timestamp is inside box for all other in chat elements
                        too like offers etc". The shell cards get the same line from
                        ChatCardMetaProvider; this card is inline JSX, so it carries its own — 12px from lg, as the bubble's
                        (chat-parts.tsx, 2026-11-07 audit). */}
                    <div className={cn('mt-1.5 flex items-center justify-end gap-1 text-2xs leading-none lg:text-xs', m.failed ? 'text-destructive' : 'text-ink-4')}>
                      {metaNode}
                    </div>
                  </div>
                ) : visaElsewhere && (m.kind === 'visa_step' || m.kind === 'visa_checkout' || m.kind === 'visa_picker') ? (
                  // App Store gate `ios-hide-visa`: a card that would TAKE a step of the application (pick, upload, form,
                  // send/pay), one line instead. The finished e-Visa (visa_result) stays: a download of the person's own
                  // document, which captures nothing.
                  <VisaInAppNote kind="step" />
                ) : visaStepMeta ? (
                  <VisaStepCard
                    meta={visaStepMeta}
                    info={visaInfo}
                    kase={visaCase}
                    caseError={visaCaseError}
                    // Live only for the applicant, only for the newest active card of the
                    // bound case, and never while a human has taken the thread over.
                    // …and only while the case is still the applicant's to edit: the step-1 card is never closed on a short flow.
                    live={iAmApplicant && m.id === liveVisaStepId && (!visaCase || EDITABLE_VISA_STATUSES.has(visaCase.status))}
                    busy={visaBusy}
                    onAct={(action, fields, step) => actOnVisaCard(m.id, action, fields, step)}
                    onUpload={uploadVisaDocument}
                  />
                ) : visaCheckoutMeta ? (
                  <VisaCheckoutCard
                    meta={visaCheckoutMeta}
                    info={visaInfo}
                    kase={visaCase}
                    // A short flow's send card is never PAID, so "unpaid" alone kept it live after sending (re-press → 409).
                    live={iAmApplicant && m.id === liveVisaCheckoutId && (!visaCase || EDITABLE_VISA_STATUSES.has(visaCase.status))}
                    deskName={iAmApplicant ? thread?.counterpart.name : undefined}
                    busy={visaBusy}
                    onPay={payVisa}
                    // Applicant only: the desk reads this card, it does not need an escape hatch
                    // out of somebody else's checkout.
                    onReview={iAmApplicant ? () => resendVisaCard('review') : undefined}
                    // Applicant only, same as onReview — the desk reads this card, it does not
                    // submit on the applicant's behalf.
                    onSendToDesk={iAmApplicant ? sendVisaToDesk : undefined}
                  />
                ) : visaResultMeta ? (
                  // The finished visa. No `live` flag: it is never a prompt and never
                  // expires — the card is a permanent download, for whoever the thread
                  // belongs to (the endpoint re-proves that on every request).
                  <VisaResultCard meta={visaResultMeta} info={visaInfo} />
                ) : visaPickerMeta ? (
                  <VisaPickerCard
                    meta={visaPickerMeta}
                    info={visaInfo}
                    live={iAmApplicant && m.id === liveVisaPickerId}
                    busy={visaBusy}
                    onSelect={selectVisaProduct}
                  />
                ) : m.kind === 'trip_quote' && tripField(m.meta, 'requestId') ? (
                  // LIVE: the row carries only a requestId, so the card reads the amounts itself.
                  <TripQuoteCard requestId={tripField(m.meta, 'requestId')!} />
                ) : m.kind === 'trip_request' && tripField(m.meta, 'requestId') ? (
                  // The traveller's booking request. LIVE like the quote — the row carries only a
                  // requestId and the card reads the itinerary itself, so a plan corrected after
                  // the ask is the plan the desk books.
                  <TripRequestCard requestId={tripField(m.meta, 'requestId')!} />
                ) : m.kind === 'trip_status' && tripField(m.meta, 'status') ? (
                  // HISTORICAL: rendered from meta, never re-read — see trip-cards.tsx.
                  <TripStatusCard status={tripField(m.meta, 'status')!} />
                ) : m.kind === 'trip_step' && tripField(m.meta, 'state') ? (
                  // The wizard. One row that MOVES: the server updates this card's step in place,
                  // so the component renders whatever step the row currently names.
                  <TripWizardCard
                    conversationId={id}
                    messageId={m.id}
                    meta={{
                      step: Number(tripStepNumber(m.meta) ?? 1),
                      state: tripField(m.meta, 'state')!,
                      itineraryId: tripField(m.meta, 'itineraryId') ?? undefined,
                    }}
                  />
                ) : m.kind === 'trip_quote' || m.kind === 'trip_status' || m.kind === 'trip_step' || m.kind === 'trip_request' ? (
                  // A trip card whose meta this build cannot read. Its body is empty by design, so
                  // it must NOT fall through to an empty bubble.
                  <MessageBubble mine={m.mine} className="max-w-[78%] text-ink-4">
                    {tr('This trip update could not be shown here.', 'Không hiển thị được cập nhật chuyến đi này.')}
                  </MessageBubble>
                ) : m.kind === 'visa_step' || m.kind === 'visa_checkout' || m.kind === 'visa_result' || m.kind === 'visa_picker' ? (
                  // A card whose meta this build cannot read. Its body is empty by design,
                  // so it must NOT fall through to an empty bubble.
                  // ⚠️ THE SENTENCE COMES FROM visa-cards, WHICH IS ALIASED PER EDITION. Inline it
                  // and eno.vn's chunks carry "This e-Visa step could not be shown here…" (measured
                  // 2026-08-01, 2 chunks); the stub answers with its own neutral wording, so the
                  // bubble is still never blank.
                  <MessageBubble mine={m.mine} className="max-w-[78%] text-ink-4">
                    {visaCardFallbackCopy(tr)}
                  </MessageBubble>
                ) : m.kind === 'availability_request' ? (() => {
                  // The rental availability check. A card whose meta this build cannot read is an
                  // empty-bodied row, so it must NOT fall through to an empty bubble.
                  const availabilityMeta = parseAvailabilityRequestMeta(m.meta)
                  return availabilityMeta ? (
                    <AvailabilityRequestCard meta={availabilityMeta} mine={m.mine} />
                  ) : (
                    <MessageBubble mine={m.mine} className="max-w-[78%] text-ink-4">
                      {tr('This availability check could not be shown here.', 'Không hiển thị được yêu cầu kiểm tra phòng này.')}
                    </MessageBubble>
                  )
                })() : (() => {
                  // Live translation: show the counterpart's message in MY language when the
                  // toggle is on and a translation landed, unless this message is showing its
                  // original. The child stays a STRING so MessageBubble's ContactChips safety
                  // scanner still runs (it only fires for string children).
                  // A service-deal line (server-authored, bilingual, src/lib/service-deal.ts) is shown in the viewer's own
                  // language and never machine-translated — the stored body already carries both.
                  // The partner welcome (src/lib/partner-welcome-line.ts) is the same class: a fixed bilingual line, the viewer's half.
                  const dealLine = isDealLineKind(m.kind)
                  // ⛔ Every other line eno wrote — the partner welcome, "Buy now", an accepted or declined offer, a call, a
                  // teacher's share, a one-tap chip or opener — reads in the viewer's own language and is never
                  // machine-translated (src/lib/chat-phrases.ts; owner 2026-11-25, "each person in their languages").
                  // The amount is regrouped on the stored line first (localizeOfferLine reads its bilingual opening).
                  // The partner welcome and "Buy now" keep their kind guard: never translated, the viewer's half (any language).
                  const partnerLine = m.kind === 'partner_welcome' || m.kind === 'partner_buy'
                  const fixed = dealLine ? null : partnerLine ? localizePartnerWelcome(m.body, lang) : (m.mine ? localizeSystemLine : localizeChatText)(localizeOfferLine(m.body, locale), lang)
                  const translated = dealLine || fixed !== null ? null : translate.translationFor(m.id)
                  // An accepted / declined offer line is stored with English grouping; it reads "3.000.000 đ" for a
                  // Vietnamese reader, like the offer card above it (localizeOfferLine; any other text is unchanged).
                  const shown = dealLine ? localizeDealLine(m.body, lang) : fixed !== null ? fixed : translated && !revealOriginal.has(m.id) ? translated : localizeOfferLine(m.body, locale)
                  // `quote` and `meta` are siblings of the text INSIDE the bubble. The child stays a
                  // bare string so ContactChips' scanner still runs — it only fires for a string
                  // child, and wrapping the text to add the timestamp would have silently disabled
                  // the Zalo/WhatsApp chips on every message in the thread.
                  // `chipsFrom`: while a translation is shown, the tappable Zalo/WhatsApp chips come from the sender's
                  // ORIGINAL words — a translation can never put a number to tap in front of anyone. Otherwise the
                  // bubble scans what it shows, exactly as before.
                  // Tappable links: the jobs desk's own messages only, and only as written — never a translation, whose
                  // words are a machine's (src/lib/chat-links.ts says which links). Every other bubble: plain, as before.
                  // A message that arrived live has no server flag: in a jobs-desk thread, the teacher's only counterpart is
                  // the desk (codex, gate 4b).
                  // Owner, 2026-11-23: "make it clickable for all previous and future dms from us any link clickable instant
                  // redirect" — a message eno wrote (`fromEno`; one that arrived live in a thread with eno, from the other side)
                  // has every https link drawn, eno.vn ones opening in place (chat-links.ts enoMessageLinks). Still never a
                  // translation, and never a member's message.
                  // The live fallback (no server flag yet) only in a DESK thread, where the person's one counterpart is the desk —
                  // never support's, which an admin can read as neither side (commit gate, Opus): there the next poll's flag decides.
                  const fromEno = (m.fromEno === true || (!!thread.desk && !m.mine && thread.iAmSeller === false)) && shown === m.body
                  const deskLinks = thread.desk === 'jobs' && (m.fromDesk === true || (!m.mine && thread.iAmSeller === false)) && shown === m.body
                  return <MessageBubble mine={m.mine} failed={m.failed} pending={m.pending} className="max-w-full" quote={quoteNode} meta={metaNode} chipsFrom={shown !== m.body ? m.body : undefined} linkify={fromEno ? enoMessageLinks : deskLinks ? jobsDeskLinks : undefined}>{shown}</MessageBubble>
                })()}
                </div>
                </ChatCardMetaProvider>
                {/* THE FLOATING CHROME: the reaction badge on the bubble's inner bottom corner, the desktop toolbar
                    (React + actions) beside it, the touch card above it. A SIBLING of the hover target above — see
                    the note there — and inside the `relative` wrapper so every offset measures the bubble rather
                    than the thread's full width.
                    ⚠️ NOT ON A PENDING, FAILED OR RECALLED MESSAGE — see chromeLive. */}
                {chromeLive && (
                  <BubbleChrome
                    barOpen={pickerFor === m.id}
                    /* ⛔ A CLOSE ONLY EVER CLOSES THIS MESSAGE (commit gate, opus): the toolbar closes on blur, and focus
                       leaving message A for message B's Reply would otherwise null the state B had just opened — the
                       click then lands on a toolbar going `pointer-events-none`. */
                    onBarOpenChange={(next) => setPickerFor((cur) => (next ? m.id : cur === m.id ? null : cur))}
                    actionsOpen={actionsFor === m.id}
                    onActionsOpenChange={(next) => setActionsFor((cur) => (next ? m.id : cur === m.id ? null : cur))}
                    align={m.mine ? 'end' : 'start'}
                    measuredTop={thread.topReactions}
                    reactions={m.reactions ?? []}
                    onPick={(emoji) => toggleReaction(m.id, emoji)}
                    onRemove={(emoji) => toggleReaction(m.id, emoji)}
                    myReaction={(m.reactions ?? []).find((r) => r.mine)?.emoji ?? null}
                    actions={messageActions}
                    onLockChange={setPickerLocked}
                  />
                )}
                </div>
                {/* "<name> would like to call you": the Allow-calls answer, on the recipient's side only, under the newest request. */}
                {m.kind === 'call_request' && !m.mine && !thread.closed && m.id === lastIncomingCallRequestId(thread.messages) && <AllowCallsChip conversationId={thread.id} name={thread.counterpart.name ?? null} />}
                {/* The partner welcome's answer: "Send my number" / "Add my number", the customer's side only, under the newest
                    welcome until their number is in the thread. Sent through this page's own send — no quote, the composer untouched. */}
                {/* "Buy now" (src/lib/partner-buy.ts, owner 2026-11-23): under the buy-now welcome and every "Buy now" line the shop
                    sent — the link only as this button's href, never as text. BOTH sides (owner 2026-11-23 "where is buy now button?"
                    from the shop's login → "yes" to showing it there too): staff see what the customer gets, right-aligned under
                    their own bubble. Only the seller side can author these kinds (insertMessage), and `buyUrl` reaches only the
                    thread's two people. Before the phone chip. */}
                {thread.buyUrl && !thread.closed && isPartnerBuyMessage(m) && <PartnerBuyButton href={thread.listing ? buyPath(thread.listing.id, 'chat') : thread.buyUrl} />}
                {m.kind === 'partner_welcome' && !m.mine && !thread.closed && thread.iAmSeller === false && m.id === partnerPhoneAskId(thread.messages) && <PartnerPhoneChip myPhone={thread.myPhone ?? null} onSend={(t) => void send(t, undefined, null)} />}
                {/* Reveal the original / re-hide it — only on an incoming message we translated. */}
                {!m.mine && translate.translationFor(m.id) && (
                  <button
                    type="button"
                    onClick={() => toggleOriginal(m.id)}
                    className="press mt-0.5 px-1 text-3xs font-semibold text-accent-foreground/80 hover:text-accent-foreground"
                  >
                    {revealOriginal.has(m.id) ? tr('Show translation', 'Xem bản dịch') : tr('Show original', 'Xem bản gốc')}
                  </button>
                )}
                  {/**
                   * ⚠️ THE REACTIONS ARE NOT RENDERED HERE. They are one badge on the bubble's inner
                   * bottom corner (ReactionBadge inside BubbleChrome, owner 2026-11-27) — which is why
                   * this row carries `pb-4` rather than reserving height for them here.
                   */}
                </div>
                {/* ⚠️ NOT ON A LISTING-LESS THREAD: there the counterpart is eno staff, and an operator
                    legitimately pasting a landlord's Zalo must not be flagged to the requester as an
                    off-platform lure. */}
                {receipt && m.id === receipt.anchorId && (
                  <p data-seen="" className="-mt-1 pr-1 text-right text-2xs text-ink-4 lg:text-xs">
                    {receipt.seen ? tr('Seen', 'Đã xem') : tr('Sent', 'Đã gửi')}
                  </p>
                )}
                {thread.listing && m.id === offPlatformWarnId && <OffPlatformWarning />}
                {/* ORDINARY LISTING THREADS ONLY — `kind === 'listing'` positively. Not on a listing-less
                    thread (the counterpart is eno staff), and not on the visa or trip desk, where eno's own
                    operators legitimately take a payment or explain a deposit: neither is a lure. */}
                {thread.listing && thread.kind === 'listing' && m.id === paymentLureWarnId && <PaymentLureWarning kind={paymentLureKind(thread.listing)} />}
              </Fragment>
              )
            })}
            {thread && thread.messages.length === 0 && (
              <p className="py-10 text-center text-xs text-ink-4">{tr('Say hello — this seller will be notified.', 'Gửi lời chào — người bán sẽ được thông báo.')}</p>
            )}
            {/* Uncached thread → skeleton bubbles (not a blank pane) while it loads — or, when it cannot, the
                notice in their place (readTrouble). Here, in the log: a live region since the first paint, so the
                notice is announced when it appears (one inserted together with its text is not reliably read). */}
            {troubleShown ? (
              <div className="flex justify-center py-10">
                <div className="max-w-xs rounded-2xl bg-popover p-6 text-center shadow-pop">
                  <p className="text-sm text-muted-foreground">
                    {troubleShown.kind === 'signed-out'
                      ? tr('Your session has ended — sign in to see this conversation.', 'Phiên đăng nhập đã kết thúc — đăng nhập để xem cuộc trò chuyện này.')
                      : troubleShown.kind === 'slow'
                        ? tr('This conversation is taking longer than usual to load.', 'Cuộc trò chuyện này tải lâu hơn bình thường.')
                        : tr('Couldn’t load this conversation.', 'Chưa tải được cuộc trò chuyện này.')}
                  </p>
                  {troubleShown.kind === 'signed-out' ? (
                    <div className="mt-4"><SignInPrompt /></div>
                  ) : (
                    // tap-44: the notice's one action, at the 44px floor (the sm button draws 32px).
                    <Button type="button" variant="outline" size="sm" className="relative mt-4 tap-44" onClick={retryRead}>
                      <RotateCcw className="h-4 w-4" aria-hidden /> {tr('Try again', 'Thử lại')}
                    </Button>
                  )}
                </div>
              </div>
            ) : !thread && (
              <div className="space-y-2" aria-hidden>
                {[['start', 'w-40'], ['end', 'w-28'], ['start', 'w-52'], ['end', 'w-36']].map(([side, w], i) => (
                  <div key={i} className={`flex ${side === 'end' ? 'justify-end' : 'justify-start'}`}>
                    <Skeleton className={`h-9 ${w} rounded-2xl`} />
                  </div>
                ))}
              </div>
            )}
            <div ref={bottomRef} />
            {/* Sticky inside the scroll pane so it floats over the last bubbles. `bubble-in` — the
                house arrival (220ms rise + fade): it used to appear over the bubbles in one frame. */}
            {newBelow && (
              <div className="bubble-in sticky bottom-1 z-10 flex justify-center">
                <Button
                  variant="cta"
                  size="none"
                  type="button"
                  onClick={() => { scrollBottom(true); setNewBelow(false) }}
                  className="relative flex items-center gap-1 rounded-full px-3.5 py-1.5 text-xs shadow-pop transition-transform active:scale-[0.96] cursor-pointer tap-44"
                >
                  <ArrowDown className="h-3.5 w-3.5" aria-hidden /> {tr('New messages', 'Tin nhắn mới')}
                </Button>
              </div>
            )}
          </div>

          {/* ── FOOTER (review prompt + quick-replies + composer): one unit that lifts to
              position:fixed FLUSH above the keyboard when kb-open (globals.css .chat-footer);
              a plain flow footer when the keyboard is closed. Wrapped together so the
              quick-reply chips are never hidden behind the fixed composer. */}
          <div ref={footerRef} className="chat-footer shrink-0">
          {/* "Did you buy this?" (buyer only) — the seller's question, one tap to answer, above the composer
              like the review card below it. Keyed on the thread — a different thread is a different seller's
              questions (each thread id is its own page instance in Next 16.3, so the key is belt and braces). `refreshKey` re-asks when
              the listing this thread shows changes status (a sale landing while the buyer looks on). */}
          {askBuyerAboutSales && thread && (
            <SaleQuestions
              key={thread.id}
              conversationId={thread.id}
              sellerName={thread.counterpart.name}
              refreshKey={`${thread.listing?.id ?? ''}:${thread.listing?.status ?? ''}`}
              onStateChange={setSaleQuestionState}
              onAnswered={onSaleAnswered}
              className="px-4 pt-1.5"
            />
          )}
          {/* Post-transaction review prompt (buyer only) — one quiet card above the
              composer; ✕ hides it for the session, it stays gone once reviewed. */}
          {showReviewPrompt && thread && (
            <ReviewPrompt
              // A new card when what it is about changes (the seller's confirmation arriving under an open offer-path card).
              // Keyed by the QUESTION it asks (the dealKind prop below), so a sale or an accepted offer that starts to qualify
              // under an open "did you rent…?" card remounts it as the plain card (codex + opus, 2026-11-11).
              key={serviceReview && !(thread?.mayReviewSale === true || (hasAcceptedOffer && thread?.mayReviewOffer === true)) ? `deal:${thread.dealKind ?? ''}` : 'deal:none'}
              sellerId={thread.counterpart.sellerId!}
              sellerName={thread.counterpart.name}
              conversationId={thread.id}
              // The service question only when the SERVICE path is what opens the card: with a sale to me or an accepted offer the
              // review POST writes the plain review (the offer wins), so asking "did you rent it?" — and a "No" — would contradict it.
              dealKind={serviceReview && !(thread?.mayReviewSale === true || (hasAcceptedOffer && thread?.mayReviewOffer === true)) ? (thread.dealKind ?? 'service') : null}
              className="px-4 pt-1.5"
            />
          )}
          {showDealRequest && thread && thread.listing && thread.dealKind && (
            <DealRequestPrompt
              key={`${thread.id}:${thread.listing.id}`}
              conversationId={thread.id}
              listingId={thread.listing.id}
              kind={thread.dealKind}
              sellerName={thread.counterpart.name}
              onAsked={() => { void load() }}
              onDismiss={() => setDealAskDismissedFor(thread.id)}
              className="px-4 pt-1.5"
            />
          )}
          {showChatReview && thread && (
            <ReviewPrompt
              key={`chat:${thread.id}`}
              sellerId={thread.counterpart.sellerId!}
              sellerName={thread.counterpart.name}
              conversationId={thread.id}
              chat
              className="px-4 pt-1.5"
            />
          )}

          {/* e-Visa thread, APPLICANT SIDE — the two chips the owner asked for, side by side
              and mounted by the composer so neither is ever scrolled out of reach.
              ⚠️ MODE SPLIT, and it is the whole "ife person requested ai doesnt answer" rule:
              in 'ai' the pair is offered; in 'human_requested'/'admin' the concierge chip does
              not exist at all and VisaThreadStrip's banner explains who is answering instead
              (it renders "Talk to a person" only in 'ai', so the two never double up). */}
          {/* ⚠️ ONE ROW, ONE EXPLANATION (owner: "also put the chips in one neat row"). These
              used to be two stacked blocks, each with its own helper sentence, plus the resend
              chip's block below — three paragraphs of chrome above the composer on a phone, and
              they read as three separate features instead of one set of choices. The row is
              owned HERE; VisaAssistChips and VisaResendChip both render in `compact` mode
              (display:contents), so their buttons become items of this flex row while their
              own notes wrap onto a line of their own. */}
          {/* ⚠️ ONE ROW, and the trip launcher belongs IN it (owner, 2026-07-26: "put them in
              1 line"). It shipped as its own wrapper directly above the visa row, which on a
              thread that has both — the desk sells visas AND trip planning from one storefront,
              so one thread genuinely can — stacked two chip rows above the composer and undid
              the single-row rule stated immediately above. `empty:hidden` moves onto the shared
              row so it still collapses when nothing inside renders.

              THE WIZARD'S ENTRY POINT is self-hiding: it asks the server whether this thread is
              the trip desk's and has no wizard running, and renders nothing otherwise. Without
              it the in-chat planner is unreachable, because only `start` creates the first card.
              `load` pulls the new card in immediately rather than waiting for the 15s poll. */}
          <div className="flex flex-wrap items-center gap-2 px-4 pt-1.5 empty:hidden">
            <TripWizardLauncher
              conversationId={id}
              liveWizardMessageId={liveWizardMessageId}
              autoStart={autoPlan}
              onStarted={() => void load()}
              onReveal={revealMessage}
            />
            {/* The trip desk's help control, alongside "Plan a trip" and "Saved trips" in the SAME
                single row (owner: "put them in 1 line"). Gated on the traveller side of a trip
                thread — showing a desk operator a "request a person" chip would be nonsense. */}
            {tripAssistAvailable && (
              <TripAssistChips
                armed={tripConciergeArmed}
                thinking={tripBusy && tripConciergeArmed}
                busy={tripBusy}
                humanRequested={tripHumanRequested}
                onToggleConcierge={() => setTripConciergeArmed((on) => !on)}
                onAskHuman={askTripHuman}
              />
            )}
            {visaInfo && !visaElsewhere && (<>
              {/*
                ⚠️ NO "NOT A GOVERNMENT AGENCY" PANEL IN THE CHAT (owner, 2026-09-14: "remove this warning in the
                chat only on product page is ok … covers too much space of chat ui"). It sat above the composer on
                every step and took a third of a phone screen. The disclosure and the official-portal link stay on the
                product page, where the applicant decides to apply (listings/[id]/page.tsx).
              */}
              {iAmApplicant && (conciergeAvailable ? (
                <VisaAssistChips
                  armed={conciergeArmed}
                  thinking={conciergeBusy}
                  busy={visaBusy}
                  error={conciergeError}
                  onToggleConcierge={toggleConcierge}
                  onAskHuman={askVisaHuman}
                  humanRequested={!!visaHumanRequested}
                  compact
                />
              ) : (
                <VisaThreadStrip info={visaInfo} busy={visaBusy} onAskHuman={askVisaHuman} compact />
              ))}
              <VisaResendChip
                info={visaInfo}
                isDesk={!!thread?.iAmSeller}
                busy={visaBusy}
                error={visaResendError}
                onResend={resendVisaCard}
                otherCases={iAmApplicant ? visaOtherCases : undefined}
                onSwitchCase={iAmApplicant ? switchVisaCase : undefined}
                noCase={iAmApplicant && visaCaseMissing}
                onStartNew={iAmApplicant ? startNewVisaCase : undefined}
                compact
              />
            </>)}
          </div>

          {/* Quick replies — seller: the 3 endless questions answered in one tap;
              buyer: "still available?" that self-answers from a fresh seller
              confirmation. Chips insert into the composer, never auto-send.
              ⚠️ Suppressed on BOTH desk threads (owner 2026-07-27: "remove is this still available
              chips from trips and visa chats"). "Is this still available?" is nonsense at a
              government-form desk and at a trip planner — neither sells a single second-hand item
              that can sell out — and the cards are the affordance in both. Visa was already gated on
              `visaInfo`; trips needed the server's `threadKind`, because the desk sells both from one
              Seller row and nothing on the client could tell them apart. */}
          {/* `thread.listing &&` is implied by `kind === 'listing'` (the server derives that kind
              FROM the anchor listing) but the compiler cannot see it — and stating it is free. */}
          {thread && !visaInfo && thread.kind === 'listing' && thread.listing && !thread.closed && (
            <QuickReplyChips
              isSeller={!!thread.iAmSeller}
              // A job thread is an employer and a candidate: hiring replies, not "Price is firm".
              job={thread.listing.listingType === 'job'}
              // A teacher thread is a school hiring a teacher (owner, 2026-10-12): its own chips on both sides — never
              // "Is it still available?", "Price is firm" or "Deal!" (quick-reply-chips.tsx `teacher`).
              teacher={thread.listing.listingType === TEACHER_LISTING_TYPE}
              teacherShared={!!thread.teacher?.shared}
              voice={openerVoice(accountType)}
              hasPendingBuyerOffer={hasPendingBuyerOffer}
              negotiable={thread.listing.negotiable !== false}
              {...chipContext(thread.messages, !!thread.iAmSeller)}
              openerListing={!thread.iAmSeller && thread.listing.categorySlug ? {
                categorySlug: thread.listing.categorySlug,
                subcategorySlug: thread.listing.subcategorySlug,
                listingType: thread.listing.listingType,
                price: thread.listing.price,
                currency: thread.listing.currency,
                priceUnit: thread.listing.priceUnit || 'VND',
                negotiable: thread.listing.negotiable === true,
              } : null}
              availabilityConfirmedAt={thread.listing.availabilityConfirmedAt}
              // B6: "Deal! Mark as sold?" once this thread agreed a price (see `dealChip`).
              dealAgreed={dealChip}
              onMarkSold={() => openSoldSheet()}
              onInsert={insertQuickReply}
              onSend={(t) => send(t)}
              composerText={text}
              className="px-4 pt-1.5"
            />
          )}
          {/* The JOBS DESK (teacher job DMs): the TEACHER's two replies, "Keep sending jobs" / "Stop job messages", while the
              desk's message is the newest in the thread — so they sit right under it, and go the moment the teacher has
              answered (jobsDeskChipsShown) — and only while their job-messages switch is on: after a STOP the desk's
              acknowledgement is the newest message, and the pair must not come back under it. Each SENDS on tap
              (quick-reply-chips.tsx says why that is safe here and which words go out). The listing chips above never
              render here: a desk thread has no listing and no 'listing' kind. */}
          {thread && thread.desk === 'jobs' && thread.iAmSeller === false && thread.jobMessagesOn === true && !thread.closed && jobsDeskChipsShown(thread.messages) && (
            <JobsDeskReplyChips
              onSend={(t) => {
                // A STOP takes the pair away at once — the switch the server will turn off is not re-read until the next
                // load, and the desk's acknowledgement must not bring the chips back under it (codex, gate 4a).
                if (isStopReply(t)) setThread((prev) => (prev ? { ...prev, jobMessagesOn: false } : prev))
                send(t)
              }}
              className="px-4 pt-1.5"
            />
          )}

          {/**
            * THE ARMED REPLY. Sits directly above the composer so the quote and the field you are
            * typing into read as one thing.
            *
            * ⚠️ IT IS NOT SHOWN IN OFFER MODE. The offer field sends a structured offer, and an
            * offer quoting a text message is a shape the card renderer has no place for — arming a
            * reply and then switching to an offer would otherwise leave a chip promising something
            * the send cannot honour. Switching modes drops the quote (see toggleOffer).
            */}
          {replyTo && !showOffer && !thread?.closed && !visaElsewhere && (
            <div className="flex items-center gap-2 bg-tint px-4 py-1.5">
              {/* Same mark as the quoted strip inside a bubble — see the note there on why the
                  left stripe is gone. */}
              <Undo2 className="h-3.5 w-3.5 shrink-0 text-accent-foreground" aria-hidden />
              <div className="min-w-0 flex-1">
                <div className="text-2xs font-bold text-accent-foreground">
                  {replyTo.mine ? tr('Replying to yourself', 'Trả lời chính bạn') : tr('Replying to', 'Trả lời')} {replyTo.mine ? '' : thread?.counterpart.name}
                </div>
                <div className="truncate text-xs text-ink-4">{replyTo.body}</div>
              </div>
              <IconButton
                size="sm"
                onClick={() => armReply(null)}
                aria-label={tr('Cancel reply', 'Hủy trả lời')}
                className="shrink-0 text-ink-4 hover:bg-muted"
              >
                <X className="h-[33px] w-[33px] shrink-0" aria-hidden />
              </IconButton>
            </div>
          )}

          {/**
            * THE PER-MESSAGE REPORT DIALOG — ONE INSTANCE, POINTED AT WHICHEVER MESSAGE.
            *
            * ⛔ NOT ONE PER BUBBLE. A thread renders up to 200 messages, and a dialog per message
            * would be 200 Base UI roots each subscribing to the dismiss/focus machinery, for a
            * control at most one of them will ever open.
            *
            * ⚠️ IT REPORTS THE CONVERSATION, NOT THE SINGLE MESSAGE, AND THE COPY SAYS SO — the
            * Report model has a `conversationId` but no `messageId`, and inventing one here would
            * mean a column the admin queue does not read. The action's value is that it is reachable
            * from the message that prompted it; the case an admin opens is the thread either way.
            */}
          {thread && (
            <ReportButton
              conversationId={thread.id}
              open={reportFor !== null}
              onOpenChange={(o) => setReportFor(o ? reportFor : null)}
            />
          )}

          {/* The buyer composing an offer reads that eno is not a party to it (2026-10-01). A LABEL above the bar, outside
              it: nothing inside the composer row moves, and ChatSendButton's focus-hold is untouched. */}
          {showOffer && thread?.iAmSeller === false && !thread.closed && <OfferPartiesNote className="bg-background px-4 pt-2" />}

          {/* App Store gate `ugc-safety`: a thread CLOSED by a block shows why instead of a composer whose
              every send the server refuses (follow-up 2 of 0a470ed98). The Report button stays in the
              header, and the dialog instance above stays mounted. Never set while the gate is off.
              App Store gate `ios-hide-visa`: a read-only e-Visa thread in the iOS app (see `visaElsewhere`).
              ⚠️ CLOSED WINS. A partner's e-Visa product thread is an ordinary listing thread, so it can be
              blocked; its visa note says the chat continues "in a web browser", which a
              block has made false — there it is closed too. The banner is the true state for BOTH sides
              (`closed` is only ever 'you_blocked' or 'blocked'); the blocker's banner also links the way
              back (Manage blocked users), the blocked side's only says the thread is closed. */}
          {thread?.closed ? <ClosedThreadBanner closed={thread.closed} /> : visaElsewhere ? <VisaInAppNote kind="thread" className="mx-4 mt-2 mb-3" /> : (
          /* Composer — the Tag toggle flips this same bar between a message field
              and the offer-amount field (no separate input bar). In offer mode the
              field shows an inline +000 chip and Send submits the offer. */
          <div className="chat-composer flex items-end gap-2 bg-background px-4 pt-3 pb-3">
            {/* Offer control only on negotiable listings — a fixed-price seller takes
                no offers (buyers just ask availability + buy). Undefined = older cached
                thread → allow (server still enforces). */}
            {/* ⛔ Same trap as the counter button above: with no listing, `undefined !== false`
                is TRUE, so the composer would show "Make an offer" in a support thread. */}
            {/* `composerTag` (threadStripGates, src/lib/thread-chrome.ts): the listing check FIRST and
                `negotiable !== false`, as above — and while the item strip carries 'Trả giá', or the listing
                is no longer live (an offer would answer 409 listing_unavailable), the Tag is only the way
                back OUT of offer mode (inbox-03). The seller keeps it on a live negotiable listing.
                Its name says what a tap does NOW, so it never duplicates the strip's "Make an offer". */}
            {composerTag && (
              <IconButton
                size="lg"
                onClick={toggleOffer}
                aria-label={showOffer ? tr('Back to message', 'Quay lại nhắn tin') : tr('Make an offer', 'Gửi đề nghị giá')}
                title={showOffer ? tr('Back to message', 'Quay lại nhắn tin') : tr('Make an offer', 'Gửi đề nghị giá')}
                // Body ink at rest, as the AI composer's camera (2026-11-06 audit): ink-4 read as a disabled control beside the field.
                className={`transition-colors ${showOffer ? 'bg-primary/10 text-accent-foreground' : 'text-body hover:bg-muted'}`}
              >
                {/* 20px composer-action step (§4); armed = the location-active duotone (§5):
                    accent ink + the brand-100 wash on the tag's one closed body region. */}
                <Tag className={cn('h-5 w-5', showOffer && '[&>path]:fill-brand-100')} aria-hidden />
              </IconButton>
            )}

            {showOffer && sliderOffer !== null && !counterMode ? (
              /* Priced listing: the −% slider rolls in (left→right) where the chat
                 input was — pick the discount, Send submits the computed offer. */
              <div className="flex h-10 min-w-0 flex-1 items-center gap-2.5 self-center px-1 animate-in slide-in-from-left-2 fade-in duration-150">
                <span className="shrink-0 text-xs font-bold tabular-nums text-foreground">−{offerPct}%</span>
                <EnoSlider
                  min={5} max={50} step={1}
                  value={offerPct}
                  onChange={setOfferPct}
                  aria-label={tr('Discount', 'Mức giảm')}
                  className="min-w-0 flex-1"
                />
                <span className="shrink-0 text-xs font-bold tabular-nums text-price">{formatMoneyFull(sliderOffer, '₫', locale)}</span>
              </div>
            ) : showOffer ? (
              <div className="relative flex-1">
                {/* text-base is LOAD-BEARING (iOS zooms the viewport on focus below 16px), and a desktop
                    keeps it since 2026-11-07, as the message field; border-brand is the armed/active state. */}
                <Input
                  variant="outline"
                  value={offerInput}
                  onChange={(e) => { const d = e.target.value.replace(/\D/g, '').slice(0, 12); setOfferInput(d ? groupVnd(d, locale) : '') }}
                  inputMode="numeric"
                  enterKeyHint="send"
                  autoFocus
                  // The visible mark is "đ" (owner, 2026-09-13); the NAME spells the currency out, because
                  // a screen reader announces a bare "đ" as a letter, not as money.
                  aria-label={tr('Offer amount in Vietnamese đồng', 'Số tiền đề nghị (đồng)')}
                  placeholder={tr('Offer amount (đ)', 'Số tiền đề nghị (đ)')}
                  onKeyDown={(e) => { if (e.key === 'Enter' && !isComposingEnter(e)) submitOffer() }}
                  className="rounded-2xl border-brand px-3.5 py-2.5 pr-16 text-base focus:ring-brand/20"
                />
                {/* +000 chip, inside the input's right corner (×1,000 shortcut) */}
                <Button
                  variant="bare"
                  size="none"
                  type="button"
                  onClick={addThousand}
                  aria-label={tr('Add three zeros', 'Thêm 000')}
                  className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded-lg bg-accent px-2 py-1 text-xs font-bold text-accent-foreground transition-colors hover:bg-primary/15 cursor-pointer tap-44"
                >
                  +000
                </Button>
              </div>
            ) : (
              /* contenteditable, NOT <textarea> — iOS attaches the keyboard accessory
                 bar (‹ › + Done) to form controls only, so this removes it entirely.
                 Enter-to-send + Vietnamese IME are handled inside ChatComposer. */
              <ChatComposer
                ref={composerRef}
                value={text}
                onChange={setText}
                /* Armed → the same field, the same Return key, a different destination.
                   ⚠️ TWO DESKS, ONE COMPOSER, ONE ROUTE — dispatchSend is shared with the tap-Send
                   button below; see routeSend (src/lib/chat-send-route.ts) for the fixed order. */
                onSend={dispatchSend}
                placeholder={conciergeArmed || tripConciergeArmed ? tr('Ask Eno concierge…', 'Hỏi Eno concierge…') : tr('Write a message…', 'Nhập tin nhắn…')}
                ariaLabel={conciergeArmed || tripConciergeArmed ? tr('Ask Eno concierge', 'Hỏi Eno concierge') : tr('Write a message', 'Nhập tin nhắn')}
              />
            )}

            {showOffer ? (
              /* Offer modes keep a real Send — the price slider has no text field, so
                 there's no Return key to send it. preventDefault on pointer/mouse-down
                 holds focus so tapping never blurs the field: on mobile that blur
                 dismisses the keyboard, the viewport resizes, and the button shifts out
                 from under the finger before the tap lands — which is why taps were lost. */
              <ChatSendButton
                onClick={submitOffer}
                disabled={sliderOffer === null && !offerInput}
                aria-disabled={!canSend || undefined}
                aria-label={tr('Send offer', 'Gửi đề nghị')}
                title={tr('Send offer', 'Gửi đề nghị')}
              />
            ) : (
              /* Text mode: a real tap-Send button (the Zalo/FB pattern users expect).
                 onMouseDown preventDefault HOLDS the composer's focus so the tap never
                 blurs the field → dismisses the keyboard → shifts the button out from
                 under the finger (the earlier reason tap-Send was unreliable). Return
                 still sends too (enterKeyHint="send"). */
              <ChatSendButton
                onClick={dispatchSend}
                // tripBusy too: without it a second tap while the trip concierge is answering was
                // live, and fell through to an ordinary send of whatever had been typed since.
                disabled={!text.trim() || conciergeBusy || tripBusy}
                // Not sendable yet (canSend): dimmed and inert, but NOT `disabled` — a disabled button loses the
                // focus hold, so the tap would blur the field and close the keyboard over the text waiting to go.
                aria-disabled={!canSend || undefined}
                aria-label={conciergeArmed || tripConciergeArmed ? tr('Ask Eno concierge', 'Hỏi Eno concierge') : tr('Send', 'Gửi')}
                title={conciergeArmed || tripConciergeArmed ? tr('Ask Eno concierge', 'Hỏi Eno concierge') : tr('Send', 'Gửi')}
              />
            )}
          </div>
          )}
          </div>
        </div>
      )}
    </div>
  )
}
