/**
 * TEXT SOMEBODY TYPED ON THIS PAGE AND HAS NOT SENT: a chat's draft, a form's words. Help that would open on another page never takes
 * it along (client.ts askForHelp; the mascot says "later"). Fields whose text is lost with the page; a search or a filter is not.
 * Listened for from the page's start (mascot-helper.tsx), since a field cannot say afterwards whether a person or the page wrote it.
 */
const WRITTEN = 'textarea, input:not([type=search],[type=checkbox],[type=radio],[type=range],[type=file],[role=combobox],[role=searchbox],[inputmode=numeric])'
const written = new Set<HTMLInputElement | HTMLTextAreaElement>()

export function watchTypedText(): () => void {
  const onInput = (e: Event) => { const el = e.target; if (el instanceof HTMLElement && el.matches(WRITTEN) && el.closest('main, .chat-footer')) written.add(el as HTMLInputElement) }
  document.addEventListener('input', onInput, true)
  return () => { document.removeEventListener('input', onInput, true); written.clear() }
}
/** Saved, on a form that keeps its values on screen: those are no longer unsent. Its caller names what it saved; another form's text stays. */
export function textSaved(...values: (string | null | undefined)[]): void {
  const saved = new Set(values.map((v) => v?.trim()))
  for (const el of written) if (saved.has(el.value.trim())) written.delete(el)
}
export function typedTextHere(): boolean {
  for (const el of written) if (!el.isConnected) written.delete(el)
  return [...written].some((el) => el.value.trim())
}
