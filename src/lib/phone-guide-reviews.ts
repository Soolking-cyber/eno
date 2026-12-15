/**
 * THE PHONE GUIDES' LEDGER — one line per guide whose words live in src/content/phone-guides/<slug>.json: its language, its
 * pair, and the digest of the JSON on record (`reviewedDigest`: SHA-256 of the parsed JSON, first 16 hex —
 * src/lib/teach-guides/digest.ts, the teach and guides libraries' digest). src/lib/phone-guides/content.ts fails the build
 * when a JSON no longer matches its line, so an edit to a guide's words always arrives with its new line in the same change.
 *
 * ⛔ NO PERSON HAS REVIEWED THESE TEXTS AS JSON. Every digest below is of the JSON as it was extracted, unchanged in its words,
 * from the pages' hand-written JSX on 2026-12-15 (step 1 of the phone-guides plan). So there is NO `reviewed` date here, and
 * nothing on a page or in its JSON-LD may say "approved by" or "reviewed" for these guides: SeoArticle's `approved` is set only
 * from an approval on record, and this ledger records none. When a person approves a text, the line gains the date of that
 * approval and the digest of the text approved — not before.
 *
 * `lang` and `pair` repeat src/lib/phone-guides.ts on purpose (the loader checks they agree): a line names the text it covers
 * without a second file open.
 */
export type PhoneGuideReview = {
  slug: string
  lang: 'en' | 'vi'
  pair: string
  /** Digest of the JSON on record (see the file header: as extracted on 2026-12-15, no review yet). */
  reviewedDigest: string
}

export const PHONE_GUIDE_REVIEWS: readonly PhoneGuideReview[] = [
  { slug: 'vat-refund-phone-vietnam', lang: 'en', pair: 'hoan-thue-vat-mua-dien-thoai', reviewedDigest: '0ec211de3f5bab02' },
  { slug: 'hoan-thue-vat-mua-dien-thoai', lang: 'vi', pair: 'vat-refund-phone-vietnam', reviewedDigest: '02051e4935ecbca9' },
  { slug: 'best-place-to-buy-iphone-vietnam', lang: 'en', pair: 'mua-iphone-o-dau-uy-tin', reviewedDigest: '3a03c5e1f8b9b224' },
  { slug: 'mua-iphone-o-dau-uy-tin', lang: 'vi', pair: 'best-place-to-buy-iphone-vietnam', reviewedDigest: 'c5687deaf10d34c9' },
  { slug: 'samsung-galaxy-buying-guide-vietnam', lang: 'en', pair: 'mua-samsung-galaxy-dong-nao', reviewedDigest: '6d2cffdda45e01c8' },
  { slug: 'mua-samsung-galaxy-dong-nao', lang: 'vi', pair: 'samsung-galaxy-buying-guide-vietnam', reviewedDigest: '29906d73c49f0c98' },
  { slug: 'phone-instalments-vietnam', lang: 'en', pair: 'mua-dien-thoai-tra-gop', reviewedDigest: '53aa57b2d41dadc0' },
  { slug: 'mua-dien-thoai-tra-gop', lang: 'vi', pair: 'phone-instalments-vietnam', reviewedDigest: 'd84c667615249c12' },
  { slug: 'buying-a-used-iphone-vietnam', lang: 'en', pair: 'kinh-nghiem-mua-iphone-cu', reviewedDigest: '40379593133af2a3' },
  { slug: 'kinh-nghiem-mua-iphone-cu', lang: 'vi', pair: 'buying-a-used-iphone-vietnam', reviewedDigest: '95d55180eaa195e2' },
  { slug: 'phones-under-10-million-vietnam', lang: 'en', pair: 'dien-thoai-duoi-10-trieu', reviewedDigest: 'c50efe48cf0a3cb8' },
  { slug: 'dien-thoai-duoi-10-trieu', lang: 'vi', pair: 'phones-under-10-million-vietnam', reviewedDigest: '871538cf70b9dfc6' },
  { slug: 'budget-5g-phones-vietnam', lang: 'en', pair: 'dien-thoai-5g-gia-re', reviewedDigest: '2f61c68619312af8' },
  { slug: 'dien-thoai-5g-gia-re', lang: 'vi', pair: 'budget-5g-phones-vietnam', reviewedDigest: '66721f7a66a10d5b' },
  { slug: 'best-value-phones-vietnam', lang: 'en', pair: 'dien-thoai-tam-trung-dang-mua', reviewedDigest: '445841952e25dd13' },
  { slug: 'dien-thoai-tam-trung-dang-mua', lang: 'vi', pair: 'best-value-phones-vietnam', reviewedDigest: '57bffe16b6266cdd' },
]
