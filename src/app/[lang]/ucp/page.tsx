import type { Metadata } from 'next'
import '@/components/ucp/ucp.css'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { folderText } from '@/lib/i18n/folder-copy'
import { LIVE_FOLDERS, hreflangOf, languageOfSegment, type RenderLang } from '@/lib/lang-pinned'
import { loadSiteFacts } from '@/lib/site-facts'
import { formatInteger, formatMoneyFull, moneyLocale } from '@/lib/vnd'
import { apexOrigin } from '@/lib/teachers/host'
import { ucpUrl } from '@/lib/ucp-host'
import { organizationId, pageShare } from '@/lib/site-identity'
import { COMPANY } from '@/lib/site-legal'
import { Button } from '@/components/ui/button'
import { Accordion, AccordionItem, AccordionPanel, AccordionTrigger } from '@/components/ui/accordion'
import { ArrowRight, Bot, Building2, CreditCard, Languages, MessageCircle, PackageOpen, Search, Store, Truck } from '@/components/ui/icons'
import { IntakeForm } from '@/components/ucp/intake-form'
import { Plaza } from '@/components/ucp/plaza'
import { Connect } from '@/components/ucp/connect'
import { UcpLangPicker } from '@/components/ucp/lang-picker'
import { Render, type RenderName } from '@/components/ucp/renders'

/**
 * ucp.eno.vn — "eno for business" (owner, 2026-12-09: "grand vision is to become the agentic commerce discovery layer for
 * local SMEs … sell it via landing page … in 23 languages"). The page sells the hybrid model: a shop sends its website, eno
 * imports the catalogue by hand, and every product becomes a page people read on eno.vn in 23 languages AND an offer AI
 * assistants can search (MCP, UCP, llms.txt). Served only on ucp.<base> (src/lib/ucp-host.ts; eno.vn/ucp 308s there).
 *
 * ⛔ ONLY TRUE CLAIMS. No checkout exists (buyers pay the seller directly), so payments and delivery are "Coming soon" with no
 * provider named as a partner: methods only (VietQR is the interbank QR standard, which eno's own staff checkout pilot already
 * uses; no switch, wallet or courier company is named — NAPAS was, until the 2026-12-09 gate review); no assistant is said to "recommend" or "rank" anything; live counts come from the catalogue
 * (site-facts.ts), never typed. ⛔ Vietnam's Law on Advertising art. 8: no "best", "#1", "nhất", no named competitor.
 * Structure and kind of motion follow the page the owner pointed at (siml.sh); every word, picture and line of code is eno's.
 *
 * Copy: `tr(en, vi)` below is a local helper (English and Vietnamese written here; the 21 language folders read the
 * Translation rows scripts/gen-ui-strings.mjs harvests from these literal calls and scripts/warm-ui-haiku.ts fills).
 */
export const revalidate = 3600

type Params = { params: Promise<{ lang: string }> }
const APP_URL = process.env.NEXT_PUBLIC_APP_URL

const copyIn = (code: string) => (en: string, vi: string) => (code === 'vi' ? vi : folderText(en, code))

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
  const title = tr('eno for business: your shop, ready for AI shopping in Vietnam', 'eno cho doanh nghiệp: cửa hàng của bạn, sẵn sàng cho mua sắm bằng AI')
  const description = tr(
    'Send your website and eno imports your products for free: listed on eno.vn in 23 languages and searchable by AI assistants over MCP and UCP.',
    'Gửi website, eno nhập sản phẩm của bạn miễn phí: đăng trên eno.vn bằng 23 ngôn ngữ và trợ lý AI tìm được qua MCP và UCP.',
  )
  return { title: { absolute: title }, description, alternates: alternates(code), ...pageShare({ title, description, url: ucpUrl(code, APP_URL) }) }
}

// The hero's floating renders: [name, css width, side, top %, inset %, resting tilt, duration s, delay s].
type Float = [RenderName, number, 'left' | 'right', number, number, number, number, number]
const FLOATS: Float[] = [
  ['phone', 78, 'left', 4, 9, -8, 6.4, 0],
  ['coffee', 104, 'left', 33, 1, 4, 7.6, 0.8],
  ['hat', 156, 'left', 63, 8, -6, 8.2, 1.6],
  ['keys', 72, 'left', 80, 4, 10, 6.8, 0.4], // left of the form's edge: at 20 % it covered the consent line
  ['lantern', 92, 'right', 2, 7, 6, 7.2, 0.3],
  ['laptop', 128, 'right', 30, 0, -5, 8.4, 1.1],
  ['helmet', 120, 'right', 60, 9, 4, 7.0, 0.6],
  ['bag', 88, 'right', 79, 19, -4, 6.6, 1.9],
]
const PHONE_ROW: RenderName[] = ['phone', 'hat', 'lantern', 'coffee', 'scooter']

export default async function UcpPage({ params }: Params) {
  const { lang: seg } = await params
  const code = languageOfSegment(seg as RenderLang)
  await primeFolderCopy(seg)
  const tr = copyIn(code)
  const apex = apexOrigin(APP_URL) || ''
  const facts = await loadSiteFacts()
  const money = moneyLocale(code)
  const n = (v: number) => formatInteger(v, money)
  const mcpUrl = `${apex || 'https://eno.vn'}/api/mcp`
  const ucpDiscovery = `${apex || 'https://eno.vn'}/.well-known/ucp`

  const faqs: [string, string][] = [
    [tr('What do you need from me?', 'Tôi cần gửi gì?'), tr('Your website, Facebook page or online shop link, and an email or phone number. We import your products by hand, list them on eno.vn and show you how to edit them.', 'Website, trang Facebook hoặc link gian hàng, cùng email hoặc số điện thoại. Chúng tôi nhập sản phẩm thủ công, đăng lên eno.vn và hướng dẫn bạn cách chỉnh sửa.')],
    [tr('Which AI assistants can find my products?', 'Trợ lý AI nào tìm được sản phẩm của tôi?'), tr('Any assistant or app that connects to an MCP server or reads a UCP catalog can search eno, for example Claude, ChatGPT with connectors, Cursor and Gemini CLI. What an assistant shows is its own choice.', 'Mọi trợ lý hoặc ứng dụng kết nối được với máy chủ MCP hoặc đọc danh mục UCP đều tìm được trên eno, ví dụ Claude, ChatGPT có connectors, Cursor và Gemini CLI. Hiển thị gì là lựa chọn của trợ lý.')],
    [tr('Can buyers pay through eno?', 'Người mua có thanh toán qua eno được không?'), tr('Not yet. Buyers message you on eno, in their language and yours, and pay you directly. Online payment and delivery are coming.', 'Chưa. Người mua nhắn tin với bạn trên eno, mỗi bên dùng ngôn ngữ của mình, và thanh toán trực tiếp cho bạn. Thanh toán trực tuyến và giao hàng sắp có.')],
    [tr('Who controls my listings?', 'Ai quản lý tin đăng của tôi?'), tr('You do. You can edit, pause or remove any listing at any time from your eno account.', 'Bạn. Bạn có thể sửa, tạm ẩn hoặc xoá bất kỳ tin nào, bất cứ lúc nào, trong tài khoản eno.')],
    [tr('What does it cost?', 'Chi phí bao nhiêu?'), tr('Listing, import, translation and chat are free.', 'Đăng tin, nhập sản phẩm, dịch và nhắn tin đều miễn phí.')],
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
      name: tr('Product import and AI discovery for shops in Vietnam', 'Nhập sản phẩm và hiển thị với AI cho cửa hàng tại Việt Nam'),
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

  const nav: [string, string][] = [['#how', tr('How it works', 'Cách hoạt động')], ['#developers', tr('For AI apps', 'Cho ứng dụng AI')], ['#pricing', tr('Pricing', 'Chi phí')], ['#faq', tr('FAQ', 'Hỏi đáp')]]
  const copyright = ['©', new Date().getFullYear(), LEGAL_NAME].join(' ')
  const H2 = 'ucp-h2 font-bold text-ink'
  const EYEBROW = 'text-sm font-bold text-brand'

  return (
    <div className="ucp-page flex min-h-page flex-col bg-background text-ink">
      {jsonLd.map((node, i) => (
        <script key={i} type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(node).replace(/</g, '\\u003c') }} />
      ))}

      <header className="sticky top-0 z-40 border-b border-border bg-background">
        <div className="mx-auto flex h-16 max-w-6xl items-center gap-4 px-4 sm:px-6">
          <a href={apex || '/'} className="flex items-baseline gap-1.5 text-ink" aria-label={tr('eno.vn home', 'Trang chủ eno.vn')}>
            <span className="text-t-h2 font-bold text-brand">eno</span>
            <span className="text-sm font-bold">{tr('for business', 'cho doanh nghiệp')}</span>
          </a>
          <nav className="ml-6 hidden items-center gap-1 md:flex" aria-label={tr('Sections', 'Các phần')}>
            {nav.map(([href, label]) => <a key={href} href={href} className="rounded-full px-3 py-2 text-sm text-body hover:bg-muted hover:text-ink">{label}</a>)}
          </nav>
          <div className="ml-auto flex items-center gap-2">
            <UcpLangPicker />
            <Button asChild variant="cta" size="sm" className="hidden sm:inline-flex"><a href="#start">{tr('Add my shop', 'Thêm cửa hàng')}</a></Button>
          </div>
        </div>
      </header>

      <main id="main" tabIndex={-1} className="flex-1">
        {/* ── Hero ─────────────────────────────────────────────────────────── */}
        <section className="relative overflow-hidden">
          <div className="pointer-events-none absolute inset-x-0 top-0 h-full bg-gradient-to-b from-brand-50 to-background" aria-hidden />
          <div className="relative mx-auto max-w-6xl px-4 pt-10 pb-16 sm:px-6 sm:pt-16 lg:pt-24 lg:pb-24">
            <div className="pointer-events-none absolute inset-0 hidden lg:block" aria-hidden>
              {FLOATS.map(([name, w, side, top, inset, r, d, delay]) => (
                <div key={name} className="ucp-float absolute" style={{ [side]: `${inset}%`, top: `${top}%`, width: w, ['--r' as string]: `${r}deg`, ['--d' as string]: `${d}s`, ['--delay' as string]: `-${delay}s` }}>
                  <Render name={name} cssWidth={`${w}px`} />
                </div>
              ))}
            </div>
            <div className="mb-6 flex items-end justify-center gap-3 lg:hidden" aria-hidden>
              {PHONE_ROW.map((name, i) => (
                <div key={name} className="ucp-float w-14 sm:w-16" style={{ ['--d' as string]: `${6.5 + i * 0.6}s`, ['--delay' as string]: `-${i * 0.7}s`, ['--r' as string]: `${i % 2 ? 5 : -5}deg` }}>
                  <Render name={name} cssWidth="64px" />
                </div>
              ))}
            </div>
            <div className="relative mx-auto max-w-3xl text-center">
              <p className="mx-auto mb-5 inline-flex items-center gap-2 rounded-full border border-border bg-card px-3 py-1.5 text-t-meta text-body">
                <span className="size-2 rounded-full bg-success" aria-hidden />
                {tr('eno for business · Vietnam', 'eno cho doanh nghiệp · Việt Nam')}
              </p>
              <h1 className="h-display ucp-hero-title text-ink">
                {heroTitle(tr('Your shop, ready for {ai} shopping', 'Cửa hàng của bạn, sẵn sàng cho mua sắm bằng {ai}'), tr('AI', 'AI'))}
              </h1>
              <p className="ucp-lead mx-auto mt-5 max-w-2xl text-body">
                {tr('Send us your website. We import your products for free, list them on eno.vn for buyers in 23 languages, and make them searchable by AI assistants.', 'Gửi website cho chúng tôi. Chúng tôi nhập sản phẩm miễn phí, đăng trên eno.vn cho người mua bằng 23 ngôn ngữ, và để trợ lý AI tìm được.')}
              </p>
              <div className="mt-8"><IntakeForm privacyHref={`${apex}/privacy`} /></div>
              <p className="mt-4 text-t-meta text-ink-4">{tr('Free. No card. We import by hand, so it works for any shop.', 'Miễn phí. Không cần thẻ. Chúng tôi nhập thủ công, phù hợp với mọi cửa hàng.')}</p>
            </div>
          </div>
        </section>

        {/* ── Live strip ───────────────────────────────────────────────────── */}
        <section className="border-y border-border bg-tint" aria-label={tr('eno today', 'eno hôm nay')}>
          <dl className="mx-auto grid max-w-6xl grid-cols-2 gap-px px-4 sm:px-6 md:grid-cols-4">
            {[
              facts ? [n(facts.live), tr('live listings on eno.vn', 'tin đang hiển thị trên eno.vn')] : null,
              ['23', tr('languages, with translated chat', 'ngôn ngữ, có dịch tin nhắn')],
              ['MCP', tr('server for AI assistants', 'máy chủ cho trợ lý AI')],
              ['UCP', tr('catalog for AI shopping agents', 'danh mục cho tác tử mua sắm AI')],
            ].filter((x): x is string[] => x !== null).map(([big, small]) => (
              <div key={big} className="px-2 py-6 text-center">
                <dt className="sr-only">{small}</dt>
                <dd className="text-t-figure text-ink">{big}</dd>
                <dd className="mt-1 text-t-meta text-body" aria-hidden>{small}</dd>
              </div>
            ))}
          </dl>
        </section>

        {/* ── Two doors ────────────────────────────────────────────────────── */}
        <section className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28" id="how">
          <p className={EYEBROW}>{tr('One catalogue, two ways in', 'Một danh mục, hai lối vào')}</p>
          <h2 className={`${H2} mt-3 max-w-3xl`}>{tr('A marketplace people use, and a layer AI can read', 'Một sàn người dùng, và một lớp dữ liệu AI đọc được')}</h2>
          <div className="mt-10 grid gap-5 md:grid-cols-2">
            <div className="ucp-rise flex flex-col rounded-2xl border border-border bg-card p-6 sm:p-8">
              <span className="flex size-11 items-center justify-center rounded-full bg-brand-50 text-brand"><Store className="size-5" /></span>
              <h3 className="mt-5 text-t-h3 text-ink">{tr('For shops in Vietnam', 'Cho cửa hàng tại Việt Nam')}</h3>
              <p className="mt-2 text-base text-body">{tr('Send your website or Facebook page. We import your catalogue, translate it into 23 languages and put it where buyers and AI assistants both look.', 'Gửi website hoặc trang Facebook. Chúng tôi nhập danh mục, dịch sang 23 ngôn ngữ và đặt sản phẩm ở nơi cả người mua lẫn trợ lý AI cùng tìm.')}</p>
              <div className="mt-6"><Button asChild variant="cta"><a href="#start">{tr('Add my shop', 'Thêm cửa hàng')}<ArrowRight className="size-4" /></a></Button></div>
            </div>
            <div className="ucp-rise flex flex-col rounded-2xl border border-border bg-card p-6 sm:p-8">
              <span className="flex size-11 items-center justify-center rounded-full bg-brand-50 text-brand"><Bot className="size-5" /></span>
              <h3 className="mt-5 text-t-h3 text-ink">{tr('For AI apps and developers', 'Cho ứng dụng AI và lập trình viên')}</h3>
              <p className="mt-2 text-base text-body">{tr('Search live listings from local sellers in Vietnam over MCP or UCP: prices in đồng, places, photos and the seller’s own words.', 'Tìm tin đăng thật từ người bán tại Việt Nam qua MCP hoặc UCP: giá bằng đồng, địa điểm, ảnh và lời mô tả của chính người bán.')}</p>
              <div className="mt-6"><Button asChild variant="outline"><a href={`${apex}/developers`}>{tr('Read the docs', 'Xem tài liệu')}<ArrowRight className="size-4" /></a></Button></div>
            </div>
          </div>
        </section>

        {/* ── Plaza ────────────────────────────────────────────────────────── */}
        <section className="bg-tint">
          <div className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28">
            <p className={EYEBROW}>{tr('How buyers find you', 'Người mua tìm thấy bạn thế nào')}</p>
            <h2 className={`${H2} mt-3 max-w-3xl`}>{tr('Someone asks. A local shop answers.', 'Có người hỏi. Một cửa hàng địa phương trả lời.')}</h2>
            <p className="ucp-lead mt-4 max-w-2xl text-body">{tr('People ask assistants for things in Vietnam every day. An assistant connected to eno searches real listings and sends the buyer to the seller.', 'Mỗi ngày, mọi người hỏi trợ lý AI về hàng hoá và dịch vụ ở Việt Nam. Trợ lý kết nối với eno tìm trong tin đăng thật và đưa người mua đến người bán.')}</p>
            <div className="mt-12"><Plaza apex={apex} /></div>
          </div>
        </section>

        {/* ── Connect (developers) ─────────────────────────────────────────── */}
        <section className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28" id="developers">
          <div className="grid items-center gap-10 lg:grid-cols-2">
            <div>
              <p className={EYEBROW}>{tr('For AI apps', 'Cho ứng dụng AI')}</p>
              <h2 className={`${H2} mt-3`}>{tr('Add Vietnam’s local shops to your agent in one line', 'Thêm cửa hàng địa phương Việt Nam vào tác tử AI chỉ với một dòng')}</h2>
              <p className="ucp-lead mt-4 text-body">{tr('eno’s MCP server is listed in the MCP Registry as vn.eno/commerce, and its UCP catalog is published at /.well-known/ucp. No key is needed to search.', 'Máy chủ MCP của eno có trong MCP Registry với tên vn.eno/commerce, danh mục UCP được công bố tại /.well-known/ucp. Tìm kiếm không cần khoá.')}</p>
              <ul className="mt-6 space-y-2.5 text-base text-ink">
                {[tr('Search and look up listings by place, price and category', 'Tìm và tra cứu tin theo địa điểm, giá và danh mục'), tr('Prices in đồng, places and photos, with a link to each listing', 'Giá bằng đồng, địa điểm và ảnh, kèm link đến từng tin đăng'), tr('Every result links the seller’s page, where buyers message the seller', 'Mỗi kết quả dẫn đến trang người bán, nơi người mua nhắn tin cho người bán')].map((t) => (
                  <li key={t} className="flex gap-2.5"><Search className="mt-1 size-4 shrink-0 text-brand" aria-hidden />{t}</li>
                ))}
              </ul>
            </div>
            <Connect mcpUrl={mcpUrl} ucpUrl={ucpDiscovery} />
          </div>
          <div className="ucp-marquee mt-14">
            <div className="ucp-marquee-track gap-3" aria-hidden>
              {[...WORKS_WITH, ...WORKS_WITH].map((name, i) => (
                <span key={i} className="rounded-full border border-border bg-card px-4 py-2 text-sm font-bold whitespace-nowrap text-body">{name}</span>
              ))}
            </div>
            <p className="sr-only">{tr('Works with assistants that speak MCP or UCP', 'Dùng được với trợ lý hỗ trợ MCP hoặc UCP')}: {WORKS_WITH.join(', ')}</p>
          </div>
        </section>

        {/* ── What a shop gets ─────────────────────────────────────────────── */}
        <section className="bg-tint">
          <div className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28">
            <p className={EYEBROW}>{tr('What your shop gets', 'Cửa hàng của bạn nhận được gì')}</p>
            <h2 className={`${H2} mt-3 max-w-3xl`}>{tr('Everything from catalogue to conversation', 'Từ danh mục sản phẩm đến cuộc trò chuyện')}</h2>
            <div className="mt-10 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
              <Bento icon={<PackageOpen className="size-5" />} title={tr('Import by hand', 'Nhập sản phẩm thủ công')} body={tr('Website, Facebook page, Shopee or Lazada: we copy your products, photos and prices into eno.', 'Website, trang Facebook, Shopee hay Lazada: chúng tôi đưa sản phẩm, ảnh và giá của bạn vào eno.')}>
                <MiniImport tr={tr} price={(v) => formatMoneyFull(v, '₫', money)} />
              </Bento>
              <Bento icon={<Search className="size-5" />} title={tr('Found by people and AI', 'Người và AI đều tìm thấy')} body={tr('Each product gets a page on eno.vn, structured data for search engines and an offer AI assistants can query.', 'Mỗi sản phẩm có một trang trên eno.vn, dữ liệu có cấu trúc cho công cụ tìm kiếm và thông tin trợ lý AI truy vấn được.')}>
                <MiniSearch tr={tr} />
              </Bento>
              <Bento icon={<Languages className="size-5" />} title={tr('23 languages', '23 ngôn ngữ')} body={tr('Your listings read in Korean, Chinese, Japanese, Russian, English and 18 more languages.', 'Tin của bạn hiển thị bằng tiếng Hàn, Trung, Nhật, Nga, Anh và 18 ngôn ngữ khác.')}>
                <div className="flex flex-wrap gap-1.5" aria-hidden>{['Tiếng Việt', 'English', '한국어', '简体中文', '日本語', 'Русский', 'Français', 'ไทย'].map((l) => <span key={l} className="rounded-full bg-tint px-2.5 py-1 text-t-meta text-ink">{l}</span>)}</div>
              </Bento>
              <Bento icon={<MessageCircle className="size-5" />} title={tr('Translated chat', 'Nhắn tin có dịch')} body={tr('A buyer writes in their language, you read and answer in Vietnamese.', 'Người mua viết bằng ngôn ngữ của họ, bạn đọc và trả lời bằng tiếng Việt.')}>
                <div className="space-y-1.5 text-sm" aria-hidden>
                  <p className="w-fit rounded-2xl rounded-bl-lg bg-tint px-3 py-1.5 text-ink">{CHAT_DEMO[0]}</p>
                  <p className="w-fit rounded-2xl rounded-bl-lg bg-brand-50 px-3 py-1.5 text-ink">{CHAT_DEMO[1]}</p>
                </div>
              </Bento>
              <Bento icon={<CreditCard className="size-5" />} soon={tr('Coming soon', 'Sắp có')} title={tr('Payments', 'Thanh toán')} body={tr('VietQR bank transfer, Vietnamese e-wallets and cards. Today buyers pay you directly.', 'Chuyển khoản VietQR, ví điện tử Việt Nam và thẻ. Hiện tại người mua thanh toán trực tiếp cho bạn.')}>
                <div className="flex flex-wrap gap-1.5" aria-hidden>{['VietQR', tr('Bank transfer', 'Chuyển khoản'), tr('E-wallets', 'Ví điện tử'), tr('Cards', 'Thẻ')].map((l) => <span key={l} className="rounded-full border border-border px-2.5 py-1 text-t-meta text-body">{l}</span>)}</div>
              </Bento>
              <Bento icon={<Truck className="size-5" />} soon={tr('Coming soon', 'Sắp có')} title={tr('Delivery', 'Giao hàng')} body={tr('Booking a Vietnamese courier from the order. Today you arrange delivery with the buyer.', 'Đặt đơn vị vận chuyển Việt Nam ngay từ đơn hàng. Hiện tại bạn tự thoả thuận giao hàng với người mua.')}>
                <div className="flex flex-wrap gap-1.5" aria-hidden>{[tr('Same-day in the city', 'Giao trong ngày nội thành'), tr('Nationwide', 'Toàn quốc'), tr('Cash on delivery', 'Thu hộ (COD)')].map((l) => <span key={l} className="rounded-full border border-border px-2.5 py-1 text-t-meta text-body">{l}</span>)}</div>
              </Bento>
            </div>
          </div>
        </section>

        {/* ── The hybrid model ─────────────────────────────────────────────── */}
        <section className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28">
          <div className="grid items-center gap-12 lg:grid-cols-[0.8fr_1.2fr]">
            <div className="mx-auto w-40 sm:w-48 lg:w-56"><Render name="shophouse" cssWidth="224px" /></div>
            <div>
              <p className={EYEBROW}>{tr('Why a marketplace', 'Vì sao là một sàn')}</p>
              <h2 className={`${H2} mt-3`}>{tr('Real shops make the AI layer worth trusting', 'Cửa hàng thật làm lớp AI đáng tin')}</h2>
              <p className="ucp-lead mt-4 text-body">{tr('An assistant is only as good as what it can find. eno is a live marketplace first: real listings, verified partner shops and moderation. The AI layer reads the same catalogue, so what an assistant finds is what a buyer can actually get.', 'Trợ lý AI chỉ tốt khi tìm được dữ liệu tốt. eno trước hết là một sàn đang hoạt động: tin đăng thật, cửa hàng đối tác đã xác minh và kiểm duyệt nội dung. Lớp AI đọc cùng danh mục đó, nên điều trợ lý tìm thấy là thứ người mua thực sự mua được.')}</p>
              <ol className="mt-8 grid gap-3 sm:grid-cols-3">
                {[
                  [<Store key="s" className="size-5" />, tr('Your shop', 'Cửa hàng của bạn'), tr('Website, Facebook or marketplace link', 'Website, Facebook hoặc link gian hàng')],
                  [<Building2 key="b" className="size-5" />, 'eno', tr('Import, translation, checks', 'Nhập, dịch, kiểm tra')],
                  [<Bot key="o" className="size-5" />, tr('People and AI', 'Người và AI'), tr('eno.vn, MCP, UCP, search engines', 'eno.vn, MCP, UCP, công cụ tìm kiếm')],
                ].map(([icon, title, body], i) => (
                  <li key={i} className="relative rounded-2xl border border-border bg-card p-4">
                    <span className="flex size-9 items-center justify-center rounded-full bg-brand text-primary-foreground">{icon}</span>
                    <p className="mt-3 text-sm font-bold text-ink">{title}</p>
                    <p className="mt-1 text-t-meta text-body">{body}</p>
                  </li>
                ))}
              </ol>
            </div>
          </div>
        </section>

        {/* ── Pricing ──────────────────────────────────────────────────────── */}
        <section className="bg-tint" id="pricing">
          <div className="mx-auto max-w-6xl px-4 py-20 sm:px-6 lg:py-28">
            <p className={`${EYEBROW} text-center`}>{tr('Pricing', 'Chi phí')}</p>
            <h2 className={`${H2} mt-3 text-center`}>{tr('Free to start', 'Bắt đầu miễn phí')}</h2>
            <div className="mx-auto mt-10 grid max-w-4xl gap-5 md:grid-cols-2">
              <Price title={tr('Shops', 'Cửa hàng')} price={formatMoneyFull(0, '₫', money)} note={tr('per month', 'mỗi tháng')} items={[tr('Hand import of your catalogue', 'Nhập danh mục thủ công'), tr('Listings in 23 languages', 'Tin đăng bằng 23 ngôn ngữ'), tr('Translated chat with buyers', 'Nhắn tin có dịch với người mua'), tr('Search over MCP and UCP', 'Hiển thị qua MCP và UCP')]} cta={<Button asChild variant="cta" className="w-full"><a href="#start">{tr('Add my shop', 'Thêm cửa hàng')}</a></Button>} />
              <Price title={tr('AI apps and developers', 'Ứng dụng AI và lập trình viên')} price={tr('Free', 'Miễn phí')} note={tr('to connect', 'để kết nối')} items={[tr('MCP server, no key to search', 'Máy chủ MCP, không cần khoá để tìm'), tr('UCP catalog and llms.txt', 'Danh mục UCP và llms.txt'), tr('Live counts, refreshed every few minutes', 'Số liệu trực tiếp, cập nhật vài phút một lần')]} cta={<Button asChild variant="outline" className="w-full"><a href={`${apex}/developers`}>{tr('Read the docs', 'Xem tài liệu')}</a></Button>} />
            </div>
          </div>
        </section>

        {/* ── FAQ ──────────────────────────────────────────────────────────── */}
        <section className="mx-auto max-w-3xl px-4 py-20 sm:px-6 lg:py-28" id="faq">
          <h2 className={`${H2} text-center`}>{tr('Questions', 'Câu hỏi thường gặp')}</h2>
          <Accordion className="mt-8">
            {faqs.map(([q, a], i) => (
              <AccordionItem key={i} value={i}>
                <AccordionTrigger className="text-left text-base font-bold text-ink">{q}</AccordionTrigger>
                <AccordionPanel className="text-base text-body">{a}</AccordionPanel>
              </AccordionItem>
            ))}
          </Accordion>
        </section>

        {/* ── Mission + map ────────────────────────────────────────────────── */}
        <section className="bg-brand-deeper text-primary-foreground">
          <div className="mx-auto grid max-w-6xl items-center gap-10 px-4 py-20 sm:px-6 lg:grid-cols-[1.2fr_0.8fr] lg:py-24">
            <div>
              <h2 className="ucp-h2 font-bold">{tr('Every local shop in Vietnam, findable in any language', 'Mọi cửa hàng địa phương tại Việt Nam, ai cũng tìm được, bằng mọi ngôn ngữ')}</h2>
              <p className="ucp-lead mt-4 opacity-80">{tr('By the people who live here, the people who visit, and the assistants they ask.', 'Bởi người sống ở đây, người đến thăm, và những trợ lý AI mà họ hỏi.')}</p>
              <div className="mt-8"><Button asChild variant="cta"><a href="#start">{tr('Add my shop', 'Thêm cửa hàng')}<ArrowRight className="size-4" /></a></Button></div>
            </div>
            <div className="relative mx-auto w-full max-w-xs" aria-hidden>
              <img src="/ucp/vietnam-dots.svg" width={623} height={754} alt="" loading="lazy" className="block h-auto w-full" />
              {CITIES.map(([left, top]) => <span key={left} className="ucp-pulse absolute size-3 rounded-full bg-brand" style={{ left: `${left}%`, top: `${top}%`, transform: 'translate(-50%, -50%)' }} />)}
            </div>
          </div>
        </section>
      </main>

      <footer className="border-t border-border">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center gap-x-5 gap-y-2 px-4 py-6 text-t-meta text-body sm:px-6">
          <span className="font-bold text-ink">eno.vn</span>
          <a href={apex || '/'} className="hover:text-ink">{tr('Marketplace', 'Sàn')}</a>
          <a href={`${apex}/developers`} className="hover:text-ink">{tr('Developers', 'Lập trình viên')}</a>
          <a href={`${apex}/privacy`} className="hover:text-ink">{tr('Privacy', 'Quyền riêng tư')}</a>
          <a href={`${apex}/terms`} className="hover:text-ink">{tr('Terms', 'Điều khoản')}</a>
          <span className="ml-auto">{copyright}</span>
        </div>
      </footer>
    </div>
  )
}

// Demo strings: a buyer's Korean and the seller's Vietnamese reading of it (not copy to translate), a shop's page address, the company.
const CHAT_DEMO = ['이 소파 아직 있나요?', '→ Sofa này còn không ạ?']
const DEMO_SOURCE = 'facebook.com/cuahang'
// The operator as /about and /contact name it (src/lib/site-legal.ts), never a second copy here.
const LEGAL_NAME = COMPANY.registered ? COMPANY.nameEn : 'eno.vn'
const WORKS_WITH = ['Claude', 'ChatGPT', 'Cursor', 'VS Code', 'Gemini CLI', 'Windsurf', 'MCP', 'UCP', 'schema.org', 'llms.txt']
// Hanoi, Da Nang, Ho Chi Minh City on public/ucp/vietnam-dots.svg (printed by scripts/ucp/vietnam-map.mjs).
const CITIES: [number, number][] = [[29.25, 16.36], [46.81, 48.06], [35.55, 81.61]]

/** The H1 with its one pill word: the template's `{ai}` marks where the pill goes in each language's word order. */
function heroTitle(template: string, pill: string) {
  const [before, after = ''] = template.includes('{ai}') ? template.split('{ai}') : [template.replace(/[.!]$/, '') + ' ', '']
  return (
    <>
      {before}
      <span className="ucp-pill">{pill}</span>
      {after}
      <span className="ucp-caret" aria-hidden />
    </>
  )
}

function Bento({ icon, title, body, soon, children }: { icon: React.ReactNode; title: string; body: string; soon?: string; children?: React.ReactNode }) {
  return (
    <div className="ucp-rise flex flex-col rounded-2xl border border-border bg-card p-5">
      <div className="flex items-center gap-3">
        <span className="flex size-10 items-center justify-center rounded-full bg-brand-50 text-brand">{icon}</span>
        <h3 className="text-t-h3 text-ink">{title}</h3>
        {soon ? <span className="ml-auto rounded-full bg-tint px-2.5 py-0.5 text-t-meta text-body">{soon}</span> : null}
      </div>
      <p className="mt-3 text-sm text-body">{body}</p>
      {children ? <div className="mt-4 rounded-xl border border-border bg-background p-3">{children}</div> : null}
    </div>
  )
}

function MiniImport({ tr, price }: { tr: (en: string, vi: string) => string; price: (v: number) => string }) {
  return (
    <div className="space-y-2" aria-hidden>
      <p className="truncate rounded-lg bg-tint px-2.5 py-1.5 font-mono text-t-meta text-body">{DEMO_SOURCE}</p>
      {[tr('Linen shirt', 'Áo sơ mi linen'), tr('Ceramic vase', 'Bình gốm'), tr('Rattan lamp', 'Đèn mây')].map((t, i) => (
        <div key={t} className="flex items-center gap-2">
          <span className="size-7 shrink-0 rounded-lg bg-brand-100" />
          <span className="flex-1 truncate text-t-meta text-ink">{t}</span>
          <span className="text-t-meta font-bold text-ink">{price([350_000, 220_000, 480_000][i])}</span>
        </div>
      ))}
    </div>
  )
}

function MiniSearch({ tr }: { tr: (en: string, vi: string) => string }) {
  return (
    <div aria-hidden>
      <p className="flex items-center gap-2 rounded-full bg-tint px-3 py-1.5 text-t-meta text-body"><Search className="size-3.5" />{tr('rattan lamp in Hoi An', 'đèn mây ở Hội An')}</p>
      <div className="mt-2 flex gap-1.5">{['eno.vn', 'MCP', 'UCP', 'schema.org'].map((x) => <span key={x} className="rounded-full bg-brand-50 px-2 py-0.5 text-t-meta text-brand">{x}</span>)}</div>
    </div>
  )
}

function Price({ title, price, note, items, cta }: { title: string; price: string; note: string; items: string[]; cta: React.ReactNode }) {
  return (
    <div className="flex flex-col rounded-2xl border border-border bg-card p-6 sm:p-8">
      <h3 className="text-t-h3 text-ink">{title}</h3>
      <p className="mt-4 flex items-baseline gap-2"><span className="text-t-figure text-ink">{price}</span><span className="text-sm text-body">{note}</span></p>
      <ul className="mt-6 flex-1 space-y-2.5 text-sm text-ink">
        {items.map((t) => <li key={t} className="flex gap-2"><span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-brand" aria-hidden />{t}</li>)}
      </ul>
      <div className="mt-8">{cta}</div>
    </div>
  )
}
