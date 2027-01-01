'use client'

import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { Tooltip } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { GUIDE_MARK } from '@/lib/concierge/mascot-assets'

/** The small, stationary search portrait has its own framing in Blood. */
export function GuideMark({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true" data-guide-mark=""
      className={cn('block shrink-0 bg-contain bg-center bg-no-repeat', className)}
      style={{ backgroundImage: `url("${GUIDE_MARK}")` }}
    />
  )
}

/** The AI guide's button inside every search bar — left of the map from sm up, and on a phone the field's right end
 *  (owner, 2026-10-29: "on mobile visible inside search bar right side"). Pressing it asks for help (client.ts
 *  askForHelp): the voice guide for the accounts its switch admits, the "eno AI" chat for every other account, the mascot's search when signed out. `active` is
 *  driven by the route so the mark has a ring while you're on that chat. */
export function AISearchButton({
  active, onClick, className, iconClassName = 'h-6 w-6',
}: { active: boolean; onClick: () => void; className?: string; iconClassName?: string }) {
  const { tr } = useLanguage()
  return (
    // ui/tooltip, not `title=` (UI climb 2026-11-09: judges found the bar's icon-only controls unexplained to a first-time
    // visitor, and `title` has no keyboard-focus reveal). The hint never opens on touch; the aria-label stays the name.
    <Tooltip content={tr('Ask eno AI', 'Hỏi eno AI')} side="bottom">
    <Button
      type="button"
      variant="bare"
      size="none"
      onClick={onClick}
      data-ask-eno=""
      // NAVIGATION, not a toggle: `active` is derived from the route (header.tsx: pathname ===
      // '/messages/ai') and clicking only pushes to that chat — it never "un-presses". aria-pressed
      // would mis-announce this as a pressed toggle button, so mark the current view with aria-current
      // instead ("page", since it navigates to a distinct page).
      aria-current={active ? 'page' : undefined}
      aria-label={tr('AI shopping assistant', 'Trợ lý mua sắm AI')}
      className={cn(
        // The portrait supplies its own colour. Keep the press feedback
        // and active location distinct without enlarging the search field.
        // ⛔ `active:duration-[60ms]` IS THE POINT OF THE WHOLE LINE, AND LEAVING IT OFF MADE THIS
        // BUTTON WORSE. Naming `scale` gives the press an easing it never had — but it also puts
        // it in the 200ms bucket, and `active:scale-[0.96]` was INSTANT before, because
        // `transition-colors` never covered scale. A reviewer caught the inversion: the sibling
        // hunk in the header added the active override in the same diff, this one did not, so the
        // change advertised as press polish delayed the acknowledgement on the search bar's most
        // tapped control. Press goes down fast and comes back on the slow curve.
        'rounded-full transition-[color,background-color,scale] duration-200 active:duration-[60ms] tap-44 relative active:scale-[0.96]',
        active && 'ring-2 ring-brand',
        className,
      )}
    >
      <GuideMark className={iconClassName} />
    </Button>
    </Tooltip>
  )
}
