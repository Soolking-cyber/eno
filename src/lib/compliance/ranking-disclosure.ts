// ── Ranking transparency — DERIVED FROM THE LIVE FORMULA, NEVER HAND-WRITTEN ────────────────────
//
// Law 122/2025/QH15 requires a marketplace to disclose the main parameters determining how listings
// are ranked, and their relative importance. That makes the published page a LEGAL STATEMENT about
// our own code.
//
// ⚠️ SO IT IS COMPUTED FROM `RANK`, NOT TRANSCRIBED FROM IT. A hand-written "60% / 25% / 15%" is
// true only until someone tunes a constant — and `ranking-formula.ts` exists precisely because
// three copies of this formula had ALREADY drifted apart in this repo (seed.ts still ran an ancient
// 0.5/0.5 blend). A stale marketing number is embarrassing; a stale disclosure is a false statement
// to a regulator. `ranking-disclosure.test.ts` fails the build if these ever diverge.
//
// ⚠️ Both editions. This is not visa/itinerary-gated.

import { RANK } from '@/lib/ranking-formula'

/** A disclosed ranking factor: what it is, how much it counts, and what it actually measures. */
export type RankingFactor = {
  key: string
  /** Share of the composite, 0–100, already rounded for display. */
  weightPct: number
  labelEn: string
  labelVi: string
  /** Plain-language description of the SIGNAL — not the maths. */
  explainEn: string
  explainVi: string
}

/**
 * ⚠️ ROUND, THEN RECONCILE. Three weights that each round independently can publish as 59/25/15 —
 * and a disclosure whose percentages do not total 100 invites exactly the question we are trying to
 * pre-empt. The largest factor absorbs the rounding residue so the published set always sums to 100.
 */
function toPercentages(weights: number[]): number[] {
  const pct = weights.map((w) => Math.round(w * 100))
  const drift = 100 - pct.reduce((a, b) => a + b, 0)
  if (drift !== 0) {
    const largest = pct.indexOf(Math.max(...pct))
    pct[largest] += drift
  }
  return pct
}

const TRUST = {
  key: 'trust',
  labelEn: 'Seller trust score',
  labelVi: 'Điểm uy tín của người bán', // the UI's term (trust-score.tsx, /trust) — one name for one score
  explainEn:
    'An evidence-based score built from completed transactions, buyer reviews, response behaviour, verified identity, and confirmed reports. It is never adjusted by payment.',
  explainVi:
    'Điểm dựa trên bằng chứng: giao dịch đã hoàn tất, đánh giá của người mua, mức độ phản hồi, danh tính đã xác minh và các báo cáo đã được xác nhận. Không bao giờ thay đổi vì lý do thanh toán.',
}

const RECENCY = {
  key: 'recency',
  labelEn: 'Freshness',
  labelVi: 'Độ mới',
  // ⚠️ The half-life is derived too: exp(-t/DECAY_DAYS) = 0.5 → t = DECAY_DAYS·ln2.
  explainEn: `How recently the listing was posted, decaying continuously — a listing loses about half of this component after ${Math.round(RANK.DECAY_DAYS * Math.LN2)} days.`,
  explainVi: `Tin đăng mới được ưu tiên, giảm dần liên tục — sau khoảng ${Math.round(RANK.DECAY_DAYS * Math.LN2)} ngày, yếu tố này còn lại một nửa.`,
}

/** Browse (no query): trust leads, then demand, then freshness. */
export function browseFactors(): RankingFactor[] {
  const [t, d, r] = toPercentages([RANK.BROWSE_TRUST_W, RANK.BROWSE_RELEVANCE_W, RANK.BROWSE_RECENCY_W])
  return [
    { ...TRUST, weightPct: t },
    {
      key: 'demand',
      weightPct: d,
      labelEn: 'Buyer interest',
      labelVi: 'Mức độ quan tâm của người mua',
      explainEn: `How many buyers viewed and contacted this listing. Revealing contact details counts far more than a passing view (about ${RANK.DEMAND_CONTACT_W}×), and the effect saturates so a single popular listing cannot dominate a category.`,
      explainVi: `Số người mua đã xem và liên hệ. Việc xem thông tin liên hệ có trọng số cao hơn nhiều so với lượt xem thoáng qua (khoảng ${RANK.DEMAND_CONTACT_W} lần), và có giới hạn để một tin đăng phổ biến không thể chiếm lĩnh cả danh mục.`,
    },
    { ...RECENCY, weightPct: r },
  ]
}

/** Search (query present): relevance keeps a slim lead, trust is a heavyweight co-factor. */
export function searchFactors(): RankingFactor[] {
  const [rel, t, rec] = toPercentages([RANK.SEARCH_REL_W, RANK.SEARCH_TRUST_W, RANK.SEARCH_RECENCY_W])
  return [
    {
      key: 'relevance',
      weightPct: rel,
      labelEn: 'Match to your search',
      labelVi: 'Mức độ phù hợp với từ khoá của bạn',
      explainEn:
        'How well the listing matches the words you typed — title, category, brand and model.',
      explainVi:
        'Tin đăng khớp với từ khoá bạn nhập đến mức nào — tiêu đề, danh mục, thương hiệu và mẫu mã.',
    },
    { ...TRUST, weightPct: t },
    { ...RECENCY, weightPct: rec },
  ]
}

/** Featured placement is disclosed as a fixed, labelled boost — not hidden inside "relevance". */
export const FEATURED_BOOST_PCT = Math.round(RANK.FEATURED_BOOST * 100)

/**
 * The date /legal/ranking prints as "Last updated" (ISO, Vietnam) — the page's OWN date, not
 * LEGAL_AMENDMENT's.
 *
 * ⛔ TIED TO THE QUY CHẾ'S VERSION 8 FOR ITS DEPLOY, SO THERE IS ONE DATE TO SET (2026-11-30, the version 4 and version 3
 * precedents). The Google AdSense ads (owner, 2026-11-29 — src/lib/adsense.ts) reach this page ("Ads and commission", and
 * the opening line, which no longer says placement is not sold) and Quy chế Article 14 in the SAME deploy, so the page's
 * date is REGULATIONS_AMENDMENT.published — the placeholder the deployer replaces with the real deploy day there, held to
 * that day by the deploy gate. Do not re-date it at any other time.
 * ⛔ AND KEPT FOR THE QUY CHẾ'S VERSION 9 (2026-11-30, the same day — owner: "no need to ask just serve everyone"): its deploy
 * changes this page again ("Ads and commission": Google's ads for every website visitor, personalised only with
 * Advertising), and it re-uses REGULATIONS_AMENDMENT on version 8's day, so the date does not move and stays one to set.
 * ⛔ AND KEPT FOR THE QUY CHẾ'S VERSION 10 (2026-11-30, the same day again — owner: "ios and android apps next they should
 * show ads too"): its deploy changes this page again ("Ads and commission": Google's ads also in the eno apps from iOS 1.4 and
 * Android 1.0.6, always non-personalised there), on the same record and day.
 * ⛔ AND KEPT FOR THE QUY CHẾ'S VERSION 11 (2026-11-30, the same day once more — owner: "… no more than 1 ad per 10 products
 * scrolled"): its deploy changes this page again ("Ads and commission": the feeds' native ad placements), on the same record.
 * (A literal 2026-11-30 while version 12 — Articles 4 and 13, retention, 2026-12-02 — held the record: it changed nothing here.)
 * ⛔ AND TIED AGAIN FOR THE QUY CHẾ'S VERSION 13 (2026-12-03 — owner: "also double the frequency of adds", "look for more creative
 * places to place ads"): its deploy changes this page ("Ads and commission": the places of Google's ads, and “Remove ads”).
 * ⚠️ THE TIE IS FOR THESE CHANGES ONLY. The next change to this page that ships WITHOUT a Quy chế amendment replaces it with
 * its own literal deploy day; a later Quy chế amendment that does not change this page must not move it either — before
 * that amendment re-uses REGULATIONS_AMENDMENT, type version 13's real publication day here (legal-copy.test.tsx holds the
 * tie only while REGULATIONS_VERSION is '13').
 * ✅ DONE 2026-12-08: version 14 (Articles 6 and 7, who may review a seller) re-used the record and changes nothing here — a
 * literal below.
 * (Before: 29/10/2026, the Quy chế's version 4 — the home page's in-app rule, src/lib/in-app-listing.ts — a literal through
 * versions 5, 6 and 7, which did not change this page.)
 *
 * ⚠️ WHY ITS OWN DATE (review, 2026-10-04). Until then the page printed LEGAL_AMENDMENT.published, which is
 * true only while the page changes WITH an amendment. This disclosure follows the code (a ranking change
 * must reach it at once — docs/compliance-2026.md §4.1), so it is updated between amendments; re-dating
 * an amendment to suit it would falsify the Quy chế's own dates and trip the deploy gate.
 * ⚠️ Typed, never read from the clock: the page prerenders (revalidate 3600), and a build-time date
 * would move with every rebuild.
 */
// ⛔ 2026-12-11: the search paragraph on intent words, corrected spellings and fewer words (owner: "1 go" — fix search) changes
// this page WITHOUT a Quy chế amendment, so it gets its own literal — ⚠️ THE DEPLOY DAY: if it ships on another day, re-type it then.
// (Before: 2026-12-10, "Teachers and job posts"; before that 2026-12-03, the Quy chế's version 13.)
// 2026-12-22: the search paragraph on “looking for” and city names, the same rule.
// 2027-01-01: the places of Google's ads (the Quy chế's versions 15 and 16, both that day). ⚠️ The deploy day, as above.
export const RANKING_DISCLOSURE_UPDATED: string = '2027-01-01'
