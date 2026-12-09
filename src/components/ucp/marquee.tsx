import type { ReactNode } from 'react'
import { MotionToggle } from './motion'

/**
 * The logo row, scrolling on its own (owner 12-09: "make it auto scroll"). It moves for longer than 5 s next to other content, so
 * WCAG 2.2.2 asks for a way to stop it: its Pause button is the page-wide motion switch (motion.tsx — it stops every looping
 * animation on the page, this row included), the row pauses on hover, and nothing moves under prefers-reduced-motion (ucp.css).
 * The list holds its items twice; the CSS moves it by exactly one copy, so the loop has no seam.
 */
export function Marquee({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="ucp-marquee">
      {/* The label and its Pause share one row, so the button never sits over the words at any width. */}
      <div className="flex items-center justify-between gap-4 px-6 sm:px-8">
        <p className="text-base text-muted-foreground">{label}</p>
        <MotionToggle className="shrink-0" />
      </div>
      <div className="mt-8 overflow-hidden px-6 sm:px-8">{children}</div>
    </div>
  )
}
