'use client'

import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type CSSProperties } from 'react'
import { flushSync } from 'react-dom'
import { useRouter } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Volume2, XBare } from '@/components/ui/icons'
import { askForHelp, CONCIERGE_OPEN_EVENT, isFormPath } from '@/lib/concierge/client'
import { GUIDE_STILL } from '@/lib/concierge/mascot-assets'
import { dueLine, ENTER_AT_MS, ENTER_BY_MS, LINE_GAP_MS, LINE_STAYS_MS, type BubbleLine, type MascotLine } from '@/lib/concierge/mascot-lines'
import { fieldHeld, holdField, releaseField } from '@/lib/concierge/held-field'
import { answerMascotCall, closeMascot, mascotSaid, noteMascotSaid, setMascotHere, setMascotRoom, useMascotCalled } from '@/lib/concierge/mascot-visit'
import { MASCOT_CLIPS } from '@/lib/concierge/mascot-voice'
import { typedTextHere } from '@/lib/concierge/typed-text'
import { useConsentCard, useConsentClearance } from '@/lib/consent-clearance'
import { useTabBarGone } from '@/lib/tab-bar-gone'
import { variantOfLanguage } from '@/lib/lang-variant'
import { prefersReducedMotion } from '@/lib/reduced-motion'
import { cn } from '@/lib/utils'
import { GuideMascot } from './mascot'
import { loadMotion } from './mascot-motion'
import { MascotPanel, useEscape } from './mascot-panel'
import { BYE_MS, useMascotSearch } from './mascot-search'
import { useClearSpot } from './use-clear-spot'

/** The walk in and the wave after it (motion.blood `roam` over ≤ 96 px: at most 1.9 s and 1.44 s). */
const ARRIVE_MS = 3_400
/** On a slow phone this code itself can land after ENTER_BY_MS: the pictures still get this long, or the walk would never be seen there. */
const PICTURES_MS = 1_000
/** How far the bird and its ✕ reach above their corner; back-to-top.tsx stands above that. */
const REACH_PX = 104
/** Bars pinned to the bottom of the screen that the bird stands on: a listing's contact bar, the wizard's Publish bar, a chat's
 *  composer; and the cards that float there over it (`data-mascot-clear`: the language card, the app-install card). */
const BARS = '[data-fab-clear], [data-mascot-clear], .chat-footer, #contact[data-pin-action]'
/**
 * What it steps aside for: a dialog, a sheet or anything with a scrim, only while OPEN (back-to-top.tsx says why the scrim's guards
 * are there); a hand-rolled modal (the phone's Account panel, a photo full screen; a Base UI popup says `data-open` and has its slot
 * here, the cookie card none); the keyboard, the phone's open search, the talk window and the app's page sheet. A plain menu or popover just opens over it.
 * ⛔ Looked up here, not written as `[body:has(…)_&]:hidden` classes: design-lint bans a third file with those, they restyle the
 * whole document on every insertion.
 */
const COVERS = '[data-slot=dialog-content], [data-slot=sheet-content], [data-slot=alert-dialog-content], .overlay-scrim:not([hidden],[data-closed]), [role=dialog][aria-modal=true]:not([data-open]), html.app-sheet, html[data-concierge]'
/** …and somebody typing. ⛔ Not when it is the mascot's own panel they type in (or its held field): it would hide under its own keyboard. */
const TYPING = 'html.kb-open, html[data-phone-search]'
const typingElsewhere = () => document.querySelector(TYPING) !== null && !fieldHeld() && !document.activeElement?.closest('[data-mascot-panel]')
/** How far left of the screen's edge the bubble reaches. */
const BUBBLE_REACH_PX = 340
/** The cookie line needs this much over its card. */
const ROOM_FOR_A_LINE_PX = 360
/** The header's "Ask eno AI", where it can be seen. */
const askButton = () => Array.from(document.querySelectorAll<HTMLElement>('[data-ask-eno]')).find((el) => el.getClientRects().length > 0) ?? null
const PC = '(min-width: 64rem) and (pointer: fine)'
const onPc = () => window.matchMedia(PC).matches
const watchPc = (f: () => void) => { const m = window.matchMedia(PC); m.addEventListener('change', f); return () => m.removeEventListener('change', f) }
/** A clip is 13 s at most: one the phone paused or the network lost never leaves the bird talking. */
const CLIP_MAX_MS = 20_000
/** After its last word: a loudspeaker is a little behind, and the microphone must not hear the bird. */
const CLIP_TAIL_MS = 250
/** A question without a clip gets this long to be read before it listens. */
const UNSPOKEN_MS = 1_200
/** By then the search that was open has closed, and the surroundings were looked at again. */
const FRESH_MS = 400

/** What the page puts in the bird's way: the height of a bar pinned under it, and whether a popup owns the screen. */
function useSurroundings(path: string): { bar: number; lift: number; covered: boolean; /** The cookie card stands right on the phone's tab bar. */ joined: boolean } {
  const [at, setAt] = useState({ bar: 0, lift: 0, covered: false, joined: false })
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    let raf = 0
    const look = () => {
      clearTimeout(timer)
      timer = undefined
      cancelAnimationFrame(raf)
      raf = 0
      let bar = 0
      let card = 0
      for (const el of Array.from(document.querySelectorAll<HTMLElement>(BARS))) {
        // A listing's contact card is a bar only where the page pins it; elsewhere it is part of the page.
        if (el.id === 'contact' && getComputedStyle(el).position !== 'fixed') continue
        const r = el.getBoundingClientRect()
        const floats = el.hasAttribute('data-mascot-clear')
        // Only a bar standing at the bottom, in the bird's own column (the chat list beside a thread is not); a floating card in the
        // bubble's column too, since it lies over the bubble (a tablet, where the card is centred).
        if (r.height > 0 && r.top < window.innerHeight && r.bottom > window.innerHeight / 2 && r.right > window.innerWidth - (floats ? BUBBLE_REACH_PX : 100)) {
          if (floats) card = Math.max(card, window.innerHeight - r.top)
          else bar = Math.max(bar, window.innerHeight - r.top)
        }
      }
      // back-to-top.tsx knows the bars itself, not the cards: how much higher than its bar or its floor a card puts the bird.
      const floor = window.matchMedia(PC).matches ? 8 : 56
      const next = { bar: Math.round(Math.max(bar, card)), lift: Math.round(Math.max(0, card - Math.max(bar, floor))), covered: document.querySelector(COVERS) !== null || typingElsewhere(), joined: document.querySelector('[data-consent-joined]') !== null }
      setAt((p) => (p.bar === next.bar && p.lift === next.lift && p.covered === next.covered && p.joined === next.joined ? p : next))
    }
    const frame = () => { raf ||= requestAnimationFrame(look) }
    const soon = () => { timer ??= setTimeout(look, 120) }
    // A bar or card that slides, or is carried by a box that slides, is read again where it lands.
    const onSlid = (e: Event) => { if (e.target instanceof Element && (e.target.matches(BARS) || e.target.querySelector(BARS))) frame() }
    frame()
    window.addEventListener('scroll', frame, { passive: true })
    window.addEventListener('resize', frame, { passive: true })
    document.addEventListener('transitionend', onSlid)
    document.addEventListener('animationend', onSlid)
    document.addEventListener('focusin', soon)
    const seen = new MutationObserver(soon)
    seen.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'data-closed', 'aria-modal'] })
    seen.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'data-concierge', 'data-phone-search'] })
    return () => {
      clearTimeout(timer)
      cancelAnimationFrame(raf)
      window.removeEventListener('scroll', frame)
      window.removeEventListener('resize', frame)
      document.removeEventListener('transitionend', onSlid)
      document.removeEventListener('animationend', onSlid)
      document.removeEventListener('focusin', soon)
      seen.disconnect()
    }
  }, [path])
  return at
}

/** The walking bird, its ✕ and its speech bubble — loaded by mascot-helper.tsx once the page has settled. */
export function MascotHelperBody({ path, away, enterAt }: { path: string; away: boolean; enterAt: number }) {
  const router = useRouter()
  const { lang, tr } = useLanguage()
  const { user, loading, openSignIn } = useAuth()
  const signedIn = loading ? null : !!user
  const clearance = useConsentClearance()
  // Under the cookie card the bar holds still (globals.css `[data-consent-joined]`), and the bird stands over that card.
  const barGone = useTabBarGone() && !clearance
  const pc = useSyncExternalStore(watchPc, onPc, () => false)
  const cookieCard = useConsentCard()
  const { bar, lift, covered, joined } = useSurroundings(path)
  const filling = isFormPath(path)
  const root = useRef<HTMLDivElement>(null)
  const [box, setBox] = useState<HTMLElement | null>(null)
  const place = useCallback((el: HTMLDivElement | null) => { root.current = el; setBox(el) }, [])
  const bird = useRef<HTMLButtonElement>(null)
  const walk = useRef<HTMLDivElement>(null)

  // ── The entrance: once per page load (this component outlives client navigations) ──
  const [stage, setStage] = useState<'waiting' | 'walking' | 'home'>('waiting')
  /** The walk starts this many px right of its place: the bird's own width and the margin beside it. */
  const [room, setRoom] = useState(0)
  useEffect(() => {
    if (away || stage !== 'waiting') return
    let gone = false
    const timers: ReturnType<typeof setTimeout>[] = []
    const after = (ms: number) => new Promise<void>((resolve) => { timers.push(setTimeout(resolve, Math.max(0, ms))) })
    const saver = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData
    const walks = !saver && !prefersReducedMotion() && typeof WebAssembly !== 'undefined'
    // In the cache before it is drawn: the first visible frame is the bird, not a gap.
    new Image().src = GUIDE_STILL
    const ready = walks ? loadMotion(true).then(() => true, () => false) : Promise.resolve(false)
    let onFront: (() => void) | undefined
    void (async () => {
      await after(enterAt - Date.now())
      const walking = await Promise.race([ready, after(Math.max(PICTURES_MS, enterAt - Date.now() + ENTER_BY_MS - ENTER_AT_MS)).then(() => false)])
      // Opened in a background tab: it comes in when somebody is looking.
      if (document.hidden) await new Promise<void>((resolve) => { onFront = () => { if (!document.hidden) resolve() }; document.addEventListener('visibilitychange', onFront) })
      if (gone) return
      if (walking) setRoom(window.matchMedia(PC).matches ? 96 : 72)
      setStage(walking ? 'walking' : 'home')
    })()
    return () => {
      gone = true
      timers.forEach(clearTimeout)
      if (onFront) document.removeEventListener('visibilitychange', onFront)
    }
  }, [away, stage, enterAt])
  useEffect(() => {
    if (stage !== 'walking') return
    const t = setTimeout(() => setStage('home'), ARRIVE_MS)
    return () => clearTimeout(t)
  }, [stage])

  const here = stage !== 'waiting' && !away

  const words: Record<Exclude<BubbleLine, 'search'>, string> = {
    welcome: tr("Hi! I'm eno's helper. I can help you find things and get around eno.", 'Chào bạn! Mình là trợ lý của eno. Mình giúp bạn tìm đồ và xem các trang trên eno.'),
    cookies: tr("This card asks about optional cookies. They stay off unless you allow them. You can accept, reject or customize. It's your choice.", 'Thẻ này hỏi về cookie không bắt buộc. Chúng luôn tắt cho đến khi bạn cho phép. Bạn có thể chấp nhận, từ chối hoặc tùy chỉnh. Bạn tự chọn nhé.'),
    'sign-in': tr('Want to save listings and message sellers? I can help you sign in or sign up.', 'Bạn muốn lưu tin và nhắn cho người bán? Mình giúp bạn đăng nhập hoặc đăng ký nhé.'),
    tap: tr('Tap me and tell me what you need.', 'Chạm vào mình và nói bạn cần gì nhé.'),
    later: tr("I can help once you're done here.", 'Bạn làm xong ở đây rồi mình giúp nhé.'),
  }

  // ── Its voice: a clip, only ever the answer to the visitor's own tap ──
  const [talking, setTalking] = useState(false)
  /** One player for every clip: iOS lets it speak again after the wait for a search, once a tap has started it. */
  const player = useRef<HTMLAudioElement | null>(null)
  /** The clip under way, so the end of an earlier one is nobody's. */
  const clip = useRef(0)
  /** Who waits for its end, and is told when it is cut short. */
  const after = useRef<((spoken: boolean) => void) | null>(null)
  const hush = useCallback(() => {
    clip.current++
    player.current?.pause()
    setTalking(false)
    const f = after.current
    after.current = null
    f?.(false)
  }, [])
  // Khmer and the other languages with no clip: the bubble alone.
  const clips = MASCOT_CLIPS[lang.split('-')[0]]
  const clipOf = (line: BubbleLine | MascotLine) => (line === 'later' ? undefined : clips?.[line])
  /** One line after the other. `then`: told once that all of it was said (or shown long enough to be read, without a clip), or false. */
  const say = (lines: readonly (BubbleLine | MascotLine)[], then?: (spoken: boolean) => void) => {
    hush()
    after.current = then ?? null
    const mine = clip.current
    const done = () => { if (clip.current !== mine) return; const f = after.current; after.current = null; hush(); f?.(true) }
    const wait = (ms: number) => { setTalking(false); if (then) setTimeout(done, ms); else done() }
    const urls = lines.map(clipOf).filter((u) => u !== undefined)
    const next = (i: number) => {
      if (clip.current !== mine) return
      if (i >= urls.length) { wait(urls.length ? CLIP_TAIL_MS : UNSPOKEN_MS); return }
      const audio = (player.current ??= new Audio())
      let over = false
      const on = () => { if (!over && clip.current === mine) { over = true; next(i + 1) } }
      // A phone that will not play it: the words stand there to be read.
      const failed = () => { if (!over && clip.current === mine) { over = true; wait(UNSPOKEN_MS) } }
      audio.muted = false
      audio.src = urls[i]
      audio.onended = on
      audio.onerror = failed
      // Paused by the phone or the headset: over. The last clip's pause can be told after this one began, and a clip's own end pauses it.
      audio.onpause = () => { if (audio.paused && !audio.ended && !over && clip.current === mine) hush() }
      setTalking(true)
      void audio.play().catch(failed)
    }
    next(0)
  }
  useEffect(() => {
    if (!talking) return
    const t = setTimeout(hush, CLIP_MAX_MS)
    return () => clearTimeout(t)
  }, [talking, hush])
  /** Started, and silent: in the press that begins a spoken conversation. */
  const wake = () => {
    const audio = (player.current ??= new Audio())
    const url = clipOf('look')
    if (!url) return
    audio.onended = audio.onerror = audio.onpause = null
    audio.muted = true
    audio.src = url
    const quietly = () => { if (audio.muted) { audio.pause(); audio.muted = false } }
    void audio.play().then(quietly, quietly)
  }
  // The guide's own window speaks for itself, and a page out of sight says nothing.
  useEffect(() => {
    const hidden = () => { if (document.hidden) hush() }
    window.addEventListener(CONCIERGE_OPEN_EVENT, hush)
    document.addEventListener('visibilitychange', hidden)
    return () => { document.removeEventListener('visibilitychange', hidden); window.removeEventListener(CONCIERGE_OPEN_EVENT, hush); player.current?.pause() }
  }, [hush])

  // ── The bubble: one line at a time (mascot-lines.ts dueLine) ──
  /** `asked`: the visitor tapped for it, so nothing but time or the visitor takes it away. */
  const [bubble, setBubble] = useState<{ line: BubbleLine; asked: boolean; path?: string } | null>(null)
  const panel = useRef<HTMLDivElement>(null)
  /** Its search, in a panel of its own (mascot-panel.tsx). */
  const popup = useRef<HTMLDivElement>(null)
  const line = bubble?.line ?? null
  /** Who opened the panel gets the focus back once it is gone. */
  const opener = useRef<HTMLElement | null>(null)
  const giveBack = useRef(false)
  const hide = useCallback(() => {
    // ⛔ The pressed button leaves with the bubble: a keyboard's place goes to the bird, never back to the top of the page.
    if (panel.current?.contains(document.activeElement)) bird.current?.focus({ preventScroll: true })
    giveBack.current = !!popup.current?.contains(document.activeElement)
    hush()
    setBubble(null)
  }, [hush])
  useEffect(() => {
    if (line === 'search' || !giveBack.current) return
    giveBack.current = false
    const to = [opener.current, bird.current, document.getElementById('main')].find((el) => el?.isConnected && el.getClientRects().length > 0 && !el.closest('[inert]'))
    to?.focus({ preventScroll: true })
    // The bird's visibility is part of its transition: for a few frames it still counts as hidden, and takes no focus.
    let frames = 20
    const again = () => { if (document.activeElement !== document.body || frames-- < 0) return; to?.focus({ preventScroll: true }); requestAnimationFrame(again) }
    if (to) again()
  }, [line])
  /** ⛔ Said once it was heard out, dismissed or answered by a tap; never for being shown (the apps count the same way). */
  const heard = () => { if (line && line !== 'cookies' && line !== 'later' && line !== 'search') noteMascotSaid(line) }
  /** The visitor's own ✕ on the bubble. The cookie line belongs to its card: only this, or an answer, ends it for the visit. */
  const dismiss = () => { if (line === 'cookies') noteMascotSaid(line); heard(); if (line === 'search') asks.rest(); hide() }
  /**
   * ⛔ ON A PHONE IT LEAVES AND RETURNS WITH THE TAB BAR (owner, 2027-01-01: "make the mascot disappear when scrolled up with the
   * bottom navbar on mobile"; on 2026-12-31 it stayed on screen and stood on the edge). Never in the middle of what the visitor
   * asked it for: a question, its answer or its voice stays until it is over. A desktop has no bar: there it never leaves.
   */
  const tucked = barGone && !pc && !talking && !bubble?.asked
  /** A control of the page under it has the spot (use-clear-spot.ts); never in the middle of an answer. */
  const { rise, yields } = useClearSpot(walk, here && !away && !covered && !tucked && line !== 'search', !!bubble?.asked || talking, path, `${clearance} ${bar} ${barGone} ${joined}`, !pc, tucked)
  const quiet = away || covered || tucked || yields
  const later = () => { heard(); hush(); giveBack.current = !!popup.current?.contains(document.activeElement); setBubble({ line: 'later', asked: true, path }) }
  /** ⛔ Help that opens on another page never takes typed text with it: the person hears "later" and stays. */
  const mayLeave = () => {
    if (!typedTextHere()) return true
    later()
    return false
  }
  /** The question, the field and the search itself, in a panel (mascot-search.tsx). */
  const asks = useMascotSearch({ path, up: line === 'search' && !quiet, popup, say, hush, wake, show: () => setBubble((b) => (b?.line === 'search' ? b : { line: 'search', asked: true })), leave: () => { if (line === 'search') hide() }, mayLeave })
  const { over: searchOver } = asks
  // One function for good: the timers below hang on it, and a new one at every render would start them again.
  const rests = useRef(asks.rest)
  useEffect(() => { rests.current = asks.rest })
  const restSearch = useCallback(() => rests.current(), [])
  const shown = line === 'search' ? asks.text : line && words[line]
  useEffect(() => {
    if (stage !== 'home' || quiet || line) return
    const t = setTimeout(() => {
      const due = dueLine({ cookieCard, signedIn, path, filling, said: mascotSaid() })
      if (!due) return
      // A small screen with the cookie card on it has no room for a second thing about it.
      if (due === 'cookies' && window.innerHeight - clearance < ROOM_FOR_A_LINE_PX) return
      setBubble({ line: due, asked: false })
    }, LINE_GAP_MS)
    return () => clearTimeout(t)
  }, [stage, quiet, line, cookieCard, signedIn, path, filling, clearance])
  // What it says stopped being true, or the cookie card needs the word.
  useEffect(() => {
    if (!bubble) return
    const { line } = bubble
    if (away || (filling && (line === 'tap' || line === 'sign-in' || line === 'search')) || (line === 'later' && bubble.path !== path) || (line === 'cookies' ? !cookieCard : cookieCard && !bubble.asked) || ((line === 'sign-in' || line === 'search') && signedIn)) { if (line === 'search') restSearch(); hide() }
  }, [bubble, restSearch, away, filling, path, cookieCard, signedIn, hide])
  useEffect(() => {
    // ⛔ The panel the visitor opened is theirs to close.
    const stays = !line || line === 'cookies' ? null : line === 'search' ? (searchOver ? BYE_MS : null) : LINE_STAYS_MS[line]
    if (!line || stays === null || quiet || talking) return
    let t: ReturnType<typeof setTimeout>
    const end = () => {
      // Being read, or used: a pointer or the keyboard on it holds it.
      if (panel.current?.matches(':hover') || panel.current?.contains(document.activeElement)) t = setTimeout(end, 2_000)
      else {
        if (line !== 'later' && line !== 'search') noteMascotSaid(line)
        if (line === 'search') { restSearch(); hide() } else setBubble(null)
      }
    }
    t = setTimeout(end, stays)
    return () => clearTimeout(t)
  }, [bubble, line, quiet, talking, searchOver, restSearch, hide]) // `bubble`: tapped again, its time starts again

  /** The one action the bird has: a visitor types, a member talks (live talk needs an account). ⛔ The microphone waits for the window's own Start. */
  const tap = () => {
    // ⛔ Never out of a page being filled in: help there is a page away, and what is typed would be gone.
    if (filling) { releaseField(); later(); return }
    // The sign-in code has not answered yet: kept, and acted on the moment it has.
    if (signedIn === null) { setEarlyTap(path); return }
    heard()
    if (!signedIn) { hush(); asks.start(); return }
    releaseField()
    hide()
    void askForHelp(router, variantOfLanguage(lang), { mayLeave })
  }
  /** ⛔ In the tap itself: the panel and its field are there before the tap is over, or a phone raises no keyboard (mascot-search.tsx `ready`). */
  const tapNow = (by: HTMLElement | null) => {
    opener.current = by
    flushSync(() => setFresh(true))
    if (signedIn === null && !filling) holdField()
    flushSync(tap)
  }
  /** Just asked for, maybe from the phone's open search, which `covered` still sees: a hidden panel's field takes no focus. */
  const [fresh, setFresh] = useState(false)
  useEffect(() => {
    if (!fresh) return
    const t = setTimeout(() => setFresh(false), FRESH_MS)
    return () => clearTimeout(t)
  }, [fresh])
  /** The page a tap came on before it was known who is here. */
  const [earlyTap, setEarlyTap] = useState<string | null>(null)
  const act = useRef(tap)
  useEffect(() => { act.current = tap })
  useEffect(() => {
    if (earlyTap === null || (signedIn === null && earlyTap === path)) return
    // A turn later: the talk window's host has heard of the account by then, and is asked instead of remembered as closed.
    const t = setTimeout(() => { setEarlyTap(null); if (earlyTap === path) act.current(); else releaseField() }, 0)
    return () => clearTimeout(t)
  }, [earlyTap, signedIn, path])

  // Another button asked for it: here at once, without the walk, and its answer is a tap's own.
  const called = useMascotCalled()
  useEffect(() => {
    if (!called || away) return
    if (stage === 'waiting') { setStage('home'); return }
    answerMascotCall()
    act.current()
  }, [called, away, stage])

  // "Ask eno AI" anywhere on the page, signed out (client.ts askForHelp).
  const now = useRef(tapNow)
  useEffect(() => { now.current = tapNow })
  useEffect(() => {
    if (!here) return
    setMascotHere(() => now.current(document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : askButton()))
    return () => setMascotHere(null)
  }, [here])

  /** Its own ✕. The focus it takes with it goes to the page's content, as the skip link's does. */
  const close = () => {
    const inside = root.current?.contains(document.activeElement) || popup.current?.contains(document.activeElement)
    asks.rest()
    hush()
    if (inside) (askButton() ?? document.getElementById('main'))?.focus({ preventScroll: true })
    closeMascot()
  }

  const open = line === 'search'
  useEffect(() => {
    setMascotRoom(here ? REACH_PX + rise + Math.max(clearance, lift) : 0)
    return () => setMascotRoom(0)
  }, [here, clearance, lift, rise])
  useEscape(line && !open ? box : null, dismiss)
  if (!here) return null
  const clipLine = open ? asks.line : line
  const listen = clipLine && clipOf(clipLine) && (
    // No box of its own, so its mark stands under the text's left edge.
    <Button size="none" variant="bare" className="min-h-8 gap-1 text-sm text-ink-3 hover:text-foreground" onClick={() => (talking ? hush() : say([clipLine]))}>
      <Volume2 aria-hidden className="size-4" />
      {talking ? tr('Stop', 'Dừng') : tr('Listen', 'Nghe')}
    </Button>
  )
  return (
    <>
    {/* Always in the page, so a screen reader hears each line as it comes; polite, and focus never moves. Outside the bird's box, which hides. */}
    <p role="status" data-mascot-status="" className="sr-only">{!covered && shown}</p>
    <div
      ref={place} data-mascot-helper="" inert={tucked || open}
      className={cn(
        // `z-fab`: over the page and the tab bar, under every overlay and the cookie card. ⛔ The box takes no tap; its buttons do.
        'pointer-events-none fixed right-0 bottom-0 z-fab',
        // ⛔ ITS FEET STAND ON SOMETHING (owner, 2026-12-31: "looks like it walking on it"): the phone's tab bar, and the screen's edge
        // while that bar has slid away and the visitor is talking to it. A desktop has no bar: there it keeps its gap from the edge (owner, the same day). The picture is empty for its last 1/18th, under the feet.
        barGone ? '[--mascot-floor:-3.5px]' : '[--mascot-floor:calc(3.5rem+var(--tabbar-inset,0px)-3.5px)]',
        'pc:[--mascot-floor:1rem]',
        // The rise is a `translate`: a bar or the cookie card arriving is never a layout shift.
        'transition-[translate,visibility] duration-300 motion-reduce:transition-none',
        // `visibility` flips at the end of the slide out and at the start of the way back.
        tucked && 'invisible',
        // The talk window IS the mascot; the keyboard and the app's page sheet have no room for it.
        '[html[data-concierge]_&]:hidden [html.kb-open_&]:hidden [html.app-sheet_&]:hidden',
        covered && 'hidden',
        // Its face is in the panel.
        open && 'invisible',
      )}
      style={{
        // Above the floor, a pinned bar or the cookie card, whichever is highest, and never off the top of a short screen.
        translate: tucked ? '0 calc(100% + 2rem)' : `0 calc(-1 * min(max(var(--mascot-floor), ${bar ? `${bar - 3.5}px` : 'var(--mascot-floor)'}, ${clearance ? `var(--mascot-floor) + 1rem + ${clearance}px` : 'var(--mascot-floor)'}) + ${rise}px, 100dvh - 9rem))`,
      }}
    >
      {/* ⛔ Absolute, and mounted new for each line: a bubble that grew in the row moved the bird's box, a layout shift of 0.17. */}
      {line && !open && (
        <div
          key={line} ref={panel} data-mascot-bubble={line}
          className={cn(
            'absolute right-full bottom-2 mr-1.5 w-max transition-opacity duration-150',
            yields ? 'opacity-0' : 'pointer-events-auto',
            'max-w-[min(15rem,calc(100vw-6.5rem))]',
            'rounded-2xl border border-border bg-popover px-3 py-2 text-foreground shadow-overlay animate-in fade-in duration-150',
            // Its tail, toward the bird: the corner of a small turned square, wearing the bubble's own edge.
            'after:absolute after:-right-[7px] after:bottom-4 after:size-3 after:rotate-45 after:border-t after:border-r after:border-border after:bg-popover',
          )}
        >
          {/* The float keeps the ✕'s corner free and no more: the lines under it use the whole width. */}
          <p aria-hidden className="text-sm leading-tight before:float-right before:h-5 before:w-6">{shown}</p>
          <IconButton size="xs" aria-label={tr('Hide this message', 'Ẩn lời nhắn này')} className="absolute top-1 right-1 text-ink-4 hover:text-foreground" onClick={dismiss}>
            <XBare aria-hidden className="size-4" />
          </IconButton>
          {(line === 'sign-in' || clipOf(line)) && (
            <div className={cn('flex flex-wrap items-center gap-x-2 gap-y-1', line === 'sign-in' ? 'mt-1.5 mb-0.5' : '-mb-1')}>
              {line === 'sign-in' && (
                <>
                  <Button size="sm" onClick={() => { dismiss(); openSignIn() }}>{tr('Sign in or sign up', 'Đăng nhập hoặc đăng ký')}</Button>
                  <Button size="sm" variant="secondary" onClick={() => { heard(); opener.current = bird.current; flushSync(asks.start) }}>{tr('Search', 'Tìm kiếm')}</Button>
                </>
              )}
              {listen}
            </div>
          )}
        </div>
      )}
      {/* Reaches the screen's edge and is cut there, so the walk in from outside never widens the page. */}
      <div className="overflow-x-clip pr-[calc(0.5rem+max(env(safe-area-inset-right),var(--safe-area-inset-right,0px)))] pc:pr-6">
        <div
          ref={walk} data-mascot-walk=""
          // A control of the page has the spot (use-clear-spot.ts): seen and pressed by a keyboard only.
          className={cn('relative size-16 [translate:var(--guide-x,0px)_0] transition-opacity duration-150 pc:size-18', yields && 'opacity-0 [&_button]:pointer-events-none')}
          style={stage === 'walking' ? { '--guide-x': `${room}px` } as CSSProperties : undefined}
        >
          <Button
            ref={bird} type="button" variant="bare" size="none" aria-label={tr('Ask eno AI', 'Hỏi eno AI')} aria-haspopup={signedIn ? undefined : 'dialog'} data-mascot-tap="" onClick={() => tapNow(bird.current)}
            className="pointer-events-auto size-full touch-manipulation rounded-full transition-[scale] active:scale-[0.96]"
          >
            <GuideMascot
              mood={talking ? 'talk' : stage === 'walking' ? 'roam' : undefined} room={room}
              className="pointer-events-none size-full drop-shadow-sm"
            />
          </Button>
          {/* A plain ✕ on one 22 px disc, 44 px to press: it stands above the bird's head, so its hit area takes only the empty corner of the picture. */}
          {!open && (
            <IconButton
              size="xs" variant="overlay" aria-label={tr('Hide helper', 'Ẩn trợ lý')} onClick={close}
              className="pointer-events-auto absolute -top-6 right-0 text-ink-4 hover:text-foreground"
            >
              <XBare aria-hidden className="size-4" />
            </IconButton>
          )}
        </div>
      </div>
    </div>
    {open && (
      <MascotPanel
        popup={popup} hidden={covered && !fresh} pc={pc} barGone={barGone} bar={bar} talking={talking}
        // consent-clearance.ts says the card's height; only the joined one stands right on the floor.
        card={clearance ? clearance + (joined ? 0 : 16) : 0}
        onClose={dismiss} onHide={close} body={(compact) => asks.body(compact, !compact && listen)} composer={asks.composer} actions={asks.actions}
      />
    )}
    </>
  )
}
