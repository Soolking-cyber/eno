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
  { slug: 'vat-refund-phone-vietnam', lang: 'en', pair: 'hoan-thue-vat-mua-dien-thoai', reviewedDigest: 'b5df9bfeb48e25ae' },
  { slug: 'hoan-thue-vat-mua-dien-thoai', lang: 'vi', pair: 'vat-refund-phone-vietnam', reviewedDigest: '4515a3b569e10321' },
  { slug: 'best-place-to-buy-iphone-vietnam', lang: 'en', pair: 'mua-iphone-o-dau-uy-tin', reviewedDigest: 'f38bea4c4fa8d443' },
  { slug: 'mua-iphone-o-dau-uy-tin', lang: 'vi', pair: 'best-place-to-buy-iphone-vietnam', reviewedDigest: '0cd89cadc3b6c5e2' },
  { slug: 'samsung-galaxy-buying-guide-vietnam', lang: 'en', pair: 'mua-samsung-galaxy-dong-nao', reviewedDigest: '5cc6aab9b39a485e' },
  { slug: 'mua-samsung-galaxy-dong-nao', lang: 'vi', pair: 'samsung-galaxy-buying-guide-vietnam', reviewedDigest: '5cce12dd47d0ba43' },
  { slug: 'phone-instalments-vietnam', lang: 'en', pair: 'mua-dien-thoai-tra-gop', reviewedDigest: '392967486daa72bb' },
  { slug: 'mua-dien-thoai-tra-gop', lang: 'vi', pair: 'phone-instalments-vietnam', reviewedDigest: '42b27d220f5e554a' },
  { slug: 'buying-a-used-iphone-vietnam', lang: 'en', pair: 'kinh-nghiem-mua-iphone-cu', reviewedDigest: 'c6a799308e81213e' },
  { slug: 'kinh-nghiem-mua-iphone-cu', lang: 'vi', pair: 'buying-a-used-iphone-vietnam', reviewedDigest: '4351e1fa6ceb6598' },
  { slug: 'phones-under-10-million-vietnam', lang: 'en', pair: 'dien-thoai-duoi-10-trieu', reviewedDigest: '318a1af8702a8938' },
  { slug: 'dien-thoai-duoi-10-trieu', lang: 'vi', pair: 'phones-under-10-million-vietnam', reviewedDigest: 'df5ea1ad62b4d09a' },
  { slug: 'budget-5g-phones-vietnam', lang: 'en', pair: 'dien-thoai-5g-gia-re', reviewedDigest: '208bc65524ab6c9e' },
  { slug: 'dien-thoai-5g-gia-re', lang: 'vi', pair: 'budget-5g-phones-vietnam', reviewedDigest: '100aef78ac561837' },
  { slug: 'best-value-phones-vietnam', lang: 'en', pair: 'dien-thoai-tam-trung-dang-mua', reviewedDigest: '8fd6a75eb56d6660' },
  { slug: 'dien-thoai-tam-trung-dang-mua', lang: 'vi', pair: 'best-value-phones-vietnam', reviewedDigest: '7fe5c31efc6d3298' },
]
