// Preloaded into the local TypeScript server: the outside services become the fake upstream, any other host is an error.
import { SERVICES } from './upstream'

const base = process.env.CONTRACT_UPSTREAM
if (!base) throw new Error('CONTRACT_UPSTREAM is not set')
const real = globalThis.fetch
const local = new Set(['127.0.0.1', 'localhost', '[::1]'])

globalThis.fetch = Object.assign((input: RequestInfo | URL, init?: RequestInit) => {
  const u = new URL(input instanceof Request ? input.url : String(input))
  const service = SERVICES[u.hostname]
  if (service) return real(`${base}/${service}${u.pathname}${u.search}`, init)
  if (local.has(u.hostname)) return real(input, init)
  throw new Error(`contract run: no request leaves this machine (${u.hostname})`)
}, real)
