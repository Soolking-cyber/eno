import type { Metadata } from 'next'
import '@/components/ucp/ucp.css'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { folderText } from '@/lib/i18n/folder-copy'
import { LIVE_FOLDERS, hreflangOf, languageOfSegment, type RenderLang } from '@/lib/lang-pinned'
import { loadAgentScores, type AgentScore } from '@/lib/ucp-scores'
import { loadUcpCounts } from '@/lib/ucp-counts'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { apexOrigin } from '@/lib/teachers/host'
import { ucpUrl } from '@/lib/ucp-host'
import { organizationId, pageShare } from '@/lib/site-identity'
import { COMPANY } from '@/lib/site-legal'
import { ArrowRight, ArrowUpRight, Check, Languages, MessageCircle, Mic, Plus, ScanLine, Store } from '@/components/ui/icons'
import { CountUp, InView, MotionToggle, Typed } from '@/components/ucp/motion'
import { AddShop } from '@/components/ucp/add-shop'
import { IntakeForm } from '@/components/ucp/intake-form'
import { PressWord } from '@/components/ucp/press-word'
import { Plaza } from '@/components/ucp/plaza'
import { Connect } from '@/components/ucp/connect'
import { ApiTabs } from '@/components/ucp/api-tabs'
import { ShopDemo } from '@/components/ucp/shop-demo'
import { Marquee } from '@/components/ucp/marquee'
import { AskCarousel } from '@/components/ucp/ask-carousel'
import { UcpLangPicker } from '@/components/ucp/lang-picker'
import { AI_MARKS, type AiMarkKey } from '@/components/ucp/ai-marks'
import { Render } from '@/components/ucp/renders'

/**
 * ucp.eno.vn — "eno for business". Owner, 2026-12-09: "become the agentic commerce discovery layer for local SMEs"; then, on the
 * second round, "copy 1v1 the siml page 100% similar layout length placements adapt to our case … colors instead of green our
 * blue … too many colors … no clear call to action … 1st page loudest text … the feature with button click says Agentic Commerce
 * for Vietnamese SME". So this page IS siml.sh's structure, section for section (hero with a pressed key word → two doors → a
 * plaza → the one-line connect → six product cards → the API tabs → the shop demo → the logo row → what people ask → pricing →
 * mission → footer), in eno blue, with Blender pictures of Vietnamese things (scripts/ucp/blender/). Served only on ucp.<base>
 * (src/lib/ucp-host.ts; eno.vn/ucp 308s there).
 *
 * ⛔ ONLY TRUE CLAIMS (plan review, 2026-12-09):
 * - Scores are LIVE from each scorer (src/lib/ucp-scores.ts), dated and linked; never a rank (Advertising Law art. 8: no
 *   "nhất / số một / #1").
 * - "Live today" lists only listings that exist (ChatGPT app published 2026-11-29, Claude's connectors directory since
 *   2026-11-14, the official MCP Registry, the open-source Gemini CLI extension); nothing "in review". "Works with" names clients
 *   that connect to any MCP server. Product names and marks are their owners'; the footnote says eno is not affiliated with or
 *   endorsed by them. Marks are drawn in one ink (src/components/ucp/ai-marks.ts); OpenAI's is not used.
 * - No checkout exists (buyers pay the seller directly): payments and delivery are "Coming soon", methods only, no company
 *   named (no NAPAS, no VietQR brand: "QR bank transfer").
 * - Pricing is the PLANNED fee: 1% of each order paid through eno once payments (with licensed payment partners) launch, set
 *   in eno's Regulations with notice. ⚠️ The Regulations (Quy chế) do not state it yet: that is the owner's / counsel's step
 *   before any fee is charged.
 * - Chats, inboxes and results drawn on the page are labelled "Illustration" on their face.
 * - The only red is inside the pictures (the Vietnam flag on the shophouse, lanterns), drawn upright and whole.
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
  for (const l of LIVE_FOLDERS) languages[hreflangOf(l)] = ucpUrl(l, APP_URL)
  languages['x-default'] = ucpUrl('en', APP_URL)
  return { canonical: ucpUrl(code, APP_URL), languages }
}

export async function generateMetadata({ params }: Params): Promise<Metadata> {
  const { lang: seg } = await params
  const code = languageOfSegment(seg as RenderLang)
  await primeFolderCopy(seg)
  const tr = copyIn(code)
  const title = tr('eno for business: agentic commerce for Vietnamese SMEs', 'eno cho doanh nghiệp: thương mại AI cho SME Việt Nam')
  const description = tr(
    'eno is the AI discovery layer for Vietnamese businesses. Send your website: we import your products for free, list them on eno.vn in 23 languages and make them findable by AI assistants.',
    'eno là lớp khám phá AI cho doanh nghiệp Việt. Gửi website: chúng tôi nhập sản phẩm miễn phí, đăng trên eno.vn bằng 23 ngôn ngữ và giúp trợ lý AI tìm thấy.',
  )
  return { title: { absolute: title }, description, alternates: alternates(code), ...pageShare({ title, description, url: ucpUrl(code, APP_URL) }) }
}

export default async function UcpPage({ params }: Params) {
  const { lang: seg } = await params
  const code = languageOfSegment(seg as RenderLang)
  await primeFolderCopy(seg)
  const tr = copyIn(code)
  const apex = apexOrigin(APP_URL) || ''
  const [scores, counts] = await Promise.all([loadAgentScores(), loadUcpCounts()])
  const money = moneyLocale(code)
  const vnd = (n: number) => formatMoneyFull(n, '₫', money)
  const mcpUrl = `${apex || 'https://eno.vn'}/api/mcp`
  const ucpDiscovery = `${apex || 'https://eno.vn'}/.well-known/ucp`
  const privacyHref = `${apex}/privacy`
  const illustration = tr('Illustration', 'Minh hoạ')
  const day = (iso: string) => new Intl.DateTimeFormat(hreflangOf(code), { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }).format(new Date(iso))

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

  const nav: [string, string][] = [['#products', tr('Product', 'Sản phẩm')], ['#businesses', tr('Businesses', 'Doanh nghiệp')], ['#api', tr('Developers', 'Lập trình viên')], ['#pricing', tr('Pricing', 'Chi phí')]]
  const call = PHONE ? <a href={`tel:${PHONE.tel}`} className="ucp-btn ucp-btn-light inline-flex items-center justify-center">{fill(tr('Call {phone}', 'Gọi {phone}'), 'phone', PHONE.shown)}</a> : null
  const [pressBefore, pressAfter = ''] = splitPress(tr('Agentic {press} for Vietnamese SMEs', 'Thương mại {press} cho SME Việt Nam'))

  return (
    <div className="ucp-page flex min-h-page flex-col bg-background text-ink">
      {jsonLd.map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}

      <header className="ucp-header sticky top-0 z-40">
        <div className="ucp-wrap flex h-16 items-center gap-4">
          <a href={apex || '/'} className="flex items-baseline gap-1.5" aria-label={tr('eno.vn home', 'Trang chủ eno.vn')}>
            <span className="text-t-h2 font-bold text-brand">{SITE}</span>
          </a>
          <nav className="mx-auto hidden items-center gap-1 lg:flex" aria-label={tr('Sections', 'Các phần')}>
            {nav.map(([href, label]) => <a key={href} href={href} className="rounded-full px-3.5 py-2 text-base text-ink hover:bg-tint">{label}</a>)}
          </nav>
          <div className="ml-auto flex items-center gap-2 lg:ml-0">
            <UcpLangPicker />
            <a href={`${apex}/dashboard`} className="hidden px-2 text-base text-ink hover:underline sm:inline">{tr('Sign in', 'Đăng nhập')}</a>
            <AddShop privacyHref={privacyHref} size="sm" />
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1} className="relative z-10 flex-1">
        {/* ── Hero: the loudest thing on the page ─────────────────────────── */}
        <section className="ucp-hero -mt-16 flex">
          <div className="ucp-hero-media ucp-drift ucp-loop aspect-[24/10.5] max-sm:hidden" aria-hidden>
            <Render name="hero-back" cssWidth="100vw" priority skip={PHONE_ONLY} className="ucp-hero-layer ucp-par-back" imgClassName="block h-auto w-full select-none ucp-float-b ucp-loop" />
            <Render name="hero-front" cssWidth="100vw" priority skip={PHONE_ONLY} className="ucp-hero-layer ucp-par-front" imgClassName="block h-auto w-full select-none ucp-float-f ucp-loop" />
          </div>
          <div className="ucp-hero-media ucp-drift ucp-loop sm:hidden" aria-hidden>
            <Render name="hero-phone" cssWidth="100vw" priority skip={NOT_PHONE} className="ucp-par-front" imgClassName="block h-auto w-full select-none ucp-float-f ucp-loop" />
          </div>
          <div className="ucp-hero-shade" aria-hidden />
          {/* The page-wide stop for the looping animations (WCAG 2.2.2): here at the top, and again beside the logo row. */}
          <div className="absolute bottom-4 left-4 z-10"><MotionToggle /></div>
          <div className="ucp-wrap flex w-full flex-col items-center pt-28 pb-[60vw] text-center sm:pt-36 sm:pb-[14vw]">
            <h1 className="h-display ucp-h1 max-w-6xl text-ink">
              {pressBefore}<PressWord>{tr('Commerce', 'AI')}</PressWord>{pressAfter}
            </h1>
            <p className="ucp-sub mt-6 max-w-3xl text-body">
              {tr('Your products, found by AI assistants through eno’s ChatGPT app, Claude connector and MCP server. We import your shop for free.', 'Sản phẩm của bạn được trợ lý AI tìm thấy qua ứng dụng ChatGPT, connector Claude và máy chủ MCP của eno. Chúng tôi nhập cửa hàng của bạn miễn phí.')}
            </p>
            {/* ora.ai's way (owner 12-09): one field, website then email or phone, and the live count under it. */}
            <div className="mt-9 w-full max-w-2xl">
              <IntakeForm privacyHref={privacyHref} id="start" />
            </div>
            {counts ? (
              <p className="ucp-stat mt-1 flex flex-col items-center gap-y-1 text-lg text-body sm:flex-row sm:items-baseline sm:justify-center sm:gap-x-3">
                <span><span className="text-t-h2 font-bold text-ink">{formatInteger(counts.partners, money)}</span> {tr('partner shops', 'cửa hàng đối tác')}</span>
                <span aria-hidden className="hidden text-ink-4 sm:inline">{DOT}</span>
                <span><span className="text-t-h2 font-bold text-ink">{formatInteger(counts.imported, money)}</span> {tr('products imported', 'sản phẩm đã nhập')}</span>
              </p>
            ) : null}
          </div>
        </section>

        {/* ── Who it is for ─────────────────────────────────────────────────── */}
        <section className="ucp-wrap pt-6" aria-label={tr('Who eno is for', 'eno dành cho ai')}>
          <div className="grid gap-4 md:grid-cols-2">
            <Door
              href="#how"
              kicker={tr('For businesses', 'Cho doanh nghiệp')}
              title={tr('Add your shop once. Be found where people ask AI.', 'Thêm cửa hàng một lần. Được tìm thấy ở nơi mọi người hỏi AI.')}
              body={tr('Send a link to your website, Facebook page or Shopee shop. We import your products, list them on eno.vn in 23 languages and make them searchable by AI assistants. Buyers message you directly.', 'Gửi link website, trang Facebook hoặc gian hàng Shopee. Chúng tôi nhập sản phẩm, đăng trên eno.vn bằng 23 ngôn ngữ và giúp trợ lý AI tìm thấy. Người mua nhắn tin trực tiếp cho bạn.')}
              go={tr('See how it works', 'Xem cách hoạt động')}
            />
            <Door
              href="#api"
              kicker={tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}
              title={tr('Add Vietnamese shopping to your agent.', 'Thêm mua sắm tại Việt Nam vào agent của bạn.')}
              body={tr('One MCP server gives your app or agent live listings from shops across Vietnam: search, details, messages and offers. Free to connect.', 'Một máy chủ MCP mang đến cho ứng dụng hoặc agent của bạn tin đang bán của các cửa hàng khắp Việt Nam: tìm kiếm, chi tiết, nhắn tin và trả giá. Kết nối miễn phí.')}
              go={tr('Connect over MCP', 'Kết nối qua MCP')}
            />
          </div>
        </section>

        {/* ── How it works: the plaza ─────────────────────────────────────── */}
        <section className="ucp-sec" id="how">
          <div className="ucp-wrap">
            <div className="ucp-rule grid border-y lg:grid-cols-[0.82fr_1.18fr]">
              <div className="ucp-rise px-6 py-12 sm:px-8 lg:py-20">
                <h2 className="ucp-h2 max-w-lg text-ink">{tr('One question in. The right shop out.', 'Một câu hỏi. Đúng cửa hàng.')}</h2>
                <p className="ucp-lead mt-6 max-w-lg text-body">{tr('Someone asks their AI for something in Vietnam. eno finds the listings that fit, in their language, and the buyer messages the seller to buy. Payment in the chat comes next.', 'Ai đó hỏi AI của họ về một món ở Việt Nam. eno tìm các tin phù hợp, bằng ngôn ngữ của họ, và người mua nhắn người bán để mua. Thanh toán ngay trong khung chat sẽ có sau.')}</p>
                <div className="mt-8"><AddShop privacyHref={privacyHref} /></div>
              </div>
              <div className="ucp-rule border-t lg:border-t-0 lg:border-l"><Plaza /></div>
            </div>
          </div>
        </section>

        {/* ── For businesses: run the shop from the AI app (owner 12-09: "this page is for businesses so promote how they can
            manage their shops through these places"). Every line maps to a selling tool on the MCP server (tools.ts,
            messaging-tools.ts), all behind the shop's own eno sign-in (OAuth); the chat is drawn and says so. ──────── */}
        <section className="ucp-sec" id="manage">
          <div className="ucp-wrap">
            <div className="ucp-rule grid border-y lg:grid-cols-2">
              <div className="ucp-rise flex flex-col justify-center px-6 py-12 sm:px-8 lg:py-20">
                <h2 className="ucp-h2 max-w-xl text-ink">{tr('Run your shop from ChatGPT and Claude.', 'Quản lý cửa hàng ngay trong ChatGPT và Claude.')}</h2>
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
              <div className="ucp-rule flex flex-col justify-center border-t px-6 py-10 sm:px-8 lg:border-t-0 lg:border-l lg:py-14">
                <div className="mx-auto w-full max-w-lg overflow-hidden rounded-3xl border border-border bg-card shadow-lg">
                  <p className="ucp-rule flex items-center gap-2 border-b px-5 py-3.5 text-sm font-bold text-ink"><MessageCircle className="size-4 text-brand" aria-hidden />{tr('Your AI app', 'Ứng dụng AI của bạn')}<span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta font-normal text-body">{illustration}</span></p>
                  <div className="space-y-3 bg-tint/40 p-5 text-base">
                    {[
                      [fill(tr('Change the Robusta 60 kg bag to {price}.', 'Đổi giá bao Robusta 60 kg thành {price}.'), 'price', vnd(5200000)), T_UPDATE, fill(tr('Done. The Robusta 60 kg bag now shows {price} on eno.', 'Xong. Bao Robusta 60 kg giờ hiện giá {price} trên eno.'), 'price', vnd(5200000))],
                      [tr('Any new messages?', 'Có tin nhắn mới không?'), T_CONVERSATIONS, tr('One unread: a café in District 3 asks if you deliver to Thủ Đức.', 'Một tin chưa đọc: một quán cà phê ở Quận 3 hỏi bạn có giao tới Thủ Đức không.')],
                      [tr('Reply: yes, tomorrow morning.', 'Trả lời: có, sáng mai giao.'), T_SEND, tr('Sent.', 'Đã gửi.')],
                    ].map(([ask, tool, answer]) => (
                      <div key={tool} className="space-y-2">
                        <p className="ml-auto w-fit max-w-[85%] rounded-2xl rounded-br-md bg-brand px-4 py-2.5 text-primary-foreground">{ask}</p>
                        <p className="flex w-fit items-center gap-1.5 rounded-full border border-border bg-card px-2.5 py-1 font-mono text-t-meta text-body"><Check className="size-3.5 text-brand" aria-hidden />{ENO_TOOL}{tool}</p>
                        <p className="w-fit max-w-[85%] rounded-2xl rounded-bl-md border border-border bg-card px-4 py-2.5 text-ink">{answer}</p>
                      </div>
                    ))}
                  </div>
                </div>
                <p className="mt-8 text-sm text-muted-foreground">{tr('Works in', 'Dùng được trong')}</p>
                <ul className="mt-3 flex flex-wrap gap-2">
                  {MANAGE_IN.map((k) => (
                    <li key={k} className="inline-flex items-center gap-2 rounded-full border border-border bg-card py-1.5 pr-3.5 pl-2.5 text-sm text-ink">
                      <Mark k={k} />
                      {k === 'googlegemini' ? GEMINI_CLI : k === 'modelcontextprotocol' ? tr('Any MCP app', 'Mọi ứng dụng MCP') : AI_MARKS[k].name}
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          </div>
        </section>

        {/* ── Everything a sale needs ─────────────────────────────────────── */}
        <section className="ucp-sec" id="products">
          <div className="ucp-wrap">
            <h2 className="ucp-h2xl ucp-rise max-w-4xl px-6 sm:px-8 lg:max-w-none">{tr('Everything a sale needs.', 'Mọi thứ một đơn hàng cần.')}</h2>
            <div className="mt-12 grid gap-5 px-2 sm:px-8 md:grid-cols-2 lg:grid-cols-3">
              {/* Each card is a small, true-to-life piece of the product, labelled Illustration, that plays once as it scrolls in
                  (motion.tsx InView); the few loops — caret, flowing dashes, the courier — stop with the page's motion switch. */}
              <Feature tag={illustration} title={tr('Search', 'Tìm kiếm')} body={tr('Plain words in, in any of 23 languages. The listings that fit out, priced in đồng.', 'Lời nói thường, bằng một trong 23 ngôn ngữ. Trả về các tin phù hợp, giá bằng đồng.')}>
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
                  <div className="ucp-fade-list mt-2 overflow-hidden rounded-2xl border border-border bg-card shadow-sm">
                    {RESULTS.map(([name, price], i) => (
                      <div key={name} className={`ucp-seq flex items-center gap-3 px-3 py-2.5 ${i ? 'border-t border-border' : ''}`} style={{ '--d': `${1.5 + i * 0.18}s` } as React.CSSProperties}>
                        <Thumb src={RESULT_THUMBS[i]} />
                        <span className="min-w-0 flex-1"><span className="block truncate text-sm font-bold text-ink">{name}</span><span className="block text-t-meta text-muted-foreground">{tr('Da Nang · Free now', 'Đà Nẵng · Còn xe')}</span></span>
                        <span className="text-right"><span className="block text-sm font-bold text-ink">{vnd(price)}</span><span className="block text-t-meta text-muted-foreground">{tr('a month', 'một tháng')}</span></span>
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
                    <ChatLine side="them" lang={LANG_EN} text={DEMO_EN} d="0.2s" />
                    <ChatLine side="them" lang={LANG_VI} text={DEMO_VI} soft d="0.9s" />
                    <div className="relative">
                      <ChatLine side="me" lang={LANG_VI} text={DEMO_REPLY_VI} d="2.5s" />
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
                    <div className="flex items-center justify-between text-sm"><span className="flex items-center gap-2 font-bold text-ink"><ScanLine className="size-4 text-brand" />{tr('QR bank transfer', 'Chuyển khoản QR')}</span><span className="font-bold text-ink">{vnd(3500000)}</span></div>
                    <div className="mt-3 flex items-center gap-4">
                      <span className="relative block size-24 shrink-0 overflow-hidden">
                        <svg viewBox="0 0 21 21" className="size-24 text-ink" focusable="false">{QR.map(([x, y]) => <rect key={`${x}-${y}`} x={x} y={y} width="1" height="1" fill="currentColor" />)}</svg>
                        <span className="ucp-scan ucp-loop" />
                      </span>
                      <span className="min-w-0 space-y-1.5">
                        <span className="block text-t-meta text-muted-foreground">{tr('Scan with any banking app.', 'Quét bằng ứng dụng ngân hàng bất kỳ.')}</span>
                        <span className="inline-flex items-center gap-1.5 rounded-full bg-tint px-2 py-0.5 text-t-meta whitespace-nowrap text-body"><span className="ucp-blip ucp-loop size-1.5 rounded-full bg-warning" />{tr('Awaiting transfer', 'Chờ chuyển khoản')}</span>
                      </span>
                    </div>
                  </div>
                </div>
              </Feature>
              <Feature title={tr('Distribution', 'Phân phối')} body={tr('Add your shop once. Every AI app connected to eno can find it, at your price and stock.', 'Thêm cửa hàng một lần. Mọi ứng dụng AI kết nối với eno đều tìm thấy, đúng giá và tồn kho của bạn.')}>
                <div className="flex w-full max-w-72 flex-col items-center">
                  <span className="ucp-seq flex items-center gap-2 rounded-full border border-border bg-card py-1.5 pr-1.5 pl-3 text-sm font-bold whitespace-nowrap text-ink shadow-sm" style={{ '--d': '0.1s' } as React.CSSProperties}>
                    <Store className="size-4 text-brand" />{tr('Your shop on eno', 'Cửa hàng trên eno')}
                    <span className="rounded-full bg-tint px-2 py-0.5 text-t-meta font-normal text-body">{fill(tr('{n} products', '{n} sản phẩm'), 'n', formatInteger(128, money))}</span>
                  </span>
                  <svg viewBox="0 0 288 34" className="h-auto w-full text-brand" focusable="false">
                    <path d={TREE} className="ucp-flow ucp-loop" fill="none" stroke="currentColor" strokeWidth="1.5" strokeDasharray="3 4" strokeLinecap="round" />
                  </svg>
                  <div className="grid w-full grid-cols-3 gap-2.5">
                    {GRID_MARKS.map((k, i) => <span key={k} className="ucp-tilemark ucp-loop flex aspect-square items-center justify-center rounded-2xl border border-border bg-card text-ink shadow-sm" style={{ '--i': i } as React.CSSProperties}><Mark k={k} big color /></span>)}
                  </div>
                </div>
              </Feature>
              <Feature tag={illustration} title={tr('Analytics', 'Thống kê')} body={tr('Views and messages for every listing, in your eno account or through your agent.', 'Lượt xem và tin nhắn của từng tin, trong tài khoản eno hoặc qua agent của bạn.')}>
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
                      <circle cx="240" cy="30" r="9" className="ucp-ring ucp-loop fill-brand" opacity="0.18" />
                      <circle cx="240" cy="30" r="4.5" className="ucp-point fill-card stroke-brand" strokeWidth="2.5" />
                    </svg>
                    <span className="ucp-tip absolute rounded-lg bg-ink px-2 py-1 text-t-meta font-bold whitespace-nowrap text-background" style={{ left: '75%', top: '27%' }}>{fill(tr('{n} views today', '{n} lượt xem hôm nay'), 'n', formatInteger(212, money))}</span>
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
                    <path d={MAP_ROUTE} pathLength={1} className="ucp-draw stroke-brand" fill="none" strokeWidth="3.5" strokeLinecap="round" strokeLinejoin="round" style={{ '--len': '0.62' } as React.CSSProperties} />
                    <circle cx="30" cy="92" r="5" className="fill-card stroke-brand" strokeWidth="3" />
                    <circle r="6" className="ucp-rider ucp-loop fill-brand stroke-card" strokeWidth="2.5" />
                    <circle cx="262" cy="40" r="10" className="ucp-ring ucp-loop fill-ink" opacity="0.12" />
                    <path d={MAP_PIN} className="fill-ink" />
                    <circle cx="262" cy="23" r="3.5" className="fill-card" />
                  </svg>
                  <div className="ucp-seq absolute inset-x-3 bottom-3 flex items-center gap-3 rounded-xl border border-border bg-card px-3 py-2 shadow-sm" style={{ '--d': '1.2s' } as React.CSSProperties}>
                    <Thumb src={PARCEL_THUMB} small />
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-2"><span className="text-sm font-bold text-ink">{tr('On the way', 'Đang giao')}</span><span className="rounded-full bg-brand-50 px-2 py-px text-t-meta text-brand">{tr('2 stops away', 'Còn 2 điểm')}</span></span>
                      <span className="block truncate text-t-meta text-muted-foreground">{tr('Arrives today, by 6 PM', 'Giao hôm nay, trước 18:00')}</span>
                    </span>
                  </div>
                </div>
              </Feature>
            </div>
          </div>
        </section>

        {/* ── For AI apps and developers: one line, then the API tool by tool ── */}
        <section className="ucp-sec" id="api">
          <div className="ucp-wrap">
            <div className="ucp-rule grid border-y lg:grid-cols-2">
              <div className="ucp-rise flex flex-col justify-center px-6 py-12 sm:px-8 lg:py-20">
                <h2 className="ucp-h2 max-w-xl text-ink">{tr('Add Vietnamese shopping to your agent in one line.', 'Thêm mua sắm tại Việt Nam vào agent chỉ với một dòng lệnh.')}</h2>
                <p className="ucp-lead mt-6 max-w-xl text-body">{tr('Everything eno does works from your agent: find the listing, read it, message the seller, make an offer. Search needs no key; selling tools sign in with OAuth.', 'Mọi thứ eno làm đều chạy được từ agent của bạn: tìm tin, đọc tin, nhắn người bán, trả giá. Tìm kiếm không cần khoá; công cụ bán hàng đăng nhập bằng OAuth.')}</p>
                <div className="mt-8 flex flex-wrap gap-3">
                  <a href={`${apex}/developers`} className="ucp-btn ucp-btn-light inline-flex items-center justify-center">{tr('Read the docs', 'Xem tài liệu')}</a>
                </div>
                <dl className="mt-10 grid max-w-md grid-cols-2 gap-6">
                  <Score s={scores.ora} label={tr('ORA agent readiness', 'Điểm sẵn sàng cho AI của ORA')} note={`${scores.ora.grade ? `${scores.ora.grade} · ` : ''}${fill(tr('checked {date}', 'kiểm tra {date}'), 'date', day(scores.ora.checkedAt))}`} />
                  <Score s={scores.manufact} label={tr('Manufact MCP quality', 'Chất lượng MCP theo Manufact')} note={fill(tr('checked {date}', 'kiểm tra {date}'), 'date', day(scores.manufact.checkedAt))} />
                </dl>
              </div>
              <div className="ucp-rule border-t px-6 py-10 sm:px-8 lg:border-t-0 lg:border-l lg:py-14">
                <Connect mcpUrl={mcpUrl} ucpUrl={ucpDiscovery} example={`${RESULTS[0][0]}, ${tr('Da Nang', 'Đà Nẵng')}. ${fill(tr('{price} a month', '{price} một tháng'), 'price', vnd(RESULTS[0][1]))}`} />
                <p className="mt-8 text-sm text-muted-foreground">{tr('Live today', 'Đang hoạt động')}</p>
                <ul className="mt-3 flex flex-wrap gap-2">
                  {LIVE.map(([mark, name, what]) => (
                    <li key={name} className="inline-flex items-center gap-2 rounded-full border border-border bg-card py-1.5 pr-3.5 pl-2.5 text-sm">
                      <Mark k={mark} />
                      <span className="font-bold text-ink">{name}</span>
                      <span className="text-muted-foreground">{what === 'app' ? tr('app, published', 'ứng dụng đã xuất bản') : what === 'dir' ? tr('connectors directory', 'danh mục connectors') : what === 'ext' ? tr('open-source extension', 'tiện ích mã nguồn mở') : REGISTRY_NAME}</span>
                    </li>
                  ))}
                </ul>
              </div>
            </div>
            <div className="ucp-rule border-b">
              <ApiTabs mcpPath={MCP_PATH} prices={{ month: vnd(3500000), offer: vnd(3200000) }} />
            </div>
          </div>
        </section>

        {/* ── For businesses: the shop demo ───────────────────────────────── */}
        <section className="ucp-sec" id="businesses">
          <div className="ucp-wrap">
            <div className="ucp-rule border-y">
              <h2 className="ucp-h2xl ucp-rise px-6 pt-12 pb-10 sm:px-8 lg:pt-16">{tr('Sell where AI does the shopping.', 'Bán hàng nơi AI đi mua sắm.')}</h2>
              <ShopDemo apex={apex} privacyHref={privacyHref} />
            </div>
          </div>
        </section>

        {/* ── The AI apps people already ask ──────────────────────────────── */}
        <section className="ucp-sec" aria-label={tr('AI apps that work with eno', 'Ứng dụng AI dùng được với eno')}>
          <div className="ucp-wrap overflow-hidden">
            <div>
              <Marquee label={tr('Works with the AI people already ask', 'Dùng được với AI mà mọi người đang hỏi')}>
              <ul className="ucp-logos">
                {[...ROW_MARKS, ...ROW_MARKS].map((k, i) => (
                  <li key={`${k}-${i}`} className="flex items-center gap-3 text-ink" aria-hidden={i >= ROW_MARKS.length}>
                    <Mark k={k} big />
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
            <div className="px-6 sm:px-8">
              <h2 className="ucp-h2xl ucp-rise">{tr('What people ask AI for', 'Mọi người hỏi AI điều gì')}</h2>
              <div className="mt-8"><AskCarousel /></div>
            </div>
          </div>
        </section>

        {/* ── Pricing ─────────────────────────────────────────────────────── */}
        <section className="ucp-sec" id="pricing">
          <div className="ucp-wrap">
            <div className="ucp-rule border-y">
              <div className="ucp-rise px-6 py-12 sm:px-8 lg:py-20">
                <h2 className="ucp-h2xl max-w-3xl text-ink">{tr('Pay for sales, not clicks.', 'Trả tiền cho đơn hàng, không phải cho lượt nhấp.')}</h2>
                <p className="ucp-lead mt-6 max-w-2xl text-body">{tr('Ads charge for every click, sale or not. eno is free today. When payments through eno launch, one planned fee applies: 1%, and only on orders paid through eno.', 'Quảng cáo tính tiền mỗi lượt nhấp, dù có bán được hay không. eno hiện miễn phí. Khi thanh toán qua eno ra mắt, chỉ có một mức phí dự kiến: 1%, và chỉ trên đơn thanh toán qua eno.')}</p>
              </div>
              <div className="ucp-rule grid border-t md:grid-cols-2">
                <Price
                  kicker={tr('For businesses', 'Cho doanh nghiệp')}
                  big={vnd(0)}
                  lead={tr('Today, with no ad spend.', 'Hiện tại, không tốn tiền quảng cáo.')}
                  rest={tr('Import, listings in 23 languages, AI discovery and translated chat are free.', 'Nhập sản phẩm, đăng tin bằng 23 ngôn ngữ, hiển thị với AI và nhắn tin có dịch đều miễn phí.')}
                  rows={[
                    [tr('Searches and clicks', 'Lượt tìm và lượt nhấp'), vnd(0)],
                    [tr('Product import', 'Nhập sản phẩm'), tr('Free, by our team', 'Miễn phí, đội ngũ eno làm')],
                    [tr('Planned fee, when payments launch', 'Phí dự kiến, khi có thanh toán'), fill(tr('{fee} of orders paid through eno', '{fee} trên đơn thanh toán qua eno'), 'fee', FEE)],
                    [tr('Orders paid to you directly', 'Đơn người mua trả trực tiếp cho bạn'), tr('Free', 'Miễn phí')],
                  ]}
                  note={tr('The fee will be set in eno’s Regulations, with notice before it applies.', 'Mức phí sẽ được quy định trong Quy chế của eno và thông báo trước khi áp dụng.')}
                  cta={<AddShop privacyHref={privacyHref} />}
                />
                <Price
                  kicker={tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}
                  big={tr('Free', 'Miễn phí')}
                  lead={tr('To connect and build.', 'Để kết nối và xây dựng.')}
                  rest={tr('Search needs no key; selling tools sign in with OAuth.', 'Tìm kiếm không cần khoá; công cụ bán hàng đăng nhập bằng OAuth.')}
                  rows={[
                    [tr('Listings', 'Tin đăng'), tr('Shops across Vietnam', 'Cửa hàng khắp Việt Nam')],
                    [tr('Languages', 'Ngôn ngữ'), LANG_COUNT],
                    [tr('Messages and offers', 'Nhắn tin và trả giá'), tr('In the seller’s eno inbox', 'Trong hộp thư eno của người bán')],
                    [tr('Standards', 'Chuẩn'), STANDARDS],
                  ]}
                  cta={<a href={`${apex}/developers`} className="ucp-btn inline-flex items-center justify-center bg-cta text-primary-foreground">{tr('Read the docs', 'Xem tài liệu')}</a>}
                  border
                />
              </div>
              <div className="ucp-rule grid border-t md:grid-cols-3">
                {([
                  ['price-pay', tr('Pay only when it sells.', 'Chỉ trả khi bán được.'), tr('Search ads charge for every click. eno’s planned fee is 1%, only on orders paid through eno.', 'Quảng cáo tìm kiếm tính tiền mỗi lượt nhấp. Phí dự kiến của eno là 1%, chỉ trên đơn thanh toán qua eno.')],
                  ['price-steps', tr('Ask, message, done.', 'Hỏi, nhắn, xong.'), tr('The buyer asks their AI, messages you on eno, and you sell as usual. No site to find, no cart to fill.', 'Người mua hỏi AI, nhắn bạn trên eno, và bạn bán như thường lệ. Không cần tìm trang web, không cần giỏ hàng.')],
                  ['price-yours', tr('The customer stays yours.', 'Khách hàng vẫn là của bạn.'), tr('They buy from you. The message lands in your eno inbox, and you deliver as you always do.', 'Họ mua của bạn. Tin nhắn đến hộp thư eno của bạn, và bạn giao hàng như mọi khi.')],
                ] as const).map(([pic, title, body], i) => (
                  <div key={pic} className={`ucp-rule px-6 pb-10 sm:px-8 ${i ? 'border-t md:border-t-0 md:border-l' : ''}`}>
                    <div className="relative">
                      <div className="ucp-dots absolute inset-0" aria-hidden />
                      <div className="ucp-pop relative mx-auto max-w-96 py-4" aria-hidden><Render name={pic} cssWidth="(min-width: 768px) 384px, 86vw" /></div>
                    </div>
                    <h3 className="ucp-h4 text-ink">{title}</h3>
                    <p className="mt-3 text-base text-body">{body}</p>
                  </div>
                ))}
              </div>
            </div>
          </div>
        </section>

        {/* ── Mission ─────────────────────────────────────────────────────── */}
        <section className="ucp-sec">
          <div className="ucp-wrap">
            <div className="ucp-rule grid items-center border-t lg:grid-cols-[0.9fr_1.1fr]">
              <div className="ucp-rise px-6 py-14 sm:px-8 lg:py-24">
                <h2 className="ucp-h2xl max-w-xl text-ink">{tr('Our mission is to put every Vietnamese shop wherever people ask AI.', 'Sứ mệnh của chúng tôi là đưa mọi cửa hàng Việt đến bất cứ nơi đâu mọi người hỏi AI.')}</h2>
                <p className="ucp-lead mt-6 max-w-lg text-body">{tr('People used to go shopping. Now they ask. We make sure that every shop in Vietnam with something worth buying is there when they do.', 'Mọi người từng đi mua sắm. Giờ họ hỏi. Chúng tôi giúp mọi cửa hàng Việt Nam có món đáng mua luôn có mặt khi họ hỏi.')}</p>
                <div className="mt-8 flex flex-wrap gap-3"><AddShop privacyHref={privacyHref} />{call}</div>
              </div>
              <div className="relative mx-auto w-full max-w-xl px-6 pb-12 lg:py-12" aria-hidden>
                <div className="ucp-pop"><Render name="mission-shop" cssWidth="(min-width: 1024px) 560px, 86vw" className="ucp-float-m ucp-loop block" /></div>
                <div className="ucp-pop absolute top-4 left-4 w-1/5"><Render name="mission-b1" cssWidth="120px" className="ucp-drift-b ucp-loop block" /></div>
                <div className="ucp-pop absolute top-0 right-6 w-1/5"><Render name="mission-b2" cssWidth="120px" className="ucp-drift-b ucp-drift-2 ucp-loop block" /></div>
                <div className="ucp-pop absolute right-0 bottom-10 w-1/6"><Render name="mission-b3" cssWidth="100px" className="ucp-drift-b ucp-drift-3 ucp-loop block" /></div>
              </div>
            </div>
          </div>
        </section>
      </main>

      {/* ── Footer, over a dotted map of Vietnam ─────────────────────────── */}
      <footer className="ucp-rule relative z-10 overflow-hidden border-t">
        <div className="pointer-events-none absolute -right-16 -bottom-40 w-72 opacity-25 sm:right-0 sm:w-80" aria-hidden>
          <img src="/ucp/vietnam-dots.svg" width={623} height={754} alt="" loading="lazy" className="block h-auto w-full" />
          {CITIES.map(([left, top]) => <span key={left} className="absolute size-2.5 rounded-full bg-brand" style={{ left: `${left}%`, top: `${top}%`, transform: 'translate(-50%, -50%)' }} />)}
        </div>
        <div className="ucp-wrap relative py-14">
          <div className="grid gap-10 px-6 sm:px-8 md:grid-cols-[1.4fr_1fr_1fr_1fr]">
            <div>
              <p className="text-t-h2 font-bold text-brand">{SITE}</p>
              <p className="mt-2 text-sm text-body">{tr('Agentic commerce for Vietnamese SMEs', 'Thương mại AI cho SME Việt Nam')}</p>
            </div>
            <FootCol title={tr('Product', 'Sản phẩm')} links={[['#how', tr('How it works', 'Cách hoạt động')], ['#products', tr('Features', 'Tính năng')], ['#pricing', tr('Pricing', 'Chi phí')]]} />
            <FootCol title={tr('Developers', 'Lập trình viên')} links={[[`${apex}/developers`, tr('Docs', 'Tài liệu')], ['#api', tr('Connect over MCP', 'Kết nối qua MCP')], [apex || '/', tr('Marketplace', 'Sàn')]]} />
            <FootCol title={tr('Legal', 'Pháp lý')} links={[[`${apex}/regulations`, tr('Regulations', 'Quy chế')], [`${apex}/privacy`, tr('Privacy', 'Quyền riêng tư')], [`${apex}/terms`, tr('Terms', 'Điều khoản')]]} />
          </div>
          <div className="ucp-rule mt-14 border-t px-6 pt-6 text-t-meta text-body sm:px-8">
            <p>{operatorLine()}</p>
            {COMPANY.registered ? <p className="mt-1">{fill(tr('Business registration no. {erc}', 'Mã số doanh nghiệp {erc}'), 'erc', COMPANY.erc)}</p> : null}
            <p className="mt-3 max-w-3xl text-muted-foreground">{tr('Scores from each scorer’s public page. Product names belong to their owners; eno is not affiliated with or endorsed by them.', 'Điểm lấy từ trang công khai của từng đơn vị chấm. Tên sản phẩm thuộc về chủ sở hữu; eno không liên kết hay được họ bảo trợ.')}</p>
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
const DOT = '·'
const LIVE: [AiMarkKey, string, 'app' | 'dir' | 'reg' | 'ext'][] = [['chatgpt', 'ChatGPT', 'app'], ['claude', 'Claude', 'dir'], ['modelcontextprotocol', 'MCP Registry', 'reg'], ['googlegemini', 'Gemini CLI', 'ext']]
const REGISTRY_NAME = 'vn.eno/commerce'
// The clients that connect to any MCP server (the logo row and the distribution card). ChatGPT by name only (no mark).
// Tailwind's `sm` breakpoint (40rem): the hero shows its desktop layers from here up and the phone picture below it.
// eno reaches Gemini through Gemini CLI (MCP), not the Gemini app: the row names the one that connects.
const GEMINI_CLI = 'Gemini CLI'
const PHONE_ONLY = '(max-width: 39.99rem)'
const NOT_PHONE = '(min-width: 40rem)'
const ROW_MARKS: AiMarkKey[] = ['chatgpt', 'claude', 'googlegemini', 'cursor', 'githubcopilot', 'windsurf', 'modelcontextprotocol']
// Only apps that connect to eno today: ChatGPT (eno's app), Claude (connector), and the MCP clients (Gemini CLI, Cursor, Copilot).
const GRID_MARKS: AiMarkKey[] = ['chatgpt', 'claude', 'googlegemini', 'cursor', 'githubcopilot', 'modelcontextprotocol']
const STANDARDS = 'MCP · UCP · llms.txt'
const LANG_COUNT = '23'
const FEE = '1%'
const MCP_PATH = 'eno.vn/api/mcp'
// The run-your-shop chat: real tool names on eno's MCP server (code, not copy).
const ENO_TOOL = 'eno · '
const T_UPDATE = 'update_listing'
const T_CONVERSATIONS = 'list_conversations'
const T_SEND = 'send_message'
// Where a shop can run itself today: eno's ChatGPT app, the Claude connector, Gemini CLI, and any MCP client.
const MANAGE_IN: AiMarkKey[] = ['chatgpt', 'claude', 'googlegemini', 'modelcontextprotocol']
// The search card's two results: model names, not copy.
const RESULTS: [string, number][] = [['Honda Vision 2022', 3500000], ['Yamaha Janus', 3200000]]
// The translated-chat card shows one real pair of languages on purpose (English in, Vietnamese out), so it is not translated.
const LANG_EN = 'EN'
const LANG_VI = 'VI'
const DEMO_EN = 'Hi! Is the scooter still free for December?'
const DEMO_VI = 'Chào bạn! Xe còn trống tháng 12 không?'
const DEMO_REPLY_VI = 'Còn bạn nhé, 3,5 triệu một tháng.'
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
// path with offset-path — keep the two in step.
const MAP_ROUTE = 'M30 92 H118 V62 H214 V40 H262'
const MAP_AVENUE = 'M-10 168 L330 -6'
const MAP_RIVER = 'M-20 122 C60 104 120 126 190 112 S290 84 340 96'
// A map pin (teardrop) with its point on the route's end, (262, 40).
const MAP_PIN = 'M262 12 a11 11 0 0 1 11 11 c0 8 -11 17 -11 17 s-11 -9 -11 -17 a11 11 0 0 1 11 -11 z'
// The distribution tree: from the shop pill down, across, and down to the three columns of tiles (viewBox 288×34).
const TREE = 'M144 0 V14 M144 14 H48 M144 14 H240 M48 14 V34 M144 14 V34 M240 14 V34' // every stroke runs away from the shop, so the dashes flow outward
// Illustration photos for the sample search (generated, no brands) and the delivery card.
const RESULT_THUMBS = ['/ucp/photo/scooter-blue-160.webp', '/ucp/photo/scooter-cream-160.webp']
const PARCEL_THUMB = '/ucp/photo/parcel-coffee-160.webp'
// The operator as /about and /contact name it (src/lib/site-legal.ts), never a second copy here. The year per render, not per process.
const operatorLine = () => (COMPANY.registered ? `© ${new Date().getFullYear()} ${COMPANY.nameEn} · ${COMPANY.address}` : `© ${new Date().getFullYear()} eno.vn`)
// The public phone, only when it is a real Vietnamese number (an unregistered operator's reads "đang cập nhật").
const PHONE = COMPANY.registered && /^0\d{9}$/.test(COMPANY.phone) ? { tel: `+84${COMPANY.phone.slice(1)}`, shown: COMPANY.phone.replace(/^(\d{4})(\d{3})(\d{3})$/, '$1 $2 $3') } : null
// Hanoi, Da Nang, Ho Chi Minh City on public/ucp/vietnam-dots.svg (printed by scripts/ucp/vietnam-map.mjs).
const CITIES: [number, number][] = [[29.25, 16.36], [46.81, 48.06], [35.55, 81.61]]

/** The H1 template split around its pressed word; a translation that lost `{press}` puts the word at the end. */
function splitPress(t: string): [string, string] {
  if (!t.includes('{press}')) return [`${t} `, '']
  const [a, b = ''] = t.split('{press}')
  return [a, b]
}

// Brand colours for the distribution tiles (owner 12-09: "add more colors"), from simple-icons; the rest stay in ink, as siml's do.
const MARK_FILL: Partial<Record<AiMarkKey, string>> = { claude: '#d97757', googlegemini: 'url(#ucp-gemini)' }

function Mark({ k, big = false, color = false }: { k: AiMarkKey; big?: boolean; color?: boolean }) {
  const m = AI_MARKS[k]
  const size = big ? 'size-7' : 'size-4'
  const fillWith = (color && MARK_FILL[k]) || 'currentColor'
  if (m.path) return (
    <svg viewBox="0 0 24 24" className={`${size} shrink-0`} aria-hidden focusable="false">
      {fillWith.startsWith('url(') ? <defs><linearGradient id="ucp-gemini" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stopColor="#4285f4" /><stop offset="1" stopColor="#8e75b2" /></linearGradient></defs> : null}
      <path d={m.path} fill={fillWith} />
    </svg>
  )
  // No mark for this product (see ai-marks.ts): a plain chat glyph keeps the row even.
  return <MessageCircle className={`${size} shrink-0`} aria-hidden />
}

function Door({ href, kicker, title, body, go }: { href: string; kicker: string; title: string; body: string; go: string }) {
  return (
    <a href={href} className="ucp-card ucp-door ucp-rise group flex flex-col p-7 sm:p-9">
      <span className="text-sm text-body">{kicker}</span>
      <span className="ucp-h3 mt-5 max-w-md text-ink">{title}</span>
      <span className="mt-5 max-w-xl text-base text-body">{body}</span>
      <span className="mt-7 inline-flex items-center gap-1.5 font-bold text-ink">{go}<ArrowRight className="size-4 transition-transform group-hover:translate-x-0.5" aria-hidden /></span>
    </a>
  )
}

function Score({ s, label, note }: { s: AgentScore; label: string; note: string }) {
  return (
    // The whole block is the link (stretched over it), so the <dl> keeps only <div>/<dt>/<dd> children.
    <div className="group relative flex flex-col">
      <dt className="order-2 mt-1 text-sm font-bold text-ink">
        <a href={s.href} target="_blank" rel="noopener" className="inline-flex items-center gap-1 after:absolute after:inset-0">{label}<ArrowUpRight className="size-3.5 opacity-60 transition-opacity group-hover:opacity-100" aria-hidden /></a>
      </dt>
      <dd className="order-1 text-t-figure font-bold text-brand">{outOf(s)}</dd>
      <dd className="order-3 mt-0.5 text-t-meta text-muted-foreground">{note}</dd>
    </div>
  )
}

const outOf = (s: AgentScore) => [s.score, s.max].join('/')

/** `tag` labels a drawn sample (figures, a chat, a route) "Illustration" on its face, so no made-up number reads as eno's. */
function Feature({ title, body, soon, tag, children }: { title: string; body: string; soon?: string; tag?: string; children: React.ReactNode }) {
  return (
    <div className="ucp-card ucp-rise flex flex-col overflow-hidden">
      <div className="relative flex h-84 items-center justify-center px-6 pt-12">
        {tag ? <span className="absolute top-4 right-4 rounded-full bg-tint px-2.5 py-1 text-t-meta text-body">{tag}</span> : null}
        <div className="flex w-full items-center justify-center" aria-hidden><InView className="flex w-full items-center justify-center">{children}</InView></div>
      </div>
      <div className="px-6 pt-4 pb-7 sm:px-7">
        <h3 className="ucp-h4 flex items-center gap-3 text-ink">{title}{soon ? <span className="rounded-full border border-border bg-card px-2.5 py-0.5 text-t-meta font-normal tracking-normal text-body">{soon}</span> : null}</h3>
        <p className="mt-2.5 text-base text-body">{body}</p>
      </div>
    </div>
  )
}

function ChatLine({ side, lang, text, soft = false, d }: { side: 'me' | 'them'; lang: string; text: string; soft?: boolean; d?: string }) {
  return (
    <div className={`flex items-end gap-2 ${side === 'me' ? 'flex-row-reverse' : ''} ${d ? 'ucp-seq' : ''}`} style={d ? ({ '--d': d } as React.CSSProperties) : undefined}>
      <span className="mb-1 rounded-full border border-border bg-card px-1.5 text-t-meta text-muted-foreground">{lang}</span>
      <p className={`max-w-[80%] rounded-2xl px-3.5 py-2 text-sm ${side === 'me' ? 'rounded-br-md bg-brand text-primary-foreground' : soft ? 'rounded-bl-md border border-dashed border-brand bg-card text-ink' : 'rounded-bl-md bg-card text-ink shadow-sm'}`}>{text}</p>
    </div>
  )
}

/** A small illustration photo (generated for this page: no brands, no people), in a tinted rounded square. */
function Thumb({ src, small = false }: { src: string; small?: boolean }) {
  const box = small ? 'size-8' : 'size-11'
  return <img src={src} alt="" width={160} height={160} loading="lazy" decoding="async" className={`${box} shrink-0 rounded-lg bg-tint object-cover`} />
}

function Price({ kicker, big, lead, rest, rows, note, cta, border = false }: { kicker: string; big: string; lead: string; rest: string; rows: [string, string][]; note?: string; cta: React.ReactNode; border?: boolean }) {
  return (
    <div className={`ucp-rule flex flex-col px-6 py-12 sm:px-8 ${border ? 'border-t md:border-t-0 md:border-l' : ''}`}>
      <p className="text-base font-bold text-ink">{kicker}</p>
      <p className="ucp-figure mt-8 text-ink">{big}</p>
      <p className="ucp-lead mt-6 max-w-md text-body"><span className="font-bold text-ink">{lead}</span> {rest}</p>
      <dl className="mt-8 flex-1">
        {rows.map(([k, v]) => (
          <div key={k} className="ucp-rule flex items-baseline justify-between gap-6 border-t py-3.5 last:border-b">
            <dt className="text-base text-muted-foreground">{k}</dt>
            <dd className="text-right text-base font-bold text-ink">{v}</dd>
          </div>
        ))}
      </dl>
      {note ? <p className="mt-4 text-t-meta text-muted-foreground">{note}</p> : null}
      <div className="mt-8">{cta}</div>
    </div>
  )
}

function FootCol({ title, links }: { title: string; links: [string, string][] }) {
  return (
    <div>
      <p className="text-sm text-muted-foreground">{title}</p>
      <ul className="mt-4 space-y-3">{links.map(([href, label]) => <li key={href}><a href={href} className="text-base text-ink hover:underline">{label}</a></li>)}</ul>
    </div>
  )
}
