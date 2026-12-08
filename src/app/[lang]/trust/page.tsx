import { SITE_NAME } from '@/lib/edition'
import type { Metadata } from 'next'
import { withShare } from '@/lib/site-identity'
import type { ReactNode } from 'react'
import { TrustScore } from '@/components/marketplace/trust-score'
import { Tr } from '@/context/language-context'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { Bilingual } from '@/components/marketplace/bilingual'

/** Both link-preview cards, built whole by withShare() from the English title and description. */
const METADATA: Metadata = withShare({
  title: `How trust works — ${SITE_NAME}`,
  description: 'eno.vn uses a single Trust Score, shown in color, instead of stars. Learn how accounts earn and lose trust.',
  alternates: { canonical: '/trust' },
})

/**
 * ⚠️ PER LANGUAGE VARIANT, because the `[lang]` segment is: the proxy serves a Vietnamese reader the
 * `vi` render, and its <title> was the English one (L-CONTENT-VI, 2026-09-29). The description — and
 * both share cards — stay English on both: they are what a share scraper, which sends no language, reads.
 */
export async function generateMetadata({ params }: { params: Promise<{ lang: string }> }): Promise<Metadata> {
  const { lang } = await params
  return lang === 'vi' ? { ...METADATA, title: `Cách điểm uy tín hoạt động — ${SITE_NAME}` } : METADATA
}

// Flat, single-canvas content page (matches Guide/About) — no boxes; the tier ladder
// and the points tables are rows separated by hairlines (divide-y), never panels.
//
// Every prose paragraph below carries `leading-relaxed`, and that is deliberate rather
// than decoration. ContentSection caps body copy at 70ch, and a 70ch measure set at
// text-sm's default 14/20 (ratio 1.43) is a hard line to track back on — the eye loses
// its place returning to the left edge. The page was also arguing with itself: of its
// seven prose paragraphs, six sat at 1.43 and one at 1.63 — the tell that the leading
// was never chosen, just inherited. /guide, /about, /safety, /privacy and /terms all
// set their prose relaxed; this page is now the same, measured at 1.63 across all
// seven. The four compact notes inside Band keep the tighter 1.43 on purpose — those
// are list metadata beside a fixed-height shield, not prose, and relaxing them only
// makes the ladder taller. So "every paragraph on the page" is NOT the claim here and
// a reviewer reading it that way will find four counterexamples: the claim is every
// PROSE paragraph, and the ladder notes are deliberately not prose.
//
// ⚠️ `range` IS A NODE: the numeric ranges ("110–150") are the same in every language and go in raw,
// so they never become translation keys; only "below 60" is words, and it arrives as its own <Tr>.
function Band({ score, name, range, note }: { score: number; name: string; range: ReactNode; note: string }) {
  return (
    <div className="flex items-start gap-4 py-4">
      <TrustScore score={score} size="lg" />
      <div className="min-w-0">
        <div className="text-base font-bold text-foreground"><Tr text={name} /> <span className="text-sm font-normal text-ink-4 tabular-nums">· {range}</span></div>
        <p className="mt-0.5 text-sm text-body"><Tr text={note} /></p>
      </div>
    </div>
  )
}

// Clear action → points table. Green for rewards, red for penalties — and the SIGN carries the
// meaning too (a true minus, U+2212), so hue is never the only difference (WCAG 1.4.1).
//
// ⚠️ THE SUB-LINE IS THE RULE, NOT METADATA. "Verified phone +10, verified identity +10 while it is current, account
// older than 90 days +5" is the method this page exists to publish, and it was set at 12px in ink-4
// like a caption (C-TRUST, measured 2026-09-29). It reads as body copy now: 14px, relaxed, body ink.
//
// ⚠️ `cap`: IN "HOW THE SCORE IS BUILT" EVERY NUMBER IS A CEILING, AND THE COLUMN SAYS SO (2026-11-06 audit). Each is the
// most a component can move the score — Conduct's −90 is the deepest it can cut, not a charge every account pays — and a
// bare "−90" under three bare "+" values read as a fixed penalty. The penalties table keeps bare values: those ARE the
// amounts one confirmed report subtracts.
// ⚠️ max-w-[60ch], THE PROSE MEASURE: the rows ran to the 70ch wrapper, so the values and hairlines stood ~100px right
// of the paragraphs above them. The tier ladder's rows take the same edge.
function Points({ rows, cap = false }: { rows: [string, number, string][]; cap?: boolean }) {
  return (
    <div className="max-w-[60ch] divide-y divide-border">
      {rows.map(([action, pts, sub], i) => (
        <div key={i} className="flex items-start justify-between gap-4 py-3">
          <div className="min-w-0">
            <div className="text-base font-semibold text-foreground"><Tr text={action} /></div>
            {sub && <div className="mt-1 text-sm leading-relaxed text-body"><Tr text={sub} /></div>}
          </div>
          <span className={`shrink-0 text-base font-bold tabular-nums ${pts > 0 ? 'text-success' : 'text-destructive'}`}>
            {cap && <span className="mr-1 text-xs font-medium text-muted-foreground"><Bilingual en="up to" vi="tối đa" /></span>}
            {pts > 0 ? `+${pts}` : `\u2212${Math.abs(pts)}`}
          </span>
        </div>
      ))}
    </div>
  )
}

// Copy mirrors the v2 engine (src/lib/trust-math.ts): windowed + decayed composite,
// Bayesian reviews, Wilson responsiveness, frozen-scam rule, reviewer credibility,
// volume-gated tiers, dual-threshold demotion. Keep numbers in sync with TRUST.
export default function TrustPage() {
  return (
    <ContentPage
      title="How trust works on eno.vn"
      titleVi="Cách điểm uy tín hoạt động trên eno.vn"
      // ⛔ NO "instead of stars and badges" (owner, 2026-10-04): an official partner shows a partner badge, a
      // verified business a business badge, and reviews carry stars — the score sits beside them, not instead.
      intro={<Tr text="Every account has one Trust Score — a single number, shown in color. It is recomputed every day from what an account actually does on eno.vn, and recent behavior counts more than the past — so the score always reflects who a seller is now, not who they used to be." />}
      sections={[
        { id: 'colors', label: 'What the colors mean', labelVi: 'Ý nghĩa các màu' },
        { id: 'built', label: 'How the score is built', labelVi: 'Điểm được tính thế nào' },
        { id: 'reviews', label: 'Reviews' },
        { id: 'penalties', label: 'What costs you trust', labelVi: 'Điều gì làm giảm uy tín' },
        { id: 'fair', label: 'Fair by design', labelVi: 'Công bằng ngay từ thiết kế' },
      ]}
    >
      <ContentSection id="colors" title="What the colors mean" titleVi="Ý nghĩa các màu">
          <p className="text-base leading-relaxed text-body"><Bilingual en="Scores run from 0 to 150." vi="Điểm nằm trong khoảng từ 0 đến 150." />{' '}<Tr text="Every account starts at 60 — a neutral 'Building' state, not a warning. The upper tiers are earned with real volume: a badge certifies a track record, never just a number." /></p>
          {/* ⛔ ONLY BANDS A SCORE CAN REACH (C-TRUST, owner-approved 2026-09-29). This ladder opened
              with "Elite · 160 and up" while composeScore clamps every score at TRUST.MAX = 150
              (src/lib/trust-math.ts) — a published tier nobody can ever be in. trust-score.ts keeps
              160 as headroom ON PURPOSE (read its note before touching it); what changed is that
              this page no longer advertises it. ./trust-ladder-contract.test.ts holds every band
              here to TRUST.MAX, so raising the cap means re-adding the band, not the other way round. */}
          <div className="mt-1 max-w-[60ch] divide-y divide-border">
            <Band score={130} name="Exceptional" range="110–150" note="At least 10 completed deals in the last year, reviews from 5 different buyers, a proven fast-reply record, and 6 clean months." />
            {/* 2026-11-06 audit: what must all hold, then the either/or, as tierFor (trust-math.ts) groups them.
                ⛔ NO "verified account" HERE (owner 2026-11-08): tierFor has no verification gate, so the page claims none.
                The owner will gate Trusted on a verified phone once eno has 100,000 users; the words come back with that gate. */}
            <Band score={95} name="Trusted" range="85–109" note="At least 3 completed deals and a clean last 90 days — plus either 60 days on eno or reviews from 3 different buyers." />
            <Band score={70} name="Building" range="60–84" note="Where every account starts, and where accounts with fewer than 3 completed deals stay. Not a penalty — just an unproven track record." />
            <Band score={45} name="Restricted" range={<Tr text="below 60" />} note="A serious or repeated confirmed problem — including any confirmed scam. New listings may be held for review." />
          </div>
          {/* 2026-11-06 audit: the one place /trust says what an official partner shows, as /about and /partners put it and as
              the owner ruled (2026-10-04, recorded in guide/page.tsx: a partner shows its partner badge instead). The badge
              takes the score's place on a partner's listings and storefront (listing-card, pdp-shop-link, seller-storefront
              trustShown; owner 2026-08-13: partner replaces trust). */}
          <p className="text-base leading-relaxed text-body"><Bilingual en="On an official partner’s listings and storefront, the partner badge takes the place of the score: it records a signed agreement with eno, not a track record." vi="Trên tin đăng và gian hàng của đối tác chính thức, huy hiệu đối tác được hiển thị thay cho điểm uy tín: huy hiệu này ghi nhận thoả thuận đã ký với eno, chứ không phải thành tích giao dịch." /></p>
      </ContentSection>

      <ContentSection id="built" title="How the score is built" titleVi="Điểm được tính thế nào">
          <p className="text-base leading-relaxed text-body"><Tr text="The score starts at 60 and adds four components, each with a hard ceiling — so no single tactic can be farmed to the top. Everything except verification is windowed: only recent behavior moves it." /></p>
          <div className="mt-1">
            <Points cap rows={[
              // ⛔ MIRRORS TRUST.V_PHONE / V_KYC / V_AGE / V_AGE_DAYS (trust-math.ts); trust-ladder-contract.test.ts holds the
              // numbers and the curated Vietnamese (vi-overrides.ts). The identity counts while deriveVerification says
              // 'verified' (owner, 2026-10-15) — not one-time, and not business verification.
              ['Verification', 25, 'Gates: verified phone +10, verified identity (an ID document and a selfie checked by eno’s team) +10 while it is current, account older than 90 days +5'],
              ['Quality', 40, 'Verified-buyer reviews (up to 25), proven reply speed (up to 10), fresh availability on your listings (up to 5)'],
              ['Track record', 25, 'Completed deals in the last 12 months — with diminishing returns, so volume alone can\'t buy the top'],
              ['Conduct', -90, 'Confirmed reports subtract, weighted by severity and by who reported — and fade only as described below'],
            ]} />
          </div>
      </ContentSection>

      <ContentSection id="reviews" title="Reviews that can't be gamed" titleVi="Đánh giá không thể gian lận">
          <p className="text-base leading-relaxed text-body"><Tr text="Only verified buyers — people who completed a purchase through eno chat that the seller recorded or confirmed — count toward the score, and each buyer counts once per 90 days. Reviews of a confirmed rental, lesson or service, and “Chatted with this seller” reviews from buyers who only talked with the seller, show on the storefront but never count toward it." />{' '}<Tr text="Ratings are statistically smoothed toward the platform average, so two perfect ratings can never beat two hundred near-perfect ones. Reply speed is judged the same way: a proven rate over many conversations beats a lucky streak of three." /></p>
          <p className="text-base leading-relaxed text-body"><Tr text="Who says it matters too: reviews and reports from established, verified accounts carry full weight, while a day-old account carries very little — so burner accounts can neither inflate a friend nor sink a rival." /></p>
      </ContentSection>

      <ContentSection id="penalties" title="What costs you trust" titleVi="Điều gì làm giảm uy tín">
          <p className="text-base leading-relaxed text-body"><Tr text="Only reports confirmed by our moderators count, weighted by severity and by the reporter's credibility. Minor issues fade in about 3 months of clean trading; misrepresentation takes about a year." /></p>
          <div className="mt-1">
            <Points rows={[
              ['Confirmed scam or counterfeit', -45, 'Does NOT fade with time — see below'],
              ['Confirmed misrepresentation', -18, 'Wrong info, bait pricing, misleading photos — fades over ~1 year of clean trading'],
              ['Filing a false report', -10, 'Applied to the reporter — and every strike also halves the weight of their future reports'],
              ['Confirmed minor issue (spam/duplicate)', -5, 'Fades in ~3 months'],
            ]} />
          </div>
          {/* ⚠️ MIRRORS scamStage / TRUST.SCAM_RELEASE_MIN_DAYS (trust-math.ts) and the released-charge
              cap ENFORCEMENT.SCAM_RELEASED.MAX_ACTIVE_LISTINGS (released-charge-gate.ts), guarded by
              src/lib/scam-hold-copy.test.ts. The old sentence promised the penalty would start fading
              after five new sales — sales the seller marked sold themselves. That exit was removed on
              2026-09-23; only a person ends a scam hold now, and a release does not thaw the penalty. */}
          <p className="text-base leading-relaxed text-body"><Tr text="A confirmed scam is different: waiting does nothing, and neither does marking items as sold. The seller's listings stay hidden until our team releases them — no sooner than 14 days after the report was confirmed, and only for a seller who has verified their identity and sent us a written plan. Time alone never launders fraud." />{' '}<Tr text="A release does not clear the record: the full penalty stays on the score, and while the confirmed report stands the seller can post again but keep at most 10 active listings." /></p>
      </ContentSection>

      <ContentSection id="fair" title="Fair by design" titleVi="Công bằng ngay từ thiết kế">
          <p className="text-base leading-relaxed text-body">
            <Tr text="One hostile buyer can never sink a seller alone: reports only pull a tier down when they come from at least two different people AND exceed 2% of the seller's deals — or when a scam is confirmed. Penalties scale with your volume in practice, judgments are windowed so an old mistake doesn't mark you forever, and nothing heals by waiting: scores rise only through verification, real deals, real reviews, and fast replies. Daily gains are capped — only a newly verified phone or identity counts in full at once — so trust can only be built the slow, honest way — and higher trust ranks higher in search and the feed, so being reliable directly earns more views, chats, and sales." />
          </p>
      </ContentSection>
    </ContentPage>
  )
}
