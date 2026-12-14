'use client'

import { useEffect } from 'react'
import { usePathname } from 'next/navigation'
import { publicPathname } from '@/lib/lang-variant'
import { countedPath, MAIL_REF, PAGE_VISITS_ENDPOINT } from '@/lib/page-visits/shared'

/**
 * One signal per page opened, once it has been on screen for a second (owner, 2026-12-14). Renders nothing, asks for nothing back, and starts after
 * the page has settled. Never on a 404 or an error page (`data-error-page`): an address nobody made is not a page to count. In the root layout, not in
 * the footer: the footer wakes only when the reader comes near it, so it would count only readers who scroll.
 */
export function PageVisitPing() {
  const pathname = usePathname() ?? '/'
  useEffect(() => {
    const p = countedPath(publicPathname(pathname))
    if (!p || navigator.webdriver) return
    let timer: ReturnType<typeof setTimeout> | undefined
    let sent = false
    const send = () => {
      // Left within the second: `start` hears them come back.
      if (sent || document.visibilityState !== 'visible' || document.querySelector('[data-error-page]')) return
      sent = true
      const r = new URLSearchParams(window.location.search).get('ref') === MAIL_REF ? MAIL_REF : undefined
      // text/plain: some old WebViews throw on a JSON Blob (src/lib/rum/early.ts send). A lost visit is no error.
      try { navigator.sendBeacon(PAGE_VISITS_ENDPOINT, new Blob([JSON.stringify({ p, r })], { type: 'text/plain;charset=UTF-8' })) } catch { /* not counted */ }
    }
    const start = () => {
      clearTimeout(timer)
      if (!sent && document.visibilityState === 'visible') timer = setTimeout(send, 1_000)
    }
    document.addEventListener('visibilitychange', start)
    start()
    return () => { clearTimeout(timer); document.removeEventListener('visibilitychange', start) }
  }, [pathname])
  return null
}
