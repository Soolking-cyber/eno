/**
 * THE KEYBOARD, BEFORE THE FIELD IS THERE. iOS raises it only for a focus made inside the tap, and the mascot's panel may still be
 * on its way (its code loads after the page has settled). An unseen field takes the focus now; the panel's own field takes it over
 * with whatever was typed meanwhile, the keyboard staying up. Tiny on purpose: it ships with every page.
 */
const GIVE_UP_MS = 6_000
let held: HTMLInputElement | null = null
let timer: ReturnType<typeof setTimeout> | undefined
/** Typed before it gave up on a slow line: the panel still gets it. */
let kept = ''

export function holdField(): void {
  if (held) return
  held = document.createElement('input')
  held.type = 'text'
  held.tabIndex = -1
  held.setAttribute('aria-hidden', 'true')
  // 16px: anything smaller and iOS zooms the page.
  held.style.cssText = 'position:fixed;top:0;left:0;width:1px;height:1px;opacity:0;font-size:16px;pointer-events:none'
  document.body.append(held)
  held.focus({ preventScroll: true })
  held.value = kept
  timer = setTimeout(() => { const typed = heldText(); releaseField(); kept = typed }, GIVE_UP_MS)
}
/** What was typed so far. ⚠️ Call `releaseField` only once the next field has the focus, or the keyboard goes down. */
export const heldText = (): string => held?.value ?? kept
/** The keyboard is up for the mascot, whose field is on its way. */
export const fieldHeld = (): boolean => held !== null
export function releaseField(): void {
  clearTimeout(timer)
  held?.remove()
  held = null
  kept = ''
}
