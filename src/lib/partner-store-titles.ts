import { firstThatFits, shopTitle } from './meta-description'

/**
 * HAND-WRITTEN TITLES FOR THE PARTNER STORES (owner, 2026-12-17: "yes" to hand-made titles for VietKite, Carbi, KarPlus,
 * HIMOTO, ShopDunk and Điện Thoại Vui, after an SEO audit read "Carbi — listings on eno.vn" as too short to say what the
 * page is). The automatic `shopTitle` can only name a store's broad category, and "Rentals" on eno.vn means homes, so
 * "Carbi — Rentals in Ho Chi Minh City" would mislead. These say what each store's live listings are, read from its
 * page on 2026-12-17.
 *
 * ⛔ KEYED BY SELLER ID, NEVER BY HANDLE (commit gate, 2026-12-17): the id is the identity, as in LICENCE_WHITELIST
 * (src/lib/licence-whitelist.ts, which names VietKite's storefront by the same id). A handle can be released and claimed
 * by another seller, and "VietKite — Vietnam e-visa" over someone else's storefront would advertise a visa service on
 * eno.vn that nobody licence-checked. Ids read read-only from the database on 2026-12-17.
 * ⛔ A TITLE IS A CLAIM ABOUT THE STORE: it is used only while the store still has a live listing in one of the
 * SUBCATEGORIES it names (not the top category: "rentals" is mostly homes, so "car rental" needs car-rental). A store that
 * empties or changes trade gets `shopTitle` again, never a title that no longer describes it.
 * Each list is longest first; the first that fits a search result's title width wins, with the site name if it fits.
 */
/** `store` names the entry for a reader; the title is the store's LIVE name, then " — ", then the first phrase that fits. */
type PartnerTitle = { store: string; subcategories: readonly string[]; en: readonly string[]; vi: readonly string[] }

export const PARTNER_STORE_TITLES: Readonly<Record<string, PartnerTitle>> = {
  'b6b7b817-6af9-4d37-a762-cf54f6ec74e6': {
    store: 'VietKite',
    subcategories: ['visa-legal'],
    en: ['Vietnam e-visa, single and multiple entry', 'Vietnam e-visa services'],
    vi: ['e-visa Việt Nam nhập cảnh một lần và nhiều lần', 'dịch vụ e-visa Việt Nam'],
  },
  'e888bf62-cf41-4e8c-9930-728f560baf66': {
    store: 'Carbi',
    subcategories: ['car-rental'],
    en: ['self-drive car rental in Ho Chi Minh City', 'self-drive car rental, HCMC'],
    vi: ['thuê xe ô tô tự lái tại TP.HCM'],
  },
  'c8f9ec7b-908b-456e-88e1-4059c6dbeeef': {
    store: 'KarPlus',
    subcategories: ['car-rental'],
    en: ['self-drive car rental in Ho Chi Minh City', 'self-drive car rental, HCMC'],
    vi: ['thuê xe ô tô tự lái tại TP.HCM'],
  },
  'd1ae4a46-88c5-481b-99bc-62b5c082eee5': {
    store: 'HIMOTO',
    subcategories: ['motorbike-rental'], // "motorbike rental" needs a motorbike: e-bikes alone (ebike-rental) do not keep it
    en: ['scooter and motorbike rental in Hanoi', 'motorbike rental in Hanoi'],
    vi: ['thuê xe máy tại Hà Nội'],
  },
  cmwgyb5sl0001rjq4yuj9b2sq: {
    store: 'ShopDunk',
    subcategories: ['phones-tablets'], // the title leads with iPhones: AirPods alone (audio) do not keep it
    en: ['iPhones, AirPods and Apple accessories in Hanoi', 'iPhones and Apple accessories, Hanoi'],
    vi: ['iPhone, AirPods và phụ kiện Apple tại Hà Nội', 'iPhone và phụ kiện Apple tại Hà Nội'],
  },
  cmtr9qva90000glq44fkjs18b: {
    store: 'Điện Thoại Vui',
    subcategories: ['phones-tablets'],
    en: ['iPhone and Samsung phones in HCMC', 'iPhone and Samsung phones'],
    vi: ['điện thoại iPhone, Samsung tại TP.HCM', 'iPhone, Samsung tại TP.HCM'],
  },
}

export type StoreForTitle = {
  id: string
  name: string
  /** Subcategory slugs of the store's live listings (loadSeller's listings, `subcategorySlug`). */
  subcategories: readonly (string | null | undefined)[]
}

/** The partner store's hand-written title, or null when it has none or no longer sells what it says. */
export function partnerStoreTitle(store: StoreForTitle, siteName: string, lang: string | undefined): string | null {
  const t = Object.hasOwn(PARTNER_STORE_TITLES, store.id) ? PARTNER_STORE_TITLES[store.id] : undefined
  if (!t || !t.subcategories.some((s) => store.subcategories.includes(s))) return null
  const list = lang === 'vi' ? t.vi : t.en
  // The store's own current name, never the one written here: a partner that renames its store is titled by the new name.
  const named = list.map((x) => `${store.name} — ${x}`)
  return firstThatFits([...named.map((x) => `${x} | ${siteName}`), ...named])
}

/** A store's <title>: its hand-written one when it is a partner that still sells what it says, else `shopTitle`. */
export function storeTitle(store: StoreForTitle, siteName: string, lang: string | undefined): string {
  return partnerStoreTitle(store, siteName, lang) ?? shopTitle(store.name, siteName, lang)
}
