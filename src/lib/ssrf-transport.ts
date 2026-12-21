import 'server-only'
import http from 'node:http'
import https from 'node:https'
import net from 'node:net'
import { PassThrough, Readable, Transform, pipeline } from 'node:stream'
import zlib from 'node:zlib'

/**
 * ONE HOP of safeFetch (src/lib/ssrf.ts): a single HTTP/1.1 request on node:http/https whose socket resolves its name through
 * the lookup it is given, answered as a WHATWG Response. No redirect is followed here; safeFetch owns the redirect rules.
 *
 * ⛔ WHY NOT fetch (2026-12-21, for the move to the Bun runtime): this used undici's `fetch` with an `Agent({ connect: { lookup } })`.
 * Bun's fetch ignores an undici dispatcher, so on Bun the connect-time address check silently did nothing. Bun 1.5 and Node both
 * call a `lookup` given to node:http/https (measured: once per request on each), so this transport keeps the check on both.
 *
 * What fetch did that node:http does not, kept here on purpose (Opus design review, 2026-12-21, measured on Node 25 and Bun 1.5):
 * · `res.url` is the URL that answered (ads/creative-review.ts binds a removal to the final host).
 * · the caller cannot steer the connection: `host` and the hop-by-hop headers are dropped (with node:http a `host` header made TLS
 *   check THAT name instead of the URL's), and `servername` is the URL's own host.
 * · the default request headers sites already saw (undici's: accept, accept-language, user-agent, sec-fetch-mode, accept-encoding).
 * · a body is sent with Content-Length, never chunked (signed webhooks).
 * · gzip / deflate (wrapped or raw) / br bodies are decoded as undici decodes them; an unknown coding passes through untouched.
 * · no socket outlives its request (`agent: false`): nothing idles open on an address someone else chose. `agent: false` also
 *   ignores HTTP(S)_PROXY / NODE_USE_ENV_PROXY: measured on Node 25 and Bun 1.5, the request went direct, through the lookup.
 * · cancelling the body closes the socket at once (stream.pipeline), and the timeout covers the body as well as the headers.
 */

/** The headers a caller may not set: they would steer the connection rather than describe the request. */
const CONNECTION_HEADERS = new Set([
  'host', 'connection', 'keep-alive', 'transfer-encoding', 'te', 'trailer', 'upgrade', 'content-length',
  'proxy-authorization', 'proxy-authenticate', 'proxy-connection',
])

/** What undici's fetch sent when the caller set none — what every site this reads has seen from us so far. */
const DEFAULT_HEADERS: Record<string, string> = {
  accept: '*/*',
  'accept-language': '*',
  'sec-fetch-mode': 'cors',
  'user-agent': 'undici',
  'accept-encoding': 'gzip, deflate, br',
}

export type HopInit = {
  method: string
  headers: Record<string, string>
  body?: string
  signal: AbortSignal
  lookup: net.LookupFunction
  /** TESTS ONLY: a private CA, so ssrf-transport.test.ts can check certificate handling against a local TLS server. safeFetch never
   *  sets it, so production trusts the default roots and nothing else. */
  ca?: string
}

/** Raw or zlib-wrapped deflate, told apart by the first byte as undici does (a zlib header's low nibble is 8, CM=deflate). */
function inflateEither(): Transform {
  let inner: zlib.Inflate | zlib.InflateRaw | null = null
  const opts = { flush: zlib.constants.Z_SYNC_FLUSH, finishFlush: zlib.constants.Z_SYNC_FLUSH }
  return new Transform({
    transform(chunk: Buffer, _enc, done) {
      if (!inner) {
        inner = (chunk[0] & 0x0f) === 0x08 ? zlib.createInflate(opts) : zlib.createInflateRaw(opts)
        inner.on('data', (d: Buffer) => this.push(d))
        inner.on('error', (e) => this.destroy(e))
      }
      inner.write(chunk, done)
    },
    flush(done) {
      if (!inner) return done()
      inner.once('end', () => done())
      inner.end()
    },
  })
}

/** The decoders for a Content-Encoding header, in the order to apply them; [] for none or for a coding we do not know. */
export function decodersFor(contentEncoding: string | undefined): Transform[] | null {
  if (!contentEncoding) return []
  const codings = contentEncoding.toLowerCase().split(',').map((c) => c.trim()).filter(Boolean)
  if (codings.length > 5) return null // undici refuses more than five, as a decompression-bomb guard
  const out: Transform[] = []
  for (const coding of codings.reverse()) {
    if (coding === 'gzip' || coding === 'x-gzip') {
      out.push(zlib.createGunzip({ flush: zlib.constants.Z_SYNC_FLUSH, finishFlush: zlib.constants.Z_SYNC_FLUSH }))
    } else if (coding === 'deflate') {
      out.push(inflateEither())
    } else if (coding === 'br') {
      out.push(zlib.createBrotliDecompress({
        flush: zlib.constants.BROTLI_OPERATION_FLUSH,
        finishFlush: zlib.constants.BROTLI_OPERATION_FLUSH,
      }))
    } else {
      return [] // an unknown coding: the body goes to the caller untouched, as undici hands it over
    }
  }
  return out
}

const NO_BODY_STATUS = new Set([101, 204, 205, 304])

export function hop(url: string, init: HopInit): Promise<Response> {
  const u = new URL(url)
  const headers: Record<string, string> = { ...DEFAULT_HEADERS }
  for (const [k, v] of Object.entries(init.headers)) {
    const key = k.toLowerCase()
    if (!CONNECTION_HEADERS.has(key)) headers[key] = v
  }
  const body = init.body === undefined ? undefined : Buffer.from(init.body)
  if (body) headers['content-length'] = String(body.byteLength)

  return new Promise<Response>((resolve, reject) => {
    const lib = u.protocol === 'https:' ? https : http
    const req = lib.request(u, {
      method: init.method,
      headers,
      agent: false,
      lookup: init.lookup,
      signal: init.signal,
      // SNI and the certificate check name the URL's own host (an IP-literal host sends no SNI, as TLS requires).
      ...(u.protocol === 'https:' && !net.isIP(u.hostname.replace(/^\[|\]$/g, '')) ? { servername: u.hostname } : {}),
      ...(init.ca ? { ca: init.ca } : {}),
    })
    req.on('error', reject)
    req.on('response', (res) => {
      // Headers and Response validate names, values and the reason phrase more strictly than the HTTP parser does, and a
      // throw in this handler would escape the promise (an uncaught exception, and a hop that never settles).
      try { answer(res) } catch (e) { res.destroy(); reject(e) }
    })
    const answer = (res: http.IncomingMessage) => {
      const status = res.statusCode ?? 0
      if (status < 200 || status > 599) {
        res.destroy()
        reject(new Error(`ssrf:bad_status ${status}`))
        return
      }
      const out = new Headers()
      const raw = res.rawHeaders
      for (let i = 0; i + 1 < raw.length; i += 2) out.append(raw[i], raw[i + 1])

      let stream: Readable | null = null
      if (init.method !== 'HEAD' && !NO_BODY_STATUS.has(status)) {
        const decoders = decodersFor(res.headers['content-encoding'])
        if (decoders === null) {
          res.destroy()
          reject(new Error('ssrf:too_many_codings'))
          return
        }
        // pipeline, not pipe: a caller that cancels the body (read-capped.ts) must close the socket NOW, not at the timeout.
        stream = decoders.length ? new PassThrough() : res
        if (decoders.length) {
          pipeline([res, ...decoders, stream as PassThrough], (e) => { if (e) res.destroy(e) })
        }
      } else {
        res.resume()
      }
      const response = new Response(stream ? (Readable.toWeb(stream) as ReadableStream<Uint8Array>) : null, {
        status,
        statusText: res.statusMessage,
        headers: out,
      })
      Object.defineProperty(response, 'url', { value: u.toString() })
      resolve(response)
    }
    req.end(body)
  })
}
