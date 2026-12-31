'use client'

import { useEffect, useState } from 'react'
import { useRouter } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { guidedPageLang } from '@/lib/concierge/client'
import { localizedHref } from '@/lib/lang-pinned'
import { ConciergeFrame } from './concierge-frame'

/** Ask whether this account may use voice before offering Start. */
export function ConciergeFrameShell() {
  const router = useRouter()
  const { lang } = useLanguage()
  const [open, setOpen] = useState<boolean | null>(null)
  useEffect(() => {
    // ⛔ Only ever a frame of the page it guides (review, codex): opened on its own it has no app to move and no window to
    // close — home instead of a guide that dead-ends.
    if (window.parent === window) { router.replace(localizedHref('/', lang)); return }
    let live = true
    // ?lang: the opening's voice is made ahead in the app's language (start.ts warmOpening).
    void fetch(`/api/concierge/config?lang=${encodeURIComponent(guidedPageLang(lang))}`, { cache: 'no-store' })
      .then((r) => (r.ok ? (r.json() as Promise<{ open?: boolean }>) : null))
      .then((b) => { if (live) setOpen(!!b?.open) })
      .catch(() => { if (live) setOpen(false) })
    return () => { live = false }
  }, [router, lang])
  if (open === null) return null
  return <ConciergeFrame open={open} />
}
