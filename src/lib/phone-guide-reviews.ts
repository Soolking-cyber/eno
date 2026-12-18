/**
 * THE PHONE GUIDES' LEDGER — one line per guide whose words live in src/content/phone-guides/<slug>.json: its language, its
 * pair, and the digest of the JSON on record (`reviewedDigest`: SHA-256 of the parsed JSON, first 16 hex —
 * src/lib/teach-guides/digest.ts, the teach and guides libraries' digest). src/lib/phone-guides/content.ts fails the build
 * when a JSON no longer matches its line, so an edit to a guide's words always arrives with its new line in the same change.
 *
 * ⛔ NO PERSON HAS REVIEWED THESE TEXTS AS JSON. Every digest below is of the JSON as it was extracted from the pages' hand-written JSX
 * on 2026-12-15 (step 1 of the phone-guides plan; the last twenty pages, ten pairs, on 2026-12-17), plus the edits made in code since:
 * Sources lists and fact corrections (the first sixteen on 2026-12-15, the last twenty on 2026-12-17). So there is NO `reviewed` date here, and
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
  { slug: 'best-place-to-buy-iphone-vietnam', lang: 'en', pair: 'mua-iphone-o-dau-uy-tin', reviewedDigest: '01a227b0ce078131' },
  { slug: 'mua-iphone-o-dau-uy-tin', lang: 'vi', pair: 'best-place-to-buy-iphone-vietnam', reviewedDigest: '3f40473d253a4aa3' },
  { slug: 'samsung-galaxy-buying-guide-vietnam', lang: 'en', pair: 'mua-samsung-galaxy-dong-nao', reviewedDigest: 'd29b35fce6ab2d6f' },
  { slug: 'mua-samsung-galaxy-dong-nao', lang: 'vi', pair: 'samsung-galaxy-buying-guide-vietnam', reviewedDigest: '12cefeef9f2c4a89' },
  { slug: 'phone-instalments-vietnam', lang: 'en', pair: 'mua-dien-thoai-tra-gop', reviewedDigest: '785ac466427f6351' },
  { slug: 'mua-dien-thoai-tra-gop', lang: 'vi', pair: 'phone-instalments-vietnam', reviewedDigest: 'dfb7042a977f701d' },
  { slug: 'buying-a-used-iphone-vietnam', lang: 'en', pair: 'kinh-nghiem-mua-iphone-cu', reviewedDigest: '63f8926b910e3628' },
  { slug: 'kinh-nghiem-mua-iphone-cu', lang: 'vi', pair: 'buying-a-used-iphone-vietnam', reviewedDigest: '4ab605128649957f' },
  { slug: 'phones-under-10-million-vietnam', lang: 'en', pair: 'dien-thoai-duoi-10-trieu', reviewedDigest: '29b70e10139fe4e7' },
  { slug: 'dien-thoai-duoi-10-trieu', lang: 'vi', pair: 'phones-under-10-million-vietnam', reviewedDigest: 'e1ad261a6883bf48' },
  { slug: 'budget-5g-phones-vietnam', lang: 'en', pair: 'dien-thoai-5g-gia-re', reviewedDigest: 'd979ce2cbcfb3578' },
  { slug: 'dien-thoai-5g-gia-re', lang: 'vi', pair: 'budget-5g-phones-vietnam', reviewedDigest: 'a6cbf0ee0bdac93d' },
  { slug: 'best-value-phones-vietnam', lang: 'en', pair: 'dien-thoai-tam-trung-dang-mua', reviewedDigest: 'a1ee5c15dd64d20a' },
  { slug: 'dien-thoai-tam-trung-dang-mua', lang: 'vi', pair: 'best-value-phones-vietnam', reviewedDigest: 'd53beaa03c3bb587' },
  { slug: 'chinh-hang-vs-xach-tay-vietnam', lang: 'en', pair: 'iphone-chinh-hang-va-xach-tay', reviewedDigest: '7667deeb573bcd6e' },
  { slug: 'iphone-chinh-hang-va-xach-tay', lang: 'vi', pair: 'chinh-hang-vs-xach-tay-vietnam', reviewedDigest: 'dea746f80103a34b' },
  { slug: 'iphone-18-vs-iphone-17-vietnam', lang: 'en', pair: 'co-nen-len-doi-iphone-18', reviewedDigest: 'b65e76eb883dda87' },
  { slug: 'co-nen-len-doi-iphone-18', lang: 'vi', pair: 'iphone-18-vs-iphone-17-vietnam', reviewedDigest: 'cb2f8301c3b96095' },
  { slug: 'iphone-vs-samsung-vietnam', lang: 'en', pair: 'nen-mua-iphone-hay-samsung', reviewedDigest: '0522098684546bed' },
  { slug: 'nen-mua-iphone-hay-samsung', lang: 'vi', pair: 'iphone-vs-samsung-vietnam', reviewedDigest: '26e07147fc5bc7f1' },
  { slug: 'foldable-phones-vietnam', lang: 'en', pair: 'dien-thoai-gap-nen-mua-loai-nao', reviewedDigest: '7ac9f23495b9d80a' },
  { slug: 'dien-thoai-gap-nen-mua-loai-nao', lang: 'vi', pair: 'foldable-phones-vietnam', reviewedDigest: '8c79598328be0037' },
  { slug: 'esim-vietnam-guide', lang: 'en', pair: 'esim-viettel-vinaphone-mobifone', reviewedDigest: '13659107b2dcaee1' },
  { slug: 'esim-viettel-vinaphone-mobifone', lang: 'vi', pair: 'esim-vietnam-guide', reviewedDigest: 'ee542c14ec049f6e' },
  { slug: 'ipad-buying-guide-vietnam', lang: 'en', pair: 'mua-ipad-loai-nao-tot', reviewedDigest: '04e4e1453160dc9b' },
  { slug: 'mua-ipad-loai-nao-tot', lang: 'vi', pair: 'ipad-buying-guide-vietnam', reviewedDigest: 'ebc59747fa1d9af7' },
  { slug: 'phone-warranty-repair-vietnam', lang: 'en', pair: 'bao-hanh-sua-chua-dien-thoai', reviewedDigest: 'd70d758d28f3a5d9' },
  { slug: 'bao-hanh-sua-chua-dien-thoai', lang: 'vi', pair: 'phone-warranty-repair-vietnam', reviewedDigest: '9c736e81500d5c42' },
  { slug: 'selling-your-phone-vietnam', lang: 'en', pair: 'ban-dien-thoai-cu-duoc-gia', reviewedDigest: '88e7d5a71b8a4d1e' },
  { slug: 'ban-dien-thoai-cu-duoc-gia', lang: 'vi', pair: 'selling-your-phone-vietnam', reviewedDigest: '3e70259a06bad4e2' },
  { slug: 'iphone-battery-replacement-vietnam', lang: 'en', pair: 'thay-pin-iphone-o-dau', reviewedDigest: 'b90715e3a0b5618e' },
  { slug: 'thay-pin-iphone-o-dau', lang: 'vi', pair: 'iphone-battery-replacement-vietnam', reviewedDigest: '5ba2a661fb02adb4' },
  { slug: 'phone-accessories-vietnam', lang: 'en', pair: 'phu-kien-dien-thoai-nen-mua', reviewedDigest: 'd2c0e2fc443a56a7' },
  { slug: 'phu-kien-dien-thoai-nen-mua', lang: 'vi', pair: 'phone-accessories-vietnam', reviewedDigest: 'da35370b589d6c41' },
]
