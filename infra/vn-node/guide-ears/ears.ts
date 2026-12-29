// The voice guide's own ears: one person's speech in, Soniox-shaped messages out (what src/components/classroom/session/live-stt.ts
// reads), heard by TinyASR. Audio lives in memory until its turn ends. Nothing is written, no word is logged.
import { dlopen, FFIType as T, ptr, CString } from 'bun:ffi'
const MODELS = process.env.MODELS!
const lib = dlopen(process.env.LIB!, {
  tinyasr_load_file: { args: [T.ptr, T.ptr, T.ptr, T.u64], returns: T.ptr },
  tinyasr_set_threads: { args: [T.ptr, T.u32], returns: T.void },
  tinyasr_session_new: { args: [T.ptr, T.ptr, T.ptr, T.u32, T.i32, T.ptr, T.u64], returns: T.ptr },
  tinyasr_session_push: { args: [T.ptr, T.ptr, T.u64], returns: T.ptr },
  tinyasr_session_finish: { args: [T.ptr], returns: T.ptr },
  tinyasr_session_free: { args: [T.ptr], returns: T.void },
  tinylid_load: { args: [T.ptr, T.u64], returns: T.ptr },
  tinylid_set_vad: { args: [T.ptr, T.ptr, T.u64], returns: T.i32 },
  tinylid_set_threads: { args: [T.ptr, T.u32], returns: T.void },
  tinylid_speech: { args: [T.ptr, T.ptr, T.u64, T.ptr], returns: T.i64 },
  tinylid_detect: { args: [T.ptr, T.ptr, T.u64, T.ptr, T.ptr, T.u64, T.ptr], returns: T.i32 },
}).symbols
/** A C string. Kept for good (they are few: paths, codes, hint lists), so none is collected while the library reads it. */
const strings = new Map<string, Buffer>()
const c = (s: string) => { let b = strings.get(s); if (!b) strings.set(s, (b = Buffer.from(s + '\0'))); return b }
const err = Buffer.alloc(512)
/** The guide's ten languages (src/lib/concierge/i18n SPOKEN_LANGUAGES) -> the package that hears each, and its own code there. */
export const PACK: Record<string, [file: string, code: string]> = {
  en: ['en-ru-uk', 'en'], ru: ['en-ru-uk', 'ru'], vi: ['vi', 'vi'], zh: ['zh', 'zh-Hans'], ko: ['ko', 'ko'],
  ja: ['ja', 'ja'], ms: ['id-ms', 'ms'], th: ['th-lo', 'th'], fr: ['fr-de', 'fr'], hi: ['hi-mr-ur', 'hi-Deva'],
}
const THREADS = Number(process.env.THREADS ?? 3)
const packs = new Map<string, any>()
function pack(lang: string) {
  const file = PACK[lang]![0]
  let m = packs.get(file)
  if (!m) {
    m = lib.tinyasr_load_file(ptr(c(`${MODELS}/${file}.tzf`)), ptr(c(`${MODELS}/silero_vad.onnx`)), ptr(err), 512)
    if (!m) throw new Error(`${file}: ${err.toString().split('\0')[0]}`)
    lib.tinyasr_set_threads(m, THREADS); packs.set(file, m)
  }
  return m
}
export const loadAll = () => { for (const l of Object.keys(PACK)) pack(l) }
const lidFile = new Uint8Array(await Bun.file(`${MODELS}/tinylid.bin`).arrayBuffer()), vadFile = new Uint8Array(await Bun.file(`${MODELS}/silero_vad.onnx`).arrayBuffer())
const lid = lib.tinylid_load(ptr(lidFile), lidFile.length)
if (!lid || lib.tinylid_set_vad(lid, ptr(vadFile), vadFile.length) !== 0) throw new Error('tinylid')
lib.tinylid_set_threads(lid, THREADS)
function detect(x: Float32Array, among: string[]): { lang: string; p: number } | null {
  const out = Buffer.alloc(32), p = new Float32Array(1)
  return lib.tinylid_detect(lid, ptr(x), x.length, ptr(c(among.join(','))), ptr(out), 32, ptr(p)) === 1 ? { lang: out.toString().split('\0')[0]!, p: p[0]! } : null
}
/** Seconds of speech after which its language is asked; how sure a change of language must be. */
const ASK_AT = [1.2, 2.2, 4], SURE = 0.8

// ⛔ No list of place names: TinyASR can lean on one, but at a weight that mattered it made words up (2026-12-29).
type Word = { text: string; start: number; end: number; join?: boolean }
type Ev = { type: string; words?: Word[]; open?: Word[]; tail?: Word[]; at?: number; p?: number }

/** After the speaker is judged finished, this much more quiet before the turn ends (a thinking pause is not an ending). */
const HOLD_S = 0.5
/** …and when it cannot tell, this much quiet ends the turn. */
const UNSURE_S = 1
/** 1: the words shown while speaking are read the cheap way; the ones at a pause the full way. */
const LOW = 1
/** One turn is 45 s at most in the guide: audio past this ends it here, so a stuck client cannot fill the memory. */
const TURN_MAX_S = 60
const STEP = 1920
/** Quiet after a sound that gave no words, before it is forgotten. */
const NOISE_S = 2
const scratch = new Float32Array(16000)
/** Is anyone speaking in the last half second? (Silero VAD) */
const voiced = (x: Float32Array) => Number(lib.tinylid_speech(lid, ptr(x), x.length, ptr(scratch))) > 0

export class Ears {
  private s: any = null; private base = 0; private n = 0
  private done: Word[] = []; private live: Word[] = []; private eou: number | null = null
  /** For the log: time spent reading, audio heard, turns ended. */
  busyMs = 0; heardMs = 0; turns = 0
  private heard: Float32Array[] = []; private asked = 0; private lastVoice = 0; private firstVoice: number | null = null; private recent = new Float32Array(8000)
  /** `hints`: the app's language first, then what else may be spoken. The last language heard is where the next turn starts. */
  lang: string
  constructor(private send: (o: object) => void, private maxDelayS = 2, private hints: string[] = ['en']) {
    this.hints = hints.filter((h) => PACK[h]); if (!this.hints.length) this.hints = ['en']
    this.lang = this.hints[0]!; this.open()
  }
  private session() {
    if (this.s) lib.tinyasr_session_free(this.s)
    this.s = lib.tinyasr_session_new(pack(this.lang), ptr(c(PACK[this.lang]![1])), null, 0, LOW, ptr(err), 512)
    if (!this.s) throw new Error(err.toString().split('\0')[0])
    this.done = []; this.live = []; this.eou = null
  }
  private open() { this.session(); this.n = 0; this.heard = []; this.asked = 0; this.lastVoice = 0; this.firstVoice = null; this.recent.fill(0) }
  private audio() { const x = new Float32Array(this.n); let i = 0; for (const h of this.heard) { x.set(h, i); i += h.length } return x }
  /** Ask which language this is; a sure other one starts the utterance again in its own package. */
  private settle(sure: number) {
    if (this.hints.length < 2) return
    const x = this.audio(), got = detect(x, this.hints)
    if (!got || got.lang === this.lang || got.p < sure || !PACK[got.lang]) return
    this.lang = got.lang; this.session(); this.take(lib.tinyasr_session_push(this.s, ptr(x), x.length))
  }
  private take(p: any) {
    if (!p) return
    for (const e of JSON.parse(new CString(p).toString()) as Ev[]) {
      if (e.type === 'commit') { this.done.push(...e.words!); this.live = [] }
      else if (e.type === 'partial') this.live = [...e.open!, ...e.tail!]
      else if (e.type === 'eou') this.eou = e.p! > 0.5 ? e.at! : null
    }
  }
  private tokens(words: Word[], final: boolean) {
    return words.map((w) => ({ text: w.join || /^\s/.test(w.text) ? w.text : ` ${w.text}`, is_final: final, start_ms: this.base + Math.round(Math.max(w.start, w.end - 0.3) * 1000), end_ms: this.base + Math.round(w.end * 1000) }))
  }
  /** ⛔ Words the model makes up in silence ("はい。", "Terima kasih.") start after the last voice: never sent. */
  private words() { return this.firstVoice === null ? [] : [...this.done, ...this.live].filter((w) => w.start < this.lastVoice + 0.1) }
  /** Audio of any length, read in the page's own steps: a backlog that comes as one frame would hide its speech from the voice check. */
  hear(pcm: Int16Array) { for (let k = 0; k < pcm.length; k += STEP) this.push(pcm.subarray(k, k + STEP)) }
  private push(pcm: Int16Array) {
    const f = new Float32Array(pcm.length); for (let i = 0; i < f.length; i++) f[i] = pcm[i]! / 32768
    const t = performance.now(); this.take(lib.tinyasr_session_push(this.s, ptr(f), f.length)); this.busyMs += performance.now() - t
    this.n += f.length; this.heardMs += f.length / 16; this.heard.push(f)
    const now = this.n / 16000
    if (f.length >= 8000) this.recent.set(f.subarray(f.length - 8000)); else { this.recent.copyWithin(0, f.length); this.recent.set(f, 8000 - f.length) }
    if (voiced(this.recent)) { this.lastVoice = now; this.firstVoice ??= now - 0.3 }
    // By the speech, never by the silence before it: a person may think first.
    const spoken = this.firstVoice === null ? 0 : now - this.firstVoice
    if (this.asked < ASK_AT.length && spoken >= ASK_AT[this.asked]!) { this.asked++; this.settle(SURE) }
    if ((this.firstVoice === null ? now : spoken) >= TURN_MAX_S) return this.end('<end>')
    const all = this.words(), quiet = now - this.lastVoice
    // A cough, a door: a sound with no words starts nothing. The page ignores an empty end; the next words get a turn of their own.
    if (!all.length && this.firstVoice !== null && quiet >= NOISE_S) return this.end('<end>')
    if (this.eou !== null && this.lastVoice > this.eou + 0.5) this.eou = null // spoke on
    if (all.length && ((this.eou !== null && quiet >= HOLD_S) || quiet >= Math.min(UNSURE_S, this.maxDelayS))) return this.end('<end>')
    this.send({ tokens: this.tokens(all, false) })
  }
  end(mark: '<end>' | '<fin>') {
    const t = performance.now(), was = this.lang
    if (this.firstVoice !== null) this.settle(!this.words().length || this.lastVoice - this.firstVoice > 1.5 ? 0.5 : SURE)
    // At a pause the library has just read the whole sentence with full context: reading it again cost 0.5-1 s for the same words.
    if (mark === '<fin>' || !this.words().length || this.lang !== was) this.take(lib.tinyasr_session_finish(this.s)); this.busyMs += performance.now() - t
    this.send({ tokens: [...this.tokens(this.words(), true), { text: mark, is_final: true }] })
    this.turns++; this.base += Math.round(this.n / 16); this.open()
  }
  close() { if (this.s) lib.tinyasr_session_free(this.s); this.s = null }
}
