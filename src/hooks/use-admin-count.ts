'use client'

import { useEffect, useState } from 'react'

/**
 * An admin rail badge's live count: one number read from an admin-only GET (`path` answers `{ [key]: number }`).
 * Live, not cached (codex plan review 2026-11-12: the dashboard payload loads once and is stored on the device): fetched
 * when the rail shows for an admin, every minute while the page is visible, and when the tab comes back. Kept in memory
 * only. 0 for everyone else, and on any error the last value stands.
 *   · Partner inbox — the partner shops' unread chats (src/hooks/use-partner-unread.ts).
 *   · Partners — ucp.eno.vn leads nobody has contacted yet (src/lib/partner-leads.ts).
 */
const EVERY_MS = 60_000

export function useAdminCount(isAdmin: boolean, path: string, key: string): number {
  const [count, setCount] = useState(0)
  useEffect(() => {
    if (!isAdmin) { setCount(0); return }
    let alive = true
    let inFlight: AbortController | null = null
    const load = async () => {
      if (document.visibilityState !== 'visible' || inFlight) return
      const ctl = new AbortController()
      inFlight = ctl
      const timer = setTimeout(() => ctl.abort(), 10_000)
      try {
        const r = await fetch(path, { cache: 'no-store', signal: ctl.signal })
        if (r.ok) {
          const j = (await r.json()) as Record<string, unknown>
          if (alive && typeof j[key] === 'number') setCount(j[key])
        }
      } catch { /* the last value stands */ } finally {
        clearTimeout(timer)
        inFlight = null
      }
    }
    void load()
    const id = setInterval(load, EVERY_MS)
    const onVisible = () => { void load() }
    document.addEventListener('visibilitychange', onVisible)
    window.addEventListener('focus', onVisible)
    return () => {
      alive = false
      clearInterval(id)
      inFlight?.abort()
      document.removeEventListener('visibilitychange', onVisible)
      window.removeEventListener('focus', onVisible)
    }
  }, [isAdmin, path, key])
  return count
}

/** Admin › Partners' badge: leads from ucp.eno.vn nobody has contacted yet (GET /api/admin/partners). */
export function usePartnerLeads(isAdmin: boolean): number {
  return useAdminCount(isAdmin, '/api/admin/partners', 'newLeads')
}
