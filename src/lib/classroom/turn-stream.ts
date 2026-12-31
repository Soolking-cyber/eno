import { logError, logWarn } from '@/lib/log'
import { quietError } from './quiet-error'
import { replyParts } from './reply-parts'
import { mayBeSpoken } from './contact-gate'
import type { TutorEvent, TutorReply } from './tutor-ai'
import type { PaceChange, VoicePace } from './pace'
import { vietnameseSentence } from './language'

/**
 * ONE TURN'S ANSWER, STREAMED (owner, 2026-10-26: "mvp should work flawless delayless"). The turn route answers with JSON
 * lines (application/x-ndjson), each written the moment it exists:
 *
 *   heard         the learner's words (the transcript) — on screen while the avatar thinks
 *   say           one sentence of the reply, as soon as the brain has written it (tutor-ai.ts tutorTurnStream) …
 *   pcm           … then its voice as it is made: raw PCM16 mono at `rate` Hz, base64 (eno's speech server, /tts/stream)
 *   part-end      that sentence's voice is complete; `last`: the whole reply's is — ⚡ sent the moment the reply's last
 *                 sentence is voiced, BEFORE the save (owner, 2026-10-27: "need super fast response"): the face closes the
 *                 reply at once (Spatius animates a reply's last part only once it is closed) and the learner's turn
 *                 comes back as soon as the voice ends. Nothing is voiced after it.
 *   drill         right before `part-end last`, when the reply asked for a repeat-after-me sentence: the page sends the
 *                 next turn's clip for it (an answer may come before `reply` does)
 *   audio-failed  a sentence whose voice could not be made (its words were on screen; the next one is still tried)
 *   reply         the turn as SAVED — hints, the drill, the time left — once the brain has finished (the voice may still
 *                 be playing)
 *   error         the turn could not be answered and nothing was said: the page says "try again" (then end)
 *   no-drill      the saved reply's drill is withdrawn (a sentence's voice failed or the page left mid-voice): the next
 *                 turn is not a repeat-after-me
 *   end           the answer is complete — a stream that stops before it was cut off
 *
 * So the avatar starts talking about a second after the learner stops, not after the whole reply and then its whole voice
 * (measured 2026-10-26 before this: 7-13 s).
 * ⛔ THE TURN DOES NOT DEPEND ON ITS READER: the brain runs to its end and the turn is saved even when the page goes away
 * mid-answer (talked over, closed) — only the voice stops. ⛔ Nothing is stored but the saved turn; no words are logged.
 */
export type TurnLine =
  | { kind: 'heard'; learnerText: string }
  /** `lang` 'vi': a sentence of the tutor's Vietnamese help (tutor-ai.ts `support`) — the page marks it as Vietnamese. */
  | { kind: 'say'; part: number; text: string; lang?: 'vi' }
  | { kind: 'pcm'; part: number; rate: number; data: string }
  | { kind: 'part-end'; part: number; last: boolean }
  | { kind: 'drill'; expect: string }
  | { kind: 'audio-failed'; part: number }
  | ({ kind: 'reply' } & SavedReply)
  | { kind: 'error'; error: 'tutor_unavailable' }
  | { kind: 'no-drill' }
  | { kind: 'end' }

/** The turn as saved — what the `reply` line carries. */
export type SavedReply = {
  seq: number
  learnerText: string
  reply: string
  hint: string
  hintVi: string
  expect: string | null
  heardAs: { heard: string; meant: string }[]
  secondsLeft: number
  /** The voice's pace after this turn (pace.ts) — the call's chips show it, unless the learner tapped one since. */
  pace?: VoicePace
  /** The tutor's Vietnamese help, said before `reply` (tutor-ai.ts `support`) — absent when there was none. */
  support?: string
}

/** One line in the avatar's voice, as it is made (speech-local.ts synthesizeStream); `pauseMs` of silence goes BEFORE it
 *  when it follows another sentence of the same reply (pace.ts pauseMs) — never after a reply's last sentence. */
/** `prerollMs`: hold this much of the line before its first sound goes out — a voice made only a little faster than real
 *  time, in bursts (the guide's Vietnamese on eno's box, ZeroTTS), runs dry between them otherwise (owner, 2026-10-29: "its
 *  laggy chopped voice"). Absent: the first frames go alone, at once, as before. */
export type VoiceStream = { rate: number; chunks: AsyncIterable<Uint8Array>; pauseMs?: number; prerollMs?: number }
/**
 * A sentence → its voice. `ahead()`: how many sentences may be VOICED AHEAD of the one being heard, read per sentence — 0
 * for eno's box (its 4 CPUs make one line at a time faster: one ahead slowed both), more for a voice made elsewhere at
 * about real time (Soniox: one at a time left a ~0.6 s hole between sentences and a voice that only just kept up — owner,
 * 2026-10-28: "the ai voice is gittery … the pauses … a tiny bit long").
 */
/** `o.ahead`: asked for before its turn (never said by the box); `o.box`: its turn came after a voice made ahead failed —
 *  the box says it straight away when there is one (no second wait on Soniox). `o.lang` 'vi': a Vietnamese line — its
 *  speaker never hands it to the English box (session-voice.ts). */
/** `turnMs`: how long a line made ahead may keep its turn waiting for its first sound before the box says it instead (the
 *  same wait a line asked for in its turn gets — session-voice.ts SONIOX_FIRST_SOUND_MS, when there is a box).
 *  `viTurnMs`: the same wait for a VIETNAMESE line — past it the line goes without a voice (no box speaks Vietnamese): its
 *  words stay on screen and the English reply after it is never held longer (commit review, codex).
 *  `boxed()`: the reply has moved to the box for good (the guide: one voice an answer), so a voice made ahead elsewhere is not used. */
export type Speaker = ((text: string, signal: AbortSignal, o?: { ahead?: boolean; box?: boolean; lang?: 'vi' }) => Promise<VoiceStream>) & { ahead?: () => number; turnMs?: number; viTurnMs?: number; boxed?: () => boolean }

/** A line as said: `lang` 'vi' voiced in Vietnamese (English when absent); `help` — a sentence of the tutor's Vietnamese
 *  help (tutor-ai.ts `support`), never of the reply. */
type Said = { text: string; lang?: 'vi'; help?: true }
const said1 = (text: string, lang?: 'vi', help?: true): Said => ({ text, ...(lang ? { lang } : {}), ...(help ? { help } : {}) })
/** What the learner hears of a reply: its Vietnamese help, then the English reply. */
const heardOf = (r: TutorReply) => [r.support ?? '', r.reply].filter(Boolean).join(' ')
/** Lines as said → the reply and the help they make — a cut-off reply is saved as it was heard, each line where it came from
 *  (a Vietnamese sentence of the REPLY stays in the reply: the help keeps its own cap — commit review, opus). */
function splitSaid(lines: readonly Said[]): { reply: string; support?: string } {
  const reply = lines.filter((l) => !l.help).map((l) => l.text).join(' ')
  const support = lines.filter((l) => l.help).map((l) => l.text).join(' ')
  return support ? { reply, support } : { reply }
}
/** A cut-off reply as heard: no hint, no drill — the contact gate read over ALL of it. */
function cutOff(lines: readonly Said[]): TutorReply {
  const all = lines.map((l) => l.text).join(' ')
  const parts = splitSaid(lines)
  return mayBeSpoken([], all)
    ? { ...parts, hint: '', hintVi: '', expect: null, heardAs: [], safety: false, pace: null }
    : { reply: '', hint: '', hintVi: '', expect: null, heardAs: [], safety: false, pace: null }
}
/** The parts of a whole reply to voice, in order, each in its language: the help (Vietnamese), then the reply. */
function partsOf(r: { reply: string; support?: string }): Said[] {
  return [
    ...replyParts(r.support ?? '').map((text) => said1(text, 'vi', true)),
    ...replyParts(r.reply).map((text) => said1(text, vietnameseSentence(text) ? 'vi' : undefined)),
  ]
}

/** The brain's whole answer, as tutor-ai.ts's `final` event gives it. */
export type Answer = { reply: TutorReply; model: string; calls: number }

/** A turn being answered: its lines for the route, `stop` when the route's client has gone, `done` when all is over. */
export type TurnStream = { lines: AsyncGenerator<TurnLine, void, undefined>; stop: () => void; done: Promise<void> }

/** Voice per `pcm` line after the first: ~100 ms at 24 kHz. The FIRST frames go alone, at once — the sound starts. */
export const PCM_LINE_BYTES = 4_800

export function streamTurn(t: {
  learnerText: string
  /** The brain's events (tutor-ai.ts tutorTurnStream). */
  events: AsyncIterable<TutorEvent>
  /** The avatar's voice; null = none (the words still reach the screen). */
  speak: Speaker | null
  /** Saves the answered turn and returns the `reply` line; throws when it could not (having given the row back, or kept
   *  a harm flag, itself). `clientGone()`: has the page left NOW — read at the moment work is scheduled "after the
   *  response" (2026-10-26 review round 2, opus: a value read before the save's awaits could be stale). */
  save: (a: Answer, ctx: { clientGone: () => boolean }) => Promise<SavedReply>
  /** No answer at all: gives the reserved turn back. Never throws. */
  giveUp: (e: unknown) => Promise<void>
  /** eno's own kind words for a turn the brain flagged for harm but whose reply could not be used (safety.ts) — and the
   *  same in Vietnamese, for a child or a beginner (said first). */
  safetyLine: string
  safetySupport?: string
  /** Ends the brain: the page has gone (talked over, closed) — what was said by then is the reply. */
  stopBrain?: () => void
  /** The saved turn sets no drill after all (a sentence's voice failed). Never throws (it retries once, then logs). */
  dropDrill?: () => Promise<void>
  /** The learner asked for a slower or faster voice (the tutor's `pace`, before its first sentence): the speaker's next
   *  sentences use the new pace. Never for a flagged turn. */
  onPace?: (change: PaceChange) => void
}): TurnStream {
  const q = lineQueue<TurnLine>()
  const gone = new AbortController()
  /** The sentences whose voice had started (or, with no voice, whose words were shown) — what the learner heard. */
  const voiced: Said[] = []
  const voice = voiceOf(q, t.speak, gone.signal, (text, lang, help) => voiced.push(said1(text, lang, help)))
  const done = (async () => {
    q.push({ kind: 'heard', learnerText: t.learnerText })
    const said: Said[] = []
    let answer: Answer | null = null
    let harm = false
    /** The brain said `spoken`: the reply's voice is closed — nothing after it is said or saved. */
    let closed = false
    try {
      for await (const ev of t.events) {
        // ⛔ A TALKED-OVER REPLY ENDS WHERE THE LEARNER STOPPED HEARING IT (2026-10-26 review, opus): sentences written
        // after the page left are never said, never saved — the history holds only what the learner heard.
        if (ev.kind === 'say') { if (!gone.signal.aborted && !closed) { said.push(said1(ev.text, ev.lang, ev.help)); voice.say(ev.text, ev.lang, ev.help) } }
        else if (ev.kind === 'safety') harm ||= ev.harm
        else if (ev.kind === 'pace') { if (!harm) t.onPace?.(ev.change) }
        // Nothing more will be said: the reply's voice closes once its queued sentences are out (a flagged reply never
        // gets here — tutor-ai.ts never says `spoken` for one).
        else if (ev.kind === 'spoken') { if (!gone.signal.aborted && !harm) { closed = true; voice.close(ev.expect) } }
        else answer = { reply: ev.reply, model: ev.model, calls: ev.calls }
      }
      if (!answer) throw new Error('classroom_no_answer')
      // A flag the brain raised is the turn's, whatever its final answer says (defence in depth: they come from one JSON).
      if (harm && !answer.reply.safety) throw Object.assign(new Error('classroom_flag_mismatch'), { safety: true, calls: answer.calls })
    } catch (e) {
      const calls = (e as { calls?: number } | null)?.calls ?? 1
      // ⛔ A HARM FLAG RAISED BEFORE THE BRAIN FAILED IS KEPT (2026-10-26 review, codex P1).
      if ((e as { safety?: boolean } | null)?.safety || harm) {
        // ⛔ A HARM FLAG IS NEVER LOST WITH ITS REPLY (2a round 5, opus): the model flagged the turn but its words could not
        // be used — eno's own kind words, saved flagged, and a person is alerted (save).
        answer = { reply: { reply: t.safetyLine, ...(t.safetySupport ? { support: t.safetySupport } : {}), hint: '', hintVi: '', expect: null, heardAs: [], safety: true, pace: null }, model: 'eno-safety', calls }
      } else if (said.length) {
        // The brain broke off — or the page left — after some of the reply was said: what the learner heard IS the reply.
        // Every sentence passed the gate with all before it (contact-gate.ts); checked once more as the saved text.
        if (!gone.signal.aborted) logWarn('[classroom] reply cut off mid-stream', { status: (e as { status?: number } | null)?.status ?? null })
        answer = { reply: cutOff(said), model: 'cut-off', calls }
      } else {
        await t.giveUp(e)
        q.push({ kind: 'error', error: 'tutor_unavailable' })
        q.push({ kind: 'end' })
        q.close()
        return
      }
    }
    // ⚡ EVERY VOICE IS OUT BEFORE THE SAVE (2026-10-27 plan review, codex + opus): the learner's turn may now come back
    // before the save (the reply's voice closes first) — so what was HEARD is settled first, and the row says exactly that.
    await voice.done()
    const flat = (x: string) => x.replace(/\s+/g, ' ').trim()
    // ⛔ THE PAGE LEFT (talked over, closed) BEFORE THE REPLY WAS ALL VOICED: the reply is what WAS voiced — sentences
    // written but still queued for their voice were never heard, and a drill among them would score the next turn against
    // a sentence nobody asked for (2026-10-26 review round 2, codex + opus). A flag is kept whatever the page did.
    if (gone.signal.aborted && !answer.reply.safety && flat(voiced.map((l) => l.text).join(' ')) !== flat(heardOf(answer.reply))) {
      if (!voiced.length) {
        await t.giveUp(new Error('classroom_unheard'))
        q.close()
        return
      }
      answer = { reply: cutOff(voiced), model: 'cut-off', calls: answer.calls }
    } else if (gone.signal.aborted) {
      // Every sentence had begun to sound — but a sentence counts from its FIRST sound, so the last one (the drill's
      // "say after me…") may have been cut mid-way (review round 2, codex): never a drill from a reply the page left.
      answer = { ...answer, reply: { ...answer.reply, expect: null } }
    } else if (closed && !answer.reply.safety && flat(said.map((l) => l.text).join(' ')) !== flat(heardOf(answer.reply))) {
      // Closed, the reply is what was said (tutor-ai.ts says exactly that) — defence in depth: never a word saved that was not.
      logWarn('[classroom] a closed reply differs from what was said — saved as said')
      answer = { reply: { ...splitSaid(said), hint: '', hintVi: '', expect: null, heardAs: [], safety: false, pace: null }, model: 'cut-off', calls: answer.calls }
    }
    // A flagged turn never sets a drill (2a round 10, opus): nothing after a disclosure is scored as a repeat of anything.
    if (answer.reply.safety) answer = { ...answer, reply: { ...answer.reply, expect: null } }
    // A sentence whose voice failed may have carried the drill's "say after me…": withdrawn BEFORE the row is written — a
    // next turn reserved right after the save is never scored against a request nobody heard.
    // (The help's voice never carried it: a Vietnamese help line that failed — Soniox resting — keeps the drill; commit
    // review, opus.)
    if (answer.reply.expect && voice.replyFailed() > 0) answer = { ...answer, reply: { ...answer.reply, expect: null } }
    let saved: SavedReply | null = null
    try {
      saved = await t.save(answer, { clientGone: () => gone.signal.aborted })
    } catch {
      // save() gave the row back (or kept the flag) and logged it. A learner who has heard nothing hears "try again".
      if (!said.length && !answer.reply.safety) {
        q.push({ kind: 'error', error: 'tutor_unavailable' })
        q.push({ kind: 'end' })
        q.close()
        return
      }
      // The page was told the reply's drill with its end (`drill`, before the save): the row was not written, so the
      // history holds no such drill — the page drops it, and no clip is scored against a drill nobody saved (2026-10-27
      // review, codex).
      if (voice.drilled()) q.push({ kind: 'no-drill' })
    }
    // ⛔ A FLAGGED REPLY IS SPOKEN ONLY NOW — whole, checked by acceptTutorReply and saved first (tutor-ai.ts never hands
    // over a sentence of it): the model's kind words, or eno's own.
    if (answer.reply.safety) for (const p of partsOf(answer.reply)) voice.say(p.text, p.lang, p.help)
    if (saved) q.push({ kind: 'reply', ...saved })
    await voice.done()
    // A page that left after the save may not have heard the drill's instruction play out: the next turn is not scored
    // against it (review round 2, codex: a cancel after the save could not revise it). Withdrawn BEFORE the answer ends —
    // the page cannot send its next turn against the old drill — and the page is told (review of that fix, codex + opus).
    // (A failed voice withdrew it before the save, above.)
    if (saved?.expect && (voice.replyFailed() > 0 || gone.signal.aborted)) {
      await t.dropDrill?.()
      q.push({ kind: 'no-drill' })
    }
    voice.end()
    q.close()
  })().catch((e) => {
    logError(quietError(e), { op: 'classroom.turn.stream' })
    q.close()
  })
  return { lines: q.lines(), stop: () => { gone.abort(); t.stopBrain?.(); q.close() }, done }
}

/**
 * A retried upload of a turn already answered: the same answer again (session-turn.ts decides whose voice is made again —
 * `speak` null answers with the words alone).
 */
export function replayTurn(saved: SavedReply, speak: Speaker | null): TurnStream {
  const q = lineQueue<TurnLine>()
  const gone = new AbortController()
  const voice = voiceOf(q, speak, gone.signal)
  const done = (async () => {
    if (saved.learnerText) q.push({ kind: 'heard', learnerText: saved.learnerText })
    if (speak) for (const p of partsOf(saved)) voice.say(p.text, p.lang, p.help)
    q.push({ kind: 'reply', ...saved })
    await voice.finish()
    q.close()
  })().catch((e) => {
    logError(quietError(e), { op: 'classroom.turn.replay' })
    q.close()
  })
  return { lines: q.lines(), stop: () => { gone.abort(); q.close() }, done }
}

/**
 * The reply's voice: its sentences said in order — each `say` first, then its frames; a sentence after the first is
 * preceded by its pause (pace.ts pauseMs — between sentences only, never after the last). Made ONE AT A TIME on eno's box
 * (⛔ measured 2026-10-27 on the owner's Mac: asking for the next sentence's voice while one streams made BOTH slower — two
 * lines at once share the speech server's 4 CPUs — and the face's first 2 s of audio came later, 1.07–1.28 s → 1.48–1.81 s);
 * made AHEAD — `speak.ahead()` sentences beyond the one being heard, still SENT in order — when the voice is made elsewhere
 * at about real time (Soniox, session-voice.ts): the next sentence is ready the moment the last one ends, so there is no
 * hole between them and the page never runs dry inside one. A sentence whose voice fails is 'audio-failed' and the
 * next one is still made. close(): nothing more will be said — the last part-end goes out (after a `drill` line, when the
 * reply asked for one and every voice was made) the moment the queued sentences' voices are out; a sentence after that is
 * never voiced: the page has closed the face's reply (another send would start a new one over it). finish(): when every
 * sentence's voice is done, the last part-end (unless close() sent it) and end.
 */
export function voiceOf(q: Pick<LineQueue<TurnLine>, 'push'>, speak: Speaker | null, gone: AbortSignal, onVoiced?: (text: string, lang?: 'vi', help?: true) => void) {
  let parts = 0
  let failed = 0
  /** Failed voices of the REPLY's own lines — the help's never carry the drill's request. */
  let replyFailed = 0
  let closed = false
  let drilled = false
  let chain: Promise<void> = Promise.resolve()
  /** Sentences said but not yet sent, in order, with their voice when it was started ahead. */
  const waiting: { part: number; text: string; lang?: 'vi'; help?: true; voicing?: Promise<VoiceStream>; wasAhead?: boolean; stop?: () => void }[] = []
  /** The part being sent (-1: none) and the last one sent. The CURRENT line — the one being sent, or with none the next —
   *  is asked for as itself, never "ahead" (review, opus: a slow Soniox then cost the first sentence two waits). */
  let sendingPart = -1
  let lastSent = -1
  const isCurrent = (part: number) => (sendingPart === -1 ? part === lastSent + 1 : part === sendingPart)
  /** Start the next sentences' voices while the speaker allows them ahead (Speaker `ahead`); never on the box. */
  const kick = () => {
    if (!speak || gone.aborted) return
    const room = speak.ahead?.() ?? 0
    let started = waiting.filter((w) => w.voicing).length
    for (const w of waiting) {
      if (started >= room) break
      if (w.voicing) continue
      w.wasAhead = !isCurrent(w.part)
      // Its own stop too: a line made ahead that is still silent when its turn comes is cancelled at Soniox for the box.
      const own = new AbortController()
      w.stop = () => own.abort()
      const o = { ...(w.wasAhead ? { ahead: true } : {}), ...(w.lang ? { lang: w.lang } : {}) }
      w.voicing = speak(w.text, AbortSignal.any([gone, own.signal]), Object.keys(o).length ? o : undefined)
      // Its failure is one()'s to handle when its turn comes — never an unhandled rejection meanwhile.
      w.voicing.catch(() => undefined)
      started += 1
    }
  }
  const one = async (part: number, text: string, lang?: 'vi', help?: true) => {
    sendingPart = part
    try {
      await sendOne(part, text, lang, help)
    } finally {
      sendingPart = -1
      lastSent = part
    }
  }
  const sendOne = async (part: number, text: string, lang?: 'vi', help?: true) => {
    const mine = waiting.find((w) => w.part === part)
    const ahead = mine?.voicing
    // Only a voice asked for AHEAD is asked again in its turn — the current line's own ask already had the box behind it
    // (review, codex + opus: a failed box was asked twice).
    const retry = !!mine?.wasAhead
    const stopAhead = mine?.stop
    if (mine) waiting.splice(waiting.indexOf(mine), 1)
    kick() // this one is being sent now: the room it held goes to the next
    if (gone.aborted) return
    q.push(lang ? { kind: 'say', part, text, lang } : { kind: 'say', part, text })
    // A sentence counts as VOICED once its first sound went out — or, with no voice at all, once its words were shown
    // (2026-10-26 review, codex: counted at `say`, a sentence still waiting for its voice was saved as heard).
    if (!speak) { onVoiced?.(text, lang, help); return }
    try {
      // A voice made ahead that failed is asked for again in its turn — then, and only then, may the box say it, one line
      // at a time (review, codex + opus: ahead lines falling back together would load the box's CPUs at once).
      let v: VoiceStream
      if (ahead) {
        // Its turn: a line made ahead gets the same wait as one asked for now (speak.turnMs) — still silent, or failed, the
        // box says it (review, opus: a slow Soniox otherwise left a long hole before the 2nd and 3rd sentences).
        // ⛔ A VIETNAMESE LINE HAS NO BOX BEHIND IT (the box speaks English): its own wait (viTurnMs), and past it NO voice —
        // never the box, never a second wait on Soniox; a failed one is asked of Soniox once more (plan review round 2 and
        // commit review, codex + opus: a slow help line must not hold the English question back).
        const wait = lang === 'vi' ? speak.viTurnMs : speak.turnMs
        let late: ReturnType<typeof setTimeout> | undefined
        let got: VoiceStream | null = null
        let slow = false
        try {
          if (!(retry && speak.boxed?.())) got = await (retry && wait ? Promise.race([ahead, new Promise<null>((r) => { late = setTimeout(() => { slow = true; r(null) }, wait) })]) : ahead)
        } catch (e) {
          if (gone.aborted || !retry) throw e
        } finally {
          clearTimeout(late)
        }
        if (!got && slow && lang === 'vi') { stopAhead?.(); throw Object.assign(new Error('tts_slow'), { status: 504 }) }
        if (!got) { stopAhead?.(); got = await speak(text, gone, lang ? { box: true, lang } : { box: true }) }
        v = got
      } else {
        v = await speak(text, gone, lang ? { lang } : undefined)
      }
      // The breath before a sentence that follows another — its own pcm line, so the pause is never counted as the
      // sentence being heard.
      if (part > 0 && v.pauseMs && !gone.aborted) q.push({ kind: 'pcm', part, rate: v.rate, data: Buffer.alloc(Math.round((v.rate * v.pauseMs) / 1000) * 2).toString('base64') })
      let held: Uint8Array[] = []
      let size = 0
      let first = true
      const preroll = v.prerollMs ? Math.round((v.rate * v.prerollMs) / 1000) * 2 : 0
      const send = () => {
        if (first && !gone.aborted) onVoiced?.(text, lang, help)
        q.push({ kind: 'pcm', part, rate: v.rate, data: Buffer.concat(held).toString('base64') })
        held = []
        size = 0
        first = false
      }
      for await (const chunk of v.chunks) {
        if (gone.aborted) return
        held.push(chunk)
        size += chunk.length
        if (first ? size >= preroll : size >= PCM_LINE_BYTES) send()
      }
      if (gone.aborted) return
      if (size) send()
      // A voice that never sent a sound (stalled before its first frame, cut at once) is a failed voice, not a spoken one
      // (2026-10-26 review round 2, codex).
      if (first) throw Object.assign(new Error('tts_empty'), { status: 502 })
      q.push({ kind: 'part-end', part, last: false })
    } catch (e) {
      failed += 1
      // Only an English line of the reply can carry the drill's "say after me…" (commit review round 2, opus).
      if (!help && lang !== 'vi') replyFailed += 1
      logWarn('[classroom] reply TTS failed', { part, status: (e as { status?: number } | null)?.status ?? null, ...(lang ? { lang } : {}) })
      q.push({ kind: 'audio-failed', part })
      // Its words were on the screen: seen, if not heard.
      if (!gone.aborted) onVoiced?.(text, lang, help)
    }
  }
  /** The last part-end (unless close() sent it) and end — after every sentence's voice is done. */
  const end = () => {
    if (parts && !closed) q.push({ kind: 'part-end', part: parts - 1, last: true })
    q.push({ kind: 'end' })
  }
  return {
    say(text: string, lang?: 'vi', help?: true) {
      // ⛔ NOTHING IS VOICED AFTER THE REPLY CLOSED (2026-10-27 plan review, codex + opus).
      if (closed) { logWarn('[classroom] a sentence after the reply closed — not voiced'); return }
      const part = parts++
      waiting.push({ part, text, ...(lang ? { lang } : {}), ...(help ? { help } : {}) })
      kick()
      chain = chain.then(() => one(part, text, lang, help))
    },
    /** Nothing more will be said: once the queued sentences' voices are out, the reply's drill (when every voice was
     *  made) and its last part-end. Once only. */
    close(expect: string | null) {
      if (closed) return
      closed = true
      chain = chain.then(() => {
        if (gone.aborted || !parts) return
        if (expect && !replyFailed) { drilled = true; q.push({ kind: 'drill', expect }) }
        q.push({ kind: 'part-end', part: parts - 1, last: true })
      })
    },
    /** Every sentence's voice is done (made, failed or stopped). */
    async done() {
      await chain
    },
    end,
    async finish() {
      await chain
      end()
    },
    /** How many sentences' voices failed or were cut. */
    failed: () => failed,
    /** …of them, the reply's own ENGLISH lines (not the help's, not a Vietnamese one): one may have carried the drill's request. */
    replyFailed: () => replyFailed,
    /** The page was told the reply's drill (a `drill` line). */
    drilled: () => drilled,
  }
}

export type LineQueue<T> = { push: (item: T) => void; close: () => void; lines: () => AsyncGenerator<T, void, undefined> }

/** One writer, one reader. After close() nothing more is taken; what was queued is still read. (The voice concierge —
 *  src/lib/concierge/turn.ts — speaks through the same voiceOf over its own queue of lines.) */
export function lineQueue<T>(): LineQueue<T> {
  const items: T[] = []
  let closed = false
  let wake: (() => void) | null = null
  const nudge = () => { const w = wake; wake = null; w?.() }
  return {
    push(item) {
      if (closed) return
      items.push(item)
      nudge()
    },
    close() {
      closed = true
      nudge()
    },
    async *lines() {
      for (;;) {
        if (items.length) { yield items.shift() as T; continue }
        if (closed) return
        await new Promise<void>((resolve) => { wake = resolve })
      }
    },
  }
}
