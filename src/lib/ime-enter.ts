/**
 * Is this Enter keydown confirming an IME composition rather than asking to submit?
 *
 * Vietnamese Telex/VNI, Japanese, Chinese and Korean input methods confirm the syllable or candidate with
 * Enter. A custom "Enter sends" handler that ignores this posts a half-typed word. Chrome and Firefox set
 * `isComposing` on that keydown; Safari, including the iPhone app's WebView, resets it before the handler
 * runs (WebKit bug 165004) but still reports keyCode 229 (VK_PROCESSKEY). Check both, and only after the
 * caller has seen `key === 'Enter'`: mobile keyboards also send 229 for ordinary letters.
 * Source: Chrome's Modern Web Guidance, "IME-safe enter-to-submit".
 */
export function isComposingEnter(e: { nativeEvent: Pick<KeyboardEvent, 'isComposing' | 'keyCode'> } | Pick<KeyboardEvent, 'isComposing' | 'keyCode'>): boolean {
  const n = 'nativeEvent' in e ? e.nativeEvent : e
  return n.isComposing === true || n.keyCode === 229
}
