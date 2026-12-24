// What the runner refuses to send to a server that visitors use. Refusals are thrown before any request of the run is made.
export type Outgoing = { method: string; path: string; headers: Record<string, string>; repeat?: number; upstream?: unknown }

/** The box's own ports, nginx's and the app's: a loopback address there is production, seen from the box or through a tunnel. '' = none given. */
const LIVE_PORTS = new Set(['', '80', '443', '3001', '3003', '3013'])

/** Everything is live unless it is this machine, on a port production does not use. */
export function isLive(base: string): boolean {
  const u = new URL(base)
  const local = u.hostname === 'localhost' || u.hostname === '127.0.0.1' || u.hostname === '[::1]'
  return !local || LIVE_PORTS.has(u.port)
}

/** Never sent to a live server. The reason is printed with the refusal. */
export const REFUSED: { path: RegExp; why: string }[] = [
  { path: /^\/api\/(?:geocode|reverse-geocode)(?:\/|$)/, why: 'asks paid or rate-capped map services' },
  { path: /^\/api\/geo\/boundary(?:\/|$)/, why: 'asks OpenStreetMap and writes the answer' },
  { path: /^\/api\/fx(?:\/|$)/, why: 'asks an outside service' },
  { path: /^\/api\/(?:ai|concierge|classroom|translate|tts|calls|agent-search|search|recommendations|a2a|ucp|mcp|odp)(?:\/|$)/, why: 'can spend paid AI, voice or search budget' },
  { path: /^\/api\/(?:auth|oauth|agent|connected-apps|account|profile|admin|v1)(?:\/|$)/, why: 'sign-in, accounts or keys' },
  { path: /^\/api\/cron(?:\/|$)/, why: 'runs a job: deletes, publishes or sends messages' },
  { path: /^\/api\/(?:payments|wallet|ads|checkout)(?:\/|$)/, why: 'money' },
  { path: /^\/api\/(?:reach|mt|partner-inbox)(?:\/|$)/, why: 'token endpoints with business data' },
  { path: /^\/api\/(?:track|site-stats|page-visits|page-speed|consent|signup-prompt|csp-report)(?:\/|$)/, why: 'counts or records a visitor' },
  { path: /^\/api\/listings\/[^/]+\/(?:contact|view|save)(?:\/|$)/, why: 'reveals a contact or counts a visit' },
  { path: /^\/(?:auth|ask|_next)(?:\/|$)/, why: 'sign-in, paid AI or build files' },
]

/** The only /api paths a live server may be asked: read-only, no limiter, no outside call, no session. */
export const LIVE_API = new Set(['/api/geo', '/api/geo/boundaries', '/api/geo/ward-areas'])

export function refusal(base: string, r: Outgoing): string | null {
  if (!isLive(base)) return null
  const at = `${r.method} ${r.path} on ${new URL(base).host}`
  if (r.method !== 'GET' && r.method !== 'HEAD') return `${at}: only GET and HEAD go to a live server`
  if (r.repeat && r.repeat > 1) return `${at}: a repeated request is a limiter test, not for a live server`
  if (r.upstream) return `${at}: the case needs the fake upstream, a live server would ask the real one`
  const secret = Object.keys(r.headers).find((h) => /^(?:authorization|cookie|x-api-key|x-eno-edge|cf-connecting-ip|x-real-ip|x-forwarded-for)$/i.test(h))
  if (secret) return `${at}: never sends ${secret} to a live server`
  const raw = r.path.split('?')[0]
  // One spelling only, so that no other spelling of a refused path gets past the list.
  if (!/^\/[A-Za-z0-9._~/-]*$/.test(raw) || raw.includes('//') || /(?:^|\/)\.{1,2}(?:\/|$)/.test(raw)) return `${at}: only a plain path goes to a live server`
  const path = raw.toLowerCase()
  const hit = REFUSED.find((x) => x.path.test(path))
  if (hit) return `${at}: ${hit.why}`
  if ((path === '/api' || path.startsWith('/api/')) && !LIVE_API.has(raw)) return `${at}: not one of the /api paths known to be safe there`
  return null
}
