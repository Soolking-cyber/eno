// The voice guide's own ears behind a WebSocket that speaks the part of Soniox's real-time protocol live-stt.ts uses.
// The page brings a key the site signed (src/lib/concierge/own-ears.ts): good once, for a minute, until its session's end.
import type { ServerWebSocket } from 'bun'
import { admit, GUEST_MESSAGES, GUEST_MS, isGuest } from './admit'
import { PACK } from './packs'
import type { FromReader, ToReader } from './reader'

const SECRET = (process.env.EARS_KEY ?? (await Bun.file(process.env.EARS_KEY_FILE ?? '/run/ears-key').text())).trim()
if (SECRET.length < 32) throw new Error('EARS_KEY is missing or short')
/** People heard at once, each by a reader of their own (reader.ts, ~0.5 GB). The site gives the next one Soniox. */
const MAX = Number(process.env.MAX_PEOPLE ?? 2)
/** Audio may come faster than time passes only by a stalled phone's backlog: more is not a person speaking. */
const AHEAD_MS = 35_000
/** One frame of the page is ~0.1 s; its backlog after a stall is never above this (~30 s). */
const FRAME_MAX = 1 << 20
/** A reader that has not let go this long after its person left hangs: the server starts again. */
const LET_GO_MS = 60_000

type Reader = { tell: (m: ToReader) => void; seat: ServerWebSocket<Seat> | null; stuck?: ReturnType<typeof setTimeout> }
type Seat = { until: number; guest: boolean; reader: Reader; begun: boolean; sentMs: number; messages: number; finals: number; timer?: ReturnType<typeof setTimeout>; at: number; code: number; openMs: number }

/** Readers nobody holds. A reader comes back only when it has let go of the last person's audio (`gone`). */
const free: Reader[] = []
await Promise.all(Array.from({ length: MAX }, () => new Promise<void>((ready) => {
  const w = new Worker(new URL('./reader.ts', import.meta.url).href)
  const r: Reader = { tell: (m) => w.postMessage(m), seat: null }
  // A reader that is gone takes the server with it: Docker starts it again, and the page asks for Soniox meanwhile.
  w.onerror = (e) => { console.error('reader died', (e as ErrorEvent).message); process.exit(1) }
  w.addEventListener('close', () => process.exit(1))
  w.onmessage = ({ data: m }: MessageEvent<FromReader>) => {
    if (m === 'ready') { free.push(r); ready(); return }
    const ws = r.seat
    if ('gone' in m) {
      clearTimeout(r.stuck)
      const d = ws?.data
      console.log(`gone code=${d?.code} open=${Math.round((d?.openMs ?? 0) / 1000)}s heard=${m.gone.heard}s cpu=${m.gone.cpu}s turns=${m.gone.turns}`)
      r.seat = null
      free.push(r)
    } else if ('failed' in m) {
      console.error('failed', m.failed)
      ws?.close(1011)
    } else if (ws?.readyState === 1) ws.send(m.say)
  }
})))

const server = Bun.serve<Seat>({
  hostname: '0.0.0.0',
  port: Number(process.env.PORT ?? 8095),
  fetch(req, srv) {
    if (new URL(req.url).pathname === '/health') return Response.json({ free: free.length, guests: Math.max(0, free.length - 1) })
    const [name, key] = (req.headers.get('sec-websocket-protocol') ?? '').split(',').map((p) => p.trim())
    if (name !== 'soniox-api-key') return new Response(null, { status: 404 })
    // ⛔ Members come first: a guest never takes the last place.
    const guest = isGuest(key)
    if (free.length < (guest ? 2 : 1)) return new Response(null, { status: 503 })
    const signed = admit(SECRET, key)
    if (signed === null) return new Response(null, { status: 403 })
    const until = guest ? Math.min(signed, Date.now() + GUEST_MS) : signed
    const reader = free.pop()!
    if (srv.upgrade(req, { data: { until, guest, reader, begun: false, sentMs: 0, messages: 0, finals: 0, at: Date.now(), code: 0, openMs: 0 }, headers: { 'sec-websocket-protocol': 'soniox-api-key' } })) return
    free.push(reader)
    return new Response(null, { status: 400 })
  },
  websocket: {
    maxPayloadLength: FRAME_MAX,
    idleTimeout: 30,
    open(ws) {
      ws.data.reader.seat = ws
      ws.data.timer = setTimeout(() => ws.close(1000), Math.min(ws.data.until - Date.now(), 2 ** 31 - 1))
    },
    message(ws, data) {
      const seat = ws.data
      // What follows a close is still delivered: it must do nothing.
      if (seat.guest && ++seat.messages > GUEST_MESSAGES) { if (seat.messages === GUEST_MESSAGES + 1) ws.close(1008); return }
      if (typeof data !== 'string') {
        seat.sentMs += data.byteLength / 32
        if (seat.sentMs > (seat.guest ? GUEST_MS : Date.now() - seat.at + AHEAD_MS)) { ws.close(1008); return }
        if (seat.begun) seat.reader.tell({ pcm: new Int16Array(data.buffer.slice(data.byteOffset, data.byteOffset + (data.byteLength & ~1)) as ArrayBuffer) })
        return
      }
      if (!data) { ws.send('{"tokens":[],"finished":true}'); ws.close(1000); return }
      let m: { type?: string; language_hints?: unknown; max_endpoint_delay_ms?: unknown } | null
      try { m = JSON.parse(data) } catch { ws.close(1008); return }
      if (!m || m.type === 'keepalive') return
      if (m.type === 'finalize') { if (seat.begun && (!seat.guest || !seat.finals++)) seat.reader.tell('fin'); return }
      if (seat.begun) return
      seat.begun = true
      const hints = Array.isArray(m.language_hints) ? m.language_hints.filter((h): h is string => typeof h === 'string' && Object.hasOwn(PACK, h)).slice(0, 4) : []
      const wait = typeof m.max_endpoint_delay_ms === 'number' ? Math.max(500, Math.min(m.max_endpoint_delay_ms, 5000)) : 2000
      seat.reader.tell({ hints, wait: wait / 1000 })
    },
    close(ws, code) {
      const seat = ws.data
      clearTimeout(seat.timer)
      seat.code = code
      seat.openMs = Date.now() - seat.at
      seat.reader.stuck = setTimeout(() => { console.error('reader stuck'); process.exit(1) }, LET_GO_MS)
      seat.reader.tell('close')
    },
  },
})
console.log(`ready on ${server.port}`)
