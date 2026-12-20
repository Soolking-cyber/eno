'use client'

import { usePathname } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { CHATGPT_APP_URL, CLAUDE_APP_URL } from '@/lib/ai-chat-connect'
import { aiStripShown } from '@/lib/ai-apps-strip'
import { cn } from '@/lib/utils'

/** Brand names, never translated; each half in its app's colours (the note on AiAppsStrip). */
const HALVES = [
  { app: 'ChatGPT', href: CHATGPT_APP_URL, colors: 'bg-foreground text-background' },
  { app: 'Claude', href: CLAUDE_APP_URL, colors: 'bg-[#d97757] text-foreground dark:text-background' },
] as const

/**
 * ⛔ THE ONE "ask eno in ChatGPT | Claude" STRIP, ABOVE THE HEADER (owner 2026-12-20: "add 1 button on visible spot recommended
 * spot to promote chatgpt plugin maybe topline strip button like ask chatgpt to find products services and rentals for you … half
 * chatgpt half claude with their colors which will take to their respective apps plugin links"). header.tsx renders it before its
 * sticky <header>, so it scrolls away with the page and the header stays the only thing pinned; src/lib/ai-apps-strip.ts says on
 * which pages. Not in the store apps (html.native) nor an installed web app (globals.css, display-mode standalone): the page runs
 * edge to edge there and this row would land in the status bar. Not over a phone's listing photo either, where globals.css hides
 * the header itself (`data-photo-first`), nor in the app's page sheet (html.app-sheet) — the same rules, keyed on [data-ai-strip].
 *
 * ⛔ THE WORDS SAY "eno in ChatGPT", NEVER BARE "ask ChatGPT" (gate 2026-12-10, ucp.eno.vn): plain ChatGPT shows no eno listings;
 * eno's app inside it does. VI "hỏi eno trên", never "hỏi ChatGPT".
 * ⛔ EACH HALF IN ITS APP'S COLOURS: ChatGPT black and white (the ink token, so it turns over with the theme; OpenAI's mark is not
 * drawn anywhere on eno — ucp ai-marks.ts), Claude its clay #d97757 (design-lint BRAND_HEX) with dark text in both themes:
 * #141414 on it 5.9:1, the dark canvas #1c1d1f 5.4:1 (white on it would be 3.1:1, under AA).
 * The links are the two in ai-chat-connect.ts: on a phone each opens its own app (they claim those paths), elsewhere the plugin page.
 */
export function AiAppsStrip() {
  const { tr } = useLanguage()
  const pathname = usePathname()
  if (!aiStripShown(pathname)) return null
  const newTab = tr(' (opens in a new tab)', ' (mở trong thẻ mới)')
  const half = 'inline-flex h-7 items-center px-3 font-semibold outline-none transition-[filter] duration-[160ms] hover-pointer:hover:brightness-110 focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:ring-inset'
  return (
    <div data-ai-strip className="bg-muted [html.native_&]:hidden">
      <div className="mx-auto flex max-w-7xl items-center justify-center gap-2 px-3 py-1 text-t-meta sm:gap-3">
        <p className="min-w-0 text-body">
          <span className="sm:hidden">{tr('Ask eno in', 'Hỏi eno trên')}</span>
          <span className="max-sm:hidden">{tr('Find products, services and rentals: ask eno in', 'Tìm sản phẩm, dịch vụ, nhà thuê: hỏi eno trên')}</span>
        </p>
        <div className="flex shrink-0 overflow-hidden rounded-full">
          {HALVES.map((h) => (
            <a key={h.app} href={h.href} target="_blank" rel="noopener noreferrer" className={cn(half, h.colors)}>
              {h.app}<span className="sr-only">{newTab}</span>
            </a>
          ))}
        </div>
      </div>
    </div>
  )
}
