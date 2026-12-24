/**
 * WHERE A TEACHER'S FACE SITS IN THEIR PHOTO (owner-approved 2026-12-25, hub question 79: "whole faces"). A card is a square and
 * most teacher photos are tall, so the card cuts the top or the bottom off; one fixed cut (18 % from the top) lost some heads.
 * The photo check (photo-check.ts) says where the head starts and the chin ends, and `photoFocusY` turns that into the
 * `object-position` percentage that keeps the head whole.
 * ⛔ ONE NUMBER ABOUT THE PICTURE, NOTHING ABOUT THE PERSON: how far down the square is cut, never a face print.
 *
 * STORED on the teacher's own Listing row, in `attributes` (null on every teacher row before this; every card query reads the
 * column already): `{"photoFocus":{"of":"<object key>","y":12}}`. ⛔ IT NAMES ITS PHOTO: the card uses it only while the row's
 * first photo is that object, so a photo changed by any path falls back to the fixed cut, never to another photo's.
 */

/** The head's top (hair or hat included) and the chin's bottom, as percentages of the photo's height from the top. */
export type HeadSpan = { top: number; chin: number }

/** Where the face's middle lands in the square, from its top: above the centre, as a portrait is framed. */
const FACE_AT = 0.42
/** Air kept over the head, in square heights. */
const AIR = 0.05

/** The percentage for `object-position: 50% y%`, or null: a photo no taller than wide is not cut there, or no usable head. */
export function photoFocusY(head: HeadSpan | null | undefined, width: number, height: number): number | null {
  if (!head || !(width > 0) || !(height > width)) return null
  const tall = height / width
  const top = (head.top / 100) * tall
  const chin = (head.chin / 100) * tall
  if (!(top >= 0 && chin > top && chin <= tall)) return null
  const middle = (top + chin) / 2
  // A face taller than the square cannot be whole: centred. Else its middle at FACE_AT, never cutting into the head's air.
  const cut = chin - top > 1 ? middle - 0.5 : Math.max(chin - 1, Math.min(middle - FACE_AT, top - AIR))
  return Math.round((100 * Math.min(Math.max(cut, 0), tall - 1)) / (tall - 1))
}

/** The Listing.attributes value for a teacher row whose photo was just checked: null when there is nothing to say. */
export function photoFocusAttributes(key: string | null, y: number | null | undefined): string | null {
  return key && y != null ? JSON.stringify({ photoFocus: { of: key, y } }) : null
}

/** The stored percentage, only for the photo it was read from. */
export function storedPhotoFocusY(attributes: string | null | undefined, photoUrl: string | undefined): number | null {
  if (!attributes || !photoUrl) return null
  let f: { of?: unknown; y?: unknown } | undefined
  try { f = (JSON.parse(attributes) as { photoFocus?: typeof f } | null)?.photoFocus } catch { return null }
  if (!f || typeof f.of !== 'string' || !f.of || !photoUrl.endsWith(`/listings/${f.of}`)) return null
  return typeof f.y === 'number' && f.y >= 0 && f.y <= 100 ? f.y : null
}
