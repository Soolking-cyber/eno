import type { Metadata } from 'next'
import '@/components/ucp/ucp.css'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { folderText } from '@/lib/i18n/folder-copy'
import { LIVE_FOLDERS, hreflangOf, languageOfSegment, type RenderLang } from '@/lib/lang-pinned'
import { loadSiteFacts } from '@/lib/site-facts'
import { loadAgentScores, type AgentScore } from '@/lib/ucp-scores'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { apexOrigin } from '@/lib/teachers/host'
import { ucpUrl } from '@/lib/ucp-host'
import { organizationId, pageShare } from '@/lib/site-identity'
import { COMPANY } from '@/lib/site-legal'
import { Button } from '@/components/ui/button'
import { Accordion, AccordionItem, AccordionPanel, AccordionTrigger } from '@/components/ui/accordion'
import { ArrowRight, ArrowUpRight, Check, Code, CreditCard, Phone, Sparkles, Truck } from '@/components/ui/icons'
import { IntakeForm } from '@/components/ucp/intake-form'
import { AgentDemo } from '@/components/ucp/agent-demo'
import { Connect } from '@/components/ucp/connect'
import { UcpLangPicker } from '@/components/ucp/lang-picker'
import { Render, type RenderName } from '@/components/ucp/renders'

/**
 * ucp.eno.vn — "eno for business". Owner, 2026-12-09: "become the agentic commerce discovery layer for local SMEs", then "this
 * page need professional glow up … clearly show that we are the agentic discovery layer for Vietnamese businesses, mention
 * manufact leaderboard, ora leaderboard, mcps, plugins … people should feel money … pricing 1% for successful sale, and free
 * until payment is introduced". A shop sends its website, eno imports the catalogue by hand, and every product becomes a page
 * on eno.vn in 23 languages AND an offer AI assistants search (eno's ChatGPT app, Claude connector, MCP, UCP). Served only on
 * ucp.<base> (src/lib/ucp-host.ts; eno.vn/ucp 308s there). Pictures: path traced offline (scripts/ucp/render-pt.mjs).
 *
 * ⛔ ONLY TRUE CLAIMS (plan review, 2026-12-09):
 * - Plain benefits first, for a shop owner who sells on Facebook, Zalo and Shopee; protocols and scores lower down.
 * - Scores are LIVE from each scorer (src/lib/ucp-scores.ts), dated and linked; never a rank (Advertising Law art. 8: no
 *   "nhất / số một / #1").
 * - "Where eno is live" lists only listings that exist today, by their exact names (ChatGPT app published 2026-11-29, Claude's
 *   connectors directory since 2026-11-14, the official MCP Registry, the open-source Gemini CLI extension); nothing "in
 *   review". Product names are their owners'; the footnote says eno is not affiliated with or endorsed by them.
 * - No checkout exists (buyers pay the seller directly): payments and delivery are "Coming soon", methods only, no company
 *   named (no NAPAS, no VietQR brand: "QR bank transfer").
 * - Pricing is the PLANNED fee: 1% of each order paid through eno once payments (with licensed payment partners) launch, set
 *   in eno's Regulations with notice. ⚠️ The Regulations (Quy chế) do not state it yet: that is the owner's / counsel's step
 *   before any fee is charged.
 * - The chat demo is a neutral window, labelled "Illustration" on its face.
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
  const title = tr('eno for business: let ChatGPT and Claude find your products', 'eno cho doanh nghiệp: để ChatGPT và Claude tìm thấy sản phẩm của bạn')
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
  const [facts, scores] = await Promise.all([loadSiteFacts(), loadAgentScores()])
  const money = moneyLocale(code)
  const mcpUrl = `${apex || 'https://eno.vn'}/api/mcp`
  const ucpDiscovery = `${apex || 'https://eno.vn'}/.well-known/ucp`
  const day = (iso: string) => new Intl.DateTimeFormat(hreflangOf(code), { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'Asia/Ho_Chi_Minh' }).format(new Date(iso))
  const addShop = tr('Add my shop', 'Thêm cửa hàng')

  const faqs: [string, string][] = [
    [tr('What do you need from me?', 'Tôi cần gửi gì?'), tr('Your website, Facebook page or online shop link, and an email or phone number. We contact you, confirm the shop is yours and import your products. You approve them before they go live.', 'Website, trang Facebook hoặc link gian hàng, cùng email hoặc số điện thoại. Chúng tôi liên hệ, xác nhận cửa hàng là của bạn rồi nhập sản phẩm. Bạn duyệt trước khi tin được đăng.')],
    [tr('Do I have to stop selling on Facebook or Shopee?', 'Tôi có phải ngừng bán trên Facebook hay Shopee không?'), tr('No. eno is one more channel. Keep your shop, your page and your marketplaces exactly as they are.', 'Không. eno là thêm một kênh. Cửa hàng, trang và các sàn của bạn vẫn giữ nguyên.')],
    [tr('Which AI assistants can find my products?', 'Trợ lý AI nào tìm được sản phẩm của tôi?'), tr('eno has a published app in ChatGPT and is listed in Claude’s connectors directory. Any app that connects to an MCP server or reads a UCP catalog can search eno too, such as Cursor and Gemini CLI. What an assistant shows is its own choice.', 'eno có ứng dụng đã xuất bản trên ChatGPT và có trong danh mục connectors của Claude. Mọi ứng dụng kết nối được với máy chủ MCP hoặc đọc danh mục UCP cũng tìm được trên eno, như Cursor và Gemini CLI. Hiển thị gì là lựa chọn của trợ lý.')],
    [tr('Can buyers pay through eno?', 'Người mua có thanh toán qua eno được không?'), tr('Not yet. Buyers message you on eno, in their language and yours, and pay you directly. Payments through eno, with licensed payment partners, and delivery are coming.', 'Chưa. Người mua nhắn tin với bạn trên eno, mỗi bên dùng ngôn ngữ của mình, và thanh toán trực tiếp cho bạn. Thanh toán qua eno, cùng đối tác thanh toán được cấp phép, và giao hàng sắp ra mắt.')],
    [tr('What does it cost?', 'Chi phí bao nhiêu?'), tr('Nothing today: import, listings, translation, AI discovery and chat are free. When payments through eno launch, the planned fee is 1% of each order paid through eno. It will be set in eno’s Regulations, with notice before it applies. Orders paid to you directly stay free.', 'Hiện tại không mất phí: nhập sản phẩm, đăng tin, dịch, hiển thị với AI và nhắn tin đều miễn phí. Khi thanh toán qua eno ra mắt, mức phí dự kiến là 1% trên mỗi đơn thanh toán qua eno. Mức phí sẽ được quy định trong Quy chế của eno và thông báo trước khi áp dụng. Đơn người mua trả trực tiếp cho bạn vẫn miễn phí.')],
    [tr('Who controls my listings?', 'Ai quản lý tin đăng của tôi?'), tr('You do. You can edit, pause or remove any listing at any time from your eno account.', 'Bạn. Bạn có thể sửa, tạm ẩn hoặc xoá bất kỳ tin nào, bất cứ lúc nào, trong tài khoản eno.')],
  ]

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
    {
      '@context': 'https://schema.org',
      '@type': 'FAQPage',
      mainEntity: faqs.map(([q, a]) => ({ '@type': 'Question', name: q, acceptedAnswer: { '@type': 'Answer', text: a } })),
    },
  ]

  const nav: [string, string][] = [['#how', tr('How it works', 'Cách hoạt động')], ['#ai', tr('For AI apps', 'Cho ứng dụng AI')], ['#pricing', tr('Pricing', 'Chi phí')], ['#faq', tr('FAQ', 'Hỏi đáp')]]
  const H2 = 'ucp-h2 font-bold'
  const EYEBROW = 'text-sm font-bold text-brand'
  const call = PHONE ? (
    <a href={`tel:${PHONE.tel}`} className="inline-flex items-center gap-1.5 font-bold underline-offset-4 hover:underline">
      <Phone className="size-4" aria-hidden />{PHONE.shown}
    </a>
  ) : null

  return (
    <div className="ucp-page flex min-h-page flex-col bg-background text-ink">
      {jsonLd.map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}

      <header className="ucp-header sticky top-0 z-40 text-primary-foreground">
        <div className="mx-auto flex h-16 max-w-7xl items-center gap-4 px-4 sm:px-6">
          <a href={apex || '/'} className="flex items-baseline gap-1.5" aria-label={tr('eno.vn home', 'Trang chủ eno.vn')}>
            <span className="text-t-h2 font-bold">eno</span>
            <span className="ucp-muted text-sm font-bold">{tr('for business', 'cho doanh nghiệp')}</span>
          </a>
          <nav className="ml-6 hidden items-center gap-1 md:flex" aria-label={tr('Sections', 'Các phần')}>
            {nav.map(([href, label]) => <a key={href} href={href} className="ucp-muted rounded-full px-3 py-2 text-sm hover:bg-primary-foreground/10 hover:text-primary-foreground">{label}</a>)}
          </nav>
          <div className="ml-auto flex items-center gap-2">
            <UcpLangPicker tone="dark" />
            <Button asChild variant="cta" size="sm" className="hidden sm:inline-flex"><a href="#start">{addShop}</a></Button>
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1} className="flex-1">
        {/* ── Hero ─────────────────────────────────────────────────────────── */}
        <section className="ucp-dark ucp-glow relative -mt-16 overflow-hidden pt-16">
          <div className="ucp-grid pointer-events-none absolute inset-0" aria-hidden />
          <div className="relative mx-auto grid max-w-7xl items-center gap-10 px-4 pt-12 pb-16 sm:px-6 lg:grid-cols-[1.05fr_0.95fr] lg:gap-6 lg:pt-20 lg:pb-24">
            <div>
              <p className="ucp-glass inline-flex items-center gap-2 rounded-full px-3.5 py-1.5 text-t-meta">
                <Sparkles className="size-3.5 text-brand-light" aria-hidden />
                {tr('Agentic commerce for Vietnamese businesses', 'Thương mại AI cho doanh nghiệp Việt')}
              </p>
              <h1 className="h-display ucp-hero-title mt-6">
                {highlight(tr('Let {ai} find your products', 'Để {ai} tìm thấy sản phẩm của bạn'), tr('ChatGPT and Claude', 'ChatGPT và Claude'))}
              </h1>
              <p className="ucp-lead ucp-muted mt-6 max-w-xl">
                {tr('eno is the AI discovery layer for Vietnamese businesses. Send us your website: we import your products for free, list them on eno.vn in 23 languages and make them findable by AI assistants.', 'eno là lớp khám phá AI cho doanh nghiệp Việt. Gửi website cho chúng tôi: chúng tôi nhập sản phẩm miễn phí, đăng trên eno.vn bằng 23 ngôn ngữ và giúp trợ lý AI tìm thấy.')}
              </p>
              <div className="mt-8 max-w-2xl rounded-3xl bg-card p-3 text-ink shadow-2xl sm:p-4">
                <IntakeForm privacyHref={`${apex}/privacy`} />
              </div>
              <p className="ucp-muted mt-5 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
                {call ? <>{tr('Free. No card. Prefer to talk? Call', 'Miễn phí. Không cần thẻ. Muốn trao đổi trực tiếp? Gọi')} {call}</> : tr('Free. No card.', 'Miễn phí. Không cần thẻ.')}
              </p>
              <p className="ucp-faint mt-2 text-t-meta">{tr('Keep selling on Facebook, Zalo and Shopee. eno adds a channel and replaces none.', 'Vẫn bán trên Facebook, Zalo và Shopee. eno thêm một kênh, không thay thế kênh nào.')}</p>
            </div>
            <div className="ucp-drift mx-auto w-full max-w-md lg:max-w-none" aria-hidden>
              <Render name="layer" cssWidth="(min-width: 1024px) 600px, 90vw" priority />
            </div>
          </div>

          {/* ── Proof: live scores, live counts, where eno is listed ───────── */}
          <div className="relative mx-auto max-w-7xl px-4 pb-16 sm:px-6 lg:pb-20" id="proof">
            <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4">
              <Score s={scores.ora} label={tr('ORA agent-readiness', 'Điểm sẵn sàng cho AI của ORA')} note={`${scores.ora.grade ? `${scores.ora.grade} · ` : ''}${fill(tr('checked {date}', 'kiểm tra {date}'), 'date', day(scores.ora.checkedAt))}`} />
              <Score s={scores.manufact} label={tr('Manufact MCP quality', 'Chất lượng MCP theo Manufact')} note={fill(tr('checked {date}', 'kiểm tra {date}'), 'date', day(scores.manufact.checkedAt))} />
              {facts ? <Fact big={formatInteger(facts.live, money)} label={tr('live listings on eno.vn', 'tin đang hiển thị trên eno.vn')} /> : null}
              <Fact big={LANG_COUNT} label={tr('languages, with translated chat', 'ngôn ngữ, có dịch tin nhắn')} />
            </dl>
            <div className="mt-8 flex flex-wrap items-center gap-2.5">
              <span className="ucp-faint mr-1 text-sm">{tr('Where eno is live', 'eno đang có mặt')}</span>
              {[
                [LIVE[0], tr('app, published', 'ứng dụng đã xuất bản')],
                [LIVE[1], tr('connectors directory', 'danh mục connectors')],
                [LIVE[2], REGISTRY_NAME],
                [LIVE[3], tr('open-source extension', 'tiện ích mã nguồn mở')],
              ].map(([name, what]) => (
                <span key={name} className="ucp-glass inline-flex items-center gap-2 rounded-full py-1.5 pr-3.5 pl-2 text-sm">
                  <span className="flex size-5 items-center justify-center rounded-full bg-success text-success-foreground"><Check className="size-3" aria-hidden /></span>
                  <span className="font-bold">{name}</span>
                  <span className="ucp-muted">{what}</span>
                </span>
              ))}
            </div>
            <p className="ucp-faint mt-4 max-w-3xl text-t-meta">{tr('Scores from each scorer’s public page. Product names belong to their owners; eno is not affiliated with or endorsed by them.', 'Điểm lấy từ trang công khai của từng đơn vị chấm. Tên sản phẩm thuộc về chủ sở hữu; eno không liên kết hay được họ bảo trợ.')}</p>
          </div>
        </section>

        {/* ── How it works ─────────────────────────────────────────────────── */}
        <section className="mx-auto max-w-7xl px-4 py-20 sm:px-6 lg:py-28" id="how">
          <p className={`${EYEBROW} text-center`}>{tr('How it works', 'Cách hoạt động')}</p>
          <h2 className={`${H2} mx-auto mt-3 max-w-3xl text-center text-ink`}>{tr('You send a link. eno does the rest.', 'Bạn gửi một đường link. eno lo phần còn lại.')}</h2>
          <div className="relative mt-14">
            <div className="ucp-flow-line absolute top-24 right-[16%] left-[16%] hidden h-0.5 rounded-full md:block" aria-hidden />
            <ol className="relative grid gap-10 md:grid-cols-3 md:gap-6">
              {([
                ['flow-shop', tr('Send your shop', 'Gửi cửa hàng của bạn'), tr('A website, a Facebook page, or a Shopee or Lazada shop. Or call us.', 'Website, trang Facebook, hoặc gian hàng Shopee, Lazada. Hoặc gọi cho chúng tôi.')],
                ['flow-layer', tr('We build your AI-ready catalogue', 'Chúng tôi dựng danh mục sẵn sàng cho AI'), tr('We import your products by hand, translate them into 23 languages and structure them for AI. You approve before anything goes live.', 'Chúng tôi nhập sản phẩm thủ công, dịch sang 23 ngôn ngữ và chuẩn hoá cho AI. Bạn duyệt trước khi tin được đăng.')],
                ['flow-agents', tr('Buyers and AI find you', 'Người mua và AI tìm thấy bạn'), tr('People ask ChatGPT, Claude and other assistants. Assistants that use eno search your products, and buyers message you directly.', 'Mọi người hỏi ChatGPT, Claude và các trợ lý khác. Trợ lý dùng eno tìm trong sản phẩm của bạn, người mua nhắn tin trực tiếp cho bạn.')],
              ] as [RenderName, string, string][]).map(([pic, title, body], i) => (
                <li key={pic} className="ucp-rise flex flex-col items-center text-center">
                  <div className="flex h-48 w-56 items-center justify-center" aria-hidden><Render name={pic} cssWidth="224px" fit className="block size-full" /></div>
                  <span className="mt-4 flex size-8 items-center justify-center rounded-full bg-brand text-sm font-bold text-primary-foreground">{i + 1}</span>
                  <h3 className="mt-3 text-t-h3 text-ink">{title}</h3>
                  <p className="mt-2 max-w-xs text-base text-body">{body}</p>
                </li>
              ))}
            </ol>
          </div>
        </section>

        {/* ── Demo ─────────────────────────────────────────────────────────── */}
        <section className="bg-tint">
          <div className="mx-auto max-w-7xl px-4 py-20 sm:px-6 lg:py-28">
            <p className={EYEBROW}>{tr('See it work', 'Xem cách hoạt động')}</p>
            <h2 className={`${H2} mt-3 max-w-3xl text-ink`}>{tr('Someone asks. Your shop answers.', 'Có người hỏi. Cửa hàng của bạn trả lời.')}</h2>
            <p className="ucp-lead mt-4 max-w-2xl text-body">{tr('Every day people ask AI assistants for things in Vietnam. An assistant connected to eno searches real listings and sends the buyer to the seller.', 'Mỗi ngày mọi người hỏi trợ lý AI về hàng hoá và dịch vụ ở Việt Nam. Trợ lý kết nối với eno tìm trong tin đăng thật và đưa người mua đến người bán.')}</p>
            <div className="mt-12"><AgentDemo apex={apex} /></div>
          </div>
        </section>

        {/* ── For AI apps ──────────────────────────────────────────────────── */}
        <section className="mx-auto max-w-7xl px-4 py-20 sm:px-6 lg:py-28" id="ai">
          <div className="grid items-center gap-12 lg:grid-cols-2">
            <div>
              <p className={EYEBROW}>{tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}</p>
              <h2 className={`${H2} mt-3 text-ink`}>{tr('Vietnam’s local shops, one line away', 'Cửa hàng địa phương Việt Nam, chỉ cách một dòng lệnh')}</h2>
              <p className="ucp-lead mt-4 text-body">{tr('An open MCP server and a UCP catalog, live today. Search needs no key; selling tools sign in with OAuth.', 'Máy chủ MCP mở và danh mục UCP, đang hoạt động. Tìm kiếm không cần khoá; công cụ bán hàng đăng nhập bằng OAuth.')}</p>
              <div className="mt-6 flex flex-wrap gap-2">
                {STANDARDS.map((s) => <span key={s} className="rounded-full border border-border bg-card px-3 py-1.5 font-mono text-t-meta text-ink">{s}</span>)}
              </div>
              <p className="mt-6 text-sm text-body">{fill(tr('Works with any MCP client, such as {apps}.', 'Dùng được với mọi ứng dụng MCP, như {apps}.'), 'apps', CLIENTS.join(', '))}</p>
              <div className="mt-8 flex flex-wrap gap-3">
                <Button asChild variant="outline"><a href={`${apex}/developers`}><Code className="size-4" />{tr('Read the docs', 'Xem tài liệu')}</a></Button>
                <Button asChild variant="ghost"><a href={scores.manufact.href} target="_blank" rel="noopener">{tr('Manufact report', 'Báo cáo Manufact')}<ArrowUpRight className="size-4" /></a></Button>
              </div>
            </div>
            <Connect mcpUrl={mcpUrl} ucpUrl={ucpDiscovery} />
          </div>
        </section>

        {/* ── Payments and delivery ────────────────────────────────────────── */}
        <section className="bg-tint">
          <div className="mx-auto max-w-7xl px-4 py-20 sm:px-6 lg:py-28">
            <p className={EYEBROW}>{tr('Coming soon', 'Sắp ra mắt')}</p>
            <h2 className={`${H2} mt-3 max-w-3xl text-ink`}>{tr('Payments and delivery, built for Vietnam', 'Thanh toán và giao hàng, thiết kế cho Việt Nam')}</h2>
            <p className="ucp-lead mt-4 max-w-2xl text-body">{tr('Today buyers message you and pay you directly. Next: checkout and delivery inside eno.', 'Hiện tại người mua nhắn tin và thanh toán trực tiếp cho bạn. Sắp tới: thanh toán và giao hàng ngay trên eno.')}</p>
            <div className="mt-12 grid gap-5 md:grid-cols-2">
              <Rail
                pics={['qr', 'phone']}
                icon={<CreditCard className="size-5" />}
                title={tr('Payments', 'Thanh toán')}
                body={tr('Checkout inside eno, through licensed payment partners.', 'Thanh toán ngay trên eno, qua đối tác thanh toán được cấp phép.')}
                chips={[tr('QR bank transfer', 'Chuyển khoản QR'), tr('E-wallets', 'Ví điện tử'), tr('Cards', 'Thẻ')]}
                soon={tr('Coming soon', 'Sắp có')}
              />
              <Rail
                pics={['truck', 'parcel']}
                icon={<Truck className="size-5" />}
                title={tr('Delivery', 'Giao hàng')}
                body={tr('Book a Vietnamese courier from the order.', 'Đặt đơn vị vận chuyển Việt Nam ngay từ đơn hàng.')}
                chips={[tr('Same-day in the city', 'Giao trong ngày nội thành'), tr('Nationwide', 'Toàn quốc'), tr('Cash on delivery', 'Thu hộ (COD)')]}
                soon={tr('Coming soon', 'Sắp có')}
              />
            </div>
          </div>
        </section>

        {/* ── Pricing ──────────────────────────────────────────────────────── */}
        <section className="mx-auto max-w-7xl px-4 py-20 sm:px-6 lg:py-28" id="pricing">
          <p className={`${EYEBROW} text-center`}>{tr('Pricing', 'Chi phí')}</p>
          <h2 className={`${H2} mx-auto mt-3 max-w-3xl text-center text-ink`}>{tr('Free until payments launch', 'Miễn phí cho đến khi có thanh toán')}</h2>
          <div className="mx-auto mt-12 grid max-w-5xl overflow-hidden rounded-3xl border border-border shadow-xl md:grid-cols-2">
            <div className="flex flex-col bg-card p-7 sm:p-10">
              <p className="text-sm font-bold text-brand">{tr('Today', 'Hiện tại')}</p>
              <p className="mt-3 flex items-baseline gap-2"><span className="ucp-figure font-bold text-ink">{formatMoneyFull(0, '₫', money)}</span><span className="text-sm text-body">{tr('no monthly fee', 'không phí hàng tháng')}</span></p>
              <Ticks items={[tr('Hand import of your catalogue', 'Nhập danh mục thủ công'), tr('Listings in 23 languages', 'Tin đăng bằng 23 ngôn ngữ'), tr('Found by AI assistants', 'Trợ lý AI tìm thấy'), tr('Translated chat with buyers', 'Nhắn tin có dịch với người mua')]} />
              <div className="mt-8"><Button asChild variant="cta" className="w-full"><a href="#start">{addShop}</a></Button></div>
            </div>
            <div className="ucp-dark ucp-glow flex flex-col p-7 sm:p-10">
              <p className="text-sm font-bold text-brand-light">{tr('Planned, when payments through eno launch', 'Dự kiến, khi thanh toán qua eno ra mắt')}</p>
              <p className="mt-3 flex items-baseline gap-2"><span className="ucp-figure font-bold">{FEE}</span><span className="ucp-muted text-sm">{tr('of each order paid through eno', 'trên mỗi đơn thanh toán qua eno')}</span></p>
              <Ticks dark items={[tr('Nothing on listings, imports or chat', 'Không thu phí đăng tin, nhập sản phẩm hay nhắn tin'), tr('Orders paid to you directly stay free', 'Đơn người mua trả trực tiếp cho bạn vẫn miễn phí'), tr('Through licensed payment partners', 'Qua đối tác thanh toán được cấp phép'), tr('Will be set in eno’s Regulations, with notice before it applies', 'Sẽ được quy định trong Quy chế của eno, thông báo trước khi áp dụng')]} />
            </div>
          </div>
          <p className="mt-6 text-center text-sm text-body">{tr('AI apps and developers connect for free.', 'Ứng dụng AI và lập trình viên kết nối miễn phí.')}</p>
        </section>

        {/* ── FAQ ──────────────────────────────────────────────────────────── */}
        <section className="bg-tint" id="faq">
          <div className="mx-auto max-w-3xl px-4 py-20 sm:px-6 lg:py-28">
            <h2 className={`${H2} text-center text-ink`}>{tr('Questions', 'Câu hỏi thường gặp')}</h2>
            <Accordion className="mt-10 rounded-3xl border border-border bg-card px-5 sm:px-7">
              {faqs.map(([q, a], i) => (
                <AccordionItem key={i} value={i}>
                  <AccordionTrigger className="text-left text-base font-bold text-ink">{q}</AccordionTrigger>
                  <AccordionPanel className="text-base text-body">{a}</AccordionPanel>
                </AccordionItem>
              ))}
            </Accordion>
          </div>
        </section>

        {/* ── Close: mission + map ─────────────────────────────────────────── */}
        <section className="ucp-dark ucp-glow relative overflow-hidden">
          <div className="ucp-grid pointer-events-none absolute inset-0" aria-hidden />
          <div className="relative mx-auto grid max-w-7xl items-center gap-10 px-4 py-20 sm:px-6 lg:grid-cols-[1.2fr_0.8fr] lg:py-28">
            <div>
              <h2 className={H2}>{tr('Every local shop in Vietnam, findable in any language', 'Mọi cửa hàng địa phương tại Việt Nam, ai cũng tìm được, bằng mọi ngôn ngữ')}</h2>
              <p className="ucp-lead ucp-muted mt-4 max-w-xl">{tr('By the people who live here, the people who visit, and the assistants they ask.', 'Bởi người sống ở đây, người đến thăm, và những trợ lý AI mà họ hỏi.')}</p>
              <div className="mt-8 flex flex-wrap items-center gap-x-6 gap-y-3">
                <Button asChild variant="cta" size="lg"><a href="#start">{addShop}<ArrowRight className="size-4" /></a></Button>
                {call ? <span className="ucp-muted text-sm">{call}</span> : null}
              </div>
            </div>
            <div className="relative mx-auto w-full max-w-xs" aria-hidden>
              <img src="/ucp/vietnam-dots.svg" width={623} height={754} alt="" loading="lazy" className="block h-auto w-full" />
              {CITIES.map(([left, top]) => <span key={left} className="ucp-pulse absolute size-3 rounded-full bg-brand-light" style={{ left: `${left}%`, top: `${top}%`, transform: 'translate(-50%, -50%)' }} />)}
            </div>
          </div>
        </section>
      </main>

      <footer className="border-t border-border">
        <div className="mx-auto max-w-7xl px-4 py-8 text-t-meta text-body sm:px-6">
          <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
            <span className="font-bold text-ink">eno.vn</span>
            <a href={apex || '/'} className="hover:text-ink">{tr('Marketplace', 'Sàn')}</a>
            <a href={`${apex}/developers`} className="hover:text-ink">{tr('Developers', 'Lập trình viên')}</a>
            <a href={`${apex}/regulations`} className="hover:text-ink">{tr('Regulations', 'Quy chế')}</a>
            <a href={`${apex}/privacy`} className="hover:text-ink">{tr('Privacy', 'Quyền riêng tư')}</a>
            <a href={`${apex}/terms`} className="hover:text-ink">{tr('Terms', 'Điều khoản')}</a>
          </div>
          <p className="mt-4">{operatorLine()}</p>
          {COMPANY.registered ? <p className="mt-1">{fill(tr('Business registration no. {erc}', 'Mã số doanh nghiệp {erc}'), 'erc', COMPANY.erc)}</p> : null}
        </div>
      </footer>
    </div>
  )
}

// Names, codes and figures (not copy to translate). Why each live listing is claimed: this file's header.
const LIVE = ['ChatGPT', 'Claude', 'MCP Registry', 'Gemini CLI']
const REGISTRY_NAME = 'vn.eno/commerce'
const STANDARDS = ['MCP', 'UCP', 'WebMCP', 'llms.txt', 'schema.org', 'Web Bot Auth']
const CLIENTS = ['Claude', 'ChatGPT', 'Cursor', 'VS Code', 'Windsurf', 'Gemini CLI']
const LANG_COUNT = '23'
const FEE = '1%'
// The operator as /about and /contact name it (src/lib/site-legal.ts), never a second copy here. The year per render, not per process.
const operatorLine = () => (COMPANY.registered ? `© ${new Date().getFullYear()} ${COMPANY.nameEn} · ${COMPANY.address}` : `© ${new Date().getFullYear()} eno.vn`)
// The public phone, only when it is a real Vietnamese number (an unregistered operator's reads "đang cập nhật").
const PHONE = COMPANY.registered && /^0\d{9}$/.test(COMPANY.phone) ? { tel: `+84${COMPANY.phone.slice(1)}`, shown: COMPANY.phone.replace(/^(\d{4})(\d{3})(\d{3})$/, '$1 $2 $3') } : null
// Hanoi, Da Nang, Ho Chi Minh City on public/ucp/vietnam-dots.svg (printed by scripts/ucp/vietnam-map.mjs).
const CITIES: [number, number][] = [[29.25, 16.36], [46.81, 48.06], [35.55, 81.61]]

/** The H1 with its highlighted words: the template's `{ai}` marks where they go in each language's word order. */
function highlight(template: string, words: string) {
  const [before, after = ''] = template.includes('{ai}') ? template.split('{ai}') : [`${template} `, '']
  return (
    <>
      {before}
      <span className="ucp-shine">{words}</span>
      {after}
    </>
  )
}

function Score({ s, label, note }: { s: AgentScore; label: string; note: string }) {
  return (
    // The whole card is the link (stretched over it), so the <dl> keeps only <div>/<dt>/<dd> children.
    <div className="ucp-glass group relative flex flex-col rounded-2xl p-5 transition-colors hover:bg-primary-foreground/10">
      <dt className="ucp-muted order-2 mt-2 text-sm font-bold">
        <a href={s.href} target="_blank" rel="noopener" className="inline-flex items-center gap-1 after:absolute after:inset-0 after:rounded-2xl">{label}<ArrowUpRight className="size-3.5 opacity-60 transition-opacity group-hover:opacity-100" aria-hidden /></a>
      </dt>
      <dd className="ucp-figure order-1 font-bold">{outOf(s)}</dd>
      <dd className="ucp-faint order-3 mt-1 text-t-meta">{note}</dd>
    </div>
  )
}

const outOf = (s: AgentScore) => [s.score, s.max].join('/')

function Fact({ big, label }: { big: string; label: string }) {
  return (
    <div className="ucp-glass flex flex-col rounded-2xl p-5">
      <dt className="ucp-muted order-2 mt-2 text-sm font-bold">{label}</dt>
      <dd className="ucp-figure order-1 font-bold">{big}</dd>
    </div>
  )
}

function Ticks({ items, dark = false }: { items: string[]; dark?: boolean }) {
  return (
    <ul className="mt-7 flex-1 space-y-3 text-base">
      {items.map((t) => (
        <li key={t} className="flex gap-3">
          <span className={`mt-0.5 flex size-5 shrink-0 items-center justify-center rounded-full ${dark ? 'bg-brand-light text-brand-deeper' : 'bg-brand-50 text-brand'}`}><Check className="size-3" aria-hidden /></span>
          <span className={dark ? 'ucp-muted' : 'text-ink'}>{t}</span>
        </li>
      ))}
    </ul>
  )
}

function Rail({ pics, icon, title, body, chips, soon }: { pics: [RenderName, RenderName]; icon: React.ReactNode; title: string; body: string; chips: string[]; soon: string }) {
  return (
    <div className="ucp-rise flex flex-col overflow-hidden rounded-3xl border border-border bg-card">
      <div className="relative flex h-52 items-end justify-center gap-4 bg-gradient-to-b from-brand-50 to-card px-6 pt-6" aria-hidden>
        <div className="h-40 w-36"><Render name={pics[0]} cssWidth="144px" fit className="block size-full" /></div>
        <div className="h-32 w-36"><Render name={pics[1]} cssWidth="144px" fit className="block size-full" /></div>
      </div>
      <div className="flex flex-1 flex-col p-6 sm:p-7">
        <div className="flex items-center gap-3">
          <span className="flex size-10 items-center justify-center rounded-full bg-brand-50 text-brand">{icon}</span>
          <h3 className="text-t-h3 text-ink">{title}</h3>
          <span className="ml-auto rounded-full bg-tint px-2.5 py-1 text-t-meta text-body">{soon}</span>
        </div>
        <p className="mt-3 text-base text-body">{body}</p>
        <div className="mt-5 flex flex-wrap gap-2">{chips.map((c) => <span key={c} className="rounded-full border border-border px-3 py-1 text-t-meta text-ink">{c}</span>)}</div>
      </div>
    </div>
  )
}
