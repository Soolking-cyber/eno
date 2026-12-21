import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import http from 'node:http'
import https from 'node:https'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type net from 'node:net'
import zlib from 'node:zlib'
import { hop } from '@/lib/ssrf-transport'

/**
 * THE WIRE OF ONE safeFetch HOP (ssrf-transport.ts), against a real local server. The address check itself is ssrf.test.ts's;
 * here the question is what the transport does with the lookup it is given and with what comes back. Each case is one the
 * 2026-12-21 design review measured as a difference between undici's fetch and node:http.
 */

type Seen = { method?: string; url?: string; headers: http.IncomingHttpHeaders; body: string; addr?: string }
let seen: Seen
let closed: Promise<void>
let port = 0
let route: (req: http.IncomingMessage, res: http.ServerResponse) => void = (_q, r) => r.end('ok')
const server = http.createServer((req, res) => {
  let body = ''
  req.on('data', (d) => { body += d })
  req.on('end', () => {
    seen = { method: req.method, url: req.url, headers: req.headers, body, addr: req.socket.localAddress }
    route(req, res)
  })
  closed = new Promise((ok) => req.socket.once('close', () => ok()))
})

beforeAll(async () => { await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok)); port = (server.address() as net.AddressInfo).port })
afterAll(() => new Promise<void>((ok) => server.close(() => ok())))

/** A lookup that answers 127.0.0.1 for any name and counts its calls: the request must go where IT says, and nowhere else. */
function localLookup() {
  const calls: string[] = []
  const fn: net.LookupFunction = (host, opts, cb) => {
    calls.push(host)
    if ((opts as { all?: boolean }).all) (cb as unknown as (e: null, a: { address: string; family: number }[]) => void)(null, [{ address: '127.0.0.1', family: 4 }])
    else cb(null, '127.0.0.1', 4)
  }
  return { fn, calls }
}
const go = (path: string, init: Partial<Parameters<typeof hop>[1]> = {}) => {
  const l = localLookup()
  const p = hop(`http://probe.invalid:${port}${path}`, { method: 'GET', headers: {}, signal: AbortSignal.timeout(3000), lookup: l.fn, ...init })
  return { p, calls: l.calls }
}

describe('the socket goes where the lookup says', () => {
  it('a name that resolves nowhere lands on the address the lookup returned, asked once', async () => {
    route = (_q, r) => r.end('here')
    const { p, calls } = go('/x')
    const res = await p
    expect(await res.text()).toBe('here')
    expect(calls).toEqual(['probe.invalid'])
    expect(seen.addr).toBe('127.0.0.1')
  })

  it('a lookup that refuses fails the request with ITS error (ssrf:private_ip reaches safeFetch as is)', async () => {
    const refuse: net.LookupFunction = (_h, _o, cb) => cb(Object.assign(new Error('ssrf:private_ip'), { code: 'ESSRF' }), '')
    await expect(hop(`http://probe.invalid:${port}/`, { method: 'GET', headers: {}, signal: AbortSignal.timeout(3000), lookup: refuse }))
      .rejects.toThrow('ssrf:private_ip')
  })
})

describe('the caller cannot steer the connection', () => {
  it('⛔ a caller Host header is not sent: the server sees the URL\'s own host', async () => {
    route = (_q, r) => r.end('ok')
    await (await go('/', { headers: { Host: 'dns.google', Connection: 'upgrade', 'Transfer-Encoding': 'chunked', 'Proxy-Authorization': 'x' } }).p).text()
    expect(seen.headers.host).toBe(`probe.invalid:${port}`)
    expect(seen.headers['proxy-authorization']).toBeUndefined()
    expect(seen.headers['transfer-encoding']).toBeUndefined()
  })
})

describe('what fetch sent, still sent', () => {
  it('undici\'s default headers when the caller set none, and the caller\'s own when it did', async () => {
    await (await go('/').p).text()
    expect(seen.headers).toMatchObject({ accept: '*/*', 'accept-language': '*', 'user-agent': 'undici', 'accept-encoding': 'gzip, deflate, br' })
    await (await go('/', { headers: { 'User-Agent': 'eno-test/1', Accept: 'image/*' } }).p).text()
    expect(seen.headers).toMatchObject({ 'user-agent': 'eno-test/1', accept: 'image/*' })
  })

  it('⛔ a body goes with Content-Length, never chunked (a signed webhook is byte-exact)', async () => {
    await (await go('/hook', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"a":"ü"}' }).p).text()
    expect(seen).toMatchObject({ method: 'POST', body: '{"a":"ü"}' })
    expect(seen.headers['content-length']).toBe(String(Buffer.byteLength('{"a":"ü"}')))
    expect(seen.headers['transfer-encoding']).toBeUndefined()
  })

  it('res.url is the URL that answered (creative-review binds a removal to the final host)', async () => {
    const res = await go('/final?q=1').p
    await res.text()
    expect(res.url).toBe(`http://probe.invalid:${port}/final?q=1`)
  })

  it('every value of a repeated header survives (set-cookie)', async () => {
    route = (_q, r) => { r.setHeader('set-cookie', ['a=1', 'b=2']); r.end('ok') }
    const res = await go('/').p
    await res.text()
    expect(res.headers.getSetCookie()).toEqual(['a=1', 'b=2'])
  })
})

describe('bodies decoded as fetch decodes them', () => {
  const TEXT = 'hello '.repeat(500)
  it.each([
    ['gzip', zlib.gzipSync(TEXT)],
    ['br', zlib.brotliCompressSync(TEXT)],
    ['deflate', zlib.deflateSync(TEXT)],
    ['deflate', zlib.deflateRawSync(TEXT)], // raw deflate, as some servers send it
    ['gzip, br', zlib.brotliCompressSync(zlib.gzipSync(TEXT))], // applied in order, so undone in reverse
  ])('%s', async (coding, bytes) => {
    route = (_q, r) => { r.setHeader('content-encoding', coding); r.end(bytes) }
    expect(await (await go('/').p).text()).toBe(TEXT)
  })

  it('an unknown coding passes through untouched', async () => {
    route = (_q, r) => { r.setHeader('content-encoding', 'zz-made-up'); r.end('raw bytes') }
    expect(await (await go('/').p).text()).toBe('raw bytes')
  })

  it('more than five codings are refused (a decompression-bomb guard, as undici)', async () => {
    route = (_q, r) => { r.setHeader('content-encoding', 'gzip,gzip,gzip,gzip,gzip,gzip'); r.end('x') }
    await expect(go('/').p).rejects.toThrow('ssrf:too_many_codings')
  })
})

describe('edges', () => {
  it.each([204, 304])('%s has no body', async (status) => {
    route = (_q, r) => { r.statusCode = status; r.end() }
    const res = await go('/').p
    expect(res.status).toBe(status)
    expect(res.body).toBeNull()
  })

  it('a status a Response cannot carry is an error, not a crash', async () => {
    route = (_q, r) => { r.statusCode = 999; r.end('x') }
    await expect(go('/').p).rejects.toThrow('ssrf:bad_status 999')
  })

  it('⛔ cancelling the body closes the socket at once, not at the timeout', async () => {
    route = (_q, r) => { r.setHeader('content-encoding', 'gzip'); const z = zlib.createGzip(); z.pipe(r); const t = setInterval(() => { z.write('x'.repeat(1000)); z.flush() }, 5); r.on('close', () => clearInterval(t)) }
    const res = await go('/', { signal: AbortSignal.timeout(10_000) }).p
    const reader = res.body!.getReader()
    await reader.read()
    const t0 = Date.now()
    await reader.cancel()
    await closed
    expect(Date.now() - t0).toBeLessThan(1000)
  })

  it('the timeout covers the body too: a server that stops mid-body fails the read', async () => {
    route = (_q, r) => { r.write('partial') } // never ends
    const res = await go('/', { signal: AbortSignal.timeout(300) }).p
    await expect(res.text()).rejects.toThrow()
  })
})

/**
 * ⛔ THE PATH PRODUCTION TAKES (gate 2026-12-21): assertSafeUrl allows https only, so every real hop is TLS. A throwaway
 * self-signed certificate for probe.invalid, made per run with openssl; the lookup maps every name to 127.0.0.1.
 */
describe('over TLS, the certificate is checked against the URL\'s own host', () => {
  let dir = ''
  let cert = ''
  let tlsPort = 0
  let tlsSeenHost: string | undefined
  let tls: https.Server
  beforeAll(async () => {
    dir = mkdtempSync(join(tmpdir(), 'ssrf-tls-'))
    execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', join(dir, 'k.pem'), '-out', join(dir, 'c.pem'),
      '-days', '1', '-subj', '/CN=probe.invalid', '-addext', 'subjectAltName=DNS:probe.invalid'], { stdio: 'ignore' })
    cert = readFileSync(join(dir, 'c.pem'), 'utf8')
    tls = https.createServer({ key: readFileSync(join(dir, 'k.pem')), cert }, (req, res) => { tlsSeenHost = req.headers.host; res.end('tls ok') })
    await new Promise<void>((ok) => tls.listen(0, '127.0.0.1', ok))
    tlsPort = (tls.address() as net.AddressInfo).port
  })
  afterAll(async () => {
    await new Promise<void>((ok) => tls.close(() => ok()))
    rmSync(dir, { recursive: true, force: true })
  })
  const tlsGo = (host: string, init: Partial<Parameters<typeof hop>[1]> = {}) =>
    hop(`https://${host}:${tlsPort}/`, { method: 'GET', headers: {}, signal: AbortSignal.timeout(3000), lookup: localLookup().fn, ca: cert, ...init })

  it('the name the certificate is for: answered, on the address the lookup gave', async () => {
    const res = await tlsGo('probe.invalid')
    expect(await res.text()).toBe('tls ok')
    expect(tlsSeenHost).toBe(`probe.invalid:${tlsPort}`)
  })

  it('a URL for another name is refused, whatever the address', async () => {
    await expect(tlsGo('other.invalid')).rejects.toThrow(/altname|hostname|certificate|does not match/i)
  })

  it('⛔ a caller Host header cannot make the check name the certificate\'s host instead of the URL\'s', async () => {
    await expect(tlsGo('other.invalid', { headers: { Host: 'probe.invalid' } })).rejects.toThrow(/altname|hostname|certificate|does not match/i)
  })

  it('a certificate no trusted root signed is refused (the check is on: no ca, default roots)', async () => {
    await expect(tlsGo('probe.invalid', { ca: undefined })).rejects.toThrow(/self[- ]signed|certificate|verify/i)
  })
})
