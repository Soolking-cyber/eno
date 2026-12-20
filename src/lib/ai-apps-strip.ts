import { VI_PILOT, type ViPilot } from '@/lib/lang-pinned'
import { publicPathname } from '@/lib/lang-variant'

/**
 * WHERE THE "ask eno in ChatGPT | Claude" STRIP SHOWS (owner 2026-12-20: "add 1 button on visible spot … topline strip button …
 * half chatgpt half claude with their colors"). Above the header on the pages people browse and read (home, categories, listings,
 * shops, guides, tools, schools, help); NOT on task pages, where it would push the work down and lead away mid-task: the account
 * (dashboard, saved searches' settings live there), messages, posting and editing a listing, sign-in for an app (oauth), disputes,
 * reports, appeals, admin, and the teacher forms under /teachers. Decided from the path so the server HTML already has it or not —
 * no jump on hydration (the same reason header.tsx's language button reads the path).
 * ⚠️ WHOLE SEGMENTS ONLY: `/posts-guide` is not `/post`.
 */
const TASK_SECTIONS = ['/admin', '/dashboard', '/messages', '/post', '/oauth', '/disputes', '/reports', '/appeal', '/teachers'] as const

/** `lists`: the language folders a path may start with (`/vi`, `/ko`…) — this build's; tests pass the marketplace's. */
export function aiStripShown(pathname: string | null | undefined, lists: ViPilot = VI_PILOT): boolean {
  if (!pathname) return false
  const path = publicPathname(pathname, lists)
  if (/^\/listings\/[^/]+\/edit(?:\/|$)/.test(path)) return false
  return !TASK_SECTIONS.some((s) => path === s || path.startsWith(`${s}/`))
}
