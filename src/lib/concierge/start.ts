import 'server-only'
import { speakLine, speakerFor, warmLine } from '@/lib/classroom/session-voice'
import type { Speaker } from '@/lib/classroom/turn-stream'
import { NATURAL_VOICE, type VoiceStyle } from '@/lib/classroom/pace'
import { MASCOT_VOICE } from '@/lib/classroom/voices'
import { logWarn } from '@/lib/log'
import { GUIDE_FACE, type GuideFaceConfig } from '@/lib/concierge/guide-assets'
import { EN_LINES, linesFor, type SpokenLanguage } from '@/lib/concierge/i18n'

/**
 * The concierge's one face and one voice (plan §3): the mascot (owner, 2026-12-31; the face fields below are for older
 * windows, guide-assets.ts) and its own voice, Soniox's Rina in every language the guide speaks (voices.ts MASCOT_VOICE).
 */
export const CONCIERGE_VOICE = MASCOT_VOICE

export const OPENING_LINE = EN_LINES.opening
/** The guide's voice in `lang` (Soniox's language for the line). */
const styleFor = (lang: SpokenLanguage): VoiceStyle => (lang === 'en' ? NATURAL_VOICE : { ...NATURAL_VOICE, language: lang })
/** The opening line in the language the guide speaks. */
export const openingLine = (lang: SpokenLanguage = 'en'): string => linesFor(lang).opening

/**
 * How the guide asks for its voice (session-voice.ts BoxOpts): Soniox first, in every language; eno's own speech server only
 * for an English or Vietnamese line Soniox cannot say (owner, 2026-12-31: one voice in all languages — until then the box spoke
 * those two first). ⛔ ONE ATTEMPT on the box (PLAN §10), as a GUIDE line: the server answers busy at once and lends the guide
 * only its share of the voices — the rest are the classroom's paid lessons'.
 */
const GUIDE_VOICE = { busyRetry: false, guide: true } as const

/** The guide's voice for one turn's sentences, streamed (session-voice.ts speakerFor). Null when neither service is set up. */
export function conciergeSpeaker(lang: SpokenLanguage = 'en'): Speaker | null {
  return speakerFor(CONCIERGE_VOICE, () => styleFor(lang), GUIDE_VOICE)
}

/** The face the window draws — static files of eno's own (nothing billed, no token). */
export function conciergeFace(): GuideFaceConfig {
  return GUIDE_FACE
}

/** How long a Start waits for the opening's voice (the classroom's OPENING_WAIT_MS). */
const OPENING_WAIT_MS = 2_500

/** Start making the opening's voice now — the window's config read (its ✨ shows) comes well before a Start. Never throws. */
export function warmOpening(lang: SpokenLanguage = 'en'): void {
  warmLine(openingLine(lang), CONCIERGE_VOICE, styleFor(lang), GUIDE_VOICE)
}

/**
 * The opening line's voice — base64 audio, or null when none could be made in time (the caption still shows it). Soniox makes it
 * ahead (warmOpening) and it is kept 10 minutes; a Start waits OPENING_WAIT_MS at most, then the box says it if it can.
 */
export async function openingAudio(lang: SpokenLanguage = 'en'): Promise<string | null> {
  return speakLine(openingLine(lang), CONCIERGE_VOICE, styleFor(lang), OPENING_WAIT_MS, GUIDE_VOICE).catch((e) => {
    logWarn('[concierge] opening voice failed', { status: (e as { status?: number }).status ?? null })
    return null
  })
}
