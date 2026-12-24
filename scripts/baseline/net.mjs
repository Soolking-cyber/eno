// The only way these tools read a site. Requests go one at a time and are written to a ledger, so a run can be counted afterwards. Page
// loads from eno.vn have a hard cap (Cloudflare's Worker has a daily limit); files a page needs are read once, counted, and not capped.
import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'

export const PRIVATE_DIR = process.env.BASELINE_DIR || join(homedir(), 'eno-rust-private/baseline-2026-12-25')
export const LIVE_CAP = 300
const LEDGER = join(PRIVATE_DIR, 'requests.jsonl')
const GAP_MS = 700
// A normal browser's name plus a mark, so the owner can find and leave out these requests in the server log.
export const USER_AGENT = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36 eno-baseline/1'

export const isLive = (url) => /(^|\.)eno\.vn$/.test(new URL(url).hostname)

export function ledger() {
  if (!existsSync(LEDGER)) return []
  return readFileSync(LEDGER, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l))
}
/** Requests that reach eno.vn's pages: documents, redirects on the way to them, sitemaps. Files a page pulls in are `kind: "asset"`. */
export const liveLoads = () => ledger().filter((r) => r.live && r.kind === 'document').length

export function record(entry) {
  mkdirSync(PRIVATE_DIR, { recursive: true })
  appendFileSync(LEDGER, JSON.stringify({ at: new Date().toISOString(), ...entry }) + '\n')
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let last = 0

/** One GET, signed out, following no redirect. Written to the ledger before it is sent, so a request that fails still counts. */
export async function get(url, { lang, base } = {}) {
  const { pathname } = new URL(url)
  if (pathname === '/api' || pathname.startsWith('/api/')) throw new Error(`refused: ${pathname} is not a page`)
  const live = isLive(url)
  if (live && liveLoads() >= LIVE_CAP) throw new Error(`refused: ${LIVE_CAP} page loads from eno.vn are used up`)
  const wait = last + GAP_MS - Date.now()
  if (live && wait > 0) await sleep(wait)
  record({ kind: 'document', live, url, lang: lang ?? null, base: base ?? null })
  const headers = { 'user-agent': USER_AGENT, accept: 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8', 'sec-fetch-dest': 'document', 'sec-fetch-mode': 'navigate' }
  if (lang) { headers['accept-language'] = lang; headers.cookie = `lang=${lang}` }
  try {
    const res = await fetch(url, { redirect: 'manual', headers, signal: AbortSignal.timeout(60_000) })
    return { url, status: res.status, headers: Object.fromEntries(res.headers), cookies: res.headers.getSetCookie().map((c) => c.split('=')[0].trim()), body: await res.text() }
  } finally {
    last = Date.now()
  }
}
