import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { answeredBy, PAGES, topPages, warm, warmable } from '../../infra/vn-node/eno-edge-warm.mjs'

const INFRA = join(process.cwd(), 'infra/vn-node')
const line = (ip: string, url: string, ua = 'UA') => `${ip} - - [22/Dec/2026:00:02:58 +0700] "POST /api/page-speed HTTP/1.1" 204 0 "https://eno.vn${url}" "${ua}"`

describe('the edge warm-up (infra/vn-node/eno-edge-warm.mjs)', () => {
  it('takes only pages the Worker may keep, never a private one or another desk’s', () => {
    for (const p of ['/', '/c/rentals', '/vi', '/vi/c/rentals', '/about', '/iphone-18-vietnam', '/ko/guides', '/tools/x', '/huong-dan/a-b']) expect(warmable(p), p).toBe(true)
    for (const p of ['/listings/abc', '/messages', '/dashboard/ads', '/vietnam-evisa', '/sellers/x', '/search', '/a b', '/about%0d%0a', `/${'a-'.repeat(120)}`]) expect(warmable(p), p).toBe(false)
  })

  it('ranks by readers, not by beacons, and drops the query', () => {
    const lines = [line('1', '/about'), line('1', '/about?x=1'), line('1', '/about'), line('1', '/c/rentals?utm_source=a'), line('2', '/c/rentals'), line('3', '/listings/a'), 'noise']
    expect(topPages(lines)).toEqual(['/c/rentals', '/about'])
    expect(topPages(lines, 1)).toEqual(['/c/rentals'])
  })

  it('asks again in Vietnamese only where an English reader’s copy cannot be kept, one failure stops nothing, and a page no copy can be kept of is dropped', async () => {
    const ask = vi.fn(async (p: string, lang: string) => { if (p === '/bad') throw new Error('down'); return p === '/moved' ? 'HTTP308' : p === '/live' || (p === '/vn' && lang === 'en') ? 'DYN' : 'HIT' })
    expect(await warm(['/a', '/bad', '/vn', '/live', '/moved'], { ask, workers: 1 })).toEqual({ totals: { HIT: 2, FAILED: 1, DYN: 1, HTTP308: 1 }, dead: ['/live', '/moved'] })
    expect(ask.mock.calls).toContainEqual(['/vn', 'vi'])
    expect(ask).toHaveBeenCalledTimes(7)
  })

  it('sends nothing more once a deploy starts', async () => {
    const ask = vi.fn(async () => 'HIT')
    await warm(['/a', '/b'], { ask, stopped: () => true })
    expect(ask).not.toHaveBeenCalled()
  })

  it('reads the Worker’s label', () => {
    expect(answeredBy(new Headers({ 'server-timing': 'edge;desc="HKG", ecache;desc="STALE"' }))).toBe('STALE')
    expect(answeredBy(new Headers())).toBeNull()
  })

  it('stays a small part of the Worker’s 100,000 free requests a day, and its user agent is the one the Worker knows', () => {
    const every = Number(/^OnUnitActiveSec=(\d+)min$/m.exec(readFileSync(join(INFRA, 'eno-edge-warm.timer'), 'utf8'))![1])
    expect(every).toBeLessThan(15) // the tier keeps a copy TIER_TTL / 2
    expect((PAGES * 1440) / every).toBeLessThanOrEqual(10_000)
    expect(readFileSync(join(INFRA, 'eno-edge-warm.mjs'), 'utf8')).toContain("'user-agent': 'eno-edge-warm/1 ")
    expect(readFileSync(join(process.cwd(), 'infra/cloudflare/eno-html-edge-cache.js'), 'utf8')).toContain('const WARM_UA = /^eno-edge-warm\\//')
  })
})
