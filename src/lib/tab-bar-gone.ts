import { useSyncExternalStore } from 'react'

/** Whether the phone's tab bar has slid away (mobile-nav.tsx says so). For what stands ON it: the mascot, which goes down with it. */
let gone = false
const listeners = new Set<() => void>()

export function setTabBarGone(next: boolean): void {
  if (next === gone) return
  gone = next
  for (const l of listeners) l()
}
const subscribe = (l: () => void) => {
  listeners.add(l)
  return () => { listeners.delete(l) }
}
export const useTabBarGone = (): boolean => useSyncExternalStore(subscribe, () => gone, () => false)
