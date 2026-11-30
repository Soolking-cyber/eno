import { containsPhoneNumber, findPhoneSpans } from '@/lib/phone'
import { containsContactInfo, findContactSpans } from '@/lib/publish-guard'

/**
 * TAKING THE CONTACT DETAILS OUT OF A LISTING'S TEXT, FOR THE SELLER, ON ONE TAP (2026-11-30, /admin/insights: "contact info
 * in the title or description" was 28 of the 116 Publish taps in 30 days, a quarter of them — and the form only ever said
 * "remove it", never WHAT, under neither field). Vietnamese sellers write "LH 0901 234 567" by habit; this finds exactly
 * that, names it, and can take it out.
 *
 * ⛔ ALL OR NOTHING. The result is offered only when what is left passes BOTH screens the wizard and the server run
 * (containsPhoneNumber, containsContactInfo). A text holding a form with no span — a number spelled out in words, an
 * e-mail written "name at gmail dot com" — gets `null`, and the seller edits it by hand with the note under the field.
 * A half-cleaned text behind a "Remove" button would bounce on the next tap and read as the button not working.
 *
 * Pure and client-safe (the wizard runs it on every render while the note shows).
 */
export type ContactStrip = {
  /** The text with the contact details (and the label in front of each, "LH:", "Zalo:") taken out. */
  text: string
  /** What was found, as the seller wrote it, in reading order — what the note names. */
  found: string[]
}

// The word a seller puts in front of a number or address: removed with it, so "LH: 0901…" leaves no dangling "LH:".
// Matched against at most LABEL_REACH characters BEFORE the span, anchored at their end, with a word boundary (line start,
// space, bracket, comma) in front. The `^` alternative is used only when that window starts at the line's start — a window
// cut mid-word must not read "…xLH" as the label "LH".
const LABEL_WORDS =
  '((?:(?:liên\\s*hệ|lien\\s*he|gọi|goi|nhắn(?:\\s*tin)?|nhan(?:\\s*tin)?)(?:\\s*(?:qua|cho\\s*em|em|anh|chị|chi))?|lh|sđt|sdt|đt|dt|điện\\s*thoại|dien\\s*thoai|hotline|zalo|(?:call|text|message|whatsapp|e-?mail|mail|contact)(?:\\s+me)?(?:\\s+(?:at|on|via))?|phone|tel|mobile)\\s*[:.\\-–]?\\s*)$'
const LABEL_AT_LINE_START = new RegExp(`(?:^|[\\s([,;])${LABEL_WORDS}`, 'iu')
const LABEL_MID_LINE = new RegExp(`[\\s([,;]${LABEL_WORDS}`, 'iu')
const LABEL_REACH = 32
// A line that held nothing but the contact once it is gone: blank, or only bullets and punctuation.
const LEFTOVER_LINE = /^[\s\-–—•·*:,.;|/()[\]]*$/u

/** One line's spans, merged where they overlap or touch ("zalo: 0901…" is a SOCIAL span and a phone span). */
function lineSpans(line: string): { start: number; end: number }[] {
  const raw = [...findPhoneSpans(line), ...findContactSpans(line)].sort((a, b) => a.start - b.start || b.end - a.end)
  const spans: { start: number; end: number }[] = []
  for (const sp of raw) {
    const last = spans[spans.length - 1]
    if (last && sp.start <= last.end) last.end = Math.max(last.end, sp.end)
    else spans.push({ ...sp })
  }
  return spans
}

/** A line that lost something: doubled spaces close up, a space before punctuation goes, a separator or joining word left
 *  hanging at the end goes ("Giá 5tr -", "…, or"). A bullet at the START of a line is the seller's own and stays. */
function tidyLine(line: string): string {
  return line
    .replace(/[ \t]{2,}/g, ' ')
    .replace(/[ \t]+([,.;:!?)])/g, '$1')
    .replace(/([,;])(?:[ \t]*[,;])+/g, '$1')
    .replace(/[ \t]*[-–—:,;/|][ \t]*$/, '')
    .replace(/[ \t,]+(?:or|and|hoặc|hoac|và|va)[ \t]*$/iu, '')
    .trim()
}

export function stripContactInfo(text: string): ContactStrip | null {
  if (!containsPhoneNumber(text) && !containsContactInfo(text)) return { text, found: [] }

  // LINE BY LINE: a span never crosses a line break, so a cut can never move another line, and lines nobody touched keep
  // the seller's own spacing. A contact written ACROSS lines has no span here and is caught by the re-check below.
  const found: string[] = []
  const kept: string[] = []
  for (const line of text.split('\n')) {
    const spans = lineSpans(line)
    if (spans.length === 0) { kept.push(line); continue }
    found.push(...spans.map((sp) => line.slice(sp.start, sp.end).trim()).filter(Boolean))
    let out = line
    for (let i = spans.length - 1; i >= 0; i--) {
      const { end } = spans[i]
      let { start } = spans[i]
      const from = Math.max(0, start - LABEL_REACH)
      const label = (from === 0 ? LABEL_AT_LINE_START : LABEL_MID_LINE).exec(out.slice(from, start))
      if (label) start -= label[1].length
      out = out.slice(0, start) + out.slice(end)
    }
    const tidy = tidyLine(out)
    if (!LEFTOVER_LINE.test(tidy)) kept.push(tidy)
  }
  if (found.length === 0) return null
  const cleaned = kept.join('\n').trim()

  if (containsPhoneNumber(cleaned) || containsContactInfo(cleaned)) return null
  return { text: cleaned, found }
}
