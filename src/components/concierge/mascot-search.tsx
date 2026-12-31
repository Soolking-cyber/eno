'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import { useRouter } from 'next/navigation'
import { Button } from '@/components/ui/button'
import { Mic } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { safeConciergeHref } from '@/lib/concierge/client'
import { EDITION_BANNED } from '@/lib/concierge/guards'
import { hearOnce, type NotHeard } from '@/lib/concierge/guest-ears'
import type { MascotLine } from '@/lib/concierge/mascot-lines'
import { mascotSpokenTo, noteSpokenTo } from '@/lib/concierge/mascot-visit'
import { moveInPlace } from '@/lib/concierge/move'
import { expectTyped } from '@/lib/concierge/typed-search'
import { explorerFallbackUrl } from '@/lib/explorer-presence'
import { openHeaderSearch } from '@/lib/header-search'
import { localizedHref } from '@/lib/lang-pinned'
import { variantOfLanguage } from '@/lib/lang-variant'

/**
 * THE BIRD ASKS, HEARS AND SEARCHES (owner, 2026-12-31: "make it perform search on behalf of user"; then "it still goes to text
 * search"). All of it in the bird's own bubble, on the page the person is on: the question, one answer by voice or by a tap, the search,
 * and what was found, over the results. "Type instead" is the one way to the text search, and what is typed there comes back here
 * (typed-search.ts). Signed out only; a member has the live talk.
 * ⛔ The microphone opens on the press of "Say it" and on nothing else, for one answer (guest-ears.ts).
 * ⛔ It names what was SEARCHED, as the server read it back from the address (understand.ts), never what it guesses was meant.
 */
type Said = { en: string; vi: string }
type View = { href: string; said: Said[]; total: number | null }
type Ask =
  | { at: 'question' }
  /** The browser is asking for the microphone. */
  | { at: 'opening' }
  | { at: 'listening'; words: string }
  | { at: 'looking'; words: string }
  | { at: 'answer'; view: View; wider: View | null }
  | { at: 'sorry'; why: NotHeard | 'unclear' }

/** The rules answer in well under a second; past this the words are searched as they are. */
const UNDERSTAND_MS = 5_000
const DOUBLE_TAP_MS = 400
/** How long it stays when nobody touches it (mascot-helper-body.tsx holds it while it is used or spoken); never while it works. */
const STAYS_MS: Readonly<Record<Ask['at'], number | null>> = { question: 40_000, opening: null, listening: null, looking: null, answer: 20_000, sorry: 20_000 }

async function understand(text: string, lang: string): Promise<{ href: string | null; said?: Said[]; total?: number | null; wider?: View | null } | null> {
  const abort = new AbortController()
  const t = setTimeout(() => abort.abort(), UNDERSTAND_MS)
  try {
    const r = await fetch('/api/search/understand', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text: text.slice(0, 200), lang }), signal: abort.signal })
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
  say: (line: MascotLine) => void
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
  /** When "Say it" was pressed: the second half of a double tap is not a "Stop". */
  const pressed = useRef(0)
  /** A keyboard's place: the button it pressed goes with its step, so the main one takes it. A pointer's is let go, or it would hold the bubble. */
  const main = useRef<HTMLButtonElement>(null)
  const keyboard = useRef(false)
  const keepPlace = () => { keyboard.current = !!document.activeElement?.matches('[data-mascot-bubble] :focus-visible') }
  useEffect(() => {
    if (!keyboard.current || !main.current) return
    keyboard.current = false
    if (document.activeElement === document.body) main.current.focus({ preventScroll: true })
  })
  /** Shown before the first "Say it" of the visit. */
  const [told, setTold] = useState(mascotSpokenTo)

  const end = useCallback(() => {
    turn.current++
    ears.current?.cancel()
    ears.current = null
    expectTyped(null)
    setAsk((a) => (a.at === 'question' ? a : { at: 'question' }))
  }, [])
  useEffect(() => end, [end])

  /** "Search" in the bubble, and "Search again": the question, aloud, since the person has just tapped. */
  const start = () => {
    keepPlace()
    end()
    if (!mayLeave()) return
    show()
    say('search')
  }

  /** The page moves to a result, in place on the explorer. Typed text that came meanwhile keeps the page (mayLeave says so). */
  const open = (view: View, wider: View | null = null) => {
    const href = safeConciergeHref(view.href)
    if (!href) { setAsk({ at: 'sorry', why: 'unclear' }); return }
    if (!mayLeave()) return
    keepPlace()
    const u = new URL(href, window.location.origin)
    if (!moveInPlace(u, true)) router.push(`${u.pathname}${u.search}`)
    setAsk({ at: 'answer', view, wider })
    show()
    if (view.total !== null) say(view.total > 0 ? 'found' : 'none')
  }

  const search = async (sentence: string) => {
    const mine = ++turn.current
    hush()
    setAsk({ at: 'looking', words: sentence })
    show()
    const got = await understand(sentence, lang)
    if (mine !== turn.current) return
    if (got && !got.href) { setAsk({ at: 'sorry', why: 'unclear' }); return }
    // No answer from the rules (the network, a busy limiter): the words as they are, in the plain search.
    const view: View = got?.href ? { href: got.href, said: got.said ?? [], total: got.total ?? null }
      : { href: explorerFallbackUrl(null, { q: sentence.slice(0, 200) }, variant), said: EDITION_BANNED.test(sentence) ? [] : [{ en: `“${sentence}”`, vi: `“${sentence}”` }], total: null }
    open(view, got?.wider ?? null)
  }

  const listen = () => {
    const mine = ++turn.current
    pressed.current = Date.now()
    hush()
    noteSpokenTo()
    setAsk({ at: 'opening' })
    const one = hearOnce(lang, {
      listening: () => { if (mine === turn.current) setAsk({ at: 'listening', words: '' }) },
      words: (words) => { if (mine === turn.current) setAsk({ at: 'listening', words }) },
    })
    ears.current = one
    void one.heard.then((h) => {
      if (mine !== turn.current) return
      ears.current = null
      setTold(true)
      if (!h) setAsk({ at: 'question' })
      else if ('words' in h) void search(h.words)
      else setAsk({ at: 'sorry', why: h.why })
    })
  }

  const type = (hide: () => void) => {
    end()
    hide()
    expectTyped((sentence) => { void search(sentence) })
    openHeaderSearch(router, variant, tr('Search', 'Tìm kiếm'), mayLeave, () => expectTyped(null))
  }

  // Gone from sight (a dialog, the talk window), or the person went to another page: the microphone closes, the search is dropped.
  const busy = ask.at === 'opening' || ask.at === 'listening' || ask.at === 'looking'
  const from = useRef(path)
  useEffect(() => {
    if (from.current === path) return
    from.current = path
    if (busy) end()
  }, [path, busy, end])
  useEffect(() => { if (!up && (ask.at === 'opening' || ask.at === 'listening')) end() }, [up, ask.at, end])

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
  const answer = ({ said, total }: View): string => {
    const name = what(said)
    // Not counted, and nothing it may name: it says no more than that.
    if (!name && total === null) return tr('Search results', 'Kết quả tìm kiếm')
    if (!name) return total === 0 ? tr('Nothing yet for that.', 'Chưa có gì cho yêu cầu này.') : tr('Here is what I found.', 'Đây là kết quả.')
    return (total === 0 ? tr('Nothing yet for {what}.', 'Chưa có gì cho {what}.')
      : total === null ? tr('I searched for {what}.', 'Mình đã tìm {what}.')
        : tr('Here is what I found for {what}.', 'Đây là kết quả cho {what}.')).replace('{what}', name)
  }
  const sorry: Record<NotHeard | 'unclear', string> = {
    unheard: tr("I didn't hear anything. Say it again, or type.", 'Mình chưa nghe thấy gì. Bạn nói lại hoặc gõ chữ nhé.'),
    unclear: tr("I didn't understand that. Say it again, or type.", 'Mình chưa hiểu ý bạn. Bạn nói lại hoặc gõ chữ nhé.'),
    denied: tr('The microphone is off for this site. You can type instead.', 'Trang này chưa được dùng micro. Bạn gõ chữ nhé.'),
    unsupported: tr("I can't use a microphone here. You can type instead.", 'Mình không dùng được micro ở đây. Bạn gõ chữ nhé.'),
    busy: tr("I can't listen right now. You can type instead.", 'Lúc này mình chưa nghe được. Bạn gõ chữ nhé.'),
  }
  const text = ask.at === 'question' ? tr('What are you looking for? A product, a rental or a service?', 'Bạn đang tìm gì? Mua đồ, thuê nhà, thuê xe hay tìm dịch vụ?')
    : ask.at === 'opening' ? tr('One moment…', 'Chờ chút nhé…')
      : ask.at === 'listening' ? tr("I'm listening…", 'Mình đang nghe…')
        : // ⛔ Never a word eno.vn may not say in the mascot's own mouth, not even as an echo (guards.ts).
        ask.at === 'looking' ? (EDITION_BANNED.test(ask.words) ? tr('Searching…', 'Đang tìm…') : tr('Searching for “{words}”…', 'Đang tìm “{words}”…').replace('{words}', ask.words))
          : ask.at === 'answer' ? answer(ask.view) : sorry[ask.why]

  const shelves: { href: string; en: string; vi: string }[] = [
    { href: '/?type=sell', en: 'Products', vi: 'Mua đồ' }, { href: '/?category=rentals', en: 'Rentals', vi: 'Thuê' }, { href: '/?category=services', en: 'Services', vi: 'Dịch vụ' },
  ]
  return {
    text,
    stays: STAYS_MS[ask.at],
    listening: ask.at === 'listening',
    start,
    end,
    /** What stands under the text. `extra`: the bubble's own "Listen". */
    controls: (hide: () => void, extra: React.ReactNode) => {
      const asking = ask.at === 'question' || ask.at === 'sorry'
      return (
        <div className="mt-2 mb-0.5 flex flex-col gap-2">
          {ask.at === 'listening' && ask.words && <p aria-hidden className="text-sm leading-tight font-semibold text-foreground">{ask.words}</p>}
          {ask.at === 'answer' && ask.wider && (
            <Button size="sm" variant="secondary" className="h-auto py-1.5 text-start whitespace-normal" onClick={() => { if (ask.wider) open(ask.wider) }}>
              {tr('See {what}', 'Xem {what}').replace('{what}', what(ask.wider.said))}
            </Button>
          )}
          {/* One button that changes its name, so a keyboard keeps its place. */}
          <Button
            ref={main} size="lg" variant={asking ? 'cta' : 'secondary'} className="w-full"
            onClick={() => (asking ? listen() : (ask.at === 'opening' || ask.at === 'listening') && Date.now() - pressed.current < DOUBLE_TAP_MS ? undefined : ask.at === 'listening' ? ears.current?.stop() : ask.at === 'answer' ? start() : end())}
          >
            {(asking || ask.at === 'listening') && <Mic aria-hidden className={ask.at === 'listening' ? 'text-cta motion-safe:animate-pulse' : undefined} />}
            {asking ? tr('Say it', 'Nói đi') : ask.at === 'answer' ? tr('Search again', 'Tìm tiếp') : tr('Stop', 'Dừng')}
          </Button>
          {ask.at === 'question' && !told && (
            <p className="text-t-meta text-ink-3">{tr("Your voice goes to eno's own server for this one answer. It is not recorded.", 'Giọng của bạn chỉ gửi đến máy chủ của eno cho câu trả lời này. Mình không ghi âm.')}</p>
          )}
          {(ask.at === 'question' || (ask.at === 'answer' && ask.view.total === 0 && !ask.wider)) && (
            <div className="flex flex-wrap gap-1.5">
              {shelves.map((s) => (
                <Button key={s.href} size="sm" variant="secondary" onClick={() => { turn.current++; open({ href: localizedHref(s.href, variant), said: [{ en: s.en, vi: s.vi }], total: null }) }}>{tr(s.en, s.vi)}</Button>
              ))}
            </div>
          )}
          {asking && (
            <div className="-mb-1 flex flex-wrap items-center gap-x-4">
              <Button size="none" variant="bare" className="min-h-8 text-sm text-ink-3 underline underline-offset-2 hover:text-foreground" onClick={() => type(hide)}>{tr('Type instead', 'Gõ chữ')}</Button>
              {ask.at === 'question' && extra}
            </div>
          )}
        </div>
      )
    },
  }
}
