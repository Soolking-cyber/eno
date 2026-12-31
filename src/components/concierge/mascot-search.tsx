'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import { useRouter } from 'next/navigation'
import { Button } from '@/components/ui/button'
import { Mic } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { safeConciergeHref } from '@/lib/concierge/client'
import type { Asked, Option, Talk } from '@/lib/concierge/converse'
import { hearOnce, type NotHeard } from '@/lib/concierge/guest-ears'
import type { AskLine, MascotLine } from '@/lib/concierge/mascot-lines'
import { mascotSpokenTo, noteSpokenTo } from '@/lib/concierge/mascot-visit'
import { moveInPlace } from '@/lib/concierge/move'
import { expectTyped } from '@/lib/concierge/typed-search'
import { explorerFallbackUrl } from '@/lib/explorer-presence'
import { openHeaderSearch } from '@/lib/header-search'
import { localizedHref } from '@/lib/lang-pinned'
import { publicPathname, variantOfLanguage } from '@/lib/lang-variant'
import { cn } from '@/lib/utils'
import { compactVnd } from '@/lib/vnd'

/**
 * THE BIRD ASKS, HEARS, SEARCHES AND ASKS ON (owner, 2026-12-31: "make it perform search on behalf of user"; "it still goes to text
 * search"; "it doesn't ask follow up questions"). All of it in the bird's own bubble, on the page the person is on: the question, an
 * answer by voice, by a tap or typed, what was found, over the results, and the one next question. What is asked and how an answer is
 * understood is converse.ts's, behind /api/search/understand; here is only the screen, the voice and the microphone. "Type instead" is
 * the one way to the text search, and what is typed there comes back here (typed-search.ts). Signed out only; a member has the live talk.
 * ⛔ THE MICROPHONE: the press of "Say it" starts it. Only after a SPOKEN answer does it open again by itself, once the bird has asked
 * its next question and is silent; for SPOKEN_MAX answers. Over for good on Stop, ✕, "That's all", one silence, a refusal, the page
 * left or hidden. Each opening is one answer (guest-ears.ts).
 * ⛔ It names what was SEARCHED, as the server read it back from the address (understand.ts), never what it guesses was meant.
 * ⛔ converse.ts is imported for its types alone: its rules are the server's (guards.ts below).
 */
type Said = { en: string; vi: string }
type View = { href: string; said: Said[]; total: number | null }
type Why = NotHeard | 'unclear' | 'lost'
type Answered = { at: 'answer'; view: View; ask: Asked | null; /** What was wrong with the last answer: the question stands. */ why?: Why; /** It listens by itself once it has spoken. */ next?: boolean }
type Ask =
  | { at: 'question' }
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
/** Answers it listens for by itself after one press. */
const SPOKEN_MAX = 6
/** How long it stays when nobody touches it (mascot-helper-body.tsx holds it while it is used or spoken); never while it works. */
const STAYS_MS: Readonly<Record<Ask['at'], number | null>> = { question: 40_000, opening: null, listening: null, looking: null, answer: 20_000, sorry: 20_000, bye: 6_000 }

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

/** `show`: put the bubble (back) up. `mayLeave`: the bird's own rule over typed text; it says "later" itself. */
export function useMascotSearch({ path, up, say, hush, show, mayLeave }: {
  path: string
  /** The bubble is this conversation's, and can be seen. */
  up: boolean
  /** The lines one after the other; `then` once, with whether it came to their end. */
  say: (lines: readonly MascotLine[], then?: (spoken: boolean) => void) => void
  hush: () => void
  show: () => void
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
  /** `auto`: it listens again by itself after the next question; `retry`: the ears were taken, so it tries there too. */
  const voice = useRef({ auto: false, retry: false, spoken: 0 })
  const stillUp = useRef(up)
  useEffect(() => { stillUp.current = up })
  /** When "Say it" was pressed: the second half of a double tap is not a "Stop". */
  const pressed = useRef(0)
  /** A keyboard's place: the button it pressed goes with its step, so the main one takes it. A pointer's is let go, or it would hold the bubble. */
  const main = useRef<HTMLButtonElement>(null)
  const keyboard = useRef(false)
  const keepPlace = () => { keyboard.current = !!document.activeElement?.matches('[data-mascot-bubble] :focus-visible') }
  useEffect(() => {
    if (!keyboard.current) return
    // Its last words have no button: the bird takes it.
    const to = main.current ?? (ask.at === 'bye' ? document.querySelector<HTMLElement>('[data-mascot-tap]') : null)
    if (!to) return
    keyboard.current = false
    if (document.activeElement === document.body) to.focus({ preventScroll: true })
  })
  /** Shown before the first "Say it" of the visit. */
  const [told, setTold] = useState(mascotSpokenTo)

  /** Nothing under way any more, and no microphone by itself. What stands on screen is the caller's. */
  const halt = useCallback(() => {
    turn.current++
    ears.current?.cancel()
    ears.current = null
    voice.current = { auto: false, retry: false, spoken: 0 }
  }, [])
  const end = useCallback(() => {
    halt()
    talk.current = {}
    last.current = null
    expectTyped(null)
    setAsk((a) => (a.at === 'question' ? a : { at: 'question' }))
  }, [halt])
  useEffect(() => end, [end])

  /** Back to the question that stands. */
  const stand = (why?: Why) => {
    const was = last.current
    setAsk(was ? { ...was, why, next: false } : why ? { at: 'sorry', why } : { at: 'question' })
  }

  /** "Search" in the bubble: the question, aloud, since the person has just tapped. */
  const start = () => {
    keepPlace()
    end()
    if (!mayLeave()) return
    show()
    say(['search'])
  }

  /** The bird speaks; after a spoken answer it then listens again (`voice.auto`). */
  const speak = (lines: MascotLine[]) => {
    const mine = turn.current
    if (document.hidden) { voice.current = { ...voice.current, auto: false, retry: false }; setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a)); return }
    if (!voice.current.auto) { if (lines.length) say(lines); return }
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
    if (!mayLeave()) { end(); return }
    keepPlace()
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
    speak([...(view.total === 0 ? ['none' as const] : first ? ['found' as const] : []), ...(next ? [next.line] : view.total > 0 ? ['look' as const] : [])])
  }

  const bye = () => {
    keepPlace()
    halt()
    expectTyped(null)
    last.current = null
    talk.current = {}
    setAsk({ at: 'bye' })
    show()
    say(['bye'])
  }

  /** One answer of the person's, `aloud` when it was spoken. */
  const step = async (said: Given, aloud: boolean) => {
    const mine = ++turn.current
    ears.current?.cancel() // tapped while it listened
    ears.current = null
    voice.current.auto = aloud ? voice.current.auto : voice.current.retry
    voice.current.retry = false
    hush()
    keepPlace()
    setAsk({ at: 'looking' })
    show()
    const got = await understand({ talk: talk.current, lang, ...('text' in said ? { text: said.text.slice(0, 200) } : { pick: said.pick }) })
    if (mine !== turn.current) return
    if (got?.end) { bye(); return }
    if (got && !got.href) {
      // Not understood: the question stands, and one who speaks hears it again.
      if (voice.current.spoken >= SPOKEN_MAX || !last.current?.ask) voice.current.auto = false
      stand('unclear')
      if (last.current?.ask && voice.current.auto) { setAsk({ ...last.current, why: 'unclear', next: true }); speak([last.current.ask.line]) }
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
    const mine = ++turn.current
    pressed.current = itself ? 0 : Date.now()
    if (!itself) voice.current = { auto: true, retry: false, spoken: 0 }
    hush()
    noteSpokenTo()
    const about = last.current?.ask ?? null
    setAsk({ at: 'opening', ask: about })
    const one = hearOnce(lang, {
      listening: () => { if (mine === turn.current) setAsk({ at: 'listening', ask: about, words: '' }) },
      words: (words) => { if (mine === turn.current) setAsk({ at: 'listening', ask: about, words }) },
    })
    ears.current = one
    void one.heard.then((h) => {
      if (mine !== turn.current) return
      ears.current = null
      setTold(true)
      if (h && 'words' in h) { voice.current.spoken++; void step({ text: h.words }, true); return }
      // ⛔ Silence, a refusal, a Stop: it does not open again by itself. Only ears that were taken when it
      // listened on by itself are tried at the next question, and
      // the question stands with its quick answers, without a word about it.
      const taken = itself && !!h && h.why === 'busy' && !!last.current && voice.current.auto // not once "Stop" was pressed
      voice.current = { auto: false, retry: taken, spoken: voice.current.spoken }
      stand(!h || taken ? undefined : h.why)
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

  const type = (hide: () => void) => {
    halt()
    stand()
    hide()
    expectTyped((sentence) => { void step({ text: sentence }, false) })
    openHeaderSearch(router, variant, tr('Search', 'Tìm kiếm'), mayLeave, () => expectTyped(null))
  }

  // Gone from sight (a dialog, the talk window), or the person went to another page: the microphone closes, the search is dropped.
  const busy = ask.at === 'opening' || ask.at === 'listening' || ask.at === 'looking'
  const from = useRef(path)
  useEffect(() => {
    if (from.current === path) return
    from.current = path
    const ours = going.current === path
    going.current = null
    if (ours) return // the results of its own search, arrived
    voice.current.auto = false
    voice.current.retry = false
    setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a))
    if (busy) end()
  }, [path, busy, end])
  useEffect(() => {
    if (up) return
    voice.current.retry = false
    if (ask.at === 'opening' || ask.at === 'listening') end()
  }, [up, ask.at, end])
  useEffect(() => {
    // ⛔ Out of sight is over: not a word more, and no microphone when the person is back.
    const hidden = () => { if (!document.hidden) return; voice.current.retry = false; if (voice.current.auto) { voice.current.auto = false; hush(); setAsk((a) => (a.at === 'answer' && a.next ? { ...a, next: false } : a)) } }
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
  const standing = ask.at === 'answer' || ask.at === 'opening' || ask.at === 'listening' ? ask.ask : null
  const asks = standing ? lines[standing.line as AskLine] : ask.at === 'answer' && ask.view.total ? lines.look : ''
  const top = ask.at === 'question' ? tr('What are you looking for? A product, a rental or a service?', 'Bạn đang tìm gì? Mua đồ, thuê nhà, thuê xe hay tìm dịch vụ?')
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
  /** It works, speaks before it listens, or listens: the one button is "Stop". */
  const working = busy || (ask.at === 'answer' && !!ask.next)
  return {
    /** For a screen reader, in one piece. */
    text: asks && ask.at === 'answer' ? `${top} ${asks}` : top,
    /** For the eye: three lines at most over the results, the question in bold. */
    face: (ask.at === 'answer' || standing) && (
      <>
        <p aria-hidden className={cn('pr-5 text-sm leading-tight', ask.at === 'answer' && !ask.why && (asks.length > 30 ? 'line-clamp-1' : 'line-clamp-2'))}>{top}</p>
        {asks && <p aria-hidden className="text-sm leading-tight font-semibold">{asks}</p>}
      </>
    ),
    stays: ask.at === 'answer' && ask.ask ? STAYS_MS.question : STAYS_MS[ask.at],
    start,
    end,
    /** What stands under the text. `extra`: the bubble's own "Listen". */
    controls: (hide: () => void, extra: React.ReactNode) => ask.at !== 'bye' && (
      <div className="mt-2 mb-0.5 flex flex-col gap-2">
        {ask.at === 'listening' && ask.words && <p aria-hidden className="text-sm leading-tight font-semibold text-foreground">{ask.words}</p>}
        {standing && (
          // One row to swipe on a phone; a mouse has nothing to swipe with, so there it wraps.
          <div className="-mx-3 flex gap-1.5 overflow-x-auto overscroll-x-contain px-3 pc:flex-wrap" data-mascot-options="">
            {standing.options.map((o) => <Button key={o.pick} size="sm" variant="secondary" className="shrink-0" onClick={() => { void step({ pick: o.pick }, false) }}>{label(o)}</Button>)}
            {standing.line !== 'ask-wider' && <Button size="sm" variant="secondary" className="shrink-0" onClick={() => { void step({ pick: 'any' }, false) }}>{tr("Doesn't matter", 'Sao cũng được')}</Button>}
          </div>
        )}
        {/* One button that changes its name, so a keyboard keeps its place. */}
        <Button ref={main} size="lg" variant={working ? 'secondary' : 'cta'} className="w-full" onClick={() => (working ? stop() : listen())}>
          {(!working || ask.at === 'listening') && <Mic aria-hidden className={ask.at === 'listening' ? 'text-cta motion-safe:animate-pulse' : undefined} />}
          {working ? tr('Stop', 'Dừng') : tr('Say it', 'Nói đi')}
        </Button>
        {!working && !told && (
          <p className="text-t-meta text-ink-3">{tr("Your voice goes to eno's own server while we talk. It is not recorded.", 'Giọng của bạn chỉ gửi đến máy chủ của eno trong lúc mình nói chuyện. Mình không ghi âm.')}</p>
        )}
        {(ask.at === 'question' || ask.at === 'sorry' || (ask.at === 'answer' && ask.view.total === 0 && !ask.ask)) && (
          <div className="flex flex-wrap gap-1.5">
            {shelves.map((s) => <Button key={s.pick} size="sm" variant="secondary" onClick={() => { talk.current = {}; last.current = null; void step({ pick: s.pick, shelf: s }, false) }}>{tr(s.en, s.vi)}</Button>)}
          </div>
        )}
        {!busy && (
          <div className="-mb-1 flex flex-wrap items-center gap-x-4">
            <Button size="none" variant="bare" className="min-h-8 text-sm text-ink-3 underline underline-offset-2 hover:text-foreground" onClick={() => type(hide)}>{tr('Type instead', 'Gõ chữ')}</Button>
            {ask.at === 'question' ? extra : ask.at === 'answer' && (
              <Button size="none" variant="bare" className="min-h-8 text-sm text-ink-3 underline underline-offset-2 hover:text-foreground" onClick={bye}>{tr("That's all", 'Vậy là đủ')}</Button>
            )}
          </div>
        )}
      </div>
    ),
  }
}
