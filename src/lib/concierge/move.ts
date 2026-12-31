import { areaForGo } from '@/lib/concierge/client'
import { explorerMounted } from '@/lib/explorer-presence'
import { publicPathname } from '@/lib/lang-variant'
import { peekWard, provinceByCode } from '@/lib/vn-areas'

/**
 * A results page's address, applied on the explorer already open (same language) by its own events, exactly as the header search; false:
 * not there, so the caller navigates. The guide's window (concierge-host.tsx) and the mascot's search move the page alike.
 * The AREA goes first (a stale "near you" circle would otherwise override the district), then the rest in the same task: one render, one
 * history write. areaForGo: a place in the href replaces the area (its ward too — the explorer's own cached one), a page place the
 * href dropped clears it, and no place on either side leaves the person's ward or "near you" alone. `everywhere`: not even those stay, since the mascot says what it
 * searched and how much is there, and a circle no address names would make both untrue.
 */
export function moveInPlace(u: URL, everywhere = false): boolean {
  if (!(u.pathname === '/' || u.pathname === '/vi') || !explorerMounted() || publicPathname(window.location.pathname) !== publicPathname(u.pathname)) return false
  const area = areaForGo(u.searchParams, new URLSearchParams(window.location.search)) ?? (everywhere ? { province: null, ward: null } : null)
  if (area) {
    const detail = { province: provinceByCode(area.province), ward: peekWard(area.province, area.ward), nearby: null }
    window.dispatchEvent(new CustomEvent('eno:set-area', { detail }))
  }
  window.dispatchEvent(new CustomEvent('eno:apply-url', { detail: { url: `${u.pathname}${u.search}` } }))
  return true
}
