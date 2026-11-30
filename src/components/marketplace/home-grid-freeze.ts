/**
 * The feed's history entry gets the browser's own scroll restoration back — unless a back-nav
 * snapshot is waiting for it. ⛔ "MANUAL WHILE A SNAPSHOT EXISTS" is the whole rule: `handleOpen`
 * holds it off when it writes one, and everything that ends a restore (done, discarded, nothing to
 * restore, unmount) lands here. Checking the store rather than trusting the caller is what keeps a
 * restore that finishes AFTER the reader has tapped the next card from releasing the hold that tap
 * just set.
 */
export function feedSnapshotPending(): boolean {
  try { return sessionStorage.getItem('eno:feed-snap') != null } catch { return false /* storage blocked */ }
}

/**
 * ⚡ May the phone home's feed grid stay frozen through this page load (round 3, 2026-11-30; listings-explorer `freezeGrid`)?
 * Only on the undirected home, on a FRESH document load (`navigate`), with no card-tap snapshot waiting — anything that may
 * restore the feed to a card (a Back/Forward, a reload, a snapshot read on any mount within 30 min) needs that card's element
 * hydrated while the restore realigns it. Anything unknown (no navigation entry, no `performance`) answers no.
 */
export function freezeHomeGridOnLoad(showHomeLanes: boolean): boolean {
  if (!showHomeLanes || typeof window === 'undefined' || feedSnapshotPending()) return false
  const nav = (typeof performance !== 'undefined' ? performance.getEntriesByType?.('navigation')[0] : undefined) as PerformanceNavigationTiming | undefined
  return nav?.type === 'navigate'
}
