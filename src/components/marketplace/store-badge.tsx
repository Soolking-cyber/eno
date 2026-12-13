'use client'

import { useEffect, useRef, useState } from 'react'
import { Button } from '@/components/ui/button'
import { Check, Copy } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { copyText } from '@/lib/copy-text'
import { STORE_BADGE_SIZE, storeBadge, storeBadgeHtml } from '@/lib/store-badge'

/** The shop's badge and one button that copies its code (src/lib/store-badge.ts). The code itself shows only when the
 *  clipboard refuses, so it can be selected by hand. */
export function StoreBadge({ url }: { url: string }) {
  const { tr, lang } = useLanguage()
  const [state, setState] = useState<'idle' | 'copied' | 'failed'>('idle')
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  useEffect(() => () => clearTimeout(timer.current), [])
  const { src, alt } = storeBadge(lang)
  const html = storeBadgeHtml(url, lang)

  const copy = async () => {
    const ok = await copyText(html)
    clearTimeout(timer.current)
    setState(ok ? 'copied' : 'failed')
    if (ok) timer.current = setTimeout(() => setState('idle'), 1800)
  }

  return (
    <div className="mt-5">
      <p className="text-sm font-medium text-foreground">{tr('Badge for your website', 'Huy hiệu cho website của bạn')}</p>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        <img src={src} alt={alt} {...STORE_BADGE_SIZE} />
        <Button type="button" variant="outline" size="sm" onClick={copy} className="gap-1.5">
          {state === 'copied' ? <Check className="size-4 text-success" aria-hidden /> : <Copy className="size-4" aria-hidden />}
          {state === 'copied' ? tr('Copied', 'Đã sao chép') : tr('Copy code', 'Sao chép mã')}
        </Button>
      </div>
      <div aria-live="polite">
        {state === 'copied' && <p className="sr-only">{tr('Copied', 'Đã sao chép')}</p>}
        {state === 'failed' && (
          <>
            <p className="mt-3 text-sm text-body">{tr('Select and copy this code:', 'Hãy chọn và sao chép mã này:')}</p>
            <pre className="mt-1 select-all whitespace-pre-wrap break-all rounded-xl bg-tint p-3 font-mono text-t-meta text-foreground"><code>{html}</code></pre>
          </>
        )}
      </div>
    </div>
  )
}
