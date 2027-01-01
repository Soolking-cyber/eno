'use client'

import { useEffect, useRef, useState, type ComponentType } from 'react'
import { usePathname } from 'next/navigation'
import { toast } from 'sonner'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { isMascotHiddenPath } from '@/lib/concierge/client'
import { ENTER_AT_MS } from '@/lib/concierge/mascot-lines'
import { releaseField } from '@/lib/concierge/held-field'
import { answerMascotCall, useMascotCalled, useMascotClosed } from '@/lib/concierge/mascot-visit'
import { watchTypedText } from '@/lib/concierge/typed-text'
import { IS_SERVICES } from '@/lib/edition'
import { publicPathname } from '@/lib/lang-variant'
import { onUcpHost } from '@/lib/ucp-host'

/** Its code and pictures are asked for this long after the page opened, once the page has loaded… */
const LOAD_AT_MS = 2_000
/** …or now, on a page still loading. */
const LOAD_BY_MS = 3_000

/**
 * THE MASCOT, ALWAYS THERE (owner, 2026-12-31: "it loads by itself every time the user comes to the website and starts walking on
 * screen within 3-5 seconds … It does not disappear on scrolling, only when the user presses the x"; on a phone it goes and comes with the tab bar since 2027-01-01, mascot-helper-body.tsx `tucked`).
 * Mounted once beside
 * ConciergeHost in providers.tsx, so a client navigation never brings it in twice.
 * ⚡ This half ships with every page and is a timer: the bird, its bubble and its pictures (mascot-helper-body.tsx) load after the
 * page has settled. ⚠️ A plain import() into state, no Suspense boundary (providers.tsx says what one broke here).
 */
export function MascotHelper() {
  const path = publicPathname(usePathname() ?? '')
  const closed = useMascotClosed()
  const away = IS_SERVICES || isMascotHiddenPath(path)
  const [Body, setBody] = useState<ComponentType<{ path: string; away: boolean; enterAt: number }> | null>(null)
  /** Closed at the last look: the next opening is asked for, so nothing is waited for. */
  const wasClosed = useRef(false)
  /** Asked for by another button (client.ts askForHelp): it comes at once and says its line. */
  const called = useMascotCalled()
  const [lost, setLost] = useState(false)
  const enterAt = useRef(0)
  const { user, loading, openSignIn } = useAuth()
  const { tr } = useLanguage()

  useEffect(watchTypedText, [])

  // No bird here to say it: the sign-in itself, once it is known that nobody is signed in; to a member the line that keeps their text
  // (client.ts calls the bird for a member only then), or the button would look dead.
  useEffect(() => {
    if (!called || loading || !(away || lost || onUcpHost())) return
    answerMascotCall()
    releaseField()
    if (!user) openSignIn()
    else toast(tr("I can help once you're done here.", 'Bạn làm xong ở đây rồi mình giúp nhé.'))
  }, [called, loading, away, lost, user, openSignIn, tr])

  useEffect(() => {
    if (closed) { wasClosed.current = true; return }
    if (away || onUcpHost()) return
    if (Body) return
    const now = performance.now()
    enterAt.current = Date.now() + (wasClosed.current || called ? 0 : Math.max(0, ENTER_AT_MS - now))
    let gone = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const load = () => {
      clearTimeout(timer)
      window.removeEventListener('load', load)
      // A chunk that does not arrive is a page without the bird; the next page load tries again.
      void import('./mascot-helper-body').then((m) => { if (!gone) setBody(() => m.MascotHelperBody) }).catch(() => { if (!gone) setLost(true) })
    }
    const settled = () => {
      if (wasClosed.current || called || document.readyState === 'complete') { load(); return }
      window.addEventListener('load', load, { once: true })
      timer = setTimeout(load, LOAD_BY_MS - LOAD_AT_MS)
    }
    timer = setTimeout(settled, wasClosed.current || called ? 0 : Math.max(0, LOAD_AT_MS - now))
    return () => {
      gone = true
      clearTimeout(timer)
      window.removeEventListener('load', load)
    }
  }, [closed, away, Body, called])

  return Body && !closed ? <Body path={path} away={away} enterAt={enterAt.current} /> : null
}
