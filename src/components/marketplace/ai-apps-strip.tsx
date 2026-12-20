'use client'

import { usePathname } from 'next/navigation'
import { ArrowUpRight } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { CHATGPT_APP_URL, CLAUDE_APP_URL } from '@/lib/ai-chat-connect'
import { aiStripShown } from '@/lib/ai-apps-strip'
import { CHATGPT_MARK, CLAUDE_MARK_PATH } from './ai-app-marks'
import { safeTemplate } from '@/lib/i18n/placeholders'
import { cn } from '@/lib/utils'

/**
 * Brand names, never translated, in the owner's order: Claude on the left, ChatGPT on the right (owner 2026-12-20), each with its
 * app's mark (owner 2026-12-20: "put logos", told first that OpenAI's brand page asks partners for words, not its logos, and that
 * Anthropic's trademark guidelines want its marks only in materials it approved; ai-app-marks.ts holds the drawings and the record).
 * Claude's spark in its clay #d97757 (design-lint BRAND_HEX); ChatGPT's Blossom in the text colour, black on light and white on dark,
 * as OpenAI's own files come. The marks are decoration beside the app's written name, so they carry no alt text.
 */
const HALVES = [
  { app: 'Claude', href: CLAUDE_APP_URL, mark: <svg viewBox="0 0 24 24" aria-hidden className="size-4 shrink-0 fill-[#d97757]"><path d={CLAUDE_MARK_PATH} /></svg> },
  { app: 'ChatGPT', href: CHATGPT_APP_URL, mark: <svg viewBox={CHATGPT_MARK.viewBox} aria-hidden className="size-4 shrink-0 fill-foreground"><path fillRule="evenodd" clipRule="evenodd" d={CHATGPT_MARK.path} /></svg> },
] as const

/**
 * ⛔ THE ONE "use eno in Claude | ChatGPT" STRIP, ABOVE THE HEADER (owner 2026-12-20: "add 1 button on visible spot … topline strip";
 * then, on the first version: "make whole top strips buttons on left claude on right chatgpt whole strip should have neutral background
 * blend in … harmonized authoritative … encourage users to click"). The whole strip is the two buttons, half the width each, on the
 * header's own background with the header's hairline under it, so it reads as part of the header rather than a banner on it.
 * header.tsx renders it before its sticky <header>, so it scrolls away with the page and the header stays the only thing pinned;
 * src/lib/ai-apps-strip.ts says on which pages. Not in the store apps (html.native) nor an installed web app (globals.css,
 * display-mode standalone): the page runs edge to edge there and this row would land in the status bar. Not over a phone's listing
 * photo either, where globals.css hides the header itself (`data-photo-first`), nor in the app's page sheet (html.app-sheet) — the
 * same rules, keyed on [data-ai-strip].
 *
 * ⛔ THE WORDS SAY "eno in ChatGPT", NEVER BARE "ask ChatGPT" (gate 2026-12-10, ucp.eno.vn): plain ChatGPT shows no eno listings;
 * eno's app inside it does. OpenAI's own pattern is "Use the [brand] plugin in ChatGPT to [task]"; VI "Dùng eno trên …", the
 * wording ucp.eno.vn uses. One whole sentence per half with the app as {app}, so a machine-translated language orders it itself.
 * The links are the two in ai-chat-connect.ts: on a phone each opens its own app (they claim those paths), elsewhere the plugin page.
 */
export function AiAppsStrip() {
  const { tr } = useLanguage()
  const pathname = usePathname()
  if (!aiStripShown(pathname)) return null
  const newTab = tr(' (opens in a new tab)', ' (mở trong thẻ mới)')
  // Literals inside tr(), so gen-ui-strings harvests them; safeTemplate falls back to the English if a translation lost {app}.
  // Three lengths so the app's name is never cut: a half is ~148–215px on a phone (320–430), ~380–480 from `sm` to `xl`, and only
  // from `xl` (1280) the ~570px the long sentence needs in the longer machine-translated languages (Opus gate, 2026-12-21).
  // Past that, the text ends in "…" rather than running under the arrow or the other half.
  const phone = safeTemplate(tr('eno in {app}', 'eno trên {app}'), 'eno in {app}')
  const short = safeTemplate(tr('Use eno in {app}', 'Dùng eno trên {app}'), 'Use eno in {app}')
  const long = safeTemplate(
    tr('Use eno in {app} to find products, services and rentals', 'Dùng eno trên {app} để tìm sản phẩm, dịch vụ và nhà thuê'),
    'Use eno in {app} to find products, services and rentals',
  )
  return (
    <nav data-ai-strip aria-label={tr('eno in AI apps', 'eno trong ứng dụng AI')} className="bg-background [html.native_&]:hidden">
      {/* The header's own frame (header.tsx's inner bar): the same width, side padding and hairline, so the two read as one. */}
      <div className="relative mx-auto grid w-full max-w-7xl grid-cols-2 px-3 sm:px-6 lg:px-8">
        {HALVES.map((h, i) => (
          <a
            key={h.app}
            href={h.href}
            target="_blank"
            rel="noopener noreferrer"
            className={cn(
              'group relative flex h-10 min-w-0 items-center justify-center gap-2 rounded-full px-2 max-[374px]:gap-1.5 max-[374px]:px-1 text-t-meta text-body outline-none transition-colors duration-[160ms] hover-pointer:hover:bg-muted hover-pointer:hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-inset focus-visible:ring-ring/50',
              // A short rule between the halves, centred on the line rather than the strip's full height.
              i > 0 && 'before:absolute before:left-0 before:top-1/2 before:h-4 before:w-px before:-translate-y-1/2 before:bg-border',
            )}
          >
            {h.mark}
            <span className="min-w-0 overflow-hidden text-ellipsis whitespace-nowrap">
              <span className="sm:hidden"><Sentence template={phone} app={h.app} /></span>
              <span className="max-sm:hidden xl:hidden"><Sentence template={short} app={h.app} /></span>
              <span className="max-xl:hidden"><Sentence template={long} app={h.app} /></span>
            </span>
            {/* Not under 375px: on a 320px phone a half is 148px, and the mark and the app's name need the room (measured: Vietnamese
                "eno trên ChatGPT" was cut there until the arrow went and the padding came in). */}
            <ArrowUpRight aria-hidden className="size-3.5 shrink-0 max-[374px]:hidden text-muted-foreground transition-[translate] duration-[160ms] hover-pointer:group-hover:translate-x-px hover-pointer:group-hover:-translate-y-px" />
            <span className="sr-only">{newTab}</span>
          </a>
        ))}
        <span aria-hidden className="pointer-events-none absolute inset-x-0 bottom-0 h-px bg-border sm:inset-x-6 sm:bg-border/60 lg:inset-x-8" />
      </div>
    </nav>
  )
}

/** The sentence with the app's name set as the strong word, wherever the language puts it. */
function Sentence({ template, app }: { template: string; app: string }) {
  const [before, ...rest] = template.split('{app}')
  return <>{before}<strong className="font-semibold text-foreground">{app}</strong>{rest.join(app)}</>
}
