'use client'

// Extracted hooks for ListingsExplorer — cohesive, low-coupling concerns lifted out of the
// ~2100-line component to keep it readable. Each is behaviour-preserving (same effects, same
// deps): the component just calls the hook and consumes its return.

import { createElement, useState, useEffect, useRef, useCallback } from 'react'
import { toast } from 'sonner'
import { useLanguage } from '@/context/language-context'
import { useAuth } from '@/context/auth-context'
import { Button } from '@/components/ui/button'
import {
  addressResumeKind,
  decideResume,
  pathnameOf,
  readIntent,
  stripResumeFromAddress,
  takeIntent,
  writeIntent,
  type IntentPayload,
} from '@/lib/pending-intent'
import type { Geo } from './area-filter'
import { readRecentSearches, readRecentLocations, RECENT_LOCATIONS_KEY, type RecentLocation } from '@/hooks/use-search-box'
import { RECENT_SEARCHES_KEY } from '@/lib/reco-signals'
import { savedSearchOffered } from '@/lib/saved-search'
import { HEADER_SEARCH_INPUT_ID } from '@/lib/header-search'

/**
 * '/' and a plain ⌘/Ctrl+K focus the header's search field (its own onFocus opens the suggestions). They looked up the
 * retired hero's #listings-search-input and called preventDefault BEFORE finding it, so each did nothing and swallowed
 * the browser's own shortcut — Firefox's quick find, the address-bar search (sweep 2026-10-22). Now a key is taken only
 * when the field is shown, nothing else already handled it, and no field of any kind has the focus.
 * `setShowSuggestions` stays in the signature for the explorer's call; the header opens its own panel.
 */
export function useSearchShortcuts(_setShowSuggestions: (v: boolean) => void) {
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return
      const slash = e.key === '/' && !e.metaKey && !e.ctrlKey && !e.altKey
      const k = (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k'
      if (!slash && !k) return
      // Typing in a field keeps both keys: '/' is a character, and Ctrl+K edits the line on macOS.
      const a = document.activeElement as HTMLElement | null
      if (a && (a.tagName === 'INPUT' || a.tagName === 'TEXTAREA' || a.tagName === 'SELECT' || a.isContentEditable)) return
      const input = document.getElementById(HEADER_SEARCH_INPUT_ID) as HTMLInputElement | null
      // Rendered but not shown (a breakpoint hides it) is no field to focus: the key stays the browser's.
      if (!input || input.getClientRects().length === 0) return
      e.preventDefault()
      input.focus()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])
}

/** Recent searches + recently-used areas (province/ward), persisted to localStorage. Reads the
 *  currently-applied area to remember it; returns the lists + setters (the "Clear" buttons) +
 *  saveSearchToHistory (called from the feed-sync / landing-search / visual-search paths). */
export function useSearchHistory(activeProvince: Geo | null, activeWard: Geo | null) {
  const [recentSearches, setRecentSearches] = useState<string[]>([])
  const [recentLocations, setRecentLocations] = useState<RecentLocation[]>([])

  // Load search + location history from localStorage on mount (shared readers return
  // null on absent/corrupt storage, so state is only touched when there IS history).
  useEffect(() => {
    const h = readRecentSearches()
    if (h) setRecentSearches(h)
    const l = readRecentLocations()
    if (l) setRecentLocations(l)
  }, [])

  // Remember the user's applied areas (province/ward) for quick re-select.
  useEffect(() => {
    if (!activeProvince) return
    const entry = { province: activeProvince, ward: activeWard }
    setRecentLocations((prev) => {
      const key = (e: typeof entry) => `${e.province.code}:${e.ward?.code ?? ''}`
      const next = [entry, ...prev.filter((e) => key(e) !== key(entry))].slice(0, 6)
      try { localStorage.setItem(RECENT_LOCATIONS_KEY, JSON.stringify(next)) } catch (_) {}
      return next
    })
  }, [activeProvince?.code, activeWard?.code])

  // Persist a committed search term (corrupt/legacy storage must never throw here).
  const saveSearchToHistory = useCallback((searchTerm: string) => {
    const trimmed = searchTerm.trim()
    if (!trimmed || trimmed.length < 2) return
    let list: string[] = []
    try {
      const parsed = JSON.parse(localStorage.getItem(RECENT_SEARCHES_KEY) || '[]')
      if (Array.isArray(parsed)) list = parsed.filter((x): x is string => typeof x === 'string')
    } catch { /* reset on corrupt */ }
    list = [trimmed, ...list.filter((item) => item !== trimmed)].slice(0, 5)
    try { localStorage.setItem(RECENT_SEARCHES_KEY, JSON.stringify(list)) } catch {}
    setRecentSearches(list)
  }, [])

  return { recentSearches, recentLocations, setRecentSearches, setRecentLocations, saveSearchToHistory }
}

/** The explorer's filter bag, as the saved-search flow reads it. */
export type SaveSearchFilters = {
  activeCategory: string
  activeSubcategory: string
  /** Rentals, homes only (src/lib/rental-homes.ts). */
  homesOnly?: boolean
  activeBrand: string
  activeModel: string
  listingType: string
  debouncedQuery: string
  activeDistrict: string
  conditionFilter: string
  priceRange: string
  customFilters: Record<string, string>
}

/** What a save sends as `params` — `undefined` for every axis at its default (the POST body below). */
export function saveSearchParams(f: SaveSearchFilters) {
  const [mn, mx] = f.priceRange !== 'all' ? f.priceRange.split('-') : ['', '']
  return {
    category: f.activeCategory !== 'all' ? f.activeCategory : undefined,
    subcategory: f.activeSubcategory !== 'all' ? f.activeSubcategory : undefined,
    homesOnly: f.homesOnly || undefined,
    brand: f.activeBrand !== 'all' ? f.activeBrand : undefined,
    model: f.activeBrand !== 'all' && f.activeModel !== 'all' ? f.activeModel : undefined,
    listingType: f.listingType !== 'all' ? f.listingType : undefined,
    q: f.debouncedQuery.trim() || undefined,
    district: f.activeDistrict !== 'all' ? f.activeDistrict : undefined,
    condition: f.conditionFilter !== 'all' ? f.conditionFilter : undefined,
    priceMin: mn ? Number(mn) : undefined,
    priceMax: mx ? Number(mx) : undefined,
    attrs: Object.keys(f.customFilters).length ? f.customFilters : undefined,
  }
}

/**
 * Would a save carry ANY search? (UX3 JOIN-SAVE.) The phone's "Save search" pill shows from the FIRST query
 * or filter — but only one the saved search can keep. ⚠️ The province, ward and near-you circle are not part
 * of a saved search (src/lib/saved-search.ts), so an area alone offers nothing: saving it would save "All
 * listings" and alert on every new one.
 * ⛔ AND NEVER ON THE TEACHERS CATEGORY (owner decision, 2026-10-09 — saved-search.ts savedSearchOffered): no alert is
 * ever sent there, so a save would be a promise nobody keeps.
 */
export function hasSavableSearch(f: SaveSearchFilters): boolean {
  return savedSearchOffered(f.activeCategory) && Object.values(saveSearchParams(f)).some((v) => v !== undefined)
}

/** Save the current filter set as a Saved Search (buyer gets alerted on new matches). Reads a
 *  read-only filter bag; writes ZERO component state — network + toast + openSignIn only.
 *
 *  ⛔ UX3 J5 (2026-10-05) — A GUEST'S SAVE IS FINISHED AFTER SIGN-IN. The 401 used to open sign-in and
 *  forget the search; the visitor came back (after Google, after /onboard) to an unsaved search and had
 *  to find the button again. Now the 401 writes the search as a pending intent (src/lib/pending-intent.ts
 *  — the rental check's resume pattern, shared) and this hook saves THOSE params once the user and their
 *  profile are loaded, through this same `post` — the existing save, not a second one (the phone's
 *  save-search pill (JOIN-SAVE) calls the function this returns, and inherits all of it). A `resume=` with
 *  nothing trusted behind it (a crafted link, a magic link's new tab) only offers one tap: "Save".
 *
 *  ⛔ NULL WHERE NO SAVED SEARCH IS OFFERED — the teachers category (owner decision, 2026-10-09; the rule is
 *  saved-search.ts savedSearchOffered: the alert cron never sends one there). Null, not a no-op function, ON PURPOSE:
 *  `onClick={saveSearch}` does not type-check against null, so every "Save search" / "Create an alert" button has to
 *  be rendered under `saveSearch && …` — a new entry point cannot forget the rule. The resume honours it too: no "Save"
 *  offer over a teachers search, and a stored teachers intent is never posted (`post` refuses it). */
export function useSaveSearch(filters: SaveSearchFilters): (() => Promise<void>) | null {
  const { tr } = useLanguage()
  const { user, loading, identityLoaded, accountType, openSignIn } = useAuth()
  const savingSearch = useRef(false)
  const offered = savedSearchOffered(filters.activeCategory)

  /** POST one saved search — the one save, for the button and for the resume alike. */
  const post = useCallback(async (params: Record<string, unknown>) => {
    // ⛔ The rule at the one save as well: a resumed intent carries the category it was written on (2026-10-09).
    if (!savedSearchOffered(typeof params.category === 'string' ? params.category : undefined)) return
    if (savingSearch.current) return // block double-tap → duplicate rows → duplicate cron alerts
    savingSearch.current = true
    try {
      const res = await fetch('/api/saved-searches', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ params }) })
      if (res.status === 401) {
        // UX3 J5: remember exactly what was asked for — finished after sign-in (see the resume below).
        const it = writeIntent('saveSearch', { params }, `${window.location.pathname}${window.location.search}`)
        openSignIn({ note: tr('Sign in to get alerts when new listings match this search.', 'Đăng nhập để nhận thông báo khi có tin mới khớp với tìm kiếm này.'), gate: 'save_search', resume: it })
        return
      }
      if (res.status === 409) { toast.error(tr("You've reached the saved-search limit", 'Bạn đã đạt giới hạn tìm kiếm đã lưu')); return }
      if (!res.ok) throw new Error()
      toast.success(tr("Saved — we'll alert you on new matches", 'Đã lưu — sẽ báo khi có tin mới phù hợp'))
    } catch { toast.error(tr('Could not save search', 'Không thể lưu tìm kiếm')) }
    finally { savingSearch.current = false }
  }, [tr, openSignIn])

  const save = useCallback(async () => {
    // JSON drops the undefined fields exactly as the body always has; the stored intent keeps the same shape.
    await post(JSON.parse(JSON.stringify(saveSearchParams(filters))) as Record<string, unknown>)
    // Keyed on the fields, not the bag's identity (a new object every render).
  }, [filters.activeCategory, filters.activeSubcategory, filters.activeBrand, filters.activeModel, filters.listingType, filters.debouncedQuery, filters.activeDistrict, filters.conditionFilter, filters.priceRange, filters.customFilters, post])

  // The latest closures, for the resume — which runs once, from an effect keyed on auth alone.
  const postRef = useRef(post)
  const saveRef = useRef(save)
  const offeredRef = useRef(offered)
  useEffect(() => { postRef.current = post; saveRef.current = save; offeredRef.current = offered })

  /**
   * THE RESUME, ONCE PER PAGE LIFE — the rental check's rule: only once the user AND their profile are
   * loaded (a new account is sent to /onboard first; saving before that would race the redirect).
   *   act     — a fresh intent for THIS page, proven by `resume=saveSearch` in the address (a sign-in
   *             return in this tab) or by a sign-in inside its own popup: save the params it holds;
   *   confirm — `resume=saveSearch` with nothing trusted behind it: one tap, "Save" (the search on screen);
   *   a guest who lands on a `resume=` link: the marker is just removed.
   */
  const resumeRan = useRef(false)
  useEffect(() => {
    if (resumeRan.current || loading) return
    const urlKind = addressResumeKind()
    if (!user) {
      if (urlKind === 'saveSearch') stripResumeFromAddress()
      return
    }
    if (!identityLoaded || !accountType) return
    const d = decideResume({
      urlKind,
      intent: readIntent(),
      kinds: ['saveSearch'],
      matches: (it) => pathnameOf(it.path) === window.location.pathname,
    })
    if (d.action === 'none') return
    resumeRan.current = true
    stripResumeFromAddress()
    if (d.action === 'act') {
      if (takeIntent(d.intent.nonce)) void postRef.current((d.intent.payload as IntentPayload['saveSearch']).params)
      return
    }
    // The one tap would save the search on screen — none is offered on the teachers category (savedSearchOffered).
    if (!offeredRef.current) return
    // ⚠️ A real <Button> in the toast, not sonner's 24px `{ label, onClick }` — the use-undo-window recipe:
    // `tap-44` for a 44px hit area, `relative` to keep the pseudo on it, and the click closes the toast.
    const id = toast(tr('You’re signed in — save this search to get alerts on new listings?', 'Bạn đã đăng nhập — lưu tìm kiếm này để nhận thông báo khi có tin mới?'), {
      duration: 15_000,
      action: createElement(Button, {
        type: 'button',
        variant: 'outline',
        size: 'sm',
        className: 'relative ml-auto font-bold tap-44',
        onClick: () => { toast.dismiss(id); void saveRef.current() },
      }, tr('Save', 'Lưu')),
    })
  }, [user, loading, identityLoaded, accountType, tr])

  return offered ? save : null
}
