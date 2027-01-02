'use client'

import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { ChevronLeft, Check, Sparkles, Loader2, ShieldCheck, User, XBare } from "@/components/ui/icons"
import { toast } from 'sonner'
import { subtleToast } from '@/lib/subtle-toast'
import { returnFocusTo } from '@/lib/return-focus'
import type { SerializedCategory } from '@/lib/types'
import { hasRealCoords } from '@/lib/geo'
import { CategoryIcon } from './category-icons'
// Small-mount CategoryIcon re-tier (icon-language §2): the registry bakes the
// display stroke (1.5) for h-11+ tiles; at the picker's h-4/h-3.5 that scales to
// <1px of ink, so the picker passes the UI weight explicitly.
import { STROKE_UI } from '@/lib/icon-tokens'
import { ENFORCEMENT } from '@/lib/enforcement-machine'
import { cn } from '@/lib/utils'
import { WELL_PICK } from '@/components/ui/chip-style'
import { Button } from '@/components/ui/button'
import { CloseButton } from '@/components/ui/close-button'
import { Chip } from '@/components/ui/chip'
import { Alert } from '@/components/ui/alert'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { FieldControl } from '@/components/ui/field'
import { RadioGroup, Radio } from '@/components/ui/radio-group'
import { StickyActionBar, StickyActionBarSpacer } from '@/components/ui/sticky-action-bar'
import { Combobox, ComboboxClear, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxInputGroup, ComboboxItem, ComboboxList, ComboboxTrigger } from '@/components/ui/combobox'
import { haptic, hapticConfirm, hapticError } from '@/lib/haptics'
import { useLanguage } from '@/context/language-context'
import { useAuth } from '@/context/auth-context'
import { isLicenceWhitelisted } from '@/lib/licence-whitelist'
import { containsPhoneNumber } from '@/lib/phone'
import { stripContactInfo } from '@/lib/contact-strip'
import { HelpFeedback } from './help-feedback'
import { containsContactInfo, findBannedWord, isJobTextBlockCode, minPhotosFor, publicSafeName } from '@/lib/publish-guard'
import type { ClientPublishOutcome } from '@/lib/publish-funnel-codes'
import { trackPostListing } from '@/lib/analytics'
import { identityBlockAction, identityBlockMessage, IDENTITY_VERIFY_PATH } from '@/lib/identity-block-copy'
import { isNativeShell } from '@/lib/native-browser'
import { AreaFilter, findUnit, type Geo, type Nearby } from './area-filter'
import dynamic from 'next/dynamic'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { takesOffers, postableSubcategoriesFor, isPostableSubcategory, isPostableCategory, filedSubcategory, isTeacherSeekingPost, isLicenceCheckSlot, servicePriceBasisOf, servicePriceBasisApplies, servicePriceBasisOfUnit, typesFor, askableFacetsFor, rangeFacetsFor, categoryHasBrand, isRequiredFacet, LISTING_TYPES, paysSalary, salaryPriceFor, rentalPeriodOf, rentalPeriodOfUnit, suggestSubcategory, subcategoryMatchesText, detailRowLabel, JOB_TEXT_ATTRIBUTES } from '@/lib/taxonomy'
import { APPLY_BY_KEY, applyByProblem, applyByWindow, isIsoDay } from '@/lib/apply-by'
import { CONDITION_CHOICES } from '@/lib/listing-condition'
import { IS_MARKETPLACE } from '@/lib/edition'
import { localizedHref } from '@/lib/lang-pinned'
import { RangeSpecInput } from './range-spec-input'
import { usePostMedia } from '@/hooks/use-post-media'
import { parsePhotoRefusalDetail, type PhotoRefusal } from '@/lib/upload-client'
import { PublishButton, PublishLabel, Section, Field, Chips, Preview, DraftNotice, PHONE_FIELD, PHONE_FIELD_LINE, FIELD_INVALID } from './post-wizard-parts'
import { MediaSection, PriceSection, SalarySection, LocationSection, ContactSection, PostSuccess, notPublicSavedLine } from './post-wizard-sections'
import { publishSteps } from './post-wizard-steps'
import { TeacherProfileInstead, TeacherProfileLine } from './post-wizard-teacher'
import { LicenceCheckNote, ProviderLicenceFields, licenceGuessHint, licenceHeldToast, licenceMovedOutToast, type LicenceSlot } from './post-wizard-evisa'
import { PROVIDER_LEGAL_NAME, PROVIDER_LICENCE_KEYS, PROVIDER_LICENCE_NO, providerLicenceOf, providerLicenceProblems, sameProviderLicence } from '@/lib/provider-licence'
import { attributesPayload, brandModelPayload, draftHasContent, placeBeforePin as placeBeforePinFor, placeMoved, rangeColumnsPayload } from './post-wizard-payload'
import { multiFacetPicks, sellerMultiFacets, toggleMultiFacetValue } from '@/lib/multi-facet'
import { categoryChangeLosesAnswers, categoryChangeReset, orderPostCategories, subcategoryChangeReset } from './post-wizard-category'
import { postCopyFor } from '@/lib/post-copy'
import { clearDraftPhotos, draftPhotosEpoch, loadDraftPhotos, saveDraftPhotos } from '@/lib/post-draft-photos'
import { scrollBehavior } from '@/lib/reduced-motion'
import { aiConsentAskFirst, aiConsentNeeded, askAiConsent, readAiConsent } from '@/lib/ai-consent'
import { fillsFromPhoto, forgetPhotoFill, readPhotoFill, writePhotoFill } from '@/lib/photo-fill'
import { nativePhotoCaptureAvailable } from '@/lib/native-photos'
import { PhotoFillNote, StartCategories, StartPhoto, type PhotoFillState } from './post-wizard-start'
import { PriceHandoffNotice } from './post-wizard-handoff'
import { clearHandoff, handoffFields, planHandoff, readHandoff, type PriceHandoff } from '@/lib/price-handoff'
import { formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { beaconAction } from '@/lib/outcome-beacon'

/** Release control (default OFF): the calculator-to-/post price hand-off. Off = /post never reads or shows a hand-off. */
const PRICE_HANDOFF_ON = () => process.env.NEXT_PUBLIC_SELLER_PRICE_HANDOFF === '1'

/**
 * The "exact spot" map (2026-12-10), loaded when the dialog first opens: the import's picker brings Leaflet, the address search
 * and its combobox, which no seller who never opens it should download with the post form.
 */
const ImportLocationPicker = dynamic(() => import('./import-location-picker').then((m) => m.ImportLocationPicker), { ssr: false })

const TITLE_MAX = 140
const DESC_MAX = 5000

// ── Resume after sign-in (sell-04) — see `publishIntentAt` in the component. ──
/** How long a Publish that met the sign-in gate may still be resumed. Twice the draft's TTL is moot
 *  (the draft would be gone first); it bounds the case of a draft kept alive by typing. */
const PUBLISH_INTENT_TTL_MS = 30 * 60_000
/** How long the account's contact (/api/me) may take before the form stops waiting for it. */
const ME_TIMEOUT_MS = 10_000
/** `/post?resume=publish` — the `next` the sign-in dialog returns to. The only load that may honour
 *  a stored intent; read once on mount, then removed from the address bar. */
const RESUME_PARAM = 'resume'
const RESUME_PUBLISH = 'publish'
function setResumeParam(on: boolean) {
  try {
    const u = new URL(window.location.href)
    if (u.searchParams.has(RESUME_PARAM) === on) return
    if (on) u.searchParams.set(RESUME_PARAM, RESUME_PUBLISH)
    else u.searchParams.delete(RESUME_PARAM)
    // Next's own history state is passed through: the App Router keeps its tree key there.
    window.history.replaceState(window.history.state, '', `${u.pathname}${u.search}${u.hash}`)
  } catch { /* no history API — the draft flag alone cannot publish, so nothing is lost */ }
}
const stripResumeParam = () => setResumeParam(false)
/** Drop the intent from the STORED draft right now — for exits that unmount before autosave runs. */
function dropStoredPublishIntent() {
  try {
    const d = JSON.parse(localStorage.getItem('eno-listing-draft') || 'null')
    if (d && d.publishIntent) { delete d.publishIntent; localStorage.setItem('eno-listing-draft', JSON.stringify(d)) }
  } catch { /* storage refused — the TTL still retires it */ }
}

// Rentable items live in a sale category (Vehicles/Property) OR the dedicated Rentals
// category. Choosing "For rent" moves a sale item into Rentals, mapping the subcategory
// across — so AI's default-to-sale classification is one tap from rental.
// ⚠️ ONE WAY ONLY (sell-07, 2026-10-04). The toggle used to show in Rentals too, where "Bán" re-filed
// the post into Vehicles or Property — two shelves no browse surface links any more
// (retired-categories.ts UNLINKED_CATEGORIES), so a rental tapped into "sale" vanished from view. In
// Rentals the toggle is gone; a seller who meant to SELL changes the category (the "Selling, not
// renting?" line under the summary opens the grid), which is the one obvious step and never a hidden
// shelf.
const RENTABLE_SALE_CATS = new Set(['vehicles', 'property'])
const SALE_TO_RENT: Record<string, Record<string, string>> = {
  vehicles: { motorbike: 'motorbike-rental', car: 'car-rental', bicycle: 'bicycle-rental', 'ebike-scooter': 'ebike-rental' },
  property: { apartment: 'apartment-rental', house: 'house-rental', 'room-shared': 'room-rental' },
}
// The rentals whose brand means something (a Honda, a VinFast). An apartment has no brand, so the
// Brand field stays off for the rest of Rentals.
const VEHICLE_RENTAL_SUBS = new Set(['motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'])

// Data to PREFILL the wizard for editing an existing listing (Manage listings → Edit).
// Same shape the wizard collects, so editing is literally "post again" with values set.
export type ListingEditData = {
  id: string
  title: string
  description: string
  price: number
  negotiable: boolean
  urgent: boolean
  categorySlug: string
  subcategorySlug: string | null
  listingType: string
  condition: string | null
  brand: string | null
  model: string | null
  attributes: Record<string, string>
  /** Listing.priceUnit as stored ('VND/day'…) — what buyers see; the rent period chip opens on it. */
  priceUnit?: string | null
  year: number | null
  mileageKm: number | null
  engineL: number | null
  engineCc: number | null
  // ⚠️ EVERY RANGE COLUMN (taxonomy RANGE_COLUMNS) BELONGS HERE: initRangesFromEdit seeds the sliders
  // from these keys, so a column missing from this type opened its edit slider EMPTY — a job's salary
  // read "Negotiable" on the edit screen of a job that states 45 tr/tháng.
  areaM2: number | null
  salaryM: number | null
  district: string | null
  city: string | null
  /** city/district resolved to vn-units entries on the server (null where the name matches none). */
  area?: { province: Geo | null; ward: Geo | null }
  lat: number | null
  lng: number | null
  images: string[]
  video: string | null
  /**
   * Where the listing stands with eno's licence check (owner, 2026-10-14 — e-Visa and Legal & permits, src/lib/licence-stamp.ts),
   * from the edit page: `approved` — cleared for exactly its values (licenceCleared; true outside the aisles), `exempt` —
   * eno's own desk, which is never checked and is not asked the provider's values. It drives the note and the fields
   * only: the server decides the hold. Absent → an unapproved, non-desk listing.
   */
  licence?: { approved: boolean; exempt: boolean; exemptAisles?: readonly string[] }
  /** The listing's photos whose refusal by the photo check is confirmed (listing-photo-refusal.ts): their tiles open marked. */
  photoRefused?: { url: string; rule: PhotoRefusal }[]
  /** An import the server holds to ONE photo on edit (publish-guard isOnePhotoImport): the form asks for no more. */
  onePhotoImport?: boolean
  /** A LINKED listing (an import carrying `affiliateUrl` — the job importer's): a job's apply-by day is the board's, so the
   *  form neither asks for it nor judges it, as the server never does (core/listings.ts updateListingCore). */
  linked?: boolean
}

/** The attributes without the provider's two licence keys (provider-licence.ts) — what an AI fill or a draft from before
 *  the licence aisles may not bring in. */
function withoutProviderKeys(attrs: Record<string, string>): Record<string, string> {
  return Object.fromEntries(Object.entries(attrs).filter(([k]) => !(PROVIDER_LICENCE_KEYS as readonly string[]).includes(k)))
}

// Seed the range-facet state (keyed by facet key) from the listing's dedicated columns.
/**
 * The attribute chips an EDIT opens with. ⚠️ A RENT ROW'S PERIOD CHIP FOLLOWS THE STORED UNIT when the
 * two disagree, because the stored unit is what buyers see: rows posted before the chip counted were
 * stamped 'VND/month' whatever it said, so a "Theo ngày" chip would open the form on "/ ngày" over a
 * price every card prints "/ tháng"; and an imported 'VND/day' row with no chip would open on "/ tháng"
 * and invite a ×30 "correction". Opening on the stored period shows the truth; changing the chip then
 * re-stamps the unit as designed (core/listings.ts updateListingCore). 'long-term' stays as it is — it
 * already reads monthly.
 */
function initAttrsFromEdit(edit?: ListingEditData): Record<string, string> {
  if (!edit) return {}
  const attrs = { ...edit.attributes }
  const stored = edit.listingType === 'rent' ? rentalPeriodOfUnit(edit.priceUnit) : null
  if (stored && stored !== rentalPeriodOf(attrs)) attrs.rentalPeriod = stored
  // A SERVICE'S Pricing chip (2026-10-14) FOLLOWS THE STORED UNIT the same way, when the two disagree or there is no
  // answer: the unit is what buyers see ('VND/hour' → hourly, any other service unit → one-time), rows posted before the
  // chip existed carry no answer (and the chip is required), and a stale answer must not open the form on a basis that
  // an unrelated save would then publish (gate, 2026-10-14).
  if ((edit.listingType === 'service' || edit.listingType === 'wanted') && servicePriceBasisApplies(edit.categorySlug, edit.subcategorySlug)) {
    const fromUnit = servicePriceBasisOfUnit(edit.priceUnit)
    if (servicePriceBasisOf(attrs) !== fromUnit) attrs.priceBasis = fromUnit
  } else if ('priceBasis' in attrs) {
    // Where the chip is not asked (e-Visa, eSIM) an answer is stale: dropped, so moving the row to an aisle that asks
    // starts the chip EMPTY (it is required) instead of pre-picking a basis nobody chose there (gate, 2026-10-14).
    delete attrs.priceBasis
  }
  return attrs
}

/** A job-text refusal's `detail` '<field>:<snippet>' (job-listing.ts jobTextDetail, 2026-10-18): the field, then the poster's
 *  own words that tripped the rule. The field never holds a colon (sanitizeAttributes keeps only [A-Za-z0-9_] keys); the
 *  words may. */
function splitJobTextDetail(detail: string | undefined): { field: string; snippet: string } | null {
  const at = detail ? detail.indexOf(':') : -1
  return detail && at > 0 && at < detail.length - 1 ? { field: detail.slice(0, at), snippet: detail.slice(at + 1) } : null
}

function initRangesFromEdit(edit?: ListingEditData): Record<string, number | null> {
  if (!edit) return {}
  const out: Record<string, number | null> = {}
  for (const f of rangeFacetsFor(edit.categorySlug, edit.subcategorySlug)) {
    const v = (edit as unknown as Record<string, unknown>)[f.range.column]
    if (typeof v === 'number') out[f.key] = v
  }
  return out
}

/** The fields the photo fill writes and its Undo puts back. */
type FormSnap = {
  categorySlug: string; subcategorySlug: string; listingType: string; attrs: Record<string, string>; ranges: Record<string, number | null>
  condition: string; brand: string; model: string; title: string; description: string
}
const FORM_FIELDS = ['categorySlug', 'subcategorySlug', 'listingType', 'attrs', 'ranges', 'condition', 'brand', 'model', 'title', 'description'] as const
// Key order is not a change: objects compare by their sorted entries.
const normField = (v: unknown) => JSON.stringify(v && typeof v === 'object' ? Object.entries(v).sort(([a], [b]) => a.localeCompare(b)) : v)
const sameForm = (a: FormSnap, b: FormSnap) => FORM_FIELDS.every((k) => normField(a[k]) === normField(b[k]))

/** `wholeForm`: skip the start screen (post-wizard-start.tsx) and open every section at once, as "More…" does. */
export function PostWizard({ categories, embedded = false, wholeForm = false, onPosted, edit }: { categories: SerializedCategory[]; embedded?: boolean; wholeForm?: boolean; onPosted?: () => void; edit?: ListingEditData }) {
  const router = useRouter()
  const { user, loading: authLoading, openSignIn } = useAuth()
  const { lang, tr } = useLanguage()
  const t = (vi: string, en: string) => tr(en, vi)

  const [submitted, setSubmitted] = useState(false)
  // Success-screen context: link to the live listing + a distinct first-ever moment.
  const [createdId, setCreatedId] = useState<string | null>(null)
  // Why a new listing is not live yet (PostSuccess `held`): the licence aisle it waits in for eno's check (createListingCore
  // answered `held: true`) — the screen says so in that aisle's words — or 'not-public', stored unpublished with no licence
  // asked and no check promised (`verified: false` alone — a store-review seat's post). Null = live.
  const [heldSlot, setHeldSlot] = useState<LicenceSlot | 'not-public' | null>(null)
  const [firstListing, setFirstListing] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  // What a running Publish is doing, shown beside the button (publishProgress below). Photos and the video only
  // upload at this point, and the video's transcode is polled for up to 5.5 min: a dimmed "Posting…" said nothing.
  const [publishStep, setPublishStep] = useState<null | { kind: 'photos'; done: number; total: number } | { kind: 'video' } | { kind: 'saving' }>(null)
  // Synchronous latch — `submitting` state only flips after the next render, so a
  // fast double-tap can fire submit() twice before disabled takes effect → two
  // listings + two social cross-posts. This ref blocks the second call immediately.
  const submittingRef = useRef(false)
  // AI assist (Gemini via Vertex — uses the GenAI credit). Gated by a public flag so
  // the ✨ buttons only appear once the server creds are set.
  const aiEnabled = process.env.NEXT_PUBLIC_AI_ASSIST === '1'
  const [aiBusy, setAiBusy] = useState<'photo' | 'desc' | null>(null)
  // Context notes for the ONE sign-in popup (auth-context's SignInContext.note, rendered under the
  // card's generic title). A bare openSignIn() here told a guest nothing about why the form had
  // stopped. Both tips are true as written: an email code signs in inside THIS tab, so everything in
  // memory survives it, whereas Google redirects the page away and the magic link opens a new tab.
  // (Since the photo draft moved into IndexedDB the redirect brings the photos back too, within the
  // draft's TTL and wherever the browser allows IndexedDB — but never a video, which is not kept.)
  const aiGateNote = t('Trợ giúp AI miễn phí khi có tài khoản. Mẹo: đăng nhập bằng mã qua email để giữ ảnh trên trang này.', 'AI help is free with an account. Tip: sign in with an email code to keep your photos on this page.')
  // sell-14: the email carries a LINK by default and a CODE only when "Use a code" is chosen
  // (api/auth/email-link sends one or the other, never both), so the tip names that choice rather than
  // promising a code that is not in the inbox. Until O-33 ships this is the advice that keeps the tab.
  // Since 2026-12-22 the window shows the finished listing instead (SignInContext.publish), and the photos survive a Google
  // round trip (IndexedDB, below) — so the tip is only for the one thing that does not: a video.
  const videoGateNote = t('Đăng nhập có thể làm mất video. Chọn “Dùng mã qua email” để giữ lại.', 'Signing in can drop your video. Choose “Use a code” to keep it.')

  // The photo fill under the photos (post-wizard-start.tsx): the question, the wait, or what it did. `fillWrote` is the form
  // before and after it, for its Undo; `priceFirst` puts price and area right under the photos, the two things left to say.
  const [fill, setFill] = useState<PhotoFillState | null>(null)
  const [fillWrote, setFillWrote] = useState<{ before: FormSnap; after: FormSnap; cover?: File } | null>(null)
  const [priceFirst, setPriceFirst] = useState(false)
  /** The question came from a tap on "Autofill from photo", not from the photo itself: the yes runs that tap. */
  const [askedByTap, setAskedByTap] = useState(false)
  // The start screen's "More…": the whole form, as it was. And whether this is a store app with its own camera tile, which
  // the start screen's one button would hide (resolved after mount, as MediaSection does).
  const [startOpen, setStartOpen] = useState(wholeForm)
  const [nativeCamera, setNativeCamera] = useState(false)
  useEffect(() => { setNativeCamera(nativePhotoCaptureAvailable()) }, [])
  const autoTried = useRef(false)
  const fillRun = useRef<AbortController | null>(null)
  /** A fresh form has not been filled from a photo. */
  const resetFill = () => { fillRun.current?.abort(); setFill(null); setAskedByTap(false); setFillWrote(null); setPriceFirst(false); setStartOpen(wholeForm); autoTried.current = false }

  // ✨ Autofill category/subcategory/type/condition/title/description from the cover photo. `auto` = the first photo filling
  // the form by itself (the effect below): it only ever writes into EMPTY fields, says nothing when it cannot, and leaves the
  // button for a second try. A guest may use it a few times a day (ai-guard.ts aiGuardOrGuest); past that, sign-in is asked.
  const autofillFromPhoto = async (auto = false) => {
    const coverFile = photos[0]?.file
    if (!coverFile || aiBusy) return
    // The store apps' notice is answered per account, so a guest there signs in first (their photo is never sent unasked).
    if (!user && aiConsentAskFirst()) { if (!auto) openSignIn({ note: aiGateNote }); return }
    // The first tap on the web asks the same one question (who receives the photo), unless it was answered; editing is a member's
    // own listing, as before.
    if (!auto && !edit && !aiConsentAskFirst() && readPhotoFill() === null) { setAskedByTap(true); setFill('ask'); return }
    // ⛔ A TAP HERE IS A YES FOR THIS PHOTO ONLY: it never answers the standing question (photo-fill.ts), least of all after a "No thanks".
    setAiBusy('photo')
    // ⚠️ App Store gate `app-ai-notice` (src/lib/ai-consent.ts): in the apps, ask before the cover photo goes to Google
    // (Gemini). "Not now" ⇒ nothing is sent; the seller fills the form in. Gate off ⇒ no await — exactly as before.
    // ⚠️ BUSY FIRST, THEN THE QUESTION (codex, review): with the busy flag set after the await, a second tap before the
    // notice appeared started a second wait, and "Allow" released both — two Google calls.
    if (aiConsentNeeded('listing', user?.id) && !(await askAiConsent('listing', { userId: user?.id }))) { setAiBusy(null); return }
    // An untouched form shows only price and area while the photo is read; one the seller has started on stays as it is.
    const f = latestForm.current
    if (auto) { setFill('busy'); if (!f.categorySlug && !f.title.trim() && !f.description.trim() && !document.activeElement?.matches('input:not([type="file"]), textarea')) setPriceFirst(true) }
    // A stalled connection must not hold the form: the automatic fill gives up and the button stays.
    const stop = new AbortController()
    fillRun.current = stop
    const readCover = cover
    const timer = auto ? setTimeout(() => stop.abort(), 20_000) : undefined
    let filled = false
    let filedAs = ''
    try {
      const fd = new FormData()
      fd.append('file', coverFile)
      fd.append('lang', lang)
      const res = await fetch('/api/ai/classify', { method: 'POST', body: fd, signal: stop.signal })
      if (!res.ok) {
        if (auto) return
        const body = await res.json().catch(() => ({}))
        if (!user && body.error === 'auth_required') { openSignIn({ note: aiGateNote }); return }
        if (['decode_failed', 'no_file', 'empty_file', 'too_big'].includes(body.error)) {
          toast.error(t('Không đọc được ảnh này — thử ảnh JPG/PNG.', "Couldn't read that photo — try a JPG or PNG."))
          return
        }
        toast.error(aiErrMsg(body.error, res.status))
        return
      }
      const d = await res.json()
      // Another cover, or a form started over, while this one was read: its answer describes something else.
      if (stop.signal.aborted || latestCover.current !== readCover) return
      if (d.unclear) {
        if (auto) return
        toast.error(t('Chưa thấy rõ sản phẩm — chụp cận cảnh chỉ riêng món đồ.', "Couldn't spot a clear product — take a close photo of just the item."))
        return
      }
      // ⛔ EDITING A RENTAL, THE PHOTO IS READ AS THE RENTAL IT IS. The classifier answers in SALE terms — it files a
      // rentable item under Vehicles/Property (SALE_TO_RENT) — so a photo of the listed bike read as vehicles/motorbike,
      // and the guard below told the seller it was "a different category". Mapped across, it is this listing's own
      // category: what carries over is the subcategory and, for a vehicle, the brand and model. The sale specifics and
      // condition do not — Rentals asks other questions (switchIntent resets them the same way) — so the seller's own
      // rental answers stay exactly as they are. ONLY onto the same kind of rental, or one with no kind yet: a photo read
      // as a motorbike must not re-file a bicycle rental (its answers would then sit under the wrong kind — review); that
      // stays "a different category" below.
      const mapped: string | undefined = edit?.categorySlug === 'rentals' && d.categorySlug ? SALE_TO_RENT[d.categorySlug]?.[d.subcategorySlug] : undefined
      const currentSub = latestForm.current.subcategorySlug
      const rentalSub = mapped && (!currentSub || currentSub === mapped) ? mapped : undefined
      if (rentalSub) {
        const vehicle = VEHICLE_RENTAL_SUBS.has(rentalSub)
        Object.assign(d, { categorySlug: 'rentals', subcategorySlug: rentalSub, attributes: undefined, condition: undefined, listingType: undefined },
          vehicle ? {} : { brand: undefined, model: undefined, brandUncertain: undefined })
      }
      // ⛔ BY ITSELF IT NEVER FILES A HOME, A JOB OR A SERVICE: a room's photo reads as a flat FOR SALE, and a landlord would publish
      // that. The category question comes back instead, and the seller says which.
      if (auto && d.categorySlug && !fillsFromPhoto(d.categorySlug)) return
      // Moving sale is a reason to sell, not a kind of thing, so the reader is never offered it: a post filed there stays there.
      if (latestForm.current.categorySlug === 'moving-sale' && d.categorySlug) Object.assign(d, { categorySlug: 'moving-sale', subcategorySlug: latestForm.current.subcategorySlug || undefined, attributes: undefined })
      // ⛔ EDITING, THE CATEGORY IS FIXED — the pill says "fixed when editing", and the save keeps the listing's own
      // (core/listings.ts drops a subcategory from another category). A photo read as ANOTHER category fills nothing:
      // its subcategory, specifics and brand belong to that category, and the pill would show a category the save
      // never applies. Said, so the tap is not silently ignored (Emil audit follow-up).
      if (edit && d.categorySlug && d.categorySlug !== edit.categorySlug) {
        subtleToast(t('Ảnh này có vẻ thuộc danh mục khác. Khi sửa tin, danh mục không đổi được, nên chưa có gì được điền.', 'This photo looks like a different category. The category can’t change while editing, so nothing was filled in.'))
        return
      }
      if (d.categorySlug) {
        // AI must not pick a subcategory this edition does not offer for new posts (O-34: a visa run on eno.vn) — nor either
        // licence aisle (e-Visa, Legal & permits — owner 2026-10-14): a photo's GUESS never files a post where it would
        // wait for a licence check and be asked for the provider's values; only the seller's own pick does (Opus #7). A post
        // whose words read as an aisle is asked for that pick before Publish instead (`licenceGuess` below).
        const aiSubOk = !!d.subcategorySlug && isPostableSubcategory(d.categorySlug, d.subcategorySlug, IS_MARKETPLACE)
          && !isLicenceCheckSlot(d.categorySlug, d.subcategorySlug)
        // ⚠️ IT OVERWRITES WHAT THE SELLER HAD CHOSEN — the category, its specifics (ranges are wiped outright),
        // condition, brand, model — so it comes with an Undo whenever something they had is replaced, as a manual
        // category change already does (offerCategoryUndo). Emil-skills audit, missing confirmations.
        //  · the "before" is the form AS IT IS NOW (latestForm), not as it was at the tap — the seller may have kept
        //    editing while the photo was read;
        //  · the toast only when something they had actually changes (a re-read that lands on the same answers,
        //    or a first fill of an empty form, has nothing to undo);
        //  · Undo is all-or-nothing, and only while the form is still exactly as autofill left it: any edit since
        //    is the seller's newer word, and putting back half a snapshot would pair one category with another's
        //    specifics (review, 2026-10-07). The title is filled only when empty, so it is never lost.
        const snap = latestForm.current
        // ⛔ A FORM ALREADY IN A LICENCE AISLE KEEPS IT through a photo fill of the same category, and keeps its two values
        // (Opus #7): the seller picked the aisle and typed them, and a photo read as "cleaning" must neither move the post
        // out of the check nor wipe a licence number. The AI's own answers are taken only where the kept aisle asks them
        // (the subcategory change's one rule), and the licence keys never from the AI — only the seller's typing writes those.
        const keepAisle = isLicenceCheckSlot(snap.categorySlug, snap.subcategorySlug) && d.categorySlug === snap.categorySlug
        const aiAttrs: Record<string, string> = d.attributes && typeof d.attributes === 'object' ? withoutProviderKeys(d.attributes) : {}
        // …nor a hiring post's apply-by day (apply-by.ts): no photo says when applications close, so the seller's own day stays
        // through a fill that keeps the post in Jobs.
        const keptApplyBy: Record<string, string> = d.categorySlug === 'jobs' && snap.attrs[APPLY_BY_KEY] ? { [APPLY_BY_KEY]: snap.attrs[APPLY_BY_KEY] } : {}
        // By itself, the fill never moves a post the seller has already filed, and never replaces an answer: their category
        // stays with everything under it, and only a title and a description they have not written are added.
        const keepFiled = auto && !!snap.categorySlug && (d.categorySlug !== snap.categorySlug || !!snap.subcategorySlug || snap.listingType !== 'sell' || Object.values(snap.attrs).some(Boolean) || Object.values(snap.ranges).some((v) => v != null) || !!snap.condition || !!snap.brand || !!snap.model)
        const description = typeof d.description === 'string' && !snap.description.trim() ? d.description : snap.description
        const words = { title: d.title && !snap.title.trim() ? (d.title as string) : snap.title, description }
        const next: FormSnap = keepFiled ? { ...snap, ...words } : {
          ...snap,
          categorySlug: d.categorySlug as string,
          subcategorySlug: keepAisle ? snap.subcategorySlug : aiSubOk ? (d.subcategorySlug as string) : '',
          attrs: rentalSub ? snap.attrs
            : keepAisle
              ? {
                ...subcategoryChangeReset({ categorySlug: snap.categorySlug, attrs: aiAttrs, ranges: {}, condition: '', brand: '', model: '' }, snap.subcategorySlug, { brandShown: false }).attrs,
                ...Object.fromEntries(PROVIDER_LICENCE_KEYS.filter((k) => snap.attrs[k]).map((k) => [k, snap.attrs[k]])),
              }
              : { ...aiAttrs, ...keptApplyBy },
          ranges: rentalSub ? snap.ranges : {},
          // Editing, autofill never switches the listing type: the type chips are the seller's (a photo must not quietly
          // turn a sale into a wanted ad), and the sale/rent switch is create-only.
          listingType: edit || (auto && snap.listingType !== 'sell') ? snap.listingType : d.listingType || snap.listingType,
          condition: d.condition || snap.condition,
          brand: d.brand || snap.brand, // AI auto-selects the brand ONLY when confident
          model: d.model || snap.model,
          ...words,
        }
        // Anything the seller had chosen — the listing type included ("buy", a wanted ad, before any category).
        const hadAnswers = !!snap.categorySlug || Object.keys(snap.attrs).length > 0 || Object.keys(snap.ranges).length > 0 || !!snap.condition || !!snap.brand || !!snap.model || snap.listingType !== 'sell'
        // Written: only what the AI provides — never a field copied back from the snapshot, which could be a
        // keystroke behind the field (a value the seller typed in the same frame would be overwritten).
        setCategorySlug(next.categorySlug)
        setSubcategorySlug(next.subcategorySlug)
        setAttrs(next.attrs)
        setRanges(next.ranges)
        if (!keepFiled) {
          if (d.listingType && !edit) setListingType(next.listingType)
          if (d.condition) setCondition(d.condition)
          if (d.brand) setBrand(d.brand)
          if (d.model) setModel(d.model)
        }
        if (next.title !== snap.title) setTitle(next.title)
        // The description too (owner, 2026-12-22, question 52 — until then autofill left it alone): only an empty one, and only
        // what the photo shows; the seller reads it before Publish, and "Polish with AI" still works on their own words.
        if (next.description !== snap.description) setDescription(next.description)
        if (auto) {
          filled = !sameForm(snap, next)
          filedAs = next.categorySlug
          if (filled) setFillWrote({ before: snap, after: next, cover: readCover })
        } else if (hadAnswers && !sameForm(snap, next)) {
          toast(t('Đã điền từ ảnh — các lựa chọn trước đó đã được thay', 'Filled in from your photo — your earlier choices were replaced'), {
            id: 'pw-autofill-undo',
            duration: 6000,
            action: {
              label: t('Hoàn tác', 'Undo'),
              onClick: () => {
                if (!sameForm(latestForm.current, next)) return // edited since: the seller's newer word stands
                putBack(snap)
              },
            },
          })
        }
        // Couldn't confirm the brand → ask for a clearer logo photo rather than
        // filling a wrong guess. Non-blocking; the rest is already filled.
        if (d.brandUncertain && !auto) {
          subtleToast(t('Chưa chắc thương hiệu — thêm ảnh rõ logo/nhãn để nhận diện chính xác.', 'Not sure of the brand — add a clear photo of the logo/label so we can identify it.'))
        }
      } else if (!auto) {
        toast.error(t('Không nhận diện được — chọn danh mục thủ công', "Couldn't read the photo — pick a category"))
      }
    } catch {
      if (!auto && !stop.signal.aborted) toast.error(t('Không thể dùng AI lúc này', 'AI is unavailable right now'))
    } finally {
      clearTimeout(timer)
      setAiBusy(null)
      if (auto) {
        setFill(filled ? 'done' : null)
        // Nothing filled: the category question comes back above price. A vehicle: sale or rent is asked before the price, as a day's
        // rent typed there would go out as the price of the bike. Neither moves the form under a seller already in those fields.
        if ((!filled || filedAs === 'vehicles') && !document.activeElement?.closest('#pw-price, #pw-location, [role="dialog"]')) setPriceFirst(false)
      }
    }
  }
  /** Every field the photo fill writes, as they were. */
  const putBack = (s: FormSnap) => {
    setCategorySlug(s.categorySlug); setSubcategorySlug(s.subcategorySlug); setListingType(s.listingType)
    setAttrs(s.attrs); setRanges(s.ranges); setCondition(s.condition); setBrand(s.brand); setModel(s.model)
    setTitle(s.title); setDescription(s.description)
  }

  // ✨ Polish the description into professional copy (keeps the facts, your language).
  const polishDescription = async () => {
    if (!user) { openSignIn({ note: aiGateNote }); return } // AI burns paid credits — members only
    if (description.trim().length < 3 || aiBusy) return
    setAiBusy('desc')
    // ⚠️ App Store gate `app-ai-notice`: the same question before the description goes to Google (Gemini) — one answer
    // covers both buttons (one family, src/lib/ai-consent.ts). Busy first, as above. Gate off ⇒ no await.
    if (aiConsentNeeded('listing', user.id) && !(await askAiConsent('listing', { userId: user.id }))) { setAiBusy(null); return }
    try {
      const res = await fetch('/api/ai/rephrase', {
        method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ text: description, lang }),
      })
      if (!res.ok) {
        const body = await res.json().catch(() => ({}))
        toast.error(aiErrMsg(body.error, res.status))
        return
      }
      const d = await res.json()
      // ⚠️ IT REPLACES THE SELLER'S OWN WORDS, so it comes with an Undo (Emil-skills audit, missing confirmations).
      // The text sent is the text replaced: the field is read-only while the request runs (below), so nothing typed
      // in the meantime is lost.
      if (d.text) {
        const before = description
        setDescription(d.text)
        // Only while the text is still the AI's: an edit since is the seller's newer word, and Undo leaves it alone.
        toast(t('Đã chỉnh mô tả bằng AI', 'Description polished with AI'), {
          id: 'pw-polish-undo',
          duration: 6000,
          action: { label: t('Hoàn tác', 'Undo'), onClick: () => setDescription((cur) => (cur === d.text ? before : cur)) },
        })
      }
    } catch {
      toast.error(t('Không thể dùng AI lúc này', 'AI is unavailable right now'))
    } finally {
      setAiBusy(null)
    }
  }
  // Specific AI failure messages — so "AI unavailable" no longer hides the real
  // cause (most often: not signed in on this device, or rate-limited).
  const aiErrMsg = (error?: string, status?: number) => {
    if (error === 'auth_required' || status === 401) return t('Đăng nhập để dùng AI', 'Sign in to use AI')
    if (error === 'rate_limited' || status === 429) return t('Bạn dùng AI hơi nhiều — thử lại sau ít phút', 'Too many AI requests — try again in a few minutes')
    return t('Không thể dùng AI lúc này', 'AI is unavailable right now')
  }
  const [error, setError] = useState('')
  // The one next step an identity refusal offers (verify / sign in) — rendered as a button beside
  // the error. Null for every other refusal, which the seller fixes in the form itself.
  const [errorAction, setErrorAction] = useState<'verify' | 'sign_in' | null>(null)
  // The words the job-text screen refused and the field they are in (2026-10-18 — the server's `detail`): shown under that
  // field while it still holds them, so the poster sees exactly what to take out or reword (titleNote / descNote below).
  const [jobTextHit, setJobTextHit] = useState<{ field: string; snippet: string } | null>(null)
  // The title or the description holds contact details: the field says WHAT, and "Remove it for me" can take it out
  // (contactNoteFor / contactFix below). Set as soon as the seller LEAVES a field that holds them (checkContact, 2026-12-14:
  // it waited for a refused Publish tap, the commonest refusal of all), and by that refusal. Cleared with the form (discard,
  // "Post another").
  const [contactFlagged, setContactFlagged] = useState(false)
  // The refusal a seller chose to report ("Problem posting? Tell us", owner 2026-11-30): set when they open the form under the
  // error, and sent with their words, so the form keeps saying what they saw after the error itself changes or clears.
  const [reportFor, setReportFor] = useState<string | null>(null)
  const [categorySlug, setCategorySlug] = useState(edit?.categorySlug ?? '')
  const [subcategorySlug, setSubcategorySlug] = useState(edit?.subcategorySlug ?? '')
  const [listingType, setListingType] = useState(edit?.listingType ?? 'sell')
  const [attrs, setAttrs] = useState<Record<string, string>>(() => initAttrsFromEdit(edit))
  // The clock a job's apply-by window is read from (apply-by.ts), taken once after mount: the server render and the
  // hydrating client must not disagree across midnight in Saigon, and render stays pure. Until then a well-formed day passes
  // (applyByOk) and the date field carries no min/max. A form left open past midnight is a day behind — the server's check,
  // the same window, is the backstop.
  const [applyByNow, setApplyByNow] = useState<number | null>(null)
  useEffect(() => { setApplyByNow(Date.now()) }, [])
  // Precise numeric specs (range facets: year/mileage/engine) → keyed by facet key.
  const [ranges, setRanges] = useState<Record<string, number | null>>(() => initRangesFromEdit(edit))
  const [title, setTitle] = useState(edit?.title ?? '')
  const [description, setDescription] = useState(edit?.description ?? '')
  const [price, setPrice] = useState(edit ? String(edit.price) : '')
  // ⛔ A new ad starts at a FIXED price; the seller opens it to offers (owner, 2026-12-22: "make all non negotiable by
  // default so uploader can choose"). The server's fallback is the same (core/listings.ts, core/bulk.ts).
  const [negotiable, setNegotiable] = useState(edit?.negotiable ?? false)
  // Urgent sale ("Bán gấp") — server-gated (7-day window, re-arm cooldown, 2/seller).
  const [urgent, setUrgent] = useState(edit?.urgent ?? false)
  const [condition, setCondition] = useState(edit?.condition ?? '')
  const [brand, setBrand] = useState(edit?.brand ?? '')
  const [model, setModel] = useState(edit?.model ?? '')
  // The form's latest committed values, for the AI Undos (autofillFromPhoto, polishDescription): what autofill overwrites and what its Undo checks
  // are read when they happen, not from the render that started the request (the seller can keep editing while
  // it runs). Kept by an effect, never written during render.
  const latestForm = useRef<FormSnap>({ categorySlug, subcategorySlug, listingType, attrs, ranges, condition, brand, model, title, description })
  // ⚠️ AN AI UNDO CHECKS AT THE TAP, AND THAT IS ALL: it reverts only while the form is still exactly as the AI left
  // it, otherwise it does nothing (for at most its toast's 6s). A tracker that took the Undo down the moment the
  // form moved was tried, and each review round found a new way two Undos sharing it interleaved (review,
  // 2026-10-07) — the bounded no-op is the simpler contract.
  useEffect(() => { latestForm.current = { categorySlug, subcategorySlug, listingType, attrs, ranges, condition, brand, model, title, description } })

  // Brand suggestions: the catalogue's top brands overall, led by the brands that actually have live
  // listings in the chosen subcategory. Slugs are kept so a typed brand can be matched to its models.
  const [globalBrands, setGlobalBrands] = useState<{ name: string; slug: string }[]>([])
  const [scopedBrands, setScopedBrands] = useState<{ name: string; slug: string }[]>([])
  const [modelItems, setModelItems] = useState<string[]>([])
  // Controlled so a model field with nothing to suggest never opens an empty popup (and its scrim).
  const [modelOpen, setModelOpen] = useState(false)
  // Category picker collapse (W-CATWIPE): once chosen, the 16-chip grid folds into a one-line summary
  // with a Change button, so the next question is in view instead of seven rows further down.
  const [catExpanded, setCatExpanded] = useState(false)
  // "More…" in the category grid: the shelves no browse surface links (orderPostCategories) stay postable
  // but wait behind one chip.
  const [moreCatsOpen, setMoreCatsOpen] = useState(false)
  // The subcategory suggestion the seller waved away (×) — not offered again for that slug.
  const [dismissedSuggestion, setDismissedSuggestion] = useState('')
  const changeCatRef = useRef<HTMLButtonElement>(null)
  const [areaOpen, setAreaOpen] = useState(false)
  // The map to pin the exact spot on (owner 2026-12-10, a seller: "let sellers set the location"), opened from the area panel.
  const [pinOpen, setPinOpen] = useState(false)
  // The place before a pin emptied it: a pin dropped clears the city and ward until the map names the spot, so "Remove pin"
  // during that lookup puts this back rather than leaving the form with no place (Opus gate).
  const placeBeforePin = useRef<{ province: Geo | null; ward: Geo | null }>({ province: null, ward: null })
  const areaBtnRef = useRef<HTMLButtonElement>(null)
  // Seeded from the edit page's resolved units (real codes) — a code-less seed opened the picker on Ho Chi Minh City and an
  // untouched Apply moved the listing there (sweep, 2026-10-22). A name that matched no unit keeps its code-less seed.
  const [province, setProvince] = useState<Geo | null>(edit?.area?.province ?? (edit?.city ? { code: '', name: edit.city, nameEn: edit.city } : null))
  const [ward, setWard] = useState<Geo | null>(edit?.area?.ward ?? (edit?.district ? { code: '', name: edit.district, nameEn: edit.district } : null))
  // hasRealCoords, not `!= null`: a listing stored at (0,0) would otherwise reopen the
  // editor with its pin dropped in the Atlantic, and re-saving would persist that.
  const [nearby, setNearby] = useState<Nearby | null>(hasRealCoords(edit?.lat, edit?.lng) ? { lat: edit!.lat as number, lng: edit!.lng as number, radiusKm: 5 } : null)
  const [locating, setLocating] = useState(false)
  // Quick "use my current location": geolocate → reverse-geocode → set the precise pin
  // (lat/lng) + the province/ward for display + submit. No dropdown needed.
  const locReq = useRef(0) // generation guard: only the LATEST locate (or a manual pick) applies.
  const useMyLocation = () => {
    if (!('geolocation' in navigator)) { toast.error(t('Thiết bị không hỗ trợ định vị.', 'Location not available on this device.')); return }
    setLocating(true)
    const reqId = ++locReq.current
    navigator.geolocation.getCurrentPosition(
      async (pos) => {
        const lat = pos.coords.latitude, lng = pos.coords.longitude
        setNearby({ lat, lng, radiusKm: 5 }) // pin first — kept even if the address lookup fails
        try {
          const r = await fetch(`/api/reverse-geocode?lat=${lat}&lng=${lng}&lang=${lang}`)
          const d = r.ok ? await r.json().catch(() => ({})) : {}
          if (!d.province) return
          // Resolve the geocoder's display NAMES to REAL /api/geo codes so the picked province/ward
          // carry a truthy `code`. With `code:''` (the old behaviour) AreaFilter re-syncs to
          // `province?.code || HCMC` when reopened — an empty code falls back to Ho Chi Minh City and
          // "Apply" then silently OVERWRITES the geolocated area. Ward is matched from `wardCandidates`
          // (the precise top result often omits the official ward) against the 2025 ward list.
          const cands: string[] = Array.isArray(d.wardCandidates) && d.wardCandidates.length ? d.wardCandidates : (d.ward ? [d.ward] : [])
          const provs = await fetch('/api/geo?type=provinces').then((res) => res.json()).then((j) => j.provinces || []).catch(() => [])
          const p = findUnit(provs, d.province)
          let prov: Geo
          let ward: Geo | null
          if (p) {
            prov = { code: p.code, name: p.name, nameEn: p.nameEn }
            const wl = await fetch(`/api/geo?type=wards&province=${p.code}`).then((res) => res.json()).then((j) => j.wards || []).catch(() => [])
            let picked: Geo | null = null
            for (const c of cands) { const w = findUnit(wl, c); if (w) { picked = { code: w.code, name: w.name, nameEn: w.nameEn }; break } }
            // No dataset match (or the wards fetch failed) → keep the raw ward NAME rather than
            // dropping it, so the listing still records the precise ward for display + submit.
            ward = picked || (d.ward ? { code: '', name: d.ward, nameEn: d.ward } : null)
          } else {
            // Province name not in our dataset (rare, e.g. a non-standard geocoder label) — keep the
            // raw names as a display/submit fallback rather than dropping the result entirely.
            prov = { code: '', name: d.province, nameEn: d.province }
            ward = d.ward ? { code: '', name: d.ward, nameEn: d.ward } : null
          }
          // Apply only if still the latest request — a second locate OR a manual pick in the picker
          // (its onApply bumps locReq) supersedes these seconds-long awaits and must not be clobbered.
          if (reqId !== locReq.current) return
          setProvince(prov); setWard(ward)
        } catch {
          /* pin already set above; the address lookup failed — leave province/ward untouched */
        } finally {
          if (reqId === locReq.current) setLocating(false)
        }
      },
      () => {
        // Gen-guarded like the success path: an OLD locate's error must not clear the
        // spinner (or toast) over a NEWER locate that is still running.
        if (reqId !== locReq.current) return
        setLocating(false); toast.error(t('Không lấy được vị trí. Hãy cho phép truy cập vị trí và thử lại.', 'Could not get your location. Allow location access and try again.'))
      },
      { enableHighAccuracy: true, timeout: 10000, maximumAge: 60000 },
    )
  }
  // Photos + video — state, add/remove/reorder, blob-URL lifecycle, and the
  // submit-time upload + transcode-poll resolvers, all moved VERBATIM into
  // usePostMedia (src/hooks/use-post-media.ts). The wizard reads `photos` (cover
  // for AI autofill + preview, count for the publish checks) and calls the two
  // resolvers in submit(); everything else feeds <MediaSection> as one bundle.
  const media = usePostMedia({ edit, t })
  const { photos, uploadPhotos, resolveVideoUrl, video: mediaVideo } = media
  /** The cover as picked: cropping it, or taking the full photo back, is still the same photo. */
  const coverOf = (p?: { file?: File; original?: File }) => p?.original ?? p?.file
  const cover = coverOf(photos[0])
  const latestCover = useRef(cover)
  useEffect(() => { latestCover.current = cover })
  /**
   * THE FIRST PHOTO FILLS THE FORM (owner, 2026-12-22, hub question 52). Once per form, for a photo picked here — never a
   * restored draft's — and only on the shelves a photo can tell (photo-fill.ts). On the web it asks once per device
   * (PhotoFillNote); in the store apps the answer is the account's own (ai-consent.ts), so a guest there keeps the button.
   */
  const firstFile = photos[0]?.file
  useEffect(() => {
    if (edit || !aiEnabled || !firstFile || authLoading || autoTried.current || !media.wasPicked(firstFile)) return
    if (categorySlug && !fillsFromPhoto(categorySlug)) return
    autoTried.current = true
    if (title.trim() && description.trim()) return
    if (aiConsentAskFirst()) {
      if (user && readAiConsent('listing', user.id) !== 'off') void autofillFromPhoto(true)
      return
    }
    const answer = readPhotoFill()
    if (answer === 'on') void autofillFromPhoto(true)
    else if (answer === null) setFill('ask')
    // The photo is the event; the rest is read as it stands when it lands.
  }, [firstFile, authLoading])
  const [contactName, setContactName] = useState('')
  const [contactPhone, setContactPhone] = useState('')
  const [postingAs, setPostingAs] = useState<string | null>(null)
  // The signed-in account's storefront (/api/me `sellerId`) — read only to know a LICENCE-WHITELISTED poster (src/lib/
  // licence-whitelist.ts, owner 2026-10-15) is not asked for the provider's values; the server decides on its own read.
  const [mySellerId, setMySellerId] = useState<string | null>(null)
  // Whose account the contact fields above were filled for (the /api/me effect). See the note there.
  const contactOwner = useRef<string | null | undefined>(undefined)
  // ⚠️ "LOADED" IS PER USER, NOT ONCE PER MOUNT. A guest's /api/me answers `{ user: null }` and used to
  // flip a plain boolean true for good — so after an in-dialog sign-in the form believed the profile
  // had arrived while name and phone were still '' for a round trip, and a Publish tap in that window
  // jumped onto a shimmering Contact section. Stamped with the user it answered for, it is true only
  // when that answer is about whoever is signed in NOW.
  // `known`: the account actually ANSWERED. False after a timeout or a failed read — the profile then
  // counts as loaded with an UNKNOWN contact (see the /api/me effect).
  const [me, setMe] = useState<{ for: string | null; known: boolean } | undefined>(undefined)
  const meLoaded = me !== undefined && me.for === (user?.id ?? null)
  const meKnown = meLoaded && me?.known === true
  /**
   * RESUME AFTER SIGN-IN (sell-04). Set when Publish meets the guest gate; written into the
   * 'eno-listing-draft' JSON by the autosave below, because a ref cannot survive the full-page Google
   * round trip (/auth/google/start). ⛔ IT NEVER PUBLISHES BY ITSELF: it only offers a one-tap
   * "Publish now" (auto-submit is owner decision C26), and it is honoured only when it is under
   * PUBLISH_INTENT_TTL_MS old AND the page load is a sign-in return (`?resume=publish`, the `next` the
   * gate hands the sign-in dialog) — or, within one mount, an in-dialog sign-in. Cleared on success,
   * Exit, Discard, the moment its banner is used, when the sign-in dialog is CLOSED without signing in
   * (SignInContext.onDismiss), and at PUBLISH_INTENT_TTL_MS within this page load too (a timer below).
   */
  const [publishIntentAt, setPublishIntentAt] = useState<number | null>(null)

  // `data-post-done` on <html> while the SUCCESS screen is up. header.tsx hides its orange Post button
  // on the post flow's own pages from the pathname, at render time, so the server HTML already omits it
  // (an effect-driven hide shifted the header ~105px after hydration — review, 2026-09-29); this lets
  // it back where posting another IS the next step. Written only after a user's Publish, never on load.
  // A subject-position hook rather than a `body:has(…)` selector (see the note in header.tsx).
  // A LAYOUT effect since the phone task bar (owner-approved 2026-11-16; `post-bar` in globals.css): the same attribute
  // brings the whole header back on a phone, and it has to land before the success screen's first paint, or that frame
  // shows the screen with neither the bar nor the header over it.
  useLayoutEffect(() => {
    if (!submitted) return
    const root = document.documentElement
    root.setAttribute('data-post-done', '')
    return () => root.removeAttribute('data-post-done')
  }, [submitted])

  // ── Draft autosave (new listings only). Crash insurance, not a drafts feature:
  // restores only within a short window (industry norm — protect against accidental
  // close, don't resurrect stale intent), and only when real typing happened. A
  // category tap alone is not a draft; anything older than the TTL is silently
  // deleted. The TEXT lives in localStorage; the PHOTOS live in IndexedDB
  // (src/lib/post-draft-photos.ts), because a File cannot be serialised into
  // localStorage and the Google sign-in at Publish is a full-page redirect that used
  // to throw every photo away. The video is not kept (up to 50MB). ──
  const DRAFT_TTL_MS = 15 * 60_000
  const draftHydrated = useRef(false)
  // Which text draft the saved photos belong to. The text draft's savedAt is the ONE TTL clock for
  // both halves: it is refreshed on every keystroke, while the photos (the first section) are often
  // not touched again — timed on their own clock they expired under a seller who was still writing.
  // Adopted from a restored draft, minted fresh otherwise. Not a secret, so no crypto.
  const draftId = useRef('')
  // ⚠️ LOAD-BEARING, AND IT IS A SEPARATE FLAG FROM draftHydrated ON PURPOSE. The photo save effect
  // below clears IndexedDB whenever `photos` is empty — which it is on the very first render, before
  // the async load has even resolved. Without this gate that first render deletes the draft it is
  // about to restore. It flips only once the load has settled (or there was nothing to load).
  // STATE, not a ref: flipping it must re-run the save effect, so photos the seller added while the
  // load was in flight (which restorePhotos leaves alone) are saved without waiting for the next edit.
  const [photosHydrated, setPhotosHydrated] = useState(false)
  // Photos the restored draft HAD but the seller has not got back yet. The text save below writes
  // `photoCount: photos.length`, and it runs on the render right after the restore — before the
  // async IndexedDB read lands, and for good when that read comes back empty (IndexedDB refused,
  // quota, a private window). Without this the rewritten draft said 0 photos, so the NEXT reload
  // said "Draft restored" and never asked for them again. Dropped once the seller has any photo.
  // A draft saved before `photoCount` existed carries 0 here: it is asked once, as it always was.
  const lostPhotoCount = useRef(0)
  // The moving-sale description "List another item" carried over (postAnother) — context, not a draft
  // until the seller changes something (draftHasContent).
  const carriedDescription = useRef('')
  // The inline "Draft restored" notice (DraftNotice) — set once the photo half of a restore has settled.
  const [draftNotice, setDraftNotice] = useState<{ photosKept: number; askPhotos: boolean } | null>(null)
  // A price CONFIRMED on the asking-price calculator (src/lib/price-handoff.ts, task 17). ⛔ Never written over a restored draft
  // without asking: mode 'ask' leaves the form alone until the seller chooses. Cleared from storage the moment it is applied or declined.
  const [handoffNotice, setHandoffNotice] = useState<{ mode: 'ask' | 'applied'; handoff: PriceHandoff } | null>(null)
  /** The hand-off's values into the form. A category this form does not offer drops the hand-off whole (never half a listing). */
  const handoffFits = (h: PriceHandoff): boolean => {
    const f = handoffFields(h)
    return isPostableCategory(f.categorySlug) && categories.some((c) => c.slug === f.categorySlug) && typesFor(f.categorySlug).includes('sell')
  }
  const applyHandoff = (h: PriceHandoff): boolean => {
    const f = handoffFields(h)
    if (!handoffFits(h)) return false
    const sub = f.subcategorySlug && isPostableSubcategory(f.categorySlug, f.subcategorySlug, IS_MARKETPLACE) ? f.subcategorySlug : ''
    const same = latestForm.current.categorySlug === f.categorySlug && latestForm.current.subcategorySlug === sub
    if (!same) { setAttrs({}); setRanges({}); setBrand(''); setModel('') }
    setCategorySlug(f.categorySlug); setSubcategorySlug(sub); setListingType('sell')
    setTitle(f.title); setPrice(f.price); setCondition(f.condition)
    // ⛔ The confirmed defects always land in the (editable) description. Callers hand this function an EMPTY form: replacing a draft
    // goes through startFreshFromHandoff, so item fields from one item never sit beside a description or photos of another.
    setDescription(f.defects)
    return true
  }
  useEffect(() => {
    if (edit) { draftHydrated.current = true; return }
    let restoredId = ''
    let hadPhotos = false
    let restoring = false
    try {
      const d = JSON.parse(localStorage.getItem('eno-listing-draft') || 'null')
      const meaningful = d && (d.title?.trim() || d.description?.trim() || d.price)
      const fresh = d && Date.now() - (d.savedAt || 0) < DRAFT_TTL_MS
      if (d && !(meaningful && fresh)) localStorage.removeItem('eno-listing-draft')
      if (d && meaningful && fresh) {
        restoring = true
        if (typeof d.draftId === 'string') restoredId = d.draftId
        hadPhotos = !(d.photoCount === 0)
        if (typeof d.photoCount === 'number' && d.photoCount > 0) lostPhotoCount.current = d.photoCount
        // ⛔ A DRAFT FROM BEFORE THE LICENCE AISLES (no `v: 2` — owner, 2026-10-14) comes back WITHOUT an aisle pick: it was
        // made before e-Visa and Legal & permits held a listing for a check and asked for the provider's values, so that
        // pick was never made knowing either. The seller picks again (and a title that reads as an aisle asks for it —
        // `licenceGuess`); the licence keys could not be in such a draft, and are dropped all the same.
        const legacyDraft = d.v !== 2
        if (d.categorySlug != null) setCategorySlug(d.categorySlug)
        if (d.subcategorySlug != null) setSubcategorySlug(legacyDraft && isLicenceCheckSlot(String(d.categorySlug ?? ''), d.subcategorySlug) ? '' : d.subcategorySlug)
        if (d.listingType) setListingType(d.listingType)
        if (d.attrs) setAttrs(legacyDraft ? withoutProviderKeys(d.attrs) : d.attrs)
        if (d.ranges) setRanges(d.ranges)
        if (d.title) setTitle(d.title)
        if (d.description) setDescription(d.description)
        if (d.price) setPrice(d.price)
        if (typeof d.negotiable === 'boolean') setNegotiable(d.negotiable)
        if (typeof d.urgent === 'boolean') setUrgent(d.urgent)
        if (d.condition) setCondition(d.condition)
        if (d.brand) setBrand(d.brand)
        if (d.model) setModel(d.model)
        if (d.province) setProvince(d.province)
        if (d.ward) setWard(d.ward)
        if (d.nearby) setNearby(d.nearby)
        // The resume intent rides with the draft, but only a sign-in RETURN may honour it, and never a
        // stale one. Anything else is dropped (the next autosave writes the draft without it).
        const at = d.publishIntent?.at
        const resuming = new URLSearchParams(window.location.search).get(RESUME_PARAM) === RESUME_PUBLISH
        if (resuming && typeof at === 'number' && Date.now() - at >= 0 && Date.now() - at < PUBLISH_INTENT_TTL_MS) setPublishIntentAt(at)
      }
    } catch {}
    // ⛔ A WAY IN WITH A CATEGORY (owner, 2026-10-14: /c/services' "Post your service" and every empty page's "Post a
    // listing" link to `/post?category=<slug>`): with no draft to resume, the form opens on that category — only a
    // POSTABLE one this page was handed (teachers never are), its first intent picked as a manual pick would. A draft
    // wins: the seller's own unfinished post is never replaced by a link.
    // Only the stand-alone /post page reads the address: an EMBEDDED wizard sits on someone else's URL (gate, 2026-10-14).
    if (!restoring && !embedded && !edit) {
      const wanted = new URLSearchParams(window.location.search).get('category')
      // Postable by the taxonomy's own rule as well as handed over by the page — the guard does not lean on the caller.
      if (wanted && isPostableCategory(wanted) && categories.some((c) => c.slug === wanted)) {
        setCategorySlug(wanted)
        setListingType(typesFor(wanted)[0])
      }
    }
    // Task 17: a price confirmed on the calculator. Only the stand-alone /post page, never an embedded gate or an edit. A restored
    // draft is never overwritten unasked; a hand-off that cannot be applied is dropped, and the form is the direct path as ever.
    const h = readHandoff(Date.now())
    if (!h) clearHandoff() // expired or unreadable: gone the next time the form opens, as /privacy says — embedded or with the control off too
    if (!embedded && !edit && PRICE_HANDOFF_ON()) {
      const plan = planHandoff(h, restoring)
      if (h && plan === 'apply') {
        if (applyHandoff(h)) setHandoffNotice({ mode: 'applied', handoff: h })
        clearHandoff()
      } else if (h && plan === 'ask') setHandoffNotice({ mode: 'ask', handoff: h })
    }
    // `?resume=publish` has done its job once read: a later reload of this tab is not a sign-in return.
    stripResumeParam()
    draftId.current = restoredId || `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
    draftHydrated.current = true
    if (!restoring) {
      // No text draft (none, stale, or only clicks) → no photo draft either: photos without the
      // listing they belong to are not a draft, and a stale set must not linger on the device.
      void clearDraftPhotos()
      setPhotosHydrated(true)
      return
    }
    // The notice waits for the photos so it can say which of the two happened, once — and it only
    // asks for photos back when the draft had some (`photoCount`; a draft saved before that field
    // existed is assumed to have had them, which is what the old toast always said).
    let live = true
    const restored = restoredId ? loadDraftPhotos(restoredId) : Promise.resolve(null)
    void restored.then((ph) => {
      if (!live) return
      if (ph?.length) media.restorePhotos(ph)
      setDraftNotice({ photosKept: Math.min(ph?.length ?? 0, 6), askPhotos: !ph?.length && hadPhotos })
    }).finally(() => { if (live) setPhotosHydrated(true) })
    return () => { live = false }
    // `media` and `t` are deliberately not dependencies: this runs once per mount, like the text
    // restore above it, and restorePhotos never overwrites photos the seller added meanwhile.
  }, [edit])
  // Photo half of the autosave. Debounced, because a crop or a reorder re-renders `photos` several
  // times in a row and each save writes every Blob again. Off once published: success clears the
  // draft, and a save still pending must not land after that clear and resurrect it.
  useEffect(() => {
    if (edit || !photosHydrated || submitted) return
    // The epoch is read NOW, not when the timer fires: a clear in between (sign-out elsewhere in the
    // app, publish) voids this save instead of letting it resurrect the photos.
    const since = draftPhotosEpoch()
    const id = setTimeout(() => {
      const fresh = photos.filter((p) => p.file)
      if (!fresh.length) void clearDraftPhotos()
      else void saveDraftPhotos(draftId.current, fresh.map((p) => ({ file: p.file!, original: p.original, square: p.square })), since)
    }, 400)
    return () => clearTimeout(id)
  }, [edit, photos, photosHydrated, submitted])
  useEffect(() => {
    // ⚠️ NOT ONCE PUBLISHED. Success removes the draft and clears `publishIntentAt` in the same pass,
    // and that change re-runs this effect while title/description/price are still in state — without
    // this guard it wrote the published listing straight back as a "draft" (a seller who tapped the
    // ordinary Publish button after a sign-in return got it restored on the next /post).
    if (edit || submitted || !draftHydrated.current) return
    try {
      // Only typed work is worth keeping — clicking around the form isn't, and neither is the moving-sale
      // context "List another item" carried over (post-wizard-payload.ts draftHasContent).
      if (!draftHasContent({ title, description, price }, carriedDescription.current)) {
        localStorage.removeItem('eno-listing-draft')
        return
      }
      if (photos.length) lostPhotoCount.current = 0
      // `publishIntent` is PART OF THE SHAPE, not a one-off write beside it: this effect rewrites the
      // whole draft on every keystroke, and a flag written anywhere else would be gone by the next one.
      // `v: 2` — the shape since the licence aisles (2026-10-14): a draft without it gives up an aisle pick on restore.
      localStorage.setItem('eno-listing-draft', JSON.stringify({ v: 2, savedAt: Date.now(), draftId: draftId.current, photoCount: photos.length || lostPhotoCount.current, categorySlug, subcategorySlug, listingType, attrs, ranges, title, description, price, negotiable, urgent, condition, brand, model, province, ward, nearby, ...(publishIntentAt ? { publishIntent: { at: publishIntentAt } } : {}) }))
    } catch {}
  }, [edit, submitted, photos.length, categorySlug, subcategorySlug, listingType, attrs, ranges, title, description, price, negotiable, urgent, condition, brand, model, province, ward, nearby, publishIntentAt])

  // Contact name + phone come from the ACCOUNT (not re-typed per post — a number is
  // unique per account). If the account is missing either, we prompt them to add it
  // in Settings first and block publishing.
  useEffect(() => {
    // Wait for auth to settle — firing during authLoading meant a throwaway fetch
    // (once while loading, again when `user` resolved) racing the real one.
    if (authLoading) return
    const ctrl = new AbortController()
    const forId = user?.id ?? null
    // ⛔ AN ACCOUNT SWITCH EMPTIES THE CONTACT FIRST (review, 2026-10-04). The fields hold whoever
    // answered last: had A's details loaded and B then signed in (or out), a failed or timed-out read for
    // B left A's name and phone in the form — and Publish would send them under B. They belong to one
    // account (`contactOwner`) and are cleared the moment the signed-in id changes, before B's answer;
    // the profile's "loaded/known" state is already stamped per user (`me`). A re-run for the SAME id
    // (a token refresh) keeps what the seller typed.
    if (contactOwner.current !== forId) {
      contactOwner.current = forId
      setContactName(''); setContactPhone(''); setPostingAs(null); setMySellerId(null)
    }
    // ⏱ NEVER WAIT FOREVER (review, 2026-10-04): a hung /api/me kept Publish on "Loading your details…"
    // with no way out. After ME_TIMEOUT_MS the read is abandoned and the profile counts as loaded with an
    // UNKNOWN contact: a new post falls back to the ordinary missing-field path (the seller types name and
    // phone), and an edit is not held up at all (its contact gate waits for a real answer — `checks`).
    let timedOut = false
    const timer = setTimeout(() => { timedOut = true; ctrl.abort() }, ME_TIMEOUT_MS)
    fetch('/api/me', { signal: ctrl.signal }).then((r) => r.json()).then((d) => {
      // An answer that lands after its read was abandoned, or for an account that is no longer the signed-in
      // one, is about nobody here: it must not fill the next account's contact (commit-gate review 2026-10-04).
      if (ctrl.signal.aborted || contactOwner.current !== forId) return
      const u = d.user
      if (u) {
        // publicSafeName masks an account name that IS contact info (an email typed into
        // the display-name field — /api/profile used to allow it because it only screened
        // for phone numbers). Seeding the raw value made the account unpublishable: the
        // publish gate rejected the name, but the error named the listing, which was clean.
        setContactName(publicSafeName(u.seller?.name || u.displayName || ''))
        setContactPhone(u.seller?.phone || u.phone || '')
        if (u.accountType === 'business') setPostingAs(u.businessName || u.seller?.name || null)
        setMySellerId(typeof u.sellerId === 'string' ? u.sellerId : null)
      }
      setMe({ for: forId, known: true })
    })
      // A failed read, or the timeout's own abort, is "loaded, contact unknown". An abort from the cleanup
      // (the user changed, the form unmounted) is not an answer about anyone, so it records nothing.
      .catch(() => { if (timedOut || !ctrl.signal.aborted) setMe({ for: forId, known: false }) })
      .finally(() => clearTimeout(timer))
    // re-runs when a guest signs in mid-wizard (draft-first posting) so the
    // account's name/phone land without a reload.
    return () => { clearTimeout(timer); ctrl.abort() }
  }, [user, authLoading])

  // Top brands for the Brand combobox (suggestions only — free text creates new brands).
  // Fetched once when the user lands on a brand-relevant category.
  useEffect(() => {
    if (!categoryHasBrand(categorySlug) || globalBrands.length) return
    fetch('/api/brands?limit=120')
      .then((r) => r.json())
      .then((d) => setGlobalBrands((d.brands || []).map((b: { name: string; slug: string }) => ({ name: b.name, slug: b.slug }))))
      .catch(() => {})
  }, [categorySlug, globalBrands.length])
  // ⚠️ THE GLOBAL LIST ALONE OFFERED CANON AND DELL FOR A PHONE. /api/brands already answers per
  // subcategory (live listings there, demand-ranked, edition-scoped), so those lead the list and the
  // global top-120 follows as the long tail — it is what keeps a thin catalogue (eno.forum, a new
  // subcategory) from offering nothing at all. Aborted on change so a slow answer for the previous
  // subcategory cannot land under the new one.
  useEffect(() => {
    setScopedBrands([])
    if (!categoryHasBrand(categorySlug) || !subcategorySlug) return
    const ctrl = new AbortController()
    const qs = new URLSearchParams({ category: categorySlug, subcategory: subcategorySlug, limit: '12' })
    fetch(`/api/brands?${qs}`, { signal: ctrl.signal })
      .then((r) => (r.ok ? r.json() : { brands: [] }))
      .then((d) => setScopedBrands((d.brands || []).map((b: { name: string; slug: string }) => ({ name: b.name, slug: b.slug }))))
      .catch(() => {})
    return () => ctrl.abort()
  }, [categorySlug, subcategorySlug])
  // One list for the combobox: scoped brands first, then the global tail, each name once.
  const brandItems = Array.from(new Set([...scopedBrands, ...globalBrands].map((b) => b.name)))
  // Model suggestions need a KNOWN brand (the models endpoint is keyed by slug): a typed brand that
  // matches a catalogue entry case-insensitively unlocks the models that brand actually has live here.
  const brandKey = brand.trim().toLowerCase()
  const brandSlug = brandKey ? [...scopedBrands, ...globalBrands].find((b) => b.name.toLowerCase() === brandKey)?.slug : undefined
  useEffect(() => {
    setModelItems([])
    if (!brandSlug || !categoryHasBrand(categorySlug)) return
    const ctrl = new AbortController()
    const qs = new URLSearchParams({ category: categorySlug })
    if (subcategorySlug) qs.set('subcategory', subcategorySlug)
    fetch(`/api/brands/${encodeURIComponent(brandSlug)}/models?${qs}`, { signal: ctrl.signal })
      .then((r) => (r.ok ? r.json() : { models: [] }))
      .then((d) => setModelItems((d.models || []).slice(0, 60).map((m: { model: string }) => m.model)))
      .catch(() => {})
    return () => ctrl.abort()
  }, [brandSlug, categorySlug, subcategorySlug])

  // Market-price guidance for the price step — the same PriceStat band the PDP's
  // "Market price" module shows (n≥5 + spread suppression live server-side).
  // Debounced + stale-cancelled; best-effort: any miss/error just hides the box.
  const [priceBand, setPriceBand] = useState<{ n: number; p25: number; median: number; p75: number; basis?: 'model' | 'similar' } | null>(null)
  const bandYear = ranges['year'] ?? null
  useEffect(() => {
    // rentals price per MONTH — the PriceStat bands are sale prices, so guidance
    // there would coach sellers against the wrong market. Skip entirely.
    // The band is per shelf (category + subcategory), so there is nothing to compare against until a
    // subcategory is picked — the server answers { n: 0 } without one; skipping saves the round trip.
    if (!categoryHasBrand(categorySlug) || categorySlug === 'rentals' || !subcategorySlug || brand.trim().length < 2 || !model.trim()) { setPriceBand(null); return }
    // ⚠️ DROP THE OLD BAND BEFORE ASKING FOR THE NEW ONE. Aborting the in-flight request does not
    // un-render its answer: moving the listing from Phones to Phone cases left the PHONE's guidance
    // on screen for the debounce plus a round trip, under the case's own subcategory (astra).
    setPriceBand(null)
    const ctrl = new AbortController()
    const timer = setTimeout(() => {
      // ⚠️ THE LISTING'S OWN TYPE, WHICH IS NOT ALWAYS 'sell' IN A BRANDED CATEGORY. The bands are sale
      // prices; a Wanted ad states a budget and a Free item has no price at all, so coaching either
      // against sale percentiles is the hole the reader's SALE_LISTING_TYPE guard exists to close —
      // and deriving the type from `categorySlug === 'rentals'` was dead code that always said 'sell'
      // (opus). The server refuses anything but a sale, so this just tells it the truth.
      const qs = new URLSearchParams({ brand: brand.trim(), model: model.trim(), category: categorySlug, subcategory: subcategorySlug, type: listingType })
      if (condition) qs.set('condition', condition)
      if (bandYear != null) qs.set('year', String(bandYear))
      fetch(`/api/price-guidance?${qs}`, { signal: ctrl.signal })
        .then((r) => (r.ok ? r.json() : null))
        .then((d) => setPriceBand(d && d.n >= 5 ? d : null))
        .catch(() => { if (!ctrl.signal.aborted) setPriceBand(null) })
    }, 400)
    return () => { clearTimeout(timer); ctrl.abort() }
  }, [categorySlug, subcategorySlug, listingType, brand, model, condition, bandYear])

  const cat = categories.find((c) => c.slug === categorySlug)
  // Edition-aware (taxonomy.ts POST_HIDDEN_ON_MARKETPLACE); the value already on the form stays listed.
  // A hidden subcategory is kept on screen only when EDITING a listing that already has it — never for a
  // new post or a restored draft (the create route refuses it too).
  const keepSub = edit ? subcategorySlug : undefined
  const subOptions = postableSubcategoriesFor(categorySlug, keepSub, IS_MARKETPLACE)
    // ⛔ A WANTED AD IS NEVER FILED IN A LICENCE AISLE (owner decision, 2026-10-14 — core/listings.ts files one under
    // Services › Other): "looking for a visa agent" offers no service and must not be asked for a licence number. So
    // neither aisle is offered to a Wanted post — except the one an EDITED listing is already in, which its chips keep.
    .filter((s) => listingType !== 'wanted' || !isLicenceCheckSlot(categorySlug, s.slug) || s.slug === edit?.subcategorySlug)
  // A restored draft or an AI fill can still hold a withheld subcategory (O-34) — drop it so the chips
  // show the truth and the seller picks again, instead of the server silently re-filing it on publish.
  if (!edit && subcategorySlug && categorySlug && subcategorySlug !== keepSub && !isPostableSubcategory(categorySlug, subcategorySlug, IS_MARKETPLACE)) setSubcategorySlug('')
  /**
   * ⛔ THE LICENCE AISLES (owner, 2026-10-14: e-Visa — "Anyone posts, live after check" — and Legal & permits — "Check
   * them too"; taxonomy.ts licenceCheckHold). A listing in either from anyone but eno's own desk is stored unpublished
   * until eno's team has checked the provider's registered business name and licence number, which the seller types here
   * ("seller enters") and the listing shows; a change of either, or of the aisle, sends it back (licence-stamp.ts). So in
   * an aisle the form asks both values — on EVERY in-aisle form, approved edits included (Opus #8a) — runs the server's
   * own rules on them (provider-licence.ts), and announces the check before Publish (post-wizard-evisa.tsx):
   *   · 'new' — a new post, or an edit moving a listing in from OUTSIDE the aisles: the whole rule, and where to send
   *     the copies (a listing that was never checked has sent none);
   *   · 'resubmit' — an edit the save sends back: a move between the aisles, a changed value, a row not approved yet;
   *   · none — an approved listing whose aisle and values stay as they are (the fields carry a quiet hint instead).
   * eno's own desk is exempt (`edit.licence.exempt`); it does not post new listings through this form.
   */
  const inLicenceAisle = isLicenceCheckSlot(categorySlug, subcategorySlug)
  // A Wanted post drops an aisle picked before its type changed (the server would file it under Other anyway).
  if (!edit && listingType === 'wanted' && inLicenceAisle) setSubcategorySlug('')
  // …and a Wanted ad being EDITED in an aisle (filed there before the rule) is never asked for a licence: the server files
  // it under Other on save (core/listings.ts — a Wanted ad is never in a licence aisle; commit gate, 2026-10-14).
  const licenceSlot = inLicenceAisle && listingType !== 'wanted'
  // Exempt IN THE AISLE PICKED NOW (commit gate, 2026-10-15): on an edit, the aisles the edit page says the storefront is
  // exempt in (eno's desk: all; a whitelisted storefront: its own); on a new post, the whitelist for the signed-in
  // storefront (/api/me). No values asked, no check announced. A whitelisted poster still MAY type them (printed).
  const licenceExempt = edit
    ? (edit.licence?.exemptAisles ? edit.licence.exemptAisles.includes(subcategorySlug) : !!edit.licence?.exempt)
    : isLicenceWhitelisted(mySellerId, subcategorySlug)
  const providerValues = { legalName: attrs[PROVIDER_LEGAL_NAME] ?? '', licenceNo: attrs[PROVIDER_LICENCE_NO] ?? '' }
  const providerProblems = licenceSlot && !licenceExempt ? providerLicenceProblems(providerValues, subcategorySlug) : []
  // Normalised (NFC, whitespace): a value resent as it was is no change — the server compares the same way.
  const providerChanged = !!edit && !sameProviderLicence(providerValues, providerLicenceOf(edit.attributes))
  const licenceNoteMode: 'new' | 'resubmit' | null = !licenceSlot || licenceExempt ? null
    : !edit || !isLicenceCheckSlot(edit.categorySlug, edit.subcategorySlug) ? 'new'
      : edit.subcategorySlug !== subcategorySlug || providerChanged || !edit.licence?.approved ? 'resubmit'
        : null
  /**
   * ⛔ A POST THE SERVER WOULD FILE IN A LICENCE AISLE BY ITS WORDS (R3, plan review 2026-10-14). With no subcategory
   * picked, createListingCore guesses one from the title (then title + description), and a guess into e-Visa or Legal &
   * permits now counts as a PICK there: both of the provider's values are required (provider_licence_required) and the
   * listing is held — never re-filed under Services › Other and published, which would be an unchecked visa or permit
   * offer (/prohibited). Sent unpicked, such a post would come back refused with no licence fields on screen: a dead end.
   * So the form runs the SAME guess on the same text and holds Publish for a subcategory pick (the `subcategory` row
   * below) — the SELLER's pick, never the form's (Opus #7: a guess is not a pick; the AI fill above picks no aisle
   * either). The chips are on screen whenever it holds (no subcategory yet), and the title's suggestion chip offers the
   * aisle in one tap. Not on an edit (the edit route never guesses), nor on a Wanted post (filed under Services › Other).
   */
  const guessedSub = !edit && categorySlug && !subcategorySlug && listingType !== 'wanted' && title.trim().length >= 3
    ? suggestSubcategory(categorySlug, title.trim()) ?? suggestSubcategory(categorySlug, `${title.trim()} ${description.trim()}`)
    : undefined
  const licenceGuess: LicenceSlot | null = guessedSub && isLicenceCheckSlot(categorySlug, guessedSub) && subOptions.some((s) => s.slug === guessedSub)
    ? (guessedSub as LicenceSlot)
    : null
  const typeOptions = typesFor(categorySlug)
  // askableFacetsFor, not facetsFor: a DERIVED facet (providerType) is computed from the
  // account server-side, so asking would be redundant — and lets a seller contradict their
  // own registration by ticking "Individual" on a business account. Browse still filters on it.
  const catFacets = askableFacetsFor(categorySlug, subcategorySlug)
  const hasCondition = catFacets.some((f) => f.key === 'condition')
  // ⛔ A MULTI-SELECT facet (apartment amenities) only on an ad that answers it — a `rent` ad, never "Looking to rent"
  // (multi-facet.ts sellerMultiFacets: its page would never list them). Hidden, it is not sent either (attributesPayload);
  // its picks stay in `attrs`, so a seller who flips the intent back finds them pressed.
  const sellerMulti = sellerMultiFacets(categorySlug, subcategorySlug, listingType)
  const attrFacets = catFacets.filter((f) => f.key !== 'condition' && (!f.multi || sellerMulti.some((m) => m.key === f.key)))
  // In Rentals only a vehicle rental has a brand; an apartment asked for one read as a broken form.
  const brandShownFor = (sub: string) => categoryHasBrand(categorySlug) && (categorySlug !== 'rentals' || VEHICLE_RENTAL_SUBS.has(sub))
  const vehicleRental = categorySlug === 'rentals' && VEHICLE_RENTAL_SUBS.has(subcategorySlug)
  const showBrand = brandShownFor(subcategorySlug)
  // ⛔ A JOB IS PAID A SALARY, NOT PRICED (owner, 2026-10-01; taxonomy.ts paysSalary). Its Salary
  // facet leaves Specifics and becomes the pay section in Price's place; there is no price, no
  // ×1,000 chips and no Negotiable/Fixed, the server derives the stored price from the salary and
  // ignores any other, and the copy speaks to candidates, not buyers.
  const salaryPaid = paysSalary(listingType)
  const salaryFacet = salaryPaid ? rangeFacetsFor(categorySlug, subcategorySlug).find((f) => f.range.column === 'salaryM') : undefined
  const salary = salaryFacet ? ranges[salaryFacet.key] ?? null : null
  const salaryAmount = salaryPriceFor(salary)
  // Required first, then the optional ones — and a MULTI-SELECT facet last of all (apartment amenities, 2026-10-20): its
  // two dozen chips ahead of "Bathrooms" would bury the short questions under the long one. The sort is stable.
  const facetRank = (f: (typeof attrFacets)[number]) => (isRequiredFacet(f) ? 0 : f.multi ? 2 : 1)
  const orderedFacets = [...attrFacets].filter((f) => f !== salaryFacet).sort((a, b) => facetRank(a) - facetRank(b))
  /**
   * ⛔ A HIRING POST'S "APPLY BY" DAY (owner, 2026-12-09 — apply-by.ts): Google Jobs needs a first-party job's closing date
   * (Search Console: "Missing field validThrough"), so the form REQUIRES it on a hiring post — never on "Looking for work".
   * From tomorrow to 180 days ahead in Vietnam, no prefill, and the same on an edit: an older job with none gets one before
   * it can be saved. Stored as `attributes.applyBy`, the key the job importer writes and the listing page prints as
   * "Apply by" (taxonomy.ts JOB_TEXT_ATTRIBUTES — the label here too). It sits in Specifics, first, and counts as one of
   * its answers: the checklist's "Fill in the specifics: Apply by" and its jump (publishSteps `detailsTarget`).
   */
  // A linked job's day is the job board's (`edit.linked`): kept as stored, never asked or judged — the server's own exemption.
  const hiringPost = salaryPaid && categorySlug === 'jobs'
  const applyByAsked = hiringPost && !edit?.linked
  const applyByValue = attrs[APPLY_BY_KEY] ?? ''
  const applyByRange = applyByNow === null ? null : applyByWindow(applyByNow)
  const applyByOk = !applyByAsked || (applyByNow === null ? isIsoDay(applyByValue) : applyByProblem(applyByValue, applyByNow, { required: true }) === null)
  const applyByLabel = tr(JOB_TEXT_ATTRIBUTES[APPLY_BY_KEY].label, JOB_TEXT_ATTRIBUTES[APPLY_BY_KEY].labelVi)

  // Sale-vs-rent quick switch for rentable items (Vehicles/Property ↔ Rentals). AI
  // defaults rentable items to a sale category; one tap flips the WHOLE category to
  // Rentals (mapping the subcategory), so "this is actually a rental" just works.
  const intent: 'sell' | 'rent' = categorySlug === 'rentals' ? 'rent' : 'sell'
  // Sale categories only — see the note on SALE_TO_RENT: in Rentals "Bán" led to an unlinked shelf.
  const showRentToggle = !edit && RENTABLE_SALE_CATS.has(categorySlug)
  // ⚠️ PICKING A CATEGORY IS DESTRUCTIVE AND COSTS ONE TAP — so it is undoable. Both pickers below
  // wipe the subcategory-specific answers (facets differ per category), and before this a seller who
  // had filled Phones › Used › 128GB and brushed "Home" lost all of it with no way back. The toast
  // restores the whole snapshot. One id, so quick successive changes replace the offer instead of
  // stacking toasts; only the latest snapshot is restorable, which is the one the seller means.
  // `toast` (it carries an action), not subtleToast. No apostrophe in the English half: the
  // gen-ui-strings harvester reads single-quoted literals only.
  const offerCategoryUndo = () => {
    const snap = { categorySlug, subcategorySlug, listingType, attrs, ranges, condition, brand, model }
    toast(t('Đã đổi danh mục — thông số cũ đã được xoá', 'Category changed — the old details were cleared'), {
      id: 'pw-cat-undo',
      duration: 6000,
      action: {
        label: t('Hoàn tác', 'Undo'),
        onClick: () => {
          setCategorySlug(snap.categorySlug)
          setSubcategorySlug(snap.subcategorySlug)
          setListingType(snap.listingType)
          setAttrs(snap.attrs)
          setRanges(snap.ranges)
          setCondition(snap.condition)
          setBrand(snap.brand)
          setModel(snap.model)
          setCatExpanded(false)
        },
      },
    })
  }
  // Answers a category switch would throw away. Only these earn an undo toast: a switch that loses
  // nothing (a first pick, or a change before anything was answered) is not worth interrupting.
  const answeredSpecifics = !!(condition || Object.values(attrs).some(Boolean) || Object.values(ranges).some((v) => v != null))

  const switchIntent = (to: 'sell' | 'rent') => {
    // Only sale → rent exists (the toggle is not shown in Rentals); 'sell' is the state it is already in.
    if (to === intent || to !== 'rent') return
    // The subcategory maps across (motorbike → motorbike-rental); only an unmappable one is lost.
    const mappedSub = SALE_TO_RENT[categorySlug]?.[subcategorySlug]
    if (answeredSpecifics || (subcategorySlug && !mappedSub)) offerCategoryUndo()
    setSubcategorySlug(mappedSub ?? '')
    setCategorySlug('rentals')
    setListingType('rent')
    // Facets differ across sale ↔ rentals → reset attribute/range/condition state.
    setAttrs({}); setRanges({}); setCondition('')
  }

  // After a pick collapses a chip grid, the chip that had focus is gone — put focus on the summary's
  // Change button, the control that now stands where the grid was. preventScroll: the seller's view
  // should follow their tap, not jump to wherever the button landed.
  const focusCategoryChange = () => requestAnimationFrame(() => changeCatRef.current?.focus({ preventScroll: true }))
  // …and the reverse: "Change" unmounts the moment it opens the grid, so focus moves to the chip that
  // is chosen — the one a keyboard user is most likely to keep, and a Tab away from the rest.
  const focusChosenCategory = () => requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-category-grid] [aria-pressed="true"]')?.focus({ preventScroll: true }))

  const chooseCategory = (slug: string) => {
    // ⚠️ RE-TAPPING THE CHOSEN CATEGORY IS A NO-OP. It used to re-run everything below and wipe the
    // subcategory, facets, condition and (for brandless categories) brand — the one guard the
    // short-lived RadioGroup had provided, lost when the chips went back to toggles. It still folds
    // the grid away, since "I meant this one" is exactly what the tap says.
    if (slug === categorySlug) { setCatExpanded(false); focusCategoryChange(); return }
    // Brand + model are cleared on EVERY switch (post-wizard-category.ts): Electronics → Vehicles
    // used to keep "Apple / iPhone". They are in offerCategoryUndo's snapshot, so Undo brings them back.
    if (categoryChangeLosesAnswers({ categorySlug, subcategorySlug, condition, attrs, ranges, brand, model })) offerCategoryUndo()
    const reset = categoryChangeReset(slug)
    setCategorySlug(reset.categorySlug)
    setSubcategorySlug(reset.subcategorySlug)
    setAttrs(reset.attrs)
    setRanges(reset.ranges)
    setCondition(reset.condition)
    setBrand(reset.brand)
    setModel(reset.model)
    setListingType(reset.listingType)
    setCatExpanded(false)
    focusCategoryChange()
  }
  /**
   * THE ONE SUBCATEGORY CHANGE — the subcategory chips and the "Gợi ý: …?" suggestion both come through
   * here, so accepting a suggestion cannot keep answers the picker would have dropped. Answers the new
   * shelf does not ask (or whose value it does not offer) go, with the category change's Undo when one
   * was really given (post-wizard-category.ts subcategoryChangeReset); answers it asks too stay.
   * Un-picking (next = '') drops nothing: the seller is about to pick again, and that pick decides.
   */
  const chooseSubcategory = (next: string) => {
    if (next === subcategorySlug) return
    if (next) {
      const reset = subcategoryChangeReset({ categorySlug, attrs, ranges, condition, brand, model }, next, { brandShown: brandShownFor(next) })
      if (reset.lost) offerCategoryUndo()
      setAttrs(reset.attrs); setRanges(reset.ranges); setCondition(reset.condition); setBrand(reset.brand); setModel(reset.model)
    }
    setSubcategorySlug(next)
  }

  const phoneOk = contactPhone.replace(/\D/g, '').length >= 9
  // Draft-first posting: anyone can fill the wizard; auth is asked at Publish
  // (and for the AI buttons, which burn paid credits).
  const isGuest = !authLoading && !user
  // Signed in, but the account's name/phone have not arrived: Publish waits (see submit()) — at most
  // ME_TIMEOUT_MS. Never on an EDIT: its contact is the storefront's, already on the listing.
  const profileLoading = !edit && !!user && !meLoaded
  const district = ward?.name || province?.name || ''
  const areaLabel = ward ? `${ward.name}${province ? `, ${province.name}` : ''}` : province ? province.name : (nearby ? t('Vị trí của bạn', 'Your location') : '')
  const hasLocation = !!(province || ward || nearby)
  // An edit of a one-photo import asks for one, as the server's edit gate does (assertEnoughAngles `imported`).
  // The subcategory the server files a post under when none is picked decides it (phones keep three): the same rule, asked of the same
  // words. Before a category is known one photo is the ask — most shelves need no more, and the count is not said yet.
  const photoSub = (edit && subcategorySlug) || filedSubcategory(categorySlug, subcategorySlug, title, description, IS_MARKETPLACE)
  const minPhotos = !categorySlug ? 1 : edit?.onePhotoImport ? Math.min(minPhotosFor(categorySlug, photoSub, title), 1) : minPhotosFor(categorySlug, photoSub, title)
  // Display suffix beside the amount. The STORED unit is the server's business
  // (listingMoneyFor in @/lib/taxonomy); this is only its translated shorthand.
  // Currency is not a variable here — every listing is composed and stored in ₫.
  // No "/ service" suffix — the published card does not show one either (see price.tsx, 2026-09-13).
  // A RENT price follows the seller's own "Kỳ thuê" chip, normalised exactly as the server stamps it
  // (rentalPeriodOf: 'long-term' and no answer both read monthly), so the field never says "/ tháng"
  // over a price the listing will store per day. Literal t() calls — gen-ui-strings harvests them.
  const rentPeriod = listingType === 'rent' ? rentalPeriodOf(attrs) : null
  // An HOURLY service (services › Pricing, 2026-10-14) is stamped 'VND/hour' exactly where the server stamps it
  // (listingMoneyFor: a service or a Wanted, where the facet applies), so the field reads "/ giờ" over that price too.
  const serviceHourly = (listingType === 'service' || listingType === 'wanted') && servicePriceBasisOf(attrs) === 'hourly' && servicePriceBasisApplies(categorySlug, subcategorySlug)
  const priceUnit = rentPeriod === 'hourly' || serviceHourly ? t('/ giờ', '/ hour')
    : rentPeriod === 'daily' ? t('/ ngày', '/ day')
      : rentPeriod === 'weekly' ? t('/ tuần', '/ week')
        : listingType === 'rent' || listingType === 'job' ? t('/ tháng', '/ month') : ''
  /**
   * ⚠️ ON A `wanted` POST THE AMOUNT IS A BUDGET, NOT AN ASK — the poster is the BUYER, which is
   * the one intent that reverses the direction of a listing. Heading it "Price" asks someone what
   * they are charging for a thing they are trying to acquire, which reads as a mistake on the
   * first screen of the flow. `wholesale` keeps "Price" but says what it is priced BY, since a
   * bulk listing is quoted per unit far more often than per lot.
   */
  // A Wanted post in Jobs is "Looking for work" (a barista after shifts): its figure is the pay they hope for, not a
  // budget they would spend (sweep 2026-10-22).
  const seekingWork = listingType === 'wanted' && categorySlug === 'jobs'
  const priceHeading = seekingWork ? t('Mức lương mong muốn', 'Expected pay') : listingType === 'wanted' ? t('Ngân sách', 'Budget') : t('Giá', 'Price')
  const priceHint = seekingWork
    ? t('Bạn mong nhận bao nhiêu mỗi tháng', 'What you hope to earn per month')
    : listingType === 'wanted'
    ? t('Bạn sẵn sàng trả bao nhiêu', 'What you are willing to pay')
    : listingType === 'wholesale'
      ? t('Giá mỗi sản phẩm', 'Price per unit')
      : ''

  // ⛔ A TEACHER LOOKING FOR WORK IS A TEACHER PROFILE (owner, 2026-10-12 — taxonomy.ts TEACHER_SEEKING_POST): Jobs ›
  // Teaching + "Looking for work" holds Publish and shows the way in (post-wizard-teacher.tsx); the server refuses the
  // pair as well. An edit of a row ALREADY there (posted before the rule) is not held — the server lets it save too.
  const teacherSeeking = isTeacherSeekingPost(categorySlug, listingType, subcategorySlug) &&
    !(edit && isTeacherSeekingPost(edit.categorySlug, edit.listingType, edit.subcategorySlug))
  // Required-field checklist (drives the Publish button + the "what's left" hint).
  const checks = [
    // Services sell WORK, not an object, so one photo is the bar there (owner
    // 2026-07-21). minPhotosFor is the same function the server gate uses, so the
    // checklist can never promise a listing the API will then reject.
    // ⚠️ Both labels are LITERAL on purpose. scripts/gen-ui-strings.mjs harvests
    // `t('…','…')` literals to pre-warm the 9 machine-translated languages and cannot
    // read a template literal — writing `t(\`Add ${minPhotos} photos\`)` silently dropped
    // "Add 3 photos" from the batch and turned CI red. minPhotos is only ever
    // 1 or MIN_IMAGE_ANGLES (3), so two literal branches cover it exactly.
    // A photo-optional category (jobs: minPhotos 0) has no photo row at all — "Add 0 photos" is not a step.
    ...(minPhotos > 0 ? [{ key: 'photo', ok: photos.length >= minPhotos, label: minPhotos === 1 ? t('Thêm 1 ảnh', 'Add 1 photo') : t('Thêm 3 ảnh', 'Add 3 photos') }] : []),
    { key: 'category', ok: !!categorySlug, label: t('Chọn danh mục', 'Pick a category') },
    // The licence aisles (owner, 2026-10-14): a post its words file in one waits for the seller's pick (licenceGuess, only
    // while it holds), and a post in one needs both of the provider's values, acceptable as written — except an exempt
    // desk edit, which is never asked them. Both are steps right after the category (post-wizard-steps.ts).
    ...(licenceGuess ? [{ key: 'subcategory', ok: false, label: t('Chọn danh mục con', 'Pick a subcategory') }] : []),
    ...(licenceSlot && !licenceExempt ? [{ key: 'provider', ok: providerProblems.length === 0, label: t('Thêm thông tin giấy phép', 'Add the licence details') }] : []),
    // Only while it holds: an unknown key is its own step (post-wizard-steps.ts), so an always-present row would print a
    // struck-through "create a teacher profile" on every listing. Its target is the card, `pw-teacher`.
    ...(teacherSeeking ? [{ key: 'teacher', ok: false, label: t('Giáo viên tìm việc: hãy tạo hồ sơ giáo viên', 'Teachers looking for work: create a teacher profile') }] : []),
    { key: 'title', ok: title.trim().length >= 3, label: t('Nhập tiêu đề', 'Add a title') },
    // Details are REQUIRED (user decision 2026-07-14): listings without a real
    // description or specifics read as low-effort/scammy and stall in chat with
    // "is it new? what year?" — make sellers answer once, up front.
    { key: 'description', ok: description.trim().length >= 20, label: t('Viết mô tả (ít nhất 20 ký tự)', 'Write a description (at least 20 characters)') },
    ...(hasCondition ? [{ key: 'condition', ok: !!condition, label: t('Chọn tình trạng', 'Pick the condition') }] : []),
    // isRequiredFacet (taxonomy) is the ONE definition of "this chip blocks publish":
    // range facets never did, and a facet the taxonomy declares `optional` opts out —
    // that is how services/visa-legal can carry e-visa product chips without stopping an
    // ordinary work-permit or tax listing from publishing. Same predicate below in the
    // red-flagging and on the field itself, so the checklist and the errors agree.
    // A hiring post's apply-by day is one of the specifics (applyByAsked).
    ...(attrFacets.some(isRequiredFacet) || applyByAsked
      ? [{ key: 'details', ok: attrFacets.filter(isRequiredFacet).every((f) => !!attrs[f.key]) && applyByOk, label: t('Điền thông số', 'Fill in the specifics') }]
      : []),
    // A job has no price to set — its pay is the optional salary (see salaryPaid).
    ...(salaryPaid ? [] : [{ key: 'price', ok: price.trim().length > 0, label: t('Nhập giá', 'Set a price') }]),
    { key: 'location', ok: hasLocation, label: t('Chọn khu vực', 'Set the area') },
    // Guests (draft-first posting): contact comes from the account AFTER the
    // sign-in that submit() triggers — don't block the button on it here.
    isGuest
      ? { key: 'signin', ok: true, label: t('Đăng nhập để đăng tin', 'Sign in to publish') }
      // ⚠️ AN EDIT IS NEVER HELD BEHIND /api/me: its contact is already the storefront's, and the edit
      // route ignores an empty phone. Only once the account has actually ANSWERED does a missing name
      // or phone block a save, exactly as before.
      : { key: 'contact', ok: (!!edit && !meKnown) || (contactName.trim().length >= 2 && phoneOk), label: t('Thêm tên & SĐT của bạn', 'Add your name & phone') },
  ]
  const missing = checks.filter((c) => !c.ok)
  const canSubmit = missing.length === 0 && !submitting

  // What the seller SEES as progress — a display-only VIEW of `checks` (post-wizard-steps.ts explains
  // why the gate itself made a poor progress bar). It groups, names and hides gate rows but never
  // recomputes one, so the badge cannot call the form done while Publish still refuses it. The
  // contact step appears only once the account is known, and for a guest never.
  const stepList = publishSteps({
    checks,
    photos: photos.length,
    minPhotos,
    // The apply-by day first, as the form shows it.
    missingFacetLabels: [...(applyByOk ? [] : [applyByLabel]), ...attrFacets.filter((f) => isRequiredFacet(f) && !attrs[f.key]).map((f) => tr(f.label, f.labelVi))],
    detailsTarget: applyByOk ? undefined : APPLY_BY_KEY,
    showContact: !authLoading && !isGuest && meLoaded,
    contactMissing: { name: contactName.trim().length < 2, phone: !phoneOk },
    provider: providerProblems[0] ?? null,
    categoryPicked: !!categorySlug,
    t,
  })
  // In the order the form shows them: price and area come right after the photos once a photo has filled the rest.
  const early = new Set(['photo', 'price', 'location'])
  const steps = priceFirst ? [...stepList.filter((s) => early.has(s.key)), ...stepList.filter((s) => !early.has(s.key))] : stepList
  const pendingSteps = steps.filter((s) => !s.ok)
  // No number until it can be right: while auth (or a signed-in profile) is still loading, the set of
  // steps is not final, and a badge that reads 6 and then 5 looks like the form changed its mind.
  const countReady = !authLoading && (isGuest || meLoaded)
  const badgeCount = countReady ? pendingSteps.length : 0
  // The Publish button says what comes next, and a tap goes there (scrollToMissing starts from this same step). An edit keeps
  // "Save changes": the listing exists, and nothing is being finished for the first time.
  const nextStep = countReady && !edit ? pendingSteps[0]?.todo : undefined
  /**
   * A SECTION'S STATE ON A PHONE (UI climb 2026-11-09, phone UX hunt): ✓ when every publish step it holds is done, "Needed"
   * while one is open — a display-only view of the same `steps` the badge counts, so a heading cannot disagree with the gate.
   * Nothing on an edit (the listing exists; "Needed" would read as broken) or before the count is ready; nothing for a section
   * with no step of its own (Salary, a guest's Contact). Section shows it below lg only: desktop has the checklist.
   * ⛔ ON A PHONE IN A BROWSER THE ✓ ALONE (owner-approved 2026-11-16, hub Q22 with P5, cook r12 post-r12c): "Needed" is
   * `post-bar:hidden`, where the Publish button's "N steps left" already counts what is open; from sm to lg, and in the
   * store apps, it still shows.
   */
  const sectionMark = (...keys: string[]): React.ReactNode => {
    if (edit || !countReady) return undefined
    const mine = steps.filter((st) => keys.includes(st.key))
    if (!mine.length) return undefined
    return mine.every((st) => st.ok)
      ? <span className="inline-flex text-success"><Check className="size-4" aria-hidden /><span className="sr-only">{t('Đã xong', 'Done')}</span></span>
      : <span className="text-xs font-medium text-ink-4 post-bar:hidden">{t('Cần điền', 'Needed')}</span>
  }

  // On-blur inline validation for the high-traffic fields — errors surface as the
  // user leaves a field, not only on submit (says what's wrong + how to fix).
  const [touched, setTouched] = useState<Record<string, boolean>>({})
  const touch = (k: string) => setTouched((p) => (p[k] ? p : { ...p, [k]: true }))
  // "Attempted": the user pressed Publish while something was missing → flag EVERY
  // unfilled required field in red at once so they can be spotted at a glance
  // (GOV.UK/Nielsen: don't disable submit — validate on submit + highlight). Per-
  // field flags clear the instant a field is filled, so the red recedes as they go.
  const [attempted, setAttempted] = useState(false)
  const err = {
    // minPhotos, NOT 3 — the same minPhotosFor() the checklist and the server gate use. A literal
    // 3 flagged a Services listing (min 1) with "Add at least 1 photo" and a red ring after the
    // seller had added exactly that one photo, while "Still needed" correctly omitted photos.
    photo: attempted && photos.length < minPhotos,
    category: attempted && !categorySlug,
    title: (touched.title || attempted) && title.trim().length < 3,
    // The 20-char minimum BLOCKS publish (see `checks`) but used to render no message at
    // all — the seller was bounced by a rule the form never stated.
    description: (touched.description || attempted) && description.trim().length < 20,
    price: !salaryPaid && (touched.price || attempted) && price.trim().length === 0,
    // Condition + specifics BLOCK publish (see `checks`) — flag them red on a failed
    // attempt like every other required field, not silently.
    condition: attempted && hasCondition && !condition,
    details: attempted && attrFacets.some((f) => isRequiredFacet(f) && !attrs[f.key]),
    // A hiring post's apply-by day: on leaving the field or a failed attempt, like the title.
    applyBy: (touched[APPLY_BY_KEY] || attempted) && !applyByOk,
    location: attempted && !hasLocation,
    // Name and phone are TWO fields. One shared `contact` flag lit both of them red when
    // only one was wrong — and pointed the screen reader at the wrong one.
    contactName: attempted && !isGuest && contactName.trim().length < 2,
    contactPhone: attempted && !isGuest && !phoneOk,
    // The provider's two values in a licence aisle — on leaving the field or a failed attempt, like the title — and the
    // subcategory pick a post read into an aisle waits for (licenceGuess), on a failed attempt.
    providerLegalName: (touched[PROVIDER_LEGAL_NAME] || attempted) && providerProblems.some((p) => p.field === PROVIDER_LEGAL_NAME),
    providerLicenceNo: (touched[PROVIDER_LICENCE_NO] || attempted) && providerProblems.some((p) => p.field === PROVIDER_LICENCE_NO),
    subcategory: attempted && !!licenceGuess,
  }
  const titleErr = err.title
    ? (title.trim().length === 0 ? t('Hãy nhập tiêu đề', 'Add a title') : t('Tiêu đề cần tối thiểu 3 ký tự', 'Title needs at least 3 characters'))
    : undefined
  const descErr = err.description
    ? (description.trim().length === 0 ? t('Hãy viết mô tả — ít nhất 20 ký tự', 'Add a description — at least 20 characters') : t('Mô tả cần tối thiểu 20 ký tự', 'Description needs at least 20 characters'))
    : undefined
  const priceErr = err.price ? t('Hãy nhập giá', 'Set a price') : undefined
  // ⚠️ "180" IS apply-by.ts APPLY_BY_MAX_DAYS, written out: gen-ui-strings harvests only literal t() pairs. Also the server's
  // refusal's words (apply_by_required / apply_by_invalid, below).
  const applyByErrText = t('Chọn một ngày từ ngày mai đến 180 ngày tới', 'Pick a date from tomorrow to 180 days ahead')
  // The client check and the server's code say the same thing — and on a job, candidates write in.
  const contactInTextMsg = salaryPaid
    ? t('Không ghi số điện thoại, email, link hay địa chỉ nhà trong tin — ứng viên sẽ nhắn tin cho bạn trong ứng dụng. Hãy bỏ ra để đăng.', 'Do not put a phone number, email, link or street address in your job post — candidates message you in the app. Remove it to post.')
    : t('Không ghi số điện thoại, email, link hay địa chỉ nhà trong tin — người mua sẽ nhắn tin cho bạn trong ứng dụng. Hãy bỏ ra để đăng.', "Don't put a phone number, email, link or street address in your listing — buyers message you in the app. Remove it to post.")
  /**
   * ⛔ THE WORDS THE JOB-TEXT SCREEN REFUSED, UNDER THE FIELD THAT HOLDS THEM (owner, 2026-10-18: "go with recommended") — the
   * server's snippet, so the poster reads exactly which words to take out or reword (job-listing.ts jobTextProblem). Shown
   * only while the field still holds them: an edit that takes them out clears the note by itself. A trailing "…" marks words
   * cut at 80 characters (job-listing.ts trippingWords). Compared AS THE SCREEN READ THEM (2026-10-19): it reads the page's
   * blocks, where a paragraph's lines are joined by a space and "**bold**" loses its asterisks — so the words "thẻ tạm trú"
   * it names are found in a description that breaks the line after "tạm".
   * A field this form has no box for (an `attributes.*` value an API client wrote, or a place name) shows them beside the
   * message instead (jobTextOffForm) — likewise only while the form's own value for it still holds them: the attribute as
   * its Details row prints it, "label: value" (taxonomy.ts detailRowLabel, the screen's own reading — the words may be in
   * the label: { visaSponsorship: 'yes' } reads "Visa sponsorship: yes"), or the picked ward and province it sends as
   * district, city and location.
   */
  const jobTextNote = (snippet: string) => `${t('Hãy xóa hoặc sửa lại phần này:', 'Remove or reword this part:')} “${snippet}”`
  const readAsScreened = (v: string) => v.replace(/\*\*/g, '').replace(/\s+/g, ' ')
  const jobTextStill = (value: string | undefined) => !!jobTextHit && readAsScreened(value ?? '').includes(readAsScreened(jobTextHit.snippet.replace(/…$/, '')))
  /**
   * ⛔ THE CONTACT REFUSAL, UNDER THE FIELD THAT HOLDS IT (2026-11-30, /admin/insights: 28 of 116 Publish taps in 30 days
   * were refused for contact details, and the form scrolled to the title or description WITHOUT marking it — the only words
   * sat by the Publish button, off a phone's screen after the jump). The field now turns red and names what it found
   * (contact-strip.ts), for as long as it still holds it: taking it out, by hand or with "Remove it for me", clears the note
   * by itself. A form with no span (a number spelled out in words) gets the general sentence instead.
   */
  const contactTakeOut = salaryPaid
    ? t('Hãy bỏ phần này — ứng viên nhắn tin cho bạn trong ứng dụng:', 'Take this out — candidates message you in the app:')
    : t('Hãy bỏ phần này — người mua nhắn tin cho bạn trong ứng dụng:', 'Take this out — buyers message you in the app:')
  const contactNoteFor = (value: string): string | undefined => {
    if (!contactFlagged || !(containsPhoneNumber(value) || containsContactInfo(value))) return undefined
    const found = stripContactInfo(value)?.found ?? []
    return found.length > 0 ? `${contactTakeOut} ${found.map((f) => `“${f}”`).join(', ')}` : contactInTextMsg
  }
  const textNow = useRef([title, description])
  useEffect(() => { textNow.current = [title, description] }, [title, description])
  /**
   * The seller left the title or the description: Publish's own check (below, at `listingText`), so it speaks only where Publish
   * would refuse. ⚠️ Never while they type — a half-typed number is not a refusal. Fewer than both fields' words is enough: a
   * contact split across the two is the Publish tap's to catch.
   * ⛔ AFTER THE TAP THAT LEFT THE FIELD, NEVER DURING IT: the blur comes on the press, and the note then moved the button under
   * the finger 82px before the release — the tap on "Like new" was lost (measured at 390px). So it waits for the release (the
   * click follows it in the same task), or, when no press did it (Tab, the keyboard's Done), a moment.
   */
  const checkContact = () => {
    const say = () => {
      clearTimeout(timer)
      window.removeEventListener('mouseup', say, true)
      // The words as they are THEN: the tap itself may have cleaned or cleared them ("Remove it for me", a discarded draft).
      setTimeout(() => setContactFlagged(textNow.current.some((v) => containsPhoneNumber(v) || containsContactInfo(v))))
    }
    const timer = setTimeout(say, 400)
    window.addEventListener('mouseup', say, true)
  }
  /** Both fields with the contact details taken out — offered only when that leaves BOTH clean (stripContactInfo's rule). */
  const contactFix = (() => {
    if (!contactFlagged) return null
    const ti = stripContactInfo(title)
    const de = stripContactInfo(description)
    if (!ti || !de || ti.found.length + de.found.length === 0) return null
    return { title: ti.text, description: de.text }
  })()
  // ⚠️ IT REWRITES THE SELLER'S OWN WORDS, so it comes with the form's Undo (polishDescription's contract: it reverts only
  // while a field is still exactly as the removal left it). An emptied title or a description under 20 characters is the
  // checklist's to say on the next tap.
  const applyContactFix = () => {
    if (!contactFix) return
    const before = { title, description }
    const after = contactFix
    setTitle(after.title)
    setDescription(after.description)
    setError('')
    toast(t('Đã xóa thông tin liên hệ', 'Contact details removed'), {
      id: 'pw-contact-undo',
      duration: 6000,
      action: {
        label: t('Hoàn tác', 'Undo'),
        onClick: () => {
          setTitle((cur) => (cur === after.title ? before.title : cur))
          setDescription((cur) => (cur === after.description ? before.description : cur))
        },
      },
    })
  }
  const titleNote = (jobTextHit?.field === 'title' && jobTextStill(title) ? jobTextNote(jobTextHit.snippet) : undefined) ?? contactNoteFor(title)
  const descNote = (jobTextHit?.field === 'description' && jobTextStill(description) ? jobTextNote(jobTextHit.snippet) : undefined) ?? contactNoteFor(description)
  const hitAttribute = jobTextHit?.field.startsWith('attributes.') ? jobTextHit.field.slice('attributes.'.length) : null
  const attributeRow = (key: string) => (attrs[key] ? `${detailRowLabel(key, { categorySlug, subcategorySlug: subcategorySlug || null, listingType }).en}: ${attrs[key]}` : '')
  const offFormValue = hitAttribute ? attributeRow(hitAttribute) : [ward?.name, province?.name].filter(Boolean).join(' ')
  const jobTextOffForm = jobTextHit && jobTextHit.field !== 'title' && jobTextHit.field !== 'description' && jobTextStill(offFormValue) ? jobTextNote(jobTextHit.snippet) : undefined
  /**
   * ⛔ "REMOVE THIS DETAIL" (2026-10-19): an attribute this form has no control for (`attributes.*` that no facet chip
   * renders — an API client's key, an imported fact) cannot be reworded here, so the refusal offers to drop it from the
   * form's attributes; the poster then saves again, and the edit stores the attributes without it. Only while the note
   * shows — the key still holds the words.
   */
  const removableDetail = hitAttribute && jobTextOffForm && !attrFacets.some((f) => f.key === hitAttribute) ? hitAttribute : null
  const removeDetail = (key: string) => setAttrs((prev) => {
    const next = { ...prev }
    delete next[key]
    return next
  })
  // Jump to (and focus) the first still-missing field when a publish attempt fails.
  /**
   * Jump to ONE named field. Extracted from scrollToMissing so the mobile "still needed" list can
   * send the seller to the item they actually tapped instead of always to the first one.
   * ⚠️ THE ID CONVENTION IS `pw-<key>` AND IT IS LOAD-BEARING — the title field's id must stay
   * exactly `pw-title` (see the landmine note in CLAUDE.md). Both callers go through here now, so
   * there is one place that knows the convention rather than two.
   */
  const scrollToField = (key: string) => {
    const el = document.getElementById(`pw-${key}`)
    // The start screen holds only the photo: a jump to anything else opens the whole form first.
    if (!el && !startOpen && !given) { setStartOpen(true); requestAnimationFrame(() => document.getElementById(`pw-${key}`)?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })); return }
    // The phone row is a verified number with "Change number" when it is not being edited — no `pw-contactPhone`
    // then — so the jump lands on its section instead, without focusing some other control in it.
    if (!el && key === 'contactPhone') { document.getElementById('pw-contact')?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' }); return }
    el?.scrollIntoView({ behavior: scrollBehavior(), block: 'center' })
    // ⚠️ THE CONTROL, NOT THE WRAPPER — for the two whose id sits on a wrapper: `pw-description` on its Field and
    // `pw-price` on its section, the two checks sellers fail most, which were jumped to and never focused
    // (Emil-skills audit, publish). Only those two: every other wrapper (category, location, photos) stays
    // scroll-only, so a "Still needed" chip does not raise a keyboard on a picker (review, 2026-10-07).
    const control = el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement
      ? el
      : key === 'description' || key === 'price'
        // Never a hidden control: Base UI's Select/Combobox keep an aria-hidden, tabindex=-1 input for the form.
        ? el?.querySelector<HTMLElement>('input:not([type=file]):not([type=hidden]):not([type=checkbox]):not([type=radio]):not([aria-hidden="true"]):not([tabindex="-1"]), textarea:not([aria-hidden="true"])')
        : null
    control?.focus({ preventScroll: true })
  }
  /**
   * The field a refusal is about, when it is one the seller can fix on this screen — the jump that comes with
   * the message. It mirrors the check that ran, field by field, and names nothing it cannot point at: a banned
   * word in the CONTACT NAME (part of that check, not editable here) jumps nowhere rather than to a clean
   * description (review, 2026-10-07).
   * `detail`: the server's own pointer where it sends one (provider_licence_invalid's '<field>:<reason>').
   */
  const fieldFor = (code: string, detail?: string): string | null => {
    const hasContact = (s: string) => containsPhoneNumber(s) || containsContactInfo(s)
    if (code === 'contact_in_text' || code === 'no_phone_in_listing') return hasContact(title) ? 'title' : hasContact(description) ? 'description' : null
    if (code === 'banned_words') return findBannedWord(title) ? 'title' : findBannedWord(description) ? 'description' : null
    if (code === 'upload_type' || code === 'upload_size' || code === 'upload_broken' || code === 'upload_photo_refused' || code === 'photo_not_allowed' || code === 'photo_required' || code === 'photos_min') return 'photo'
    if (code === 'location_required') return 'location'
    if (code === 'price_required' || code === 'price_placeholder') return 'price'
    if (code === 'not_a_listing') return 'title'
    if (code === 'home_rental_category') return edit ? 'title' : 'category' // the category is fixed when editing
    // The keyword-guess case: the subcategory the server read is not on screen, so the jump goes to the category section.
    if (code === 'teacher_profile_instead') return teacherSeeking ? 'teacher' : 'category'
    if (code === 'phone_taken') return 'contactPhone'
    if (code === 'apply_by_required' || code === 'apply_by_invalid') return APPLY_BY_KEY
    // The provider's values (licence aisles, 2026-10-14): the field the server named, else the first the form finds at
    // fault. With no aisle on screen the server read one from the words (licenceGuess's case, should the two guesses ever
    // differ) — the jump goes to the subcategory chips, where the seller picks it and the fields appear.
    if (code === 'provider_licence_required' || code === 'provider_licence_invalid') {
      if (!licenceSlot) return subcategorySlug ? 'category' : 'subcategory'
      const named = detail?.split(':')[0]
      return named === PROVIDER_LEGAL_NAME || named === PROVIDER_LICENCE_NO ? named : providerProblems[0]?.field ?? PROVIDER_LEGAL_NAME
    }
    // The job-text screen (job-listing.ts jobTextProblem, 2026-10-18): the server names the field the words are in
    // ('<field>:<snippet>'). A place field is the location picker. The form asks a job for no free-text attribute, so an
    // `attributes.*` field (an API client's) has nothing here to jump to — its words show beside the message instead.
    if (isJobTextBlockCode(code)) {
      const named = splitJobTextDetail(detail)?.field
      return named === 'title' || named === 'description' ? named : named === 'location' || named === 'district' || named === 'city' ? 'location' : null
    }
    return null
  }
  // The first step the seller SEES as outstanding, in form order. The gate's own first miss is the
  // fallback for the one case the steps hide on purpose: contact during the auth/profile load, where
  // the gate still blocks (see the note in submit()) and the steps show nothing to finish.
  const scrollToMissing = () => {
    const target = pendingSteps[0]?.target ?? missing[0]?.key
    if (target) scrollToField(target)
  }
  /**
   * A step the button or a "Still needed" chip names, done rather than pointed at: "Add photos" OPENS THE PHOTO PICKER (2027-01-02,
   * /admin/insights: 49 of 80 "missing fields" taps lacked the photo). On a phone's start screen the photo box is already in view, so the
   * jump moved nothing: the biggest button on the page looked dead. Called inside the tap, which a file picker needs. The store apps offer
   * a camera tile beside the library, a choice this must not make for the seller, so there it stays a jump. Returns true when the picker was asked for.
   */
  const goToStep = (target: string): boolean => {
    scrollToField(target)
    if (target !== 'photo' || edit || nativeCamera) return false
    const input = document.querySelector<HTMLInputElement>('#pw-photo input[type="file"][accept^="image/"]')
    if (!input || input.disabled) return false
    input.click()
    return true
  }

  // ── Resume after sign-in: the seller pressed Publish as a guest and is now back, signed in, with
  // the account's details loaded. Ready → a one-tap "Publish now" banner (never an auto-submit, C26).
  // Phone missing → the form goes to the phone field once and says why, instead of a silent stop.
  const resumeReady = !edit && !submitted && publishIntentAt !== null && !!user && meLoaded
  const resumeCanPublish = resumeReady && missing.length === 0 && !submitting
  const resumeNeedsPhone = resumeReady && !phoneOk
  const resumePhoneShown = useRef(false)
  useEffect(() => {
    if (!resumeNeedsPhone || resumePhoneShown.current) return
    resumePhoneShown.current = true
    // After the paint that mounted the phone input (it replaces the Contact shimmer in this render).
    requestAnimationFrame(() => scrollToField('contactPhone'))
  }, [resumeNeedsPhone])
  // ⏱ THE INTENT EXPIRES IN THIS PAGE LOAD TOO, on the clock the restore path uses. A Publish that met
  // the gate here and was followed, much later, by an in-dialog sign-in would otherwise still offer
  // "Publish now"; at PUBLISH_INTENT_TTL_MS the intent is dropped (state, stored draft, address), which
  // is what takes resumeReady false. A timer, not a Date.now() in render: render stays pure, and the
  // banner's own tap re-checks the age, so a timer delayed by a throttled background tab cannot publish
  // a stale one either. Module helpers only, so the effect needs no function dependency.
  useEffect(() => {
    if (publishIntentAt === null) return
    const id = setTimeout(() => {
      setPublishIntentAt(null)
      dropStoredPublishIntent()
      stripResumeParam()
    }, Math.max(0, publishIntentAt + PUBLISH_INTENT_TTL_MS - Date.now()))
    return () => clearTimeout(id)
  }, [publishIntentAt])
  /** Leaving the flow without publishing: the intent goes (state AND the stored draft, since an
   *  unmount can beat the autosave), the draft itself stays for the TTL. */
  const dropPublishIntent = () => { setPublishIntentAt(null); dropStoredPublishIntent(); stripResumeParam() }
  /** "Use this price" on a restored draft: a NEW listing from the hand-off. The old draft (text, photos) is replaced, as the notice said. */
  const startFreshFromHandoff = (h: PriceHandoff) => {
    if (!handoffFits(h)) { clearHandoff(); setHandoffNotice(null); return } // nothing usable: the seller's draft stays untouched
    discardDraft()
    if (applyHandoff(h)) setHandoffNotice({ mode: 'applied', handoff: h })
    clearHandoff()
  }
  /** "Discard" on the restored-draft notice: an empty form, an empty draft (both halves), no intent. */
  const discardDraft = () => {
    try { localStorage.removeItem('eno-listing-draft') } catch {}
    clearHandoff() // an ignored price hand-off must not fill the NEXT post
    setHandoffNotice(null) // and its notice must not outlive the draft it asked about
    void clearDraftPhotos()
    dropPublishIntent()
    lostPhotoCount.current = 0
    carriedDescription.current = ''
    draftId.current = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
    for (const p of photos) if (p.url.startsWith('blob:')) URL.revokeObjectURL(p.url)
    media.setPhotos([])
    media.removeVideo()
    setCategorySlug(''); setSubcategorySlug(''); setListingType('sell'); setAttrs({}); setRanges({})
    setTitle(''); setDescription(''); setPrice(''); setNegotiable(false); setUrgent(false)
    setCondition(''); setBrand(''); setModel(''); setProvince(null); setWard(null); setNearby(null)
    setCatExpanded(false); setTouched({}); setAttempted(false); setError(''); setErrorAction(null); setJobTextHit(null); setContactFlagged(false); setReportFor(null)
    setDraftNotice(null)
    resetFill()
  }
  /**
   * "List another item" on the success screen. KEEPS what belongs to the SELLER — the area (and pin),
   * contact, the price type — and, in a moving sale, the category and its description (the sale's
   * context: pickup window, why everything goes). CLEARS what belongs to the ITEM: photos, video,
   * title, price, specifics, brand, and the category everywhere else.
   */
  const postAnother = () => {
    const movingSale = categorySlug === 'moving-sale'
    for (const p of photos) if (p.url.startsWith('blob:')) URL.revokeObjectURL(p.url)
    media.setPhotos([])
    media.removeVideo()
    lostPhotoCount.current = 0
    draftId.current = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
    const reset = categoryChangeReset(movingSale ? categorySlug : '')
    setCategorySlug(reset.categorySlug); setSubcategorySlug(reset.subcategorySlug); setAttrs(reset.attrs); setRanges(reset.ranges)
    setCondition(reset.condition); setBrand(reset.brand); setModel(reset.model); setListingType(movingSale ? reset.listingType : 'sell')
    setTitle(''); setPrice(''); setUrgent(false)
    if (!movingSale) setDescription('')
    // Kept context, not a draft: the autosave waits until the seller changes something.
    carriedDescription.current = movingSale ? description : ''
    setCatExpanded(false); setTouched({}); setAttempted(false); setError(''); setErrorAction(null); setJobTextHit(null); setContactFlagged(false); setReportFor(null)
    setCreatedId(null); setHeldSlot(null); setFirstListing(false); setPublishIntentAt(null); setDraftNotice(null)
    setSubmitted(false)
    resetFill()
    window.scrollTo({ top: 0, behavior: scrollBehavior() })
  }

  // ⚠️ EVERY EARLY RETURN BELOW IS A PUBLISH THAT NEVER REACHES THE SERVER, so /api/listings'
  // own counter cannot see it and the funnel would read "0 refused" no matter how many sellers
  // gave up here. Fire-and-forget, never awaited, errors swallowed: counting an abandonment must
  // not be able to delay or break the publish it is counting.
  const countAttempt = (outcome: ClientPublishOutcome, fields?: readonly string[]) => {
    // ⚠️ NEW LISTINGS ONLY. This same submit() also serves the EDIT flow — it PATCHes
    // /api/listings/<id> when `edit` is set — and that asymmetry would have quietly corrupted
    // every number on the funnel page: an edit bounced by client validation would file a REFUSAL,
    // while an edit that succeeds is a PATCH that /api/listings' POST wrapper never sees, so it
    // could never file the matching success. Edits would have contributed only failures, dragging
    // the success rate down by an amount nobody could account for. Two reviewers found this
    // independently, which is a fair signal it was not obvious.
    if (edit) return
    try {
      void fetch('/api/listings/publish-attempt', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        // `fields`: which checklist keys a missing-fields tap lacked (publish-funnel-codes.ts MISSING_FIELD_KEYS).
        body: JSON.stringify(fields && fields.length > 0 ? { outcome, fields } : { outcome }),
        // keepalive so the count survives a navigation started moments later. ⚠️ openSignIn()
        // itself only opens a DIALOG — a reviewer was right that the old comment overstated this —
        // but choosing Google inside that dialog IS a full-page redirect, which is exactly the
        // branch client_signin_required marks.
        keepalive: true,
      }).catch(() => {})
    } catch { /* a counter must never break a publish */ }
  }

  const submit = async () => {
    if (submittingRef.current || submitting) return
    // Signed in, profile not here yet: the Publish button shows "Loading your details…" and a tap does
    // nothing. It used to fall through to scrollToMissing() and land on a still-shimmering Contact
    // section with no message (the wart the note below describes).
    if (profileLoading) return
    // ⚠️ CLEARED HERE, BEFORE THE CLIENT CHECKS — not only once the request starts. Every early
    // return below calls setError without touching errorAction, so a retry after an identity refusal
    // that then failed a client check (banned words, contact info) showed the new error beside a
    // stale "Verify your identity" button.
    setErrorAction(null)
    // Missing required fields → don't silently no-op: flag them all in red and jump
    // to the first so the user sees exactly what's left.
    if (missing.length > 0) {
      // ⚠️ DO NOT COUNT THE /api/me LOADING RACE. Right after in-dialog sign-in `isGuest` flips
      // false, which swaps the checklist's `signin` row for a `contact` row — but contactName and
      // contactPhone are still '' until the /api/me effect lands. A tap in that window is a real
      // bounce, yet it is OUR round trip, not a seller who forgot something, and counting it would
      // inflate client_missing_fields at exactly the moment we most want the sign-in numbers to be
      // trustworthy. Only the narrow case is excluded: contact is the SOLE missing item and the
      // profile has not arrived.
      //
      // ⚠️ THE CHECK ITSELF IS DELIBERATELY LEFT ALONE. Gating `ok` on meLoaded would let submit()
      // proceed with an empty phone and be rejected by the server for invalid_input — a round trip
      // and a worse message, in exchange for nothing. Blocking here is correct; only the counting
      // was wrong. (The wart where the scroll landed on a still-shimmering Contact section with
      // no error text is fixed above: while the signed-in profile loads, a tap returns before here.)
      const contactStillLoading = !meLoaded && missing.length === 1 && missing[0].key === 'contact'
      // The breakdown leaves `contact` out while /api/me is still loading, for the same reason: not the seller's gap.
      if (!contactStillLoading) countAttempt('client_missing_fields', missing.filter((m) => meLoaded || m.key !== 'contact').map((m) => m.key))
      // The button says "Add photos" and a tap adds them: no Publish was asked for, so nothing turns red. Still counted above, as a
      // step tap (publish-funnel-report.ts stepTaps), so the page shows whether sellers get past the photo.
      if (nextStep && pendingSteps[0]?.key === 'photo' && goToStep('photo')) return
      setAttempted(true); scrollToMissing(); return
    }
    // Catch fixable issues client-side so they're noted BEFORE submitting (the server
    // enforces the same rules). Contact info / addresses stay off the public listing —
    // buyers reach sellers in-app.
    // Screen the contact NAME on its own and FIRST. It was previously concatenated into
    // one blob with the title and description, so an email in the account's name produced
    // "remove it from your listing" on a listing that was already clean — an unfixable
    // dead end, because the name isn't editable from this screen.
    if (containsPhoneNumber(contactName) || containsContactInfo(contactName)) {
      countAttempt('client_contact_in_name')
      setError(t('Tên liên hệ của bạn không được là email hay số điện thoại. Hãy đổi tên hiển thị trong Cài đặt rồi đăng lại.', "Your contact name can't be an email address or phone number. Change your display name in Settings, then post again."))
      return
    }
    const listingText = `${title} ${description}`
    if (containsPhoneNumber(title) || containsPhoneNumber(description) || containsContactInfo(listingText)) {
      countAttempt('client_contact_in_text')
      setContactFlagged(true)
      setError(contactInTextMsg)
      const field = fieldFor('contact_in_text')
      if (field) scrollToField(field)
      return
    }
    const blob = `${title} ${description} ${contactName}`
    if (findBannedWord(blob)) {
      countAttempt('client_banned_words')
      setError(t('Tin của bạn có từ ngữ không được phép. Vui lòng chỉnh sửa rồi đăng lại.', "Your listing contains a word that isn't allowed. Please edit it and try again."))
      const field = fieldFor('banned_words')
      if (field) scrollToField(field)
      return
    }
    // Draft-first: the listing is ready — NOW ask for the account. The text draft
    // is already in localStorage and the photos in IndexedDB (both survive an OAuth
    // redirect for DRAFT_TTL_MS); in-dialog OTP/email keeps them in memory too. After
    // sign-in the /api/me effect fills contact info.
    if (!user) {
      // ⚠️ THE MOST VALUABLE ONE. The form was complete and VALID and we asked for an
      // account — so this separates "could not fill the form" from "would not make an
      // account", opposite problems with opposite fixes. It is also the exact point where the
      // onboarding bounce used to destroy photos (1298c088), and nothing else can tell us
      // whether that fix helped.
      countAttempt('client_signin_required')
      // Remember that Publish was pressed — in the draft (autosave writes it) and in the address the
      // dialog sends the visitor back to, so a Google round trip comes back to a one-tap "Publish now".
      setPublishIntentAt(Date.now())
      setResumeParam(true)
      // Closed WITHOUT signing in (×, Esc, the backdrop): that Publish is abandoned, so a later and
      // unrelated sign-in — the AI gate, the header — must not come back offering "Publish now".
      openSignIn({
        publish: { title: title.trim(), price: salaryPaid || !Number(price) ? '' : `${formatMoneyFull(Number(price), '₫', moneyLocale(lang))}${priceUnit ? ` ${priceUnit}` : ''}`, image: photos[0]?.url },
        note: mediaVideo?.file ? videoGateNote : undefined,
        onDismiss: dropPublishIntent,
      })
      return
    }
    submittingRef.current = true
    setSubmitting(true)
    setError('')
    setJobTextHit(null)
    try {
      // Photo upload + the video sign→PUT→complete→transcode-poll pipeline moved
      // VERBATIM into usePostMedia (use-post-media.ts) — same order, same thrown
      // codes ('upload' / 'video' / 'video_hevc') that the catch below maps to copy.
      const imageUrls = await uploadPhotos((done, total) => setPublishStep({ kind: 'photos', done, total }), categorySlug, { subcategory: subcategorySlug || null, seller: mySellerId })
      if (mediaVideo?.file) setPublishStep({ kind: 'video' })
      const videoUrl = await resolveVideoUrl()
      setPublishStep({ kind: 'saving' })

      const payload = {
        categorySlug,
        subcategorySlug: subcategorySlug || null,
        listingType,
        // Answered facets — and each multi-select one (apartment amenities) as its list of picks, sent even when empty:
        // the server replaces it only when named (post-wizard-payload.ts attributesPayload).
        attributes: attributesPayload(attrs, attrFacets, { hiring: hiringPost }),
        // Precise numeric specs → dedicated columns (year/mileageKm/engineL/salaryM). A spec cleared on
        // an edit is sent as null, and a JOB'S SALARY is sent on every edit — the rules and why are in
        // post-wizard-payload.ts.
        ...rangeColumnsPayload(
          rangeFacetsFor(categorySlug, subcategorySlug),
          ranges,
          edit as unknown as Record<string, unknown> | undefined,
          salaryFacet?.range.column,
        ),
        title: title.trim(),
        description: description.trim(),
        // ⛔ NO PRICE ON A JOB: the server derives it from salaryM and would ignore one anyway (paysSalary).
        ...(salaryPaid ? {} : { price: Number(price) }),
        negotiable: salaryPaid || listingType === 'wanted' ? false : negotiable, // a Wanted ad takes no offers (taxonomy offerlessType)
        // A NEW rental never goes out urgent — the row is hidden for it, and a restored draft or an AI
        // fill must not carry an invisible "Bán gấp" through. An edit keeps what the listing has.
        urgent: !edit && listingType === 'rent' ? false : urgent,
        district: district || null,
        city: province?.name || null,
        location: ward?.name || province?.name || null,
        lat: nearby?.lat ?? null,
        lng: nearby?.lng ?? null,
        condition: hasCondition ? condition || null : null,
        // ⛔ Never `brand: null` for a field the seller cannot see on an EDIT that kept its subcategory —
        // an apartment rental hides Brand, and a null would clear the brand the listing already has —
        // but an edit that MOVED it to a brandless subcategory clears it (post-wizard-payload.ts).
        ...brandModelPayload({ showBrand, brand, model, edit: !!edit, subcategoryChanged: !!edit && (subcategorySlug || null) !== (edit.subcategorySlug || null) }),
        images: imageUrls,
        video: videoUrl,
        contactName: contactName.trim(),
        contactPhone: contactPhone.trim(),
      }
      // Edit → PATCH the existing listing; new post → POST.
      const res = await fetch(edit ? `/api/listings/${edit.id}` : '/api/listings', {
        method: edit ? 'PATCH' : 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      })
      if (!res.ok) {
        // The code is the message (the catch below words it); `detail` rides along — provider_licence_invalid names the
        // field at fault there ('<field>:<reason>'), and the jump follows it.
        const refused = (await res.json().catch(() => ({}))) as { error?: string; detail?: unknown }
        throw Object.assign(new Error(refused?.error || 'Failed'), { detail: typeof refused?.detail === 'string' ? refused.detail : undefined })
      }
      // The aisle a held save waits in: the form's own (the edit's, or the seller's pick). The form never sends a post its
      // words file in an aisle unpicked (licenceGuess), so the fallback is only for a server that read one anyway.
      const heldAisle: LicenceSlot = licenceSlot ? (subcategorySlug as LicenceSlot) : 'visa-legal'
      if (edit) {
        // ⛔ AN EDIT THE SERVER HOLDS FOR THE LICENCE CHECK (`held`, updateListingCore — owner 2026-10-14): a move into or
        // between e-Visa and Legal & permits, a changed licence value, or any save of a listing not approved yet. Its page
        // is not public now, so the seller goes to the dashboard (where its chip reads the generic "Held") with the reason,
        // in that aisle's words — not to a 404.
        const saved = (await res.json().catch(() => ({}))) as { held?: boolean; unpublished?: boolean }
        // ⛔ A STORE-REVIEW SEAT'S EDIT (`unpublished`, updateListingCore — round 5): the row is not public after the save,
        // and no check will publish it, so its page would 404. The dashboard with the one neutral line — never a licence
        // toast, never the listing page. Only a seat's row is ever answered so: every other account's edit is as before.
        if (saved.unpublished) {
          subtleToast(notPublicSavedLine(t))
          router.push('/dashboard')
          return
        }
        if (saved.held) {
          // A held save on a form no longer in either aisle is a move OUT of an unchecked listing: off the site, but not
          // waiting for a licence any more — its own words (commit gate).
          subtleToast(licenceSlot ? licenceHeldToast(heldAisle, t) : licenceMovedOutToast(t))
          router.push('/dashboard')
          return
        }
        // landing on the updated listing IS the confirmation
        router.refresh() // drops the page a card may have warmed before the edit (warm-listing.ts), so the push reads the saved one
        router.push(`/listings/${edit.id}`)
        return
      }
      const created = (await res.json().catch(() => ({}))) as { id?: string; verified?: boolean; held?: boolean }
      // A job's salary is not a sale value — the post event carries 0 for one (as the server's CAPI Lead does).
      // ⛔ post_listing = a PUBLIC listing (outcome-contract.ts): a row the server held for a licence / store-review check
      // answers `verified: false` and is not public, so it is not a post yet.
      // A held row still gets its outcome-session CLAIM (no GA event): the cohort export judges "first valid public listing" from the row's
      // state when it is read, so a listing approved later is credited to the session that created it (docs/outcome-contract.md).
      if (created.id && !(created.verified === true && !created.held)) beaconAction('listing', created.id)
      if (created.verified === true && !created.held) trackPostListing({ id: created.id, title: title.trim(), price: salaryPaid ? 0 : Number(price), currency: 'VND', category: cat?.name || categorySlug, district: district || undefined })
      try { localStorage.removeItem('eno-listing-draft') } catch {}
      clearHandoff() // a hand-off the seller ignored in "ask" mode must not fill their next post
      setHandoffNotice(null)
      void clearDraftPhotos()
      // Published — by the resume banner or the ordinary button alike: the intent is spent, and
      // `?resume=publish` leaves the address (a reload of the success screen is not a sign-in return).
      setPublishIntentAt(null)
      stripResumeParam()
      // First-ever publish gets a distinct celebration moment on the success
      // screen (device-local flag — celebration-grade accuracy is fine).
      try {
        setFirstListing(!localStorage.getItem('eno-posted-before'))
        localStorage.setItem('eno-posted-before', '1')
      } catch {}
      setCreatedId(created.id ?? null)
      // `held: true` = a listing waiting for eno's licence check in e-Visa or Legal & permits (createListingCore): the
      // success screen says so, in that aisle's words, instead of "Your listing is live!". ⛔ ONLY `held` shows the licence
      // screen (opus, round 3b): `verified: false` WITHOUT it is a listing stored unpublished in any aisle and never shown
      // publicly (a store-review seat's post, review-seat-accounts.ts) — a neutral line, never a licence request.
      setHeldSlot(created.held === true ? heldAisle : created.verified === false ? 'not-public' : null)
      // hapticConfirm, NOT haptic(18). haptics.ts names this exact case in its own docblock —
      // "a listing published" — and this line is the moment it describes. It used to fire a plain
      // tap: the screen threw a party (mascot + "Your first listing is live!") while the hand got
      // the same buzz as scrolling a chip. The edit path returns earlier, so this can only fire on
      // a genuine new publish, never on a PATCH.
      hapticConfirm()
      setSubmitted(true)
      // The success screen replaces the whole form: start it at its top, or a form sent from the bottom bar lands the
      // reader mid-page below the mascot and the headline (Emil audit, tier 4). Not inside the dashboard: onPosted
      // switches its tab, and the page there is the dashboard's to place (review).
      if (!embedded) { try { window.scrollTo({ top: 0 }) } catch { /* no scrolling here */ } }
      onPosted?.() // embedded in dashboard → refresh listings + switch tab
    } catch (e) {
      const msg = e instanceof Error ? e.message : ''
      // ⚖️ THE SELLER IDENTITY GATE (NĐ 248/2026) — only while it is enforced. A legal block, not a
      // content one: nothing in the form fixes it, so the message names the next step and a button
      // beside it takes them there.
      // ⚠️ THE VERIFY BUTTON OPENS A NEW TAB, AND THE COPY PROMISES NO SAVED DRAFT. The draft (text in
      // localStorage, photos in IndexedDB) expires after DRAFT_TTL_MS — 15 minutes — while a pending
      // review takes up to a working day, so navigating this tab away would lose the photos and the
      // text alike. Keeping this tab open is the only thing that actually keeps the work.
      const detail = e instanceof Error && typeof (e as Error & { detail?: unknown }).detail === 'string' ? (e as Error & { detail: string }).detail : undefined
      const identityMsg = identityBlockMessage(msg, tr)
      setErrorAction(identityBlockAction(msg))
      // A job-text refusal names the field and the words ('<field>:<snippet>'): kept for the note under that field.
      setJobTextHit(isJobTextBlockCode(msg) ? splitJobTextDetail(detail) : null)
      if (identityMsg) { setError(identityMsg); hapticError(); console.error(e); return }
      // The save's own photo screen names the photos: their tiles are marked as an upload refusal marks them.
      if (msg === 'photo_not_allowed') media.markRefusedUrls(parsePhotoRefusalDetail(detail))
      setError(
        // ⚠️ THE THREE SPECIFIC CAUSES COME FIRST, because "try again" is actively wrong for all
        // of them: a rejected format or an oversized file will fail identically forever, and a
        // rate-limited caller retrying only digs deeper. Only the residual 'upload' — a genuine
        // transient — deserves the retry wording.
        // ⚠️ NO APOSTROPHES IN THESE STRINGS, AND THAT IS NOT A STYLE CHOICE.
        // gen-ui-strings.mjs harvests `t('…', '…')` with a regex that matches SINGLE-quoted
        // arguments only. An English half containing an apostrophe has to be written with
        // double quotes, which the pattern cannot see — so the string silently never reaches
        // the catalogue and the ~11 machine-translated languages fall back to English. Two of
        // these three did exactly that until a reviewer noticed the generated file gained only
        // one pair; verified by grepping ui-strings.ts, not by rereading the regex. Same family
        // as the template-literal trap already documented in set-password-form.tsx.
        msg === 'upload_type'
          ? t('Định dạng ảnh này không được hỗ trợ. Hãy dùng ảnh JPG, PNG hoặc WebP.', 'That photo format is not supported — use a JPG, PNG or WebP.')
          : msg === 'upload_size'
          ? t('Ảnh quá lớn (tối đa 12MB). Hãy chọn ảnh nhỏ hơn.', 'That photo is too large (12MB max) — pick a smaller one.')
          : msg === 'upload_broken'
          ? t('Không đọc được một ảnh trong số này. Hãy bỏ ảnh đó ra rồi đăng lại.', 'One of those photos could not be read — remove it and post again.')
          // The photo check (owner, 2026-11-15): the refused tiles are marked, each with its own line.
          : msg === 'upload_photo_refused' || msg === 'photo_not_allowed'
          ? t('Một số ảnh không được phép — hãy bỏ các ảnh được đánh dấu rồi đăng lại.', 'Some photos are not allowed — remove the marked ones and post again.')
          : msg === 'upload_rate_limited'
          ? t('Bạn đã tải lên quá nhiều ảnh trong một giờ. Hãy đợi một lát rồi thử lại.', 'You have uploaded a lot of photos this hour — wait a little and try again.')
          : msg === 'upload'
          ? t('Không tải được ảnh, vui lòng thử lại.', 'Could not upload your photos — please try again.')
          : msg === 'video'
          ? t('Không tải được video, vui lòng thử lại.', 'Could not upload your video — please try again.')
          : msg === 'video_hevc'
          ? t('Không xử lý được video HEVC này. Hãy xuất lại dạng MP4 (H.264): trên iPhone bật Cài đặt → Camera → Định dạng → Tương thích nhất.', "Couldn't process this HEVC video. Export it as MP4 (H.264) — on iPhone: Settings → Camera → Formats → Most Compatible.")
          : msg === 'contact_in_name'
          ? t('Tên liên hệ của bạn không được là email hay số điện thoại. Hãy đổi tên hiển thị trong Cài đặt rồi đăng lại.', "Your contact name can't be an email address or phone number. Change your display name in Settings, then post again.")
          : msg === 'no_phone_in_listing' || msg === 'contact_in_text'
          ? contactInTextMsg
          : msg === 'banned_words'
          ? t('Tin của bạn có từ ngữ không được phép. Vui lòng chỉnh sửa rồi đăng lại.', "Your listing contains a word that isn't allowed. Please edit it and try again.")
          // The urgent quota is ONE pool per seller across sales and jobs (src/lib/urgent.ts), so a job's
          // copy names its own chip ("Tuyển gấp") while counting the same two slots.
          : msg === 'urgent_quota'
          ? (salaryPaid
              ? t('Bạn đã có 2 tin gấp ("Tuyển gấp" hoặc "Bán gấp") đang chạy — chờ một tin hết hạn rồi thử lại.', 'You already have 2 urgent listings running (urgent hiring or urgent sale) — wait for one to expire and try again.')
              : t('Bạn đã có 2 tin "Bán gấp" đang chạy — chờ một tin hết hạn rồi thử lại.', 'You already have 2 urgent listings running — wait for one to expire and try again.'))
          : msg === 'urgent_cooldown'
          ? (salaryPaid
              ? t('Tin này vừa hết hạn "Tuyển gấp" — có thể bật lại sau 7 ngày.', 'This job just finished an urgent-hiring run — you can turn it on again after 7 days.')
              : t('Tin này vừa hết hạn "Bán gấp" — có thể bật lại sau 7 ngày.', 'This listing just finished an urgent run — you can turn it on again after 7 days.'))
          : msg === 'duplicate_listing'
          ? (salaryPaid
              ? t('Bạn đã có tin tuyển dụng đang hiển thị cho vị trí này. Vào Tin đăng để chỉnh sửa thay vì đăng lại.', 'You already have a live post for this job. Open My Listings to edit it instead of posting it again.')
              : t('Bạn đã có tin đang hiển thị cho sản phẩm này. Vào Tin đăng để chỉnh sửa hoặc xác nhận còn hàng thay vì đăng lại.', "You already have a live listing for this item. Open My Listings to edit it or confirm it's still available instead of posting it again."))
          // The listing guard (listing-guard.ts, owner 2026-11-22): a real price, and an offer rather than an advert.
          : msg === 'price_required'
          ? t('Hãy nhập giá thật, từ 1.000 đ trở lên. Nếu miễn phí, hãy chọn Cho tặng.', 'Enter the real price, at least 1,000 VND. If it’s free, choose Free.')
          : msg === 'price_placeholder'
          ? t('Giá này có vẻ chưa phải giá thật — hãy nhập đúng giá bạn muốn bán.', 'That price looks like a placeholder — enter your real asking price.')
          : msg === 'listing_check_limit'
          ? t('Hôm nay bạn đã đăng hoặc sửa rất nhiều tin — hãy thử lại vào ngày mai.', 'You’ve posted or edited a lot of listings today — try again tomorrow.')
          : msg === 'home_rental_category'
          ? t('Đây là nhà cho thuê nên thuộc danh mục Cho thuê. Hãy chọn Cho thuê rồi đăng lại.', 'This is a home for rent, so it belongs in Rentals. Choose Rentals, then post it again.')
          : msg === 'not_a_listing'
          ? t('Tin này giống quảng cáo cho cửa hàng hoặc sự kiện. Hãy đăng một món đồ, chỗ ở hoặc dịch vụ cụ thể, kèm giá.', 'This reads like an advert for a business or event. Post one item, place or service you’re offering, with its price.')
          : msg === 'location_required'
          ? (salaryPaid
              ? t('Hãy chọn vị trí cho tin tuyển dụng — ứng viên cần biết nơi làm việc.', 'Pick a location for your job — candidates need to know where the work is.')
              : t('Hãy chọn vị trí cho tin đăng — người mua cần biết món đồ ở đâu.', 'Pick a location for your listing — buyers need to know where the item is.'))
          // A teacher's job-seeker post (taxonomy.ts TEACHER_SEEKING_POST): the form holds it, so this is a keyword guess of
          // Teaching or a stale form — hence the way out at the end. The same sentences as TEACHER_PROFILE_REFUSAL, typed
          // here for the i18n harvest.
          : msg === 'teacher_profile_instead'
          ? t('Giáo viên tìm việc: hãy tạo hồ sơ giáo viên. Các trường tìm hồ sơ giáo viên và nhắn tin trực tiếp cho bạn. Bạn đang tuyển giáo viên? Hãy chọn Tuyển dụng. Không tìm việc dạy học? Hãy chọn danh mục con khác.', 'Teachers looking for work: create a teacher profile instead. Schools search teacher profiles and message you directly. Hiring a teacher? Choose Hiring. Not looking for teaching work? Pick another subcategory.')
          // The job-text screen's refusals (job-listing.ts jobTextProblem, 2026-10-18 — it ships with the "Hiring? Post your
          // job ad" prompt; hiring posts, both editions): each names the kind of line, the words themselves show under the
          // field (titleNote / descNote, else jobTextOffForm), and the jump goes there (fieldFor). The same sentences as
          // the routes' `message` (job-listing.ts JOB_TEXT_REFUSAL), typed here for the i18n harvest.
          : msg === 'job_residence_wording'
          ? t('Tin tuyển dụng trên eno không được nhắc đến visa (thị thực) hay thẻ tạm trú — hãy xóa phần đó. Bạn vẫn có thể nhắc đến giấy phép lao động.', 'Job ads on eno can’t mention visas or residence cards — remove that line. A work permit is fine to mention.')
          : msg === 'job_discrimination'
          ? t('Tin tuyển dụng không được nêu yêu cầu về tuổi, giới tính, chủng tộc, quốc tịch hay ngoại hình — hãy xóa phần đó.', 'Job ads can’t set an age, gender, race, nationality or appearance requirement — remove that line.')
          : msg === 'job_candidate_fee'
          ? t('Tin tuyển dụng không được nhắc đến phí hay tiền đặt cọc mà ứng viên phải nộp — hãy xóa phần đó.', 'Job ads can’t mention a fee or deposit for candidates — remove that line.')
          : msg === 'job_adult_venue'
          ? t('Tin tuyển dụng không được nhắc đến việc làm ở karaoke, massage, hộp đêm hay làm tiếp viên nhà hàng — hãy xóa phần đó.', 'Job ads can’t mention karaoke, massage, nightclub or hostess work — remove that line.')
          : msg === 'photo_required'
          ? t('Cần ít nhất một ảnh để đăng tin.', 'You need at least one photo to post.')
          : msg === 'photos_min'
          ? (minPhotos === 1
              ? t('Cần ít nhất 1 ảnh.', 'You need at least 1 photo.')
              : t('Cần ít nhất 3 ảnh từ các góc khác nhau (không phải cùng một ảnh lặp lại).', 'You need at least 3 photos from different angles (not the same photo repeated).'))
          : msg === 'account_restricted'
          ? t('Tài khoản của bạn đang bị hạn chế do điểm uy tín thấp. Bạn có thể đăng lại khi điểm uy tín phục hồi.', "Your account is restricted due to a low trust score. You can post again once your trust score recovers.")
          : msg === 'account_held'
          ? t('Tin đăng của bạn đang tạm dừng trong khi chúng tôi xem xét một báo cáo — xem chi tiết và khiếu nại trong trang quản lý.', 'Your listings are paused while we review a report — see your dashboard for details and to appeal.')
          : msg === 'account_suspended'
          ? t('Tài khoản của bạn đang tạm ngưng nên chưa thể đăng tin — xem chi tiết trong trang quản lý.', 'Your account is suspended, so posting is paused — see your dashboard for details.')
          // ⚠️ THE NUMBER COMES FROM THE CONSTANT, NEVER RETYPED. It said "8" while the server
          // enforced ENFORCEMENT.PROBATION.MAX_ACTIVE_LISTINGS, so raising the cap to 30 would
          // have left every blocked seller reading a limit that had not been true since the
          // change — the same trap `minPhotosFor` exists to prevent on the photo gate.
          // enforcement-machine.ts is the PURE state machine (no DB, no server-only), so the
          // client can import it; enforcement.ts, which cannot, is not what is imported here.
          : msg === 'probation_listing_cap'
          ? `${t('Tài khoản mới có thể giữ tối đa', 'New accounts can keep up to')} ${ENFORCEMENT.PROBATION.MAX_ACTIVE_LISTINGS} ${t('tin đang đăng — hãy đánh dấu đã bán một tin, hoặc chờ tài khoản đủ 30 ngày.', 'active listings — mark something sold or wait until your account is 30 days old.')}`
          // After a scam-hold RELEASE (released-charge-gate.ts): posting is back, capped while the
          // confirmed report stands. Same rule as above — the number from the constant.
          : msg === 'released_charge_listing_cap'
          ? `${t('Tạm dừng đã được gỡ, nhưng báo cáo đã xác nhận vẫn còn trong hồ sơ của bạn, nên bạn chỉ được giữ tối đa', 'Your hold was released, but the confirmed report stays on your record, so you can keep up to')} ${ENFORCEMENT.SCAM_RELEASED.MAX_ACTIVE_LISTINGS} ${t('tin đang đăng. Hãy đánh dấu đã bán hoặc ẩn một tin để đăng tin mới.', 'active listings. Mark one sold or hide one to post a new listing.')}`
          : msg === 'phone_taken'
          ? t('Số điện thoại này đã được một tài khoản khác sử dụng. Mỗi số chỉ dùng cho một tài khoản.', 'This phone number is already used by another account. Each number belongs to one account.')
          // The licence aisles (owner, 2026-10-14): the server's word on the provider's two values — the form runs the same
          // rules first, so these arrive only if the two ever disagree; the jump below goes to the field (fieldFor).
          : msg === 'provider_licence_required'
          ? t('Hãy nhập tên doanh nghiệp đã đăng ký và số giấy phép — tin e-Visa và Giấy tờ & pháp lý cần cả hai.', 'Add the business’s registered name and licence number — e-Visa and Legal & permits listings need both.')
          : msg === 'provider_licence_invalid'
          ? t('Hãy kiểm tra thông tin giấy phép: có một mục chưa hợp lệ.', 'Check the licence details: one of them cannot be accepted as written.')
          // The listing changed between the save's read and its write (R2, plan review 2026-10-14: updateListingCore writes
          // only over the row as it read it, so a save racing eno's licence approval cannot leave a public listing showing
          // values nobody checked) — nothing was written; a reload shows the listing as it now is. The SAME sentences as the
          // route's `message` (licence-check-copy.ts LISTING_CHANGED_COPY), so the web and the native apps say one thing.
          : msg === 'listing_changed'
          ? t('Tin này đã thay đổi trong lúc bạn chỉnh sửa — hãy tải lại rồi thử lại.', 'This listing changed while you were editing it — reload it and try again.')
          // A hiring post's apply-by day (apply-by.ts): the form checks the same window first, so these arrive only from a
          // form left open across midnight or a stale tab; the jump goes to the field (fieldFor).
          : msg === 'apply_by_required' || msg === 'apply_by_invalid'
          ? applyByErrText
          : t('Không gửi được, vui lòng thử lại.', 'Could not submit — please try again.'),
      )
      // ⚠️ THE REJECTION HAS TO BE FELT, NOT JUST PRINTED — this is the FIRST call site
      // hapticError has ever had. It shipped finished and documented and never once played,
      // while hapticConfirm fires on success just above. That asymmetry is worse than having
      // neither: the hand learns "buzz = it worked", so silence after a Publish tap reads as
      // success while the screen says the opposite. Every branch above is a submission the
      // app REJECTED, which is exactly the case haptics.ts reserves this texture for — and
      // deliberately NOT the ordinary gates (a sign-in prompt buzzing here would read as
      // punishment, which that same docblock warns against).
      hapticError()
      console.error(e)
      // The jump that comes with the message, to the field it is about (fieldFor) — after the paint that shows it.
      if (msg === 'contact_in_text') setContactFlagged(true)
      const field = fieldFor(msg, detail)
      if (field) requestAnimationFrame(() => scrollToField(field))
    } finally {
      submittingRef.current = false
      setSubmitting(false)
      setPublishStep(null)
    }
  }
  /** "Đăng tin ngay" on the resume banner. The intent is consumed first (so the banner cannot fire
   *  twice), and its AGE is checked at the tap — an intent past PUBLISH_INTENT_TTL_MS publishes
   *  nothing, even if the expiry timer has not run yet (a throttled background tab). */
  const publishFromResume = () => {
    const fresh = publishIntentAt !== null && Date.now() - publishIntentAt < PUBLISH_INTENT_TTL_MS
    dropPublishIntent()
    if (fresh) void submit()
  }

  // Once anything is given, the form stays open: clearing the title to retype it must not bring the start screen back.
  const given = !!(photos.length || mediaVideo || categorySlug || title || description || price)
  useEffect(() => { if (given) setStartOpen(true) }, [given])
  if (submitted) {
    return <PostSuccess firstListing={firstListing} createdId={createdId} held={heldSlot} title={title} price={salaryPaid ? '' : price} job={salaryPaid} takesOffers={takesOffers({ negotiable, listingType })} onPostAnother={embedded ? undefined : postAnother} t={t} />
  }

  // What the running Publish is doing — beside the button, in the mobile bar's slot and under the desktop button.
  const publishProgress = !submitting || !publishStep ? null
    : publishStep.kind === 'photos' ? `${t('Đang tải ảnh lên', 'Uploading photos')} ${publishStep.done}/${publishStep.total}…`
    : publishStep.kind === 'video' ? t('Đang xử lý video — có thể mất vài phút…', 'Processing your video — this can take a few minutes…')
    : edit ? t('Đang lưu…', 'Saving…') : t('Đang đăng…', 'Posting…')
  // ⚠️ WHY A PUBLISH STOPPED, NEXT TO THE BUTTON THAT WAS PRESSED. The form's own error line sits at its foot —
  // off-screen on a phone, under a desktop Publish that is pinned at the top — so the button just went back to
  // "Publish listing" with no visible reason (Emil-skills audit, publish). That line keeps role="alert" and is
  // what a screen reader hears; these copies are for the eye, so they are aria-hidden rather than heard twice.
  const publishStopped = !submitting && error ? error : null

  const publishButtonProps = {
    onSubmit: submit,
    canSubmit,
    submitting,
    loadingProfile: profileLoading,
    edit: !!edit,
    missingCount: badgeCount,
    nextStep,
    t,
  }

  // The category grid shows until something is chosen, then folds into a summary row. AI autofill and a
  // restored draft set the category too, so they land folded as well.
  const showCatGrid = !categorySlug || catExpanded
  // Curated order, unlinked shelves behind "More…" (post-wizard-category.ts). A category already chosen
  // from behind it (or by AI / a restored draft) keeps the whole list open, so the chosen chip shows.
  const { primary: primaryCats, more: moreCats } = orderPostCategories(categories)
  const showMoreCats = moreCatsOpen || moreCats.some((c) => c.slug === categorySlug)
  const gridCats = showMoreCats ? [...primaryCats, ...moreCats] : primaryCats
  const chosenSub = subOptions.find((s) => s.slug === subcategorySlug)
  // A string, not JSX: the "›" separator is not translatable copy, and as a variable it is not a
  // JSX literal either (react/jsx-no-literals).
  const categorySummary = cat ? (chosenSub ? `${tr(cat.name, cat.nameVi)} › ${tr(chosenSub.name, chosenSub.nameVi)}` : tr(cat.name, cat.nameVi)) : categorySlug
  const copy = postCopyFor(categorySlug, subcategorySlug)
  // "Suggestion: Phones?" under the title (sell-11): the keyword match the server already uses when a
  // post arrives with no subcategory, offered while the seller can still see it. Only a subcategory the
  // picker offers (subOptions — edition-aware), never the one already chosen, never one dismissed.
  // ⛔ AND NONE WHILE THE CHOSEN SUBCATEGORY'S OWN KEYWORDS MATCH THE TITLE (nav audit N11): "Tủ lạnh
  // Toshiba 180L" under Điện máy was nudged to "Tủ kệ?". The longest keyword now wins (taxonomy.ts), and
  // a title the seller's own pick already describes gets no second opinion at all.
  const chosenSubMatchesTitle = !!subcategorySlug && subcategoryMatchesText(categorySlug, subcategorySlug, title)
  const suggestedSlug = categorySlug && title.trim().length >= 3 && !chosenSubMatchesTitle ? suggestSubcategory(categorySlug, title) : undefined
  const subSuggestion = suggestedSlug && suggestedSlug !== subcategorySlug && suggestedSlug !== dismissedSuggestion
    ? subOptions.find((s) => s.slug === suggestedSlug)
    : undefined
  // A variable, not a JSX template literal (react/jsx-no-literals) — the name is the taxonomy's own.
  const subSuggestionLabel = subSuggestion ? `${t('Gợi ý', 'Suggestion')}: ${tr(subSuggestion.name, subSuggestion.nameVi)}?` : ''

  /** A new post with nothing in it yet: one photo button and three shelves (post-wizard-start.tsx), until anything is given. */
  const atStart = !edit && !embedded && !startOpen && !given
  /** …with the big photo button (the store apps keep their camera tiles): one column, one blue button, no empty preview beside it. */
  const startScreen = atStart && !nativeCamera
  const openWholeForm = () => {
    setStartOpen(true)
    requestAnimationFrame(() => document.querySelector<HTMLElement>('[data-category-grid] button')?.focus({ preventScroll: true }))
  }
  const fillNow: FormSnap = { categorySlug, subcategorySlug, listingType, attrs, ranges, condition, brand, model, title, description }
  // "Filled from your photo" stands while it is true and can be undone; after an edit, or another cover, the button is back.
  const undoable = !!fillWrote && fillWrote.cover === cover && sameForm(fillNow, fillWrote.after)
  const fillNote = !fill || !photos.length || (fill === 'done' && !undoable) || (fill === 'ask' && !askedByTap && !!categorySlug && !fillsFromPhoto(categorySlug)) ? null : (
    <PhotoFillNote
      state={fill}
      onYes={() => { writePhotoFill('on'); setFill(null); setAskedByTap(false); void autofillFromPhoto(!askedByTap) }}
      onNo={() => { writePhotoFill('off'); setFill(null); setAskedByTap(false) }}
      onUndo={undoable ? () => { forgetPhotoFill(); putBack(fillWrote!.before); setFill(null); setFillWrote(null); setPriceFirst(false) } : undefined}
      t={t}
    />
  )
  const payAndArea = (
    <>
          {/* Pay. A JOB gets its Salary section here and NO Price section at all (see salaryPaid);
              everything else keeps Price — moved verbatim to post-wizard-sections.tsx. */}
          {salaryPaid ? (
            salaryFacet && <SalarySection
              range={salaryFacet.range}
              salary={salary}
              setSalary={(v) => setRanges((prev) => ({ ...prev, [salaryFacet.key]: v }))}
              urgent={urgent}
              setUrgent={setUrgent}
              t={t}
            />
          ) : (
          <PriceSection
            mark={sectionMark('price')}
            price={price}
            setPrice={setPrice}
            touch={touch}
            errPrice={err.price}
            priceErr={priceErr}
            priceBand={priceBand}
            priceUnit={priceUnit}
            priceHeading={priceHeading}
            priceHint={priceHint}
            negotiable={negotiable}
            setNegotiable={setNegotiable}
            urgent={urgent}
            setUrgent={setUrgent}
            /**
             * ⛔ AND ON A `wanted` POST, BECAUSE THE OFFER MECHANIC IS SELLER-SIDE AND THIS POSTER
             * IS THE BUYER. "Accept offers" invites strangers to haggle DOWN a budget its author
             * is offering to PAY, and "Bán gấp"/urgent announces a seller in a hurry on a post with
             * nothing to sell. Both are the direction reversal this intent introduces, and both
             * were shipped unhandled in the first cut — the comment beside LISTING_TYPES said
             * anything reading listingType "has to account for that" and then only the price
             * heading did. Two reviewers called that out; this is the rest of it.
             * ⚠️ Reuses the SERVICES lever rather than adding a second one: services already sell
             * at a stated price with no offers and no urgency, which is exactly the shape wanted.
             */
            fixedPriceOnly={categorySlug === 'services' || listingType === 'wanted'}
            // A rental is not a sale in a hurry: no "Bán gấp" row (sell-13). Offers stay open.
            // ⚠️ EXCEPT ON AN EDIT OF A RENTAL THAT IS URGENT NOW (switched on before this rule): hiding
            // the row there left no way to end the run, since the edit resends `urgent` unchanged.
            hideUrgent={listingType === 'rent' && !edit?.urgent}
            // The tỷ (×1.000.000.000) chip only where a price in the billions is plausible — a car,
            // a house, a wholesale lot, or before a category says otherwise. On a phone it was one
            // mistap from a 1,000× price.
            maxFactor={!categorySlug || categorySlug === 'vehicles' || categorySlug === 'property' || listingType === 'wholesale' ? 1_000_000_000 : 1_000_000}
            t={t}
          />
          )}

          {/* Location — moved verbatim to post-wizard-sections.tsx (AreaFilter popover
              itself stays below, anchored to areaBtnRef) */}
          <LocationSection
            mark={sectionMark('location')}
            errLocation={err.location}
            areaLabel={areaLabel}
            areaBtnRef={areaBtnRef}
            setAreaOpen={setAreaOpen}
            useMyLocation={useMyLocation}
            locating={locating}
            t={t}
          />
    </>
  )

  // No bottom padding guess on the form root any more. It used to reserve a hardcoded 14rem for the
  // mobile publish bar — "coupled with nothing", in its own words, and re-guessed three times as the
  // bar grew. The bar is now ui/sticky-action-bar, which MEASURES its panel and publishes the height;
  // <StickyActionBarSpacer /> at the end of this tree reserves exactly that, chips or no chips.
  return (
    <div>
      {/* ⛔ ON A PHONE THESE TWO ARE THE TASK BAR (owner-approved 2026-11-16 on the hub, Q22: "yes if they are related to
          visual change"; cook r12 post-r12c). Below sm in a browser (the `post-bar` variant, globals.css) the Exit link and
          the h1 become one fixed 56px bar — × at the start, the title centred at 17px semibold — and the app header (header.tsx),
          this Exit row and the subtitle below go. It reverses r05's "the app header on every page" on the post flow only.
          The SAME two nodes at every width, so nothing is re-created: on a phone the link's word is sr-only and its name
          stays "Exit"; from sm up, and in the store apps (html.native), both are what they were. The h1 keeps `.h-display`
          and takes its 17px the canon's way (docs/design-language.md §1, as the /c/* phone H1 does): `--text-display`
          re-pointed at `--text-t-h3` on the element, never a `text-*` utility. Its weight is `.h-display`'s own 700, the
          app's semibold (the family ships 400 and 700 only, globals.css; the stills' 600 lands on that cut too). Its 56px
          line and −0.01em tracking are `!` utilities, because `.h-display` writes both as literal values — there is no
          variable to re-point, and a layered utility cannot beat the unlayered class any other way. */}
      {!embedded && (
        <div data-post-bar className="post-bar:fixed post-bar:inset-x-0 post-bar:top-0 post-bar:z-40 post-bar:flex post-bar:h-[calc(3.5rem+env(safe-area-inset-top))] post-bar:items-center post-bar:bg-background post-bar:shadow-[inset_0_-1px_0_var(--color-border)] post-bar:px-1.5 post-bar:pt-[env(safe-area-inset-top)]">
          {/* Exit is a <Link>, not an <a>: inside the Capacitor WebView a raw anchor is a fresh
              HTTP load of the live site — blank screen, full document teardown. The draft is
              already autosaved to localStorage, so a soft nav loses nothing.
              ⛔ A VIETNAMESE SELLER EXITS TO `/vi` (nav audit N6b): the plain `/` is the English-pinned pilot
              path (lang-pinned.ts), so `href="/"` dropped them on the English home. */}
          <Link href={localizedHref('/', lang)} onClick={dropPublishIntent} className="relative inline-flex items-center gap-1 text-sm font-medium text-muted-foreground hover:text-accent-foreground transition-colors cursor-pointer tap-44 post-bar:size-11 post-bar:justify-center post-bar:rounded-full post-bar:text-foreground post-bar:active:bg-tint">
            <ChevronLeft className="h-4 w-4 post-bar:hidden" />
            {/* ⛔ THE BARE ✕ THE OWNER SAW ON THE STILLS (cook r12 post-r12c), NOT `X`: `X` is the ringed close-circle every
                dialog and sheet draws. `XBare` is Solar's own bar crossed at ±45° through the icon pipeline
                (scripts/lucide-solar-map.mjs BARE_MARKS) — 14 of the 24 units, 2-unit arms, the stills' mark. Decorative:
                the link's name stays "Exit", from the sr-only word beside it. ⛔ In the CORE sprite (scripts/critical-icons.mjs):
                it is all a phone sees of Exit, painted on arrival, so a deferred ✕ was a blank 44px button for seconds. */}
            <XBare aria-hidden className="hidden size-6 post-bar:block" />
            <span className="post-bar:sr-only">{t('Thoát', 'Exit')}</span>
          </Link>
          <h1 className="mt-3 h-display text-foreground post-bar:absolute post-bar:inset-x-14 post-bar:bottom-0 post-bar:mt-0 post-bar:h-14 post-bar:truncate post-bar:text-center post-bar:[--text-display:var(--text-t-h3)] post-bar:leading-14! post-bar:tracking-[-0.01em]!">{edit ? t('Chỉnh sửa tin đăng', 'Edit listing') : t('Tạo tin đăng', 'Create a listing')}</h1>
        </div>
      )}
      {/* ⚠️ THE PREVIEW HALF OF THIS SENTENCE IS DESKTOP-ONLY, BECAUSE THE PREVIEW IS.
          The `<Preview>` aside is `hidden lg:block` (line ~1090), so on a phone this line
          promised a thing the viewport cannot show — the seller reads "your preview updates
          live", looks for it, and there is nothing. A first-run instruction that describes a
          UI the reader does not have is worse than no instruction: it makes them think they
          have missed something.
          Two spans rather than two full sentences so the shared clause is translated once. */}
      {/* ⚠️ THE EM-DASH SEPARATOR IS A LITERAL, NOT PART OF ANY TRANSLATED STRING. The first
          version passed ' — your preview updates live.' with a LEADING SPACE, and
          scripts/gen-ui-strings.mjs trims what it harvests — so the catalogue recorded
          '— your preview…' while the runtime asked for ' — your preview…'. The keys would never
          have matched, so the pre-warmed dictionary and any curated vi-override would silently
          no-op for the ~11 machine-translated languages and fall back to the lazy path. A
          reviewer caught it. Keep translated strings free of leading/trailing whitespace. */}
      {/* ⛔ `post-bar:hidden` — on a phone in a browser this line gives way to the task bar, and its guest half ("sign-in
          comes last") is said once, in the Contact section's one line, which is `post-bar:block` on the SAME variant
          (post-wizard-sections.tsx). Never `max-sm` on either side: the store apps (html.native) keep this line and never
          get that one, so no width or shell shows both or neither. Unconditional, not `!embedded`-gated, so an embedded
          wizard pairs the same way. */}
      <p className={cn('text-base text-body post-bar:hidden', !embedded && 'mt-1')}>
        {/* The start screen has no sections below to fill in: it says what a photo does. */}
        {startScreen ? (aiEnabled ? t('AI viết tin. Bạn chỉ cần đặt giá.', 'AI writes the listing. You add the price.') : t('Bắt đầu bằng một tấm ảnh.', 'Start with a photo.')) : <>
        {t('Điền các mục bên dưới', 'Fill in the sections below')}
        {' — '}
        <span className="hidden lg:inline">{t('bản xem trước cập nhật ngay.', 'your preview updates live.')}</span>
        {/* A guest's phone line says what desktop says under Publish (UI climb 2026-11-09): sign-in comes last. It was only in two
            grey Contact paragraphs at the very end. Signed in, the section marks now show what each section still needs.
            On a phone in a browser the whole line is hidden (`post-bar`, above) and a guest reads "Sign in when you
            publish" in Contact instead; from sm to lg, and in the store apps at any width, it stands. */}
        <span className="lg:hidden">{isGuest ? t('đăng nhập ở bước cuối, khi bạn đăng tin.', 'sign-in comes last, when you publish.') : t('kiểm tra lại từng mục trước khi đăng.', 'check each section before you publish.')}</span>
        </>}
      </p>
      {/* `post-bar:mt-0`: under the phone task bar the subtitle above is gone, so the first block starts at <main>'s own reserve. */}
      {handoffNotice && (
        <div className={cn('mt-4', !embedded && 'post-bar:mt-0')}>
          <PriceHandoffNotice
            mode={handoffNotice.mode} handoff={handoffNotice.handoff} locale={moneyLocale(lang)} t={t}
            onUse={() => startFreshFromHandoff(handoffNotice.handoff)}
            onKeep={() => { clearHandoff(); setHandoffNotice(null) }}
            onDismiss={() => setHandoffNotice(null)}
          />
        </div>
      )}
      {draftNotice && (
        <div className={cn('mt-4', !embedded && 'post-bar:mt-0')}>
          <DraftNotice photosKept={draftNotice.photosKept} askPhotos={draftNotice.askPhotos} onDiscard={discardDraft} onDismiss={() => setDraftNotice(null)} t={t} />
        </div>
      )}
      {/* Back from sign-in with a complete form: one tap publishes it. ui/alert (the canon's callout),
          role="status" so a screen reader hears it arrive without the urgency of the primitive's default
          role="alert"; the button consumes the intent before it submits. */}
      {resumeCanPublish && (
        <Alert role="status" tone="success" appearance="flat" size="md" icon={<Check className="h-4 w-4" />} title={t('Đã đăng nhập', 'You are signed in')} className={cn('mt-4 max-w-xl', !embedded && !draftNotice && 'post-bar:mt-0')}>
          <Button variant="cta" size="sm" type="button" className="mt-1.5" onClick={publishFromResume}>
            {t('Đăng tin ngay', 'Publish now')}
          </Button>
        </Alert>
      )}

      <div className={cn('mt-8 grid grid-cols-1 gap-10', startScreen ? 'lg:grid-cols-[minmax(0,1fr)_22rem] lg:gap-y-4' : 'lg:grid-cols-[1fr_19rem]', !embedded && !draftNotice && !resumeCanPublish && 'post-bar:mt-0')}>
        {/* ── FORM ── (the start screen on a computer: the photo, and beside it what starts without one; lap 6, 26 Dec 2026: the right 40 % stood empty) */}
        <div className={cn('min-w-0 space-y-10', startScreen && 'lg:contents lg:space-y-0')}>
          {/* Photos (+ optional video) — moved verbatim to post-wizard-sections.tsx */}
{startScreen
            ? <StartPhoto addPhotos={(f) => void media.addPhotos(f)} converting={media.converting} error={err.photo} aiEnabled={aiEnabled} t={t} />
            : <MediaSection media={media} errPhoto={err.photo} minPhotos={minPhotos} aiEnabled={aiEnabled} aiBusy={aiBusy} autofillFromPhoto={() => void autofillFromPhoto()} categorySlug={categorySlug} subcategorySlug={subcategorySlug} fillNote={fillNote} t={t} mark={sectionMark('photo')} />}
          {atStart && <StartCategories categories={categories} onPick={(slug) => { setStartOpen(true); chooseCategory(slug) }} onMore={openWholeForm} tr={tr} t={t} />}
          {/* What the side column says once there is something to preview: said here while there is not (not on a phone: the photo box says enough). */}
          {startScreen && (
            <p className="hidden items-center gap-1.5 text-sm text-body sm:flex">
              <ShieldCheck className="size-4 shrink-0" />
              {isGuest ? t('Đăng nhập ở bước cuối. Số của bạn được giữ kín.', 'Sign-in comes last. Your number stays private.') : t('Tin hiển thị ngay. Số của bạn được giữ kín.', 'Goes live instantly. Your number stays private.')}
            </p>
          )}

          {priceFirst && !atStart && payAndArea}

          {/* While the photo is being read, only what it cannot say is asked (price, area): these arrive answered. */}
          {!atStart && !(fill === 'busy' && priceFirst) && <>

          {/* Category & type */}
          <Section id="pw-category" title={t('Danh mục', 'Category')} mark={sectionMark('category', 'subcategory', 'provider')} hint={salaryPaid ? t('Chọn đúng danh mục để ứng viên dễ tìm thấy.', 'Pick the right category so candidates find you.') : t('Chọn đúng danh mục để người mua dễ tìm thấy.', 'Pick the right category so buyers find you.')}>
            {showRentToggle && (
              <Field group label={t('Bán hay cho thuê?', 'For sale or for rent?')}>
                {/* Single-select and mutually exclusive = a radio group, not two buttons that
                    happen to paint one of themselves blue. The RadioGroup carries its own
                    aria-label because Field's `group` wrapper labels a role="group", which cannot
                    name the radiogroup nested inside it. `switchIntent` already early-returns when
                    `to === intent`, which is exactly the radio contract (re-selecting the checked
                    option fires nothing) — so the swap is behaviour-for-behaviour identical.
                    ⛔ UNCHANGED BY r12 (review, 2026-11-16): P5 gave the PRICE TYPE this pair's tint track, not the reverse,
                    and the owner never saw this pair restyled, so it keeps its blue-filled pick at every width. */}
                <RadioGroup
                  value={intent}
                  onValueChange={(v) => switchIntent(v as 'sell' | 'rent')}
                  aria-label={t('Bán hay cho thuê?', 'For sale or for rent?')}
                  className="inline-flex rounded-xl bg-tint p-1"
                >
                  {(['sell', 'rent'] as const).map((v) => (
                    <Radio
                      key={v}
                      value={v}
                      // The pick: the well's pick on the tint track — ui/segmented's white pill with its shadow, one step up and no
                      // shadow in dark, where the canvas is darker than the track (ui/chip-style WELL_PICK; owner, 2026-11-17: "Grey
                      // everywhere" → /post "Yes, follow it"; it was the blue fill).
                      className={cn('rounded-lg px-4 py-1.5 text-sm font-bold transition-colors', intent === v ? WELL_PICK : 'text-body hover:text-foreground')}
                    >
                      {v === 'sell' ? t('Bán', 'For sale') : t('Cho thuê', 'For rent')}
                    </Radio>
                  ))}
                </RadioGroup>
              </Field>
            )}
            {edit ? (
              // Category is fixed when editing (changing it would re-derive subcategory/
              // brand/facets). To switch category, delete + repost.
              <div className="inline-flex items-center gap-1.5 rounded-xl bg-muted px-3.5 py-2 text-sm font-semibold text-body">
                {/* This pill occupies the picker's slot and shows the category that IS chosen —
                    it is the create flow's selected chip, frozen. So it fills, on the same rule
                    as that chip; a line glyph here would say "nothing picked" about the one
                    category the listing cannot change. Selection is structural (a listing always
                    has a category), not stateful, hence the literal. */}
                {cat && <CategoryIcon name={cat.icon} stroke={STROKE_UI} selected className="h-4 w-4 text-body" />}
                {cat ? tr(cat.name, cat.nameVi) : categorySlug}
                <span className="ml-1 text-xs font-normal text-ink-4">{t('(không đổi khi sửa)', '(fixed when editing)')}</span>
              </div>
            ) : !showCatGrid ? (
              // The chosen category (and subcategory), folded: the same frozen-pill idea as edit mode,
              // plus the one control that reopens the grid. The glyph is FILLED on the same rule as the
              // edit pill — it shows a category that IS chosen.
              <>
              <div className="flex max-w-md items-center gap-2 rounded-xl bg-tint px-3.5 py-2.5">
                {cat && <CategoryIcon name={cat.icon} stroke={STROKE_UI} selected className="h-4 w-4 shrink-0 text-body" />}
                <span id="pw-category-summary" className="min-w-0 flex-1 truncate text-sm font-semibold text-foreground">{categorySummary}</span>
                <Button
                  ref={changeCatRef}
                  variant="bare"
                  size="none"
                  type="button"
                  onClick={() => { setCatExpanded(true); focusChosenCategory() }}
                  // The visible word stays "Change" (short, and what the eye expects); the summary it
                  // sits in is its description, so a screen reader hears what is being changed.
                  aria-describedby="pw-category-summary"
                  className="relative shrink-0 text-sm font-bold text-accent-foreground hover:underline cursor-pointer tap-44"
                >
                  {t('Đổi', 'Change')}
                </Button>
              </div>
              {/* Rentals has no sale/rent toggle any more (see SALE_TO_RENT), so the way back to SELLING
                  is named, one tap, and lands on the category grid — never on an unlinked shelf. */}
              {categorySlug === 'rentals' && (
                <p className="mt-2 text-xs text-ink-4">
                  {t('Muốn bán thay vì cho thuê?', 'Selling, not renting?')}{' '}
                  <Button
                    variant="bare"
                    size="none"
                    type="button"
                    onClick={() => { setCatExpanded(true); focusChosenCategory() }}
                    className="relative font-bold text-accent-foreground hover:underline cursor-pointer tap-44"
                  >
                    {t('Chọn danh mục khác', 'Pick another category')}
                  </Button>
                </p>
              )}
              </>
            ) : (
              <>
                {/* Chip grid = a RADIO GROUP: pick exactly one category. It used to be a
                    role="group" of <Button>s whose only selected cue was `bg-primary text-white`,
                    so assistive tech was told a category grid existed but never which category was
                    chosen. Base UI now supplies role="radiogroup" + per-chip aria-checked, one tab
                    stop, and arrow keys.
                    Two things this ALSO fixes, quietly: (a) aria-invalid is not allowed on
                    role="group" but IS supported on role="radiogroup", so the error state finally
                    reports legally; (b) re-clicking the ALREADY-selected chip no longer re-runs
                    chooseCategory(), which used to wipe the user's subcategory/brand/attrs.
                    Layout is untouched — RadioGroup renders the same <div> with the same classes. */}
                {/* ⚠️ DELIBERATELY NOT A RadioGroup — do not "upgrade" this to one.
                    It was briefly made a Base UI RadioGroup for the aria-checked win, and that was a
                    DATA-LOSS BUG. Base UI radios use SELECTION-FOLLOWS-FOCUS (RadioGroup.js:190 marks
                    any Arrow key as touched; the newly-focused RadioRoot.js:151 onFocus fires
                    inputRef.click() → onValueChange). And selecting a category here is DESTRUCTIVE:
                    chooseCategory() wipes subcategory, attrs, ranges, condition, brand and model.
                    So a keyboard user who had filled the form, tabbed back to the category chips and
                    pressed ONE arrow key just to look at the options would silently lose all of it,
                    with no undo. Radio semantics assume selecting is cheap. Here it is not.
                    Toggle semantics are the honest model: aria-pressed announces the selected chip,
                    and a chip only fires when you deliberately activate it. facet-bar's segmented
                    chips are aria-pressed for the same reason. */}
                <div
                  role="group"
                  aria-label={t('Danh mục', 'Category')}
                  aria-describedby={err.category ? 'pw-category-error' : undefined}
                  data-category-grid
                  // ⚠️ -mx-2 -mt-2, NOT -m-2. `p-2 -m-2` cancels the padding on all four sides for
                    // LAYOUT while the ring still paints 8px outside the box — so the error message
                    // below flowed straight through the ring's bottom edge and rendered struck out.
                    // Dropping only the negative BOTTOM margin lets that 8px occupy real space, so
                    // the message clears the ring, while the sides and top still avoid a shift when
                    // the error appears.
                    // rounded-2xl, not xl: the chips inside are pills now, and a 12px ring corner
                    // 8px outside a pill's curve clipped visually into the first chip's cap.
                    className={cn('flex max-w-2xl flex-wrap gap-2 rounded-2xl transition-colors', err.category && '-mx-2 -mt-2 p-2 ring-2 ring-destructive/60')}
                >
                  {gridCats.map((c) => (
                    <Button
                      key={c.id}
                      variant="bare"
                      size="none"
                      type="button"
                      aria-pressed={categorySlug === c.slug}
                      data-cat-slug={c.slug}
                      onClick={() => chooseCategory(c.slug)}
                      // Same target recipe as <Chips> (post-wizard-parts): py-2.5 draws 40px, tap-44
                      // adds 2px each way — inside the row's 8px gap, so no chip reaches another.
                      // `icon-own-ink`: the selected pill is a solid fill, so its glyph takes the label's own
                      // ink instead of the global accent recolour (pressed blue) — accent on the old blue fill measured
                      // rgb(10,102,194) on rgb(10,102,194), an invisible icon (owner, 2026-09-27).
                      // ⛔ THE PICK IS THE SELECTED GREY, AT EVERY WIDTH AND IN THE STORE APPS (owner, 2026-11-17: "Grey
                      // everywhere" → "Yes, follow it" for /post — it reverses hub Q15's ink pick of 11-16 on a phone and
                      // the 09-27 blue fill everywhere else): `line-strong` under an ink bold label, its glyph filled in
                      // ink; the same as <Chips>' pick, so the form has one selected look. This grid alone keeps WRAPPING
                      // (it is the form's first choice, read whole). Resting `bg-tint` pill, same states as <Chips> — see
                      // the note there.
                      className={cn('icon-own-ink relative gap-1.5 rounded-full px-4 py-2.5 text-sm font-semibold transition-colors tap-44', categorySlug === c.slug ? 'bg-line-strong font-bold text-foreground' : 'bg-tint text-body hover:text-foreground')}
                    >
                      {/* ⚠️ FILL IS THE SELECTION CUE (owner, 2026-08-07: "use icons filling only
                          when selected, not as default"). `selected` is the SAME boolean that
                          paints the pill — one comparison drives pill, aria-pressed and glyph, so
                          they can never disagree.
                          The old `[--color-brand-100:transparent]` override that sat here is GONE
                          and must not come back: it existed because the wash used to be baked in
                          unconditionally, and its whole job was to switch the tint OFF on the
                          selected chip — precisely the state that now has to fill. Re-adding it
                          would silently make this the one picker in the app that never fills. */}
                      <CategoryIcon
                        name={c.icon}
                        stroke={STROKE_UI}
                        selected={categorySlug === c.slug}
                        className={cn('h-4 w-4', categorySlug === c.slug ? 'text-foreground' : 'text-body')}
                      />
                      {tr(c.name, c.nameVi)}
                    </Button>
                  ))}
                  {!showMoreCats && moreCats.length > 0 && (
                    // Not a category — a disclosure. aria-expanded, not aria-pressed, and no glyph. It
                    // unmounts once used, so focus moves to the first chip it revealed instead of
                    // dropping a keyboard user onto <body>.
                    <Button
                      variant="bare"
                      size="none"
                      type="button"
                      aria-expanded={false}
                      onClick={() => {
                        const first = moreCats[0].slug
                        setMoreCatsOpen(true)
                        requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-category-grid] [data-cat-slug="${first}"]`)?.focus({ preventScroll: true }))
                      }}
                      className="relative gap-1.5 rounded-full bg-tint px-4 py-2.5 text-sm font-semibold text-body transition-colors hover:text-foreground tap-44"
                    >
                      {t('Khác…', 'More…')}
                    </Button>
                  )}
                </div>
                {err.category && <p id="pw-category-error" role="alert" className="mt-2 text-xs font-semibold text-destructive">{t('Chọn một danh mục', 'Pick a category')}</p>}
                {/* A teacher who came to post THEMSELVES: the teacher form, before they pick a category (2026-10-12). */}
                {!edit && <TeacherProfileLine />}
              </>
            )}

            {categorySlug && typeOptions.length > 1 && (
              <Field group label={t('Loại tin', 'Listing type')}>
                {/* In Rentals a Wanted post is someone LOOKING TO RENT — "Cần mua" there read as buying the flat. In Jobs the
                    two intents are HIRING and LOOKING FOR WORK: "Job" / "Wanted (Cần mua)" is how a teacher came to post
                    themselves as a job ad (owner, 2026-10-12). */}
                <Chips options={LISTING_TYPES.filter((lt) => typeOptions.includes(lt.value)).map((lt) => ({ value: lt.value, label: categorySlug === 'rentals' && lt.value === 'wanted' ? t('Cần thuê', 'Looking to rent') : categorySlug === 'jobs' && lt.value === 'wanted' ? t('Tìm việc', 'Looking for work') : categorySlug === 'jobs' && lt.value === 'job' ? t('Tuyển dụng', 'Hiring') : tr(lt.label, lt.labelVi), icon: lt.icon }))} value={listingType} onPick={setListingType} />
              </Field>
            )}
            {/* Once a subcategory is picked it joins the category summary above, and its chips fold
                away with the grid — "Change" reopens both. Not in edit mode: there the category is
                frozen and has no summary row, so these chips are the only place the subcategory
                shows or can be changed. */}
            {/* `pw-subcategory`: the jump target of the `subcategory` step — a post its words file in a licence aisle waits
                here for the seller's pick (licenceGuess), with the reason under the chips once Publish was tried. */}
            {categorySlug && subOptions.length > 0 && (!!edit || !subcategorySlug || catExpanded) && (
              <Field group id="pw-subcategory" label={t('Danh mục con', 'Subcategory')} error={err.subcategory && licenceGuess ? licenceGuessHint(licenceGuess, t) : undefined}>
                <Chips
                  options={subOptions.map((s) => ({ value: s.slug, label: tr(s.name, s.nameVi), icon: s.icon }))}
                  value={subcategorySlug}
                  onPick={(v) => {
                    const next = v === subcategorySlug ? '' : v
                    chooseSubcategory(next)
                    // A pick folds the chips into the summary, so focus follows to its Change button
                    // (the chip that held it is about to unmount). Un-picking keeps the chips open.
                    if (next) { setCatExpanded(false); focusCategoryChange() }
                  }}
                />
              </Field>
            )}
            {/* Jobs + "Looking for work" (2026-10-12): the teacher form's door — it HOLDS Publish on Teaching (teacherSeeking),
                and is a pointer on every other aisle and on an edit of a post already there. */}
            {categorySlug === 'jobs' && listingType === 'wanted' && <TeacherProfileInstead blocking={teacherSeeking} />}
            {/* The licence aisles (owner, 2026-10-14 — see licenceSlot): the check announced before Publish, then the
                provider's two values, on every in-aisle form but an exempt desk edit. */}
            {licenceNoteMode && <LicenceCheckNote slot={subcategorySlug as LicenceSlot} mode={licenceNoteMode} />}
            {licenceSlot && !licenceExempt && (
              <ProviderLicenceFields
                slot={subcategorySlug as LicenceSlot}
                values={providerValues}
                errors={{
                  [PROVIDER_LEGAL_NAME]: err.providerLegalName ? providerProblems.find((p) => p.field === PROVIDER_LEGAL_NAME)?.reason : undefined,
                  [PROVIDER_LICENCE_NO]: err.providerLicenceNo ? providerProblems.find((p) => p.field === PROVIDER_LICENCE_NO)?.reason : undefined,
                }}
                onChange={(field, value) => setAttrs((prev) => ({ ...prev, [field]: value }))}
                onBlur={touch}
                approvedHint={!!edit && !licenceNoteMode}
              />
            )}
            {/* A teacher offering lessons (owner, 2026-10-14: "a teacher should remain" — teachers have their own surface):
                the teacher-profile door, as a POINTER — a language school may still post its classes here. */}
            {categorySlug === 'services' && subcategorySlug === 'language-lessons' && <TeacherProfileInstead blocking={false} />}
            {/* ⚠️ Base UI COMBOBOX, NOT <input list>. The native datalist drew a different widget in every
                browser (Chrome's ▼, nothing at all on iOS Safari) and could not lead with the brands
                that sell in THIS subcategory. Same creatable pattern as visa-cards' checkpoint field:
                `value` and `inputValue` are both the typed string, so free text is kept as typed and
                the resolver creates a new brand server-side, exactly as before.
                `id` goes on the ROOT: Base UI registers the root's id with the Field (the label's
                htmlFor) and the input inherits it, so the label both names and focuses the field. */}
            {showBrand && (
              <Field label={t('Thương hiệu', 'Brand')} optional hint={t('Giúp người mua tìm theo hãng. Bỏ trống nếu không có.', 'Helps buyers find you by brand. Leave blank if none.')}>
                <Combobox
                  id="pw-brand"
                  items={brandItems}
                  value={brand || null}
                  inputValue={brand}
                  onValueChange={(v) => setBrand(typeof v === 'string' ? v : '')}
                  onInputValueChange={(v) => setBrand(v.slice(0, 40))}
                  autoHighlight
                >
                  {/* The wizard's filled-input idiom (ui/input `filled`): tint, no border, the soft ring. */}
                  <ComboboxInputGroup className="max-w-md border-0 bg-tint">
                    <ComboboxInput
                      autoComplete="off"
                      maxLength={40}
                      placeholder={vehicleRental ? t('VD: Honda, Yamaha, VinFast', 'e.g. Honda, Yamaha, VinFast') : t('VD: Apple, Samsung, Honda', 'e.g. Apple, Samsung, Honda')}
                      className="px-4 placeholder:text-ink-4"
                    />
                    <ComboboxClear aria-label={t('Xoá thương hiệu', 'Clear brand')} />
                    {/* `aria-labelledby={undefined}`: inside a Field, Base UI labels the trigger with the
                        FIELD's label, which wins over aria-label — so this button was a second
                        "Brand (optional)" beside the input (measured). Unset, it is named by what it does. */}
                    <ComboboxTrigger aria-label={t('Mở danh sách thương hiệu', 'Open brand list')} aria-labelledby={undefined} />
                  </ComboboxInputGroup>
                  <ComboboxContent>
                    <ComboboxEmpty>{t('Không có trong danh sách — sẽ dùng đúng tên bạn nhập.', 'Not in the list — we will use the name you typed.')}</ComboboxEmpty>
                    <ComboboxList>
                      {(b: string) => <ComboboxItem key={b} value={b}>{b}</ComboboxItem>}
                    </ComboboxList>
                  </ComboboxContent>
                </Combobox>
              </Field>
            )}
            {/* Model suggestions exist only for a catalogue brand (they are keyed by its slug). The
                combobox is rendered either way so the input never remounts under a seller who is
                typing when the list arrives; with nothing to suggest, it simply never opens. */}
            {showBrand && brand.trim() && (
              <Field label={t('Mẫu / Model', 'Model')} optional hint={t('Giúp người mua lọc theo mẫu.', 'Lets buyers filter by model.')}>
                <Combobox
                  id="pw-model"
                  items={modelItems}
                  value={model || null}
                  inputValue={model}
                  onValueChange={(v) => setModel(typeof v === 'string' ? v : '')}
                  onInputValueChange={(v) => setModel(v.slice(0, 60))}
                  open={modelOpen && modelItems.length > 0}
                  // Only RECORD an open that has something to show. Recorded while the list was empty,
                  // it outlived the field (Base UI sends no close for a popup it never showed) and the
                  // list sprang open on its own the moment a later brand's models arrived.
                  onOpenChange={(next) => setModelOpen(next && modelItems.length > 0)}
                  autoHighlight
                >
                  <ComboboxInputGroup className="max-w-md border-0 bg-tint">
                    <ComboboxInput
                      autoComplete="off"
                      maxLength={60}
                      placeholder={tr(copy.model, copy.modelVi)}
                      className="px-4 placeholder:text-ink-4"
                    />
                    <ComboboxClear aria-label={t('Xoá mẫu', 'Clear model')} />
                    {modelItems.length > 0 && <ComboboxTrigger aria-label={t('Mở danh sách mẫu', 'Open model list')} aria-labelledby={undefined} />}
                  </ComboboxInputGroup>
                  <ComboboxContent>
                    <ComboboxEmpty>{t('Không có trong danh sách — sẽ dùng đúng tên bạn nhập.', 'Not in the list — we will use the name you typed.')}</ComboboxEmpty>
                    <ComboboxList>
                      {(m: string) => <ComboboxItem key={m} value={m}>{m}</ComboboxItem>}
                    </ComboboxList>
                  </ComboboxContent>
                </Combobox>
              </Field>
            )}
          </Section>

          {/* Details */}
          <Section title={t('Chi tiết', 'Details')} mark={sectionMark('about')}>
            {/* `className="max-w-2xl"` caps the label row to the control's width, so the counter ends
                at the field's right edge. aria-required, NOT the native `required` attribute: native
                would light up :invalid styling on a pristine form, and this form validates in state. */}
            <Field label={salaryPaid ? t('Chức danh', 'Job title') : t('Tiêu đề', 'Title')} counter={`${title.length}/${TITLE_MAX}`} error={titleErr ?? titleNote} className="max-w-2xl">
              {/* `id` goes on the CONTROL, not the wrapper: scrollToMissing() does
                  getElementById('pw-title').focus() and that focus() is guarded by
                  `instanceof HTMLInputElement` — on a wrapper <div> it silently no-ops.
                  Passing it to FieldControl also makes it the id the label points at. */}
              <FieldControl
                id="pw-title"
                render={
                  <Input
                    value={title}
                    maxLength={TITLE_MAX}
                    onChange={(e) => setTitle(e.target.value)}
                    onBlur={() => { touch('title'); checkContact() }}
                    aria-required
                    // The example is the category's own (src/lib/post-copy.ts) — a phone title under
                    // Jobs taught sellers the wrong listing.
                    placeholder={tr(copy.title, copy.titleVi)}
                    // PHONE_FIELD_LINE: on a phone in a browser the filled, borderless 52px field (owner-approved 2026-11-16, P8).
                    className={cn('max-w-2xl', PHONE_FIELD_LINE, (err.title || !!titleNote) && FIELD_INVALID)}
                  />
                }
              />
            </Field>
            {subSuggestion && (
              // gap-3, not gap-1: the ✕ is a 28px button with a 44px hit area (8px past each side), so
              // anything under 8px let a tap meant for "dismiss" land on the suggestion, and the reverse.
              <div className="flex items-center gap-3">
                {/* ui/chip, an ACTION chip (no `pressed`): tapping it applies the suggestion. 28px tall,
                    so `tap-44` (with `relative`, see globals.css) gives it the 44px target. */}
                {/* Accepting takes the picker's own path (chooseSubcategory: stale specifics go, with Undo),
                    and the chip then unmounts — so focus returns to the title it was suggested from. */}
                <Chip
                  size="xs"
                  tone="neutral"
                  className="relative tap-44"
                  onClick={() => {
                    chooseSubcategory(subSuggestion.slug)
                    requestAnimationFrame(() => document.getElementById('pw-title')?.focus({ preventScroll: true }))
                  }}
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  {subSuggestionLabel}
                </Chip>
                <CloseButton size="xs" label={t('Bỏ qua gợi ý', 'Dismiss suggestion')} onClick={() => setDismissedSuggestion(subSuggestion.slug)} />
              </div>
            )}
            {/* `pw-description` stays on the WRAPPER — it is the scroll anchor, and other
                code may look it up. Only the title's id lives on its control. */}
            <Field
              id="pw-description"
              className="max-w-2xl"
              label={t('Mô tả', 'Description')}
              // The 20-character minimum BLOCKS publish, so the counter states it until it is met —
              // a bare "0/5000" told the seller about a ceiling nobody reaches and hid the floor
              // everybody hits. The number sits OUTSIDE t() so the phrase is harvestable.
              counter={description.trim().length < 20 ? `${t('Tối thiểu 20 ký tự', 'Min. 20 characters')} · ${description.trim().length}` : `${description.length}/${DESC_MAX}`}
              hint={tr(copy.hint, copy.hintVi)}
              error={descErr ?? descNote}
              // "Polish with AI" rides in the label row (it had a row of its own between label and
              // field). Its tap-44 reach now spills ~4px past the 6px gap into the textarea's top edge
              // — which is why the textarea stays `relative`: a positioned box later in the DOM wins
              // the hit test for its own pixels, so a tap on the field's edge focuses the field and
              // can never rewrite the description with paid AI.
              labelAction={aiEnabled ? (
                <Button
                  type="button"
                  variant="bare"
                  size="none"
                  onClick={polishDescription}
                  disabled={!!aiBusy || description.trim().length < 3}
                  title={t('Viết lại chuyên nghiệp bằng AI', 'Rewrite professionally with AI')}
                  // disabled:pointer-events-auto undoes the base's baked
                  // disabled:pointer-events-none — this button is disabled until the
                  // description has 3 chars, and that is exactly when its title=
                  // tooltip explains why. A disabled <button> still fires no click.
                  className="relative gap-1 rounded-lg px-2 py-1 text-2xs font-bold text-accent-foreground transition-colors hover:bg-muted disabled:pointer-events-auto disabled:opacity-40 cursor-pointer tap-44"
                >
                  {aiBusy === 'desc' ? <Loader2 className="h-3 w-3 animate-spin" /> : <Sparkles className="h-3 w-3" />}
                  {t('Chỉnh bằng AI', 'Polish with AI')}
                  {/* The gate, stated before the tap. Desktop only: at 390px the label row holds the
                      label, this button and the counter, and the photo tile's Autofill button above
                      already tells a guest the same thing. */}
                  {isGuest && <span className="hidden font-semibold text-ink-4 sm:inline">{t('· miễn phí khi có tài khoản', '· free with an account')}</span>}
                </Button>
              ) : undefined}
            >
              <FieldControl
                render={
                  <Textarea
                    value={description}
                    maxLength={DESC_MAX}
                    onChange={(e) => setDescription(e.target.value)}
                    // Read-only while "Polish with AI" runs: the answer replaces the text that was sent, so anything
                    // typed in those seconds would be lost to it.
                    readOnly={aiBusy === 'desc'}
                    onBlur={() => { touch('description'); checkContact() }}
                    aria-required
                    rows={5}
                    placeholder={salaryPaid ? t('Mô tả công việc, yêu cầu và quyền lợi…', 'Describe the role, requirements and benefits…') : t('Mô tả chi tiết…', 'Describe it in detail…')}
                    // `relative` so the field keeps its OWN taps: the "Polish with AI" button in the
                    // label row carries tap-44, whose hit area reaches ~4px past the 6px gap into this
                    // box, and a positioned pseudo paints (and hit-tests) above an unpositioned sibling.
                    // A tap on the field's top edge must focus it, never rewrite the description with AI.
                    className={cn('relative max-w-2xl resize-none', PHONE_FIELD, (err.description || !!descNote) && FIELD_INVALID)}
                  />
                }
              />
            </Field>
            {/* The contact refusal's own action, the way "Remove this detail" is the job screen's: it takes out exactly what
                the notes above name, in both fields, and the seller reads the result before tapping Publish again. Only
                while it would leave both clean (contactFix). */}
            {contactFix && (
              <Button type="button" variant="outline" size="sm" className="w-fit" onClick={applyContactFix}>
                {t('Xóa giúp tôi', 'Remove it for me')}
              </Button>
            )}
          </Section>

          {/* Specifics (condition + attributes) */}
          {categorySlug && (hasCondition || attrFacets.length > 0 || applyByAsked) && (
            <Section title={t('Thông số', 'Specifics')} mark={sectionMark('specifics')}>
              {/* A hiring post's apply-by day (applyByAsked), first: required, and the one specific that is a date. A native date
                  input inside ui/input — Base UI ships no date picker (its own precedent: trip-cards.tsx, verify-client.tsx). The
                  id is on the CONTROL, so the checklist's jump focuses it (scrollToField). */}
              {applyByAsked && (
                <Field label={applyByLabel} error={err.applyBy ? applyByErrText : undefined}>
                  <FieldControl
                    id={`pw-${APPLY_BY_KEY}`}
                    render={
                      <Input
                        id={`pw-${APPLY_BY_KEY}`}
                        type="date"
                        value={applyByValue}
                        min={applyByRange?.min}
                        max={applyByRange?.max}
                        onChange={(e) => setAttrs((prev) => ({ ...prev, [APPLY_BY_KEY]: e.target.value }))}
                        onBlur={() => touch(APPLY_BY_KEY)}
                        aria-required
                        className={cn('max-w-56', err.applyBy && FIELD_INVALID)}
                      />
                    }
                  />
                </Field>
              )}
              {hasCondition && (
                <Field group id="pw-condition" label={t('Tình trạng', 'Condition')} error={err.condition ? t('Hãy chọn tình trạng', 'Pick the condition') : undefined}>
                  {/* The three words (owner, 2026-11-17); browse files like_new under "New / Like new". */}
                  <Chips options={CONDITION_CHOICES.map((o) => ({ value: o.value, label: tr(o.label, o.labelVi) }))} value={condition} onPick={setCondition} />
                </Field>
              )}
              {/* REQUIRED FACETS FIRST, then the optional ones marked "(optional)". Taxonomy order put
                  the optional electronics specs (Storage, RAM, Connectivity) ahead of the required
                  Warranty and Colour, so the seller answered three questions nobody asked for before
                  reaching the two that block Publish. The sort is stable, so each group keeps its
                  taxonomy order; `pw-details` (the scroll anchor) now lands on a required facet.
                  A MULTI-SELECT facet (apartment amenities — owner 2026-10-20: "also add those filter chips
                  when someone posts in our app") comes last, optional, with a hint that several apply. */}
              {orderedFacets.map((f, fi) => (
                <Field group key={f.key} id={fi === 0 ? 'pw-details' : undefined} label={tr(f.label, f.labelVi)} optional={!isRequiredFacet(f)} hint={f.multi ? t('Chọn tất cả các mục phù hợp', 'Pick all that apply') : undefined} error={err.details && isRequiredFacet(f) && !attrs[f.key] ? t('Hãy chọn một mục', 'Pick one') : undefined}>
                  {f.kind === 'range' && f.range ? (
                    <RangeSpecInput range={f.range} value={ranges[f.key] ?? null} onChange={(v) => setRanges((prev) => ({ ...prev, [f.key]: v }))} />
                  ) : f.multi ? (
                    // ⛔ SEVERAL PRESSED AT ONCE, each its own aria-pressed toggle — the Filter panel's chips, the browse filter's
                    // own words (taxonomy labels). The form keeps the picks as the canonical comma list; a tap toggles one in or
                    // out, reading the LATEST state (two quick taps keep both — the updater's `prev`, never this render's).
                    <Chips options={f.options.map((o) => ({ value: o.value, label: tr(o.label, o.labelVi) }))} value={multiFacetPicks(f, attrs[f.key])} onPick={(v) => setAttrs((prev) => ({ ...prev, [f.key]: toggleMultiFacetValue(f.key, prev[f.key], v) ?? '' }))} />
                  ) : (
                    <Chips options={f.options.map((o) => ({ value: o.value, label: tr(o.label, o.labelVi) }))} value={attrs[f.key] || ''} onPick={(v) => setAttrs((prev) => ({ ...prev, [f.key]: prev[f.key] === v ? '' : v }))} />
                  )}
                </Field>
              ))}
            </Section>
          )}

          </>}

          {!priceFirst && !atStart && payAndArea}

          {/* Contact — moved verbatim to post-wizard-sections.tsx */}
          {!atStart && <ContactSection
            mark={sectionMark('contact')}
            meLoaded={meLoaded}
            isGuest={isGuest}
            postingAs={postingAs}
            contactName={contactName}
            setContactName={setContactName}
            contactPhone={contactPhone}
            setContactPhone={setContactPhone}
            phoneOk={phoneOk}
            errContactName={err.contactName}
            errContactPhone={err.contactPhone}
            audience={salaryPaid ? 'candidates' : 'buyers'}
            resumePhonePrompt={resumeNeedsPhone}
            t={t}
          />}

          {error && <p role="alert" className="text-sm font-semibold text-destructive">{error}</p>}
          {error && jobTextOffForm && <p className="text-sm text-destructive">{jobTextOffForm}</p>}
          {error && removableDetail && (
            <Button type="button" variant="outline" size="sm" className="w-fit" onClick={() => removeDetail(removableDetail)}>
              {t('Xóa thông tin này', 'Remove this detail')}
            </Button>
          )}
          {/* ⚠️ WHAT A RUNNING PUBLISH IS DOING, FOR A SCREEN READER: ONE region, mounted always (a live region that
              arrives together with its text is often not announced), outside both responsive copies so it is never
              heard twice. The visible lines beside the desktop button and in the mobile bar are aria-hidden. */}
          <p role="status" className="sr-only" data-publish-status>{publishProgress ?? ''}</p>
          {error && errorAction === 'verify' && (
            <Button asChild variant="cta" size="sm">
              {/* Web: a NEW TAB, so this form and its photos stay open (see the catch in submit()).
                  Native: a soft nav — a target=_blank anchor inside the Capacitor WebView is not a
                  tab, and the Exit link below explains why a raw anchor there is a full reload. */}
              {isNativeShell()
                ? <Link href={IDENTITY_VERIFY_PATH}>{t('Xác minh danh tính', 'Verify your identity')}</Link>
                : <a href={IDENTITY_VERIFY_PATH} target="_blank" rel="noopener">{t('Xác minh danh tính (mở thẻ mới)', 'Verify your identity (opens a new tab)')}</a>}
            </Button>
          )}
          {error && errorAction === 'sign_in' && (
            <Button variant="cta" size="sm" onClick={() => openSignIn()}>
              {t('Đăng nhập để xác minh', 'Sign in to verify')}
            </Button>
          )}
          {/* ⛔ THE WAY TO TELL US, WHERE SELLERS GET STUCK (owner, 2026-11-30: "yes"). /admin/insights held 4 feedback messages
              ever, none from a real seller, while 73% of Publish taps failed: the "?" button is desktop-only and hidden on the post
              flow, so a phone had no way in from here. Under the refusal only, and the refusal goes with their words. Underlined
              always: a link-styled control beside red text (axe link-in-text-block). */}
          {error && reportFor === null && (
            <Button
              type="button"
              variant="link"
              size="none"
              className="w-fit text-sm font-semibold underline"
              onClick={() => {
                setReportFor(error)
                // The link goes as the form appears: focus moves into the form's message box, never to <body>.
                requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>('#pw-report textarea')?.focus())
              }}
            >
              {t('Gặp khó khi đăng tin? Báo cho chúng tôi', 'Problem posting? Tell us')}
            </Button>
          )}
          {reportFor !== null && (
            <div id="pw-report">
              <HelpFeedback defaultKind="technical" context={`Publish refusal shown: ${reportFor}`} />
            </div>
          )}
        </div>

        {/* ── PREVIEW + PUBLISH (desktop) ── */}
        {!startScreen && <aside className="hidden lg:block">
          <div className="sticky top-24 space-y-4">
            <div className="space-y-2">
              {/* A heading, not a kicker: eyebrows are retired (owner, wow design pass), and this names
                  the region a screen-reader user would otherwise have to discover by reading it. */}
              <h2 className="text-sm font-semibold text-foreground">{t('Xem trước', 'Preview')}</h2>
              {/* A job previews its SALARY (or the negotiable state), never a price (see salaryPaid). */}
              <Preview
                cover={photos[0]?.url}
                title={title}
                price={salaryPaid ? (salaryAmount > 0 ? String(salaryAmount) : '') : price}
                priceUnit={priceUnit}
                area={areaLabel}
                categoryIcon={cat?.icon}
                // The SAME words the published card prints for a job with no salary (<Price>, linked=false) —
                // the preview promises the line candidates will read (review, 2026-10-01).
                emptyPriceLabel={salaryPaid ? t('Lương: thỏa thuận', 'Salary: negotiable') : undefined}
                t={t}
              />
            </div>
            <PublishButton {...publishButtonProps} />
            {publishProgress && <p aria-hidden className="text-xs text-ink-4">{publishProgress}</p>}
            {publishStopped && <p aria-hidden className="text-xs font-semibold text-destructive">{publishStopped}</p>}
            {pendingSteps.length > 0 && (
              <ul className="space-y-1.5 pt-1">
                {steps.map((s) => (
                  <li key={s.key} className={cn('flex items-center gap-2 text-xs', s.ok ? 'text-ink-4 line-through' : 'text-body')}>
                    <span className={cn('flex h-4 w-4 items-center justify-center rounded-full', s.ok ? 'text-success' : 'text-ink-4')}>
                      {s.ok ? <Check className="h-3.5 w-3.5" /> : <span className="h-1.5 w-1.5 rounded-full bg-current" />}
                    </span>
                    {s.ok ? s.name : s.todo}
                  </li>
                ))}
              </ul>
            )}
            {/* Sign-in is not a step a guest can tick, so it is said in words, once — never as a
                struck-through "done" row for a thing the seller has not done. */}
            {isGuest && (
              <p className="flex items-center gap-1.5 text-2xs text-ink-4">
                <User className="h-3.5 w-3.5" />
                {t('Đăng nhập ở bước cuối, khi bạn đăng tin', 'Sign-in comes last, when you publish')}
              </p>
            )}
            {/* First-party protection claim ("your number stays private") → the eno seal,
                not a generic lucide lock: §0b reserves exactly this moment for the
                signature, at the inline 14px echo tier. */}
            {/* Never "instantly" for a save the licence check holds (licenceNoteMode): the note above says otherwise. */}
            <p className="flex items-start gap-1.5 pt-1 text-2xs leading-relaxed text-ink-4">
              <ShieldCheck className="mt-px h-3.5 w-3.5" />
              {licenceNoteMode
                ? t('Tin hiển thị sau khi eno kiểm tra giấy phép. Số của bạn được giữ kín.', 'Goes live after eno’s licence check. Your number stays private.')
                : t('Tin hiển thị ngay. Số của bạn được giữ kín.', 'Goes live instantly. Your number stays private.')}
            </p>
          </div>
        </aside>}
      </div>

      {/* ── PUBLISH (mobile) ── ui/sticky-action-bar: it sits above the floating tab bar (offset
          4.5rem, the StepWizard canon), measures itself for the spacer at the end of this tree, and
          drops the tab-bar clearance while the keyboard is up (.kb-bottom). The CTA stays solid while
          the form is incomplete — dimming it made a working button look dead (PublishButton's note).
          ⚠️ MOUNTED LAST, AGAINST THE PRIMITIVE'S "MOUNT EARLY" ADVICE, ON PURPOSE: in a form, Publish
          belongs AFTER the fields in tab order — a keyboard user fills the form, then reaches it.
          ⚠️ The "Still needed" chips appear only after a failed Publish. They used to sit in the bar
          permanently, a 200px block of fixed chrome over a form that had barely started; the count
          badge, the desktop checklist and the red per-field flags already carry the same news.
          `null`, not `undefined`, when there is nothing to show: it keeps the bar's stacked shape, so
          the Publish button is never remounted (and never drops focus) when the chips arrive. */}
      <StickyActionBar
        className="lg:hidden"
        // The pill stands down on /post and /listings/<id>/edit, the only two routes that mount this today (mobile-nav.tsx). An
        // embedded wizard would sit under the pill on some other page, so it keeps the clearance.
        offsetBottom={embedded ? '4.5rem' : undefined}
        label={edit ? t('Lưu thay đổi', 'Save changes') : t('Đăng tin', 'Publish listing')}
        // Not `render`: `disabled` flips while the seller watches, and the primitive's own note
        // says to take the plain path for exactly that.
        // `loading` while it publishes too, not `disabled`: ui/button's busy state draws the spinner, keeps the label as
        // the accessible name and keeps focus — `disabled` only dimmed it, and threw a keyboard user's focus away.
        primary={{ label: <PublishLabel submitting={submitting} loadingProfile={profileLoading} edit={!!edit} missingCount={startScreen ? 0 : badgeCount /* nothing given yet: a count only makes it look long */} nextStep={nextStep} t={t} />, onClick: submit, loading: submitting || profileLoading }}
        // Progress while it publishes; otherwise why one stopped AND the "Still needed" chips, stacked — neither may
        // hide the other: the chips are the navigation, and the reason is the only place a refusal shows here (a field
        // emptied mid-save can bring the chips back while the server refuses; review, 2026-10-07).
        above={publishProgress ? (
          <p aria-hidden className="text-xs text-ink-4">{publishProgress}</p>
        ) : publishStopped || (attempted && pendingSteps.length > 0) ? (
          <div className="space-y-1.5">
            {publishStopped && <p aria-hidden className="text-xs font-semibold text-destructive">{publishStopped}</p>}
            {attempted && pendingSteps.length > 0 && (
              // ⚠️ ONE ROW: the label beside a horizontal scroller, never `flex-wrap`. The row's height is
              // constant however many items are outstanding, and nothing is ever clipped mid-word
              // (`shrink-0` on each chip). Each chip jumps to its own field — the list IS the navigation.
              <div className="flex items-center gap-2">
                <p className="shrink-0 text-2xs font-semibold text-ink-4">{t('Còn thiếu', 'Still needed')}</p>
                <div className="-mr-1 flex min-w-0 flex-1 gap-1.5 overflow-x-auto scrollbar-none pr-1">
                  {pendingSteps.map((s) => (
                    <Button
                      key={s.key}
                      type="button"
                      variant="bare"
                      size="none"
                      onClick={() => { goToStep(s.target) }}
                      // min-h-9 py-2, NOT tap-44: this row is an overflow-x scroller, which clips a
                      // pseudo-element hit area to its own box — the chip has to BE the target.
                      className="press min-h-9 shrink-0 whitespace-nowrap rounded-full bg-warning/10 px-2.5 py-2 text-2xs font-semibold text-warning cursor-pointer"
                    >
                      {s.todo}
                    </Button>
                  ))}
                </div>
              </div>
            )}
          </div>
        ) : null}
      />

      <AreaFilter
        mode="pick"
        hideLocate
        open={areaOpen}
        anchorRef={areaBtnRef}
        onClose={() => setAreaOpen(false)}
        province={province}
        ward={ward}
        nearby={nearby}
        onPinOnMap={() => setPinOpen(true)}
        pinned={!!nearby}
        onApply={({ province: p, ward: w, nearby: nb }) => {
          // Superseding an in-flight locate: its finally() won't touch the spinner once
          // it loses the generation race, so the manual apply clears it here — otherwise
          // "Use my location" spins forever after a hand-pick (same class as the
          // business-editor bug, dual-review catch 2026-07-23).
          // ⛔ A hand-picked other place drops the pin (post-wizard-payload.ts placeMoved).
          locReq.current++; setLocating(false); setProvince(p); setWard(w); setNearby(placeMoved({ province, ward }, { province: p, ward: w }) ? null : nb)
        }}
        onReset={() => { setProvince(null); setWard(null); setNearby(null) }}
      />
      {/* THE EXACT SPOT (owner 2026-12-10): the import's map picker — an address search, the city and ward, "use my location",
          and a pin to drag or tap — on the form's own place. A pin fills the city and ward from the map. ⛔ A hand-picked ward
          moves only the VIEW there and drops the pin (`pinFromWard={false}`): a pin is printed as the listing's exact place, so
          only the seller's own tap, drag, search pick or location sets one. The listing page then draws this pin instead of the
          ward's area. */}
      <Dialog open={pinOpen} onOpenChange={setPinOpen}>
        <DialogContent finalFocus={returnFocusTo(areaBtnRef)} className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>{t('Vị trí chính xác', 'Exact spot')}</DialogTitle>
            <DialogDescription>{t('Người mua thấy ghim này trên bản đồ của tin đăng. Không có ghim, bản đồ chỉ hiện khu vực.', 'Buyers see this pin on your listing’s map. Without one, the map shows only the area.')}</DialogDescription>
          </DialogHeader>
          {pinOpen && (
            <ImportLocationPicker
              pinFromWard={false}
              withDistrict={false}
              value={{ province, ward, district: null, lat: nearby?.lat ?? null, lng: nearby?.lng ?? null }}
              onChange={(next) => {
                const saved = placeBeforePinFor({ hadPin: !!nearby, next, place: { province, ward } })
                if (saved) placeBeforePin.current = saved
                locReq.current++; setLocating(false)
                setProvince(next.province)
                setWard(next.ward)
                setNearby(next.lat != null && next.lng != null ? { lat: next.lat, lng: next.lng, radiusKm: 5 } : null)
              }}
            />
          )}
          <DialogFooter>
            {nearby && (
              <Button
                variant="ghost"
                onClick={() => {
                  setNearby(null)
                  // Removed while the map was still naming the spot: the place the form had when the map opened.
                  if (!province && !ward) { setProvince(placeBeforePin.current.province); setWard(placeBeforePin.current.ward) }
                }}
              >
                {t('Bỏ ghim', 'Remove pin')}
              </Button>
            )}
            <Button variant="cta" onClick={() => setPinOpen(false)}>{tr('Done', 'Xong')}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      {/* Stands in for the mobile bar at the end of the flow — the same `lg:hidden` as the bar. The tab bar stands down on this
          path (mobile-nav.tsx), so the bar sits on the bottom edge and this spacer alone is the whole reserve. */}
      <StickyActionBarSpacer className="lg:hidden" />
      {embedded && <div aria-hidden className="h-18 lg:hidden" />}
    </div>
  )
}

