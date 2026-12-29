import { ENO_RUN_SELLER_IDS } from './eno-run-sellers'
import { IS_SERVICES } from './edition'

/**
 * THE PARTNER STRIP'S ROSTER (owner, 2026-11-09: "on top of website and in mobile versions have a strip where partner logos
 * will scroll from right to left 1 word explanation what each does … super professional minimal placement of partners with
 * their official logo"). Rendered by src/components/marketplace/partner-strip.tsx under the home page's header.
 *
 * ⛔ ONLY eno's OFFICIAL PARTNERS — a signed agreement, `Seller.officialPartner` (scripts/set-official-partner.mjs) — and
 * each one links to its own storefront at `/<handle>`. A handle here whose storefront does not exist yet is a dead link on
 * the home page: register the partner (scripts/register-partner-seller.mjs) BEFORE the deploy that lists it.
 *
 * ⛔ THE LOGOS ARE THE PARTNERS' OWN, FROM THEIR OWN SITES (read 2026-11-09), only trimmed to their artwork and, where a
 * tagline or URL line sat under the mark, cut back to the mark (GoPlus's "Kết Nối Tạo Giá Trị Thực", Saigon Moving's
 * "Saigonmoving.com") — at strip height that line is unreadable noise. VietKite's is a white-ground JPEG, its white made
 * transparent. 96 px tall WebP in public/partners/, shown at 18–28 px; the strip serves each screen a copy at its own density
 * (PARTNER_LOGO_HEIGHTS below).
 *   GoPlus       goplus.com.vn/logo.png
 *   Blvck        thuexemaysaigon.vn/…/Black_Retro_Motorcycle_Circle_Logo__1_-removebg-preview.png (BLVCK_LOGO_URL)
 *   VinWonders   static.vinwonders.com/production/logo_footer.png
 *   VietKite     vietkite.com.vn/wp-content/uploads/2024/12/logo-cty-canh-dieu-viet-vietkite.jpg
 *   Saigon Moving saigonmoving.com/upload/images/Group_6.png
 *
 * ⛔ EDITIONS (CLAUDE.md "EVERY FIX SHIPS TO BOTH SITES", promo-slides.ts): eno.vn promotes VietKite + VinWonders,
 * eno.forum its own visa/trip desk + VinWonders — so VietKite (e-Visa) is `marketplaceOnly`. GMBR left the roster on
 * 2026-11-09 (owner: "remove gmbr account and from strip"). The
 * marketplace partners (rentals, motorbikes, moving) and VinWonders are on both.
 *
 * `label` is ONE word for what the partner does, English + Vietnamese (tr()). `size` is the logo's optical height class:
 * a wide wordmark reads at a shorter height than a square emblem. `dark`: the mark is drawn for a black ground (Blvck's
 * cream "BLVCK" vanishes on white), so its tile is black in both themes.
 */
export type StripPartner = {
  handle: string
  name: string
  logo: { src: string; width: number; height: number }
  label: { en: string; vi: string }
  size: 'wide' | 'square'
  dark?: true
  marketplaceOnly?: true
  /**
   * An ENO-RUN partner (src/lib/eno-run-partners.ts — owner 2026-11-14): it links to `/sellers/<this id>` (an id is never
   * freed and re-claimed the way a handle can be — plan review, codex + opus) and shows ONLY while its (seller, owner) pair
   * is pinned. `handle` is then only the roster key.
   */
  enoRunSellerId?: string
}

export const PARTNER_STRIP: readonly StripPartner[] = [
  // GoPlus left the strip 2026-12-16 (owner: "actually hide all goplus listings no more import till we say so"): its rooms are hidden.
  // Blvck Motorbike left the strip 2026-11-23 (owner: "hide all blvck motorbike listings"): its 19 bikes are hidden.
  { handle: 'saigonmoving', name: 'Saigon Moving', logo: { src: '/partners/saigonmoving.webp', width: 171, height: 96 }, label: { en: 'Moving', vi: 'Chuyển nhà' }, size: 'square' },
  { handle: 'vinwonders', name: 'VinWonders', logo: { src: '/partners/vinwonders.webp', width: 174, height: 96 }, label: { en: 'Tickets', vi: 'Vé tham quan' }, size: 'square' },
  { handle: 'vietkite', name: 'VietKite', logo: { src: '/partners/vietkite.webp', width: 96, height: 96 }, label: { en: 'e-Visa', vi: 'Visa' }, size: 'square', marketplaceOnly: true },
  // Owner 2026-11-14: "partners … make sure the are added to strip". Their marks, from their own sites: CellphoneS' is drawn
  // white (its header is red), so its tile is dark; Điện Thoại Vui's is its wordmark in its brand red (#E41D31) on transparent, cut from its own 4501 px logo file (owner 2026-11-15: the
  // site's header mark is white-on-red and read as a blurry outline on the light tile).
  { handle: 'cellphones', name: 'CellphoneS', logo: { src: '/partners/cellphones.webp', width: 574, height: 96 }, label: { en: 'Gadgets', vi: 'Công nghệ' }, size: 'wide', dark: true, enoRunSellerId: 'cmt78nvif0000gpq48kvzmxjw' },
  { handle: 'dienthoaivui', name: 'Điện Thoại Vui', logo: { src: '/partners/dienthoaivui-v2.webp', width: 799, height: 96 }, label: { en: 'Phones', vi: 'Điện thoại' }, size: 'wide', enoRunSellerId: 'cmtr9qva90000glq44fkjs18b' },
  { handle: 'hoanghamobile', name: 'Hoàng Hà Mobile', logo: { src: '/partners/hoanghamobile.webp', width: 597, height: 96 }, label: { en: 'Mobiles', vi: 'Di động' }, size: 'wide', enoRunSellerId: 'cmwgyb5m10000rjq4xxjkwwaz' },
  // ShopDunk's mark is its SHOPDUNK wordmark only (2026-11-17): the file it was cut from is the full lockup with Apple's logo and
  // "Authorised Reseller", and eno's strip does not show Apple's mark.
  { handle: 'shopdunk', name: 'ShopDunk', logo: { src: '/partners/shopdunk.webp', width: 865, height: 96 }, label: { en: 'Apple', vi: 'Apple' }, size: 'wide', dark: true, enoRunSellerId: 'cmwgyb5sl0001rjq4yuj9b2sq' },
  // Owner 2026-11-17: "import car rental services … and the shops as partners … partner shops logos make sure they have their
  // logos everywhere where its needed for all partners". The five car rental partners (src/lib/car-partners.ts), each mark from
  // its own site (raw/logo.png of the 11-17 research): Carbi's emblem + wordmark; KarPlus's pale-gold KAR+ on a dark tile;
  // An Khánh's wordmark; Quê Hương's round QH emblem, its two text lines cut (unreadable at strip height). An Bình Tours is held
  // (car-partners.ts `held`): its storefront would be empty, and an empty storefront 404s.
  { handle: 'carbi', name: 'Carbi', logo: { src: '/partners/carbi.webp', width: 129, height: 96 }, label: { en: 'Cars', vi: 'Ô tô' }, size: 'square' },
  { handle: 'karplus', name: 'KarPlus', logo: { src: '/partners/karplus.webp', width: 198, height: 96 }, label: { en: 'Cars', vi: 'Ô tô' }, size: 'square', dark: true },
  { handle: 'ankhanhtravel', name: 'An Khánh Travel', logo: { src: '/partners/ankhanhtravel.webp', width: 554, height: 96 }, label: { en: 'Cars', vi: 'Ô tô' }, size: 'wide' },
  { handle: 'quehuong', name: 'Quê Hương Group', logo: { src: '/partners/quehuong.webp', width: 101, height: 96 }, label: { en: 'Cars', vi: 'Ô tô' }, size: 'square' },
  // …and an official partner the strip had left out (same day): Luật Hoàng Phi's HP mark on its blue, cut from its storefront
  // avatar, corners rounded. ⛔ SDC (sdc_store, a gift shop) is NOT a partner (owner 2026-11-17: "remove sdc store from partners").
  { handle: 'luathoangphi', name: 'Luật Hoàng Phi', logo: { src: '/partners/luathoangphi.webp', width: 96, height: 96 }, label: { en: 'Legal', vi: 'Pháp lý' }, size: 'square' },
  // Owner 2026-11-18: "add them as partners and their apartment listings" — the rental agency Saigon Cribs (apartments, villas,
  // short stays, offices: scripts/import-saigoncribs.ts). Their palm-and-wordmark on its own yellow ground, from their site's
  // logo file (Saigon-Cribs-Logo-revised-black, 2397 px square), cut to the mark with a yellow margin, corners rounded like
  // Luật Hoàng Phi's. ⚠️ Ship this entry only after the import has put listings on /saigoncribs: an empty storefront 404s.
  { handle: 'saigoncribs', name: 'Saigon Cribs', logo: { src: '/partners/saigoncribs.webp', width: 137, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'square' },
  // Owner 2026-11-18: "add them as a partner for Work permit and TRC issuance". Evisa Saigon's globe-and-EVISA mark from
  // evisasaigon.vn's own LOGO-EVISA file, its white ground made transparent and its "Access and Beyond" line cut (unreadable
  // at strip height). ⚠️ Its two listings are in Legal & permits and go live only after the licence check's approval — ship
  // this entry after that, or the strip links to a storefront with nothing on it.
  { handle: 'evisasaigon', name: 'Evisa Saigon', logo: { src: '/partners/evisasaigon.webp', width: 134, height: 96 }, label: { en: 'Permits', vi: 'Giấy phép' }, size: 'square' },
  // The motorbike rental partners (owner, 2026-11-22; src/lib/moto-partners.ts). The Extra Mile: theextramile.co's
  // theme logo.webp, trimmed. Saigon Scooter Centre: the oval of its cropped-logonew PNG (white lettering, so a dark tile),
  // the side stripes cut back to the mark.
  { handle: 'theextramile', name: 'The Extra Mile', logo: { src: '/partners/theextramile.webp', width: 151, height: 96 }, label: { en: 'Motorbikes', vi: 'Xe máy' }, size: 'square' },
  { handle: 'saigonscootercentre', name: 'Saigon Scooter Centre', logo: { src: '/partners/saigonscootercentre.webp', width: 166, height: 96 }, label: { en: 'Scooters', vi: 'Xe tay ga' }, size: 'square', dark: true },
  // HIMOTO (owner, 2026-11-30; Hà Nội; src/lib/moto-partners.ts): its own trang-chu-moi/img/logo.png, the red HiMOTO box whole
  // (owner: "full logos") — not trimmed to the lettering, which would cut the box's own margin — its corners rounded as its
  // own header shows it (border-radius 6px at 40px tall).
  // Ô Tô Lướt Sài Gòn (owner, 2026-12-07; src/lib/otoluot-partner.ts): its own /images/logo.png trimmed to the artwork. Its car
  // outline and "ÔTÔ LƯỚT" are white, so the tile is dark (on white only the red would show).
  { handle: 'otoluotsaigon', name: 'Ô Tô Lướt Sài Gòn', logo: { src: '/partners/otoluotsaigon.webp', width: 224, height: 96 }, label: { en: 'Cars', vi: 'Ô tô' }, size: 'wide', dark: true },
  { handle: 'himoto', name: 'HIMOTO', logo: { src: '/partners/himoto.webp', width: 301, height: 96 }, label: { en: 'Motorbikes', vi: 'Xe máy' }, size: 'wide' },
  // Dung Motorbikes (owner, 2026-12-25; src/lib/moto-partners.ts): its own logo.png whole, the bike over its name.
  { handle: 'dungmotorbikes', name: 'Dung Motorbikes', logo: { src: '/partners/dungmotorbikes.webp', width: 90, height: 96 }, label: { en: 'Motorbikes', vi: 'Xe máy' }, size: 'square' },
  // Xe Tốt Xuân Hạnh (owner, 2026-12-29; src/lib/moto-partners.ts): its site's header logo trimmed to the artwork, the bike over THUÊ XE MÁY SÀI GÒN.
  { handle: 'xetotxuanhanh', name: 'Xe Tốt Xuân Hạnh', logo: { src: '/partners/xetotxuanhanh.webp', width: 168, height: 96 }, label: { en: 'Motorbikes', vi: 'Xe máy' }, size: 'square' },
  // Phuong Nam Motobike (owner, 2026-12-29; Hà Nội): its site's logonew.png down to the word MOTOBIKE — the rim below carries its phone
  // numbers, and a partner is reached by eno chat.
  { handle: 'phuong-nam-motobike', name: 'Phuong Nam Motobike', logo: { src: '/partners/phuong-nam-motobike.webp', width: 148, height: 96 }, label: { en: 'Motorbikes', vi: 'Xe máy' }, size: 'square' },
  // The housing agencies (owner, 2026-11-22; src/lib/housing-partners.ts): Alpha Housing's im_logo_alpha.svg and Housing
  // Saigon's logo.png (housingsgn.com/wp-content/uploads/2023/11/), each trimmed to its artwork.
  { handle: 'alphahousing', name: 'Alpha Housing', logo: { src: '/partners/alphahousing.webp', width: 305, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'wide' },
  { handle: 'housingsaigon', name: 'Housing Saigon', logo: { src: '/partners/housingsaigon.webp', width: 282, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'wide' },
  // Central Vietnam Realty (owner, 2026-11-23; Đà Nẵng): cvr.com.vn's own /images/icons/logo.svg, rendered and trimmed.
  { handle: 'cvr', name: 'Central Vietnam Realty', logo: { src: '/partners/cvr.webp', width: 89, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'square' },
  // Premier Realty (owner, 2026-12-24; homes for sale, src/lib/premier-realty.ts): the gold-and-navy PR mark of premierrealty.vn's
  // own logo; its name and "Luxury Property Consultant" lines are cut (unreadable at strip height).
  { handle: 'premierrealty', name: 'Premier Realty', logo: { src: '/partners/premierrealty.webp', width: 104, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'square' },
  // HAGA Smartech (owner, 2026-11-25; src/lib/haga-partner.ts): repairs and used devices in An Khánh (Thảo Điền). Its own
  // userfile/config/Logo.png, the "HAGA Smartech" wordmark only (the "Smart service, always!" line cut: unreadable at strip height).
  { handle: 'hagasmartech', name: 'HAGA Smartech', logo: { src: '/partners/hagasmartech.webp', width: 1023, height: 96 }, label: { en: 'Repairs', vi: 'Sửa chữa' }, size: 'wide' },
  // JHouse (owner, 2026-11-25; Ho Chi Minh City): jhouse.vn's own /images/jhouse-logo-current.png, trimmed.
  { handle: 'jhouse', name: 'JHouse', logo: { src: '/partners/jhouse.webp', width: 300, height: 96 }, label: { en: 'Homes', vi: 'Nhà ở' }, size: 'wide' },
  // FPT Telecom (owner, 2026-11-27; home internet and TV): fpt.vn's own logo-ftel.svg, rendered and trimmed. It was the one
  // official partner missing here (owner 2026-11-29: "make sure all partners have their logos everywhere they should have").
  { handle: 'fpttelecom', name: 'FPT Telecom', logo: { src: '/partners/fpttelecom.webp', width: 291, height: 96 }, label: { en: 'Internet', vi: 'Internet' }, size: 'wide' },
]

/** Where a strip entry links: an eno-run partner's storefront by id, every other partner by its handle. */
export function stripHref(p: StripPartner): string {
  return p.enoRunSellerId ? `/sellers/${p.enoRunSellerId}` : `/${p.handle}`
}

/**
 * ⛔ EACH LOGO AT THE HEIGHTS THE STRIP PAINTS IT (SEO Site Checkup 2026-11-24, "Resize oversized images"): the 96 px
 * originals are shown 28 px tall (a wide mark 18–20 px), so a 1x desktop downloaded 3–5× the pixels it showed — 216 KB of
 * marks where ~31–43 KB is enough. scripts/gen-partner-logo-sizes.mjs writes `<name>-h<H>.webp` beside each roster logo at
 * these heights (it reads `size` from this file's roster lines); the strip offers them as srcset 1x / 2x / 3x, the square
 * marks' 3x being the original (a wide mark's 3x is its 64 px copy: 60 px is all a 3x screen paints).
 * Adding a partner: run the script and commit its files — partner-strip.logo-sizes.test.ts fails until they exist.
 */
export const PARTNER_LOGO_HEIGHTS = { wide: [24, 48, 64], square: [32, 64] } as const satisfies Record<StripPartner['size'], readonly number[]>

/** A roster logo's srcset (`PARTNER_LOGO_HEIGHTS`). */
export function partnerLogoSrcSet(p: Pick<StripPartner, 'logo' | 'size'>): string {
  const base = p.logo.src.replace(/\.webp$/, '')
  const sized = PARTNER_LOGO_HEIGHTS[p.size].map((h, i) => `${base}-h${h}.webp ${i + 1}x`)
  return p.size === 'square' ? [...sized, `${p.logo.src} 3x`].join(', ') : sized.join(', ')
}

/** The partners this edition shows: eno.forum leaves out the visa partner that competes with its own desk. */
export function stripPartners(services: boolean = IS_SERVICES): StripPartner[] {
  const pinned = new Set(ENO_RUN_SELLER_IDS)
  return PARTNER_STRIP.filter((p) => !(services && p.marketplaceOnly) && (!p.enoRunSellerId || pinned.has(p.enoRunSellerId)))
}
