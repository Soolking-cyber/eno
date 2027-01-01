import type { ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { AMENDED, LEGAL_AMENDMENT, PROHIBITED_AMENDED, REGULATIONS_AMENDED, REGULATIONS_AMENDMENT, dateEn, dateVi, type LegalAmendment } from '@/lib/compliance/legal-amendment'
import { PRIVACY_TEXT_PUBLISHED } from '@/lib/compliance/privacy-updated'
import { TERMS_V2_SUPERSEDED, TERMS_V3_SUPERSEDED, V1_SUPERSEDED } from '@/lib/compliance/legal-archive'
import { RANKING_DISCLOSURE_UPDATED } from '@/lib/compliance/ranking-disclosure'
import { AFFILIATION, REGULATIONS_PREVIOUS_VERSION, REGULATIONS_VERSION, TOS_EFFECTIVE_AT, TOS_PREVIOUS_VERSION, TOS_VERSION } from '@/lib/site-legal'

/**
 * THE PUBLISHED LEGAL TEXTS SAY WHAT THE CODE DOES (W-B, 2026-10-01).
 *
 * /terms, /returns, /prohibited, /regulations and /legal/ranking are statements a regulator reads.
 * These tests render each page's own markup (chrome replaced by thin stand-ins, as in
 * about/about-page.test.tsx) and pin the corrections: a curated Vietnamese body on the `vi` variant
 * with no "English is authoritative" note, the linked-listings regime, the narrowed returns scope,
 * the Law 122/2025 + Decree 248/2026 basis, the per-issue complaint deadlines, and a ranking
 * disclosure that no longer denies the For You rail or implies featured placement is bought.
 */
const h = vi.hoisted(() => ({ lang: 'en' as 'en' | 'vi' }))

vi.mock('@/context/language-context', () => ({
  Tr: ({ text }: { text?: string | null }) => text ?? null,
  useLanguage: () => ({ lang: h.lang, tr: (en: string, vi?: string) => (h.lang === 'vi' && vi != null ? vi : en) }),
}))
vi.mock('@/components/marketplace/bilingual', () => ({
  Bilingual: ({ en, vi, values }: { en: string; vi: string; values?: Record<string, string> }) =>
    Object.entries(values ?? {}).reduce((t, [k, v]) => t.split(`{${k}}`).join(v), h.lang === 'vi' ? vi : en),
}))
vi.mock('@/components/marketplace/partner-badge', () => ({ PartnerBadge: () => null }))
vi.mock('@/components/marketplace/linkified-tr', () => ({ LinkifiedTr: ({ text }: { text: string }) => text }))
vi.mock('@/components/marketplace/cookie-settings-button', () => ({ CookieSettingsButton: () => null }))
vi.mock('@/components/marketplace/content-page', () => ({
  ContentPage: ({ title, titleVi, meta, intro, sections, children }: {
    title: string; titleVi?: string; meta?: ReactNode; intro?: ReactNode
    sections?: { id: string; label: string; labelVi?: string }[]; children: ReactNode
  }) => (
    <main>
      <h1>{h.lang === 'vi' && titleVi ? titleVi : title}</h1>
      {meta}
      <p>{intro}</p>
      <nav>{sections?.map((s) => <a key={s.id} href={`#${s.id}`}>{h.lang === 'vi' && s.labelVi ? s.labelVi : s.label}</a>)}</nav>
      {children}
    </main>
  ),
  ContentSection: ({ id, title, titleVi, children }: { id?: string; title?: string; titleVi?: string; children: ReactNode }) => (
    <section id={id}>
      {title && <h2>{h.lang === 'vi' && titleVi ? titleVi : title}</h2>}
      {children}
    </section>
  ),
}))

vi.setConfig({ testTimeout: 30_000 })

async function page<T>(path: string, lang: 'en' | 'vi', edition: 'marketplace' | 'services' = 'marketplace', window = false): Promise<T> {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
  vi.stubEnv('NEXT_PUBLIC_APP_URL', edition === 'marketplace' ? 'https://eno.vn' : 'https://www.eno.forum')
  vi.resetModules()
  if (window) withWindow()
  h.lang = lang
  return import(/* @vite-ignore */ path) as Promise<T>
}

type LangPage = { default: (p: { params: Promise<{ lang: string }> }) => Promise<React.ReactElement> }

async function renderLang(path: string, lang: 'en' | 'vi') {
  const mod = await page<LangPage>(path, lang)
  return renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) }))
}

afterEach(() => {
  vi.doUnmock('@/lib/compliance/legal-amendment')
  vi.unstubAllEnvs()
  vi.useRealTimers()
  h.lang = 'en'
})

/**
 * The pages as they would render for an amendment WITH a notice window — the default for the next one
 * (the dates 110295be shipped: published 01/10, in force 07/10). page(…, window = true) registers it
 * right after its resetModules, so the import sees it; afterEach removes it. BOTH records take the window
 * (legal-amendment.ts): /terms reads LEGAL_AMENDMENT, /regulations' META REGULATIONS_AMENDMENT.
 */
const WINDOW = { published: '2026-10-01', inForce: '2026-10-07' } as const
const WINDOW_EFFECTIVE_AT = Date.parse('2026-10-07T00:00:00+07:00')
function withWindow() {
  vi.doMock('@/lib/compliance/legal-amendment', async (importOriginal) => {
    const real = await importOriginal<typeof import('@/lib/compliance/legal-amendment')>()
    return {
      ...real,
      LEGAL_AMENDMENT: WINDOW, AMENDED: real.amendedDates(WINDOW),
      REGULATIONS_AMENDMENT: WINDOW, REGULATIONS_AMENDED: real.amendedDates(WINDOW),
    }
  })
}

/** 18:00 in Vietnam on 29/11/2026 — version 5's publication day and, as it is immediate, its in-force day. */
const NOV_29_EVENING = Date.parse('2026-11-29T18:00:00+07:00')

/** Pin the clock (Date only) so a page that reads the version in force renders deterministically. */
function clockAt(at: number) {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(at)
}

/** Text a page renders, with React's attribute/text escaping undone, for phrase assertions. */
const text = (html: string) => html.replace(/&#x27;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&')

const ENGLISH_AUTHORITATIVE = /English version of (these terms|this policy) is the authoritative/i

/**
 * The Terms' version 5 AS IT WOULD BE WITH THE DEFAULT WINDOW — published 29/11 and in force 05/12/2026 — had the owner
 * not made it immediate (2026-11-29). LEGAL_AMENDMENT only (the Quy chế keeps its own record): it pins the window
 * variants of /terms and /terms/v4 on version 5's own text and dates. afterEach removes it. (Versions 3 and 4 had the same
 * fixture — 07/10 → 13/10 and 25/11 → 01/12/2026; their dates are literals now, so no record can move them.)
 */
const V5_WINDOWED = { published: '2026-11-29', inForce: '2026-12-05' } as const

/** A page that reads LEGAL_AMENDMENT, rendered against `record` in one language, with React's escaping undone. */
async function renderWith(path: string, lang: 'en' | 'vi', record: LegalAmendment, edition: 'marketplace' | 'services' = 'marketplace') {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
  vi.stubEnv('NEXT_PUBLIC_APP_URL', edition === 'marketplace' ? 'https://eno.vn' : 'https://www.eno.forum')
  vi.resetModules()
  vi.doMock('@/lib/compliance/legal-amendment', async (importOriginal) => {
    const real = await importOriginal<typeof import('@/lib/compliance/legal-amendment')>()
    return { ...real, LEGAL_AMENDMENT: record, AMENDED: real.amendedDates(record) }
  })
  h.lang = lang
  const mod = (await import(/* @vite-ignore */ path)) as LangPage
  return text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) })))
}

describe('/terms', () => {
  /** Version 3's change list, as its note prints it after the date(s) — one for each language. */
  const V3_CHANGES_EN = 'a zero-tolerance rule for objectionable content and abusive users added to the posting rules — what may not be posted, sent or shared, severe terms filtered before they are posted, the Report control on reviews and help-centre comments, and blocking other users; reports of objectionable content or abusive users reviewed within 24 hours, other reports still acknowledged within 3 working days; and objectionable content and abuse of other users made an exception to the chance to put a breach right before suspension or termination'
  const V3_CHANGES_VI = 'bổ sung vào mục Quy tắc đăng tin và ứng xử nguyên tắc không khoan nhượng với nội dung phản cảm và người dùng có hành vi lạm dụng — những nội dung không được đăng, gửi hoặc chia sẻ, việc lọc các từ ngữ nghiêm trọng trước khi nội dung được đăng, nút Báo cáo trên đánh giá và bình luận trong Trung tâm trợ giúp, và việc chặn người dùng khác; báo cáo về nội dung phản cảm hoặc người dùng có hành vi lạm dụng được xem xét trong vòng 24 giờ, các báo cáo khác vẫn được xác nhận đã tiếp nhận trong vòng 3 ngày làm việc; và nội dung phản cảm, hành vi lạm dụng người dùng khác trở thành ngoại lệ, không được dành cơ hội khắc phục trước khi bị tạm khoá hoặc chấm dứt quyền truy cập'
  /** Version 4's change list (the renters' free availability check withdrawn, owner 2026-11-25), one for each language. */
  const V4_CHANGES_EN = 'the offer to check, free of charge, whether a linked rental is still available (up to 5 rentals per request) removed from the section on linked listings, together with the sentence that this help did not make us the landlord, the agent or a party to the rental — we no longer offer that check'
  const V4_CHANGES_VI = 'bỏ khỏi mục Tin đăng liên kết việc chúng tôi nhận kiểm tra miễn phí xem tin cho thuê liên kết còn trống hay không (tối đa 5 tin mỗi lần), cùng câu nêu rằng việc hỗ trợ này không khiến chúng tôi trở thành chủ nhà, bên môi giới hay một bên của hợp đồng thuê — chúng tôi không còn cung cấp việc kiểm tra này'
  /** Version 5's change list (the `related` section withdrawn, owner 2026-11-29) — it names no domain — one for each language. */
  const V5_CHANGES_EN = 'the section on related sites, which named another website as a related site in the same ENO brand family, removed — that website is no longer a public sister site of ours'
  const V5_CHANGES_VI = 'bỏ mục Các website liên quan, vốn nêu một website khác là website liên kết cùng thuộc nhóm thương hiệu ENO — website đó không còn là website công khai liên kết với chúng tôi'

  it('serves a curated Vietnamese body on the vi variant, with no "English governs" note', async () => {
    const html = await renderLang('./terms/page', 'vi')
    expect(html).toContain('<h1>Điều khoản dịch vụ eno.vn</h1>')
    expect(html).toContain('<section id="linked"><h2>Tin đăng liên kết</h2>')
    expect(html).toContain('trang nguồn')
    expect(html).toContain('ít nhất 20 ngày trước ngày áp dụng')
    expect(html).not.toMatch(ENGLISH_AUTHORITATIVE)
    // LegalLanguageNote, unapproved: no language is declared authoritative.
    expect(html).toContain('đang được luật sư rà soát')
    expect(html).toContain('chưa có bản ngôn ngữ nào')
    expect(html).toContain(`Cập nhật lần cuối: ${AMENDED.publishedVi}`)
  })

  it('carries the linked-listings regime and the commission disclosure, and drops "every listing is posted by its seller"', async () => {
    const html = await renderLang('./terms/page', 'en')
    expect(html).toContain('<section id="linked"><h2>Linked listings</h2>')
    expect(html).toContain('Every linked listing names its source site')
    expect(html).toContain('We may earn a commission from some partners and affiliate shops')
    expect(html).toContain('at least 20 days before they apply')
    expect(html).not.toContain('Every listing is created and published by the person or business')
    expect(html).not.toMatch(ENGLISH_AUTHORITATIVE)
    // The pre-existing promise, kept word for word (it binds a TOS_VERSION bump), and the note's wording.
    expect(html).toContain('the version shown at the top of this page changes with them')
    // Version 2's note, kept as history with ITS date — one date: version 2 was published and took effect the
    // same day (immediate — owner, 2026-10-01) — never LEGAL_AMENDMENT's, which is version 4's now.
    expect(html).toContain('Changes in force from 1 October 2026: the section on who posts listings')
    expect(html).toContain('The previous wording (version 1) is published at /terms/v1.')
    expect(html).not.toMatch(/Changes published on 1 October|Until 1 October/)
    expect(html).toContain('a translation prepared by eno that our lawyers are still reviewing')
    expect(html).not.toContain('reviewed translation')
  })

  // ⛔ Version 5 (the `related` section, which named eno.forum, withdrawn) is IMMEDIATE (owner, 2026-11-29, asked:
  // "Immediately (Recommended)"): in force from 29/11/2026, its publication day. The page headlines version 5 with no "not
  // yet in force" line, and the change notes link all four archives.
  it('headlines version 5 from its publication day, with no "not yet in force" line, and links every archive', async () => {
    clockAt(NOV_29_EVENING)
    const en = text(await renderLang('./terms/page', 'en'))
    expect(en).toContain('Last updated: 29 November 2026 · Version 5</p>')
    expect(en).not.toContain('The text below is version')
    expect(en).not.toContain('Read version 4')
    const viHtml = text(await renderLang('./terms/page', 'vi'))
    expect(viHtml).toContain('Cập nhật lần cuối: 29/11/2026 · Version 5</p>')
    expect(viHtml).not.toContain('Nội dung dưới đây là phiên bản')
    // Version 2's, 3's and 4's notes keep their one date and their links; version 5's has one date too and links version 4.
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 01/10/2026:')
    expect(viHtml).toContain('Nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/terms/v1"')
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 07/10/2026:')
    expect(viHtml).toContain('Nội dung trước sửa đổi (phiên bản 2) được lưu tại <a href="/terms/v2"')
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 25/11/2026:')
    expect(viHtml).toContain('Nội dung trước sửa đổi (phiên bản 3) được lưu tại <a href="/terms/v3"')
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 29/11/2026:')
    expect(viHtml).toContain('Nội dung trước sửa đổi (phiên bản 4) được lưu tại <a href="/terms/v4"')
    expect(viHtml.match(/href="\/terms\/v1"/g)?.length).toBe(1)
    expect(viHtml.match(/href="\/terms\/v2"/g)?.length).toBe(1)
    expect(viHtml.match(/href="\/terms\/v3"/g)?.length).toBe(1)
    // Version 5's note alone — no header link while version 5 is the version in force.
    expect(viHtml.match(/href="\/terms\/v4"/g)?.length).toBe(1)
  })

  // Version 5 WITH THE DEFAULT WINDOW (V5_WINDOWED): until 05/12 the page would headline version 4 — the version in
  // force — say which text binds, and link it. Version 4's own note keeps its one literal date whatever the record says.
  it('with a window for version 5, headlines version 4, says which text binds, and links every archive', async () => {
    clockAt(NOV_29_EVENING)
    const en = await renderWith('./terms/page', 'en', V5_WINDOWED)
    expect(en).toContain('Last updated: 29 November 2026 · Version 4</p>')
    expect(en).toContain('The text below is version 5, published on 29 November 2026 and in force from 5 December 2026. Until then, version 4 remains in force.')
    expect(en).toContain('<a href="/terms/v4" class="font-semibold text-accent-foreground hover:underline">Read version 4</a>')
    const viHtml = await renderWith('./terms/page', 'vi', V5_WINDOWED)
    expect(viHtml).toContain('Cập nhật lần cuối: 29/11/2026 · Version 4</p>')
    expect(viHtml).toContain('Nội dung dưới đây là phiên bản 5, công bố ngày 29/11/2026 và có hiệu lực từ ngày 05/12/2026. Trước ngày đó, phiên bản 4 vẫn là phiên bản đang có hiệu lực.')
    // Version 2's, 3's and 4's notes keep their one date and links; version 5's has both dates and links version 4.
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 01/10/2026:')
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 07/10/2026:')
    expect(viHtml).toContain('Các thay đổi có hiệu lực từ ngày 25/11/2026:')
    expect(viHtml).toContain('Các thay đổi công bố ngày 29/11/2026, có hiệu lực từ ngày 05/12/2026:')
    expect(viHtml).toContain('Trước ngày 05/12/2026, nội dung trước sửa đổi (phiên bản 4) vẫn được áp dụng và được đăng tại <a href="/terms/v4"')
    expect(viHtml.match(/href="\/terms\/v1"/g)?.length).toBe(1)
    expect(viHtml.match(/href="\/terms\/v2"/g)?.length).toBe(1)
    expect(viHtml.match(/href="\/terms\/v3"/g)?.length).toBe(1)
    // The header's "Read version 4" and version 5's note.
    expect(viHtml.match(/href="\/terms\/v4"/g)?.length).toBe(2)
  })

  // ⛔ VERSION 5 (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our internal
  // tool reach app"): the `related` section — AFFILIATION, the one paragraph naming eno.forum — is gone on both editions and in
  // both languages, and eno.vn's /terms names eno.forum nowhere, its change note included. Version 4's wording survives at
  // /terms/v4 (pinned below).
  it('no longer carries the related-sites section, and eno.vn’s Terms name eno.forum nowhere — in both languages', async () => {
    const render = async (lang: 'en' | 'vi', edition: 'marketplace' | 'services') => {
      const mod = await page<LangPage>('./terms/page', lang, edition)
      return text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) })))
    }
    for (const edition of ['marketplace', 'services'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        const html = await render(lang, edition)
        expect(html, `${edition}/${lang}`).not.toContain('<section id="related">')
        expect(html, `${edition}/${lang}`).not.toContain('href="#related"')
        expect(html, `${edition}/${lang}`).not.toContain(AFFILIATION.en)
        expect(html, `${edition}/${lang}`).not.toContain(AFFILIATION.vi)
        expect(html, `${edition}/${lang}`).not.toMatch(/Related sites|Các website liên quan<\/(h2|a)>/)
        if (edition === 'marketplace') expect(html, lang).not.toMatch(/eno\.forum/i)
      }
    }
  })

  // ⛔ VERSION 4 (owner, 2026-11-25): the `linked` section no longer offers the free availability check — the feature was
  // removed — in either language or edition; version 3's wording survives only at /terms/v3 and in the change note.
  it('no longer offers to check whether a linked rental is still available, on both editions and in both languages', async () => {
    const render = async (lang: 'en' | 'vi', edition: 'marketplace' | 'services') => {
      const mod = await page<LangPage>('./terms/page', lang, edition)
      return text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) })))
    }
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await render('en', edition)
      const linked = en.match(/<section id="linked">[\s\S]*?<\/section>/)?.[0] ?? ''
      expect(linked, edition).toContain('Every linked listing names its source site')
      expect(linked, edition).not.toMatch(/still available|rentals per request|the landlord, the agent/)
      const viHtml = await render('vi', edition)
      const linkedVi = viHtml.match(/<section id="linked">[\s\S]*?<\/section>/)?.[0] ?? ''
      expect(linkedVi, edition).toContain('Mỗi tin đăng liên kết đều ghi rõ trang nguồn')
      expect(linkedVi, edition).not.toMatch(/còn trống|tin mỗi lần|chủ nhà, bên môi giới/)
    }
  })

  it('headlines the version IN FORCE during a notice window and says which text binds (the default)', async () => {
    clockAt(WINDOW_EFFECTIVE_AT - 1)
    const mod = await page<LangPage>('./terms/page', 'en', 'marketplace', true)
    const en = text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang: 'en' }) })))
    expect(en).toContain(`Version ${TOS_PREVIOUS_VERSION}</p>`)
    expect(en).toContain(`The text below is version ${TOS_VERSION}, published on 1 October 2026 and in force from 7 October 2026. Until then, version ${TOS_PREVIOUS_VERSION} remains in force.`)
    // The text in force is published, not "write to us for a copy" (Quy chế Article 15).
    expect(en).toContain(`<a href="/terms/v${TOS_PREVIOUS_VERSION}" class="font-semibold text-accent-foreground hover:underline">Read version ${TOS_PREVIOUS_VERSION}</a>`)
    expect(en).not.toMatch(/write to us for a copy/i)
  })

  it('headlines the new version alone from the in-force instant', async () => {
    clockAt(TOS_EFFECTIVE_AT)
    const en = text(await renderLang('./terms/page', 'en'))
    expect(en).toContain(`Version ${TOS_VERSION}</p>`)
    expect(en).not.toContain('The text below is version')
  })

  it('does not promise a button that opens the original posting, and lists every substantive edit', async () => {
    const en = text(await renderLang('./terms/page', 'en'))
    expect(en).toContain('its button takes you to the source site')
    expect(en).not.toContain('opens the original posting')
    for (const edit of ['who posts listings rewritten', 'where complaints about them go', 'applying to listings posted here', 'Official partner badge reserved', 'at least 20 days ahead instead of 5']) {
      expect(en).toContain(edit)
    }
    const viHtml = text(await renderLang('./terms/page', 'vi'))
    expect(viHtml).toContain('nút trên tin sẽ đưa bạn sang trang nguồn')
    expect(viHtml).toContain('trốn tránh biện pháp tạm khoá tài khoản')
    expect(viHtml).not.toContain('lách việc')
    // Unambiguous: the NOTICE grows from 5 to 20 days, not the fee.
    expect(viHtml).toContain('mọi thay đổi về phí được công bố trước ít nhất 20 ngày, thay vì 5 ngày như trước đây')
    expect(viHtml).not.toContain('tăng từ 5 lên 20 ngày')
    // One term for the trust score — the one the UI uses (trust-score.tsx, /trust).
    expect(viHtml).toContain('điểm uy tín')
    expect(viHtml).not.toMatch(/tín nhiệm|điểm tin cậy/)
  })

  // ⛔ VERSION 3's NOTE (App Store Guideline 1.2 — D8) lists every edit it made, after version 2's (newest last), with ONE
  // date — a literal 07/10/2026 since version 4 re-used LEGAL_AMENDMENT — and links the version it replaced. VERSION 4's
  // note follows it, with ONE date too — a literal 25/11/2026 since version 5 re-used the record — and links version 3.
  // VERSION 5's note is the last, with ONE date — it is immediate (owner, 2026-11-29) — and links version 4.
  it('logs version 3’s, 4’s and 5’s edits after version 2’s, each with its one in-force date, in both languages', async () => {
    const en = text(await renderLang('./terms/page', 'en'))
    const changes = en.match(/<section id="changes">[\s\S]*?<\/section>/)?.[0] ?? ''
    expect(changes).toContain(`Changes in force from 7 October 2026: ${V3_CHANGES_EN}. The previous wording (version 2) is published at /terms/v2.`)
    expect(changes).toContain(`Changes in force from 25 November 2026: ${V4_CHANGES_EN}. The previous wording (version 3) is published at /terms/v3.`)
    expect(changes).toContain(`Changes in force from 29 November 2026: ${V5_CHANGES_EN}. The previous wording (version 4) is published at /terms/v4.`)
    expect(changes.indexOf('Changes in force from 1 October 2026')).toBeLessThan(changes.indexOf('Changes in force from 7 October 2026'))
    expect(changes.indexOf('Changes in force from 7 October 2026')).toBeLessThan(changes.indexOf('Changes in force from 25 November 2026'))
    expect(changes.indexOf('Changes in force from 25 November 2026')).toBeLessThan(changes.indexOf('Changes in force from 29 November 2026'))
    expect(changes.indexOf('Changes in force from 29 November 2026')).toBeLessThan(changes.indexOf('Questions about these Terms'))
    expect(changes).not.toMatch(/Changes published on|Until 7 October|13 October|Until 25 November|1 December|Until 29 November/)
    const viHtml = text(await renderLang('./terms/page', 'vi'))
    expect(viHtml).toContain(`Các thay đổi có hiệu lực từ ngày 07/10/2026: ${V3_CHANGES_VI}. Nội dung trước sửa đổi (phiên bản 2) được lưu tại <a href="/terms/v2"`)
    expect(viHtml).toContain(`Các thay đổi có hiệu lực từ ngày 25/11/2026: ${V4_CHANGES_VI}. Nội dung trước sửa đổi (phiên bản 3) được lưu tại <a href="/terms/v3"`)
    expect(viHtml).toContain(`Các thay đổi có hiệu lực từ ngày 29/11/2026: ${V5_CHANGES_VI}. Nội dung trước sửa đổi (phiên bản 4) được lưu tại <a href="/terms/v4"`)
    expect(viHtml).not.toMatch(/Các thay đổi công bố ngày|13\/10\/2026|01\/12\/2026/)
  })

  // Version 5 WITH THE DEFAULT WINDOW: its note carries both dates and says until when version 4 applies; version 4's note
  // is untouched — its date is a literal. The record's flag picks the shape, so the owner's choice needed no edit here.
  it('with a window for version 5, logs its note with both dates and leaves version 4’s alone, in both languages', async () => {
    const en = await renderWith('./terms/page', 'en', V5_WINDOWED)
    const changes = en.match(/<section id="changes">[\s\S]*?<\/section>/)?.[0] ?? ''
    expect(changes).toContain(`Changes in force from 25 November 2026: ${V4_CHANGES_EN}. The previous wording (version 3) is published at /terms/v3.`)
    expect(changes).toContain(`Changes published on 29 November 2026, in force from 5 December 2026: ${V5_CHANGES_EN}. Until 5 December 2026 the previous wording (version 4) applies; it is published at /terms/v4.`)
    expect(changes.indexOf('Changes in force from 25 November 2026')).toBeLessThan(changes.indexOf('Changes published on 29 November 2026'))
    expect(changes.indexOf('Changes published on 29 November 2026')).toBeLessThan(changes.indexOf('Questions about these Terms'))
    const viHtml = await renderWith('./terms/page', 'vi', V5_WINDOWED)
    expect(viHtml).toContain(`Các thay đổi công bố ngày 29/11/2026, có hiệu lực từ ngày 05/12/2026: ${V5_CHANGES_VI}.`)
    expect(viHtml).toContain(`Các thay đổi có hiệu lực từ ngày 25/11/2026: ${V4_CHANGES_VI}.`)
  })
})

// ⛔ THE TERMS' VERSION 2 — in force from 01/10/2026 until version 3 replaced it on 07/10/2026 (immediate — owner,
// 2026-10-07). Archived verbatim (terms/v2/page.tsx header), permanently, on both editions: everyone stamped '2'
// accepted it, and /terms' change note links it.
describe('version 2 of the Terms, archived (/terms/v2)', () => {
  type V2Page = LangPage & { metadata: { robots?: unknown; alternates?: { canonical?: string } } }
  async function v2(lang: 'en' | 'vi', edition: 'marketplace' | 'services' = 'marketplace') {
    const mod = await page<V2Page>('./terms/v2/page', lang, edition)
    return { html: text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) }))), metadata: mod.metadata }
  }

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v2('en', edition)
      expect(html, edition).toContain('This is version 2 of these Terms. Version 3 replaced it with effect from 7 October 2026.')
      expect(html, edition).not.toMatch(/until then|takes effect on/)
      expect(html, edition).toContain('<a href="/terms"')
      // Version 2's own header and language note, as version 2 printed them.
      expect(html, edition).toContain('Last updated: 1 October 2026 · Version 2</p>')
      expect(html, edition).toContain('a translation prepared by eno that our lawyers are still reviewing')
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/terms/v2')
    }
    const vi = (await v2('vi')).html
    expect(vi).toContain('Đây là phiên bản 2 của Điều khoản dịch vụ. Phiên bản 3 thay thế phiên bản này kể từ ngày 07/10/2026.')
    expect(vi).not.toContain('trước ngày đó, phiên bản 2')
    expect(vi).toContain('Cập nhật lần cuối: 01/10/2026 · Version 2</p>')
  })

  it('is version 2’s own text: no zero-tolerance paragraph, 3 working days, its own change note — in both languages', async () => {
    // The body — everything under the banner and version 2's own header.
    const body = (html: string) => html.slice(html.indexOf('<nav>'))
    const en = body((await v2('en')).html)
    expect(en).toContain('<section id="linked">')
    expect(en).toContain('Reports are acknowledged within 3 working days and handled through the process set out in Article 12')
    expect(en).toContain('for anything short of a serious breach, give you a chance to put it right.</p>')
    expect(en).not.toMatch(/no tolerance|within 24 hours|block other users|without that chance/)
    expect(en).toContain('Changes in force from 1 October 2026: the section on who posts listings')
    expect(en).toContain('The previous wording (version 1) is published at /terms/v1.')
    expect(en).not.toMatch(/7 October|13 October|version 3/i)
    expect(en).toContain('free, up to 5 rentals per request')
    const vi = body((await v2('vi')).html)
    expect(vi).toContain('Các thay đổi có hiệu lực từ ngày 01/10/2026:')
    expect(vi).not.toMatch(/không khoan nhượng|24 giờ|chặn người dùng khác|07\/10\/2026|13\/10\/2026/)
  })

  // ⛔ Version 3's dates are LITERALS since the Terms' version 4 re-used LEGAL_AMENDMENT (legal-archive.ts
  // TERMS_V2_SUPERSEDED_BY): whatever that record holds — here a windowed version 5 — this banner keeps its one date.
  it('keeps its one date when LEGAL_AMENDMENT moves on — version 3’s dates are literals', async () => {
    expect(TERMS_V2_SUPERSEDED.inForceEn).toBe('7 October 2026')
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await renderWith('./terms/v2/page', 'en', V5_WINDOWED, edition)
      expect(en, edition).toContain('This is version 2 of these Terms. Version 3 replaced it with effect from 7 October 2026.')
      expect(en, edition).not.toMatch(/29 November|5 December|takes effect on/)
    }
    const vi = await renderWith('./terms/v2/page', 'vi', V5_WINDOWED)
    expect(vi).toContain('Đây là phiên bản 2 của Điều khoản dịch vụ. Phiên bản 3 thay thế phiên bản này kể từ ngày 07/10/2026.')
  })
})

// ⛔ THE TERMS' VERSION 3 — in force from 07/10/2026 until version 4 replaced it on 25/11/2026 (immediate — owner,
// 2026-11-25: "update legal pages no need to warn users"). Archived verbatim (terms/v3/page.tsx header), permanently, on
// both editions: everyone stamped '3' accepted it, and /terms' change note links it.
describe('version 3 of the Terms, archived (/terms/v3)', () => {
  type V3Page = LangPage & { metadata: { robots?: unknown; alternates?: { canonical?: string } } }
  async function v3(lang: 'en' | 'vi', edition: 'marketplace' | 'services' = 'marketplace') {
    const mod = await page<V3Page>('./terms/v3/page', lang, edition)
    return { html: text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) }))), metadata: mod.metadata }
  }

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v3('en', edition)
      expect(html, edition).toContain('This is version 3 of these Terms. Version 4 replaced it with effect from 25 November 2026.')
      expect(html, edition).not.toMatch(/until then|takes effect on/)
      expect(html, edition).toContain('<a href="/terms"')
      // Version 3's own header and language note, as version 3 printed them.
      expect(html, edition).toContain('Last updated: 7 October 2026 · Version 3</p>')
      expect(html, edition).toContain('a translation prepared by eno that our lawyers are still reviewing')
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/terms/v3')
    }
    const vi = (await v3('vi')).html
    expect(vi).toContain('Đây là phiên bản 3 của Điều khoản dịch vụ. Phiên bản 4 thay thế phiên bản này kể từ ngày 25/11/2026.')
    expect(vi).not.toContain('trước ngày đó, phiên bản 3')
    expect(vi).toContain('Cập nhật lần cuối: 07/10/2026 · Version 3</p>')
  })

  it('is version 3’s own text: zero tolerance, the availability check, its own change notes — in both languages', async () => {
    // The body — everything under the banner and version 3's own header.
    const body = (html: string) => html.slice(html.indexOf('<nav>'))
    const en = body((await v3('en')).html)
    expect(en).toContain('We have no tolerance for objectionable content or abusive users.')
    expect(en).toContain('For a linked rental you can also ask us to check whether it is still available — free, up to 5 rentals per request. That help does not make us the landlord, the agent or a party to the rental.')
    expect(en).toContain('Changes in force from 1 October 2026: the section on who posts listings')
    expect(en).toContain('Changes in force from 7 October 2026: a zero-tolerance rule for objectionable content')
    expect(en).toContain('The previous wording (version 2) is published at /terms/v2.')
    expect(en).not.toMatch(/25 November|1 December|version 4|we no longer offer that check/i)
    const vi = body((await v3('vi')).html)
    expect(vi).toContain('Với tin cho thuê liên kết, bạn có thể nhờ chúng tôi kiểm tra xem nhà còn trống hay không — miễn phí, tối đa 5 tin mỗi lần.')
    expect(vi).toContain('Các thay đổi có hiệu lực từ ngày 07/10/2026:')
    expect(vi).not.toMatch(/25\/11\/2026|01\/12\/2026|phiên bản 4/)
  })

  // ⛔ Version 4's dates are LITERALS since the Terms' version 5 re-used LEGAL_AMENDMENT (legal-archive.ts
  // TERMS_V3_SUPERSEDED_BY): whatever that record holds — here a windowed version 5 — this banner keeps its one date.
  it('keeps its one date when LEGAL_AMENDMENT moves on — version 4’s dates are literals', async () => {
    expect(TERMS_V3_SUPERSEDED.inForceEn).toBe('25 November 2026')
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await renderWith('./terms/v3/page', 'en', V5_WINDOWED, edition)
      expect(en, edition).toContain('This is version 3 of these Terms. Version 4 replaced it with effect from 25 November 2026.')
      expect(en, edition).not.toMatch(/29 November|5 December|takes effect on/)
      // The archived text inside keeps version 3's own dates.
      expect(en, edition).toContain('Last updated: 7 October 2026 · Version 3</p>')
    }
    const vi = await renderWith('./terms/v3/page', 'vi', V5_WINDOWED)
    expect(vi).toContain('Đây là phiên bản 3 của Điều khoản dịch vụ. Phiên bản 4 thay thế phiên bản này kể từ ngày 25/11/2026.')
  })
})

// ⛔ THE TERMS' VERSION 4 — in force from 25/11/2026 until version 5 replaced it on 29/11/2026 (immediate — owner,
// 2026-11-29, asked: "Immediately (Recommended)"). Archived verbatim (terms/v4/page.tsx header), permanently, on both
// editions: everyone stamped '4' accepted it, and /terms' change note links it. ⛔ It still prints its `related` section —
// the paragraph naming eno.forum that version 5 removed — exactly as version 4 did.
describe('version 4 of the Terms, archived (/terms/v4)', () => {
  type V4Page = LangPage & { metadata: { robots?: unknown; alternates?: { canonical?: string } } }
  async function v4(lang: 'en' | 'vi', edition: 'marketplace' | 'services' = 'marketplace') {
    const mod = await page<V4Page>('./terms/v4/page', lang, edition)
    return { html: text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) }))), metadata: mod.metadata }
  }

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v4('en', edition)
      expect(html, edition).toContain(`This is version 4 of these Terms. Version 5 replaced it with effect from ${AMENDED.inForceEn}.`)
      expect(html, edition).not.toMatch(/until then|takes effect on/)
      expect(html, edition).toContain('<a href="/terms"')
      // Version 4's own header and language note, as version 4 printed them.
      expect(html, edition).toContain('Last updated: 25 November 2026 · Version 4</p>')
      expect(html, edition).toContain('a translation prepared by eno that our lawyers are still reviewing')
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/terms/v4')
    }
    const vi = (await v4('vi')).html
    expect(vi).toContain(`Đây là phiên bản 4 của Điều khoản dịch vụ. Phiên bản 5 thay thế phiên bản này kể từ ngày ${AMENDED.inForceVi}.`)
    expect(vi).not.toContain('trước ngày đó, phiên bản 4')
    expect(vi).toContain('Cập nhật lần cuối: 25/11/2026 · Version 4</p>')
  })

  it('is version 4’s own text: the related-sites paragraph, no availability check, its own change notes — in both languages', async () => {
    // The body — everything under the banner and version 4's own header.
    const body = (html: string) => html.slice(html.indexOf('<nav>'))
    for (const edition of ['marketplace', 'services'] as const) {
      const en = body((await v4('en', edition)).html)
      const related = en.match(/<section id="related">[\s\S]*?<\/section>/)?.[0] ?? ''
      expect(related, edition).toContain('<h2>Related sites</h2>')
      expect(related, edition).toContain(AFFILIATION.en)
      expect(en, edition).toContain('<a href="#related">Related sites</a>')
    }
    const en = body((await v4('en')).html)
    expect(en).toContain('eno.vn and eno.forum are related websites in the same ENO brand family.')
    expect(en).toContain('We have no tolerance for objectionable content or abusive users.')
    // The availability check went with version 4: its `linked` section no longer offers it (version 4's note quotes it).
    expect(en.match(/<section id="linked">[\s\S]*?<\/section>/)?.[0] ?? '').not.toMatch(/rentals per request|still available/)
    expect(en).toContain('Changes in force from 7 October 2026: a zero-tolerance rule for objectionable content')
    expect(en).toContain('Changes in force from 25 November 2026: the offer to check, free of charge')
    expect(en).toContain('The previous wording (version 3) is published at /terms/v3.')
    expect(en).not.toMatch(/29 November|5 December|version 5|sister site/i)
    const vi = body((await v4('vi')).html)
    const relatedVi = vi.match(/<section id="related">[\s\S]*?<\/section>/)?.[0] ?? ''
    expect(relatedVi).toContain('<h2>Các website liên quan</h2>')
    expect(relatedVi).toContain(AFFILIATION.vi)
    expect(vi).toContain('eno.vn và eno.forum là hai website liên kết, cùng thuộc nhóm thương hiệu ENO.')
    expect(vi).toContain('Các thay đổi có hiệu lực từ ngày 25/11/2026:')
    expect(vi).not.toMatch(/29\/11\/2026|05\/12\/2026|phiên bản 5/)
  })

  // Version 5 WITH THE DEFAULT WINDOW (V5_WINDOWED): during it this page would be the text in force, and the banner
  // names both dates and says so, on both editions.
  it('names both dates, and version 4 as in force until then, with a window for version 5', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await renderWith('./terms/v4/page', 'en', V5_WINDOWED, edition)
      expect(en, edition).toContain('This is version 4 of these Terms. Version 5, published on 29 November 2026, takes effect on 5 December 2026 and replaces it; until then, version 4 is the version in force.')
      // The archived text inside keeps version 4's own dates.
      expect(en, edition).toContain('Last updated: 25 November 2026 · Version 4</p>')
    }
    const vi = await renderWith('./terms/v4/page', 'vi', V5_WINDOWED)
    expect(vi).toContain('Đây là phiên bản 4 của Điều khoản dịch vụ. Phiên bản 5, công bố ngày 29/11/2026, có hiệu lực từ ngày 05/12/2026 và thay thế phiên bản này; trước ngày đó, phiên bản 4 là phiên bản đang có hiệu lực.')
  })
})

// ⛔ THE LIVE TEXTS DROPPED THE AFFILIATION PARAGRAPH (2026-11-29 — the Terms' version 5, the Quy chế's version 7); EVERY
// ARCHIVE STILL PRINTS IT, word for word as it did. They read AFFILIATION from site-legal.ts live, so its words never change.
describe('the archives keep the affiliation paragraph the live texts dropped', () => {
  it('every archived Terms and Quy chế version still prints AFFILIATION, on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      for (const v of ['1', '2', '3', '4']) {
        const mod = await page<LangPage>(`./terms/v${v}/page`, 'en', edition)
        const html = text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang: 'en' }) })))
        expect(html, `${edition} terms/v${v}`).toContain(AFFILIATION.en)
      }
      for (const v of ['1', '2', '3', '4', '5', '6']) {
        const mod = await page<{ default: () => React.ReactElement }>(`./regulations/v${v}/page`, 'en', edition)
        const html = text(renderToStaticMarkup(mod.default()))
        expect(html, `${edition} regulations/v${v}`).toContain(AFFILIATION.vi)
        expect(html, `${edition} regulations/v${v}`).toContain(AFFILIATION.en)
      }
    }
  })
})

describe('/returns', () => {
  it('binds only business sellers who sell through chat and accepted the policy; linked listings follow the shop', async () => {
    const html = await renderLang('./returns/page', 'en')
    expect(html).toContain('applies only to purchases from a business seller that sells through chat on eno.vn and has accepted this policy')
    expect(html).toContain('A linked listing')
    expect(html).toContain('follows that seller&#x27;s own returns and refund policy')
    // The October 2026 amendment's date — a literal since the Terms' version 3 re-used LEGAL_AMENDMENT, which
    // changed nothing here (a page reading LEGAL_AMENDMENT would say 7 October).
    expect(V1_SUPERSEDED.inForceEn).toBe('1 October 2026')
    expect(html).toContain(`In force from ${V1_SUPERSEDED.inForceEn} · Applies to purchases in Vietnam`)
    expect(html).toContain(`This version is in force from ${V1_SUPERSEDED.inForceEn}. Before that date the`)
    expect(html).not.toContain(AMENDED.inForceEn)
    // One date — published and in force the same day — never "published X and in force from X".
    expect(html).not.toMatch(/published on|Last updated: .* in force from|7 October/)
    // The old promise survives only as history inside the dated change note.
    expect(html).not.toContain('This policy is the returns commitment of the verified business storefronts')
    expect(html).not.toMatch(ENGLISH_AUTHORITATIVE)
  })

  it('renders the curated Vietnamese on the vi variant', async () => {
    const html = await renderLang('./returns/page', 'vi')
    expect(html).toContain('<h1>Đổi trả và hoàn tiền</h1>')
    expect(html).toContain('đã chấp nhận chính sách này với chúng tôi')
    expect(html).toContain(`Có hiệu lực từ ngày ${V1_SUPERSEDED.inForceVi} · Áp dụng cho giao dịch tại Việt Nam`)
    expect(html).toContain(`Phiên bản này có hiệu lực từ ngày ${V1_SUPERSEDED.inForceVi}. Trước ngày đó,`)
    expect(html).not.toMatch(/được công bố ngày|07\/10\/2026|13\/10\/2026/)
  })
})

describe('/prohibited', () => {
  it('renders the curated Vietnamese list on the vi variant', async () => {
    const html = await renderLang('./prohibited/page', 'vi')
    // Last updated by its own amendment (PROHIBITED_AMENDMENT, owner 2026-10-14 — the e-Visa rules on eno.vn); the
    // Terms' and the Quy chế's amendments do not date this list.
    expect(html).toContain(`Một phần của Quy chế hoạt động · Cập nhật lần cuối: ${PROHIBITED_AMENDED.publishedVi}`)
    expect(text(await renderLang('./prohibited/page', 'en'))).toContain(`Part of the Operating Regulations · Last updated: ${PROHIBITED_AMENDED.publishedEn}`)
    expect(html).toContain('Hàng hoá và dịch vụ cấm đăng')
    expect(html).toContain('Ma tuý, tiền chất ma tuý')
    expect(html).toContain('<h2>Xử lý vi phạm</h2>')
    expect(html).toContain('đang được luật sư rà soát')
  })

  // ⛔ Owner, 2026-10-14: "eno.vn's /prohibited gets the same visa rules (dated amendment, 5-day notice)" — made
  // immediate the day it went live (2026-10-15: "apply from now no need for warning"), so the line carries one date.
  it('eno.vn publishes the e-Visa rules, in curated Vietnamese, with the date they apply from', async () => {
    const vi = await renderLang('./prohibited/page', 'vi')
    expect(vi).toMatch(/<section id="visa-services"><h2>Dịch vụ thị thực và xuất nhập cảnh — quy định bổ sung<\/h2>/)
    expect(vi).toContain('<a href="#visa-services">Quy định về thị thực</a>')
    expect(vi).toContain('Chỉ doanh nghiệp có giấy phép mới được đăng.')
    expect(vi).toContain(`Các quy định này được công bố ngày ${PROHIBITED_AMENDED.publishedVi} và áp dụng trên eno.vn từ ngày đó, kể cả đối với tin đã đăng trước đó.`)
    const en = text(await renderLang('./prohibited/page', 'en'))
    expect(en).toContain(`These rules were published on ${PROHIBITED_AMENDED.publishedEn} and apply on eno.vn from that day, including to listings posted before it.`)
    // Not the windowed sentence, which named the in-force date a second time.
    expect(en).not.toContain(`and apply on eno.vn from ${PROHIBITED_AMENDED.inForceEn}`)
    expect(vi).not.toContain(`và áp dụng trên eno.vn từ ngày ${PROHIBITED_AMENDED.inForceVi}`)
    expect(en).toContain('Only a licensed business may list them.')
    // eno.forum's note about eno.vn is not on eno.vn (the alias stub in a build; the IS_SERVICES gate here).
    expect(en).not.toContain('related classifieds marketplace')
  })

  it('eno.forum keeps the rules — now in curated Vietnamese — with no dated line, and its note about eno.vn corrected', async () => {
    type P = { default: (p: { params: Promise<{ lang: string }> }) => Promise<React.ReactElement> }
    const forum = async (lang: 'en' | 'vi') => {
      const mod = await page<P>('./prohibited/page', lang, 'services')
      return renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) }))
    }
    const vi = await forum('vi')
    expect(vi).toContain('<h2>Dịch vụ thị thực và xuất nhập cảnh — quy định bổ sung</h2>')
    expect(vi).toContain('Chỉ doanh nghiệp có giấy phép mới được đăng.')
    expect(vi).toContain('eno.vn là một sàn rao vặt có liên quan, cùng hệ thống thương hiệu')
    expect(vi).not.toContain('Các quy định này được công bố ngày')
    const en = text(await forum('en'))
    expect(en).toContain(`Last updated: ${PROHIBITED_AMENDED.publishedEn}`)
    expect(en).toContain('the visa and immigration rules above included')
    expect(en).not.toContain('no visa or immigration services on it at all')
    expect(en).not.toContain('These rules were published on')
  })
})

describe('/partners', () => {
  it('says eno grants and withdraws the badge — not "a person, never an algorithm", which bulk importers falsify', async () => {
    for (const lang of ['en', 'vi'] as const) {
      const mod = await page<{ default: () => React.ReactElement }>('./partners/page', lang)
      const html = renderToStaticMarkup(mod.default())
      expect(html).not.toMatch(/algorithm|thuật toán|a person at eno|một người của eno/)
      expect(html).toContain(lang === 'en' ? 'The badge is granted and withdrawn by eno' : 'Huy hiệu do eno cấp và thu hồi')
      expect(html).not.toContain('It is not advertising')
      // Not every shop button reaches the product (SuperSports lands on the shop; some campaigns take two steps).
      expect(text(html)).not.toMatch(/opens the product|mở sản phẩm/)
      expect(text(html)).toContain(lang === 'en' ? "its button takes you to the shop's own website" : 'nút trên tin đưa bạn sang chính website của cửa hàng')
    }
    const viHtml = renderToStaticMarkup((await page<{ default: () => React.ReactElement }>('./partners/page', 'vi')).default())
    expect(viHtml).toContain('Nói rõ về vai trò của eno')
    expect(viHtml).not.toMatch(/Vị trí của eno|tín nhiệm/)
  })
})

describe('/regulations', () => {
  async function regs(edition: 'marketplace' | 'services' = 'marketplace') {
    const mod = await page<{ default: () => React.ReactElement }>('./regulations/page', 'en', edition)
    // The whole document: Article 17 is printed in full on its own page (change-log.ts), and goes back in its place here.
    const { ChangeLogPage } = await import('./regulations/change-log-page')
    const { changeLogParts } = await import('./regulations/change-log')
    const log = changeLogParts().map((_, i) => section(renderToStaticMarkup(<ChangeLogPage n={i + 1} />), 'changelog')).join('').replace(/<\/section><section id="changelog">/g, '')
    const html = renderToStaticMarkup(mod.default())
    expect(section(html, 'changelog')).not.toBe('')
    expect(log).not.toBe('')
    return html.replace(section(html, 'changelog'), () => log)
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  /** Article 17's entries as rendered — each `<p lang>` that carries a numbered list, in source order. */
  const entries = (log: string) => [...log.matchAll(/<p[^>]*lang="(?:vi|en)"[^>]*>([\s\S]*?)<\/p>/g)].map((m) => m[1]).filter((p) => /\(1\) /.test(p))

  it('cites Law 122/2025 and Decree 248/2026; the repealed decrees appear only in the change log', async () => {
    const html = await regs()
    expect(html).toContain('Luật Thương mại điện tử số 122/2025/QH15')
    expect(html).toContain('Nghị định 248/2026/NĐ-CP')
    const withoutLog = html.replace(section(html, 'changelog'), '')
    expect(withoutLog).not.toMatch(/52\/2013|85\/2021/)
    expect(section(html, 'changelog')).toContain(V1_SUPERSEDED.inForceVi)
    expect(section(html, 'changelog')).toContain(REGULATIONS_AMENDED.inForceVi)
    // The Terms' version 3 was a Terms-only amendment: the Quy chế carries none of its dates. (The Terms' version 4 shares
    // the Quy chế's version 6 deploy, so their dates coincide by construction — that one is not tested apart.)
    expect(TERMS_V2_SUPERSEDED.inForceVi).toBe('07/10/2026')
    expect(html).not.toContain(TERMS_V2_SUPERSEDED.publishedVi)
    expect(html).not.toMatch(/01\/10\/2026, có hiệu lực từ ngày 06\/10/)
  })

  it('names the legal representative and the ERC issuing authority (Article 2)', async () => {
    const { COMPANY } = await import('@/lib/site-legal')
    const op = section(await regs(), 'operator')
    expect(op).toContain(`Người đại diện theo pháp luật: ${COMPANY.legalRep}`)
    expect(op).toContain(`do ${COMPANY.ercAuthority} cấp ngày ${COMPANY.ercIssued}`)
  })

  it('publishes a per-issue deadline table in Article 12', async () => {
    const c = section(await regs(), 'complaints')
    expect(c).toContain('<table')
    expect((c.match(/<tr/g) ?? []).length).toBe(7) // header + six kinds of issue
    expect(c).toContain('Yêu cầu của cơ quan nhà nước có thẩm quyền')
    expect(c).toContain('2 ngày làm việc')
  })

  it('defines linked listings and the official-partner badge, and discloses the ranking facts', async () => {
    const html = await regs()
    expect(section(html, 'activity')).toContain('Tin đăng liên kết.')
    expect(section(html, 'activity')).toContain('Cửa hàng liên kết')
    const r = section(html, 'ranking')
    expect(r).toContain('Dành cho bạn')
    // Recently viewed is history-based display too (ND 248/2026 Art 11.2(c)) and is disclosed.
    expect(r).toContain('Đã xem gần đây')
    expect(r).toContain('Recently viewed')
    // Names the switch, not a default this tree may not have; no database fact, no unrendered label.
    expect(r).not.toContain('only if the user turns personalisation on')
    expect(r).not.toContain('No listing is featured at present')
    expect(r).not.toContain('Hiện chưa có tin nào được chọn làm tin nổi bật')
    expect(r).toContain('eSIM')
    expect(r).toContain('không được bán')
    expect(r).not.toContain('không được công bố nhằm tránh bị thao túng')
    expect(section(html, 'amendments')).toContain('20 ngày làm việc')
    expect(section(html, 'fees')).toContain('ít nhất 20 ngày')
  })

  it('describes the brand rule per page of results, and no button as opening the original posting', async () => {
    const html = text(await regs())
    const r = section(html, 'ranking')
    expect(r).toContain('trong mỗi trang kết quả được tải')
    expect(r).toContain('no listing is moved from one page of results to another')
    expect(html).not.toMatch(/tin gốc|opens the original posting|link to the original/)
    expect(section(html, 'activity')).toContain('có nút đưa người mua sang trang nguồn')
    expect(r).not.toMatch(/Ô tin đăng|[Dd]ải /)
    // Only Article 17 may name the retired term — it records the change.
    expect(html.replace(section(html, 'changelog'), '')).not.toMatch(/tín nhiệm|tin cậy của người bán/)
  })

  it('logs EVERY substantive edit in Article 17, numbered in sequence (eno.vn)', async () => {
    const log = text(section(await regs(), 'changelog'))
    for (const edit of [
      'cơ quan cấp Giấy chứng nhận đăng ký doanh nghiệp tại Điều 2',
      'đăng ký nền tảng thương mại điện tử trung gian, thay cho “đăng ký website cung cấp dịch vụ thương mại điện tử”',
      'nghĩa vụ của đơn vị vận hành tại Điều 4',
      'rà soát tự động trước khi hiển thị tại Điều 10 vào tin do người bán đăng trên sàn',
      'có hiệu lực từ ngày ghi tại Điều 17',
      'biểu phí phải được công bố ít nhất 20 ngày trước ngày áp dụng thay vì 5 ngày',
    ]) expect(log).toContain(edit)
    expect(log).not.toContain('từ 5 lên 20')
    // One entry per version (2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, then 15), each in Vietnamese then English, and each list counting 1..n with no
    // gap — the two languages of an entry with the same n. (The /prohibited entry is not a version and has no list.)
    const lists = entries(log).map((p) => [...p.matchAll(/\((\d+)\) /g)].map((m) => Number(m[1])))
    expect(lists).toHaveLength(30)
    for (const l of lists) expect(l).toEqual(Array.from({ length: l.length }, (_, i) => i + 1))
    expect(lists[0].length).toBe(lists[1].length)
    expect(lists[2]).toEqual([1, 2, 3, 4])
    expect(lists[3]).toEqual([1, 2, 3, 4])
    expect(lists[4]).toEqual([1, 2, 3])
    expect(lists[5]).toEqual([1, 2, 3])
    expect(lists[6]).toEqual([1, 2, 3, 4, 5, 6, 7, 8])
    expect(lists[7]).toEqual([1, 2, 3, 4, 5, 6, 7, 8])
    expect(lists[8]).toEqual([1])
    expect(lists[9]).toEqual([1])
    expect(lists[10]).toEqual([1])
    expect(lists[11]).toEqual([1])
    expect(lists[12]).toEqual([1, 2])
    expect(lists[13]).toEqual([1, 2])
    expect(lists[14]).toEqual([1])
    expect(lists[15]).toEqual([1])
    expect(lists[16]).toEqual([1, 2])
    expect(lists[17]).toEqual([1, 2])
    expect(lists[18]).toEqual([1])
    expect(lists[19]).toEqual([1])
    // Version 14: Article 6's rights sentence, its two new paragraphs, Article 7's Step 6.
    expect(lists[24]).toEqual([1, 2, 3, 4])
    expect(lists[25]).toEqual([1, 2, 3, 4])
  })

  // ⛔ /prohibited is an inseparable part of the Quy chế (Articles 9, 16) and Article 15 dates every amendment in
  // Article 17 (codex + opus, plan review, 2026-10-14): eno.vn's list amendment is logged there, with no new version;
  // eno.forum's list changed only editorially, so its log does not move. Immediate since 2026-10-15 (owner: "apply from
  // now"), so the entry has one date, the shape the version entries have.
  it('Article 17 logs eno.vn’s /prohibited amendment with its one date — not a version — and eno.forum’s does not', async () => {
    const log = text(section(await regs(), 'changelog'))
    expect(log).toContain(`Sửa đổi, bổ sung Danh mục hàng hoá, dịch vụ cấm đăng — một phần không tách rời của Quy chế này theo Điều 9 và Điều 16 — được công bố và có hiệu lực từ ngày ${PROHIBITED_AMENDED.inForceVi}: bổ sung mục`)
    expect(log).toContain(`An amendment to the list of prohibited goods and services — an inseparable part of these Regulations under Articles 9 and 16 — published on and in force from ${PROHIBITED_AMENDED.inForceEn}: it adds`)
    expect(log).not.toContain('Before it takes effect, the list applies without those rules.')
    expect(log).not.toContain('Trước ngày có hiệu lực, Danh mục được áp dụng mà không có các quy định này.')
    // Newest last (append-only): after version 3's entry, before version 4's.
    expect(log.indexOf('(phiên bản 2)')).toBeLessThan(log.indexOf('Sửa đổi, bổ sung Danh mục hàng hoá'))
    expect(log.indexOf('Sửa đổi, bổ sung Danh mục hàng hoá')).toBeLessThan(log.indexOf('(phiên bản 3)'))
    expect(REGULATIONS_VERSION).toBe('16')
    const forum = text(section(await regs('services'), 'changelog'))
    expect(forum).not.toContain('Danh mục hàng hoá, dịch vụ cấm đăng — một phần không tách rời')
    expect(forum).not.toContain(PROHIBITED_AMENDED.inForceVi)
  })

  it('claims on eno.forum only the Article 2 additions eno.forum actually got', async () => {
    const html = text(await regs('services'))
    const op = section(html, 'operator')
    expect(op).not.toContain('cấp ngày đang cập nhật') // the authority clause is not rendered there…
    const log = section(html, 'changelog')
    expect(log).not.toContain('cơ quan cấp Giấy chứng nhận') // …so the log must not claim it
    expect(log).not.toContain('authority that issued')
    expect(log).toContain('bổ sung mục người đại diện theo pháp luật tại Điều 2')
    // The MoIT test-operation paragraph is eno.vn-only, and so is its log line.
    expect(log).not.toContain('đăng ký website cung cấp dịch vụ thương mại điện tử')
  })

  // ⛔ Version 14 — Articles 6 and 7: who may review a seller, and when — is IN FORCE from its publication day (owner, 2026-12-08:
  // "both go now"; the timing is to be confirmed before the deploy). Its date is a placeholder the deployer sets
  // (REGULATIONS_AMENDMENT), so the tests read it rather than typing it.
  it('META: version 16 in force from its publication day, version 15 archived, the standing sentences kept', async () => {
    expect(REGULATIONS_VERSION).toBe('16')
    expect(REGULATIONS_PREVIOUS_VERSION).toBe('15')
    const html = text(await regs())
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain(`Quy chế hoạt động, phiên bản 16, có hiệu lực từ ngày ${REGULATIONS_AMENDED.inForceVi} (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v15"`)
    expect(head).toContain(`Operating Regulations, version 16, in force from ${REGULATIONS_AMENDED.inForceEn} (see Article 17). The previous version is archived at <a href="/regulations/v15"`)
    expect(head).toContain('Bản tiếng Việt là bản có giá trị pháp lý; bản tiếng Anh là bản dịch tham khảo. Mọi sửa đổi được công bố trên sàn ít nhất 5 ngày trước ngày có hiệu lực.')
    expect(head).toContain('The Vietnamese text is the authoritative one; the English is a translation provided for convenience. Any amendment is announced on the platform at least 5 days before it takes effect.')
    // Case-blind: the version line reads "…, phiên bản 11," / "…, version 11," since it names the document (2026-11-26).
    expect(head).not.toMatch(/trước ngày đó|until then|công bố ngày|phiên bản ([2-9]|10|11|12|13|14|15),|version ([2-9]|10|11|12|13|14|15),/i)
    expect(head.match(/href="\/regulations\/v15"/g)?.length).toBe(2) // META, both languages
    expect(head).not.toContain('href="/regulations/v14"')
    // The Terms count their own versions: they stay at version 5 (LEGAL_AMENDMENT, 29/11/2026) — version 16 is Quy chế-only.
    expect(TOS_VERSION).toBe('5')
    expect(REGULATIONS_AMENDMENT.published).not.toBe(LEGAL_AMENDMENT.published)
  })

  it('Article 17: every version’s entry on its own date, newest last, version 14 archived', async () => {
    const log = text(section(await regs(), 'changelog'))
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 01/10/2026; nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
    expect(log).toContain('Amendments published on and in force from 1 October 2026; the previous text (version 1) is archived at <a href="/regulations/v1"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 05/10/2026; nội dung trước sửa đổi (phiên bản 2) được lưu tại <a href="/regulations/v2"')
    expect(log).toContain('Amendments published on and in force from 5 October 2026; the previous text (version 2) is archived at <a href="/regulations/v2"')
    // Version 4's, 5's, 6's, 7's, 8's and 9's real dates — literals since later versions re-used REGULATIONS_AMENDMENT
    // (legal-archive.ts V3_SUPERSEDED_BY, V4_SUPERSEDED_BY, V5_SUPERSEDED_BY, V6_SUPERSEDED_BY, V7_SUPERSEDED_BY, V8_SUPERSEDED_BY).
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 29/10/2026; nội dung trước sửa đổi (phiên bản 3) được lưu tại <a href="/regulations/v3"')
    expect(log).toContain('Amendments published on and in force from 29 October 2026; the previous text (version 3) is archived at <a href="/regulations/v3"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 03/11/2026; nội dung trước sửa đổi (phiên bản 4) được lưu tại <a href="/regulations/v4"')
    expect(log).toContain('Amendments published on and in force from 3 November 2026; the previous text (version 4) is archived at <a href="/regulations/v4"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 25/11/2026; nội dung trước sửa đổi (phiên bản 5) được lưu tại <a href="/regulations/v5"')
    expect(log).toContain('Amendments published on and in force from 25 November 2026; the previous text (version 5) is archived at <a href="/regulations/v5"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 29/11/2026; nội dung trước sửa đổi (phiên bản 6) được lưu tại <a href="/regulations/v6"')
    expect(log).toContain('Amendments published on and in force from 29 November 2026; the previous text (version 6) is archived at <a href="/regulations/v6"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 7) được lưu tại <a href="/regulations/v7"')
    expect(log).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 7) is archived at <a href="/regulations/v7"')
    // Version 9 — the same day as version 8, which the log prints as it is: two entries, one date, in version order.
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 8) được lưu tại <a href="/regulations/v8"')
    expect(log).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 8) is archived at <a href="/regulations/v8"')
    // Version 10 — the same day again: three entries, one date, in version order (a literal since version 11 re-used the record).
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 9) được lưu tại <a href="/regulations/v9"')
    expect(log).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 9) is archived at <a href="/regulations/v9"')
    // Version 11 — the same day once more: four entries, one date, in version order.
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 10) được lưu tại <a href="/regulations/v10"')
    expect(log).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 10) is archived at <a href="/regulations/v10"')
    // Version 12 — its own, later day (a literal since version 13 re-used the record).
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 02/12/2026; nội dung trước sửa đổi (phiên bản 11) được lưu tại <a href="/regulations/v11"')
    expect(log).toContain('Amendments published on and in force from 2 December 2026; the previous text (version 11) is archived at <a href="/regulations/v11"')
    // Version 13 — its own, later day (a literal since version 14 re-used the record).
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 03/12/2026; nội dung trước sửa đổi (phiên bản 12) được lưu tại <a href="/regulations/v12"')
    expect(log).toContain('Amendments published on and in force from 3 December 2026; the previous text (version 12) is archived at <a href="/regulations/v12"')
    // Version 14 — its own, later day.
    expect(log).toContain(`Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 09/12/2026; nội dung trước sửa đổi (phiên bản 13) được lưu tại <a href="/regulations/v13"`)
    expect(log).toContain(`Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày ${REGULATIONS_AMENDED.inForceVi}; nội dung trước sửa đổi (phiên bản 14) được lưu tại <a href="/regulations/v14"`)
    expect(log).toContain(`Amendments published on and in force from 9 December 2026; the previous text (version 13) is archived at <a href="/regulations/v13"`)
    expect(log).toContain(`Amendments published on and in force from ${REGULATIONS_AMENDED.inForceEn}; the previous text (version 14) is archived at <a href="/regulations/v14"`)
    expect(log).toContain(`Amendments published on and in force from ${REGULATIONS_AMENDED.inForceEn}; the previous text (version 15) is archived at <a href="/regulations/v15"`)
    expect(log).not.toMatch(/trước ngày đó|until that date/)
    // Version 2's entry never names its abandoned 07/10 window.
    const [v2vi, v2en] = entries(log)
    expect(`${v2vi} ${v2en}`).not.toMatch(/07\/10\/2026|7 October/)
    for (const v of [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]) expect(log.match(new RegExp(`href="/regulations/v${v}"`, 'g'))?.length).toBe(2)
    // Newest last (append-only).
    for (const v of [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]) expect(log.indexOf(`(phiên bản ${v})`)).toBeLessThan(log.indexOf(`(phiên bản ${v + 1})`))
  })

  // ⛔ VERSION 6 (owner, 2026-11-25): Article 7 no longer offers the free availability check — the feature was removed — on
  // BOTH editions, and Article 17's newest entry says what it said before, each edition quoting its own old words.
  it('Article 7 no longer offers the availability check, and Article 17’s version 6 entry says so — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const html = text(await regs(edition))
      const a7 = section(html, 'process')
      expect(a7, edition).toContain('Tin đăng liên kết không được tạo theo các bước trên: đơn vị vận hành đưa tin từ trang nguồn về sàn, kèm tên trang nguồn và nút đưa người mua sang trang nguồn; người mua liên hệ, ứng tuyển hoặc mua hàng trên trang nguồn.</p>')
      expect(a7, edition).toContain('Linked listings are not created through the steps above: the operator brings them in from the source site, with the source site’s name and a button that takes the user to the source site, and the buyer contacts the seller, applies or buys on the source site.</p>')
      expect(a7, edition).not.toMatch(/còn trống|Việc hỗ trợ này|still available|That help does not/)
      const log = section(html, 'changelog')
      // Version 6's entry is the one before version 7's, which is before versions 8's to 14's (newest last).
      const [v6vi, v6en] = entries(log).slice(-22, -20)
      expect(v6vi, edition).toContain('(1) sửa đổi đoạn về tin đăng liên kết tại Điều 7: bỏ quy định về việc hỗ trợ kiểm tra tình trạng còn trống của tin cho thuê — đơn vị vận hành không còn cung cấp việc hỗ trợ này (trước đây ghi là')
      expect(v6vi, edition).toContain('kiểm tra tình trạng còn trống của tối đa 5 tin mỗi lần, miễn phí, câu trả lời được gửi trong mục tin nhắn của người sử dụng')
      expect(v6en, edition).toContain('(1) amend the linked-listings paragraph of Article 7: remove the rule on help checking whether rentals are still available — the operator no longer offers that help (it previously said')
      expect(v6en, edition).toContain('to check whether up to 5 of them are still available, free of charge, that the answer arrives in the user’s messages')
      // Each edition quotes its own old words: "of itself" was eno.vn's alone (version 5).
      expect(v6vi.includes('việc hỗ trợ này tự nó không khiến'), edition).toBe(edition === 'marketplace')
      expect(v6en.includes('the help does not of itself make'), edition).toBe(edition === 'marketplace')
      expect(v6en, edition).not.toMatch(/visa|itinerar|PayPal/i)
    }
  })

  // ⛔ VERSION 7 (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our internal
  // tool reach app"): Article 2 no longer ends on the affiliation paragraph, on BOTH editions, and Article 17's newest entry
  // says what it said before — naming no domain, so eno.vn's /regulations names eno.forum nowhere.
  it('Article 2 drops the affiliation paragraph, Article 17’s version 7 entry says so, and eno.vn’s Quy chế names no eno.forum', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const html = text(await regs(edition))
      const a2 = section(html, 'operator')
      expect(a2, edition).toContain('Yêu cầu gỡ bỏ nội dung vi phạm của cơ quan nhà nước có thẩm quyền được thực hiện trong vòng 24 giờ kể từ khi nhận được yêu cầu.</p>')
      expect(html, edition).not.toContain(AFFILIATION.vi)
      expect(html, edition).not.toContain(AFFILIATION.en)
      expect(a2, edition).not.toMatch(/nhóm thương hiệu ENO|brand family/)
      const log = section(html, 'changelog')
      // Version 7's entry is the one before versions 8's to 14's (newest last).
      const [v7vi, v7en] = entries(log).slice(-20, -18)
      expect(v7vi, edition).toContain('(1) sửa đổi Điều 2: bỏ đoạn về website liên kết cùng thuộc nhóm thương hiệu ENO — website đó không còn là website công khai liên kết với sàn (trước đây ghi là')
      expect(v7vi, edition).toContain('mỗi website công bố thông tin đơn vị vận hành, điều khoản và thông báo pháp lý riêng, và chỉ chịu trách nhiệm đối với các dịch vụ được cung cấp trên tên miền của mình')
      expect(v7en, edition).toContain('(1) amend Article 2: remove the paragraph on a related website in the same ENO brand family — that website is no longer a public sister site of the platform (it previously said')
      expect(v7en, edition).toContain('is the provider of record, the site acting as an intermediary platform)')
      // The site it names is the edition's own (SITE_NAME): eno.vn on eno.vn, which names no other domain.
      expect(`${v7vi} ${v7en}`, edition).not.toMatch(/visa|itinerar|PayPal/i)
      if (edition === 'marketplace') expect(`${v7vi} ${v7en}`).toContain('trước đây ghi là eno.vn và một website khác là hai website liên kết')
    }
    // eno.vn: no eno.forum anywhere in the Quy chế in force, Article 17 included.
    expect(text(await regs('marketplace'))).not.toMatch(/eno\.forum/i)
  })

  // ⛔ VERSION 8 (owner, 2026-11-29: "best integrated into product feed like our ads", "also in most clicked pages inline ad not
  // annoying one", "you can put in all pages actually to future proof"; "Only with Advertising consent (Recommended)";
  // "Immediate, same as today (Recommended)"): Article 14 names Google AdSense — paid display advertising separate from the
  // ranking of listings, its fixed labelled places, never ranked among listings, consent only, eno's blocks and review, and
  // reports with removal within 24 hours — on BOTH editions, and Article 17's newest entry lists it with the corrected
  // sentence about eno's own ads.
  // ⛔ VERSION 9 (owner, 2026-11-30: "no need to ask just serve everyone"), the same day: Google's ads are shown to EVERY website
  // visitor; Advertising decides only personalisation. The places, labels, blocks, review and 24-hour removal stay version 8's.
  // ⛔ VERSION 10 (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same slots as website", "No
  // prompt, non-personalised"), the same day again: the apps too, from iOS 1.4 and Android 1.0.6, through Google's Mobile Ads
  // SDK, always non-personalised — and what Google receives there, the device identifiers named.
  // ⛔ VERSION 13 (owner, 2026-12-03: "also double the frequency of adds", "look for more creative places to place ads"): an ad card
  // after each block of six from page two, a list row after every six, the content pages' places, and "Remove ads" on Google's word.
  it('Article 14 names Google AdSense, its places (website and, from iOS 1.4 / Android 1.0.6, the apps), who sees it, the apps’ non-personalised rule and identifiers, and the 24-hour removal, and Article 17’s version 8 to 13 entries say so', async () => {
    const { COMPANY } = await import('@/lib/site-legal')
    for (const edition of ['marketplace', 'services'] as const) {
      const html = text(await regs(edition))
      const r = section(html, 'ranking')
      for (const fact of [
        'Quảng cáo hiển thị của Google. Ngoài quảng cáo do đơn vị vận hành bán, website và ứng dụng di động của sàn hiển thị quảng cáo hiển thị trả phí của bên thứ ba, được phân phối qua dịch vụ Google AdSense của Google và tách biệt với việc sắp xếp tin đăng.',
        // Version 10: the apps, from the named versions, through Google's SDK — never older builds, sheets or the in-app browser.
        'Quảng cáo này xuất hiện trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng di động của sàn, qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google); quảng cáo này không xuất hiện trong các phiên bản ứng dụng trước đó, cũng như trong các trang mà ứng dụng mở trong một khung riêng hoặc trong trình duyệt tích hợp của ứng dụng.',
        // The feeds' places — a row after page one (version 11), then an ad card after each block of six and the list's row after
        // every six (version 13); none in the map or video views, the Services feed or a visa search.
        'Trên website cũng như trong ứng dụng, quảng cáo này chỉ xuất hiện tại các vị trí cố định, mỗi vị trí là một khoảng trống được trang dành sẵn trước khi quảng cáo được hiển thị',
        'ở chế độ xem lưới, một hàng ngang sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại và sau mỗi nhóm 12 tin đăng trên màn hình rộng hơn, để hai quảng cáo không bao giờ đứng liền nhau; ở chế độ xem danh sách, một hàng sau mỗi 8 tin đăng',
        'và không có quảng cáo ở chế độ xem bản đồ và chế độ xem video, trong danh mục Dịch vụ và các mục con của danh mục này, hay trong kết quả tìm kiếm dịch vụ thị thực, xuất nhập cảnh, giấy phép hoặc pháp lý',
        'Tại các vị trí trong danh sách tin đăng, Google có thể hiển thị quảng cáo trong bảng tin (quảng cáo gốc) mang giao diện của danh sách tin, hoặc quảng cáo hiển thị.',
        'và trên các trang nội dung công khai — tối đa sáu vị trí trong nội dung của bài hướng dẫn và bài viết, thêm một vị trí bên cạnh phần cuối bài đối với bài dài trên màn hình rộng; tối đa bốn vị trí trên trang giới thiệu theo chủ đề và trang danh sách bài hướng dẫn; tối đa hai vị trí trên trang tin đăng (bên dưới tin đăng và sau mục “Tin tương tự”), trang giá theo mẫu sản phẩm, công cụ và trang tính toán; và một vị trí trên bài trợ giúp và trang trường học.',
        'Quảng cáo này không xuất hiện trên các trang văn bản pháp lý, các trang tài khoản, trang quản lý, tin nhắn, đăng tin, đăng nhập và quản trị, cũng như tại gian hàng của người bán.',
        'Mỗi vị trí đều được gắn nhãn “Quảng cáo”, và Google còn tự gắn dấu hiệu quảng cáo của mình (như nhãn “Ad” hoặc biểu tượng AdChoices). Quảng cáo của Google không phải là tin đăng: dù được trình bày thế nào, quảng cáo này không được xếp hạng cùng tin đăng và không làm thay đổi thứ tự hiển thị của tin đăng.',
        // Version 9: everyone sees them; Advertising only personalises them.
        'Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể cài đặt cookie.',
        // Version 13: "Remove ads" turns them off only on Google's yes.
        'Bên cạnh mỗi quảng cáo có nút “Tắt quảng cáo”, mở hộp xác nhận của chính Google để thêm ',
        'quảng cáo của Google chỉ được tắt trong trình duyệt hoặc ứng dụng nơi người sử dụng đã nhấn nút này khi Google xác nhận ',
        'nếu người sử dụng đóng hộp xác nhận, không đăng nhập Google, hoặc Google không chấp nhận tài khoản, quảng cáo vẫn được hiển thị.',
        'Với người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense, Google có thể cá nhân hóa quảng cáo bằng cookie của Google; lựa chọn đưa ra theo nội dung thông báo trước đó không được tính.',
        'Mọi người sử dụng khác — chưa trả lời, đã từ chối hoặc đã tắt mục “Quảng cáo” — thấy quảng cáo không được cá nhân hóa',
        'vẫn dùng cookie của Google để ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp',
        'Khi người sử dụng tắt mục “Quảng cáo”, quảng cáo từ đó trở đi không được cá nhân hóa.',
        // Version 10: the apps' rule — always non-personalised, no tracking prompt, what Google receives, the identifiers.
        'Trong ứng dụng di động của sàn, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, quảng cáo của Google luôn là quảng cáo không được cá nhân hóa: ứng dụng luôn tắt mục “Quảng cáo”, bất kể lựa chọn đã lưu, và ứng dụng trên iPhone không bao giờ xin quyền theo dõi của Apple;',
        'Google nhận địa chỉ IP (và vị trí gần đúng suy ra từ địa chỉ đó), thông tin thiết bị và hệ điều hành, tên và phiên bản ứng dụng, địa chỉ của trang, các tương tác với quảng cáo, dữ liệu chẩn đoán và mã định danh thiết bị',
        'trên Android, trong đó có mã nhận dạng quảng cáo mà người sử dụng có thể đặt lại hoặc xóa trong phần cài đặt của điện thoại; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA)',
        'trong đó có các trang rao vặt cạnh tranh và nhóm quảng cáo về luật xuất nhập cảnh của Google',
        // The operator's own mailbox on each edition (COMPANY.email), linked.
        'Bất kỳ ai cũng có thể báo cáo một quảng cáo của Google cho đơn vị vận hành qua email <a href="mailto:',
        'khi nhận được yêu cầu hợp lệ, đơn vị vận hành gỡ hoặc chặn quảng cáo đó trong vòng 24 giờ.',
        'Điều 23 Luật Quảng cáo (được sửa đổi, bổ sung bởi Luật số 75/2025/QH15)',
        // The corrected sentence about eno's own ads.
        'Không ai có thể trả phí để nâng điểm xếp hạng của tin đăng. Quảng cáo do đơn vị vận hành bán — quảng cáo của bên quảng cáo và tin đăng mà cửa hàng trả phí để quảng bá — chỉ hiển thị tại các vị trí và theo các quy định công bố tại /advertising-policy, luôn được gắn nhãn “Quảng cáo” ngay tại chỗ hiển thị, và không làm thay đổi điểm xếp hạng của tin đăng nào.',
      ]) expect(r, `${edition}: ${fact.slice(0, 40)}`).toContain(fact)
      for (const fact of [
        'Google display ads. Besides the advertising the operator sells itself, the platform’s website and mobile apps show paid third-party display advertising, served through Google’s Google AdSense service and separate from the ranking of listings.',
        'These ads appear on the website and, from iOS app version 1.4 and Android app version 1.0.6, in the platform’s mobile apps, through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads); they never appear in earlier app versions, nor in pages an app opens in a separate sheet or in its in-app browser.',
        'On the website and in the apps alike, they appear only in fixed places, each a space the page sets aside before an ad is shown',
        'in the grid view, one row across the feed after the first page of 12 cards, then, from the second page of listings, one full-width ad row after each block of 6 listings on a phone and of 12 listings on a wider screen, so that two ads are never next to each other; in the list view, one row after every 8 listings',
        'and on public content pages — up to six places in the text of a guide or article, and one more beside the end of a long one on a wide screen; up to four on a topic page and the list of guides; up to two on a listing page (below the listing and after the “More like this” row), a model price page and a calculator or tool; and one on a help article and a school page.',
        'and none in the map or video views, in the Services category or its aisles, or in the results of a search for visa, immigration, permit or legal services',
        'In the listing feeds Google may fill a place with an in-feed (native) ad that takes the look of the feed, or with a display ad.',
        'Every such place is labelled “Advertisement”, and Google adds its own ad marking (such as an “Ad” badge or the AdChoices icon). Google’s ads are not listings: however they look, they are never ranked among listings and never change the order in which listings are shown.',
        'Google’s ads are shown to every visitor of the website, whatever their cookie settings. Beside each ad is a “Remove ads” button, which opens Google’s own confirmation for adding ',
        'Google’s ads are turned off in the browser or app where the user pressed it only when Google confirms that ',
        'if the user closes the confirmation, does not sign in to Google, or Google does not accept the account, the ads stay on.',
        'For a user who has switched on “Advertising” in the cookie settings, in answer to the notice that names Google AdSense, Google may personalise the ads with its cookies; a choice made under earlier wording does not count.',
        'Every other user — one who has not answered, has declined or has switched “Advertising” off — sees non-personalised ads',
        'still uses its own cookies to prevent fraud and invalid traffic, to limit how often an ad is shown and for aggregated reporting',
        'When a user switches “Advertising” off, the ads are non-personalised from then on.',
        'In the platform’s mobile apps, from iOS app version 1.4 and Android app version 1.0.6, Google’s ads are always non-personalised: the apps keep “Advertising” switched off whatever is stored, and the iPhone app never asks for Apple’s permission to track;',
        'for these ads Google receives the IP address (and an approximate location derived from it), device and operating-system details, the app’s name and version, the address of the page, interactions with the ads, diagnostic data and device identifiers',
        'on Android, among them the advertising ID, which the user can reset or delete in the phone’s settings; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA)',
        'on a valid request the operator removes or blocks that ad within 24 hours.',
        'Article 23 of the Law on Advertising (as amended by Law No. 75/2025/QH15)',
        'No one can pay to raise a listing’s ranking score.',
      ]) expect(r, `${edition}: ${fact.slice(0, 40)}`).toContain(fact)
      // Version 7's sentence is gone from the text in force (Article 17 quotes it as history).
      expect(r, edition).not.toContain('Hiện không có vị trí hiển thị nào được bán hay trả phí để nâng thứ hạng')
      expect(r, edition).not.toContain('No display position is currently sold')
      // …and so is version 8's consent-only rule (Article 17 quotes it as history too).
      expect(r, edition).not.toMatch(/chỉ được tải cho người sử dụng|loads only for a user|không có yêu cầu nào được gửi tới Google|nothing is requested from Google|ngừng hiển thị chậm nhất|stop from the next page/)
      // …and version 9's website-only sentence (Article 17 quotes it as history too).
      expect(r, edition).not.toMatch(/chỉ xuất hiện trên website|không xuất hiện trong ứng dụng di động|on the website only|never in the platform’s mobile apps/)
      // …and version 10's feed row "at the end of each page of 12 cards", "of a fixed size" (Article 17 quotes it as history).
      expect(r, edition).not.toMatch(/ở cuối mỗi trang gồm 12 thẻ|có kích thước cố định|at the end of each page of 12 cards|places of a fixed size/)
      // …and version 14's card after each six listings and its counts (Article 17 quotes them as history).
      expect(r, edition).not.toMatch(/mỗi nhóm 4 tin đăng|each block of 4 listings|tối đa ba vị trí|up to three places in the text/)
      // …and version 12's one card per ten listings and one place per page (Article 17 quotes both as history).
      expect(r, edition).not.toMatch(/10 tin đăng|một vị trí trên mỗi trang|10 listings|one place per page/)
      // Everything the paragraph said before stays: featured is not sold, commission is no ranking criterion.
      expect(r, edition).toContain('không được bán và không nhận thanh toán')
      expect(r, edition).toContain('whether a listing can earn a commission is not a ranking criterion')
      const log = section(html, 'changelog')
      // Version 8's entry is the one before version 9's, on its own real day (a literal since version 9 re-used the record).
      const [v8vi, v8en] = entries(log).slice(-18, -16)
      expect(v8vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 7)')
      expect(v8vi, edition).toContain('(1) bổ sung tại Điều 14 quy định về quảng cáo hiển thị của Google: website của sàn hiển thị quảng cáo hiển thị trả phí của bên thứ ba qua dịch vụ Google AdSense, tách biệt với việc sắp xếp tin đăng')
      expect(v8vi, edition).toContain('mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense')
      expect(v8vi, edition).toContain('gỡ hoặc chặn một quảng cáo trong vòng 24 giờ khi nhận được yêu cầu hợp lệ')
      expect(v8vi, edition).toContain('(2) sửa đổi đoạn về tin nổi bật, quảng cáo và hoa hồng tại Điều 14')
      expect(v8vi, edition).toContain('(trước đây ghi là hiện không có vị trí hiển thị nào được bán hay trả phí để nâng thứ hạng, và nếu sau này có, vị trí đó được gắn nhãn “Quảng cáo” hoặc “Tin ưu tiên” ngay tại chỗ hiển thị)')
      expect(v8en, edition).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 7)')
      expect(v8en, edition).toContain('(1) add to Article 14 the rule on Google display ads: the platform’s website shows paid third-party display advertising through Google AdSense, separate from the ranking of listings')
      expect(v8en, edition).toContain('(it previously said that no display position is currently sold and no one can pay to rank higher, and that if that changes, such positions are labelled “Advertisement” or “Promoted” where they appear)')
      expect(`${v8vi} ${v8en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal/i)
      // Version 9's entry, the one before version 10's: the one edit, what it said before, and the one-time re-ask after the list
      // — on its own real day (a literal since version 10 re-used the record).
      const [v9vi, v9en] = entries(log).slice(-16, -14)
      expect(v9vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 8)')
      expect(v9vi, edition).toContain('(1) sửa đổi đoạn về cách hiển thị quảng cáo của Google tại Điều 14: quảng cáo của Google được hiển thị cho mọi người truy cập website, tại cùng các vị trí cố định có gắn nhãn')
      expect(v9vi, edition).toContain('Google có thể cá nhân hóa quảng cáo bằng cookie của Google, còn mọi người sử dụng khác thấy quảng cáo không được cá nhân hóa')
      expect(v9vi, edition).toContain('(trước đây ghi là mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo”')
      expect(v9vi, edition).toContain('Cùng với sửa đổi này, website hiển thị lại thông báo cookie một lần cho mọi người truy cập đã trả lời thông báo đó trước ngày 30/11/2026, khi thông báo chưa nêu tên quảng cáo của Google; lựa chọn trước đó của họ vẫn được áp dụng cho đến khi họ trả lời lại.')
      expect(v9en, edition).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 8)')
      expect(v9en, edition).toContain('(1) amend the paragraph of Article 14 on how Google’s ads are shown: Google’s ads are shown to every visitor of the website, in the same fixed, labelled places')
      expect(v9en, edition).toContain('for a user who has switched on “Advertising” in the cookie settings under the notice that names Google AdSense, Google may personalise the ads with its cookies, and every other user sees non-personalised ads')
      expect(v9en, edition).toContain('(it previously said that Google’s ad code loads only for a user who has switched on “Advertising”')
      expect(v9en, edition).toContain('With this amendment the website shows its cookie notice once more to every visitor who answered it before 30 November 2026, when it did not yet name Google’s ads; their earlier choice applies until they answer again.')
      expect(`${v9vi} ${v9en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal/i)
      // Version 10's entry, the one before version 11's: two edits — the places (what it said before), and the apps' rule added —
      // and no re-ask; on its own real day (a literal since version 11 re-used the record).
      const [v10vi, v10en] = entries(log).slice(-14, -12)
      expect(v10vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 9) được lưu tại <a href="/regulations/v9"')
      expect(v10vi, edition).toContain('(1) sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14: website và ứng dụng di động của sàn hiển thị quảng cáo của Google — trong ứng dụng, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, qua Google Mobile Ads SDK')
      expect(v10vi, edition).toContain('(trước đây ghi là quảng cáo này chỉ xuất hiện trên website, không xuất hiện trong ứng dụng di động của sàn)')
      expect(v10vi, edition).toContain('(2) bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về quảng cáo trong ứng dụng: từ các phiên bản nêu trên, quảng cáo của Google trong ứng dụng luôn là quảng cáo không được cá nhân hóa')
      expect(v10vi, edition).toContain('trên Android có mã nhận dạng quảng cáo; trên iPhone là mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo IDFA của Apple')
      expect(v10en, edition).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 9) is archived at <a href="/regulations/v9"')
      expect(v10en, edition).toContain('(1) amend the paragraph of Article 14 on Google display ads: the platform’s website and mobile apps show Google’s ads — in the apps from iOS app version 1.4 and Android app version 1.0.6, through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), in the same fixed, labelled places as on the website')
      expect(v10en, edition).toContain('(it previously said that these ads appear on the website only, never in the platform’s mobile apps)')
      expect(v10en, edition).toContain('(2) add to the paragraph of Article 14 on how Google’s ads are shown the rule for the apps: from those versions, Google’s ads in the apps are always non-personalised')
      expect(v10en, edition).toContain('on Android, the advertising ID; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier, the IDFA')
      expect(`${v10vi} ${v10en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal|hiển thị lại thông báo cookie|cookie notice once more/i)
      // Version 11's entry: the one edit — the feeds' places — and what it said before.
      const [v11vi, v11en] = entries(log).slice(-12, -10)
      expect(v11vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 10) được lưu tại <a href="/regulations/v10"')
      expect(v11vi, edition).toContain('(1) sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, một hàng ngang sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ ba, một thẻ quảng cáo rộng bằng hai thẻ tin đăng')
      expect(v11vi, edition).toContain('(trước đây ghi là trong danh sách tin đăng, quảng cáo chiếm một hàng riêng ở cuối mỗi trang gồm 12 thẻ, tại các vị trí có kích thước cố định)')
      expect(v11en, edition).toContain('Amendments published on and in force from 30 November 2026; the previous text (version 10) is archived at <a href="/regulations/v10"')
      expect(v11en, edition).toContain('(1) amend the paragraph of Article 14 on Google display ads, on where the ads sit in the listing feeds: in the grid view, one row after the first page of 12 cards, then, from the third page of listings, an ad card two listing cards wide (the full width of a phone screen) at the start of each block of 10 listings, so that at least 10 listings always separate two ads; in the list view, one row after every 10 listings')
      expect(v11en, edition).toContain('in the listing feeds Google may show an in-feed (native) ad that takes the look of the feed, or a display ad')
      expect(v11en, edition).toContain('(it previously said that in the listing grids the ads take one separate row at the end of each page of 12 cards, in places of a fixed size)')
      expect(`${v11vi} ${v11en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal/i)
      // Version 12's entry: the two edits (Articles 4 and 13) and what Article 13 said before.
      const [v12vi, v12en] = entries(log).slice(-10, -8)
      expect(v12vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 02/12/2026; nội dung trước sửa đổi (phiên bản 11) được lưu tại <a href="/regulations/v11"')
      expect(v12vi, edition).toContain('(1) bổ sung vào nghĩa vụ lưu trữ của đơn vị vận hành tại Điều 4')
      expect(v12vi, edition).toContain('(2) sửa đổi thời hạn lưu giữ tại Điều 13: thông tin của tin đăng đã gỡ khỏi sàn được lưu giữ 01 năm kể từ ngày gỡ, chỉ dưới dạng văn bản')
      expect(v12vi, edition).toContain('(trước đây ghi là hồ sơ, chứng từ liên quan đến hoạt động của sàn được lưu trữ tối thiểu 3 năm kể từ ngày phát sinh theo quy định)')
      expect(v12en, edition).toContain('Amendments published on and in force from 2 December 2026; the previous text (version 11) is archived at <a href="/regulations/v11"')
      expect(v12en, edition).toContain('(it previously said that records relating to the platform’s operation are retained for at least 3 years from the date they arise, as required)')
      expect(`${v12vi} ${v12en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal/i)
      // Version 13's entry: three edits — the feeds' places, the content pages' places, "Remove ads" — and what it said before; on its
      // own real day (a literal since version 14 re-used the record).
      const [v13vi, v13en] = entries(log).slice(-8, -6)
      expect(v13vi, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 03/12/2026; nội dung trước sửa đổi (phiên bản 12) được lưu tại <a href="/regulations/v12"')
      expect(v13vi, edition).toContain('(1) sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng: ở chế độ xem lưới, một hàng ngang sau trang đầu tiên gồm 12 thẻ, rồi từ trang tin đăng thứ hai, một thẻ quảng cáo sau mỗi nhóm 6 tin đăng')
      expect(v13vi, edition).toContain('(trước đây ghi là từ trang tin đăng thứ ba, một thẻ quảng cáo rộng bằng hai thẻ tin đăng, rộng hết màn hình trên điện thoại, ở đầu mỗi nhóm 10 tin đăng')
      expect(v13vi, edition).toContain('(2) sửa đổi cùng đoạn đó, về vị trí quảng cáo trên các trang nội dung công khai: tối đa ba vị trí trong nội dung của bài hướng dẫn và bài viết')
      expect(v13vi, edition).toContain('tối đa hai vị trí trên trang tin đăng, trang giới thiệu theo chủ đề, trang giá theo mẫu sản phẩm và trang danh sách bài hướng dẫn; một vị trí trên công cụ và trang tính toán, bài trợ giúp và trang trường học (trước đây ghi là một vị trí trên mỗi trang')
      expect(v13vi, edition).toContain('(3) bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về nút “Tắt quảng cáo” bên cạnh mỗi quảng cáo')
      expect(v13en, edition).toContain('Amendments published on and in force from 3 December 2026; the previous text (version 12) is archived at <a href="/regulations/v12"')
      expect(v13en, edition).toContain('then, from the second page of listings, one ad card after each block of 6 listings — a whole row of the grid on phones and tablets, two listing cards wide on a wide screen — so that at least 6 listings always separate two ads; in the list view, one row after every 6 listings (it previously said that, from the third page of listings')
      expect(v13en, edition).toContain('up to two on a listing page, a topic page, a model price page and the list of guides; one on a calculator or tool, a help article and a school page (it previously said one place per page')
      expect(v13en, edition).toContain('(3) add to the paragraph of Article 14 on how Google’s ads are shown the rule on the “Remove ads” button beside each ad')
      expect(`${v13vi} ${v13en}`, edition).not.toMatch(/itinerar|PayPal/i)
    }
    // eno.vn's Quy chế still names no eno.forum, and the report address is eno.vn's own.
    const vn = section(text(await regs('marketplace')), 'ranking')
    expect(vn).toContain(`báo cáo một quảng cáo của Google cho đơn vị vận hành qua email <a href="mailto:${COMPANY.email}"`)
    expect(text(await regs('marketplace'))).not.toMatch(/eno\.forum/i)
  })

  // ⛔ VERSION 16 (owner, 2027-01-01: "why ads are not placed nicely why 1 after another"): its entry states every edit and what it said before.
  it('Article 17’s version 16 entry states the new ad places and the old ones — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const [v16vi, v16en] = entries(section(text(await regs(edition)), 'changelog')).slice(-2)
      expect(v16vi, edition).toContain(`có hiệu lực từ ngày ${REGULATIONS_AMENDED.inForceVi}; nội dung trước sửa đổi (phiên bản 15) được lưu tại <a href="/regulations/v15"`)
      for (const w of ['sau mỗi nhóm 6 tin đăng trên điện thoại và sau mỗi nhóm 12', 'trước đây ghi là một hàng quảng cáo', 'bỏ vị trí sau mục “Đã xem gần đây”']) expect(v16vi, edition).toContain(w)
      for (const w of ['after each block of 6 listings on a phone and of 12', 'it previously said one full-width ad row after each block of 4', 'without the one after the “Recently viewed” row']) expect(v16en, edition).toContain(w)
    }
  })

  // ⛔ VERSION 14 (owner, 2026-12-08: "both go now"): who may review a seller, and when — B, the buyer asks "I bought this" and the
  // seller confirms; A, "Chatted with this seller", rated from a conversation with no transaction, never a trust input — in
  // Article 6, with Step 6 of Article 7 pointing there, on BOTH editions; Article 17's newest entry says what changed.
  it('Articles 6 and 7 say who may review a seller, and when, and Article 17’s version 14 entry says so — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const html = text(await regs(edition))
      const a6 = section(html, 'buyers')
      for (const fact of [
        'được đánh giá người bán theo hai đoạn dưới đây;',
        'may review a seller as set out in the next two paragraphs;',
        'Người mua được đánh giá người bán sau khi giao dịch hoàn tất. Trong cuộc trò chuyện giữa hai bên trên sàn, người mua có thể yêu cầu người bán xác nhận việc mua hàng, thuê, học hoặc sử dụng dịch vụ đã diễn ra; khi người bán xác nhận, giao dịch được coi là đã hoàn tất và được cả hai bên xác nhận.',
        'kể cả khi người bán xác nhận việc mua theo yêu cầu của người mua, được ghi “Người mua đã xác minh” và được tính vào điểm uy tín của người bán;',
        'được ghi “Thuê đã xác nhận”, “Buổi học đã xác nhận” hoặc “Dịch vụ đã xác nhận” và không được tính vào điểm uy tín.',
        'A buyer may review a seller after a completed transaction. In their conversation on the platform, the buyer may ask the seller to confirm that a purchase, rental, lesson or service took place; once the seller confirms, the transaction counts as completed and confirmed by both parties.',
        'A review after a purchase, including one the seller confirmed at the buyer’s request, reads “Verified buyer” and counts toward the seller’s trust score;',
        'a review after a confirmed rental, lesson or service reads “Confirmed rental”, “Confirmed lesson” or “Confirmed service” and does not count toward it.',
        'Người mua cũng được đánh giá cách người bán trao đổi với mình trong một cuộc trò chuyện trên sàn chưa ghi nhận giao dịch nào',
        'với điều kiện: người mua đã nhắn ít nhất 2 tin trong cuộc trò chuyện đó;',
        'tin nhắn trả lời đầu tiên của người bán trong cuộc trò chuyện đó đã được gửi từ ít nhất 3 ngày trước; tài khoản của người mua đã được tạo từ ít nhất 7 ngày trước hoặc có số điện thoại đã xác minh;',
        'chưa ghi nhận đề nghị giá được chấp nhận, yêu cầu xác nhận hay xác nhận nào theo đoạn trên; người mua chưa cho biết mình không mua; và người mua chưa để lại đánh giá như vậy cho người bán đó.',
        'Đánh giá này được ghi “Đã trò chuyện với người bán”.',
        'Đánh giá này được hiển thị cùng các đánh giá của người bán nhưng không được tính vào điểm đánh giá, số lượt đánh giá hiển thị hay điểm uy tín của người bán, và là đánh giá duy nhất của cuộc trò chuyện đó, kể cả khi sau này có giao dịch được ghi nhận trong cuộc trò chuyện.',
        'A buyer may also rate how a seller dealt with them in a conversation on the platform where no transaction is recorded, provided that:',
        'provided that: the buyer has written at least twice in that conversation;',
        'the seller’s first reply in that conversation is at least 3 days old; the buyer’s account is at least 7 days old or has a verified phone number;',
        'the listing has not been marked sold to the buyer, and no accepted offer, request or confirmation under the previous paragraph is recorded in that conversation; the buyer has not said they did not buy; and the buyer has not already left such a review of that seller. Such a review reads “Chatted with this seller”.',
        'It is shown with the seller’s reviews but counts neither in the seller’s shown rating and number of reviews nor toward the trust score, and it remains that conversation’s only review, even if a transaction is recorded there later.',
      ]) expect(a6, `${edition}: ${fact.slice(0, 40)}`).toContain(fact)
      // Version 13's words are gone from the text in force (Article 17 quotes them as history).
      expect(a6, edition).not.toMatch(/sau khi giao dịch hoàn tất; và|after a completed transaction; and/)
      const a7 = section(html, 'process')
      expect(a7, edition).toContain('Bước 6 — Sau giao dịch: người bán đánh dấu tin đã bán, hoặc xác nhận trong cuộc trò chuyện việc mua hàng, thuê, học hoặc sử dụng dịch vụ đã diễn ra; người mua có thể đánh giá người bán theo Điều 6; mọi vướng mắc được xử lý theo Điều 12.')
      expect(a7, edition).toContain('Step 6 — Afterwards: the seller marks the listing sold, or confirms in the conversation that the purchase, rental, lesson or service took place; the buyer may review the seller as set out in Article 6; anything that goes wrong is handled under Article 12.')
      // Version 14's entry, newest: four edits, and what the amended sentences said before.
      const [v14vi, v14en] = entries(section(html, 'changelog')).slice(-6, -4)
      expect(v14vi, edition).toContain(`Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 09/12/2026; nội dung trước sửa đổi (phiên bản 13) được lưu tại <a href="/regulations/v13"`)
      expect(v14vi, edition).toContain('(1) sửa đổi quyền của người mua tại Điều 6: người mua được đánh giá người bán theo hai đoạn tiếp theo của Điều này (trước đây ghi là người mua được đánh giá người bán sau khi giao dịch hoàn tất)')
      expect(v14vi, edition).toContain('(2) bổ sung tại Điều 6 đoạn về đánh giá sau giao dịch')
      expect(v14vi, edition).toContain('(3) bổ sung tại Điều 6 đoạn về đánh giá cuộc trò chuyện')
      expect(v14vi, edition).toContain('(4) sửa đổi Bước 6 tại Điều 7')
      expect(v14vi, edition).toContain('(trước đây ghi là người bán đánh dấu tin đã bán và người mua có thể đánh giá người bán)')
      expect(v14en, edition).toContain(`Amendments published on and in force from 9 December 2026; the previous text (version 13) is archived at <a href="/regulations/v13"`)
      expect(v14en, edition).toContain('(1) amend the buyers’ rights in Article 6: a buyer may review a seller as set out in the two paragraphs that follow (it previously said that a buyer may review a seller after a completed transaction)')
      expect(v14en, edition).toContain('a review after a purchase, including one the seller confirmed at the buyer’s request, reads “Verified buyer” and counts toward the seller’s trust score, and one after a confirmed rental, lesson or service does not')
      expect(v14en, edition).toContain('such a review reads “Chatted with this seller”, is shown with the seller’s reviews but counts neither in the seller’s shown rating and number of reviews nor toward the trust score, and remains that conversation’s only review')
      expect(v14en, edition).toContain('(4) amend Step 6 of Article 7: afterwards the seller marks the listing sold, or confirms in the conversation that the purchase, rental, lesson or service took place, and the buyer may review the seller as set out in Article 6 (it previously said that the seller marks the listing sold and the buyer may review the seller)')
      expect(`${v14vi} ${v14en}`, edition).not.toMatch(/eno\.forum|itinerar|PayPal/i)
    }
  })

  // ⛔ eno.vn ONLY: eno.forum's operator is another (pending) entity, so version 5 changed nothing in its text, and says so.
  it('version 5 left eno.forum’s text as it was, and Article 17 says so', async () => {
    const forum = await regs('services')
    for (const id of ['scope', 'activity', 'process', 'fees', 'moderation', 'liability', 'ranking']) {
      const t = text(section(forum, id))
      expect(t, id).not.toContain('đối tác dịch vụ')
      expect(t, id).not.toContain('service partner')
      expect(t, id).not.toMatch(/\b1[05]%|\b20%/)
    }
    expect(text(section(forum, 'fees'))).toContain('Việc đăng tin, duyệt tin và liên hệ người bán')
    expect(text(section(forum, 'fees'))).toContain('Posting, browsing and contacting sellers')
    // Version 6 then removed Article 7's availability check on both editions (the test above).
    expect(text(section(forum, 'process'))).not.toContain('Việc hỗ trợ này')
    const log = text(section(forum, 'changelog'))
    expect(log).toContain('Phiên bản 5 được công bố và có hiệu lực từ ngày 03/11/2026; nội dung tại')
    expect(log).toContain('không thay đổi so với phiên bản 4, được lưu tại <a href="/regulations/v4"')
    expect(log).not.toContain('Nội dung sửa đổi, bổ sung gồm: (1) bổ sung dịch vụ đối tác')
  })

  // ⛔ VERSION 5 STATES THE OFFER partner.eno.vn SELLS (owner, 2026-11-03). Every rate, base and limit, in both languages:
  // a rate moved here or on the partner page without the other is a false published price (Article 8).
  it('Articles 3 and 8 state the partner services and their rates, in both languages', async () => {
    const html = await regs()
    const a3 = text(section(html, 'activity'))
    expect(a3).toContain('Dịch vụ đối tác. Người bán hoặc bên cho thuê đã ký thoả thuận với đơn vị vận hành')
    expect(a3).toContain('Partner service. A seller or landlord that has signed an agreement with the operator')
    expect(a3).toContain('cho thuê căn hộ, nhà và văn phòng với hợp đồng thuê từ 6 tháng trở lên')
    expect(a3).toContain('Đối tác dịch vụ tự thương lượng, chốt giao dịch và ký hợp đồng; đơn vị vận hành không thương lượng, không chốt giao dịch và không ký hợp đồng thay mặt bất kỳ bên nào.')
    expect(a3).toContain('The service partner negotiates, closes the deal and signs any contract itself; the operator does not negotiate, close a deal or sign a contract for anyone.')
    // Article 1 keeps "buyers and sellers negotiate directly": the partner closes, and eno only takes first enquiries (owner, 2026-11-03).
    expect(text(section(html, 'scope'))).toContain('thương lượng và hoàn tất giao dịch trực tiếp với nhau, trên sàn hoặc trên trang nguồn; với tin thuộc dịch vụ đối tác tại Điều 3, đơn vị vận hành có thể trao đổi ban đầu với người mua, người thuê thay mặt đối tác dịch vụ. Đơn vị vận hành sàn')
    expect(text(section(html, 'scope'))).toContain('complete the transaction directly, on the platform or on the source site; for a listing under the partner service in Article 3, the operator may handle first enquiries on the service partner’s behalf. The platform operator')
    expect(a3).toContain('and apartments, houses and offices on leases of 6 months or longer')
    expect(a3).toContain('không thu và không giữ tiền của người mua, người thuê')
    expect(a3).toContain('neither collects nor holds a buyer’s or tenant’s money')
    const a8 = text(section(html, 'fees'))
    for (const fact of [
      'Việc tự đăng tin, duyệt tin và liên hệ người bán',
      'Posting one’s own listings, browsing and contacting sellers',
      'đã bao gồm thuế giá trị gia tăng',
      'include value-added tax',
      'Đồ đã qua sử dụng, cho thuê tài sản không phải bất động sản', '10%', 'Giá bán, hoặc tổng giá trị hợp đồng thuê', 'Sale price, or the whole rental contract',
      'Khi chốt giao dịch', 'When the deal closes',
      // The fee reaches only customers eno sent, and the agreement defines a close.
      'khi chốt giao dịch với khách do đơn vị vận hành gửi', 'when they close a deal with a customer the operator sent',
      'Thoả thuận đã ký quy định cách xác định giao dịch đã chốt', 'The signed agreement sets how a closed deal is identified and reported',
      'hợp đồng từ 1 năm trở lên', 'lease of 1 year or longer', '20%',
      'hợp đồng từ 6 tháng đến dưới 1 năm', 'lease of 6 months to under 1 year', '15%',
      'Giá thuê một tháng', 'One month’s rent',
      'Giao dịch không chốt thì không phát sinh phí.', 'A deal that does not close incurs no fee.',
      'kể cả với căn hộ, nhà và văn phòng', 'including for apartments, houses and offices',
      'Nếu sau này có dịch vụ thu phí khác', 'If other paid services',
    ]) expect(a8).toContain(fact)
    // No "Ad" label on these listings, and no calling them advertising (owner, 2026-11-03).
    for (const id of ['activity', 'fees']) expect(text(section(html, id))).not.toMatch(/dịch vụ quảng cáo|rental advertising|quản lý tin|managed listing/i)
    const a14 = text(section(html, 'ranking'))
    expect(a14).toContain('Việc trả phí dịch vụ đối tác tại Điều 8 không đem lại vị trí hiển thị và không phải là tiêu chí xếp hạng.')
    expect(a14).toContain('Paying the partner service fees in Article 8 buys no display position and is not a ranking criterion.')
  })

  it('Article 17’s version 4 entry lists every Article 14 edit, in both languages', async () => {
    const [, , , , v4vi, v4en] = entries(text(section(await regs(), 'changelog')))
    for (const edit of [
      'bổ sung tại Điều 14 quy định về tin đăng liên hệ qua sàn',
      'cùng mục “Dành cho bạn” ở mọi nơi mục này xuất hiện, không bao gồm tin đăng có nút dẫn người sử dụng sang một trang web khác (mọi tin đăng liên kết theo Điều 3 và tin đăng được đặt chỗ hoặc mua trên trang web riêng của đối tác)',
      'vẫn được hiển thị trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán',
      'mục “Đã xem gần đây” không thay đổi',
      'việc xếp xen kẽ không ẩn tin nào (trước đây ghi là không tin nào bị ẩn)',
      'mục hiển thị các tin liên hệ qua kênh nhắn tin của sàn đang được quan tâm nhiều, giống nhau với mọi người (trước đây ghi là các tin đang được quan tâm nhiều)',
    ]) expect(v4vi).toContain(edit)
    for (const edit of [
      'add to Article 14 the rule on listings contacted through the platform',
      'and the “For You” rail wherever it appears, do not include listings whose button takes the user to another website (every linked listing under Article 3, and listings booked or bought on a partner’s own website)',
      'those listings are still shown in their category, in search results and on the seller’s storefront',
      'the “Recently viewed” rail is unchanged',
      'the interleaving hides no listing (it previously said that no listing is hidden)',
      'the rail shows the listings contacted through the platform’s messaging that are currently drawing the most interest, the same for everyone (it previously said the listings currently drawing the most interest)',
    ]) expect(v4en).toContain(edit)
  })

  // ⛔ ARTICLE 14 (version 4) SAYS WHAT THE HOME PAGE DOES (src/lib/in-app-listing.ts IN_APP_ONLY, owner 2026-10-28) AND
  // WHAT /legal/ranking #home SAYS: only listings contacted through the platform, on the home feed, its rails and For You.
  it('Article 14 states the in-app rule, and no longer says no listing is hidden — in both languages', async () => {
    const r = text(section(await regs(), 'ranking'))
    expect(r).toContain('Tin đăng liên hệ qua sàn. Phần tin đăng theo thứ tự mặc định ở trang chủ, mục “Doanh nghiệp nổi bật” và các mục tin theo từng danh mục ở trang chủ, cùng mục “Dành cho bạn” ở mọi nơi mục này xuất hiện, chỉ gồm tin đăng mà người sử dụng liên hệ người bán qua kênh nhắn tin của sàn; tin đăng có nút dẫn người sử dụng sang một trang web khác — mọi tin đăng liên kết theo Điều 3 và tin đăng được đặt chỗ hoặc mua trên trang web riêng của đối tác — không xuất hiện ở các vị trí này.')
    expect(r).toContain('Các tin đăng đó vẫn được hiển thị trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán. Quy định này không áp dụng cho mục “Đã xem gần đây”.')
    expect(r).toContain('Listings contacted through the platform. The home page’s default feed, its “Outstanding businesses” rail and its per-category rails, and the “For You” rail wherever it appears, show only listings whose seller the user contacts through the platform’s messaging; a listing whose button takes the user to another website — every linked listing under Article 3, and any listing booked or bought on a partner’s own website — does not appear in them.')
    expect(r).toContain('Such listings are still shown in their category, in search results and on the seller’s storefront. This rule does not apply to the “Recently viewed” rail.')
    expect(r).toContain('thứ tự theo điểm được giữ nguyên và việc xếp xen kẽ không ẩn tin nào')
    expect(r).toContain('within each round the score order is kept and the interleaving hides no listing')
    expect(r).not.toContain('không tin nào bị ẩn')
    expect(r).not.toContain('no listing is hidden')
    expect(r).toContain('Khi tuỳ chọn này tắt, mục hiển thị các tin liên hệ qua kênh nhắn tin của sàn đang được quan tâm nhiều, giống nhau với mọi người.')
    expect(r).toContain('With personalisation off, the rail shows the listings contacted through the platform’s messaging that are currently drawing the most interest, the same for everyone.')
    // The rule is the platform's, not the commission's: commission stays no ranking criterion.
    expect(r).toContain('whether a listing can earn a commission is not a ranking criterion')
  })

  it('Article 17’s version 3 entry lists every Article 14 edit, in both languages', async () => {
    const [, , v3vi, v3en] = entries(text(section(await regs(), 'changelog')))
    for (const edit of [
      'kết quả được xếp theo hai nhóm',
      'hoặc trong tên của mục mà tin được đăng',
      'các tin bằng điểm nhau chỉ được xếp xen kẽ trong cùng một nhóm',
      'trước đây ghi là các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã, thương hiệu hoặc danh mục của chính tin đó được xếp trước, như một nhóm',
      'các từ chỉ tình trạng hàng hoá',
      'tin cho thuê xe dẫn từ các nền tảng và cửa hàng cho thuê xe',
      'tin tuyển dụng, tin cho thuê xe do thành viên tự đăng trên sàn vẫn giữ vị trí riêng',
      'ít nhất hai trong bốn vị trí đầu tiên và ít nhất bốn trong mười hai vị trí đầu tiên là đồ đã qua sử dụng',
    ]) expect(v3vi).toContain(edit)
    for (const edit of [
      'results are ordered in two groups',
      'or the name of the aisle they are listed in',
      'with listings of equal score interleaved within a group only',
      'it previously put the listings containing every search word in their own title, model, brand or category first, as one group',
      'words that describe condition',
      'vehicle rentals linked from rental platforms and shops',
      'job postings and vehicle rentals members post on the platform themselves keep their poster’s own seat',
      'at least two of the first four positions and at least four of the first twelve are second-hand goods for sale',
    ]) expect(v3en).toContain(edit)
  })

  // ⛔ ARTICLE 14 (version 3) SAYS WHAT THE RANKER DOES AND WHAT /legal/ranking SAYS (UX program 2):
  // keyword-rank.ts's two tiers, search-synonyms.ts's condition words, feed-diversity.ts's vehicle seat, and the
  // home feed's second-hand floor (the home-feed package).
  it('Article 14 states the two-tier keyword order, the condition words, the vehicle seat and the home floor — in both languages', async () => {
    const r = text(section(await regs(), 'ranking'))
    for (const fact of [
      'kết quả được xếp theo hai nhóm. Nhóm thứ nhất gồm các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã hoặc thương hiệu của chính tin đó, hoặc trong tên của mục mà tin được đăng; nhóm thứ hai gồm các tin cần đến danh mục của tin mới khớp được một trong các từ khoá',
      'việc chia nhóm không làm thay đổi tỷ trọng này',
      'các tin bằng điểm nhau được xếp xen kẽ theo người bán và mẫu sản phẩm, chỉ trong phạm vi cùng một nhóm',
      'Các từ chỉ tình trạng hàng hoá, như “second hand”, “used”, “cũ”, “đồ cũ” hoặc “đã qua sử dụng”, không được dùng để tìm trong nội dung tin đăng và không lọc kết quả theo tình trạng',
      'Khi từ khoá chỉ gồm những từ này, kết quả là các món hàng đang được đăng bán',
      'Tình trạng hoặc loại tin do người sử dụng tự chọn trong bộ lọc vẫn được áp dụng như bình thường',
      'tin cho thuê xe dẫn từ các nền tảng và cửa hàng cho thuê xe dùng chung một vị trí',
      'Tin tuyển dụng và tin cho thuê xe do thành viên tự đăng trên sàn vẫn giữ vị trí riêng của người đăng',
      'Khi người sử dụng mở riêng mục eSIM, danh mục Việc làm hoặc một mục cho thuê xe',
      'Ở trang chủ, theo thứ tự mặc định, khi có đủ tin, ít nhất hai trong bốn vị trí đầu tiên và ít nhất bốn trong mười hai vị trí đầu tiên là đồ đã qua sử dụng đang được đăng bán',
    ]) expect(r).toContain(fact)
    for (const fact of [
      'results are ordered in two groups. The first group is the listings whose own title, model or brand, or the name of the aisle they are listed in, contains every search word; the second is the listings that need their category to match one of the words',
      'the grouping does not change those weights',
      'listings with equal scores are interleaved by seller and by product model, within the same group only',
      'Words that describe condition, such as “second hand”, “used”, “cũ”, “đồ cũ” or “đã qua sử dụng”, are not looked for in the listing text and do not filter results by condition',
      'A search made only of such words shows the items for sale.',
      'A condition or listing type the user picks in the filters applies as usual.',
      'vehicle rentals linked from rental platforms and shops share one',
      'Job postings and vehicle rentals that members post on the platform themselves keep their poster’s own seat',
      'When the user opens the eSIM aisle, the Jobs category or a vehicle-rental aisle itself',
      'On the home page, in the default order, where enough such listings exist, at least two of the first four positions and at least four of the first twelve are second-hand goods for sale.',
    ]) expect(r).toContain(fact)
    // Version 2's one-group sentence is gone from the text in force (Article 17 quotes it as history).
    expect(r).not.toContain('các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã, thương hiệu hoặc danh mục của chính tin đó được xếp trước')
    expect(r).not.toContain('listings that contain every search term in their own title, model, brand or category come first')
    expect(r).not.toContain('as do job postings linked from job boards, so that')
    // The weights are still where /legal/ranking publishes them.
    expect(r).toContain('<a href="/legal/ranking"')
  })

  it('Article 14 and its Article 17 entry are the same on eno.forum', async () => {
    const forum = text(await regs('services'))
    expect(section(forum, 'ranking')).toContain('kết quả được xếp theo hai nhóm')
    expect(section(forum, 'ranking')).toContain('ít nhất hai trong bốn vị trí đầu tiên')
    expect(section(forum, 'ranking')).toContain('Tin đăng liên hệ qua sàn.')
    expect(section(forum, 'changelog')).toContain(`(phiên bản 2) được lưu tại <a href="/regulations/v2"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 3) được lưu tại <a href="/regulations/v3"`)
    expect(section(forum, 'changelog')).toContain(`phiên bản 4, được lưu tại <a href="/regulations/v4"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 5) được lưu tại <a href="/regulations/v5"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 6) được lưu tại <a href="/regulations/v6"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 7) được lưu tại <a href="/regulations/v7"`)
    expect(section(forum, 'changelog')).toContain('bổ sung tại Điều 14 quy định về tin đăng liên hệ qua sàn')
    expect(section(forum, 'changelog')).toContain(`(phiên bản 8) được lưu tại <a href="/regulations/v8"`)
    expect(section(forum, 'changelog')).toContain('bổ sung tại Điều 14 quy định về quảng cáo hiển thị của Google')
    expect(section(forum, 'changelog')).toContain('sửa đổi đoạn về cách hiển thị quảng cáo của Google tại Điều 14')
    expect(section(forum, 'changelog')).toContain(`(phiên bản 9) được lưu tại <a href="/regulations/v9"`)
    expect(section(forum, 'changelog')).toContain('bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về quảng cáo trong ứng dụng')
    expect(section(forum, 'changelog')).toContain(`(phiên bản 10) được lưu tại <a href="/regulations/v10"`)
    expect(section(forum, 'changelog')).toContain('sửa đổi đoạn về quảng cáo hiển thị của Google tại Điều 14, về vị trí quảng cáo trong danh sách tin đăng')
    expect(section(forum, 'changelog')).toContain(`(phiên bản 11) được lưu tại <a href="/regulations/v11"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 12) được lưu tại <a href="/regulations/v12"`)
    expect(section(forum, 'changelog')).toContain(`(phiên bản 14) được lưu tại <a href="/regulations/v14"`)
    expect(section(forum, 'changelog')).toContain('bổ sung tại Điều 6 đoạn về đánh giá cuộc trò chuyện')
    expect(section(forum, 'ranking')).toContain('Quảng cáo hiển thị của Google.')
    expect(section(forum, 'ranking')).toContain('Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể cài đặt cookie.')
    expect(section(forum, 'ranking')).toContain('Trong ứng dụng di động của sàn, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, quảng cáo của Google luôn là quảng cáo không được cá nhân hóa')
    expect(section(forum, 'ranking')).toContain('một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại')
    const head = forum.slice(0, forum.indexOf('<nav>'))
    expect(head).toContain(`Quy chế hoạt động, phiên bản 16, có hiệu lực từ ngày ${REGULATIONS_AMENDED.inForceVi}`)
  })

  it('META with a notice window (the default): says the previous version governs until the in-force date', async () => {
    const mod = await page<{ default: () => React.ReactElement }>('./regulations/page', 'en', 'marketplace', true)
    const html = text(renderToStaticMarkup(mod.default()))
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain(`Quy chế hoạt động, phiên bản ${REGULATIONS_VERSION}, sửa đổi công bố ngày 01/10/2026, có hiệu lực từ ngày 07/10/2026 (xem Điều 17); trước ngày đó, phiên bản ${REGULATIONS_PREVIOUS_VERSION} vẫn là bản đang áp dụng`)
    expect(head).toContain(`<a href="/regulations/v${REGULATIONS_PREVIOUS_VERSION}"`)
  })

  // ⛔ eno.forum is the edition that will NEVER register with Bộ Công Thương as an intermediary platform
  // (regulations/page.tsx, the Article 2 note), so its Quy chế may not state the duty, promise re-filing,
  // or log either edit (2026-10-01 review).
  it('keeps the MoIT intermediary-platform registration out of eno.forum’s Articles 4, 15 and 17', async () => {
    const forum = text(await regs('services'))
    for (const id of ['operator-duties', 'amendments', 'changelog']) {
      const s = section(forum, id)
      expect(s, id).not.toContain('đăng ký nền tảng thương mại điện tử trung gian')
      expect(s, id).not.toContain('Ministry of Industry and Trade as an intermediary e-commerce platform')
      expect(s, id).not.toContain('re-filing of each change with the Ministry of Industry and Trade')
      expect(s, id).not.toContain('is filed with the Ministry as an amendment to that registration')
      expect(s, id).not.toContain('sửa đổi, bổ sung đăng ký với Bộ Công Thương')
    }
    expect(section(forum, 'operator-duties')).toContain('thực hiện các thủ tục đăng ký, thông báo với cơ quan nhà nước có thẩm quyền mà pháp luật yêu cầu')
    expect(section(forum, 'changelog')).toContain('nêu nghĩa vụ đăng ký, thông báo của đơn vị vận hành tại Điều 4')
    // …while eno.vn, the edition that IS registering, keeps all three.
    const vn = text(await regs())
    expect(section(vn, 'operator-duties')).toContain('đăng ký nền tảng thương mại điện tử trung gian với Bộ Công Thương')
    expect(section(vn, 'amendments')).toContain('sửa đổi, bổ sung đăng ký với Bộ Công Thương trong thời hạn 20 ngày làm việc')
    expect(section(vn, 'changelog')).toContain('việc thực hiện thủ tục sửa đổi, bổ sung đăng ký với Bộ Công Thương sau mỗi lần thay đổi')
  })
})

describe('/legal/ranking', () => {
  async function ranking(lang: 'en' | 'vi') {
    const mod = await page<typeof import('./legal/ranking/ranking-content')>('./legal/ranking/ranking-content', lang)
    return renderToStaticMarkup(<mod.RankingContent diversityWindow={60} />)
  }
  const importRegs = () => page<{ default: () => React.ReactElement }>('./regulations/page', 'vi')

  it('no longer denies the For You rail or implies featured placement can be bought', async () => {
    const html = await ranking('en')
    expect(html).not.toContain('cannot be increased by paying more')
    expect(html).not.toContain('always visibly labelled')
    expect(html).not.toContain('no result is reordered based on who you are')
    expect(html).not.toContain('No listing is featured today')
    expect(html).not.toContain('it will be labelled')
    expect(html).toContain('never sold')
    expect(html).toContain('For You')
    expect(html).toContain('Recently viewed rail on the home page and on listing pages')
    expect(html).toContain('The only exceptions are the For You and Recently viewed rails')
    expect(html).not.toContain('the one rail that can adapt to you')
    expect(html).toContain('the first 60 positions')
    // ⚠️ ITS OWN DATE (ranking-disclosure.ts RANKING_DISCLOSURE_UPDATED, set on deploy day), not the legal
    // amendment's: the disclosure follows the code and changed after 01/10/2026 (UX program 2).
    expect(html).toContain(`Last updated: ${dateEn(RANKING_DISCLOSURE_UPDATED)}`)
    expect(html).not.toContain(`Last updated: ${AMENDED.publishedEn}`)
    // The brand rule is applied to each returned page (api/listings/route.ts `ordered`), never across pages.
    expect(text(html)).toContain('each page of results puts that brand’s listings in your category ahead of the rest of that page')
  })

  it('renders the curated Vietnamese', async () => {
    const html = await ranking('vi')
    expect(html).toContain('Dành cho bạn')
    expect(html).toContain('Đã xem gần đây')
    expect(html).not.toContain('Hiện chưa có tin nào là tin nổi bật')
    expect(html).toContain('Điểm uy tín của bạn')
    expect(html).toContain('Điểm uy tín của người bán')
    expect(html).not.toMatch(/tin cậy|Ô tin đăng|[Dd]ải /)
    expect(html).toContain('trong mỗi trang kết quả')
  })

  // UX program 2 (2026-10-04): the disclosure follows the code — keyword-rank.ts's title tier (MatchClass),
  // the condition words (search-synonyms.ts splitConditionWords) and the vehicle storefronts' shared seat
  // (feed-diversity.ts SHARED_SEAT_SELLERS). ⚖️ Article 14 of /regulations says the same since version 3
  // (2026-10-05) — the /regulations tests above pin it, and the agreement test below holds the two together.
  it('states the title tier, the condition words and the vehicle seat, in both languages', async () => {
    const en = text(await ranking('en'))
    expect(en).toContain('listings come first when every word you typed is in their own title, model or brand, or is the name of the aisle they are listed in; then come listings that need their category for one of the words')
    expect(en).toContain('are not looked for in the listing text and do not filter by condition')
    expect(en).toContain('A search made only of such words shows the items for sale.')
    // The withdrawn "not new" narrowing (commit gate, 2026-10-04) is no longer described.
    expect(en).not.toContain('items for sale that give no condition')
    expect(en).toContain('vehicle rentals linked from rental platforms and shops')
    const vi = text(await ranking('vi'))
    expect(vi).toContain('hoặc là tên của mục mà tin được đăng, sẽ được xếp trước; tiếp theo là các tin cần đến danh mục của tin để khớp một trong các từ')
    expect(vi).toContain('không được dùng để tìm trong nội dung tin và không lọc theo tình trạng')
    expect(vi).toContain('kết quả là các món hàng đang được đăng bán')
    expect(vi).toContain('tin cho thuê xe dẫn từ các nền tảng, cửa hàng cho thuê xe')
  })

  // UX program 2, plan C7 (owner 2026-10-05): the home feed's goods seats. The words ARE feed-diversity.ts
  // GOODS_SEATS — change one and this fails until the other follows. ⚖️ Quy chế v3 Article 14 states the same
  // rule (tested below), and ships in the same commit as the code.
  it('states the home feed’s goods seats in both languages, in the numbers the code uses', async () => {
    const { GOODS_SEATS } = await import('@/lib/feed-diversity')
    expect(GOODS_SEATS).toEqual([{ within: 4, min: 2 }, { within: 12, min: 4 }])
    expect(text(await ranking('en'))).toContain('On the home page, in the default order, at least two of the first four listings and four of the first twelve are second-hand goods for sale, when there are enough of them.')
    expect(text(await ranking('vi'))).toContain('Ở trang chủ, theo thứ tự mặc định, ít nhất hai trong bốn tin đầu tiên và bốn trong mười hai tin đầu tiên là đồ đã qua sử dụng đang được đăng bán, khi có đủ tin như vậy.')
  })

  it('prints its own last-updated date, in both languages, later than the amendment it outlived', async () => {
    expect(RANKING_DISCLOSURE_UPDATED).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    // The disclosure changed after the October 2026 amendment was published (01/10/2026) — never
    // LEGAL_AMENDMENT.published: that constant moves on with the next Terms amendment, this fact does not.
    expect(RANKING_DISCLOSURE_UPDATED > '2026-10-01').toBe(true)
    expect(text(await ranking('vi'))).toContain(`Cập nhật lần cuối: ${dateVi(RANKING_DISCLOSURE_UPDATED)}`)
  })

  // ⛔ ONE DATE FOR ONE DEPLOY (2026-11-30, as on 2026-10-05 for version 3 and 2026-10-28 for version 4): the Google AdSense
  // ads reach this page ("Ads and commission", the opening line) and Quy chế Article 14 together, so the page's date IS the Quy
  // chế amendment's — the placeholder the deployer sets once. Version 9 (the same day: Google's ads for every visitor) changes
  // "Ads and commission" again and keeps the tie, and so do version 10 (the same day again: Google's ads in the apps) and version
  // 11 (the same day once more: the feeds' native ad placements). Version 12 (02/12/2026, retention) left the page on their day.
  // Version 13 (03/12/2026: more places for Google's ads, and "Remove ads") changes "Ads and commission" and ties it again. Only
  // while version 13 is current: a later Quy chế amendment must not re-date this page — version 14 (09/12/2026, who may review a
  // seller) leaves it on version 13's 03/12/2026, a literal. (Versions 5 to 7 left it on version 4's 29/10/2026.)
  // Version 15 (01/01/2027: twice the places for Google's ads) changes this page with the Quy chế, on the same day.
  it('is dated with the Quy chế’s version 15 while that is the newest amendment', () => {
    if ((REGULATIONS_VERSION as string) === '16') expect(RANKING_DISCLOSURE_UPDATED).toBe(REGULATIONS_AMENDMENT.published)
    expect(RANKING_DISCLOSURE_UPDATED >= '2027-01-01').toBe(true)
  })

  // ⛔ GOOGLE ADSENSE (Quy chế v8, owner 2026-11-29; v9, owner 2026-11-30: "no need to ask just serve everyone"): the "Ads and
  // commission" section names eno's own paid ads and Google's display ads — fixed, labelled places, never ranked among
  // listings, no effect on their order, shown to every website visitor and personalised only with Advertising — and the
  // opening line no longer says placement is not sold. ⛔ v10 (owner, 2026-11-30: "ios and android apps next they should show
  // ads too"): the apps too, from iOS 1.4 and Android 1.0.6, always non-personalised there. ⛔ v11 (owner, 2026-11-30: "… no more
  // than 1 ad per 10 products scrolled"): the feeds' places — a row after page one, then ad cards, rows in the list, none in the
  // map or video views. ⛔ v13 (owner, 2026-12-03: "also double the frequency of adds"): a card and a list row per six listings, the
  // public pages' places, and "Remove ads" on Google's word.
  it('names eno’s own ads and Google AdSense in “Ads and commission”, and no longer says placement is not sold — both languages', async () => {
    const en = text(await ranking('en'))
    const commission = en.match(/<section id="commission">[\s\S]*?<\/section>/)?.[0] ?? ''
    for (const fact of [
      'Ads sold by the platform itself — an advertiser’s own ad card, or a listing its shop pays to promote — appear only in the places set out at /advertising-policy, and always carry an “Ad” label. Paying for one does not change any listing’s score.',
      'Google ads (Google AdSense) appear on the website and, from iOS app version 1.4 and Android app version 1.0.6, in our apps, in the same fixed places. In the grid view of the home, category and search results: a row after the first page of 12 cards, then, from the second page, a full-width ad row after each block of 6 listings on a phone and of 12 on a wider screen.',
      'In the list view there is a row after every 8 listings; the map and video views have none. Public pages have up to six spaces in a guide or article (and one beside a long one on a wide screen), four on topic pages and the list of guides, two on listing pages, model price pages and tools, and one on help articles and school pages.',
      'Each ad is labelled “Advertisement” and carries Google’s own ad marking (such as an “Ad” badge or the AdChoices icon); in the feeds it may take the look of the feed. “Remove ads” beside an ad turns Google’s ads off in that browser or app only when Google confirms that this site is in your Google favorites.',
      'Google’s ads are not listings: they are never ranked among listings and never change the order of the listings around them. Unless “Remove ads” turned them off, they appear for every visitor of the website and of our apps from those versions; switching on Advertising in the cookie settings only lets Google personalise them on the website — in the apps they are always non-personalised.',
    ]) expect(commission).toContain(fact)
    // Version 8's consent-only sentence is gone, and so is version 9's "never in our apps".
    expect(commission).not.toMatch(/They load only if you switch on Advertising|nothing is requested from Google|on the website only|never in our apps|at the end of each page of 12 cards|10 listings|one space each/)
    expect(en).toContain('does not sell ranking: no listing’s score can be bought. Paid ads appear only in their own labelled places, described under “Ads and commission” below.')
    expect(en).not.toContain('does not sell placement')
    expect(en).not.toContain('no listing appears higher because someone paid for it')
    const vi = text(await ranking('vi'))
    const commissionVi = vi.match(/<section id="commission">[\s\S]*?<\/section>/)?.[0] ?? ''
    for (const fact of [
      'Quảng cáo do chính sàn bán — thẻ quảng cáo của bên quảng cáo, hoặc tin đăng mà cửa hàng trả phí để quảng bá — chỉ xuất hiện tại các vị trí nêu tại /advertising-policy, và luôn có nhãn “Quảng cáo”.',
      'Quảng cáo của Google (Google AdSense) xuất hiện trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng của chúng tôi, tại cùng các vị trí cố định. Ở chế độ xem lưới của kết quả ở trang chủ, trang danh mục và tìm kiếm: một hàng sau trang đầu tiên gồm 12 thẻ, rồi từ trang thứ hai, một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại và 12 tin đăng trên màn hình rộng hơn.',
      'Ở chế độ xem danh sách, có một hàng sau mỗi 8 tin đăng; chế độ xem bản đồ và chế độ xem video không có quảng cáo.',
      'tối đa sáu vị trí trong bài hướng dẫn và bài viết (thêm một vị trí bên cạnh bài dài trên màn hình rộng), bốn vị trí trên trang chủ đề và trang danh sách bài hướng dẫn, hai vị trí trên trang tin đăng, trang giá theo mẫu sản phẩm và công cụ, và một vị trí trên bài trợ giúp và trang trường học.',
      'Nút “Tắt quảng cáo” bên cạnh quảng cáo chỉ tắt quảng cáo của Google trong trình duyệt hoặc ứng dụng đó khi Google xác nhận website này có trong mục yêu thích của bạn trên Google.',
      'Quảng cáo của Google không phải là tin đăng: chúng không bao giờ được xếp hạng cùng tin đăng và không làm thay đổi thứ tự của các tin đăng xung quanh. Trừ khi đã được tắt bằng nút “Tắt quảng cáo”, quảng cáo này hiển thị cho mọi người truy cập website và người dùng ứng dụng của chúng tôi từ các phiên bản đó; việc bật Quảng cáo trong phần cài đặt cookie chỉ cho phép Google cá nhân hóa quảng cáo trên website — trong ứng dụng, quảng cáo luôn không được cá nhân hóa.',
    ]) expect(commissionVi).toContain(fact)
    expect(commissionVi).not.toMatch(/chỉ được tải khi bạn bật Quảng cáo|không có yêu cầu nào được gửi tới Google|chỉ xuất hiện trên website|không bao giờ trong ứng dụng|ở cuối mỗi trang gồm 12 thẻ|10 tin đăng|có một vị trí/)
    expect(vi).toContain('không bán thứ hạng: không ai có thể trả tiền để nâng điểm xếp hạng của tin đăng.')
    expect(vi).not.toContain('không bán vị trí hiển thị')
    // The commission sentence stays as it was.
    expect(commission).toContain('Whether a listing can earn us a commission is not part of its score')
  })

  // ⛔ THE HOME PAGE'S IN-APP RULE (owner, 2026-10-28 — src/lib/in-app-listing.ts): the feed, Outstanding businesses, the
  // category rails and For You (wherever it appears) leave out every listing whose button takes the reader to another website; Recently
  // viewed does not. ⚖️ Quy chế v4 Article 14 states the same (tested above; agreement test below).
  it('states the home page’s in-app rule in its own section, in both languages, and the rotation no longer "hides nothing"', async () => {
    const en = text(await ranking('en'))
    expect(en).toContain('<a href="#home">The home page</a>')
    expect(en).toContain('<section id="home"><h2>On the home page</h2>')
    expect(en).toContain('On the home page, the feed, the Outstanding businesses and category rails, and the For You rail wherever it appears show only listings whose seller you contact through the platform’s own messaging. They leave out every listing whose button takes you to another website — linked listings from a source site, and listings booked or bought on a partner’s own website.')
    expect(en).toContain('Those listings still appear in their category, in search results and on their seller’s storefront, in the order described here. This rule does not change the Recently viewed rail.')
    expect(en).toContain('Within each round the score order is kept, and the rotation itself hides nothing')
    expect(en).not.toContain('and nothing is hidden')
    expect(en).toContain('With personalisation off, the rail shows the listings contacted through the platform that draw the most interest right now — the same for everyone.')
    const vi = text(await ranking('vi'))
    expect(vi).toContain('<section id="home"><h2>Ở trang chủ</h2>')
    expect(vi).toContain('Ở trang chủ, phần tin đăng, mục “Doanh nghiệp nổi bật”, các mục theo danh mục và mục “Dành cho bạn” ở mọi nơi mục này xuất hiện chỉ gồm các tin mà bạn liên hệ người bán qua kênh nhắn tin của sàn. Các mục này không gồm các tin có nút dẫn bạn sang một trang web khác — tin đăng liên kết từ trang nguồn và tin được đặt chỗ hoặc mua trên trang web riêng của đối tác.')
    expect(vi).toContain('Các tin đó vẫn xuất hiện trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán, theo thứ tự nêu tại trang này. Quy định này không thay đổi mục “Đã xem gần đây”.')
    expect(vi).toContain('bản thân việc chia lượt không ẩn tin nào')
    expect(vi).not.toContain('không tin nào bị ẩn')
    expect(vi).toContain('Khi tắt cá nhân hoá, mục này hiển thị những tin liên hệ qua kênh nhắn tin của sàn đang được quan tâm nhiều — giống nhau với mọi người.')
  })

  it('states the home feed’s second-hand floor, in both languages', async () => {
    const en = text(await ranking('en'))
    expect(en).toContain('On the home page, in the default order, at least two of the first four listings and four of the first twelve are second-hand goods for sale, when there are enough of them.')
    const vi = text(await ranking('vi'))
    expect(vi).toContain('Ở trang chủ, theo thứ tự mặc định, ít nhất hai trong bốn tin đầu tiên và bốn trong mười hai tin đầu tiên là đồ đã qua sử dụng đang được đăng bán, khi có đủ tin như vậy.')
  })

  // The filed text and the code-following disclosure must not disagree (ranking-content.tsx: "change one and
  // change the other"). The facts UX program 2 added, each in the curated Vietnamese of both pages.
  it('agrees with Article 14 of /regulations on every fact UX program 2 and version 4 added', async () => {
    const page = text(await ranking('vi'))
    const mod = await importRegs()
    const art14 = text(renderToStaticMarkup(mod.default())).match(/<section id="ranking">[\s\S]*?<\/section>/)?.[0] ?? ''
    for (const [onPage, inArt14] of [
      ['hoặc là tên của mục mà tin được đăng', 'hoặc trong tên của mục mà tin được đăng'],
      ['tiếp theo là các tin cần đến danh mục của tin để khớp một trong các từ', 'nhóm thứ hai gồm các tin cần đến danh mục của tin mới khớp được một trong các từ khoá'],
      ['không được dùng để tìm trong nội dung tin và không lọc theo tình trạng', 'không được dùng để tìm trong nội dung tin đăng và không lọc kết quả theo tình trạng'],
      ['kết quả là các món hàng đang được đăng bán', 'kết quả là các món hàng đang được đăng bán'],
      ['tin cho thuê xe dẫn từ các nền tảng, cửa hàng cho thuê xe', 'tin cho thuê xe dẫn từ các nền tảng và cửa hàng cho thuê xe'],
      ['ít nhất hai trong bốn tin đầu tiên và bốn trong mười hai tin đầu tiên là đồ đã qua sử dụng đang được đăng bán', 'ít nhất hai trong bốn vị trí đầu tiên và ít nhất bốn trong mười hai vị trí đầu tiên là đồ đã qua sử dụng đang được đăng bán'],
      // Version 4 (2026-10-29): the home page's in-app rule, its four surfaces, and the trail it leaves alone.
      ['mục “Doanh nghiệp nổi bật”, các mục theo danh mục và mục “Dành cho bạn” ở mọi nơi mục này xuất hiện', 'mục “Doanh nghiệp nổi bật” và các mục tin theo từng danh mục ở trang chủ, cùng mục “Dành cho bạn” ở mọi nơi mục này xuất hiện'],
      ['không gồm các tin có nút dẫn bạn sang một trang web khác', 'tin đăng có nút dẫn người sử dụng sang một trang web khác'],
      ['được đặt chỗ hoặc mua trên trang web riêng của đối tác', 'được đặt chỗ hoặc mua trên trang web riêng của đối tác'],
      ['vẫn xuất hiện trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán', 'vẫn được hiển thị trong danh mục của tin, trong kết quả tìm kiếm và tại gian hàng của người bán'],
      ['Quy định này không thay đổi mục “Đã xem gần đây”', 'Quy định này không áp dụng cho mục “Đã xem gần đây”'],
      ['liên hệ người bán qua kênh nhắn tin của sàn', 'liên hệ người bán qua kênh nhắn tin của sàn'],
      // Versions 8 to 11 (2026-11-30) and 13 (2026-12-03): Google AdSense — the places (v13), "Remove ads" (v13), the label, outside the ranking, every visitor and
      // personalised only with Advertising, the apps from iOS 1.4 / Android 1.0.6 always non-personalised — and eno's own ads.
      ['từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng của chúng tôi', 'từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, trong ứng dụng di động của sàn'],
      ['trong ứng dụng, quảng cáo luôn không được cá nhân hóa', 'quảng cáo của Google luôn là quảng cáo không được cá nhân hóa'],
      ['một hàng sau trang đầu tiên gồm 12 thẻ', 'một hàng ngang sau trang đầu tiên gồm 12 thẻ'],
      ['một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại', 'một hàng quảng cáo chiếm trọn chiều ngang sau mỗi nhóm 6 tin đăng trên điện thoại'],
      ['một hàng sau mỗi 8 tin đăng', 'một hàng sau mỗi 8 tin đăng'],
      ['tối đa sáu vị trí trong bài hướng dẫn và bài viết', 'tối đa sáu vị trí trong nội dung của bài hướng dẫn và bài viết'],
      ['bốn vị trí trên trang chủ đề và trang danh sách bài hướng dẫn', 'tối đa bốn vị trí trên trang giới thiệu theo chủ đề và trang danh sách bài hướng dẫn'],
      ['hai vị trí trên trang tin đăng, trang giá theo mẫu sản phẩm', 'tối đa hai vị trí trên trang tin đăng (bên dưới tin đăng và sau mục “Tin tương tự”), trang giá theo mẫu sản phẩm, công cụ'],
      ['một vị trí trên bài trợ giúp và trang trường học', 'một vị trí trên bài trợ giúp và trang trường học'],
      ['chỉ tắt quảng cáo của Google trong trình duyệt hoặc ứng dụng đó khi Google xác nhận', 'quảng cáo của Google chỉ được tắt trong trình duyệt hoặc ứng dụng nơi người sử dụng đã nhấn nút này khi Google xác nhận'],
      ['chế độ xem bản đồ và chế độ xem video không có quảng cáo', 'không có quảng cáo ở chế độ xem bản đồ và chế độ xem video'],
      ['Mỗi vị trí đều có nhãn “Quảng cáo”', 'Mỗi vị trí đều được gắn nhãn “Quảng cáo”'],
      ['không bao giờ được xếp hạng cùng tin đăng', 'không được xếp hạng cùng tin đăng'],
      ['quảng cáo này hiển thị cho mọi người truy cập website', 'Quảng cáo của Google được hiển thị cho mọi người truy cập website'],
      ['chỉ cho phép Google cá nhân hóa quảng cáo', 'Google có thể cá nhân hóa quảng cáo bằng cookie của Google'],
      ['chỉ xuất hiện tại các vị trí nêu tại /advertising-policy, và luôn có nhãn “Quảng cáo”', 'chỉ hiển thị tại các vị trí và theo các quy định công bố tại /advertising-policy, luôn được gắn nhãn “Quảng cáo”'],
    ]) {
      expect(page).toContain(onPage)
      expect(art14).toContain(inArt14)
    }
  })
})

describe('version 1, archived (/terms/v1, /regulations/v1)', () => {
  it('/terms/v1 is version 1, says what replaced it and when, and is never indexed', async () => {
    const { V1_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    const mod = await page<LangPage & { metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./terms/v1/page', 'en')
    const en = text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang: 'en' }) })))
    expect(en).toContain(`This is version 1 of these Terms. Version 2 replaced it with effect from ${V1_SUPERSEDED.inForceEn}.`)
    expect(en).not.toMatch(/until then|takes effect on|7 October/)
    expect(en).toContain('Last updated: August 2026 · Version 1</p>')
    expect(en).toContain('<a href="/terms"')
    // Version 1's own body: no linked-listings section, which version 2 added.
    expect(en).not.toContain('<section id="linked">')
    expect(mod.metadata.robots).toEqual({ index: false, follow: true })
    expect(mod.metadata.alternates?.canonical).toBe('/terms/v1')
  })

  it('/regulations/v1 is version 1 on both editions, with no change log', async () => {
    const { V1_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    for (const edition of ['marketplace', 'services'] as const) {
      const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown } }>('./regulations/v1/page', 'en', edition)
      const html = text(renderToStaticMarkup(mod.default()))
      expect(html, edition).toContain(`Đây là phiên bản 1 của Quy chế. Phiên bản 2 thay thế phiên bản này kể từ ngày ${V1_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại`)
      expect(html, edition).toContain(`This is version 1 of these Regulations. Version 2 replaced it with effect from ${V1_SUPERSEDED.inForceEn}.`)
      expect(html, edition).not.toMatch(/trước ngày đó, phiên bản 1|until then, version 1|07\/10\/2026/)
      expect(html, edition).toContain('Phiên bản 1. Bản tiếng Việt là bản có giá trị pháp lý')
      expect(html, edition).not.toContain('Phiên bản 2.')
      expect(html, edition).not.toContain('<section id="changelog">')
      // Version 1's own legal basis — the decree version 2 replaced.
      expect(html, edition).toContain('52/2013')
      expect(mod.metadata.robots).toEqual({ index: false, follow: true })
    }
  })
})

// ⛔ THE QUY CHẾ'S VERSION 2 — in force from 01/10/2026 until version 3 (2026-10-05, Article 14). Archived
// verbatim (regulations/v2/page.tsx header), permanently, on both editions: the Terms accepted in that
// period incorporate it, and Article 15 promises every version in force stays published.
describe('version 2 of the Quy chế, archived (/regulations/v2)', () => {
  async function v2(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v2/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V2_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v2(edition)
      expect(html, edition).toContain(`Đây là phiên bản 2 của Quy chế. Phiên bản 3 thay thế phiên bản này kể từ ngày ${V2_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 2 of these Regulations. Version 3 replaced it with effect from ${V2_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(html, edition).not.toMatch(/until then|trước ngày đó, phiên bản 2/)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v2')
    }
  })

  it('prints version 2’s own META and Article 17 — 01/10/2026, version 1 archived — and no version-3 entry', async () => {
    const { html } = await v2('marketplace')
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain('Phiên bản 2, có hiệu lực từ ngày 01/10/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v1"')
    expect(head).toContain('Version 2, in force from 1 October 2026 (see Article 17). The previous version is archived at <a href="/regulations/v1"')
    expect(head).not.toContain('Phiên bản 3,')
    const log = section(html, 'changelog')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 01/10/2026; nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
    expect(log).not.toContain('(phiên bản 2)')
    expect(log).not.toContain('/regulations/v2')
  })

  it('keeps version 2’s Article 14 — one keyword group, no vehicle seat, no condition words, no home floor', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const r = section((await v2(edition)).html, 'ranking')
      expect(r, edition).toContain('các tin có đủ mọi từ khoá trong tiêu đề, mẫu mã, thương hiệu hoặc danh mục của chính tin đó được xếp trước')
      expect(r, edition).toContain('Các gói eSIM của mọi nhà mạng dùng chung một vị trí trong lượt xen kẽ đó, và tin tuyển dụng dẫn từ các trang tuyển dụng cũng vậy')
      // The live constants are frozen at what version 2 printed.
      expect(r, edition).toContain('the first 60 positions are interleaved by seller')
      expect(r, edition).not.toMatch(/cho thuê xe|hai nhóm|second hand|đồ đã qua sử dụng đang được đăng bán/)
    }
    expect(section((await v2('marketplace')).html, 'process')).toContain('tối đa 5 tin mỗi lần')
  })
})

// ⛔ RETENTION (the Quy chế's version 12, owner 2026-12-02): the words the owner approved, in Article 13, and the code behind each —
// listing-tombstone-retention.ts, dead-stock.ts. Both languages, both editions.
describe('how long removed listings are kept (Quy chế version 12, Articles 4 and 13)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  it('prints the approved text, and no blanket 3 years', async () => {
    const { LISTING_TOMBSTONE_RETENTION_DAYS, SOLD_TOMBSTONE_RETENTION_DAYS } = await import('@/lib/core/listing-tombstone-retention')
    const { DEAD_STOCK } = await import('@/lib/core/dead-stock')
    expect([LISTING_TOMBSTONE_RETENTION_DAYS, DEAD_STOCK.archiveDays, SOLD_TOMBSTONE_RETENTION_DAYS]).toEqual([366, 366, 3 * 365 + 1])
    for (const edition of ['marketplace', 'services'] as const) {
      const mod = await page<{ default: () => React.ReactElement }>('./regulations/page', 'en', edition)
      const html = text(renderToStaticMarkup(mod.default()))
      expect(html, edition).toContain('Thông tin của tin đăng đã gỡ khỏi sàn được lưu giữ 01 năm kể từ ngày gỡ, chỉ dưới dạng văn bản; hình ảnh và video được xóa chậm nhất khi hết thời hạn này. Hồ sơ giao dịch, hợp đồng (gồm nội dung văn bản của tin đăng có giao dịch mua bán, đặt mua hoặc thỏa thuận được ghi nhận trên sàn) và các hồ sơ khác về hoạt động của sàn được lưu giữ tối thiểu 3 năm kể từ ngày phát sinh. Dữ liệu cần cho báo cáo, tranh chấp đang mở hoặc yêu cầu của cơ quan nhà nước được giữ cho đến khi giải quyết xong.')
      expect(html, edition).toContain('Information in listings removed from the platform is kept for 1 year from removal, as text only. Their photos and videos are deleted by the end of that year at the latest. Transaction and contract records (including the text of a listing whose sale, order or agreement was recorded on the platform), and other records of the platform’s operation, are kept for at least 3 years from the date they arise. Anything needed for an open report, dispute or request from the authorities is kept until it is settled.')
      expect(section(html, 'operator-duties'), edition).toContain('(tối thiểu 3 năm), riêng thông tin của tin đăng đã gỡ theo thời hạn nêu tại Điều 13')
      expect(section(html, 'operator-duties'), edition).toContain('information in removed listings for the period set out in Article 13')
    }
  })
})

// ⛔ THE QUY CHẾ'S VERSION 15 — in force from 01/01/2027 until version 16 replaced it (Article 14: fewer of Google's
// ads). Archived verbatim (regulations/v15/page.tsx header), permanently, on both editions, with Article 17 printed whole.
describe('version 15 of the Quy chế, archived (/regulations/v15)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  it('says what it is, what replaced it and when, keeps version 15’s words, prints Article 17 whole, and is never indexed — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v15/page', 'en', edition)
      const html = text(renderToStaticMarkup(mod.default()))
      expect(html, edition).toContain(`Đây là phiên bản 15 của Quy chế. Phiên bản 16 thay thế phiên bản này kể từ ngày ${REGULATIONS_AMENDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 15 of these Regulations. Version 16 replaced it with effect from ${REGULATIONS_AMENDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(mod.metadata.robots).toEqual({ index: false, follow: true })
      expect(mod.metadata.alternates?.canonical).toBe('/regulations/v15')
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 15, có hiệu lực từ ngày 01/01/2027 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v14"')
      expect(section(html, 'buyers'), edition).toContain('may review a seller as set out in the next two paragraphs;')
      expect(section(html, 'ranking'), edition).toContain('sau mỗi nhóm 4 tin đăng')
      const log = section(html, 'changelog')
      expect(log, edition).toContain('nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
      expect(log, edition).toContain('từ ngày 01/01/2027; nội dung trước sửa đổi (phiên bản 14) được lưu tại <a href="/regulations/v14"')
      expect(log, edition).not.toContain('/regulations/changes')
      // ⛔ None of version 16's words.
      expect(html, edition).not.toMatch(/6 tin đăng trên điện thoại|6 listings on a phone|\(phiên bản 15\)/)
    }
  })
})

// ⛔ THE QUY CHẾ'S VERSION 14 — in force from 09/12/2026 until version 15 replaced it (Article 14: twice the places for Google's
// ads). Archived verbatim (regulations/v14/page.tsx header), permanently, on both editions, with Article 17 printed whole.
describe('version 14 of the Quy chế, archived (/regulations/v14)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  it('says what it is, what replaced it and when, keeps version 14’s words, prints Article 17 whole, and is never indexed — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v14/page', 'en', edition)
      const html = text(renderToStaticMarkup(mod.default()))
      expect(html, edition).toContain(`Đây là phiên bản 14 của Quy chế. Phiên bản 15 thay thế phiên bản này kể từ ngày 01/01/2027. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 14 of these Regulations. Version 15 replaced it with effect from 1 January 2027. The latest text is published at <a href="/regulations"`)
      expect(mod.metadata.robots).toEqual({ index: false, follow: true })
      expect(mod.metadata.alternates?.canonical).toBe('/regulations/v14')
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 14, có hiệu lực từ ngày 09/12/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v13"')
      expect(section(html, 'buyers'), edition).toContain('may review a seller as set out in the next two paragraphs;')
      expect(section(html, 'ranking'), edition).toContain('một thẻ quảng cáo sau mỗi nhóm 6 tin đăng')
      const log = section(html, 'changelog')
      expect(log, edition).toContain('nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
      expect(log, edition).toContain('từ ngày 09/12/2026; nội dung trước sửa đổi (phiên bản 13) được lưu tại <a href="/regulations/v13"')
      expect(log, edition).not.toContain('/regulations/changes')
      // ⛔ None of version 15's words.
      expect(html, edition).not.toMatch(/mỗi nhóm 4 tin đăng|each block of 4 listings|\(phiên bản 14\)/)
    }
  })
})

// ⛔ THE QUY CHẾ'S VERSION 13 — in force from 03/12/2026 until version 14 replaced it (Articles 6 and 7: who may review a seller,
// and when). Archived verbatim (regulations/v13/page.tsx header), permanently, on both editions, with Article 17 printed whole.
describe('version 13 of the Quy chế, archived (/regulations/v13)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  async function v13(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v13/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  it('says what it is, what replaced it and when, keeps version 13’s words, prints Article 17 whole, and is never indexed — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v13(edition)
      expect(html, edition).toContain(`Đây là phiên bản 13 của Quy chế. Phiên bản 14 thay thế phiên bản này kể từ ngày 09/12/2026. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 13 of these Regulations. Version 14 replaced it with effect from 9 December 2026. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v13')
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 13, có hiệu lực từ ngày 03/12/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v12"')
      expect(head, edition).toContain('Operating Regulations, version 13, in force from 3 December 2026 (see Article 17). The previous version is archived at <a href="/regulations/v12"')
      expect(section(html, 'buyers'), edition).toContain('được đánh giá người bán sau khi giao dịch hoàn tất;')
      expect(section(html, 'buyers'), edition).toContain('may review a seller after a completed transaction;')
      expect(section(html, 'process'), edition).toContain('Step 6 — Afterwards: the seller marks the listing sold; the buyer may review the seller; anything that goes wrong is handled under Article 12.')
      expect(section(html, 'ranking'), edition).toContain('một thẻ quảng cáo sau mỗi nhóm 6 tin đăng')
      // Article 17 whole, on this one page: version 2's entry to version 13's, and no pointer to /regulations/changes.
      const log = section(html, 'changelog')
      expect(log, edition).toContain('nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 03/12/2026; nội dung trước sửa đổi (phiên bản 12) được lưu tại <a href="/regulations/v12"')
      expect(log, edition).not.toContain('/regulations/changes')
      // ⛔ None of version 14's words.
      expect(html, edition).not.toMatch(/Đã trò chuyện với người bán|Chatted with this seller|theo hai đoạn dưới đây|\(phiên bản 13\)/)
    }
    expect(section((await v13('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 12 — in force from 02/12/2026 until version 13 replaced it (Article 14: more places for Google's ads, and
// "Remove ads"). Archived verbatim (regulations/v12/page.tsx header), permanently, on both editions, like the versions before it.
describe('version 12 of the Quy chế, archived (/regulations/v12)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  async function v12(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v12/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  it('says what it is, what replaced it and when, keeps version 12’s words, and is never indexed — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v12(edition)
      expect(html, edition).toContain('Đây là phiên bản 12 của Quy chế. Phiên bản 13 thay thế phiên bản này kể từ ngày 03/12/2026. Bản mới nhất được đăng tại <a href="/regulations"')
      expect(html, edition).toContain('This is version 12 of these Regulations. Version 13 replaced it with effect from 3 December 2026. The latest text is published at <a href="/regulations"')
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v12')
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 12, có hiệu lực từ ngày 02/12/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v11"')
      expect(head, edition).toContain('Operating Regulations, version 12, in force from 2 December 2026 (see Article 17). The previous version is archived at <a href="/regulations/v11"')
      expect(html, edition).toContain('Information in listings removed from the platform is kept for 1 year from removal, as text only.')
      expect(section(html, 'ranking'), edition).toContain('một thẻ quảng cáo rộng bằng hai thẻ tin đăng (rộng hết màn hình trên điện thoại) ở đầu mỗi nhóm 10 tin đăng')
      expect(section(html, 'ranking'), edition).toContain('— một vị trí trên mỗi trang.')
      // ⛔ None of version 13's words.
      expect(html, edition).not.toMatch(/sau mỗi nhóm 6 tin đăng|after each block of 6 listings|Tắt quảng cáo|Remove ads|\(phiên bản 12\)/)
    }
    expect(section((await v12('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 11 — in force from 30/11/2026 until version 12 replaced it (Articles 4 and 13). Archived verbatim
// (regulations/v11/page.tsx header), permanently, on both editions, like the versions before it.
describe('version 11 of the Quy chế, archived (/regulations/v11)', () => {
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''
  async function v11(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v11/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  it('says what it is, what replaced it and when, keeps version 11’s words, and is never indexed — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v11(edition)
      expect(html, edition).toContain(`Đây là phiên bản 11 của Quy chế. Phiên bản 12 thay thế phiên bản này kể từ ngày 02/12/2026. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 11 of these Regulations. Version 12 replaced it with effect from 2 December 2026. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v11')
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 11, có hiệu lực từ ngày 30/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v10"')
      expect(head, edition).toContain('Operating Regulations, version 11, in force from 30 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v10"')
      expect(html, edition).toContain('Records relating to the platform’s operation are retained for at least 3 years from the date they arise, as required.')
      expect(section(html, 'ranking'), edition).toContain('một thẻ quảng cáo rộng bằng hai thẻ tin đăng (rộng hết màn hình trên điện thoại) ở đầu mỗi nhóm 10 tin đăng')
      // ⛔ None of version 12's words.
      expect(html, edition).not.toMatch(/01 năm kể từ ngày gỡ|kept for 1 year from removal|\(phiên bản 11\)/)
    }
    expect(section((await v11('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 10 — in force on 30/11/2026 until version 11 replaced it the same day (Article 14: the feeds' native
// ad placements — owner, 2026-11-30: "… no more than 1 ad per 10 products scrolled"). Archived verbatim (regulations/v10/page.tsx
// header), permanently, on both editions, like the versions before it — and it keeps version 10's "one separate row at the
// end of each page of 12 cards", exactly as version 10 said it.
describe('version 10 of the Quy chế, archived (/regulations/v10)', () => {
  async function v10(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v10/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date, the same day — and is never indexed, on both editions', async () => {
    const { V10_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V10_SUPERSEDED.inForceVi).toBe('30/11/2026') // a literal since version 12 re-used REGULATIONS_AMENDMENT
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v10(edition)
      expect(html, edition).toContain(`Đây là phiên bản 10 của Quy chế. Phiên bản 11 thay thế phiên bản này kể từ ngày ${V10_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 10 of these Regulations. Version 11 replaced it with effect from ${V10_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v10')
    }
  })

  it('prints version 10’s own META, Article 14 and Article 17 — 30/11/2026, version 9 archived — the row per 12 cards, no version-11 text', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html } = await v10(edition)
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 10, có hiệu lực từ ngày 30/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v9"')
      expect(head, edition).toContain('Operating Regulations, version 10, in force from 30 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v9"')
      const r = section(html, 'ranking')
      // Version 10's Article 14, word for word: the apps, and the feed's row at the end of each page of 12 cards.
      expect(r, edition).toContain('Trên website cũng như trong ứng dụng, quảng cáo này chỉ xuất hiện tại các vị trí cố định, có kích thước cố định: trong danh sách tin đăng ở trang chủ, trang danh mục và trang kết quả tìm kiếm, một hàng riêng ở cuối mỗi trang gồm 12 thẻ')
      expect(r, edition).toContain('On the website and in the apps alike, they appear only in fixed places of a fixed size: in the listing grids of the home page, category pages and search results, one separate row at the end of each page of 12 cards')
      expect(r, edition).toContain('Trong ứng dụng di động của sàn, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, quảng cáo của Google luôn là quảng cáo không được cá nhân hóa')
      // ⛔ None of version 11's placements.
      expect(html, edition).not.toMatch(/nhóm 10 tin đăng|block of 10 listings|chế độ xem danh sách|list view|in-feed|quảng cáo gốc/)
      const log = section(html, 'changelog')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 9)')
      expect(log, edition).toContain('bổ sung vào đoạn về cách hiển thị quảng cáo của Google tại Điều 14 quy định về quảng cáo trong ứng dụng')
      expect(log, edition).not.toContain('(phiên bản 10)')
      expect(log, edition).not.toContain('/regulations/v10')
    }
    expect(text((await v10('marketplace')).html)).not.toMatch(/eno\.forum/i)
  })

  it('names the legal representative version 10 printed when replaced, on eno.vn', async () => {
    expect(section((await v10('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 9 — in force on 30/11/2026 until version 10 replaced it the same day (Article 14: Google's ads also in
// the eno apps from iOS 1.4 and Android 1.0.6, always non-personalised — owner, 2026-11-30: "ios and android apps next they
// should show ads too"). Archived verbatim (regulations/v9/page.tsx header), permanently, on both editions, like the versions
// before it — and it keeps version 9's WEBSITE-ONLY rule, exactly as version 9 said it.
describe('version 9 of the Quy chế, archived (/regulations/v9)', () => {
  async function v9(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v9/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date, the same day — and is never indexed, on both editions', async () => {
    const { V9_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V9_SUPERSEDED.inForceVi).toBe('30/11/2026') // a literal since version 11 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v9(edition)
      expect(html, edition).toContain(`Đây là phiên bản 9 của Quy chế. Phiên bản 10 thay thế phiên bản này kể từ ngày ${V9_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 9 of these Regulations. Version 10 replaced it with effect from ${V9_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v9')
    }
  })

  it('prints version 9’s own META, Article 14 and Article 17 — 30/11/2026, version 8 archived — website-only AdSense, no version-10 text', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html } = await v9(edition)
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 9, có hiệu lực từ ngày 30/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v8"')
      expect(head, edition).toContain('Operating Regulations, version 9, in force from 30 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v8"')
      const r = section(html, 'ranking')
      // Version 9's Article 14, word for word: Google's ads for every website visitor, the website only.
      expect(r, edition).toContain('Quảng cáo này chỉ xuất hiện trên website, không xuất hiện trong ứng dụng di động của sàn')
      expect(r, edition).toContain('These ads appear on the website only, never in the platform’s mobile apps')
      expect(r, edition).toContain('Quảng cáo của Google được hiển thị cho mọi người truy cập website, bất kể cài đặt cookie.')
      expect(r, edition).toContain('Google’s ads are shown to every visitor of the website, whatever their cookie settings.')
      // ⛔ None of version 10's apps rule.
      expect(html, edition).not.toMatch(/phiên bản 1\.4|version 1\.4|1\.0\.6|Mobile Ads SDK|IDFA|mã nhận dạng quảng cáo|advertising ID/)
      const log = section(html, 'changelog')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 8)')
      expect(log, edition).toContain('(1) sửa đổi đoạn về cách hiển thị quảng cáo của Google tại Điều 14')
      expect(log, edition).toContain('Cùng với sửa đổi này, website hiển thị lại thông báo cookie một lần')
      expect(log, edition).not.toContain('(phiên bản 9)')
      expect(log, edition).not.toContain('/regulations/v9')
    }
    expect(text((await v9('marketplace')).html)).not.toMatch(/eno\.forum/i)
  })

  it('names the legal representative version 9 printed when replaced, on eno.vn', async () => {
    expect(section((await v9('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 8 — in force on 30/11/2026 until version 9 replaced it the same day (Article 14: Google's ads for
// every website visitor, personalised only with Advertising — owner, 2026-11-30: "no need to ask just serve everyone").
// Archived verbatim (regulations/v8/page.tsx header), permanently, on both editions, like the versions before it — and it
// keeps version 8's CONSENT-ONLY rule, exactly as version 8 said it.
describe('version 8 of the Quy chế, archived (/regulations/v8)', () => {
  async function v8(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v8/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date, the same day — and is never indexed, on both editions', async () => {
    const { V8_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V8_SUPERSEDED.inForceVi).toBe('30/11/2026') // a literal since version 10 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v8(edition)
      expect(html, edition).toContain(`Đây là phiên bản 8 của Quy chế. Phiên bản 9 thay thế phiên bản này kể từ ngày ${V8_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 8 of these Regulations. Version 9 replaced it with effect from ${V8_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v8')
    }
  })

  it('prints version 8’s own META, Article 14 and Article 17 — 30/11/2026, version 7 archived — consent-only AdSense, no version-9 text', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html } = await v8(edition)
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 8, có hiệu lực từ ngày 30/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v7"')
      expect(head, edition).toContain('Operating Regulations, version 8, in force from 30 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v7"')
      const r = section(html, 'ranking')
      // Version 8's Article 14, word for word: Google's code only with Advertising consent, eno's own panel otherwise.
      expect(r, edition).toContain('Quảng cáo hiển thị của Google.')
      expect(r, edition).toContain('Mã quảng cáo của Google chỉ được tải cho người sử dụng đã bật mục “Quảng cáo” trong phần cài đặt cookie theo thông báo có nêu tên Google AdSense; lựa chọn đưa ra theo nội dung thông báo trước đó không được tính.')
      expect(r, edition).toContain('Google’s ad code loads only for a user who has switched on “Advertising” in the cookie settings, in answer to the notice that names Google AdSense; a choice made under earlier wording does not count.')
      expect(r, edition).toContain('and nothing is requested from Google')
      // ⛔ None of version 9's rule.
      expect(html, edition).not.toMatch(/được hiển thị cho mọi người truy cập website|shown to every visitor of the website|non-personalised|không được cá nhân hóa/)
      const log = section(html, 'changelog')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 30/11/2026; nội dung trước sửa đổi (phiên bản 7)')
      expect(log, edition).toContain('(1) bổ sung tại Điều 14 quy định về quảng cáo hiển thị của Google')
      expect(log, edition).not.toContain('(phiên bản 8)')
      expect(log, edition).not.toContain('/regulations/v8')
      expect(log, edition).not.toMatch(/hiển thị lại thông báo cookie|cookie notice once more/)
    }
    expect(text((await v8('marketplace')).html)).not.toMatch(/eno\.forum/i)
  })

  it('names the legal representative version 8 printed when replaced, on eno.vn', async () => {
    expect(section((await v8('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 7 — in force from 29/11/2026 until version 8 (2026-11-30, Article 14: the Google AdSense display
// ads). Archived verbatim (regulations/v7/page.tsx header), permanently, on both editions, like the versions before it — and
// it knows no AdSense: its Article 14 still says no display position is sold, exactly as version 7 did.
describe('version 7 of the Quy chế, archived (/regulations/v7)', () => {
  async function v7(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v7/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V7_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V7_SUPERSEDED.inForceVi).toBe('30/11/2026') // a literal since version 9 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v7(edition)
      expect(html, edition).toContain(`Đây là phiên bản 7 của Quy chế. Phiên bản 8 thay thế phiên bản này kể từ ngày ${V7_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 7 of these Regulations. Version 8 replaced it with effect from ${V7_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v7')
    }
  })

  it('prints version 7’s own META, Article 14 and Article 17 — 29/11/2026, version 6 archived — and no AdSense, no version-8 text', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html } = await v7(edition)
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 7, có hiệu lực từ ngày 29/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v6"')
      expect(head, edition).toContain('Operating Regulations, version 7, in force from 29 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v6"')
      // ⛔ No Google AdSense anywhere in version 7 — the paragraph version 8 added.
      expect(html, edition).not.toMatch(/AdSense|Google display ads|Quảng cáo hiển thị của Google/)
      const r = section(html, 'ranking')
      expect(r, edition).toContain('Hiện không có vị trí hiển thị nào được bán hay trả phí để nâng thứ hạng; nếu sau này có, vị trí đó được gắn nhãn “Quảng cáo” hoặc “Tin ưu tiên” ngay tại chỗ hiển thị.')
      expect(r, edition).toContain('No display position is currently sold, and no one can pay to rank higher')
      // Version 7's Article 2 has no affiliation paragraph either: version 7 removed it.
      expect(html, edition).not.toContain(AFFILIATION.vi)
      const log = section(html, 'changelog')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 29/11/2026; nội dung trước sửa đổi (phiên bản 6)')
      expect(log, edition).toContain('(1) sửa đổi Điều 2: bỏ đoạn về website liên kết cùng thuộc nhóm thương hiệu ENO')
      expect(log, edition).not.toContain('(phiên bản 7)')
      expect(log, edition).not.toContain('/regulations/v7')
      expect(log, edition).not.toMatch(/30\/11\/2026|30 November/)
    }
    expect(text((await v7('marketplace')).html)).not.toMatch(/eno\.forum/i)
  })

  it('names the legal representative version 7 printed when replaced, on eno.vn', async () => {
    expect(section((await v7('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 6 — in force from 25/11/2026 until version 7 (2026-11-29, Article 2's affiliation paragraph
// withdrawn). Archived verbatim (regulations/v6/page.tsx header), permanently, on both editions, like the versions before it —
// and it still prints that paragraph, exactly as version 6 did.
describe('version 6 of the Quy chế, archived (/regulations/v6)', () => {
  async function v6(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v6/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V6_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V6_SUPERSEDED.inForceVi).toBe('29/11/2026') // a literal since version 8 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v6(edition)
      expect(html, edition).toContain(`Đây là phiên bản 6 của Quy chế. Phiên bản 7 thay thế phiên bản này kể từ ngày ${V6_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 6 of these Regulations. Version 7 replaced it with effect from ${V6_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v6')
    }
  })

  it('prints version 6’s own META, Article 2’s affiliation paragraph and Article 17 — 25/11/2026, version 5 archived — and no version-7 text', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const { html } = await v6(edition)
      const head = html.slice(0, html.indexOf('<nav>'))
      expect(head, edition).toContain('Quy chế hoạt động, phiên bản 6, có hiệu lực từ ngày 25/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v5"')
      expect(head, edition).toContain('Operating Regulations, version 6, in force from 25 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v5"')
      // ⛔ The paragraph version 7 removed, word for word as version 6 printed it.
      const a2 = section(html, 'operator')
      expect(a2, edition).toContain(AFFILIATION.vi)
      expect(a2, edition).toContain(AFFILIATION.en)
      expect(a2, edition).toContain('eno.vn và eno.forum là hai website liên kết, cùng thuộc nhóm thương hiệu ENO.')
      const log = section(html, 'changelog')
      expect(log, edition).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 25/11/2026; nội dung trước sửa đổi (phiên bản 5)')
      expect(log, edition).not.toContain('(phiên bản 6)')
      expect(log, edition).not.toContain('/regulations/v6')
      expect(log, edition).not.toMatch(/sửa đổi Điều 2: bỏ đoạn|amend Article 2: remove|29\/11\/2026|29 November/)
      expect(section(html, 'process'), edition).not.toMatch(/còn trống|still available/)
    }
  })

  it('names the legal representative version 6 printed when replaced, on eno.vn', async () => {
    expect(section((await v6('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 5 — in force from 03/11/2026 until version 6 (2026-11-25, Article 7's availability check
// withdrawn). Archived verbatim (regulations/v5/page.tsx header), permanently, on both editions, like the versions before it.
describe('version 5 of the Quy chế, archived (/regulations/v5)', () => {
  async function v5(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v5/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V5_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V5_SUPERSEDED.inForceVi).toBe('25/11/2026') // a literal since version 7 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v5(edition)
      expect(html, edition).toContain(`Đây là phiên bản 5 của Quy chế. Phiên bản 6 thay thế phiên bản này kể từ ngày ${V5_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 5 of these Regulations. Version 6 replaced it with effect from ${V5_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v5')
    }
  })

  it('prints version 5’s own META, Article 7 and Article 17 — 03/11/2026, version 4 archived — and no version-6 text', async () => {
    const { html } = await v5('marketplace')
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain('Phiên bản 5, có hiệu lực từ ngày 03/11/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v4"')
    expect(head).toContain('Version 5, in force from 3 November 2026 (see Article 17). The previous version is archived at <a href="/regulations/v4"')
    expect(section(html, 'process')).toContain('người sử dụng đã đăng nhập có thể nhờ đơn vị vận hành kiểm tra tình trạng còn trống của tối đa 5 tin mỗi lần, miễn phí')
    expect(section(html, 'process')).toContain('Việc hỗ trợ này tự nó không khiến đơn vị vận hành trở thành bên cho thuê')
    expect(section(html, 'process')).toContain('a signed-in user may ask the operator to check whether up to 5 of them are still available, free of charge')
    const log = section(html, 'changelog')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 03/11/2026; nội dung trước sửa đổi (phiên bản 4)')
    expect(log).not.toContain('(phiên bản 5)')
    expect(log).not.toContain('/regulations/v5')
    expect(html).toContain('đối tác dịch vụ')
    // eno.forum's version 5: the check without "tự nó", and its "unchanged from version 4" line.
    const forum = (await v5('services')).html
    expect(section(forum, 'process')).toContain('Việc hỗ trợ này không khiến đơn vị vận hành trở thành bên cho thuê')
    expect(section(forum, 'changelog')).toContain('không thay đổi so với phiên bản 4, được lưu tại <a href="/regulations/v4"')
  })

  it('names the legal representative version 5 printed when replaced, on eno.vn', async () => {
    expect(section((await v5('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

// ⛔ THE QUY CHẾ'S VERSION 4 — in force from 29/10/2026 until version 5 (2026-11-03, partner services and their fees).
// Archived verbatim (regulations/v4/page.tsx header), permanently, on both editions, like the versions before it.
describe('version 4 of the Quy chế, archived (/regulations/v4)', () => {
  async function v4(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v4/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V4_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V4_SUPERSEDED.inForceVi).toBe('03/11/2026') // a literal since version 6 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v4(edition)
      expect(html, edition).toContain(`Đây là phiên bản 4 của Quy chế. Phiên bản 5 thay thế phiên bản này kể từ ngày ${V4_SUPERSEDED.inForceVi}.`)
      expect(html, edition).toContain(`This is version 4 of these Regulations. Version 5 replaced it with effect from ${V4_SUPERSEDED.inForceEn}.`)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v4')
    }
  })

  it('prints version 4’s own META and Article 17 — 29/10/2026, version 3 archived — and no version-5 text', async () => {
    const { html } = await v4('marketplace')
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain('Phiên bản 4, có hiệu lực từ ngày 29/10/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v3"')
    expect(head).toContain('Version 4, in force from 29 October 2026 (see Article 17). The previous version is archived at <a href="/regulations/v3"')
    const log = section(html, 'changelog')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 29/10/2026; nội dung trước sửa đổi (phiên bản 3)')
    expect(log).not.toContain('(phiên bản 4)')
    expect(html).not.toContain('đối tác dịch vụ')
    expect(html).not.toContain('service partner')
    expect(section(html, 'fees')).toContain('Việc đăng tin, duyệt tin và liên hệ người bán')
  })
})

// Archived verbatim (regulations/v3/page.tsx header), permanently, on both editions: the Terms accepted in that
// period incorporate it, and Article 15 promises every version in force stays published.
describe('version 3 of the Quy chế, archived (/regulations/v3)', () => {
  async function v3(edition: 'marketplace' | 'services') {
    const mod = await page<{ default: () => React.ReactElement; metadata: { robots?: unknown; alternates?: { canonical?: string } } }>('./regulations/v3/page', 'en', edition)
    return { html: text(renderToStaticMarkup(mod.default())), metadata: mod.metadata }
  }
  const section = (html: string, id: string) => html.match(new RegExp(`<section id="${id}">[\\s\\S]*?</section>`))?.[0] ?? ''

  it('says what it is, what replaced it and when — one date — and is never indexed, on both editions', async () => {
    const { V3_SUPERSEDED } = await import('@/lib/compliance/legal-archive')
    expect(V3_SUPERSEDED.inForceVi).toBe('29/10/2026') // a literal since version 5 re-used the record
    for (const edition of ['marketplace', 'services'] as const) {
      const { html, metadata } = await v3(edition)
      expect(html, edition).toContain(`Đây là phiên bản 3 của Quy chế. Phiên bản 4 thay thế phiên bản này kể từ ngày ${V3_SUPERSEDED.inForceVi}. Bản mới nhất được đăng tại <a href="/regulations"`)
      expect(html, edition).toContain(`This is version 3 of these Regulations. Version 4 replaced it with effect from ${V3_SUPERSEDED.inForceEn}. The latest text is published at <a href="/regulations"`)
      expect(html, edition).not.toMatch(/until then|trước ngày đó, phiên bản 3/)
      expect(metadata.robots).toEqual({ index: false, follow: true })
      expect(metadata.alternates?.canonical).toBe('/regulations/v3')
    }
  })

  it('prints version 3’s own META and Article 17 — 05/10/2026, version 2 archived, the /prohibited entry on eno.vn — and no version-4 entry', async () => {
    const { html } = await v3('marketplace')
    const head = html.slice(0, html.indexOf('<nav>'))
    expect(head).toContain('Phiên bản 3, có hiệu lực từ ngày 05/10/2026 (xem Điều 17). Phiên bản trước được lưu tại <a href="/regulations/v2"')
    expect(head).toContain('Version 3, in force from 5 October 2026 (see Article 17). The previous version is archived at <a href="/regulations/v2"')
    expect(head).not.toContain('Phiên bản 4,')
    const log = section(html, 'changelog')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 01/10/2026; nội dung trước sửa đổi (phiên bản 1) được lưu tại <a href="/regulations/v1"')
    expect(log).toContain('Sửa đổi, bổ sung được công bố và có hiệu lực từ ngày 05/10/2026; nội dung trước sửa đổi (phiên bản 2) được lưu tại <a href="/regulations/v2"')
    expect(log).toContain('được công bố và có hiệu lực từ ngày 15/10/2026: bổ sung mục “Dịch vụ thị thực và xuất nhập cảnh — quy định bổ sung”')
    expect(log).not.toContain('(phiên bản 3)')
    expect(log).not.toContain('/regulations/v3')
    // eno.forum's log never carried the /prohibited entry.
    expect(section((await v3('services')).html, 'changelog')).not.toContain('Danh mục hàng hoá, dịch vụ cấm đăng — một phần không tách rời')
  })

  it('keeps version 3’s Article 14 — the home floor, no in-app rule, "no listing is hidden" — on both editions', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const r = section((await v3(edition)).html, 'ranking')
      expect(r, edition).toContain('kết quả được xếp theo hai nhóm')
      expect(r, edition).toContain('ít nhất hai trong bốn vị trí đầu tiên và ít nhất bốn trong mười hai vị trí đầu tiên là đồ đã qua sử dụng')
      expect(r, edition).toContain('trong mỗi lượt, thứ tự theo điểm được giữ nguyên và không tin nào bị ẩn')
      expect(r, edition).toContain('With personalisation off, the rail shows the listings currently drawing the most interest, the same for everyone.')
      expect(r, edition).toContain('the first 60 positions are interleaved by seller')
      expect(r, edition).not.toMatch(/Tin đăng liên hệ qua sàn|Listings contacted through the platform|hides no listing/)
    }
  })

  it('names the legal representative version 3 printed when replaced, on eno.vn', async () => {
    expect(section((await v3('marketplace')).html, 'operator')).toContain('Người đại diện theo pháp luật: Nguyễn Quốc Lập')
  })
})

describe('/privacy', () => {
  /** The later of the Terms' newest amendment and the policy's own date (privacy/page.tsx LAST_UPDATED). */
  const PRIVACY_LAST_UPDATED_EN = dateEn(LEGAL_AMENDMENT.published > PRIVACY_TEXT_PUBLISHED ? LEGAL_AMENDMENT.published : PRIVACY_TEXT_PUBLISHED)
  async function privacy(edition: 'marketplace' | 'services') {
    const mod = await page<LangPage>('./privacy/page', 'en', edition)
    return text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang: 'en' }) })))
  }

  // ⛔ The PDPL impact-assessment dossiers are drafts (docs/compliance/pdpl-dossier-draft.md, "NOT FILED").
  // The filed sentence used to follow OPERATOR_REGISTERED, true on eno.vn since its ERC — a false claim.
  // It now follows PDP_DOSSIERS_FILED (per edition, src/lib/site-legal.ts); privacy/page.test.tsx pins
  // the filed branch.
  it('does not claim the dossiers are filed with the Ministry of Public Security on eno.vn', async () => {
    const html = await privacy('marketplace')
    expect(html).not.toContain('file them with the Ministry of Public Security, and update them')
    expect(html).not.toContain('have filed both with the Ministry of Public Security')
    expect(html).toContain('They have not been filed yet')
    // The correction changed eno.vn's text, so its date moved with the amendment's publication — and again
    // with the Terms' version 3 (the AI review of reports, eno.vn's partner e-Visa section): 7 October 2026 — and with the
    // Terms' version 4 (the availability check's storage row and requests): 25 November 2026 — and with the Terms' version 5
    // (the affiliation paragraph naming eno.forum removed): 29 November 2026. Google AdSense (2026-11-30, with the Quy chế's
    // version 8) moved the policy's OWN date past the Terms': the page prints that one.
    // ⚠️ Since D12 (2026-10-08) the policy also has its OWN date for changes outside an amendment (the Sign in with
    // Apple rows, the teacher paragraph — src/lib/compliance/privacy-updated.ts) and prints the later of the two.
    expect(html).toContain(`Last updated: ${PRIVACY_LAST_UPDATED_EN}`)
    expect(AMENDED.publishedEn).toBe('29 November 2026')
  })

  // ⛔ THE TERMS' VERSION 5 (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere"): the affiliation paragraph
  // leaves "Who is responsible for your data" on both editions and in both languages, and eno.vn's policy names eno.forum
  // nowhere. Dated with the amendment: 29 November 2026.
  it('drops the affiliation paragraph on both editions, and eno.vn’s policy names no eno.forum — in both languages', async () => {
    const render = async (edition: 'marketplace' | 'services', lang: 'en' | 'vi') => {
      const mod = await page<LangPage>('./privacy/page', lang, edition)
      return text(renderToStaticMarkup(await mod.default({ params: Promise.resolve({ lang }) })))
    }
    for (const edition of ['marketplace', 'services'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        const html = await render(edition, lang)
        const controller = html.match(/<section id="controller">[\s\S]*?<\/section>/)?.[0] ?? ''
        expect(controller, `${edition}/${lang}`).toBeTruthy()
        expect(html, `${edition}/${lang}`).not.toContain(AFFILIATION.en)
        expect(html, `${edition}/${lang}`).not.toContain(AFFILIATION.vi)
        expect(controller, `${edition}/${lang}`).not.toMatch(/brand family|nhóm thương hiệu/)
        if (edition === 'marketplace') expect(html, lang).not.toMatch(/eno\.forum/i)
      }
    }
    expect(PRIVACY_LAST_UPDATED_EN).toBe('31 December 2026') // 2026-12-31: the browser's own AI assistant. 2026-12-30: eno's own ears in the voice guide. 2026-12-25: where the face sits in a teacher's photo. 2026-12-22: Jev's look at a job post before it is sent re-dated /privacy
  })

  // ⛔ GOOGLE ADSENSE FOR EVERY WEBSITE VISITOR (2026-11-30, owner: "no need to ask just serve everyone" — it replaced the
  // consent-only rule of the same morning): the recipient, the cookies (no longer deleted on withdrawal), Advertising as
  // personalisation only, the transfer abroad and withdrawal — on both editions; "each stays off until you switch it on" is
  // still made of the three uses, and the basis paragraph carves Google's ads out by name instead of claiming consent for them.
  it('names Google AdSense for every visitor — personalised only with Advertising, its cookies kept, abroad, withdrawal — and carves it out of the consent basis', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const html = await privacy(edition)
      expect(html, edition).toContain('Google (Google AdSense) — every visitor of the website')
      expect(html, edition).toContain('Google’s ads on this site (Google AdSense) are shown to every visitor')
      expect(html, edition).toContain('What Advertising changes is personalisation: only for an Advertising choice you made after our cookie notice named Google AdSense — a yes given to earlier wording does not count — may Google personalise the ads with its cookies.')
      expect(html, edition).toContain('may set and read its own cookies (such as __gads, __gpi and __eoi), and processes this data on servers outside Vietnam')
      expect(html, edition).toContain('We do not delete Google’s ad cookies when you do, because Google uses them for non-personalised ads too')
      expect(html, edition).toContain('three optional uses, and each stays off until you switch it on')
      expect(html, edition).toContain('to let Google personalise the ads it shows on this site (Google AdSense)')
      expect(html, edition).toContain('and except Google’s ads on the website and in the eno apps, which are shown to every visitor whatever they choose — only their personalisation depends on your Advertising choice, and in the apps they are never personalised')
      // Since the Quy chế's version 10 (owner, 2026-11-30): the apps show them too, non-personalised, and the identifiers are named.
      expect(html, edition).toContain('Google (Google AdSense) — every visitor of the website and of the eno apps')
      expect(html, edition).toContain('from iOS app version 1.4 and Android app version 1.0.6')
      expect(html, edition).toContain('on Android, among them your phone’s advertising ID, which you can reset or delete in your phone’s settings; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA)')
      expect(html, edition).not.toMatch(/Google \(Google AdSense\) — only if you switch on Advertising|Advertising also covers Google’s ads|we delete the Google ad cookies stored for this site|to let Google show ads on this site|never in the eno app/)
    }
  })

  it('claims no filing on eno.forum either — and its text changed too, so its date moved with it', async () => {
    const html = await privacy('services')
    expect(html).not.toContain('file them with the Ministry of Public Security, and update them')
    expect(html).not.toContain('have filed both with the Ministry of Public Security')
    expect(html).toContain('They have not been filed yet')
    expect(html).toContain(`Last updated: ${PRIVACY_LAST_UPDATED_EN}`)
    expect(html).not.toContain('Last updated: August 2026')
  })
})
