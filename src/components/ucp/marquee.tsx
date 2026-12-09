'use client'

import { useState, type ReactNode } from 'react'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Pause, Play } from '@/components/ui/icons'

/**
 * The logo row, scrolling on its own (owner 12-09: "make it auto scroll"). It moves for longer than 5 s next to other content, so
 * WCAG 2.2.2 asks for a way to stop it: a Pause button, a pause on hover and on keyboard focus, and none at all under
 * prefers-reduced-motion (ucp.css). The list holds its items twice; the CSS moves it by exactly one copy, so the loop has no seam.
 */
export function Marquee({ label, children }: { label: string; children: ReactNode }) {
  const { tr } = useLanguage()
  const [paused, setPaused] = useState(false)
  return (
    <div className="ucp-marquee" data-paused={paused ? '' : undefined}>
      {/* The label and its Pause share one row, so the button never sits over the words at any width. */}
      <div className="flex items-center justify-between gap-4 px-6 sm:px-8">
        <p className="text-base text-muted-foreground">{label}</p>
        <Button
          type="button"
          variant="ghost"
          size="icon-xs"
          onClick={() => setPaused((p) => !p)}
          aria-pressed={paused}
          aria-label={paused ? tr('Play the logo row', 'Chạy dải logo') : tr('Pause the logo row', 'Dừng dải logo')}
          className="shrink-0 rounded-full motion-reduce:hidden"
        >
          {paused ? <Play aria-hidden /> : <Pause aria-hidden />}
        </Button>
      </div>
      <div className="mt-8 overflow-hidden px-6 sm:px-8">{children}</div>
    </div>
  )
}
