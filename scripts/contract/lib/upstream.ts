// Stands in for the outside services: it answers from rust/contract/upstream/ and keeps a list of what it was asked, so that a
// server that sends another query or User-Agent than the TypeScript one is caught although the answer is the same.
// A server under test reaches it at <url>/<service><the service's own path>.
import { readFileSync } from 'node:fs'
import http from 'node:http'
import type { AddressInfo } from 'node:net'
import { OUT } from './env'

export const SERVICES: Record<string, string> = {
  'open.er-api.com': 'fx',
  'nominatim.openstreetmap.org': 'nominatim',
  'maps.googleapis.com': 'google',
  photon: 'photon',
}

/** The first entry whose `when` matches the query answers; one without `when` matches everything. */
export type Recorded = { note: string; answers: {
  when?: Record<string, string>
  status: number
  body?: unknown
  /** Instead of `body`: these bytes as they are, in base64, for what is not JSON or not even UTF-8. */
  raw?: string
  /** Milliseconds before the status line, and between the first half of the body and the rest. */
  waitMs?: number
  bodyWaitMs?: number
  /** Close the connection: without an answer, or in the middle of the body. */
  close?: 'at once' | 'in the body'
}[] }

export async function startUpstream(): Promise<{ url: string; close: () => void }> {
  let scenario: Record<string, string> = {}
  let calls: string[] = []
  const server = http.createServer((req, res) => {
    const u = new URL(req.url ?? '/', 'http://fake')
    const end = (status: number, body: string | Buffer) => { res.writeHead(status, { 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) }); res.end(body) }
    if (u.pathname === '/__calls') return end(200, JSON.stringify(calls))
    if (u.pathname === '/__scenario') {
      let text = ''
      req.on('data', (c) => { text += c })
      req.on('end', () => { scenario = JSON.parse(text); calls = []; end(200, '{}') })
      return
    }
    const [, service, ...rest] = u.pathname.split('/')
    const query = [...u.searchParams].map(([k, v]) => `${k}=${v}`).sort()
    const ua = req.headers['user-agent'] ?? ''
    calls.push(`${service} ${req.method} /${rest.join('/')} ${query.join('&')} as "${ua}" accepting "${req.headers.accept ?? ''}"`)
    const name = scenario[service]
    if (!name) return end(599, JSON.stringify({ error: `no recorded answer chosen for ${service}` }))
    const recorded = JSON.parse(readFileSync(`${OUT}/upstream/${name}.json`, 'utf8')) as Recorded
    const hit = recorded.answers.find((a) => Object.entries(a.when ?? {}).every(([k, v]) => u.searchParams.get(k) === v))
    if (!hit) return end(599, JSON.stringify({ error: `${name} has no answer for this query` }))
    const body = hit.raw === undefined ? Buffer.from(JSON.stringify(hit.body)) : Buffer.from(hit.raw, 'base64')
    if (hit.close === 'at once') return void req.socket.destroy()
    setTimeout(() => {
      if (hit.close !== 'in the body' && !hit.bodyWaitMs) return end(hit.status, body)
      const half = body.length >> 1
      res.writeHead(hit.status, { 'content-type': 'application/json', 'content-length': body.length })
      res.write(body.subarray(0, half))
      setTimeout(() => { if (hit.close) req.socket.destroy(); else res.end(body.subarray(half)) }, hit.bodyWaitMs ?? 50)
    }, hit.waitMs ?? 0)
  })
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r))
  return { url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, close: () => { server.closeAllConnections(); server.close() } }
}
