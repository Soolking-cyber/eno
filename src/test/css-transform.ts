/**
 * A CSS transform as the DOM itself writes it back (component tests, jsdom). jsdom 31 canonicalises what it is given
 * (`translate(20px, 0px)` → `translate(20px)`, `-0%` → `0%`, `calc(0% + -30px)` → `calc(0% - 30px)`); jsdom 29 kept the text as set.
 * Both sides of an assertion go through the same parser, so a test compares positions, not spellings.
 * ⛔ It THROWS on a value the parser refuses: that reads back as '', which would match an element that never moved.
 */
export function css(transform: string): string {
  const el = document.createElement('div')
  el.style.transform = transform
  const out = el.style.transform
  if (transform.trim() !== '' && out === '') throw new Error(`css(): the DOM refused the transform "${transform}"`)
  return out
}
