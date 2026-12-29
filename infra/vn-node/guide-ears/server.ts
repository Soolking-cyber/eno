// The voice guide's own ears behind a WebSocket that speaks the part of Soniox's real-time protocol live-stt.ts uses.
// The page brings a key the site signed (src/lib/concierge/own-ears.ts): good once, for a minute, until its session's end.
import { admit } from './admit'
import { Ears, PACK, loadAll } from './ears'

const SECRET = (process.env.EARS_KEY ?? (await Bun.file(process.env.EARS_KEY_FILE ?? '/run/ears-key').text())).trim()
if (SECRET.length < 32) throw new Error('EARS_KEY is missing or short')
/** People heard at once: one, as the slowest language takes over half of real time and all are read on one thread. The site gives the
 *  next one Soniox. */
const MAX = Number(process.env.MAX_PEOPLE ?? 1)
/** One frame of the page is ~0.1 s; its backlog after a stall is never above this (~30 s). */
const FRAME_MAX = 1 << 20

type Seat = { until: number; ears: Ears | null; timer?: ReturnType<typeof setTimeout>; at: number }
let people = 0

loadAll()
const server = Bun.serve<Seat>({
  hostname: '0.0.0.0',
  port: Number(process.env.PORT ?? 8095),
  fetch(req, srv) {
    if (new URL(req.url).pathname === '/health') return Response.json({ free: MAX - people })
    const [name, key] = (req.headers.get('sec-websocket-protocol') ?? '').split(',').map((p) => p.trim())
    if (name !== 'soniox-api-key' || people >= MAX) return new Response(null, { status: people >= MAX ? 503 : 404 })
    const until = admit(SECRET, key)
    if (until === null) return new Response(null, { status: 403 })
    if (srv.upgrade(req, { data: { until, ears: null, at: Date.now() }, headers: { 'sec-websocket-protocol': 'soniox-api-key' } })) return
    return new Response(null, { status: 400 })
  },
  websocket: {
    maxPayloadLength: FRAME_MAX,
    idleTimeout: 30,
    open(ws) {
      people++
      ws.data.timer = setTimeout(() => ws.close(1000), Math.min(ws.data.until - Date.now(), 2 ** 31 - 1))
    },
    message(ws, data) {
      try {
        const seat = ws.data
        if (typeof data !== 'string') { seat.ears?.hear(new Int16Array(data.buffer.slice(data.byteOffset, data.byteOffset + (data.byteLength & ~1)))); return }
        if (!data) { ws.send('{"tokens":[],"finished":true}'); ws.close(1000); return }
        const m = JSON.parse(data) as { type?: string; language_hints?: unknown; max_endpoint_delay_ms?: unknown }
        if (m.type === 'keepalive') return
        if (m.type === 'finalize') { seat.ears?.end('<fin>'); return }
        if (seat.ears) return
        const hints = Array.isArray(m.language_hints) ? m.language_hints.filter((h): h is string => typeof h === 'string' && Object.hasOwn(PACK, h)).slice(0, 4) : []
        const wait = typeof m.max_endpoint_delay_ms === 'number' ? Math.max(500, Math.min(m.max_endpoint_delay_ms, 5000)) : 2000
        seat.ears = new Ears((o) => ws.send(JSON.stringify(o)), wait / 1000, hints)
      } catch (e) {
        console.error('failed', (e as Error)?.name) // the name alone: a message could quote what was sent
        ws.close(1011)
      }
    },
    close(ws, code) {
      people--
      clearTimeout(ws.data.timer)
      const e = ws.data.ears
      e?.close()
      console.log(`gone code=${code} open=${Math.round((Date.now() - ws.data.at) / 1000)}s heard=${Math.round((e?.heardMs ?? 0) / 1000)}s cpu=${Math.round((e?.busyMs ?? 0) / 1000)}s turns=${e?.turns ?? 0}`)
    },
  },
})
console.log(`ready on ${server.port}`)
