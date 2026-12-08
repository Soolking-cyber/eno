'use client'

import { useEffect, useState } from 'react'
import { Button } from '@/components/ui/button'
import { LocalizedLink } from '@/components/marketplace/localized-link'
import { GoogleGDisc } from './google-g'
import { useLanguage } from '@/context/language-context'
import { isAdLabTool } from '@/lib/adsense'
import {
  askFavorite, favoriteAppLink, favoriteYes, GOOGLE_FAVORITES_URL, onFavoriteAnswer, onFavoriteReady, preloadPreferredSource, takeAppCode, type FavoriteAnswer,
} from '@/lib/preferred-source'

/** Google's library normally loads in under a second; after this the page offers Google's own page instead. */
const READY_MS = 8000

/**
 * One button, and Google's answer to it (src/lib/preferred-source.ts). The button waits for Google's library; where that never
 * loads (a blocker, a dead network) it becomes a link to Google's own page. `code`: the app opened this page and is told when done.
 */
export function GoogleFavorites() {
  const { tr } = useLanguage()
  const [code, setCode] = useState<string | null>(null)
  const [answer, setAnswer] = useState<FavoriteAnswer | null>(null)
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading')
  useEffect(() => {
    // The code leaves the address before Google's library, which reports the address, is loaded.
    setCode(takeAppCode())
    // ⛔ A robot or a lab tool never loads Google's code (as in adsense-slot.tsx).
    if (navigator.webdriver || isAdLabTool(navigator.userAgent || '')) { setState('failed'); return }
    const offAnswer = onFavoriteAnswer(setAnswer)
    const offReady = onFavoriteReady(() => setState('ready'))
    const late = setTimeout(() => setState((s) => (s === 'loading' ? 'failed' : s)), READY_MS)
    preloadPreferredSource()
    return () => { offAnswer(); offReady(); clearTimeout(late) }
  }, [])
  const done = answer !== null && favoriteYes(answer)
  // Straight back to the app, so a reader who closes the browser instead of pressing the button loses nothing. A browser that
  // refuses a link nobody pressed (Android) leaves the button below.
  useEffect(() => { if (done && code) window.location.assign(favoriteAppLink(code)) }, [done, code])
  const label = <><GoogleGDisc />{tr('Add to favorites', 'Thêm vào mục yêu thích', 'google-ads')}</>
  return (
    <div className="flex max-w-md flex-col items-center gap-6 text-center">
      <h1 className="h-title text-foreground">
        {done ? tr('Ads removed', 'Đã tắt quảng cáo', 'google-ads') : tr('Add eno.vn to your Google favorites', 'Thêm eno.vn vào mục yêu thích trên Google')}
      </h1>
      {!done && (
        <p role="status" className="text-base text-body">
          {answer === 'ineligible'
            ? tr('Google cannot add eno.vn with this account, so the ads stay.', 'Google không thể thêm eno.vn bằng tài khoản này, nên quảng cáo vẫn hiển thị.')
            : state === 'failed'
              // Google's own page tells us nothing, so nothing about the ads is promised.
              ? tr('Google’s window cannot open here, so the ads stay. You can still add eno.vn on Google’s page.', 'Không mở được cửa sổ của Google tại đây, nên quảng cáo vẫn hiển thị. Bạn vẫn có thể thêm eno.vn trên trang của Google.')
              : tr('Google can then show you eno.vn more often, and its ads on eno.vn go away.', 'Google có thể cho bạn thấy eno.vn thường xuyên hơn, và quảng cáo của Google trên eno.vn sẽ tắt.')}
        </p>
      )}
      {done && code
        ? <Button variant="cta" asChild><a href={favoriteAppLink(code)}>{tr('Back to the eno app', 'Quay lại ứng dụng eno')}</a></Button>
        : done
          ? <Button variant="cta" asChild><LocalizedLink href="/">{tr('Back to eno.vn', 'Quay lại eno.vn')}</LocalizedLink></Button>
          : state === 'failed'
            ? <Button variant="cta" asChild><a href={GOOGLE_FAVORITES_URL} target="_blank" rel="noopener noreferrer">{label}</a></Button>
            : <Button variant="cta" disabled={state === 'loading'} onClick={() => { if (!askFavorite()) setState('failed') }}>{label}</Button>}
    </div>
  )
}
