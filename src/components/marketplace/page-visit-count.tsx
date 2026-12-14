'use client'

import { useEffect, useState } from 'react'
import { usePathname } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { isCanonicalEnoHost } from '@/lib/consent-value'
import { publicPathname } from '@/lib/lang-variant'
import { countedPath, PAGE_VISITS_ENDPOINT } from '@/lib/page-visits/shared'

/**
 * How often this page has been opened, or 0 while it is not known (private pages, a failed read): a zero is never shown.
 * eno.vn's home page is counted but never shows its number, so it does not ask for it (owner, 2026-12-14). A shop's or ucp's `/` is its own page and does.
 */
export function usePageVisits(): number {
  const pathname = usePathname() ?? '/'
  const [got, setGot] = useState<{ path: string; n: number } | null>(null)
  const path = countedPath(publicPathname(pathname))
  useEffect(() => {
    if (!path || (path === '/' && isCanonicalEnoHost(window.location.host))) return
    const ac = new AbortController()
    fetch(`${PAGE_VISITS_ENDPOINT}?p=${encodeURIComponent(path)}`, { signal: ac.signal })
      .then((r) => (r.ok ? r.json() : null))
      .then((d: { n?: unknown } | null) => { if (typeof d?.n === 'number' && d.n > 0) setGot({ path, n: d.n }) })
      .catch(() => { /* decoration: the row stays without it */ })
    return () => ac.abort()
  }, [path])
  return got && got.path === path ? got.n : 0
}

/** The number and its words, for a page without the site footer (ucp.eno.vn). Holds its line before the number comes, so nothing moves. */
export function PageVisitCount({ className }: { className?: string }) {
  const { tr, lang } = useLanguage()
  const n = usePageVisits()
  return (
    <p className={className}>
      {n > 0 ? <><span className="font-semibold tabular-nums">{new Intl.NumberFormat(lang === 'vi' ? 'vi-VN' : 'en-US').format(n)}</span> {tr('visits to this page', 'lượt xem trang này')}</> : '\u00a0'}
    </p>
  )
}
