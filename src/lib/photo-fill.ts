/**
 * "LET AI FILL IN THE LISTING FROM THE PHOTO" — the answer, asked ONCE per device (owner, 2026-12-22, hub question 52: "the
 * seller is still asked once before a photo goes to the AI"). The post form then fills from the first photo by itself, guests
 * included. Only this question's own two buttons answer it: tapping "Autofill from photo" is a yes for that one photo.
 * ⛔ THE STORE APPS KEEP THEIR OWN QUESTION (src/lib/ai-consent.ts, `listing`), per account: nothing here answers for it.
 * Storage may refuse (a private window): the answer then lasts this page, and the next visit asks again.
 */
export type PhotoFillAnswer = 'on' | 'off' | null
export const PHOTO_FILL_KEY = 'eno:photo-fill'
let memory: PhotoFillAnswer = null

export function readPhotoFill(): PhotoFillAnswer {
  try {
    const v = localStorage.getItem(PHOTO_FILL_KEY)
    if (v === 'on' || v === 'off') return v
  } catch { /* storage refused — this page's own answer */ }
  return memory
}

export function writePhotoFill(answer: 'on' | 'off'): void {
  memory = answer
  try { localStorage.setItem(PHOTO_FILL_KEY, answer) } catch { /* kept for this page */ }
}

/** Undo takes the standing yes back with it: the next post asks again. Tests reset with it too. */
export function forgetPhotoFill(): void {
  memory = null
  try { localStorage.removeItem(PHOTO_FILL_KEY) } catch { /* nothing stored */ }
}

/**
 * The shelves a photo never fills by itself: a home, a job and a service are told in words, and the reader answers in SALE
 * terms (a flat for rent reads as a flat for sale). The "Autofill from photo" button still works there.
 */
const NOT_FROM_A_PHOTO = new Set(['rentals', 'property', 'jobs', 'services', 'community-events', 'tickets-travel'])
export const fillsFromPhoto = (categorySlug: string): boolean => !NOT_FROM_A_PHOTO.has(categorySlug)
