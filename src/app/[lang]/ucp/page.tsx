import type { Metadata } from 'next'
import '@/components/ucp/ucp.css'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { folderText } from '@/lib/i18n/folder-copy'
import { LIVE_FOLDERS, folderIndexed, hreflangOf, languageOfSegment, type RenderLang } from '@/lib/lang-pinned'
import { folderIndexing } from '@/lib/lang-alternates'
import { loadUcpCounts } from '@/lib/ucp-counts'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { apexOrigin } from '@/lib/teachers/host'
import { ucpUrl } from '@/lib/ucp-host'
import { organizationId, pageShare } from '@/lib/site-identity'
import { COMPANY } from '@/lib/site-legal'
import { ArrowRight, Check, Code, Languages, MessageCircle, Mic, Plus, ScanLine, Store } from '@/components/ui/icons'
import { CountUp, InView, MotionToggle, Typed } from '@/components/ucp/motion'
import { AddShop } from '@/components/ucp/add-shop'
import { IntakeForm } from '@/components/ucp/intake-form'
import { FooterGlobe } from '@/components/ucp/footer-globe'
import { HeroScene } from '@/components/ucp/hero-scene'
import { PressWord } from '@/components/ucp/press-word'
import { Plaza } from '@/components/ucp/plaza'
import { ShopDemo } from '@/components/ucp/shop-demo'
import { Marquee } from '@/components/ucp/marquee'
import { AskCarousel } from '@/components/ucp/ask-carousel'
import { UcpLangPicker } from '@/components/ucp/lang-picker'
import { UcpMenu } from '@/components/ucp/ucp-menu'
import { Accordion, AccordionItem, AccordionPanel, AccordionTrigger } from '@/components/ui/accordion'
import { AI_MARKS, type AiMarkKey } from '@/components/ucp/ai-marks'
import { Render } from '@/components/ucp/renders'

/**
 * ucp.eno.vn — "eno for business". Owner, 2026-12-09: "become the agentic commerce discovery layer for local SMEs"; then, on the
 * second round, "copy 1v1 the siml page 100% similar layout length placements adapt to our case … colors instead of green our
 * blue … too many colors … no clear call to action … 1st page loudest text … the feature with button click says Agentic Commerce
 * for Vietnamese SME". So this page took siml.sh's structure (hero with a pressed key word → a plaza → six product cards → the
 * shop demo → the logo row → what people ask → pricing → mission → footer), in eno blue, with Blender pictures of Vietnamese
 * things (scripts/ucp/blender/). Served only on ucp.<base> (src/lib/ucp-host.ts; eno.vn/ucp 308s there).
 *
 * Owner, 2026-12-10, after an outside review scored it 7/10 for shop owners: the page is for SHOP OWNERS only. The headline
 * says their outcome ("Customers ask AI. Your shop shows up."); three steps and a questions block replace the two doors; the
 * developer section (connect terminal, API tabs, scores, "Live today") left the page: developers go to eno.vn/developers, which
 * one card and the footer link to; outside the logo row only ChatGPT and Claude are named; the page is always light (src/context/theme-context.tsx).
 *
 * ⛔ ONLY TRUE CLAIMS (plan review, 2026-12-09):
 * - Never a rank (Advertising Law art. 8: no "nhất / số một / #1").
 * - The headline is the owner's slogan; every line under it says HOW customers find a shop (eno's ChatGPT app or Claude
 *   connector: plain ChatGPT or Claude without eno shows no listings), and "can", never "whenever" (gate review, 12-10).
 * - The logo row names eno's ChatGPT app, the Claude connector, and clients whose own docs say they take any remote MCP server
 *   (eno's is one); only ChatGPT and Claude are tested end to end with eno's sign-in. Product
 *   names and marks are their owners'; the footnote says eno is not affiliated with or endorsed by them. OpenAI's mark is not
 *   used (src/components/ucp/ai-marks.ts).
 * - No checkout exists (buyers pay the seller directly): payments and delivery are "Coming soon", methods only, no company
 *   named (no NAPAS, no VietQR brand: "QR bank transfer").
 * - Pricing is the PLANNED fee: 1% of each order paid through eno once payments (with licensed payment partners) launch, set
 *   in eno's Regulations with notice. ⚠️ The Regulations (Quy chế) do not state it yet: that is the owner's / counsel's step
 *   before any fee is charged.
 * - Chats, inboxes and results drawn on the page are labelled "Illustration" on their face.
 * - The Vietnamese flag in the shophouse render stays upright and whole.
 *
 * Copy: `tr(en, vi)` below is a local helper (English and Vietnamese written here; the 21 language folders read the
 * Translation rows scripts/gen-ui-strings.mjs harvests from these literal calls and scripts/warm-ui-haiku.ts fills).
 */
export const revalidate = 3600

type Params = { params: Promise<{ lang: string }> }
const APP_URL = process.env.NEXT_PUBLIC_APP_URL

const copyIn = (code: string) => (en: string, vi: string) => (code === 'vi' ? vi : folderText(en, code))
/** `{key}` in a translated template, filled; a machine translation that dropped the token still shows the value (appended). */
const fill = (t: string, key: string, value: string) => (t.includes(`{${key}}`) ? t.replace(`{${key}}`, value) : `${t} ${value}`)

function alternates(code: string): NonNullable<Metadata['alternates']> {
  const languages: Record<string, string> = { en: ucpUrl('en', APP_URL), 'vi-VN': ucpUrl('vi', APP_URL) }
  // Only the folders Google may index (lang-pinned.ts INDEXED_FOLDERS): the page in any other folder is `noindex` (folderIndexing).
  for (const l of LIVE_FOLDERS) if (folderIndexed(l)) languages[hreflangOf(l)] = ucpUrl(l, APP_URL)
  languages['x-default'] = ucpUrl('en', APP_URL)
  return { canonical: ucpUrl(code, APP_URL), languages }
}

export async function generateMetadata({ params }: Params): Promise<Metadata> {
  const { lang: seg } = await params
  const code = languageOfSegment(seg as RenderLang)
  await primeFolderCopy(seg)
  const tr = copyIn(code)
  const title = tr('eno for business: customers ask AI, your shop shows up', 'eno cho doanh nghiệp: khách hỏi AI, shop bạn có mặt')
  const description = tr(
    'Send your shop’s link: eno lists your products on eno.vn for free, in 23 languages, so customers who use eno in ChatGPT or Claude can find them and message you.',
    'Gửi link shop: eno đăng sản phẩm của bạn lên eno.vn miễn phí, bằng 23 thứ tiếng, để khách dùng eno trên ChatGPT hay Claude thấy hàng của bạn và nhắn tin cho bạn.',
  )
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(seg, { title: { absolute: title }, description, alternates: alternates(code), ...pageShare({ title, description, url: ucpUrl(code, APP_URL) }) })
}

export default async function UcpPage({ params }: Params) {
  const { lang: seg } = await params
  const code = languageOfSegment(seg as RenderLang)
  await primeFolderCopy(seg)
  const tr = copyIn(code)
  const apex = apexOrigin(APP_URL) || ''
  const counts = await loadUcpCounts()
  const money = moneyLocale(code)
  const vnd = (n: number) => formatMoneyFull(n, '₫', money)
  const privacyHref = `${apex}/privacy`
  const illustration = tr('Illustration', 'Minh hoạ')

  const jsonLd = [
    {
      '@context': 'https://schema.org',
      '@type': 'WebPage',
      '@id': `${ucpUrl(code, APP_URL)}#page`,
      url: ucpUrl(code, APP_URL),
      name: tr('eno for business', 'eno cho doanh nghiệp'),
      inLanguage: hreflangOf(code),
      publisher: { '@id': organizationId(apex || 'https://eno.vn') },
    },
    {
      '@context': 'https://schema.org',
      '@type': 'Service',
      name: tr('Product import and AI discovery for businesses in Vietnam', 'Nhập sản phẩm và hiển thị với AI cho doanh nghiệp tại Việt Nam'),
      serviceType: 'Online marketplace listing',
      areaServed: { '@type': 'Country', name: 'Vietnam' },
      provider: { '@id': organizationId(apex || 'https://eno.vn') },
      offers: { '@type': 'Offer', price: 0, priceCurrency: 'VND' },
    },
  ]

  // Shop owners only (review 12-10): developers have eno.vn/developers, linked from one card near the end and the footer.
  const nav: [string, string][] = [['#steps', tr('How it works', 'Cách hoạt động')], ['#products', tr('Features', 'Tính năng')], ['#pricing', tr('Pricing', 'Chi phí')], ['#faq', tr('Questions', 'Câu hỏi')]]
  const signIn: [string, string] = [`${apex}/dashboard`, tr('Sign in', 'Đăng nhập')]
  const call = PHONE ? <a href={`tel:${PHONE.tel}`} className="ucp-btn ucp-btn-light inline-flex items-center justify-center">{fill(tr('Call {phone}', 'Gọi {phone}'), 'phone', PHONE.shown)}</a> : null
  // Owner 12-10 (from the review): the shop owner's outcome, in their words; the pressed key is "AI" in every language.
  const [pressBefore, pressAfter = ''] = splitPress(tr('Customers ask {press}. Your shop shows up.', 'Khách hỏi {press}, shop bạn có mặt.'))
  const [pressMark, pressRest] = splitMark(pressAfter)

  return (
    <div className="ucp-page flex min-h-page flex-col bg-background text-ink">
      <svg width="0" height="0" className="absolute" aria-hidden focusable="false">
        <defs><linearGradient id="ucp-gemini" x2="100%" y2="100%"><stop stopColor="#4285f4" /><stop offset="1" stopColor="#8e75b2" /></linearGradient></defs>
      </svg>
      {jsonLd.map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}

      <header className="ucp-header sticky top-0 z-40">
        <div className="ucp-wrap ucp-nav-inner">
          <a href={apex || '/'} className="inline-flex min-h-11 w-fit items-center" aria-label={tr('eno.vn home', 'Trang chủ eno.vn')}>
            <span className="text-t-h2 font-bold text-brand">{SITE}</span>
          </a>
          <nav className="hidden items-center justify-center gap-1 lg:flex" aria-label={tr('Sections', 'Các phần')}>
            {nav.map(([href, label]) => <a key={href} href={href} className="rounded-full px-3.5 py-2 text-base text-ink hover:bg-tint">{label}</a>)}
          </nav>
          <div className="ucp-nav-actions flex items-center justify-end gap-2">
            <UcpLangPicker />
            <a href={signIn[0]} className="hidden px-2 text-base whitespace-nowrap text-ink hover:underline lg:inline">{signIn[1]}</a>
            <AddShop privacyHref={privacyHref} size="sm" />
            <UcpMenu links={[...nav, signIn]} label={tr('Menu', 'Menu')} />
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1} className="relative z-10 flex-1">
        {/* ── Hero: the loudest thing on the page ─────────────────────────── */}
        <section className="ucp-hero">
          <div className="ucp-hero-content ucp-wrap">
            <h1 className="h-display ucp-h1 max-w-6xl text-ink">
              {pressBefore}<PressWord>{PRESS_WORD}</PressWord>{pressMark}{pressRest && <span className={code === 'en' || code === 'vi' ? 'block' : undefined}>{pressRest}</span>}
            </h1>
            <p className="ucp-sub mt-5 max-w-2xl text-body">
              {tr('eno lists your products for free. When customers use eno in ChatGPT or Claude, they can find your products and message you.', 'eno đăng sản phẩm giúp bạn miễn phí. Khi khách dùng eno trên ChatGPT hay Claude, họ có thể thấy hàng của bạn và nhắn tin cho bạn.')}
            </p>
            {/* ora.ai's way (owner 12-09): one field, website then email or phone, and the live count under it. */}
            <div className="mt-6 w-full max-w-xl">
              <IntakeForm privacyHref={privacyHref} id="start" />
            </div>
            {counts ? (
              <p className="ucp-stat">
                <span><strong>{formatInteger(counts.partners, money)}</strong> {tr('partner shops', 'cửa hàng đối tác')}</span>
                <span><strong>{formatInteger(counts.imported, money)}</strong> {tr('products on eno', 'sản phẩm đã lên eno')}</span>
              </p>
            ) : null}
          </div>
          <HeroScene />
          <div className="ucp-hero-motion"><MotionToggle /></div>
        </section>

        {/* ── Three steps (review 12-10: "add a 3-step section"). Each line is what happens today: the intake form (link, then an
            email or Zalo number), the team's free import with the owner's check before anything goes live, and buyers' messages
            in the eno inbox. ─────────────────────────────────────────────────── */}
        <section className="ucp-sec" id="steps">
          <div className="ucp-wrap">
            <div className="ucp-steps">
              <h2 className="ucp-h2">{tr('List once. Customers can find you when they ask AI.', 'Đăng một lần, khách có thể tìm thấy bạn khi hỏi AI.')}</h2>
              <ol className="ucp-step-list">
                {([
                  [tr('Send your shop’s link', 'Gửi link shop'), tr('Your website, Facebook page or Shopee shop, then an email or Zalo number so we can reach you.', 'Link website, Facebook hoặc Shopee của shop, kèm email hoặc số Zalo để eno liên hệ.')],
                  [tr('eno lists your products', 'eno đăng sản phẩm giúp bạn'), tr('Our team imports them for free. You check them and change anything before they go live.', 'Đội eno nhập sản phẩm miễn phí. Bạn xem lại và sửa trước khi tin được đăng.')],
                  [tr('Customers message you', 'Khách nhắn tin cho bạn'), tr('When someone looks for what you sell through eno in ChatGPT or Claude, they find your listing and message you on eno. You sell as you always do.', 'Khi có người dùng eno trên ChatGPT hay Claude để tìm món bạn bán, họ thấy tin của bạn và nhắn cho bạn trên eno. Bạn bán như bình thường.')],
                ] as const).map(([title, body], i) => (
                  <li key={title} className="ucp-step">
                    <span className="ucp-step-n" aria-hidden>{formatInteger(i + 1, money)}</span>
                    <div>
                      <h3 className="ucp-h4 text-ink">{title}</h3>
                      <p className="mt-3 max-w-sm text-base text-body">{body}</p>
                    </div>
                  </li>
                ))}
              </ol>
              <div className="ucp-steps-action"><AddShop privacyHref={privacyHref} /></div>
            </div>
          </div>
        </section>

        {/* ── How it works: the plaza ─────────────────────────────────────── */}
        <section className="ucp-sec" id="how">
          <div className="ucp-wrap">
            <div className="ucp-rule grid items-center border-y lg:grid-cols-[0.82fr_1.18fr]">
              <div className="ucp-inset py-9 lg:py-16">
                <h2 className="ucp-h2 max-w-lg text-ink">{tr('Customers ask one question. AI takes them to the right shop.', 'Khách hỏi một câu, AI đưa họ đến đúng shop.')}</h2>
                <p className="ucp-lead mt-6 max-w-lg text-body">{tr('Someone asks their AI for something in Vietnam. eno finds the listings that fit, in their language, and the buyer messages the seller to buy. Payment in the chat comes next.', 'Ai đó hỏi AI của họ về một món ở Việt Nam. eno tìm các tin phù hợp, bằng ngôn ngữ của họ, và người mua nhắn người bán để mua. Thanh toán ngay trong khung chat sẽ có sau.')}</p>
                <div className="mt-8"><AddShop privacyHref={privacyHref} /></div>
              </div>
              <div className="ucp-rule border-t lg:border-t-0 lg:border-l"><Plaza /></div>
            </div>
          </div>
        </section>

        {/* ── For businesses: run the shop from the AI app (owner 12-09: "this page is for businesses so promote how they can
            manage their shops through these places"). Every line maps to a selling tool on eno's MCP server (tools.ts,
            messaging-tools.ts), all behind the shop's own eno sign-in; the chat is drawn and says so. The receipts say what was
            done in plain words, not the tool's name (review 12-10: shop owners, not developers). ──────── */}
        <section className="ucp-sec" id="manage">
          <div className="ucp-wrap">
            <div className="ucp-rule grid border-y lg:grid-cols-2">
              <div className="ucp-inset flex flex-col justify-center py-9 lg:py-16">
                <h2 className="ucp-h2 max-w-xl text-ink">{tr('Run your shop just by messaging ChatGPT or Claude.', 'Quản lý shop chỉ bằng cách nhắn cho ChatGPT hoặc Claude.')}</h2>
                <p className="ucp-lead mt-6 max-w-xl text-body">{tr('Connect eno to the AI app you already use and sign in with your eno account. Then ask in plain words, in Vietnamese or English.', 'Kết nối eno với ứng dụng AI bạn đang dùng và đăng nhập bằng tài khoản eno. Rồi chỉ cần nói bằng lời thường, tiếng Việt hay tiếng Anh.')}</p>
                <ul className="mt-8 grid max-w-xl gap-x-6 gap-y-3 sm:grid-cols-2">
                  {[
                    tr('Add a product', 'Thêm sản phẩm'),
                    tr('Change a price or photos', 'Đổi giá hoặc ảnh'),
                    tr('Mark it sold or hide it', 'Đánh dấu đã bán hoặc ẩn tin'),
                    tr('Read and answer buyers', 'Đọc và trả lời người mua'),
                    tr('Decline or counter an offer', 'Từ chối hoặc trả giá lại'),
                    tr('See views and leads', 'Xem lượt xem và khách quan tâm'),
                    tr('Edit your shop page', 'Sửa trang cửa hàng'),
                    tr('Sync your whole catalogue', 'Đồng bộ cả danh mục sản phẩm'),
                  ].map((t) => (
                    <li key={t} className="flex items-start gap-2.5 text-base text-ink"><Check className="mt-1 size-4 shrink-0 text-brand" aria-hidden />{t}</li>
                  ))}
                </ul>
                <div className="mt-10 flex flex-wrap gap-3">
                  <AddShop privacyHref={privacyHref} />
                  <a href={`${apex}/developers#mcp`} className="ucp-btn ucp-btn-light inline-flex items-center justify-center">{tr('How to connect', 'Cách kết nối')}</a>
                </div>
              </div>
              <div className="ucp-workbench ucp-rule flex flex-col justify-center border-t px-4 py-8 sm:px-8 lg:border-t-0 lg:border-l lg:py-14">
                <div className="ucp-work-chat mx-auto w-full max-w-lg overflow-hidden border bg-card">
                  <p className="ucp-rule flex items-center gap-2 border-b px-5 py-3.5 text-sm font-bold text-ink"><MessageCircle className="size-4 text-brand" aria-hidden />{tr('Your AI app', 'Ứng dụng AI của bạn')}<span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta font-normal text-body">{illustration}</span></p>
                  <div className="space-y-5 p-4 text-sm sm:p-5">
                    {[
                      [fill(tr('Change the Robusta 60 kg bag to {price}.', 'Đổi giá bao Robusta 60 kg thành {price}.'), 'price', vnd(5200000)), tr('Price updated on eno', 'Đã đổi giá trên eno'), fill(tr('Done. The Robusta 60 kg bag now shows {price} on eno.', 'Xong. Bao Robusta 60 kg giờ hiện giá {price} trên eno.'), 'price', vnd(5200000))],
                      [tr('Any new messages?', 'Có tin nhắn mới không?'), tr('Read your eno inbox', 'Đã xem hộp thư eno'), tr('One unread: a café in District 3 asks if you deliver to Thủ Đức.', 'Một tin chưa đọc: một quán cà phê ở Quận 3 hỏi bạn có giao tới Thủ Đức không.')],
                      [tr('Reply: yes, tomorrow morning.', 'Trả lời: có, sáng mai giao.'), tr('Reply sent from eno', 'Đã gửi từ eno'), tr('Sent.', 'Đã gửi.')],
                    ].map(([ask, tool, answer]) => (
                      <InView key={tool} className="space-y-2">
                        <p className="ucp-seq ml-auto w-fit max-w-[85%] rounded-2xl rounded-br-md bg-brand px-4 py-2.5 text-primary-foreground">{ask}</p>
                        <p className="ucp-seq ucp-tool-receipt"><Check className="size-3.5" aria-hidden />{tool}</p>
                        <p className="ucp-seq ucp-tool-answer w-fit max-w-[85%] rounded-2xl rounded-bl-md border border-border bg-card px-4 py-2.5 text-ink">{answer}</p>
                      </InView>
                    ))}
                  </div>
                </div>
                <p className="mt-8 text-sm text-muted-foreground">{tr('Works in', 'Dùng được trong')}</p>
                <ul className="mt-3 flex flex-wrap gap-2">
                  {MANAGE_IN.map((k) => (
                    <li key={k} className="inline-flex items-center gap-2 rounded-full border border-border bg-card py-1.5 pr-3.5 pl-2.5 text-sm text-ink">
                      <Mark k={k} />
                      {AI_MARKS[k].name}
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          </div>
        </section>

        {/* ── Everything a sale needs ─────────────────────────────────────── */}
        <section className="ucp-sec" id="products">
          <div className="ucp-wrap ucp-inset">
            <h2 className="ucp-h2 max-w-4xl lg:max-w-none">{tr('Everything it takes to close the sale.', 'Đủ mọi thứ để chốt đơn.')}</h2>
            <div className="ucp-feature-grid">
              {/* Each card is a small, true-to-life piece of the product, labelled Illustration, that plays once as it scrolls in
                  (motion.tsx InView); the few loops — caret, flowing dashes, the courier — stop with the page's motion switch. */}
              <Feature tag={illustration} title={tr('Search', 'Tìm kiếm')} body={tr('Customers ask in plain words, in any of 23 languages. eno returns the listings that fit, priced in đồng.', 'Khách hỏi bằng lời thường, bằng 1 trong 23 thứ tiếng. eno trả về đúng tin, giá tính bằng đồng.')}>
                <div className="w-full max-w-80">
                  <div className="rounded-2xl border border-border bg-card p-3 shadow-sm">
                    <p className="min-h-10 text-sm text-ink"><Typed text={tr('A scooter in Da Nang, under 4 million a month', 'Xe máy ở Đà Nẵng, dưới 4 triệu một tháng')} /></p>
                    <div className="mt-2 flex items-center gap-2">
                      <span className="flex size-7 items-center justify-center rounded-full border border-border text-muted-foreground"><Plus className="size-3.5" /></span>
                      <span className="flex items-center gap-1.5 rounded-full border border-border px-2.5 py-0.5 text-t-meta font-bold text-brand"><span className="size-2 rounded-full bg-brand" />{WORDMARK}</span>
                      <Mic className="ml-auto size-4 text-muted-foreground" />
                      <span className="ucp-send flex size-7 items-center justify-center rounded-full bg-brand text-primary-foreground"><ArrowRight className="size-3.5 -rotate-90" /></span>
                    </div>
                  </div>
                  <div className="mt-2 overflow-hidden rounded-2xl border border-border bg-card shadow-sm">
                    {RESULTS.map(([name, price], i) => (
                      <div key={name} className={`ucp-seq flex items-center gap-3 px-3 py-2.5 ${i ? 'border-t border-border' : ''}`} style={{ '--d': `${1.5 + i * 0.18}s` } as React.CSSProperties}>
                        <Thumb src={RESULT_THUMBS[i]} />
                        <span className="min-w-0 flex-1"><span className="block truncate text-sm font-bold text-ink">{name}</span><span className="block text-t-meta text-muted-foreground">{tr('Da Nang · Free now', 'Đà Nẵng · Còn xe')}</span></span>
                        <span className="shrink-0 text-right"><span className="block text-sm font-bold text-ink">{vnd(price)}</span><span className="block text-t-meta text-muted-foreground">{tr('a month', 'một tháng')}</span></span>
                      </div>
                    ))}
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Translated chat', 'Nhắn tin có dịch')} body={tr('Buyers write in their language and you answer in yours. eno translates both ways.', 'Người mua viết bằng ngôn ngữ của họ, bạn trả lời bằng tiếng Việt. eno dịch cả hai chiều.')}>
                <div className="w-full max-w-80 overflow-hidden rounded-2xl border border-border bg-card shadow-sm">
                  <div className="flex items-center gap-2.5 border-b border-border px-3 py-2">
                    <Thumb src={RESULT_THUMBS[0]} small />
                    <span className="min-w-0 flex-1"><span className="block truncate text-t-meta font-bold text-ink">{RESULTS[0][0]}</span><span className="block text-t-meta text-muted-foreground">{vnd(RESULTS[0][1])}</span></span>
                    <span className="flex items-center gap-1 rounded-full bg-brand-50 px-2 py-0.5 text-t-meta text-brand"><Languages className="size-3" />{tr('Translating', 'Đang dịch')}</span>
                  </div>
                  <div className="space-y-2 p-3">
                    <ChatLine side="them" lang={LANG_EN} text={scooterQuestion(copyIn('en'))} d="0.2s" />
                    <ChatLine side="them" lang={LANG_VI} text={scooterQuestion(copyIn('vi'))} soft d="0.9s" />
                    <div className="relative">
                      <ChatLine side="me" lang={LANG_VI} text={scooterReply(copyIn('vi'))} d="2.5s" />
                      <div className="ucp-typing absolute right-9 bottom-0 flex gap-1 rounded-full bg-tint px-3 py-2.5" style={{ '--d': '1.5s' } as React.CSSProperties}><i /><i /><i /></div>
                    </div>
                    <p className="ucp-seq text-right text-t-meta text-muted-foreground" style={{ '--d': '2.9s' } as React.CSSProperties}>{tr('Sent in English to the buyer', 'Đã gửi cho người mua bằng tiếng Anh')}</p>
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Payments', 'Thanh toán')} soon={tr('Coming soon', 'Sắp có')} body={tr('Checkout inside the chat, through licensed payment partners.', 'Thanh toán ngay trong khung chat, qua đối tác thanh toán được cấp phép.')}>
                <div className="w-full max-w-80 space-y-2">
                  <p className="ucp-seq ml-auto w-fit rounded-2xl rounded-br-md bg-brand px-3.5 py-2 text-sm text-primary-foreground" style={{ '--d': '0.2s' } as React.CSSProperties}>{tr('Great, I’ll take it. How do I pay?', 'Ok, mình lấy nhé. Thanh toán thế nào?')}</p>
                  <div className="ucp-seq rounded-2xl border border-border bg-card p-4 shadow-sm" style={{ '--d': '0.7s' } as React.CSSProperties}>
                    <div className="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1 text-sm"><span className="flex items-center gap-2 font-bold text-ink"><ScanLine className="size-4 text-brand" />{tr('QR bank transfer', 'Chuyển khoản QR')}</span><span className="font-bold text-ink">{vnd(3500000)}</span></div>
                    <div className="mt-3 flex items-center gap-3">
                      <span className="relative block aspect-square w-[30%] max-w-24 shrink-0 overflow-hidden">
                        <svg viewBox="0 0 21 21" className="block w-full text-ink" focusable="false">{QR.map(([x, y]) => <rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" fill="currentColor" />)}</svg>
                        <span className="ucp-scan ucp-loop" />
                      </span>
                      <span className="min-w-0 space-y-1.5">
                        <span className="block text-t-meta text-muted-foreground">{tr('Scan with any banking app.', 'Quét bằng ứng dụng ngân hàng bất kỳ.')}</span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-tint px-2 py-0.5 text-t-meta text-body"><span className="size-1.5 rounded-full bg-warning" />{tr('Awaiting transfer', 'Chờ chuyển khoản')}</span>
                      </span>
                    </div>
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Distribution', 'Phân phối')} body={tr('List once. Customers who use eno in ChatGPT or Claude can find it, at your price.', 'Đăng một lần. Khách dùng eno trên ChatGPT hay Claude có thể tìm thấy sản phẩm với giá bạn đã đăng.')}>
                <div className="flex w-full max-w-72 flex-col items-center">
                  <span className="ucp-seq flex items-center gap-2 rounded-full border border-border bg-card py-1.5 pr-1.5 pl-3 text-sm font-bold text-ink shadow-sm" style={{ '--d': '0.1s' } as React.CSSProperties}>
                    <Store className="size-4 text-brand" />{tr('Your shop on eno', 'Cửa hàng trên eno')}
                    <span className="rounded-full bg-tint px-2 py-0.5 text-t-meta font-normal text-body">{fill(tr('{n} products', '{n} sản phẩm'), 'n', formatInteger(128, money))}</span>
                  </span>
                  <svg viewBox="0 0 288 34" className="h-auto w-full text-brand" focusable="false">
                    <path d={TREE} fill="none" stroke="currentColor" strokeWidth="1.5" strokeDasharray="3 4" strokeLinecap="round" />
                  </svg>
                  <div className="grid w-full grid-cols-2 gap-2.5">
                    {GRID_MARKS.map((k) => <span key={k} className="ucp-tilemark flex aspect-[4/3] items-center justify-center rounded-2xl border border-border bg-card text-ink shadow-sm"><span className="text-t-h2 font-bold">{AI_MARKS[k].name}</span></span>)}
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Analytics', 'Thống kê')} body={tr('Views and messages for every listing, in your eno account or by asking ChatGPT or Claude.', 'Lượt xem và tin nhắn của từng tin, trong tài khoản eno hoặc hỏi ChatGPT, Claude.')}>
                <div className="w-full max-w-80">
                  <div className="flex gap-8">
                    <p><span className="block text-t-meta text-muted-foreground">{tr('Views', 'Lượt xem')}</span><span className="text-t-figure font-bold text-ink"><CountUp value={1359} locale={money} /></span></p>
                    <p><span className="block text-t-meta text-muted-foreground">{tr('Messages', 'Tin nhắn')}</span><span className="text-t-figure font-bold text-brand"><CountUp value={193} locale={money} /></span></p>
                  </div>
                  <div className="relative mt-4">
                    <svg viewBox="0 0 320 110" className="block w-full text-brand" focusable="false">
                      <defs><linearGradient id="ucp-area" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="currentColor" stopOpacity="0.24" /><stop offset="1" stopColor="currentColor" stopOpacity="0" /></linearGradient></defs>
                      {[20, 55, 90].map((y) => <path key={y} d={`M0 ${y} H320`} className="stroke-border" strokeWidth="1" />)}
                      <path d={CHART_AREA} fill="url(#ucp-area)" className="ucp-area" />
                      <path d={CHART_BASE} fill="none" className="stroke-line-strong" strokeWidth="1.5" strokeDasharray="3 4" />
                      <path d={CHART_LINE} pathLength={1} className="ucp-draw" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
                      <circle cx="240" cy="30" r="9" className="fill-brand" opacity="0.18" />
                      <circle cx="240" cy="30" r="4.5" className="ucp-point fill-card stroke-brand" strokeWidth="2.5" />
                    </svg>
                    <span className="ucp-tip absolute rounded-lg bg-ink px-2 py-1 text-t-meta font-bold whitespace-nowrap text-background" style={{ right: 0, top: '27%' }}>{fill(tr('{n} views today', '{n} lượt xem hôm nay'), 'n', formatInteger(212, money))}</span>
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Delivery', 'Giao hàng')} soon={tr('Coming soon', 'Sắp có')} body={tr('Book a Vietnamese courier from the order: same day in the city, or nationwide.', 'Đặt đơn vị vận chuyển Việt Nam ngay từ đơn hàng: trong ngày nội thành, hoặc toàn quốc.')}>
                <div className="relative w-full max-w-80 overflow-hidden rounded-2xl border border-border bg-card">
                  <svg viewBox="0 0 320 180" className="block w-full" focusable="false">
                    <rect width="320" height="180" className="fill-tint" />
                    <path d={MAP_RIVER} fill="none" className="stroke-brand-50" strokeWidth="22" strokeLinecap="round" />
                    <rect x="128" y="70" width="76" height="16" rx="5" className="fill-success" opacity="0.2" />
                    <rect x="230" y="50" width="50" height="34" rx="6" className="fill-success" opacity="0.2" />
                    {MAP_STREETS.map((d) => <path key={d} d={d} className="stroke-card" strokeWidth="8" fill="none" />)}
                    <path d={MAP_AVENUE} className="stroke-card" strokeWidth="12" fill="none" />
                    <path d={MAP_ROUTE} fill="none" className="stroke-brand" strokeWidth="3" strokeDasharray="2 5" strokeLinecap="round" opacity="0.55" />
                    <path d={MAP_ROUTE} pathLength={1} className="ucp-draw stroke-brand" fill="none" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" strokeDasharray="0.62 1" />
                    <circle cx="30" cy="92" r="5" className="fill-card stroke-brand" strokeWidth="3" />
                    <circle r="6" className="ucp-rider ucp-loop fill-brand stroke-card" strokeWidth="2.5" />
                    <circle cx="262" cy="40" r="10" className="fill-ink" opacity="0.12" />
                    <path d={MAP_PIN} className="fill-ink" />
                    <circle cx="262" cy="23" r="3.5" className="fill-card" />
                  </svg>
                  <div className="ucp-seq absolute inset-x-3 bottom-3 flex items-center gap-3 rounded-xl border border-border bg-card px-3 py-2 shadow-sm" style={{ '--d': '1.2s' } as React.CSSProperties}>
                    <Thumb src={PARCEL_THUMB} small />
                    <span className="min-w-0 flex-1">
                      <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5"><span className="text-sm font-bold text-ink">{tr('On the way', 'Đang giao')}</span><span className="rounded-full bg-brand-50 px-2 py-px text-t-meta text-brand">{tr('2 stops away', 'Còn 2 điểm')}</span></span>
                      <span className="block truncate text-t-meta text-muted-foreground">{tr('Arrives today, by 6 PM', 'Giao hôm nay, trước 18:00')}</span>
                    </span>
                  </div>
                </div>
              </Feature>
            </div>
          </div>
        </section>

        {/* ── For businesses: the shop demo ───────────────────────────────── */}
        <section className="ucp-sec" id="businesses">
          <div className="ucp-wrap">
            <div className="ucp-rule border-y">
              <h2 className="ucp-h2 ucp-inset pt-9 pb-7 lg:pt-14 lg:pb-9">{tr('Sell where AI does the shopping.', 'Bán hàng nơi AI đi mua sắm.')}</h2>
              <ShopDemo apex={apex} privacyHref={privacyHref} />
            </div>
          </div>
        </section>

        {/* ── The AI apps people already ask ──────────────────────────────── */}
        <section className="ucp-sec" aria-label={tr('AI apps that work with eno', 'Ứng dụng AI dùng được với eno')}>
          <div className="ucp-wrap overflow-hidden">
            <div>
              <Marquee label={tr('Works with the AI people already ask', 'Dùng được với AI mà mọi người đang hỏi')}>
              <ul className="ucp-logos ucp-loop">
                {[...ROW_MARKS, ...ROW_MARKS].map((k, i) => (
                  <li key={`${k}-${i}`} className="flex items-center gap-3 text-ink" aria-hidden={i >= ROW_MARKS.length}>
                    <Mark k={k} big color />
                    <span className="text-t-display font-bold">{k === 'googlegemini' ? GEMINI_CLI : AI_MARKS[k].name}</span>
                  </li>
                ))}
              </ul>
              </Marquee>
            </div>
          </div>
        </section>

        {/* ── What people ask for ─────────────────────────────────────────── */}
        <section className="ucp-sec">
          <div className="ucp-wrap">
            <div className="ucp-inset">
              <h2 className="ucp-h2">{tr('What people ask AI for', 'Mọi người hỏi AI điều gì')}</h2>
              <div className="mt-8"><AskCarousel /></div>
            </div>
          </div>
        </section>

        {/* ── Pricing ─────────────────────────────────────────────────────── */}
        <section className="ucp-sec" id="pricing">
          <div className="ucp-wrap">
            <div className="ucp-rule border-y">
              {/* One plan for shop owners (the developer card left with the developer section): the heading beside the card. */}
              <div className="ucp-pricing-grid grid items-start gap-8 py-10 sm:px-8 lg:grid-cols-2 lg:gap-16 lg:py-16">
                <div>
                  <h2 className="ucp-h2 max-w-3xl text-ink">{tr('Pay only when you sell. No ad spend.', 'Bán được mới tính phí, không mất tiền quảng cáo.')}</h2>
                  <p className="ucp-lead mt-6 max-w-2xl text-body">{tr('Ads charge for every click, sale or not. eno is free today. When payments through eno launch, one planned fee applies: 1%, and only on orders paid through eno.', 'Quảng cáo tính tiền mỗi lượt nhấp, dù có bán được hay không. eno hiện miễn phí. Khi thanh toán qua eno ra mắt, chỉ có một mức phí dự kiến: 1%, và chỉ trên đơn thanh toán qua eno.')}</p>
                </div>
                <div>
                  <Price
                    kicker={tr('For businesses', 'Cho doanh nghiệp')}
                    big={vnd(0)}
                    lead={tr('Today, with no ad spend.', 'Hiện tại, không tốn tiền quảng cáo.')}
                    rest={tr('Listing in 23 languages, being found through eno in ChatGPT and Claude, and translated chat are free.', 'Đăng tin bằng 23 thứ tiếng, được tìm thấy qua eno trên ChatGPT và Claude, và nhắn tin có dịch đều miễn phí.')}
                    rows={[
                      [tr('Searches and clicks', 'Lượt tìm và lượt nhấp'), vnd(0)],
                      [tr('Listing your products', 'Đăng sản phẩm'), tr('Free, our team does it', 'Miễn phí, đội eno làm giúp')],
                      [tr('Planned fee, when payments launch', 'Phí dự kiến, khi có thanh toán'), fill(tr('{fee} of orders paid through eno', '{fee} trên đơn thanh toán qua eno'), 'fee', FEE)],
                      [tr('Orders paid to you directly', 'Đơn người mua trả trực tiếp cho bạn'), tr('Free', 'Miễn phí')],
                    ]}
                    note={tr('The fee will be set in eno’s Regulations, with notice before it applies.', 'Mức phí sẽ được quy định trong Quy chế của eno và thông báo trước khi áp dụng.')}
                    cta={<AddShop privacyHref={privacyHref} />}
                  />
                </div>
              </div>
              <div className="ucp-rule grid border-t md:grid-cols-3">
                {([
                  ['price-pay', tr('Pay only when it sells.', 'Chỉ trả khi bán được.'), tr('Search ads charge for every click. eno’s planned fee is 1%, only on orders paid through eno.', 'Quảng cáo tìm kiếm tính tiền mỗi lượt nhấp. Phí dự kiến của eno là 1%, chỉ trên đơn thanh toán qua eno.')],
                  ['price-steps', tr('Ask, message, done.', 'Hỏi, nhắn, xong.'), tr('The buyer asks their AI, messages you on eno, and you sell as usual. No site to find, no cart to fill.', 'Người mua hỏi AI, nhắn bạn trên eno, và bạn bán như thường lệ. Không cần tìm trang web, không cần giỏ hàng.')],
                  ['price-yours', tr('The customer stays yours.', 'Khách vẫn là khách của bạn.'), tr('They buy from you. The message lands in your eno inbox, and you deliver as you always do.', 'Họ mua của bạn. Tin nhắn đến hộp thư eno của bạn, và bạn giao hàng như mọi khi.')],
                ] as const).map(([pic, title, body], i) => (
                  <div key={pic} className={`ucp-benefit ucp-rule px-6 pb-10 sm:px-8 ${i ? 'border-t md:border-t-0 md:border-l' : ''}`}>
                    <div className="relative">
                      <div className="ucp-dots absolute inset-0" aria-hidden />
                      <div className="relative mx-auto max-w-96 md:py-4" aria-hidden><Render name={pic} cssWidth="(min-width: 768px) min(30vw, 384px), 80px" /></div>
                    </div>
                    <h3 className="ucp-h4 text-ink">{title}</h3>
                    <p className="mt-3 text-base text-body">{body}</p>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </section>

        {/* ── Questions shop owners ask (review 12-10). Every answer is what is true today: the Terms (you keep ownership; the
            licence ends when you delete), Settings › Delete account, the eno inbox, the planned fee as Pricing states it. No
            listing time is promised: it depends on the shop. ───────────────────────────────────────────────────────── */}
        <section className="ucp-sec" id="faq">
          <div className="ucp-wrap">
            <div className="ucp-rule grid border-y lg:grid-cols-[0.8fr_1.2fr]">
              <h2 className="ucp-h2 px-4 pt-10 pb-6 text-ink sm:px-8 lg:py-14">{tr('Questions shop owners ask', 'Chủ shop thường hỏi')}</h2>
              <Accordion className="ucp-faq px-4 pb-8 sm:px-8 lg:py-10">
                {([
                  [tr('How long until my products are on eno?', 'Bao lâu thì sản phẩm của tôi lên eno?'), tr('It depends on how many products you have. After you send your link, our team contacts you by email or Zalo, and you see every listing before it goes live.', 'Tuỳ số lượng sản phẩm của bạn. Sau khi bạn gửi link, đội eno liên hệ qua email hoặc Zalo, và bạn xem từng tin trước khi đăng.')],
                  [tr('How do prices and stock stay up to date?', 'Giá và hàng còn hay hết được cập nhật thế nào?'), tr('Change a price, mark something sold or hide it in your eno account. If you connect eno to ChatGPT or Claude, you can also just ask it, or have it sync your whole catalogue.', 'Bạn đổi giá, đánh dấu đã bán hoặc ẩn tin trong tài khoản eno. Nếu kết nối eno với ChatGPT hoặc Claude, bạn chỉ cần nhắn cho nó, hoặc nhờ nó đồng bộ cả danh mục.')],
                  [tr('Who owns my product photos and descriptions?', 'Ảnh và mô tả sản phẩm thuộc về ai?'), tr('You do. eno only shows them so customers can find you, and that ends when you delete them. eno’s Terms say so.', 'Thuộc về bạn. eno chỉ hiển thị để khách tìm thấy bạn, và quyền đó chấm dứt khi bạn xoá. Điều khoản của eno ghi rõ điều này.')],
                  [tr('Can I take my shop off eno?', 'Tôi có thể gỡ shop khỏi eno không?'), tr('Yes, at any time. Hide or delete any listing in your eno account, or delete the whole account in Settings.', 'Có, bất cứ lúc nào. Bạn ẩn hoặc xoá từng tin trong tài khoản eno, hoặc xoá cả tài khoản trong phần Cài đặt.')],
                  [tr('How do customers reach me?', 'Khách liên hệ với tôi bằng cách nào?'), tr('They message you on eno, and the messages arrive in your eno inbox. They pay you directly, as they do today.', 'Khách nhắn tin cho bạn trên eno, tin nhắn về hộp thư eno của bạn. Khách trả tiền trực tiếp cho bạn như hiện nay.')],
                  [tr('Do I need to know how to use ChatGPT?', 'Tôi có cần biết dùng ChatGPT không?'), tr('No. Your customers use eno in ChatGPT or Claude; you only answer their messages on eno. Running your shop from ChatGPT or Claude is there if you want it.', 'Không. Khách của bạn dùng eno trên ChatGPT hay Claude; bạn chỉ cần trả lời tin nhắn trên eno. Quản lý shop qua ChatGPT hay Claude là tuỳ bạn.')],
                  [tr('Does it cost anything?', 'Có mất phí không?'), tr('Not today. When payments through eno launch, a planned 1% fee applies, only to orders paid through eno, with notice first.', 'Hiện tại không. Khi có thanh toán qua eno, mức phí dự kiến là 1%, chỉ trên đơn thanh toán qua eno, và được thông báo trước.')],
                ] as const).map(([q, a]) => (
                  <AccordionItem key={q} value={q} className="ucp-rule">
                    <AccordionTrigger className="ucp-faq-q text-ink">{q}</AccordionTrigger>
                    <AccordionPanel className="ucp-faq-answer"><p>{a}</p></AccordionPanel>
                  </AccordionItem>
                ))}
              </Accordion>
            </div>
          </div>
        </section>

        {/* ── For AI apps and developers: one card, to eno.vn/developers (owner 12-10: the terminal and the API moved there) ── */}
        <section className="ucp-sec" aria-label={tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}>
          <div className="ucp-wrap">
            <Door
              href={`${apex}/developers`}
              kicker={tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}
              title={tr('Building an AI app? Connect it to eno.', 'Bạn làm ứng dụng AI? Kết nối với eno.')}
              body={tr('Live listings from shops across Vietnam over one MCP server. Free to connect.', 'Tin đang bán của các shop khắp Việt Nam qua một máy chủ MCP. Kết nối miễn phí.')}
              go={tr('Read the docs', 'Xem tài liệu')}
            />
          </div>
        </section>

        {/* ── Mission ─────────────────────────────────────────────────────── */}
        <section className="ucp-sec">
          <div className="ucp-wrap">
            <div className="ucp-rule grid items-center border-t lg:grid-cols-2">
              <div className="ucp-inset py-10 lg:py-20">
                <h2 className="ucp-h2 max-w-2xl text-ink">{tr('Our mission is to put every Vietnamese shop wherever people ask AI.', 'Sứ mệnh của chúng tôi là đưa mọi cửa hàng Việt đến bất cứ nơi đâu mọi người hỏi AI.')}</h2>
                <p className="ucp-lead mt-6 max-w-lg text-body">{tr('People used to go to the market and scroll shopping apps. Now they ask AI. We help Vietnamese shops put their products where those customers can find them.', 'Trước đây người ta đi chợ, lướt sàn. Giờ họ hỏi AI. Chúng tôi giúp các cửa hàng Việt giới thiệu sản phẩm ở nơi những vị khách đó có thể tìm thấy.')}</p>
                <div className="mt-8 flex flex-wrap gap-3"><AddShop privacyHref={privacyHref} />{call}</div>
              </div>
              <div className="relative mx-auto w-full max-w-80 px-6 pb-8 sm:max-w-xl lg:py-12" aria-hidden>
                <div><Render name="mission-shop" cssWidth="auto, (min-width: 640px) 528px, 272px" className="block" /></div>
                <div className="absolute top-4 left-4 w-1/5"><Render name="mission-b1" cssWidth="120px" className="ucp-drift-b ucp-loop block" /></div>
                <div className="absolute top-0 right-6 w-1/5"><Render name="mission-b2" cssWidth="120px" className="block" /></div>
                <div className="absolute right-0 bottom-10 w-1/6"><Render name="mission-b3" cssWidth="100px" className="block" /></div>
              </div>
            </div>
          </div>
        </section>
      </main>

      {/* ── Footer, over the Vietnam-centred globe ─────────────────────────── */}
      <footer className="ucp-footer ucp-rule relative z-10 overflow-hidden border-t">
        <FooterGlobe cities={CITIES} />
        <div className="ucp-wrap relative py-14">
          <div className="ucp-footer-cols grid grid-cols-2 gap-x-4 gap-y-7 px-4 sm:px-8 md:grid-cols-[1.4fr_1fr_1fr_1fr]">
            <div className="col-span-2 md:col-span-1">
              <p className="text-t-h2 font-bold text-brand">{SITE}</p>
              <p className="mt-2 text-base text-body">{tr('Customers ask AI. Your shop shows up.', 'Khách hỏi AI, shop bạn có mặt.')}</p>
            </div>
            <FootCol title={tr('Product', 'Sản phẩm')} links={[['#steps', tr('How it works', 'Cách hoạt động')], ['#products', tr('Features', 'Tính năng')], ['#pricing', tr('Pricing', 'Chi phí')], ['#faq', tr('Questions', 'Câu hỏi')]]} />
            <FootCol title={tr('Developers', 'Lập trình viên')} links={[[`${apex}/developers`, tr('Docs', 'Tài liệu')], [`${apex}/developers#mcp`, tr('Connect over MCP', 'Kết nối qua MCP')], [apex || '/', tr('Marketplace', 'Sàn')]]} />
            <FootCol title={tr('Legal', 'Pháp lý')} links={[[`${apex}/regulations`, tr('Regulations', 'Quy chế')], [`${apex}/privacy`, tr('Privacy', 'Quyền riêng tư')], [`${apex}/terms`, tr('Terms', 'Điều khoản')]]} />
          </div>
          <div className="ucp-rule mt-8 border-t px-4 pt-6 text-sm text-body sm:px-8 lg:mt-12">
            <p>{operatorLine()}</p>
            {COMPANY.registered ? <p className="mt-1">{fill(tr('Business registration no. {erc}', 'Mã số doanh nghiệp {erc}'), 'erc', COMPANY.erc)}</p> : null}
            <p className="mt-3 max-w-3xl text-base text-muted-foreground">{tr('Product names belong to their owners; eno is not affiliated with or endorsed by them.', 'Tên sản phẩm thuộc về chủ sở hữu; eno không liên kết hay được họ bảo trợ.')}</p>
          </div>
        </div>
      </footer>
    </div>
  )
}

// Names, codes and figures (not copy to translate). Why each live listing is claimed: this file's header.
const WORDMARK = 'eno'
// The header and footer name the site itself (owner 12-09: "top left just eno.vn our website"), linked to eno.vn.
const SITE = 'eno.vn'
// The pressed key in the headline: the same word in every language.
const PRESS_WORD = 'AI'
// The clients that connect to any MCP server (the logo row and the distribution card). ChatGPT by name only (no mark).
// eno reaches Gemini through Gemini CLI (MCP), not the Gemini app: the row names the one that connects.
const GEMINI_CLI = 'Gemini CLI'
// The brand-coloured marks sit between the black ones, so the row reads in colour all the way along (owner 12-10: "the colored
// logo for chatbots logo autoscroll strip").
const ROW_MARKS: AiMarkKey[] = ['claude', 'cursor', 'googlegemini', 'githubcopilot', 'mistralai', 'windsurf', 'chatgpt', 'modelcontextprotocol']
// Owner 12-10 (review: one or two names a shop owner knows): outside the logo row the page names ChatGPT (eno's app) and Claude
// (its connector) only. By name, both alike: ChatGPT has no mark here (OpenAI's is not used).
const GRID_MARKS: AiMarkKey[] = ['chatgpt', 'claude']
const FEE = '1%'
// Where a shop can run itself: eno's ChatGPT app and the Claude connector (any MCP client works too; eno.vn/developers says so).
const MANAGE_IN: AiMarkKey[] = ['chatgpt', 'claude']
// The search card's two results: model names, not copy.
const RESULTS: [string, number][] = [['Honda Vision 2022', 3500000], ['Yamaha Janus', 3200000]]
// The translated-chat card shows one real pair of languages on purpose (English in, Vietnamese out), so it is not translated.
const LANG_EN = 'EN'
const LANG_VI = 'VI'
const scooterQuestion = (tr: ReturnType<typeof copyIn>) => tr('Hi! Is the scooter available in December?', 'Chào bạn! Tháng 12 còn xe không?')
const scooterReply = (tr: ReturnType<typeof copyIn>) => tr('Yes, it’s 3.5 million đồng a month.', 'Còn bạn nhé, 3,5 triệu đồng một tháng.')
// A plain QR-like pattern (21×21 cells: three finder squares and a fixed scatter), drawn, never scannable.
const QR: [number, number][] = (() => {
  const cells: [number, number][] = []
  const finder = (ox: number, oy: number) => { for (let y = 0; y < 7; y++) for (let x = 0; x < 7; x++) if (x === 0 || y === 0 || x === 6 || y === 6 || (x > 1 && x < 5 && y > 1 && y < 5)) cells.push([ox + x, oy + y]) }
  finder(0, 0); finder(14, 0); finder(0, 14)
  for (let y = 0; y < 21; y++) for (let x = 0; x < 21; x++) {
    const inFinder = (x < 8 && y < 8) || (x > 12 && y < 8) || (x < 8 && y > 12)
    if (!inFinder && ((x * 7 + y * 13 + x * y) % 5 === 0 || (x + y * 3) % 7 === 1)) cells.push([x, y])
  }
  return cells
})()
const CHART_LINE = 'M4 92 C40 88 58 80 84 74 S130 58 160 56 S214 40 240 30 S292 14 316 8'
const CHART_AREA = `${CHART_LINE} L316 110 L4 110 Z`
const CHART_BASE = 'M4 100 C80 98 160 92 316 70'
const MAP_STREETS = ['M0 24 H320', 'M0 62 H320', 'M0 92 H320', 'M60 0 V180', 'M118 0 V180', 'M214 0 V180', 'M290 0 V180']
// The courier's route on the delivery card (viewBox 320×180; the status card covers y > ~120). The rider (ucp.css) rides this same
// path with a transform — keep the two in step.
const MAP_ROUTE = 'M30 92 H118 V62 H214 V40 H262'
const MAP_AVENUE = 'M-10 168 L330 -6'
const MAP_RIVER = 'M-20 122 C60 104 120 126 190 112 S290 84 340 96'
// A map pin (teardrop) with its point on the route's end, (262, 40).
const MAP_PIN = 'M262 12 a11 11 0 0 1 11 11 c0 8 -11 17 -11 17 s-11 -9 -11 -17 a11 11 0 0 1 11 -11 z'
// The distribution tree: from the shop pill down, across, and down to the three columns of tiles (viewBox 288×34).
// To the two tiles' centres (a quarter and three quarters across); every stroke runs away from the shop, so the dashes flow outward.
const TREE = 'M144 0 V14 M144 14 H72 M144 14 H216 M72 14 V34 M216 14 V34'
// Illustration photos for the sample search (generated, no brands) and the delivery card.
const RESULT_THUMBS = ['/ucp/photo/scooter-blue-160.webp', '/ucp/photo/scooter-cream-160.webp']
const PARCEL_THUMB = '/ucp/photo/parcel-coffee-160.webp'
// The operator as /about and /contact name it (src/lib/site-legal.ts), never a second copy here. The year per render, not per process.
const operatorLine = () => (COMPANY.registered ? `© ${new Date().getFullYear()} ${COMPANY.nameEn} · ${COMPANY.address}` : `© ${new Date().getFullYear()} eno.vn`)
// The public phone, only when it is a real Vietnamese number (an unregistered operator's reads "đang cập nhật").
const PHONE = COMPANY.registered && /^0\d{9}$/.test(COMPANY.phone) ? { tel: `+84${COMPANY.phone.slice(1)}`, shown: COMPANY.phone.replace(/^(\d{4})(\d{3})(\d{3})$/, '$1 $2 $3') } : null
// Longitude and latitude of Hà Nội, Đà Nẵng and TP.HCM.
const CITIES: [number, number][] = [[105.85, 21.03], [108.20, 16.05], [106.63, 10.82]]

/** The H1 template split around its pressed word; a translation that lost `{press}` puts the word at the end. */
/** The punctuation right after the pressed word stays on its line; the rest of the sentence starts the next. */
function splitMark(t: string): [string, string] {
  const m = /^([.,!?:;。、，！？]*)\s*([\s\S]*)$/.exec(t)
  return m ? [m[1], m[2]] : ['', t]
}

function splitPress(t: string): [string, string] {
  if (!t.includes('{press}')) return [`${t} `, '']
  const [a, b = ''] = t.split('{press}')
  return [a, b]
}

// simple-icons brand colours, on the marks only. The black ones (Cursor, Copilot, Windsurf, MCP) are drawn in the ink token, not a
// literal black (the colour lint allows brand hexes only; the page is always light, so ink is black).
const MARK_FILL: Partial<Record<AiMarkKey, string>> = {
  claude: '#d97757', googlegemini: 'url(#ucp-gemini)', mistralai: '#fa520f',
}

function Mark({ k, big = false, color = false }: { k: AiMarkKey; big?: boolean; color?: boolean }) {
  const { path } = AI_MARKS[k]
  if (!path) return null
  return (
    <svg viewBox="0 0 24 24" className={big ? 'size-7 shrink-0' : 'size-4 shrink-0'} aria-hidden focusable="false">
      <path d={path} fill={(color && MARK_FILL[k]) || 'currentColor'} />
    </svg>
  )
}

function Door({ href, kicker, title, body, go }: { href: string; kicker: string; title: string; body: string; go: string }) {
  return (
    <a href={href} className="ucp-door">
      <span className="ucp-door-kicker"><Code aria-hidden />{kicker}</span>
      <span className="ucp-door-copy">
        <span className="ucp-h4 block text-ink">{title}</span>
        <span className="mt-2 block max-w-2xl text-base text-body">{body}</span>
      </span>
      <span className="ucp-door-link">{go}<ArrowRight className="size-4" aria-hidden /></span>
    </a>
  )
}

/** `tag` labels a drawn sample (figures, a chat, a route) "Illustration" on its face, so no made-up number reads as eno's. */
function Feature({ title, body, soon, tag, children }: { title: string; body: string; soon?: string; tag: string; children: React.ReactNode }) {
  return (
    <div className="ucp-card ucp-feature">
      <div className="ucp-feature-stage">
        <span className="ucp-sample">{tag}</span>
        <div className="ucp-feature-window" aria-hidden>
          <InView className="ucp-feature-mock">{children}</InView>
        </div>
      </div>
      <div className="ucp-feature-caption">
        <h3 className="ucp-h4 flex flex-wrap items-center gap-2.5 text-ink">{title}{soon && <span className="ucp-soon">{soon}</span>}</h3>
        <p className="mt-2.5 text-base text-body">{body}</p>
      </div>
    </div>
  )
}

function ChatLine({ side, lang, text, soft = false, d }: { side: 'me' | 'them'; lang: string; text: string; soft?: boolean; d?: string }) {
  return (
    <div className={`flex items-end gap-2 ${side === 'me' ? 'flex-row-reverse' : ''} ${d ? 'ucp-seq' : ''}`} style={d ? ({ '--d': d } as React.CSSProperties) : undefined}>
      <span className="mb-1 rounded-full border border-border bg-card px-1.5 text-t-meta text-muted-foreground">{lang}</span>
      <p lang={lang.toLowerCase()} className={`max-w-[80%] rounded-2xl px-3.5 py-2 text-sm ${side === 'me' ? 'rounded-br-md bg-brand text-primary-foreground' : soft ? 'rounded-bl-md border border-dashed border-brand bg-card text-ink' : 'rounded-bl-md bg-card text-ink shadow-sm'}`}>{text}</p>
    </div>
  )
}

/** A small illustration photo (generated for this page: no brands, no people), in a tinted rounded square. */
function Thumb({ src, small = false }: { src: string; small?: boolean }) {
  const box = small ? 'size-8' : 'size-11'
  return <img src={src} alt="" width={160} height={160} loading="lazy" decoding="async" className={`${box} shrink-0 rounded-lg bg-tint object-cover`} />
}

function Price({ kicker, big, lead, rest, rows, note, cta }: { kicker: string; big: string; lead: string; rest: string; rows: [string, string][]; note?: string; cta: React.ReactNode }) {
  return (
    <div className="ucp-price flex flex-col">
      <p className="ucp-price-label"><span aria-hidden><Store /></span>{kicker}</p>
      <p className="ucp-figure mt-6 text-ink">{big}</p>
      <p className="ucp-lead mt-6 max-w-md text-body"><span className="font-bold text-ink">{lead}</span> {rest}</p>
      <dl className="mt-8 flex-1">
        {rows.map(([k, v]) => (
          <div key={k} className="ucp-price-row ucp-rule border-t py-3.5 last:border-b">
            <dt className="text-base text-muted-foreground">{k}</dt>
            <dd className="text-base font-bold text-ink">{v}</dd>
          </div>
        ))}
      </dl>
      {note ? <p className="mt-4 text-base text-muted-foreground">{note}</p> : null}
      <div className="mt-8">{cta}</div>
    </div>
  )
}

function FootCol({ title, links }: { title: string; links: [string, string][] }) {
  return (
    <div>
      <p className="text-sm font-bold text-body">{title}</p>
      <ul className="mt-2">{links.map(([href, label]) => <li key={href}><a href={href} className="inline-flex min-h-11 items-center text-base text-ink underline-offset-4 hover:underline">{label}</a></li>)}</ul>
    </div>
  )
}
