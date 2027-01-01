'use client'

import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from 'react'
import { useRouter } from 'next/navigation'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Mic, Pause, Search } from '@/components/ui/icons'
import { Input } from '@/components/ui/input'
import { useLanguage } from '@/context/language-context'
import { safeConciergeHref } from '@/lib/concierge/client'
import type { Asked, Option, Talk } from '@/lib/concierge/converse'
import { hearOnce, type NotHeard } from '@/lib/concierge/guest-ears'
import { heldText, releaseField } from '@/lib/concierge/held-field'
import type { AskLine, MascotLine } from '@/lib/concierge/mascot-lines'
import { mascotSpokenTo, noteSpokenTo } from '@/lib/concierge/mascot-visit'
import { moveInPlace } from '@/lib/concierge/move'
import { explorerFallbackUrl } from '@/lib/explorer-presence'
import { isComposingEnter } from '@/lib/ime-enter'
import { localizedHref } from '@/lib/lang-pinned'
import { publicPathname, variantOfLanguage } from '@/lib/lang-variant'
import { cn } from '@/lib/utils'
import { compactVnd } from '@/lib/vnd'

/**
 * THE BIRD SEARCHES AND ASKS ON (owner, 2026-12-31: "make it perform search on behalf of user"; "it doesn't ask follow up
 * questions"), and since 2027-01-01 IT IS TYPED TO FIRST: one tap opens its panel with the field ready, silent. All of it on the page
 * the person is on: the question, an answer typed, tapped or spoken, what was found, over the results, and the one next question. What
 * is asked and how an answer is understood is converse.ts's, behind /api/search/understand; here is only the screen, the voice and
 * the microphone. The header's search is its own and knows nothing of this. Signed out only; a member has the live talk.
 * ⛔ NO SOUND UNASKED: opening, typing and tapping are silent. It speaks when "Listen" is pressed, and in a conversation begun by voice.
 * ⛔ THE MICROPHONE: the press of "Say it" starts it, the first time after the line about who hears it. Only after a SPOKEN answer does
 * it open again by itself, once the bird has asked its next question and is silent; for SPOKEN_MAX answers. Over for good on Stop, ✕,
 * Done, typing, one silence, a refusal, the page left or hidden. Each opening is one answer (guest-ears.ts).
 * ⛔ It names what was SEARCHED, as the server read it back from the address (understand.ts), never what it guesses was meant.
 * ⛔ converse.ts is imported for its types alone: its rules are the server's (guards.ts below).
 */
type Said = { en: string; vi: string }
type View = { href: string; said: Said[]; total: number | null }
type Why = NotHeard | 'unclear' | 'lost'
type Answered = { at: 'answer'; view: View; ask: Asked | null; /** What was wrong with the last answer: the question stands. */ why?: Why; /** It listens by itself once it has spoken. */ next?: boolean }
type Ask =
  | { at: 'question' }
  /** Who hears it, before the first microphone of the visit. */
  | { at: 'notice'; ask: Asked | null }
  /** The browser is asking for the microphone. `ask`: the question it listens for, still there to be tapped. */
  | { at: 'opening'; ask: Asked | null }
  | { at: 'listening'; ask: Asked | null; words: string }
  | { at: 'looking' }
  | Answered
  /** Nothing searched yet, and this went wrong. */
  | { at: 'sorry'; why: Why }
  | { at: 'bye' }
type Given = { text: string } | { pick: string; /** What the button opens when the rules do not answer. */ shelf?: { href: string; en: string; vi: string } }
type Reply = { end?: true; href?: string | null; said?: Said[]; total?: number | null; talk?: Talk; ask?: Asked | null }

/** The rules answer in well under a second; past this the words are searched as they are. */
const UNDERSTAND_MS = 5_000
const DOUBLE_TAP_MS = 400
const NAME = 'eno AI'
/** Answers it listens for by itself after one press. */
const SPOKEN_MAX = 6
/** Its last words leave by themselves. */
export const BYE_MS = 6_000

async function understand(body: object): Promise<Reply | null> {
  const abort = new AbortController()
  const t = setTimeout(() => abort.abort(), UNDERSTAND_MS)
  try {
    const r = await fetch('/api/search/understand', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body), signal: abort.signal })
    return r.ok ? await r.json() : null
  } catch {
    return null
  } finally {
    clearTimeout(t)
  }
}

/** `show`: put the panel (back) up; `leave`: down. `mayLeave`: the bird's own rule over typed text; it says "later" itself. */
export function useMascotSearch({ path, up, popup, say, hush, wake, show, leave, mayLeave }: {
  path: string
  /** The panel is open, and can be seen. */
  up: boolean
  popup: RefObject<HTMLDivElement | null>
  /** The lines one after the other; `then` once, with whether it came to their end. */
  say: (lines: readonly MascotLine[], then?: (spoken: boolean) => void) => void
  hush: () => void
  /** In the press that begins to speak: a phone lets the bird answer aloud, seconds later, only once a tap has started its player. */
  wake: () => void
  show: () => void
  leave: () => void
  mayLeave: () => boolean
}) {
  const router = useRouter()
  const { lang, tr } = useLanguage()
  const variant = variantOfLanguage(lang)
  const [ask, setAsk] = useState<Ask>({ at: 'question' })
  /** What is under way: a newer step, or the end, makes its answer nobody's. */
  const turn = useRef(0)
  const ears = useRef<ReturnType<typeof hearOnce> | null>(null)
  /** The conversation so far, as the rules gave it, and what stands on screen from it. */
  const talk = useRef<Talk>({})
  const last = useRef<Answered | null>(null)
  /** `auto`: it listens again by itself after the next question. */
  const voice = useRef({ auto: false, spoken: 0 })
  const stillUp = useRef(up)
  useEffect(() => { stillUp.current = up })
  /** When "Say it" was pressed: the second half of a double tap is not a "Stop". */
  const pressed = useRef(0)
  /** When the bird was tapped: "Done" may come up right under that finger. */
  const opened = useRef(0)
  /** What is typed and not sent yet. It outlives a refused microphone, a turned phone and the panel's own closing. */
  const [draft, setDraft] = useState('')
  const sent = useRef('')
  const field = useRef<HTMLInputElement | null>(null)
  /** ⛔ In the commit that mounts it, so inside the tap that opened the panel: a phone raises its keyboard for no other focus. */
  const ready = useCallback((el: HTMLInputElement | null) => {
    field.current = el
    if (!el) return
    el.focus({ preventScroll: true })
    const typed = heldText()
    releaseField()
    if (typed) setDraft(typed)
  }, [])
  /** The pressed button goes with its step: the focus stays in the panel, for Tab and Escape, and a phone's keyboard goes down over the results. */
  const keepPlace = () => {
    const el = popup.current
    const at = document.activeElement
    if (!el?.contains(at)) return
    // The form stays, and with it a keyboard's place in it.
    if (at === field.current ? matchMedia('(pointer: coarse)').matches : !at!.closest('form')) el.focus({ preventScroll: true })
  }
  const main = useRef<HTMLButtonElement>(null)
  /** All of this question's answers, on a screen that first shows two. */
  const [moreOf, setMoreOf] = useState<Asked | null>(null)

  /** Nothing under way any more, and no microphone by itself. What stands on screen is the caller's. */
  const halt = useCallback(() => {
    turn.current++
    ears.current?.cancel()
    ears.current = null
    voice.current = { auto: false, spoken: 0 }
  }, [])
  const end = useCallback(() => {
    halt()
    talk.current = {}
    last.current = null
    setAsk((a) => (a.at === 'question' ? a : { at: 'question' }))
  }, [halt])
  useEffect(() => end, [end])

  /** Back to the question that stands. */
  const stand = (why?: Why) => {
    const was = last.current
    setAsk(was ? { ...was, why, next: false } : why ? { at: 'sorry', why } : { at: 'question' })
  }

  /** The page the conversation was held on: on another it starts anew. */
  const about = useRef(path)
  /** One tap: the question and the field, in silence. Closed earlier on this page, it goes on where it was. */
  const start = () => {
    if (!mayLeave()) { releaseField(); return }
    if (about.current !== path) end()
    about.current = path
    hush()
    opened.current = Date.now()
    show()
    field.current?.focus({ preventScroll: true }) // open already: asked for again
  }

  /** The bird speaks; after a spoken answer it then listens again (`voice.auto`). */
  const speak = (lines: MascotLine[], aloud: boolean) => {
    const mine = turn.current
    if (document.hidden) { voice.current.auto = false; setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a)); return }
    if (!aloud) return // ⛔ typed or tapped: it is read, not heard
    if (!voice.current.auto) { say(lines); return }
    say(lines, (spoken) => {
      if (mine !== turn.current) return
      if (spoken && voice.current.auto && stillUp.current && !document.hidden) { listen(true); return }
      voice.current.auto = false
      setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a))
    })
  }

  /** Where the last search took the page, until it is there. */
  const going = useRef<string | null>(null)
  /** The page moves to a result, in place on the explorer. Typed text that came meanwhile keeps the page (mayLeave says so). */
  const open = (view: View, next: Asked | null) => {
    const href = safeConciergeHref(view.href)
    if (!href) { voice.current.auto = false; stand('unclear'); return }
    // Kept for when the text on the page is sent: the sentence and the conversation.
    if (!mayLeave()) { halt(); stand(); return }
    // Only what was sent: an answer typed meanwhile stays.
    setDraft((d) => (d.trim() === sent.current ? '' : d))
    const aloud = voice.current.auto
    const first = !last.current
    const u = new URL(href, window.location.origin)
    if (!moveInPlace(u, true)) {
      going.current = publicPathname(u.pathname)
      router.push(`${u.pathname}${u.search}`)
    }
    if (!next || voice.current.spoken >= SPOKEN_MAX) voice.current.auto = false
    last.current = { at: 'answer', view, ask: next }
    setAsk({ ...last.current, next: voice.current.auto })
    show()
    if (view.total === null) return
    speak([...(view.total === 0 ? ['none' as const] : first ? ['found' as const] : []), ...(next ? [next.line] : view.total > 0 ? ['look' as const] : [])], aloud)
  }

  /** "That's all", said or typed. */
  const bye = () => {
    const aloud = voice.current.auto
    setDraft((d) => (d.trim() === sent.current ? '' : d))
    end()
    setAsk({ at: 'bye' })
    if (aloud) say(['bye'])
  }

  /** One answer of the person's, `aloud` when it was spoken. */
  const step = async (said: Given, aloud: boolean) => {
    const mine = ++turn.current
    ears.current?.cancel() // tapped while it listened
    ears.current = null
    // ⛔ Typed or tapped: the spoken conversation is over, and no microphone opens by itself.
    if (!aloud) voice.current.auto = false
    hush()
    keepPlace()
    sent.current = !aloud && 'text' in said ? said.text : ''
    setAsk({ at: 'looking' })
    const got = await understand({ talk: talk.current, lang, ...('text' in said ? { text: said.text.slice(0, 200) } : { pick: said.pick }) })
    if (mine !== turn.current) return
    if (got?.end) { bye(); return }
    if (got && !got.href) {
      // Not understood: the question stands, and one who speaks hears it again.
      if (voice.current.spoken >= SPOKEN_MAX || !last.current?.ask) voice.current.auto = false
      stand('unclear')
      if (last.current?.ask && voice.current.auto) { setAsk({ ...last.current, why: 'unclear', next: true }); speak([last.current.ask.line], true) }
      return
    }
    if (got?.href) {
      talk.current = got.talk ?? {}
      open({ href: got.href, said: got.said ?? [], total: got.total ?? null }, got.ask ?? null)
      return
    }
    // No answer from the rules (the network, a busy limiter). In a conversation the question stands; before it, the words as they are,
    // in the plain search.
    voice.current.auto = false
    if (last.current) { stand('lost'); return }
    if ('text' in said) open({ href: explorerFallbackUrl(null, { q: said.text.slice(0, 200) }, variant), said: [], total: null }, null)
    else if (said.shelf) open({ href: localizedHref(said.shelf.href, variant), said: [{ en: said.shelf.en, vi: said.shelf.vi }], total: null }, null)
  }

  /** `itself`: the bird listens on after its own question; else "Say it" was pressed. */
  const listen = (itself = false) => {
    const about = last.current?.ask ?? null
    if (!itself && ask.at === 'notice' && Date.now() - pressed.current < DOUBLE_TAP_MS) return // ⛔ the same press twice has read nothing
    if (!itself && !mascotSpokenTo() && ask.at !== 'notice') { pressed.current = Date.now(); hush(); setAsk({ at: 'notice', ask: about }); return }
    const mine = ++turn.current
    pressed.current = itself ? 0 : Date.now()
    if (!itself) voice.current = { auto: true, spoken: 0 }
    hush()
    if (!itself) wake()
    noteSpokenTo()
    if (!itself && ask.at === 'notice') keepPlace() // ⚠️ `itself` runs in the render of the first press
    setAsk({ at: 'opening', ask: about })
    const one = hearOnce(lang, {
      listening: () => { if (mine === turn.current) setAsk({ at: 'listening', ask: about, words: '' }) },
      words: (words) => { if (mine === turn.current) setAsk({ at: 'listening', ask: about, words }) },
    })
    ears.current = one
    void one.heard.then((h) => {
      if (mine !== turn.current) return
      ears.current = null
      if (h && 'words' in h) { voice.current.spoken++; void step({ text: h.words }, true); return }
      // ⛔ Silence, a refusal, a Stop: it does not open again by itself. Ears that were taken when it listened on by itself: the
      // question stands with its quick answers, without a word about it.
      const taken = itself && !!h && h.why === 'busy' && !!last.current && voice.current.auto // not once "Stop" was pressed
      voice.current.auto = false
      stand(!h || taken ? undefined : h.why)
      // No microphone here: the field is the way on, with what stands in it.
      if (h && (h.why === 'denied' || h.why === 'unsupported') && popup.current?.contains(document.activeElement)) field.current?.focus({ preventScroll: true })
    })
  }

  /** "Stop", whatever it stops. ⛔ None of it goes on by itself afterwards. */
  const stop = () => {
    if (Date.now() - pressed.current < DOUBLE_TAP_MS) return
    if (ask.at === 'listening') { voice.current.auto = false; ears.current?.stop(); return }
    halt()
    hush()
    stand()
  }

  /** Typing is an answer of its own: whatever listens or speaks stops, the question stays. */
  const type = (text: string) => {
    setDraft(text)
    hush()
    if (ask.at === 'bye') end()
    if (ask.at === 'looking') { voice.current.auto = false; return } // what was said is still searched
    if (ask.at === 'opening' || ask.at === 'listening' || ask.at === 'notice' || voice.current.auto) { halt(); stand() }
  }
  const submit = () => {
    // Enter twice is one search; another sentence meanwhile takes the first one's place.
    if (ask.at === 'looking' && draft.trim() === sent.current) return
    if (draft.trim()) void step({ text: draft.trim() }, false)
    else field.current?.focus({ preventScroll: true })
  }

  // Gone from sight (a dialog, the talk window), or the person went to another page: the microphone closes, the search is dropped.
  const from = useRef(path)
  useEffect(() => {
    if (from.current === path) return
    from.current = path
    const ours = going.current === path
    going.current = null
    if (ours) { about.current = path; return } // the results of its own search, arrived
    // Their own way, and nothing of this comes after them: no sound, no microphone, no late answer.
    end()
    leave() // and its voice; a line of the bird's own plays on
  }, [path, end, leave])
  useEffect(() => {
    if (up) return
    if (ask.at === 'opening' || ask.at === 'listening') { halt(); stand() }
  }, [up, ask.at, halt])
  useEffect(() => {
    // ⛔ Out of sight is over: not a word more, and no microphone when the person is back.
    const hidden = () => { if (!document.hidden) return; if (voice.current.auto) { voice.current.auto = false; hush(); setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a)) } }
    document.addEventListener('visibilitychange', hidden)
    return () => document.removeEventListener('visibilitychange', hidden)
  }, [hush])

  /**
   * ⛔ The person's own words and a price are NEVER given to tr(): in a language that has no such string it would send them to the
   * translator, which keeps them. Only the site's fixed words are.
   */
  const part = ({ en, vi }: Said): string => {
    if (lang === 'en') return en
    if (lang === 'vi') return vi
    const n = /^(?:(\d) bedrooms?|(up to|from) ([\d,.]+ đ)|([\d,.]+ đ) to ([\d,.]+ đ))$/.exec(en)
    if (n?.[1]) return tr('{n} bedrooms', '{n} phòng ngủ').replace('{n}', n[1])
    if (n?.[2]) return (n[2] === 'from' ? tr('from {price}', 'từ {price}') : tr('up to {price}', 'đến {price}')).replace('{price}', n[3])
    if (n) return `${n[4]} – ${n[5]}`
    if (en === 'cheapest first') return tr('cheapest first', 'rẻ nhất trước')
    if (en === 'most expensive first') return tr('most expensive first', 'đắt nhất trước')
    if (en === 'newest first') return tr('newest first', 'mới nhất trước')
    if (en === 'fully furnished') return tr('fully furnished', 'đầy đủ nội thất')
    return /[“”\d]/.test(en) && !/^District \d+$/.test(en) ? en : tr(en, vi)
  }
  const what = (said: Said[]) => said.map(part).join(', ')
  /** ⛔ A price goes to no translator: another language has its own short money (rental-price-bands.ts bandLabel's rule). */
  const label = (o: Option): string => {
    if (lang === 'en' || lang === 'vi' || (o.min === undefined && o.max === undefined)) return wide[o.pick] ?? part(o)
    if (o.min === undefined) return `≤ ${compactVnd(o.max!, lang)}`
    return o.max === undefined ? `≥ ${compactVnd(o.min, lang)}` : `${compactVnd(o.min, lang).replace(/\sđ$/, '')}–${compactVnd(o.max, lang)}`
  }
  const wide: Readonly<Record<string, string>> = {
    'wide=area': tr('Any area', 'Khu vực nào cũng được'), 'wide=price': tr('Any price', 'Giá nào cũng được'), 'wide=detail': tr('Fewer details', 'Bớt chi tiết'),
    'wide=words': tr('Without the extra words', 'Bỏ bớt từ khóa'), 'wide=all': tr('Show all of this kind', 'Xem tất cả loại này'),
  }
  const answer = ({ said, total }: View): string => {
    const name = what(said)
    // Not counted, or nothing it may name: it says no more than that.
    if (total === null || (total > 0 && !name)) return tr('Search results', 'Kết quả tìm kiếm')
    if (total === 0) return name ? tr('Nothing yet for {what}.', 'Chưa có gì cho {what}.').replace('{what}', name) : tr('Nothing yet for that.', 'Chưa có gì cho yêu cầu này.')
    return tr('{n} found: {what}', '{n} kết quả: {what}').replace('{n}', total.toLocaleString(lang === 'vi' ? 'vi-VN' : 'en-US')).replace('{what}', name)
  }
  const sorry: Record<Why, string> = {
    unheard: tr("I didn't hear anything. Say it again, or type.", 'Mình chưa nghe thấy gì. Bạn nói lại hoặc gõ chữ nhé.'),
    unclear: tr("I didn't understand that. Say it again, or type.", 'Mình chưa hiểu ý bạn. Bạn nói lại hoặc gõ chữ nhé.'),
    denied: tr('The microphone is off for this site. You can type instead.', 'Trang này chưa được dùng micro. Bạn gõ chữ nhé.'),
    unsupported: tr("I can't use a microphone here. You can type instead.", 'Mình không dùng được micro ở đây. Bạn gõ chữ nhé.'),
    busy: tr("I can't listen right now. You can type instead.", 'Lúc này mình chưa nghe được. Bạn gõ chữ nhé.'),
    lost: tr('That did not go through. Please try again.', 'Chưa gửi được. Bạn thử lại nhé.'),
  }
  const lines: Readonly<Record<AskLine, string>> = {
    'ask-what': tr('What exactly are you looking for?', 'Cụ thể bạn đang tìm gì?'),
    'ask-kind': tr('Which kind?', 'Bạn muốn loại nào?'),
    'ask-service': tr('Which service do you need?', 'Bạn cần dịch vụ nào?'),
    'ask-area': tr('Which area?', 'Bạn muốn ở khu vực nào?'),
    'ask-month': tr('What is your budget a month?', 'Mỗi tháng khoảng bao nhiêu tiền?'),
    'ask-budget': tr('What is your budget?', 'Ngân sách khoảng bao nhiêu?'),
    'ask-rooms': tr('How many bedrooms?', 'Bạn cần mấy phòng ngủ?'),
    'ask-condition': tr('New or used?', 'Đồ mới hay đã dùng?'),
    'ask-period': tr('By the day or by the month?', 'Thuê theo ngày hay theo tháng?'),
    'ask-wider': tr('Shall I look wider?', 'Mình tìm rộng hơn nhé?'),
    look: tr('Have a look. Tell me if you want something else.', 'Bạn xem thử nhé. Cần gì khác cứ nói mình.'),
    bye: tr('Okay. Tap me any time.', 'Vâng. Cần gì bạn cứ chạm vào mình nhé.'),
  }
  /** What it asks (or says) under what was found. */
  const standing = ask.at === 'answer' || ask.at === 'opening' || ask.at === 'listening' || ask.at === 'notice' ? ask.ask : null
  const asks = standing ? lines[standing.line as AskLine] : ask.at === 'answer' && ask.view.total ? lines.look : ''
  const top = ask.at === 'question' ? tr('What are you looking for?', 'Bạn đang tìm gì?')
    : ask.at === 'notice' ? tr("Your voice goes to eno's own server while we talk. It is not recorded.", 'Giọng của bạn chỉ gửi đến máy chủ của eno trong lúc mình nói chuyện. Mình không ghi âm.')
    : ask.at === 'opening' ? tr('One moment…', 'Chờ chút nhé…')
      : ask.at === 'listening' ? tr("I'm listening…", 'Mình đang nghe…')
        // ⛔ Not the person's words: the mascot never repeats one eno.vn may not say, and that list (guards.ts) is the server's. Its
        // look-behinds in a page part would stop the whole bird on an iPhone before iOS 16.4.
        : ask.at === 'looking' ? tr('Searching…', 'Đang tìm…')
          : ask.at === 'bye' ? lines.bye
            : ask.at === 'sorry' ? sorry[ask.why] : ask.why ? sorry[ask.why] : answer(ask.view)

  const shelves: { pick: string; href: string; en: string; vi: string }[] = [
    { pick: 'type=sell', href: '/?type=sell', en: 'Products', vi: 'Mua đồ' }, { pick: 'category=rentals', href: '/?category=rentals', en: 'Rentals', vi: 'Thuê' }, { pick: 'category=services', href: '/?category=services', en: 'Services', vi: 'Dịch vụ' },
  ]
  /** It speaks before it listens, or listens: its button is "Stop". */
  const working = ask.at === 'opening' || ask.at === 'listening' || (ask.at === 'answer' && !!ask.next)
  const aside = 'min-h-[44px] px-2.5 text-sm'
  const chip = 'h-auto min-h-[44px] max-w-full px-3.5 whitespace-normal'
  const shelvesToo = ask.at === 'question' || ask.at === 'sorry' || (ask.at === 'answer' && ask.view.total === 0 && !ask.ask)
  return {
    /** For a screen reader, in one piece. */
    text: asks && ask.at === 'answer' ? `${top} ${asks}` : top,
    /** The clip "Listen" plays: the question that stands. */
    line: (ask.at === 'question' ? 'search' : ask.at === 'answer' && !ask.next ? ask.ask?.line ?? null : null) as MascotLine | null,
    over: ask.at === 'bye',
    start,
    /** Hidden or closed: what is under way stops, and the question stands for the next opening. */
    rest: () => { halt(); hush(); if (ask.at === 'bye') end(); else stand() },
    /** The middle, which scrolls. `extra`: "Listen". */
    body: (compact: boolean, extra: ReactNode) => {
      const options = standing?.options ?? []
      const few = compact && moreOf !== standing && options.length > 3
      return (
        <>
          {ask.at === 'answer' || ask.at === 'opening' || ask.at === 'listening' || ask.at === 'notice'
            ? <p aria-hidden className={cn('text-sm leading-snug text-ink-3', ask.at === 'answer' && !ask.why && 'line-clamp-2')}>{top}</p>
            : <p aria-hidden className={cn('font-bold leading-snug', compact ? 'text-base' : 'text-lg')}>{top}</p>}
          {ask.at === 'listening' && ask.words && <p aria-hidden className="text-base leading-snug font-semibold">{ask.words}</p>}
          {asks && <p aria-hidden className={cn('font-bold leading-snug', compact ? 'text-base' : 'text-lg')}>{asks}</p>}
          {ask.at === 'notice' && <Button ref={main} size="lg" autoFocus className="mt-2" onKeyDown={(e) => { if (e.repeat) e.preventDefault() }} onClick={() => listen()}><Mic aria-hidden />{tr('Start speaking', 'Bắt đầu nói')}</Button>}
          {(standing || shelvesToo) && ask.at !== 'notice' && (
            <div className="mt-2 flex flex-wrap gap-2" data-mascot-options="">
              {(few ? options.slice(0, 2) : options).map((o) => <Button key={o.pick} variant="secondary" className={chip} onClick={() => { void step({ pick: o.pick }, false) }}>{label(o)}</Button>)}
              {few && <Button variant="secondary" className={chip} aria-expanded={false} onClick={() => { keepPlace(); setMoreOf(standing) }}>{tr('More', 'Xem thêm')}</Button>}
              {shelvesToo && shelves.map((s) => <Button key={s.pick} variant="secondary" className={chip} onClick={() => { talk.current = {}; last.current = null; void step({ pick: s.pick, shelf: s }, false) }}>{tr(s.en, s.vi)}</Button>)}
            </div>
          )}
          {extra}
        </>
      )
    },
    composer: (
      <form
        role="search" aria-label={NAME} className="flex items-center gap-1 rounded-xl bg-tint p-1 pl-3 focus-within:ring-2 focus-within:ring-ring/30"
        onSubmit={(e) => { e.preventDefault(); submit() }}
      >
        <Input
          ref={ready} variant="unstyled" type="text" enterKeyHint="search" autoComplete="off" maxLength={200} data-mascot-field=""
          // 16px: anything smaller and iOS zooms the page.
          className="h-[44px] w-full min-w-0 flex-1 text-base"
          aria-label={standing ? asks : tr('What are you looking for?', 'Bạn đang tìm gì?')}
          placeholder={standing ? tr('Type an answer', 'Nhập câu trả lời') : tr('For example, studio in District 7', 'Ví dụ: studio Quận 7')}
          value={draft} onChange={(e) => type(e.target.value)}
          // The Enter that ends a half-composed Vietnamese word is not a search.
          onKeyDown={(e) => { if (e.key === 'Enter' && isComposingEnter(e)) e.preventDefault() }}
        />
        {/* One button that changes its name, so a keyboard keeps its place. ⛔ Past the notice only by the notice's own button: a double tap is not a yes. */}
        <IconButton size="lg" className="size-[44px]" aria-label={working ? tr('Stop', 'Dừng') : tr('Say it', 'Nói đi')} onClick={() => { if (ask.at === 'notice') main.current?.focus(); else if (ask.at !== 'looking') (working ? stop : listen)() }} aria-disabled={ask.at === 'looking'}>
          {working && ask.at !== 'listening' ? <Pause aria-hidden className="size-5" /> : <Mic aria-hidden className={cn('size-5', ask.at === 'listening' && 'text-cta motion-safe:animate-pulse')} />}
        </IconButton>
        <Button type="submit" variant="cta" size="none" className="size-[44px] shrink-0 rounded-lg" aria-label={tr('Search', 'Tìm kiếm')}><Search aria-hidden className="size-5" /></Button>
      </form>
    ),
    actions: ask.at !== 'bye' && (
      <>
        {ask.at === 'answer' && ask.ask && ask.ask.line !== 'ask-wider' && (
          <Button size="none" variant="bare" className={cn(aside, 'font-semibold')} onClick={() => { void step({ pick: 'any' }, false) }}>{tr('Skip', 'Bỏ qua')}</Button>
        )}
        {last.current && ask.at !== 'looking' && <Button size="none" variant="bare" className={cn(aside, 'font-semibold text-cta')} onClick={() => { if (Date.now() - opened.current < DOUBLE_TAP_MS) return; end(); setDraft(''); leave() }}>{tr('Done', 'Xong')}</Button>}
      </>
    ),
  }
}
