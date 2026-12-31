import { isHesitation, openLiveStt, type LiveStt } from '@/components/classroom/session/live-stt'
import { isNativeAppClient, isNativeVoiceClient } from '@/lib/app-review-gates'
import { AUDIO_CONSTRAINTS } from '@/lib/calls/client/media'
import { streamTo16k } from '@/lib/classroom/wav'

/**
 * ONE ANSWER BY VOICE, for a visitor without an account (owner, 2026-12-31: mascot-search.tsx "Say it"). The microphone opens on that
 * press, or by itself after the bird's next question in a spoken conversation (mascot-search.tsx says when), streams to eno's OWN ears and closes at the first pause, after ONE_ANSWER_MS, or when the person stops it.
 * ⛔ Never Soniox: the key comes from POST /api/concierge/guest-ears, which knows no other listener (own-ears.ts guestEars).
 * The words are the caller's; nothing here keeps or logs them.
 */
export const ONE_ANSWER_MS = 10_000
/** The ears' last words may still be on their way. */
const LAST_WORDS_MS = 2_500
/** The ears take this long at most to be there; the sound waits in memory meanwhile. */
const CONNECT_MS = 5_000

export type NotHeard = 'denied' | 'unsupported' | 'busy' | 'unheard'
export type Heard = { words: string } | { why: NotHeard }

/** An app build with no microphone permission of its own (app-review-gates.ts) never asks for one. */
const canHear = () => typeof AudioWorkletNode === 'function' && typeof WebSocket === 'function' && !!navigator.mediaDevices?.getUserMedia
  && !(isNativeAppClient() && !isNativeVoiceClient())

/** ⚠️ Call it straight from the tap: iOS starts an AudioContext only there. `heard` is null when it was cancelled. */
export function hearOnce(lang: string, on: { listening: () => void; words: (soFar: string) => void }): { heard: Promise<Heard | null>; stop: () => void; cancel: () => void } {
  let settle: (h: Heard | null) => void = () => {}
  const heard = new Promise<Heard | null>((resolve) => { settle = resolve })
  let over = false
  let soFar = ''
  let ctx: AudioContext | undefined
  let stream: MediaStream | undefined
  let live: LiveStt | undefined
  let stopped = false
  const timers: ReturnType<typeof setTimeout>[] = []
  const after = (ms: number, f: () => void) => { timers.push(setTimeout(f, ms)) }
  const hidden = () => { if (document.hidden) end(null) }

  function end(h: Heard | null) {
    if (over) return
    over = true
    timers.forEach(clearTimeout)
    document.removeEventListener('visibilitychange', hidden)
    stream?.getTracks().forEach((t) => t.stop())
    if (ctx && ctx.state !== 'closed') void ctx.close()
    live?.close()
    settle(h)
  }
  const withWhatIsHeard = () => end(soFar.trim() ? { words: soFar.trim() } : { why: 'unheard' })
  /** No more sound; the words on their way are waited for. */
  const finish = () => { live!.finalize(); after(LAST_WORDS_MS, withWhatIsHeard) }
  const lastWords = () => {
    if (over || stopped) return
    stopped = true
    stream?.getTracks().forEach((t) => t.stop())
    if (live) finish() // else once the ears are there (CONNECT_MS): what was said is kept for them
  }

  if (!canHear()) { end({ why: 'unsupported' }); return { heard, stop: () => {}, cancel: () => {} } }
  document.addEventListener('visibilitychange', hidden)
  void (async () => {
    try {
      ctx = new AudioContext()
      void ctx.resume()
      try { stream = await navigator.mediaDevices.getUserMedia({ audio: AUDIO_CONSTRAINTS, video: false }) } catch (e) {
        end({ why: ['NotAllowedError', 'SecurityError'].includes((e as Error)?.name) ? 'denied' : 'unsupported' })
        return
      }
      // Closed while the browser was asking: the microphone it has just given goes back.
      if (over) { stream.getTracks().forEach((t) => t.stop()); return }
      void ctx.resume() // opened by itself, not in a tap: iOS lets it run once the page has the microphone
      // From here, not from the first sound: a page part that never loads must not leave the microphone open.
      after(ONE_ANSWER_MS, () => (live ? lastWords() : end({ why: 'busy' })))
      await ctx.audioWorklet.addModule('/classroom/recorder-worklet.js?v=2')
      if (over) return
      const node = new AudioWorkletNode(ctx, 'classroom-recorder', { numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1] })
      const to16k = streamTo16k(ctx.sampleRate)
      /** ~0.1 s at a time; kept until the ears are there. */
      let part: Float32Array[] = []
      let size = 0
      const waiting: Int16Array<ArrayBuffer>[] = []
      node.port.onmessage = (e: MessageEvent<unknown>) => {
        if (over || !(e.data instanceof Float32Array)) return
        part.push(e.data)
        size += e.data.length
        if (size < ctx!.sampleRate / 10) return
        const joined = new Float32Array(size)
        let i = 0
        for (const p of part) { joined.set(p, i); i += p.length }
        part = []
        size = 0
        const pcm = to16k(joined) as Int16Array<ArrayBuffer>
        if (live) live.push(pcm)
        else waiting.push(pcm)
      }
      ctx.createMediaStreamSource(stream).connect(node)
      node.connect(ctx.destination) // WebKit runs only a node that reaches the speakers; the worklet writes silence
      node.port.postMessage({ type: 'vad-off' })
      node.port.postMessage('start')
      for (const t of stream.getAudioTracks()) t.addEventListener('ended', withWhatIsHeard)
      on.listening()
      after(CONNECT_MS, () => { if (!live) end({ why: 'busy' }) })

      const opened = await openLiveStt({
        grant: (signal) => fetch('/api/concierge/guest-ears', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ lang }), signal }),
        check: async () => new Response(null, { status: 204 }), // over long before its first minute
      }, {
        utterance: (text) => { if (text && isHesitation(text)) return; if (text) soFar = text; withWhatIsHeard() },
        failed: () => end(soFar.trim() ? { words: soFar.trim() } : { why: 'busy' }),
        words: (text) => { if (over) return; soFar = text; on.words(text.trim()) },
      })
      if (over) { if (opened && opened !== 'refused') opened.close(); return }
      if (!opened || opened === 'refused') { end({ why: 'busy' }); return }
      live = opened
      live.begin()
      for (const pcm of waiting) live.push(pcm)
      if (stopped) finish()
    } catch {
      end({ why: 'unsupported' })
    }
  })()
  return { heard, stop: lastWords, cancel: () => end(null) }
}
