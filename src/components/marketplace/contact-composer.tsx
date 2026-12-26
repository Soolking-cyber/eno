'use client'

import { useEffect, useRef, useState, type ComponentType, type ComponentProps, type ReactNode } from 'react'
import { useRouter } from 'next/navigation'
import { Tag, Send, MessageCircle, Route, Loader2, Info } from '@/components/ui/icons'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { EnoSlider } from './eno-slider'
import { OfferPartiesNote } from './chat-safety-note'
import { useLocalized } from './listing-content'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { Alert } from '@/components/ui/alert'
import { CloseButton } from '@/components/ui/close-button'
import { stashCompose } from '@/lib/quick-contact'
import { hapticTap, hapticConfirm } from '@/lib/haptics'
import { scrollBehavior } from '@/lib/reduced-motion'
import { contactLine } from '@/lib/contact-line'
import { guestQuestionKind } from '@/lib/guest-questions'
import { openerVoice, quickChatOpener } from '@/lib/teachers/first-message'
import {
  addressResumeKind,
  decideResume,
  discountFor,
  readIntent,
  stripResumeFromAddress,
  takeIntent,
  writeIntent,
  type IntentPayload,
} from '@/lib/pending-intent'

/** The guest's question sheet, asked for on the press: nobody who only reads the page downloads it. */
const loadAskSheet = () => import('./guest-ask-sheet').then((m) => m.GuestAskSheet)
type AskSheet = ComponentType<ComponentProps<typeof import('./guest-ask-sheet').GuestAskSheet>>

const MAX_DISCOUNT = 50 // % off the asking price the slider allows
export { COMPOSE_KEY } from '@/lib/quick-contact' // re-export: the key + writer live in the lib

/**
 * A figure of the reader's own sample offer ("23,750,000 đ", "−5%"), never a fact about the listing.
 * ⛔ WHILE SIGN-IN IS UNKNOWN IT IS DRAWN, NOT WRITTEN (2026-12-20): the panel is in the HTML every visitor gets (hidden for a
 * guest, by the cookie), so programs that read a page's text, ChatGPT's reader among them, met "Your offer 23,750,000 đ −5%" on a
 * 25,000,000 đ home as if it were a price. The same characters come from an attribute until the answer arrives, then as text: same
 * box, same ink, nothing moves.
 */
function SampleFigure({ text, drawn }: { text: string; drawn: boolean }) {
  return drawn ? <span data-sample={text} className="before:content-[attr(data-sample)]" /> : <>{text}</>
}

/**
 * Unified contact + offer on the listing detail. No typing required: the SellerCard's
 * "Chat now" sends the canned opener ("Hi! Is this still available?") straight through
 * — one tap to a live thread. Below it, on any negotiable listing, the offer slider is
 * ALWAYS open (no trigger, no ✕): drag a discount, send a structured offer; still no
 * free-text box. On send we REDIRECT INSTANTLY to /messages/pending (no button
 * spinner); that resolver creates the conversation + posts the message/offer in the
 * background and swaps to the real thread. "Redirect first, load in background."
 */
export function ContactComposer({
  listingId, listingTitle, listingTitleVi = null, listingTitleI18n = null, listingImage, sellerName, price, currency, negotiable = true,
  intent = 'buy', listingType = null, homeRental = false, sellerIsPartner = false, pinned = false, barPrice, lineInPage = false, noPersonLine = false, secondary = false,
}: {
  listingId: string
  listingTitle?: string
  /**
   * The title's authored Vietnamese column and its embedded translations, so the sign-in sheet names
   * the listing in the words the H1 above it uses (pdp-05): it printed the SOURCE title — English on a
   * Vietnamese page — under a Vietnamese H1. Same hook as the H1 (useLocalized), so the two agree.
   */
  listingTitleVi?: string | null
  listingTitleI18n?: Record<string, string> | null
  listingImage?: string | null
  sellerName?: string
  price?: number
  currency: string // raw listing currency, e.g. '₫'
  negotiable?: boolean // false = fixed price → no offer control (ask directly)
  /**
   * What the traveller is starting, which decides the button, the canned opener and the
   * reassurance line beneath.
   *
   * ⚠️ 'plan' exists because the trip desk is not a stranger selling an object. The default
   * opener ("Is this still available?") is nonsense addressed to a planning service, and the
   * default footnote tells the buyer to ask for a phone number — advice about dealing with
   * strangers, aimed at eno's OWN desk. Since 2026-07-28 it sends NO opener at all: it opens the
   * thread and the itinerary wizard with it (see `chatNow`).
   *
   * It lives HERE rather than as a bespoke block on the PDP because the owner asked for ONE
   * button (2026-07-26) and the call site had grown a second CTA beside this one. When a call
   * site starts building its own version of a primitive, the primitive is what needs the
   * variant.
   */
  intent?: 'buy' | 'plan'
  /**
   * `Listing.listingType`, which picks the canned opener (src/lib/teachers/first-message.ts quickChatOpener): a job post is
   * applied for, not asked after — the goods opener reached job posters as "is this item still available?" (2026-12-10).
   */
  listingType?: string | null
  /** A home to rent (rental-homes.ts HOME_RENTAL_SUBCATS): a guest is offered a renter's questions (src/lib/guest-questions.ts). */
  homeRental?: boolean
  /**
   * Seller.officialPartner. ⛔ A PARTNER NEVER SHARES A NUMBER — `phoneForSeller` returns null for one
   * (src/lib/contact.ts) and the reveal route refuses it outright with `partner_chat_only`
   * (src/app/api/listings/[id]/contact/route.ts) — so the default footnote, "Ask for their number once
   * they reply", promised the buyer something the server will always refuse (2026-10-01). A partner
   * gets a line that says what does happen instead. The thread page already hides its reveal strip for
   * the same reason (`sellerIsPartner`, messages/[id]/page.tsx).
   */
  sellerIsPartner?: boolean
  /** The page's first action is the shop's Buy button (shop-buy-button.tsx): Chat now is the outlined second one. */
  secondary?: boolean
  /**
   * ⛔ THE GOODS SHEET'S PINNED TIER, BELOW md (owner-approved 2026-11-14, cook r06 "item"; src/lib/goods-sheet.ts
   * pinsAction): passed only where there is no offer panel (a fixed-price or unpriced listing), so the box is Chat now and
   * its one line. The column closes to 4px, the button is the shell's 48px with a 16px label and a 20px glyph, and the line
   * under it is balanced. Every class is `max-md:`; busy, resume and the opener are unchanged.
   * ⛔ …ON THE GOODS SHEET THE BOX IS THE BUTTON ALONE (`lineInPage`, owner-approved 2026-11-15 (build 7), cook r07 "item"; it
   * reverses there r06's "the box is Chat now and its one line").
   */
  pinned?: boolean
  /**
   * ⛔ THE GOODS SHEET'S PINNED TIER IS THE BUTTON ALONE, BELOW md (owner-approved 2026-11-15 (build 7), cook r07 "item"): the
   * line under Chat now is not drawn there (`max-md:hidden`, and the column's 4px goes with it) because the page says it ONCE,
   * as the seller band's last line (page.tsx `tierLine`, the same words from src/lib/contact-line.ts) — not under the pinned
   * button on every screen. From md the line is under the button as it was. The rental sheet's tier keeps its line (no prop).
   */
  lineInPage?: boolean
  /**
   * ⛔ NO "ASK FOR THEIR NUMBER" LINE ON A GOODS LISTING (owner, 2026-12-21, hub question 48: "yes" — one safety line instead of
   * five): a person seller's line under Chat now is not drawn at any width. The desk's and a partner's lines stay (they say
   * what the tap does and that no number is shared). The page passes it on the goods sheet (`goodsSheet`) only.
   */
  noPersonLine?: boolean
  /**
   * ⛔ THE RENTAL SHEET'S PINNED TIER, BELOW md (owner-approved 2026-11-15 (build 7), cook r07 "rental"; src/lib/rental-sheet.ts
   * pinsRentalAction): with `pinned`, the listing's price set BESIDE Chat now — the price on the left of one row, the button at
   * its natural width (152 at the least, 22px sides) on the right — and the line under both, whole and visible (the partner's
   * "No phone number is shared" is the tier's counsel). The price is a copy of the head's, so it is aria-hidden (nothing in it
   * is focusable) and display:none from md, where the block is as it was. Ignored without `pinned`.
   */
  barPrice?: ReactNode
}) {
  // The rental sheet's tier: the price beside Chat now (the prop's note).
  const besidePrice = pinned && barPrice != null
  const { user, loading, identityLoaded, accountType, openSignIn } = useAuth()
  const { lang, tr } = useLanguage()
  const shownTitle = useLocalized(listingTitle ?? '', listingTitleVi, listingTitleI18n) || listingTitle
  const locale = moneyLocale(lang) // offer amounts follow the viewer's language
  const router = useRouter()
  // The offer is ALWAYS open on a negotiable listing (user decisions 2026-07-14): the
  // slider IS the negotiation invitation — hiding it behind a button buried the
  // marketplace's core ritual, and a ✕ to close it just gave the buyer a way to hide
  // the thing they came for. There is no `offering` state any more. The default
  // discount scales with the ticket: 5% on ordinary items, 1% on ≥1 tỷ đ (cars,
  // apartments), where 5% is tens of millions and reads as a lowball.
  const [discount, setDiscount] = useState(typeof price === 'number' && price >= 1_000_000_000 ? 1 : 5) // % off

  // Offers are only possible on a negotiable, priced listing.
  const hasPrice = typeof price === 'number' && price > 0
  const canOffer = hasPrice && negotiable
  const offerPrice = hasPrice ? Math.round(price! * (1 - discount / 100)) : 0

  const planning = intent === 'plan'
  const opener = () => quickChatOpener(listingType, tr, openerVoice(accountType))

  // Stash the first message + optional STRUCTURED offer (offerAmount — never a baked
  // text line, so it lands as a proper offer card kind='offer'), then redirect
  // instantly. The /messages/pending resolver posts it and swaps to the real thread.
  // A tap that lands while auth is still resolving is BUFFERED here (not dropped)
  // and drained by the effect below once `loading` settles — an early "Chat now"
  // click used to silently no-op, which e2e papered over with retries.
  const pendingRef = useRef<{ body?: string; offerAmount?: number | null; plan?: boolean; ask?: boolean } | null>(null)
  /**
   * ⚠️ THE PRIMARY CTA HAD NO PENDING STATE, AND THE WORST CASE WAS SILENT FOR SECONDS.
   * `send()` either buffers (auth still resolving) or stashes and pushes to /messages/pending —
   * a client navigation that fetches an RSC payload. Neither showed the buyer anything, so the
   * most consequential tap in the product answered with nothing and the natural response is to
   * tap again. A design review scored "visibility of system status" 2/4 on exactly this.
   *
   * `busy` covers BOTH waits with one flag, because from the buyer's side they are one wait:
   * "I asked to talk to this seller and it has not happened yet".
   * ⚠️ It is NOT cleared on the success path on purpose — the navigation unmounts this component,
   * and clearing it first would flash the idle label for a frame before the page changes. It IS
   * cleared whenever the flow stops here instead: a guest hitting the sign-in dialog, or a stash
   * failure. Anything that leaves the buyer on this page must leave the button usable.
   */
  const [busy, setBusy] = useState(false)
  // WHICH tap the one wait belongs to, so the spinner sits on the button that was pressed — the offer row has
  // two (Send offer, Chat now) and neither showed it heard the press (Emil-skills audit, contact). Read only
  // while `busy`, so a stale value after a reset is never shown.
  // 'resume' = the resumed opener's own Send (it carries its own spinner): the row's two only go inert.
  const [busyWith, setBusyWith] = useState<'chat' | 'offer' | 'resume'>('chat')
  /**
   * The sign-in a guest's tap opens — and, since UX3 J5, the action it finishes afterwards: a chat
   * remembers its opener, an offer its amount (src/lib/pending-intent.ts). The trip planner's tap
   * resumes nothing (it opens a form, not a message).
   */
  const gateSignIn = (opts: { body?: string; offerAmount?: number | null; plan?: boolean; asked?: true }) => {
    const offer = typeof opts.offerAmount === 'number' && opts.offerAmount > 0
    const here = `${window.location.pathname}${window.location.search}`
    const resume = opts.plan
      ? null
      : offer
        ? writeIntent('offer', { listingId, offerAmount: opts.offerAmount! }, here)
        : writeIntent('chat', { listingId, body: opts.body || opener(), ...(opts.asked ? { asked: true } : {}) }, here)
    openSignIn({ listingTitle: shownTitle, listingImage, sellerName, gate: offer ? 'offer' : 'chat', resume, ...(opts.asked ? { finalFocus: chatRef } : {}) })
  }
  /**
   * ⛔ A GUEST ASKS FIRST AND SIGNS IN AFTER (owner, 2026-12-23, hub question 58): Chat now opens the ready questions, and
   * Send opens the sign-in. A kind of listing with no questions (a teacher, a wanted ad) and a sheet that could not be
   * downloaded go straight to the sign-in, as before. People already signed in keep the single tap.
   */
  const askKind = guestQuestionKind(listingType, homeRental)
  const [askOpen, setAskOpen] = useState(false)
  const [Ask, setAsk] = useState<AskSheet | null>(null)
  /** One more than the asks so far: a fresh sheet each time, its first question picked and nothing typed. */
  const [askKey, setAskKey] = useState(0)
  const askRun = useRef(0)
  const chatRef = useRef<HTMLButtonElement>(null)
  useEffect(() => () => { askRun.current += 1 }, [])
  /** The tap whose sheet is still downloading; the 8-second backstop below turns it into a sign-in. */
  const askWaiting = useRef<{ body?: string } | null>(null)
  const askFirst = (opts: { body?: string }) => {
    const run = ++askRun.current
    askWaiting.current = opts
    loadAskSheet().then(
      (Sheet) => {
        if (run !== askRun.current) return
        askWaiting.current = null
        setBusy(false)
        setAsk(() => Sheet); setAskKey(run); setAskOpen(true)
      },
      () => { if (run === askRun.current) { askWaiting.current = null; setBusy(false); gateSignIn(opts) } },
    )
  }
  const askSheet = Ask && askKind && !user ? (
    <Ask
      key={askKey}
      open={askOpen}
      onOpenChange={setAskOpen}
      kind={askKind}
      sellerName={sellerName}
      listingImage={listingImage}
      control={chatRef}
      onSend={(body) => { setAskOpen(false); gateSignIn({ body, asked: true }) }}
    />
  ) : null
  const send = (opts: { body?: string; offerAmount?: number | null; plan?: boolean; ask?: boolean }) => {
    // Until auth resolves, treat as not-ready: don't push to /messages/pending
    // (which would 401-bounce). Prompt only once we know they're truly logged out.
    if (!user) {
      if (loading) { pendingRef.current = opts; return }
      if (opts.ask && askKind) { askFirst(opts); return }
      setBusy(false) // the sign-in dialog is the answer; the buyer stays here and may retry
      gateSignIn(opts)
      return
    }
    // An early tap on the page a sign-in returns to, before the resume effect below has sent the guest's own question
    // (`asked`): the tap sends THAT question, and spends it — never a second opener beside it, never a wait on a profile
    // that may not load.
    const waiting = opts.ask && !resumeRan.current ? resumeDecision() : null
    if (waiting?.asked && waiting.d.action === 'act' && takeIntent(waiting.d.intent.nonce)) {
      resumeRan.current = true
      stripResumeFromAddress()
      askedBody.current = (waiting.d.intent.payload as IntentPayload['chat']).body
      opts = { body: askedBody.current }
    }
    const offerAmount = opts.offerAmount ?? null
    // Shared single writer (src/lib/quick-contact) — a stash failure is deliberately
    // ignored here: the pending page falls back to /messages.
    stashCompose({ listingId, body: opts.body, offerAmount, listingTitle, listingImage, price, currency, plan: opts.plan })
    router.push('/messages/pending')
  }

  /**
   * ⚠️ A BACKSTOP, BECAUSE A STUCK SPINNER IS WORSE THAN NO SPINNER. The success path never
   * clears `busy` — the navigation unmounts this component, which is the correct and flicker-free
   * exit. But that makes the flag depend on a navigation actually happening. If `router.push`
   * stalls (a dead network mid-RSC-fetch is the realistic one), the buyer is left on the PDP
   * looking at "Opening chat…" forever, with the guard refusing further taps: a silent button, the
   * exact defect this state was added to remove, only now permanent.
   * 8s is chosen to be well past any plausible navigation on a slow connection — measured LCP on
   * this app at fast-3G+4x CPU is ~3s — so it should never fire on a healthy path. If it fires,
   * the button simply becomes pressable again.
   */
  useEffect(() => {
    if (!busy) return
    const t = setTimeout(() => {
      // ⚠️ DISARM THE BUFFERED INTENT TOO, or the backstop creates the race it exists to prevent:
      // the button becomes pressable again while `pendingRef` is still loaded, so a re-tap would
      // stash once immediately AND once more when auth resolves and the drain fires. Releasing
      // the button has to mean releasing the whole attempt.
      pendingRef.current = null
      askRun.current += 1 // a question sheet still downloading must not open later, over whatever the guest is doing by then
      setBusy(false)
      const late = askWaiting.current
      askWaiting.current = null
      if (late) gateSignIn(late)
      // A question that was going out by itself (`sendAsked`) stays one tap away.
      if (askedBody.current) setResumed({ kind: 'chat', body: askedBody.current })
    }, 8000)
    return () => clearTimeout(t)
  }, [busy])

  // Drain a buffered intent once auth resolves: send() then routes it (signed-in →
  // stash + redirect; signed-out → sign-in prompt). One-shot: cleared before replay.
  useEffect(() => {
    if (loading || !pendingRef.current) return
    const opts = pendingRef.current
    pendingRef.current = null
    send(opts)
  }, [user, loading])

  /**
   * ⛔ UX3 J5 — FINISH WHAT THE GUEST STARTED, ONCE.
   * A guest who tapped Chat now or an offer (here, or on this listing's card) and signed in used to come
   * back to this page and have to find the button again. Now, once the user AND their profile are loaded
   * (the rental check's rule — a new account goes through /onboard first), a pending intent for THIS
   * listing (src/lib/pending-intent.ts) is honoured:
   *   · chat  — a question the guest read and pressed Send on (`asked`, guest-ask-sheet.tsx) GOES OUT BY ITSELF, once
   *             (owner, 2026-12-23, hub question 59 — C26 answered for chat; Publish still asks). Words they never saw — a
   *             card's quick chat, a teacher's page — are shown ready to go, with one "Send" tap.
   *   · offer — the offer opens at the amount chosen on the card (none from the PDP's own gate), with a
   *             line saying they are signed in; "Send offer" is still theirs to press.
   * A `resume=` in the address with no trusted intent behind it (a crafted link; a magic link's new tab;
   * a sign-in finished in another browser) gets the same one-tap block with the default opener/amount —
   * nothing it carries is acted on. The marker leaves the address once read.
   */
  const [resumed, setResumed] = useState<null | { kind: 'chat'; body: string } | { kind: 'offer' }>(null)
  const resumeRan = useRef(false)
  /** What a sign-in left for this listing to finish; `asked` = a question that will be sent by itself. */
  const resumeDecision = () => {
    const d = decideResume({
      urlKind: addressResumeKind(),
      intent: readIntent(),
      kinds: ['chat', 'offer'],
      matches: (it) => (it.payload as { listingId?: unknown }).listingId === listingId,
    })
    return { d, asked: d.action === 'act' && d.intent.kind === 'chat' && (d.intent.payload as IntentPayload['chat']).asked === true }
  }
  /** The question a sign-in is sending by itself — kept for the 8-second backstop (above). */
  const askedBody = useRef<string | null>(null)
  /** The resume's scroll-into-view, cleared on unmount: a bare timeout fired 150 ms later into a document that was
   *  gone — in a test that ended inside that window, an unhandled `document is not defined` that failed CI. */
  const resumeScroll = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(resumeScroll.current), [])
  useEffect(() => {
    if (resumeRan.current || loading) return
    const urlKind = addressResumeKind()
    const ours = urlKind === 'chat' || urlKind === 'offer'
    if (!user) {
      if (ours) stripResumeFromAddress()
      return
    }
    if (!identityLoaded || !accountType) return
    const { d } = resumeDecision()
    if (d.action === 'none') return
    resumeRan.current = true
    stripResumeFromAddress()
    if (d.action === 'act' && !takeIntent(d.intent.nonce)) return
    const kind = d.action === 'act' ? d.intent.kind : d.kind
    if (kind === 'offer') {
      if (!canOffer) return // a fixed-price listing has no offer to reopen
      const pct = d.action === 'act' ? discountFor((d.intent.payload as IntentPayload['offer']).offerAmount, price, MAX_DISCOUNT) : null
      if (pct !== null) setDiscount(pct)
      setResumed({ kind: 'offer' })
    } else {
      if (planning) return
      const chat = d.action === 'act' ? (d.intent.payload as IntentPayload['chat']) : null
      if (chat?.asked === true) {
        // The busy label is the only thing to see: the page is on its way to the chat.
        askedBody.current = chat.body
        setBusyWith('chat'); setBusy(true)
        send({ body: chat.body })
        return
      }
      setResumed({ kind: 'chat', body: chat?.body ?? opener() })
    }
    resumeScroll.current = window.setTimeout(() => document.getElementById('contact')?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' }), 150)
  }, [user, loading, identityLoaded, accountType])

  // Touch feedback on the two highest-commitment taps in the app. Fired in the gesture
  // handler (never in send(), which also runs from the deferred auth drain — a buzz
  // arriving after the fact would confirm a tap the user has already forgotten about).
  //  · Chat now = a light tap: it acknowledges the press, the thread is the real payoff.
  //  · Send offer = the success texture, but ONLY when the offer will actually go out.
  //    A signed-out tap just opens sign-in — a normal gate, neither a success (lying) nor
  //    an error (punishing a guest for being a guest) — so it gets the same light tap.
  /**
   * ⚠️ THE PLANNER OPENS THE FORM; IT DOES NOT SAY HELLO. This button used to post
   * "Hi! I'd like to plan a trip to Vietnam." and stop there, on the theory that the line "doubles
   * as the wizard's cue". Nothing read it as a cue — the wizard is started by its own chip — so the
   * owner tapped it ten times on 2026-07-27/28 and got ten identical messages and no form
   * ("when i click plan my trip it just sends message instead of giving me the form"). A CTA that
   * names a form has to produce one.
   *
   * The canned opener stays for ORDINARY listings, where it is doing real work: it is a stranger's
   * first line to a seller, and typing it is the friction the one-tap flow exists to remove. There
   * is no equivalent for the desk's own planning service.
   */
  // `setBusy(true)` sits in the GESTURE handler, not in send(), for the same reason the haptic
  // does: send() also runs from the deferred auth drain, and a spinner starting there would
  // appear without a tap behind it.
  // ⚠️ THE `busy` GUARD IS LOAD-BEARING, NOT COSMETIC. Without it a second tap during the wait
  // calls stashCompose again and pushes a second navigation — and the whole reason this state
  // exists is that a silent button INVITES a second tap. `aria-disabled` announces it; this
  // returns early so the announcement is true.
  const chatNow = () => {
    if (busy) return
    hapticTap(); setBusyWith('chat'); setBusy(true); send(planning ? { plan: true } : { body: opener(), ask: true })
  }
  /** "Send" on the resumed opener — the same tap as Chat now, with the same guard. */
  const sendResumed = () => {
    if (busy || resumed?.kind !== 'chat') return
    hapticTap(); setBusyWith('resume'); setBusy(true); send({ body: resumed.body })
  }
  /** The PDP's own "Sign in to make an offer": an offer intent with no amount (none was chosen yet). */
  const gateOffer = () => {
    const resume = writeIntent('offer', { listingId, offerAmount: null }, `${window.location.pathname}${window.location.search}`)
    openSignIn({ listingTitle: shownTitle, listingImage, sellerName, gate: 'offer', resume })
  }
  const sendOffer = () => {
    if (!canOffer) return
    // ⚠️ THE SAME GUARD, BECAUSE THE TWO BUTTONS SHARE `send()`. Gating only `chatNow` left the
    // double-send reachable through the adjacent control: during "Opening chat…" a tap on Send
    // offer fired a second stashCompose + push and clobbered the stashed opener. A reviewer caught
    // that the guard's own comment claimed more than the code did. If a third caller of send() is
    // ever added, it needs this line too.
    if (busy) return
    setBusyWith('offer')
    setBusy(true)
    if (user) hapticConfirm()
    else hapticTap()
    send({ offerAmount: offerPrice })
  }

  // Deep-link (/listings/id#contact): scroll the composer into view. ?offer=N (a card
  // quick-offer) pre-sets the slider to that discount; a plain #contact just brings the
  // composer into view — a shared link must NOT auto-fire a message.
  useEffect(() => {
    if (typeof window === 'undefined' || window.location.hash !== '#contact') return
    const offerParam = Number(new URLSearchParams(window.location.search).get('offer'))
    // Ignore a stray ?offer= on a fixed-price listing (stale card link) — no offers here.
    const quickOffer = negotiable && Number.isFinite(offerParam) && offerParam >= 1 && offerParam <= MAX_DISCOUNT ? Math.round(offerParam) : null
    const t = window.setTimeout(() => {
      document.getElementById('contact')?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })
      if (quickOffer != null) setDiscount(quickOffer)
    }, 150)
    return () => window.clearTimeout(t)
  }, [])

  // The SellerCard's "Chat now" sends the opener directly (one tap → live thread).
  // (There was an 'eno:open-offer' listener here too; it existed to un-collapse the
  // offer, nothing dispatches it any more, and the offer no longer collapses.)
  useEffect(() => {
    const onChat = () => chatNow()
    window.addEventListener('eno:chat-now', onChat)
    return () => window.removeEventListener('eno:chat-now', onChat)
  }, [canOffer, user, loading])

  // "Chat now" is now this composer's OWN primary CTA (moved here 2026-07-17 when the seller card
  // was consolidated into the shop-on-top link, which took over the identity/trust). chatNow() sends
  // the canned opener straight to a thread and gates guests to sign-in; the composer still ALSO
  // answers the eno:chat-now event (the mobile action bar).
  // 14px in body ink from lg (2026-11-07 audit), with the safety strip and Report/Block under it: at 12px in the quietest grey,
  // how contact works read as fine print under a desktop's CTA. A phone keeps 12px.
  // …13px on a phone since 2026-11-14 (owner-approved, cook r05 "rental-c" and "item": the meta role, nothing under 13);
  // md–lg keeps its 12px, lg its 14.
  // The words live in src/lib/contact-line.ts (the desk's "what the tap does", a partner's "no number is shared", everyone
  // else's "request their number"), shared with the goods sheet's in-page copy (`lineInPage`).
  const lineKind = planning ? 'plan' : sellerIsPartner ? 'partner' : 'person'
  // `noPersonLine` (hub question 48): a goods listing's person seller has no line here.
  const noLine = noPersonLine && lineKind === 'person'
  const safetyLine = noLine ? null : (
    <p className={cn('max-md:text-center max-md:text-t-meta md:text-xs text-muted-foreground lg:text-sm lg:text-body', pinned && 'max-md:text-balance', pinned && lineInPage && 'max-md:hidden')}>
      {contactLine(lineKind, tr)}
    </p>
  )
  // The pinned column's 4px between the button and its line; none when the line is said in the page (`lineInPage`) or not at all.
  const pinnedGap = pinned ? (lineInPage || noLine ? 'max-md:space-y-0' : 'max-md:space-y-1') : undefined
  const chatButton = (
    <Button
      type="button"
      variant={secondary ? 'outline' : 'cta'}
      size="none"
      ref={chatRef}
      onClick={chatNow}
      // A guest's question sheet starts downloading as the finger lands; a failure is the click's to handle.
      onPointerDown={() => { if (!user && !planning && askKind) loadAskSheet().catch(() => {}) }}
      // The page's primary control, for the pinned bar that mirrors it once this has scrolled away (pdp-action-bar.tsx).
      data-pdp-primary="chat"
      // No `active:scale-100` here. It used to sit alongside `press` to stop ui/button's
      // `active:scale-[0.97]` compounding with the press shrink — but .press now writes the
      // same `scale` property from @layer components, so the button's own value simply wins
      // and there is nothing to cancel. Keeping the class would now READ as "no press feel"
      // and actually DELIVER it, silently killing the tactile press on the PDP's main CTA.
      // ⚠️ `min-h-11` = 44px, THE TAP FLOOR — this is the PDP's primary action and it measured
      // 366×40 (`size="none"` + `py-2.5` leaves 20px of padding around a 20px line). 40px is
      // under the 44px minimum every touch guideline agrees on, on the one control the whole
      // page exists to get pressed. A floor, not fixed padding, so a wrapped label grows past
      // it instead of being clipped.
      // `aria-busy` rather than `disabled`: a disabled button drops out of the a11y tree and stops
      // announcing, so a screen-reader user would hear silence exactly when a sighted user sees the
      // spinner. `aria-disabled` + the guard in chatNow blocks the double-send instead.
      aria-busy={busy}
      aria-disabled={busy}
      // `aria-disabled:cursor-wait` — a reviewer noted an inert control still offering a click-me
      // cursor. The button stays visually undimmed on purpose: it is not disabled, it is working.
      className={cn('press flex min-h-11 w-full items-center justify-center gap-1.5 py-2.5 cursor-pointer aria-disabled:cursor-wait', secondary && 'whitespace-normal leading-tight', pinned && 'max-md:min-h-12 max-md:gap-2 max-md:rounded-xl max-md:text-base max-md:[&_svg:not([class*=size-])]:size-5', besidePrice && 'max-md:w-auto max-md:min-w-38 max-md:shrink-0 max-md:px-5.5')}
    >
      {busy
        // ⚠️ THE LABEL CHANGES, NOT JUST THE ICON. A spinner beside an unchanged "Chat now" reads
        // as the button still asking to be pressed. Naming the state — "Opening chat…" — is what
        // makes the wait legible, and it is the difference the status heuristic was scoring.
        // ⚠️ ONE LABEL FOR BOTH BRANCHES, DELIBERATELY. The planning branch first said "Opening the
        // planner…", which reads better — and was wrong twice over. Both branches do the same
        // thing (open a chat thread), so the extra wording bought nothing; and it would have put
        // NEW itinerary vocabulary into `ui-strings.ts`, the catalogue eno.vn ships to every
        // browser. The planning branch cannot render on the marketplace edition (the PDP resolves
        // through `scopedListingWhere`, which excludes the desk's rows) but the STRING would still
        // be in the artifact, and that is the standard this repo holds the edition split to. A
        // reviewer flagged it; adding a licensing surface for a nicer verb is a bad trade.
        ? <><Loader2 className="h-4 w-4 animate-spin" /> {tr('Opening chat…', 'Đang mở khung chat…')}</>
        : planning
          ? <><Route className="h-4 w-4" /> {tr('Plan my trip in chat', 'Lên lịch trình trong chat')}</>
          : <><MessageCircle className="h-4 w-4" /> {tr('Chat now', 'Chat ngay')}</>}
    </Button>
  )

  /**
   * The resumed opener (UX3 J5) — what the guest asked to send, ready, one tap away. The bubble is the
   * message as it will be posted; nothing here sends it but "Send". The ✕ just puts it away.
   */
  const resumeChat = resumed?.kind === 'chat' ? (
    <div data-resume="chat" className="rounded-2xl bg-accent p-3">
      <div className="flex items-start justify-between gap-2">
        <p className="pt-0.5 text-xs font-semibold text-body">{tr('You’re signed in — send your message?', 'Bạn đã đăng nhập — gửi tin nhắn này?')}</p>
        <CloseButton size="2xs" onClick={() => setResumed(null)} className="-mr-1 -mt-0.5 shrink-0" />
      </div>
      <p className="mt-2 w-fit max-w-full rounded-2xl bg-card px-3 py-2 text-sm text-foreground">{resumed.body}</p>
      <Button
        type="button"
        variant="cta"
        size="none"
        loading={busy}
        onClick={sendResumed}
        className="press mt-3 flex min-h-11 w-full items-center justify-center gap-1.5 py-2.5 cursor-pointer"
      >
        <Send className="h-4 w-4" /> {tr('Send', 'Gửi')}
      </Button>
    </div>
  ) : null
  /** The offer reopened after sign-in (UX3 J5): one line, above the offer, saying whose turn it is. */
  const resumeOffer = resumed?.kind === 'offer' ? (
    <Alert data-resume="offer" tone="info" appearance="flat" size="xs" icon={<Info className="h-4 w-4" />}>
      {tr('You’re signed in — check your offer, then tap Send offer.', 'Bạn đã đăng nhập — xem lại giá đề nghị rồi bấm Gửi đề nghị.')}
    </Alert>
  ) : null

  // Fixed-price listing: no offer → Chat now + the safety reminder. The rental sheet's tier (`barPrice`): the price and Chat now
  // share one row below md (a plain block from md, the price display:none there), the line under both.
  if (!canOffer) {
    const action = besidePrice
      ? <div className="max-md:flex max-md:items-center max-md:gap-4"><div aria-hidden className="min-w-0 flex-1 md:hidden">{barPrice}</div>{chatButton}</div>
      : chatButton
    return <div className={cn('space-y-2', pinnedGap)}>{resumeChat}{action}{safetyLine}{askSheet}</div>
  }

  // `data-auth-settled` only on the panel shown once auth has ANSWERED "no user" — the e2e contact gate waits for it:
  // the copy server-rendered for `no-session` (below) is on screen before React has attached a single handler.
  const guestPanel = (settled: boolean) => (
    <div className="space-y-2" data-auth-settled={settled || undefined}>
      {chatButton}
      <Button
        type="button"
        variant="bare"
        size="none"
        onClick={gateOffer}
        // `active:scale-100` dropped — see the note on chatButton above.
        // `min-h-11` for the same reason as chatButton above — this measured 366×40 too, and
        // it is the second-most-important action on the page.
        // `items-center` comes WITH the floor and is not optional: a min-height taller than the
        // content leaves the icon and label hanging at the top of the box without it.
        // ⚠️ Horizontal alignment is deliberately NOT touched. A `justify-center` briefly rode
        // along here and a reviewer flagged it as an undisclosed visual change — correct: this
        // row is left-aligned today, that is a design decision nobody asked to revisit, and a
        // tap-target fix is the wrong place to smuggle one.
        className="press flex min-h-11 w-full cursor-pointer items-center gap-1.5 py-2.5 font-bold text-accent-foreground hover:bg-tint"
      >
        <Tag className="h-4 w-4" /> {tr('Sign in to make an offer', 'Đăng nhập để trả giá')}
      </Button>
      {safetyLine}
    </div>
  )
  const offerPanel = (
    <div className="space-y-2">
      {resumeChat}
      {resumeOffer}
      {/* The offer is always open on a negotiable listing (user decisions 2026-07-14:
          haggling is the norm here, so it opens at a default discount). There's no
          close ✕ and no "Make an offer" trigger — nothing to close it TO: leaving the
          slider untouched already costs the buyer nothing, and Chat now sits beside
          Send offer (owner 2026-07-18: one 70/30 row) for anyone who doesn't want
          to haggle. The standalone full-width Chat now remains for fixed-price and
          signed-out listings above. */}
      <div className="rounded-2xl bg-accent p-3">
        <span className="text-xs font-semibold text-body">{tr('Your offer', 'Giá đề nghị')}</span>
        <div className="mt-1 flex items-baseline gap-2">
          <span className="text-2xl font-bold text-price tabular-nums"><SampleFigure text={formatMoneyFull(offerPrice, currency, locale)} drawn={loading} /></span>
          {/* text-body, not muted-foreground: muted was under AA on the bg-accent tint (4.16:1 at #737373 —
              axe caught it on the PDP). Since 2026-11-12 muted (#595959) is 6.14:1 there; body stays the louder ink. */}
          <span className="text-xs font-semibold text-body"><SampleFigure text={`−${discount}%`} drawn={loading} /></span>
        </div>
        <EnoSlider
          min={0} max={MAX_DISCOUNT} step={1} value={discount}
          onChange={setDiscount}
          aria-label={tr('Discount', 'Mức giảm')}
          className="mt-2"
        />
        <div className="flex justify-between text-3xs font-medium text-ink-4">
          <span>{tr('Asking', 'Giá rao')}: {formatMoneyFull(price!, currency, locale)}</span>
          <span><SampleFigure text={`−${MAX_DISCOUNT}%`} drawn={loading} /></span>
        </div>
        <div className="mt-3 flex gap-2">
          {/* ⚠️ THE SAME BUSY CONTRACT AS chatButton ABOVE, NOW ON BOTH BUTTONS OF THIS ROW: the one pressed shows
              ui/button's spinner (`loading`), the other goes inert (`aria-disabled`; the guard in sendOffer/chatNow is
              what refuses the tap). And the 44px floor: both measured 40px (`py-2.5` around a 20px line), on the
              row a buyer presses to make an offer (Emil-skills audit, contact). */}
          <Button
            variant="cta"
            size="none"
            onClick={sendOffer}
            loading={busy && busyWith === 'offer'}
            aria-disabled={busy || undefined}
            className="flex min-h-11 min-w-0 basis-[70%] items-center justify-center gap-2 rounded-xl py-2.5 text-sm transition active:scale-[0.96] cursor-pointer aria-disabled:cursor-wait"
          >
            <Send className="h-4 w-4 shrink-0" />
            <span className="truncate">{tr('Send offer', 'Gửi đề nghị')} · <SampleFigure text={formatMoneyFull(offerPrice, currency, locale)} drawn={loading} /></span>
          </Button>
          <Button
            type="button"
            variant="bare"
            size="none"
            onClick={chatNow}
            loading={busy && busyWith === 'chat'}
            aria-disabled={busy || undefined}
            // `active:scale-100` dropped — see the note on chatButton above.
            className="press flex min-h-11 min-w-0 basis-[30%] items-center justify-center gap-1.5 rounded-xl bg-card py-2.5 text-sm font-bold text-accent-foreground hover:bg-tint cursor-pointer aria-disabled:cursor-wait"
          >
            <MessageCircle className="h-4 w-4 shrink-0" /> <span className="truncate">{tr('Chat now', 'Chat ngay')}</span>
          </Button>
        </div>
        {/* eno is not a party to an offer, under the button that sends one (2026-10-01) — a label only. */}
        <OfferPartiesNote className="mt-2" />
      </div>

      {safetyLine}
    </div>
  )
  // ⚠️ WHILE AUTH IS STILL LOADING, the panel is decided by the cookie, not guessed. `no-session` (html.no-session,
  // set before paint when the document has no Supabase cookie — globals.css) shows a guest the guest panel from the
  // first paint, and anyone with a cookie keeps the offer panel. Both used to get the offer panel until auth
  // resolved, so a guest saw the signed-in slider and then watched it collapse into "Sign in to make an offer"
  // (Emil-skills audit, contact). The variant is consumed only while loading, as globals.css requires.
  // ⛔ TWO FIXED SLOTS, IN EVERY STATE: the offer panel first, the guest panel second, each present or not and its
  // class toggled — never a different tree shape for "loading" and "answered". A first draft returned a fragment
  // while loading and the bare panel after, so React rebuilt the offer panel the moment auth answered: a slider
  // mid-drag let go, a focused Send offer threw focus to <body> — on exactly the page a sign-in return lands on,
  // while auth is loading (review, 2026-10-07).
  return (
    <>
      {(loading || user) && <div className={loading ? 'no-session:hidden' : undefined}>{offerPanel}</div>}
      {(loading || !user) && <div className={loading ? 'hidden no-session:block' : undefined}>{guestPanel(!loading)}</div>}
      {askSheet}
    </>
  )
}
