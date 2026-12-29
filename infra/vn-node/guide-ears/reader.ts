// One person's reader on a thread of its own, with its own packages: two people talking at once do not wait for each other.
import { Ears, loadAll } from './ears'

declare const self: Worker
export type ToReader = { hints: string[]; wait: number } | { pcm: Int16Array } | 'fin' | 'close'
export type FromReader = 'ready' | { say: string } | { failed: string } | { gone: { heard: number; cpu: number; turns: number } }
const tell = (m: FromReader) => self.postMessage(m)

let ears: Ears | null = null
loadAll()
self.onmessage = ({ data: m }: MessageEvent<ToReader>) => {
  if (m === 'close') {
    const e = ears
    ears = null
    try { e?.close() } catch { /* its place is given back all the same */ }
    tell({ gone: { heard: Math.round((e?.heardMs ?? 0) / 1000), cpu: Math.round((e?.busyMs ?? 0) / 1000), turns: e?.turns ?? 0 } })
    return
  }
  try {
    if (m === 'fin') ears?.end('<fin>')
    else if ('pcm' in m) ears?.hear(m.pcm)
    else ears ??= new Ears((o) => tell({ say: JSON.stringify(o) }), m.wait, m.hints)
  } catch (e) {
    try { ears?.close() } catch { /* told below */ }
    ears = null
    tell({ failed: (e as Error)?.name ?? 'unknown' }) // the name alone: a message could quote what was sent
  }
}
tell('ready')
