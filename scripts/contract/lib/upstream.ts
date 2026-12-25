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
export type Recorded = { note: string; answers: { when?: Record<string, string>; status: number; body: unknown }[] }

export async function startUpstream(): Promise<{ url: string; close: () => void }> {
  let scenario: Record<string, string> = {}
  let calls: string[] = []
  const server = http.createServer((req, res) => {
    const u = new URL(req.url ?? '/', 'http://fake')
    const end = (status: number, body: string) => { res.writeHead(status, { 'content-type': 'application/json' }); res.end(body) }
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
    // A library's own default name is not part of the contract; a name the code chose is.
    calls.push(`${service} ${req.method} /${rest.join('/')} ${query.join('&')}${/^eno/i.test(ua) ? ` as "${ua}"` : ''}`)
    const name = scenario[service]
    if (!name) return end(599, JSON.stringify({ error: `no recorded answer chosen for ${service}` }))
    const recorded = JSON.parse(readFileSync(`${OUT}/upstream/${name}.json`, 'utf8')) as Recorded
    const hit = recorded.answers.find((a) => Object.entries(a.when ?? {}).every(([k, v]) => u.searchParams.get(k) === v))
    if (!hit) return end(599, JSON.stringify({ error: `${name} has no answer for this query` }))
    end(hit.status, JSON.stringify(hit.body))
  })
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', r))
  return { url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, close: () => { server.closeAllConnections(); server.close() } }
}
