'use client'

import type { RefObject } from 'react'
import { Button } from '@/components/ui/button'
import { Map } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { useScrolledPast } from '@/hooks/use-scrolled-past'
import { scrollBehavior } from '@/lib/reduced-motion'

/**
 * The way back to a phone's map from the list under it (blind test of 26 Dec 2026, three of three judges: "once you scroll to the
 * results the map is gone"). Only once the map has left the screen; the look and place of the feed's floating Map (map-float.ts).
 */
export function MapBack({ mapRef }: { mapRef: RefObject<HTMLDivElement | null> }) {
  const { tr } = useLanguage()
  if (!useScrolledPast(mapRef)) return null
  return (
    <Button
      variant="bare"
      size="none"
      data-map-back=""
      onClick={() => mapRef.current?.scrollIntoView({ behavior: scrollBehavior(), block: 'start' })}
      className="fixed bottom-[calc(max(env(safe-area-inset-bottom),var(--safe-area-inset-bottom,0px))+5rem)] left-1/2 z-40 h-11 -translate-x-1/2 gap-2 rounded-full bg-foreground px-5 text-sm font-bold text-background shadow-search animate-in fade-in lg:hidden [html.kb-open_&]:hidden [html[data-concierge]_&]:hidden [html.app-sheet_&]:hidden"
    >
      <Map className="size-5" aria-hidden />
      {tr('Map', 'Bản đồ')}
    </Button>
  )
}
