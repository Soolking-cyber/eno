import { useSyncExternalStore } from 'react'
import { journeyQuery, type JourneyState } from '@/lib/rental-journey'

/**
 * THE PICK THAT HAS NOT LANDED YET (task 18, commit gate round 2). The rent check's pickers update at once, but the journey panel below
 * them shows the server's props for the PREVIOUS pick until `router.replace` finishes. Between the two, "Save" or "See these homes" would
 * act on the old district. The checker records the pick it just confirmed here; the panel is `pending` while that target differs from the
 * state it was rendered for, and it disables the save and the filtered links. A target that never lands (a failed navigation) expires, so
 * the panel cannot stay disabled for good. Client-only module state: nothing is stored or sent.
 */
export const PENDING_MAX_MS = 10_000

let target: string | null = null
let timer: ReturnType<typeof setTimeout> | null = null
const listeners = new Set<() => void>()
const emit = () => { for (const l of listeners) l() }

export function setPendingPick(qs: string | null): void {
  target = qs
  if (timer) clearTimeout(timer)
  timer = qs === null ? null : setTimeout(() => { target = null; timer = null; emit() }, PENDING_MAX_MS)
  emit()
}

/** True while the confirmed pick differs from the state the panel was rendered for. */
export function isPending(rendered: JourneyState, pick: string | null = target): boolean {
  return pick !== null && pick !== journeyQuery(rendered).toString()
}

export function usePendingPick(rendered: JourneyState): boolean {
  const pick = useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l) } }, () => target, () => null)
  return isPending(rendered, pick)
}
