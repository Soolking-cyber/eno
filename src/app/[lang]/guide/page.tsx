import { SITE_NAME } from '@/lib/edition'
import type { Metadata } from 'next'
import { POSTING_IS_FREE, withShare } from '@/lib/site-identity'
import Link from 'next/link'
import { Tr } from '@/context/language-context'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Button } from '@/components/ui/button'
import { Search, Tag, Plus, BadgeCheck, Bell, Heart, Globe, ChevronRight, ShieldCheck } from "@/components/ui/icons"
import { LocalizedLink } from '@/components/marketplace/localized-link'

export const metadata: Metadata = withShare({
  // The site named once (Seobility crawl 3: "How eno.vn works — Guide | eno.vn" is "title word repeats").
  // No word twice (Seobility crawl 7: "step by step"), and every word on the page (crawl 9: "start to finish" was not):
  // the H1's "How … works" and the page's own "For buyers" / "For sellers". The site named once, at the end.
  title: `How it works for buyers and sellers | ${SITE_NAME}`,
  description: 'A quick guide to eno.vn: how to buy, sell, build trust, message, make offers and trade safely on Vietnam’s marketplace for the international community.',
  alternates: { canonical: '/guide' },
})

// Ordered steps carry their sequence in a tint number chip — the same treatment as
// /safety's "If something goes wrong" list and /about's trust steps, so the whole
// content family speaks one visual language for "do this, then this".
// ⛔ NO "EVERY SELLER WHO POSTS HERE HAS A PUBLIC TRUST SCORE" (owner 2026-10-04): an official partner
// shows its partner badge instead. Where these bodies spoke of it they now carry the owner's approved
// report sentence, verbatim (category-copy.ts REPORT_SENTENCE). "Falls when a report against them is
// confirmed": the Conduct term is a sum over ADMIN-CONFIRMED reports (src/lib/trust-math.ts) — an
// unconfirmed report moves nothing, which "falls when buyers report problems" got wrong.
const BUYER_STEPS: { title: string; body: string }[] = [
  { title: 'Search & filter', body: 'Browse by category, area and price; a linked listing names the site it comes from. Members can report any listing that breaks the rules.' },
  { title: 'Message or make an offer', body: 'Tap Message to chat in-app, or Make an offer to send a price. The seller can accept or counter.' },
  { title: 'Meet & inspect', body: 'Agree a public meeting spot, check the item in person, and only pay once you’re happy.' },
]

// `bodyVi`: an AUTHORED Vietnamese body, rendered through <Bilingual>; without one the body goes to <Tr>.
const SELLER_STEPS: { title: string; body: string; bodyVi?: string }[] = [
  { title: 'Post your listing', body: 'Pick a category, add details, price and photos. The VND price field has quick chips so big numbers are fast to type.' },
  // ⚠️ "RIGHT AWAY" CARRIES ITS TWO EXCEPTIONS (2026-11-06 audit) — the same two /about's trust steps name.
  {
    title: 'Build trust',
    body: 'Your listing goes live as soon as it passes the checks — unless your account is Restricted or the category needs a licence check first. Build a public trust score with good service to earn a Trusted badge.',
    bodyVi: 'Tin của bạn được hiển thị ngay khi vượt qua bước kiểm tra — trừ khi tài khoản của bạn đang bị hạn chế hoặc danh mục cần kiểm tra giấy phép trước. Hãy phục vụ tốt để xây dựng điểm uy tín công khai và nhận huy hiệu Đáng tin cậy.',
  },
  { title: 'Reply & sell', body: 'Buyers message you in-app; you get a notification for every reply and offer. Share your number in chat when ready.' },
]

// `Icon` is any glyph from the shared icon set. `strokeWidth` is threaded even though the grid
// does not pass one today: if the grid ever starts re-tiering its stroke, a glyph that cannot take
// the prop must fail tsc rather than silently render at a different weight than its neighbours.
// Same shape as safety/page's.
type FeatureGlyph = (props: { className?: string; strokeWidth?: number }) => React.ReactNode
// ⚠️ THIS WRAPPER IS NOW A PASS-THROUGH AND COULD GO. It existed to render <EnoSeal variant="line">
// — the hand-drawn eno seal, forced to its line weight so its brand-100 chief was not the single
// filled thing in a six-bullet grid. The seal was replaced app-wide with Solar's shield-check
// (owner, 2026-08-13: "use solar"), which has no chief and no variants, so there is nothing left to
// adapt. It stays only because FeatureGlyph is the type the grid accepts alongside a plain icon;
// inline `ShieldCheck` directly if that union is ever simplified.
const SealGlyph: FeatureGlyph = ({ className, strokeWidth }) => (
  <ShieldCheck className={className} strokeWidth={strokeWidth} />
)
const FEATURES: { Icon: typeof Search | FeatureGlyph; id?: string; title: string; body: string; bodyVi?: string }[] = [
  // ⛔ NOT "PHONE VERIFIED, AT LEAST ONE REAL PHOTO" (2026-10-01): no phone check runs on a post, and the
  // photo minimum is three for most categories (one for services) — assertPublishable / minPhotosFor in
  // src/lib/publish-guard.ts. Trust scores belong to sellers who post here, not to linked listings.
  // ⚠️ "INSTANTLY" CARRIES ITS TWO EXCEPTIONS (2026-11-06 audit) — a Restricted account, a licence-check aisle — as /about's do.
  // 2026-11-06 audit (second pass): WITHOUT THE CHECKS' INVENTORY. The parenthesis (banned items, contact details, three photos
  // for most aisles, one for services) made this the one 11-line paragraph in a list of two-liners, and its photo rule was
  // not even whole (some aisles need none — minPhotosFor). /about's "Automated checks" step lists the checks and the post
  // wizard states each aisle's photo rule where it applies. The owner's report sentence is untouched.
  {
    Icon: BadgeCheck,
    id: 'verification',
    title: 'Trust & reputation',
    body: 'Listings posted here go live as soon as they pass automated checks, unless the seller’s account is Restricted or the category needs a licence check first. Members can report any listing that breaks the rules. A seller’s trust score rises with good service and falls when a report against them is confirmed — the blue Trusted and gold Exceptional badges are earned, not given. A score is a signal, not a guarantee; always inspect before you pay.',
    bodyVi: 'Tin đăng trực tiếp tại đây được hiển thị ngay khi vượt qua bước kiểm tra tự động, trừ khi tài khoản người bán đang bị hạn chế hoặc danh mục cần kiểm tra giấy phép trước. Thành viên có thể báo cáo bất kỳ tin vi phạm nào. Điểm uy tín của người bán tăng khi phục vụ tốt và giảm khi một báo cáo về họ được xác nhận — huy hiệu Đáng tin cậy màu xanh và Xuất sắc màu vàng do người bán tự tích lũy, không ai được cấp sẵn. Điểm uy tín chỉ là tín hiệu tham khảo, không phải sự bảo đảm; hãy luôn kiểm tra hàng trước khi trả tiền.',
  },
  { Icon: Tag, title: 'Messaging & offers', body: 'All contact happens in-app: tap Message to chat, or Make an offer to send a price the seller can accept or counter. Phone/Zalo is exchanged inside the chat, never published on the listing — which keeps spam out.' },
  { Icon: Bell, title: 'Notifications', body: 'The bell at the top-right alerts you to new messages and offers in real time, on desktop and mobile. Each notification links straight to the conversation.' },
  { Icon: Heart, title: 'Saving listings', body: 'Tap the heart on any card or listing to save it. Your saved items live in the Saved tab — handy for comparing places or items before you decide.' },
  { Icon: Globe, title: 'Languages', body: 'The site works in 23 languages. Listings posted since 2 December 2026 are machine-translated into all of them, older ones into 11. We default to your device language; change it anytime in Account → Language.',
    bodyVi: 'Trang có 23 ngôn ngữ. Tin đăng từ ngày 2/12/2026 được dịch máy sang tất cả, tin cũ hơn sang 11 ngôn ngữ. Trang mặc định theo ngôn ngữ của thiết bị; bạn đổi được bất cứ lúc nào ở Tài khoản → Ngôn ngữ.' },
  // The shield-check: this bullet is eno telling a visitor how eno keeps them safe.
  { Icon: SealGlyph, title: 'Safe trading', body: 'Meet in public, inspect before paying, and never send a deposit through a link — eno.vn never asks for one. Report anything suspicious with the Report button.' },
]

export default function GuidePage() {
  return (
    <ContentPage
      // 20 characters and more (Seobility crawl 3: "How eno.vn works", 16, "H1 too short").
      title="How eno.vn works, step by step"
      // `titleVi` / `labelVi`: AUTHORED Vietnamese (L-CONTENT-VI, 2026-11-06 audit) — string props the ui-strings harvester
      // never sees, so the Vietnamese server HTML carried every heading here in English (content-page-vi-contract.test.ts).
      titleVi="eno.vn hoạt động thế nào, từng bước"
      // ⛔ NOT "eno.vn is the trusted marketplace for Vietnam’s international community." (owner, 2026-10-04):
      // the site's own description, as the home page's Vietnamese says it (HOME_DESCRIPTION_VI).
      // Two literal <Tr>s, not one <Tr text={cond ? a : b}>: gen-ui-strings extracts literals only, and a string
      // missing from UI_STRINGS is machine-translated per page view for the nine MT languages.
      intro={POSTING_IS_FREE
        ? <Tr text="eno.vn is a free classifieds marketplace for expats and locals in Vietnam. Here’s everything you need in 2 minutes." />
        : <Tr text="eno.vn is a classifieds marketplace for expats and locals in Vietnam. Here’s everything you need in 2 minutes." />}
      sections={[
        { id: 'buyers', label: 'For buyers', labelVi: 'Dành cho người mua' },
        { id: 'sellers', label: 'For sellers', labelVi: 'Dành cho người bán' },
        { id: 'features', label: 'Features', labelVi: 'Tính năng' },
      ]}
    >
      <ContentSection id="buyers" title="For buyers" titleVi="Dành cho người mua" wide>
          <div className="mt-1 grid grid-cols-1 gap-x-8 gap-y-6 sm:grid-cols-3">
            {BUYER_STEPS.map(({ title, body }, i) => (
              <div key={title} className="flex gap-4">
                <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-tint text-sm font-bold text-accent-foreground tabular-nums">{i + 1}</span>
                <div className="min-w-0">
                  {/* text-base: one step heading size across the family — /about's steps and this page's features (2026-11-06 audit). */}
                  <h3 className="text-base font-bold text-foreground"><Tr text={title} /></h3>
                  <p className="mt-1 text-sm leading-relaxed text-body"><Tr text={body} /></p>
                </div>
              </div>
            ))}
          </div>
      </ContentSection>

      <ContentSection id="sellers" title="For sellers" titleVi="Dành cho người bán" wide>
          <div className="mt-1 grid grid-cols-1 gap-x-8 gap-y-6 sm:grid-cols-3">
            {SELLER_STEPS.map(({ title, body, bodyVi }, i) => (
              <div key={title} className="flex gap-4">
                <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-tint text-sm font-bold text-accent-foreground tabular-nums">{i + 1}</span>
                <div className="min-w-0">
                  <h3 className="text-base font-bold text-foreground"><Tr text={title} /></h3>
                  <p className="mt-1 text-sm leading-relaxed text-body">{bodyVi ? <Bilingual en={body} vi={bodyVi} /> : <Tr text={body} />}</p>
                </div>
              </div>
            ))}
          </div>
      </ContentSection>

      <ContentSection id="features" title="Features & how they work" titleVi="Tính năng và cách hoạt động" wide>
          <div className="mt-1 grid grid-cols-1 gap-x-8 gap-y-6 lg:grid-cols-2">
            {FEATURES.map(({ Icon, id, title, body, bodyVi }) => (
              <div key={title} id={id} className="scroll-mt-24 flex gap-3.5">
                <span className="mt-0.5 shrink-0 text-accent-foreground"><Icon className="h-5 w-5" /></span>
                <div className="min-w-0">
                  <h3 className="text-base font-bold text-foreground"><Tr text={title} /></h3>
                  <p className="mt-1 text-sm leading-relaxed text-body">{bodyVi ? <Bilingual en={body} vi={bodyVi} /> : <Tr text={body} />}</p>
                </div>
              </div>
            ))}
          </div>
      </ContentSection>

      <ContentSection>
        <div className="flex flex-wrap gap-2.5">
          <Button asChild variant="cta" size="none">
            <Link href="/post" className="px-5 py-2.5">
              <Plus className="h-4 w-4" /> <Tr text="Post a listing" />
            </Link>
          </Button>
          {/* font-semibold on the BUTTON (see CLAUDE.md): on the asChild child it would be
              settled by stylesheet order rather than intent. gap-2 is the base already. */}
          <Button asChild variant="ghost" size="none" className="font-semibold">
            <LocalizedLink href="/" className="flex cursor-pointer items-center px-5 py-2.5 text-sm text-foreground transition-colors hover:bg-muted hover:text-accent-foreground">
              <Search className="h-4 w-4" /> <Tr text="Browse listings" />
            </LocalizedLink>
          </Button>
        </div>
        <p className="mt-6 text-sm text-body">
          <Tr text="Looking for something specific?" />{' '}
          <Link href="/help" className="inline-flex items-center gap-0.5 font-semibold text-accent-foreground hover:underline">
            <Tr text="Visit the Help center" /> <ChevronRight className="h-3.5 w-3.5" />
          </Link>
        </p>
      </ContentSection>
    </ContentPage>
  )
}
