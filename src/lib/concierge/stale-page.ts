/**
 * A PAGE FROM BEFORE THE LAST DEPLOY CANNOT KEEP THE GUIDE (owner, 2026-12-29: "it closes by itself when i ask to search
 * something should be persistent till i say bye"). Measured that evening: a tab opened at 20:49, a deploy at 21:31, the guide asked
 * for flats at 21:38. Next gives a page of another build no soft move, it loads the whole document, and the window goes with it.
 * The window's own frame is always the newest build, so the two compared say it before a word is spoken: the page is loaded again
 * and the guide opens on it by itself, once for each build.
 * ⛔ Never over something the person is writing: then the page stays, and the guide may go with the next move.
 */
const KEY = 'eno:guide-again'
/** The build a page was last loaded again for: an old copy served once more is not asked for twice. */
const FOR_KEY = 'eno:guide-again-for'
const FRESH_MS = 60_000
const SETTLE_MS = 8_000
let settled: ReturnType<typeof setTimeout> | undefined
/** On the frame's <html> from its Start tap on (concierge-frame.tsx). */
export const STARTED = 'data-guide-started'

/** The build a document was made by: the BUILD_ID in its RSC payload (`"b":"<id>"`, as eno-deploy.sh edge_html_fresh reads it). */
export function buildOf(doc: Document | null | undefined): string | null {
  for (const s of doc?.scripts ?? []) {
    if (s.src) continue
    const id = /,\\?"b\\?":\\?"([\w-]{15,30})\\?"\}/.exec(s.textContent ?? '')?.[1]
    if (id) return id
  }
  return null
}

/** Pages of forms: never loaded again, whatever their fields say (posting and editing an ad have no guide at all). */
const FORMS = /^\/(?:[a-z]{2,3}(?:-[a-z]+)?\/)?(?:dashboard|admin|onboard|classroom|business|support)(?:\/|$)/i
/** Did the person type, tick or pick anything on this page (the search bar apart)? By their own events, so a field that came filled is not that. */
let touched = false
const isSearch = (e: Element | null) => !!e?.closest('[role="search"], [type="search"]')
export function watchWriting(page: Document): () => void {
  const on = (e: Event) => { if (!isSearch(e.target instanceof Element ? e.target : null)) touched = true }
  page.addEventListener('input', on, true)
  page.addEventListener('change', on, true)
  return () => { page.removeEventListener('input', on, true); page.removeEventListener('change', on, true) }
}
/** Another page of the app: what was written on the last one went with it. */
export const writingDone = (): void => { touched = false }

export const guideAgain = {
  /** The window's frame is up over this page: an old page is loaded again, and the guide with it. */
  check(page: Document, frame: Document | null | undefined, path = window.location.pathname): boolean {
    const mine = buildOf(page), newest = buildOf(frame)
    if (!mine || !newest || mine === newest || FORMS.test(path) || touched) return false
    // Started already (a slow frame): a talk is never cut for this.
    if (frame?.documentElement.hasAttribute(STARTED)) return false
    try {
      if (window.sessionStorage.getItem(FOR_KEY) === newest) return false
      window.sessionStorage.setItem(FOR_KEY, newest)
      window.sessionStorage.setItem(KEY, String(Date.now()))
    } catch { return false }
    this.reload()
    return true
  },
  reload() { window.location.reload() },
  /** The guide moves the app: if that turns out to load a new document (a deploy in the middle of a talk), it opens there again. */
  moving() {
    try { window.sessionStorage.setItem(KEY, String(Date.now())) } catch { return /* it stays closed, as before */ }
    // Still this document after that long: it was a soft move.
    clearTimeout(settled)
    settled = setTimeout(() => this.moved(), SETTLE_MS)
  },
  /** Nothing to bring back: the move is over, or the window was closed. */
  moved() { try { window.sessionStorage.removeItem(KEY) } catch { /* nothing kept */ } },
  /** Was this document loaded for the guide? Answered once. */
  take(): boolean {
    try {
      const at = Number(window.sessionStorage.getItem(KEY))
      window.sessionStorage.removeItem(KEY)
      return at > 0 && Date.now() - at < FRESH_MS
    } catch { return false }
  },
}
