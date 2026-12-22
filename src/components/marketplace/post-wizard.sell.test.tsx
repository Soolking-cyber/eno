// @vitest-environment jsdom
/**
 * A5-SELL (UX program 2, 2026-10-04) — what the posting wizard SHOWS, read from its server render the
 * way post-wizard.job.test.tsx reads a job: no effect (fetch, autosave, draft restore) runs first, so
 * the assertions are about the markup a seller is handed.
 *   · the category grid leads with the curated rank and keeps the unlinked shelves behind "More…";
 *   · a rent price wears the period the seller picked, INSIDE the field, and a rental has no "Urgent
 *     sale" row, a "Looking to rent" Wanted chip and a vehicle-brand example;
 *   · the condition chips are the three words "New · Like new · Used" (owner, 2026-11-17);
 *   · the shot-list hints follow the shelf; the success screen offers "List another item".
 */
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { renderToString } from 'react-dom/server'
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { ListingEditData } from './post-wizard'
import type { SerializedCategory } from '@/lib/types'

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: { id: 'u1' }, profile: null, loading: false, openSignIn: () => {} },
}))

vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/post', useSearchParams: () => new URLSearchParams() }))
vi.mock('sonner', () => ({ toast: Object.assign(() => {}, { success: () => {}, error: () => {} }) }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => h.language,
  useTr: (s: string) => s,
  Tr: ({ text }: { text?: string | null }) => <>{text}</>,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/context/currency-context', () => ({
  vndPerUsd: () => null,
  useCurrency: () => ({ currency: 'VND', rates: null, ratesPending: false, format: (n: number) => String(n) }),
}))
// react-easy-crop's stylesheet cannot load under the test transform; the dialog renders nothing here.
vi.mock('./square-crop-dialog', () => ({ SquareCropDialog: () => null }))

const { PostWizard } = await import('./post-wizard')
const { PostSuccess } = await import('./post-wizard-sections')
const { DraftNotice, PublishButton, PublishLabel } = await import('./post-wizard-parts')
const { POST_CATEGORY_RANK } = await import('./post-wizard-category')
const { attributesPayload, brandModelPayload, draftHasContent } = await import('./post-wizard-payload')

afterEach(() => cleanup())

const cat = (slug: string, name: string, icon = 'Package') => ({ id: `c-${slug}`, slug, name, nameVi: name, icon, color: 'blue' })
// The order /post hands them over in: by ENGLISH name (post/page.tsx).
const CATS = [
  cat('baby-kids', 'Baby & kids'), cat('electronics', 'Electronics'), cat('fashion-beauty', 'Fashion & beauty'),
  cat('furniture-appliances', 'Furniture & appliances'), cat('jobs', 'Jobs'), cat('moving-sale', 'Moving sale'),
  cat('pets', 'Pets'), cat('property', 'Property'), cat('rentals', 'Rentals'), cat('services', 'Services'), cat('vehicles', 'Vehicles'),
] as unknown as SerializedCategory[]

const base: ListingEditData = {
  id: 'l1', title: 'Honda Vision 2022 for rent', description: 'Helmet included, delivery in District 1 and 3.',
  price: 150_000, negotiable: true, urgent: false, categorySlug: 'rentals', subcategorySlug: 'motorbike-rental', listingType: 'rent',
  condition: null, brand: 'Honda', model: 'Vision', attributes: { rentalPeriod: 'daily' }, year: null, mileageKm: null, engineL: null, engineCc: null,
  areaM2: null, salaryM: null, district: 'Quận 1', city: 'Hồ Chí Minh', lat: null, lng: null, images: [], video: null,
}
const html = (edit?: ListingEditData) => renderToString(<PostWizard categories={CATS} wholeForm edit={edit} />)

describe('post wizard — the category grid (sell-06)', () => {
  const page = html()
  const order = [...page.matchAll(/data-cat-slug="([a-z-]+)"/g)].map((m) => m[1])

  it('leads with the curated rank, not the alphabet', () => {
    expect(order.slice(0, POST_CATEGORY_RANK.length)).toEqual(POST_CATEGORY_RANK)
  })

  it('keeps the unlinked shelves behind "More…" until it is opened', () => {
    for (const hidden of ['pets', 'property']) expect(order).not.toContain(hidden)
    expect(order).toContain('vehicles') // a shelf again (owner, 2026-10-17)
    expect(page).toContain('More…')
  })

  it('shows a neutral photo hint until a category is chosen (sell-08)', () => {
    expect(page).toContain('The minimum depends on the category you pick below.')
    expect(page).not.toContain('Shots buyers look for')
  })
})

describe('post wizard — a rental (sell-02 / sell-07 / sell-13)', () => {
  const rental = html(base)

  it('quotes the price per the period picked, inside the field after the đ', () => {
    expect(rental).toMatch(/<span>đ<\/span><span[^>]*>\/ day<\/span>/)
    expect(html({ ...base, attributes: { rentalPeriod: 'long-term' } })).toMatch(/<span>đ<\/span><span[^>]*>\/ month<\/span>/)
    expect(html({ ...base, attributes: {} })).toMatch(/<span>đ<\/span><span[^>]*>\/ month<\/span>/)
  })

  it('⛔ an EDIT opens on the STORED unit when the period chip disagrees — the unit is what buyers see', () => {
    // A row stamped monthly before the chip counted: the editor says "/ month", as every card does.
    expect(html({ ...base, priceUnit: 'VND/month', attributes: { rentalPeriod: 'daily' } })).toMatch(/<span>đ<\/span><span[^>]*>\/ month<\/span>/)
    // An imported per-day row with no chip: "/ day", never an invitation to a ×30 "fix".
    expect(html({ ...base, priceUnit: 'VND/day', attributes: {} })).toMatch(/<span>đ<\/span><span[^>]*>\/ day<\/span>/)
    // Agreeing values, and 'long-term' over a monthly unit, open as they are.
    expect(html({ ...base, priceUnit: 'VND/day', attributes: { rentalPeriod: 'daily' } })).toMatch(/<span>đ<\/span><span[^>]*>\/ day<\/span>/)
    expect(html({ ...base, priceUnit: 'VND/month', attributes: { rentalPeriod: 'long-term' } })).toMatch(/<span>đ<\/span><span[^>]*>\/ month<\/span>/)
  })

  it('has no "Urgent sale" row, but keeps offers', () => {
    expect(rental).not.toContain('Urgent sale')
    expect(rental).toContain('Fixed price')
  })

  it('⛔ …except on an EDIT of a rental that is urgent NOW — the row is how the run is switched off', () => {
    const urgentNow = html({ ...base, urgent: true })
    expect(urgentNow).toContain('Urgent sale')
    // …and it opens switched ON, so one tap ends it.
    expect(urgentNow).toMatch(/role="switch"[^>]*aria-checked="true"|aria-checked="true"[^>]*role="switch"/)
  })

  it('names Wanted "Looking to rent" and gives a vehicle brand example', () => {
    expect(rental).toContain('Looking to rent')
    expect(rental).toContain('e.g. Honda, Yamaha, VinFast')
    expect(rental).toContain('e.g. Honda Vision 2022 for rent — helmet included')
  })

  it('asks an apartment for no brand at all', () => {
    const flat = html({ ...base, subcategorySlug: 'apartment-rental', brand: null, model: null, attributes: { rentalPeriod: 'monthly' } })
    expect(flat).not.toContain('e.g. Honda, Yamaha, VinFast')
    expect(flat).not.toContain('e.g. Apple, Samsung, Honda')
  })
})

describe('post wizard — goods (sell-09 / sell-15)', () => {
  const phone = html({
    ...base, title: 'iPhone 13 128GB', categorySlug: 'electronics', subcategorySlug: 'phones-tablets', listingType: 'sell',
    condition: 'used', brand: 'Apple', model: 'iPhone 13', attributes: {}, price: 9_000_000,
  })

  it('offers the condition as three words, in order, inside the condition field', () => {
    expect(phone).toMatch(/id="pw-condition"[\s\S]*?>New<[\s\S]*?>Like new<[\s\S]*?>Used</)
    expect(phone).not.toContain('New / Like new')
  })

  it('shows the shot list for the shelf, once, and still offers the urgent row on a sale', () => {
    expect(phone).toContain('Shots buyers look for')
    expect(phone).toContain('Battery health screen')
    expect(phone).toContain('Urgent sale')
    // The cover sentence is HEARD once in each shell — not again under the grid. CASE-INSENSITIVE (review, 2026-11-16): the
    // phone's counter line says "the first is your cover" in lower case, and a case-sensitive count walked straight past it.
    // The markup holds three copies, and each shell reads exactly one:
    //   · the section hint — `post-bar:hidden`, so it is the copy from sm up and in the store apps;
    //   · #pw-photo-hint's span — `hidden post-bar:inline`, sr-only there: the phone browser's copy (owner-approved
    //     2026-11-16, P4);
    //   · the counter line — `hidden post-bar:block` and aria-hidden: seen on the phone, never read.
    expect(phone.split(/the first is your cover/i).length - 1).toBe(3)
    const d = new DOMParser().parseFromString(phone, 'text/html')
    const copies = [...d.querySelectorAll('#pw-photo p, #pw-photo span')].filter((el) => !el.children.length && /the first is your cover/i.test(el.textContent ?? ''))
    expect(copies).toHaveLength(3)
    const shown = (el: Element) => (el.getAttribute('class') ?? '').split(' ').filter((c) => /^(hidden|post-bar:hidden|post-bar:inline|post-bar:block|max-sm:.*|sm:.*)$/.test(c)).sort()
    expect(copies.map(shown)).toEqual([['post-bar:hidden'], ['hidden', 'post-bar:inline'], ['hidden', 'post-bar:block']])
    expect(copies[1].closest('#pw-photo-hint')).not.toBeNull()
    // the visible counter is not read: it repeats #pw-photo-hint, which the grid's aria-describedby already reads
    expect(copies[2].hasAttribute('data-photo-counter')).toBe(true)
    expect(copies[2].getAttribute('aria-hidden')).toBe('true')
    // so outside aria-hidden, each shell's readable copies are one apiece
    expect(copies.filter((el) => !el.closest('[aria-hidden="true"]'))).toHaveLength(2)
    expect(phone).not.toMatch(/first photo is your cover/i)
  })
})

describe('post wizard — success, draft notice, loading label (sell-04 / si-10 / step 1)', () => {
  const t = (_vi: string, en: string) => en

  it('offers "List another item" only when the wizard can take it', () => {
    const withNext = renderToString(<PostSuccess firstListing={false} createdId="l9" title="Sofa" price="1000000" onPostAnother={() => {}} t={t} />)
    expect(withNext).toContain('List another item')
    expect(renderToString(<PostSuccess firstListing={false} createdId="l9" title="Sofa" price="1000000" t={t} />)).not.toContain('List another item')
    expect(renderToString(<PostSuccess firstListing={false} createdId="l9" title="Tutor" price="" job onPostAnother={() => {}} t={t} />)).toContain('Post another job')
  })

  it('an e-Visa listing waiting for the licence check (held): says what happens next, never "live", and offers no Share', () => {
    const held = renderToString(<PostSuccess firstListing createdId="l9" title="e-Visa, 3 days" price="800000" held="visa-legal" onPostAnother={() => {}} t={t} />)
    expect(held).toContain('Sent for a licence check')
    expect(held).toContain('e-Visa listings go live after eno’s team has checked the provider’s licence.')
    expect(held).toMatch(/support@eno\.(vn|forum)/) // the edition's operator inbox (COMPANY.email)
    expect(held).toContain('href="/dashboard"')
    expect(held).not.toMatch(/is live|List another item|View your listing/)
    expect(renderToString(<PostSuccess firstListing={false} createdId="l9" title="Sofa" price="1" t={t} />)).not.toContain('Sent for a licence check')
    expect(renderToString(<PostSuccess firstListing={false} createdId="l9" title="Sofa" price="1" held={null} t={t} />)).toContain('Your listing is live!')
  })

  // Legal & permits is a licence aisle too (owner, 2026-10-14: "Check them too") — its own words, and none of them visa.
  it('a Legal & permits listing waiting for the check: the same screen in that aisle’s words — the licence OR registration', () => {
    const held = renderToString(<PostSuccess firstListing createdId="l9" title="Work permit renewal" price="1500000" held="legal-permits" onPostAnother={() => {}} t={t} />)
    expect(held).toContain('Sent for a licence check')
    expect(held).toContain('Legal &amp; permits listings go live after eno’s team has checked the provider’s licence.')
    expect(held).toContain('Send a copy of the licence or registration and the business registration to')
    expect(held).toMatch(/support@eno\.(vn|forum)/)
    expect(held).not.toMatch(/visa|is live|List another item|View your listing/i)
  })

  it('says what came back with the draft, as a status callout (ui/alert), and offers Discard', () => {
    const kept = renderToString(<DraftNotice photosKept={3} askPhotos={false} onDiscard={() => {}} onDismiss={() => {}} t={t} />)
    expect(kept).toContain('data-slot="alert"')
    expect(kept).toContain('role="status"')
    expect(kept).toContain('Draft restored')
    expect(kept).toContain('Photos kept: 3')
    expect(kept).toContain('Discard')
    // The confirm is not on the page until Discard is pressed.
    expect(kept).not.toContain('Discard this draft?')
    const lost = renderToString(<DraftNotice photosKept={0} askPhotos onDiscard={() => {}} onDismiss={() => {}} t={t} />)
    expect(lost).toContain('Your photos were not kept')
  })

  it('⛔ Discard ASKS before it wipes the text and the photos (ui/alert-dialog), and Keep it does nothing', async () => {
    const onDiscard = vi.fn()
    render(<DraftNotice photosKept={2} askPhotos={false} onDiscard={onDiscard} onDismiss={() => {}} t={t} />)
    await act(async () => { screen.getByRole('button', { name: 'Discard' }).click() })
    const dialog = await screen.findByRole('alertdialog')
    expect(dialog.textContent).toContain('Discard this draft?')
    expect(onDiscard).not.toHaveBeenCalled()
    await act(async () => { screen.getByRole('button', { name: 'Keep it' }).click() })
    expect(onDiscard).not.toHaveBeenCalled()
    // Asked again, and confirmed: now — and only now — the draft goes.
    await act(async () => { screen.getByRole('button', { name: 'Discard' }).click() })
    const confirm = (await screen.findByRole('alertdialog')).querySelector<HTMLButtonElement>('[data-slot="alert-dialog-action"]')
    await act(async () => { confirm?.click() })
    expect(onDiscard).toHaveBeenCalledTimes(1)
  })

  it('names the next step while one is open, a verb either way; an edit and a finished post keep their own words', () => {
    expect(renderToString(<PublishLabel submitting={false} edit={false} missingCount={5} nextStep="Add 3 photos" t={t} />)).toContain('Add 3 photos')
    expect(renderToString(<PublishLabel submitting={false} edit={false} missingCount={5} nextStep="Add 3 photos" t={t} />)).not.toContain('Publish listing')
    expect(renderToString(<PublishLabel submitting={false} edit={false} missingCount={0} t={t} />)).toContain('Publish listing')
    expect(renderToString(<PublishLabel submitting={false} edit missingCount={0} t={t} />)).toContain('Save changes')
  })

  it('names the profile load on the Publish button instead of a count — ui/button’s busy state, no hand-built spinner', () => {
    const label = renderToString(<PublishLabel submitting={false} loadingProfile edit={false} missingCount={4} t={t} />)
    expect(label).toContain('Loading your details…')
    expect(label).not.toContain('still needed')
    expect(label).not.toContain('<svg')
    const button = renderToString(<PublishButton onSubmit={() => {}} canSubmit={false} submitting={false} loadingProfile edit={false} missingCount={4} t={t} />)
    expect(button).toContain('aria-busy="true"')
    expect(button).toContain('data-loading=""')
    expect(button).toContain('Loading your details…')
  })
})

describe('post wizard — brand and model on an EDIT (review, 2026-10-04)', () => {
  it('⛔ a hidden Brand field is LEFT OUT of an edit — never null, which would clear the stored brand', () => {
    // An apartment rental hides Brand, but rentals is a brand category on the server: a null would
    // clear the brand the listing has and move its brand count (core/listings.ts updateListingCore).
    expect(brandModelPayload({ showBrand: false, brand: 'Vinhomes', model: 'Central Park', edit: true })).toEqual({})
  })

  it('⛔ …but an edit that MOVED the listing to a brandless subcategory (scooter → apartment) clears it', () => {
    expect(brandModelPayload({ showBrand: false, brand: '', model: '', edit: true, subcategoryChanged: true })).toEqual({ brand: null, model: null })
    // Unchanged subcategory, Brand hidden: still omitted — the original fix.
    expect(brandModelPayload({ showBrand: false, brand: '', model: '', edit: true, subcategoryChanged: false })).toEqual({})
  })

  it('sends null for a hidden field on a NEW post, and the trimmed values when the field shows', () => {
    expect(brandModelPayload({ showBrand: false, brand: 'Honda', model: 'Vision', edit: false })).toEqual({ brand: null, model: null })
    expect(brandModelPayload({ showBrand: true, brand: '  Honda ', model: ' Vision ', edit: true })).toEqual({ brand: 'Honda', model: 'Vision' })
    expect(brandModelPayload({ showBrand: true, brand: '  ', model: '', edit: false })).toEqual({ brand: null, model: null })
  })

  it('every poster is asked the e-visa chips since O-34 was retired (owner, 2026-10-14), and every answer is sent', () => {
    const src = readFileSync(join(__dirname, 'post-wizard.tsx'), 'utf8')
    expect(src).toContain('const catFacets = askableFacetsFor(categorySlug, subcategorySlug)')
    // Since 2026-10-20 through attributesPayload (the apartment amenities go as a list) — which still sends every answer.
    // …and a hiring post's apply-by day with it, only while the post is one (apply-by.ts, 2026-12-09).
    expect(src).toContain('attributes: attributesPayload(attrs, attrFacets, { hiring: hiringPost }),')
    expect(attributesPayload({ visaEntryType: 'single', visaSpeed: '1H', serviceLocation: '' }, [])).toEqual({ visaEntryType: 'single', visaSpeed: '1H' })
    expect(src).not.toMatch(/VISA_PRODUCT_FACET_KEYS|officialPartner, existing/)
  })

  it('is what the wizard actually sends', () => {
    const src = readFileSync(join(__dirname, 'post-wizard.tsx'), 'utf8')
    expect(src).toContain('...brandModelPayload({ showBrand, brand, model, edit: !!edit, subcategoryChanged: !!edit && (subcategorySlug || null) !== (edit.subcategorySlug || null) })')
    expect(src).not.toMatch(/brand: showBrand \?/)
    expect(src).not.toMatch(/model: showBrand \?/)
  })
})

describe('post wizard — "List another item" on a moving sale is not a draft until the seller types (review, 2026-10-04)', () => {
  const sale = 'Moving out 20/10 — pick up in Thảo Điền, everything must go.'

  it('the carried-over moving-sale description alone is not draft content; anything typed is', () => {
    expect(draftHasContent({ title: '', description: sale, price: '' }, sale)).toBe(false)
    expect(draftHasContent({ title: 'Sofa', description: sale, price: '' }, sale)).toBe(true)
    expect(draftHasContent({ title: '', description: sale, price: '500000' }, sale)).toBe(true)
    expect(draftHasContent({ title: '', description: `${sale} Sofa included.`, price: '' }, sale)).toBe(true)
    // Without carried context, a description is typed work as it always was.
    expect(draftHasContent({ title: '', description: sale, price: '' })).toBe(true)
    expect(draftHasContent({ title: '  ', description: '  ', price: '' })).toBe(false)
  })

  it('is what the autosave asks, and postAnother records the carried context', () => {
    const src = readFileSync(join(__dirname, 'post-wizard.tsx'), 'utf8')
    expect(src).toContain('if (!draftHasContent({ title, description, price }, carriedDescription.current)) {')
    expect(src).toContain("carriedDescription.current = movingSale ? description : ''")
  })

  it('a successful publish — banner or ordinary button — takes ?resume=publish off the address (see post-wizard.flow.test.tsx)', () => {
    const src = readFileSync(join(__dirname, 'post-wizard.tsx'), 'utf8')
    const success = src.slice(src.indexOf("try { localStorage.removeItem('eno-listing-draft') } catch {}\n      clearHandoff()"), src.indexOf('setSubmitted(true)'))
    expect(success).toContain('stripResumeParam()')
  })
})
