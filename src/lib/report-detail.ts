/**
 * What a reporter adds to an open report (POST /api/reports/[id]/supplement) is appended to Report.detail under a stamped
 * line. ⛔ IT IS FOR THE REVIEW TEAM (owner, 2026-12-25) — the page says it "went straight to the review team": the
 * reported side reads the report as it was FILED, through detailForReportedSide, wherever it reads `detail` at all.
 */
export function reportAddition(text: string, images: readonly string[], now = new Date()): string {
  const stamp = now.toISOString().slice(0, 16).replace('T', ' ')
  return `[Update ${stamp}]` + (text ? `\n${text}` : '') + images.map((u) => `\n📷 ${u}`).join('')
}

/** The report as filed: everything before the first addition; null when nothing was written at filing. */
export function detailForReportedSide(detail: string | null): string | null {
  if (!detail) return null
  const at = detail.search(/(?:^|\n\n)\[Update \d{4}-\d\d-\d\d \d\d:\d\d\](?:\n|$)/)
  return at < 0 ? detail : detail.slice(0, at) || null
}
