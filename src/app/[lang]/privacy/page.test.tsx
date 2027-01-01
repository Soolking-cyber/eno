// @vitest-environment jsdom
import { createHash } from 'node:crypto'
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { cleanup, render } from '@testing-library/react'

/**
 * /privacy is a legal notice: every fact it states has to be true of the code, on each edition, and a
 * Vietnamese reader has to get the authored Vietnamese, not machine translation.
 */

// Every render re-imports the page on a fresh module graph (see `policy`), several per test — seconds
// each when the whole suite runs in parallel, so the default 5 s is not a budget this file can keep.
vi.setConfig({ testTimeout: 60_000 })

// The page chrome is irrelevant to what the policy says, and pulls in auth and data.
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))

afterEach(() => {
  cleanup()
  vi.unstubAllEnvs()
  vi.unstubAllGlobals()
  vi.doUnmock('@/lib/site-legal')
})

/**
 * A stored language choice, so LanguageProvider's mount effect agrees with the server variant under
 * test instead of reconciling to jsdom's navigator.language ('en-US'). (Node's own global localStorage
 * has no working methods without --localstorage-file, so the suite stubs one.)
 */
function storedLang(lang: string): void {
  const map = new Map<string, string>([['lang', lang]])
  vi.stubGlobal('localStorage', {
    get length() { return map.size },
    key: (i: number) => [...map.keys()][i] ?? null,
    getItem: (k: string) => (map.has(k) ? map.get(k)! : null),
    setItem: (k: string, v: string) => { map.set(k, String(v)) },
    removeItem: (k: string) => { map.delete(k) },
    clear: () => { map.clear() },
  })
}

/**
 * Render the policy as one edition builds it, in one language.
 * ⚠️ `resetModules()` IS LOAD-BEARING: `IS_SERVICES` is read once, when src/lib/edition.ts first loads,
 * so without a fresh module graph whichever edition rendered first would decide every later assertion.
 * LanguageProvider is re-imported with the page so LegalText finds ITS copy of the context.
 */
async function policy(edition: 'marketplace' | 'services', lang: 'en' | 'vi' = 'en', legal?: Record<string, unknown>) {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', edition)
  storedLang(lang)
  vi.resetModules()
  if (legal) vi.doMock('@/lib/site-legal', async (orig) => ({ ...(await orig<typeof import('@/lib/site-legal')>()), ...legal }))
  const { default: PrivacyPage } = await import('./page')
  const { LanguageProvider } = await import('@/context/language-context')
  render(<LanguageProvider initialLang={lang} initialViDict={{}}><PrivacyPage /></LanguageProvider>)
  return document.body.textContent ?? ''
}

// ⛔ CLAUDE FIRST, GEMINI AS THE BACKUP (owner, 2026-11-26 — "Update now, no notice"; src/lib/ai/claude-first.ts): every model call
// through getGemini() / getGeminiVertex() asks Anthropic's Claude first and Google's Gemini only when Claude fails, so the policy
// names Anthropic first wherever it named Gemini — and Vertex AI SEARCH, which is not a model, stays Google's alone.
describe('/privacy — the AI provider: Anthropic (Claude), Google (Gemini) as its backup', () => {
  it('heads the AI row with Anthropic, keeps Google as the backup and for search, and moves every backup chain — both editions, EN and VI', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      for (const t of [
        'Anthropic (Claude), with Google (Vertex AI, Gemini) as backup',
        'Outside Vietnam (Anthropic in the United States; Google’s global endpoint)',
        'Anthropic’s Claude receives each of the following first; Google’s Gemini receives it instead only when Claude cannot answer (an error, a refusal or an input Claude cannot read).',
        'Search goes to Google alone (Vertex AI Search): where AI search is switched on, public listing details and the words you search for.',
        'Microsoft (Azure AI Translator); Anthropic (Claude) when Microsoft is unavailable, and Google (Gemini on Vertex AI) when Claude is too',
        'the same text goes to Anthropic (Claude) instead, and to Google (Gemini on Vertex AI) when Claude cannot answer either; neither uses it to train its models.',
        'or, when OpenAI is unavailable or cannot answer in time, to Anthropic’s Claude, with Google’s Gemini as backup (see them under “Who else receives your data”).',
        'go to OpenAI’s AI — or, if it doesn’t answer, Anthropic’s Claude, with Google’s Gemini as backup — to sort them',
        'AI moderation: after a listing is published, an AI model (Anthropic’s Claude, with Google Gemini as backup) may check its text and photos for prohibited goods.',
        'a moderator may ask an AI model (Anthropic’s Claude, with Google Gemini as backup) to read the case — what is sent is listed for Anthropic and Google under “Who else receives your data”',
      ]) expect(en, `${site}: ${t}`).toContain(t)
      // No paragraph still names Gemini as the model on its own, and the job-matching row keeps the label the pipeline greps for.
      expect(en, site).not.toMatch(/AI model \(Google Gemini\)|Google’s Gemini AI (reads|to fill)|is checked by Google’s Gemini/)
      expect(en, site).not.toContain('or Google’s if it doesn’t answer')
      expect(en, site).not.toContain('or to Google when OpenAI is unavailable')
      expect(en, site).toContain('Anthropic (Claude)')
      cleanup()
      const vi = await policy(site, 'vi')
      for (const t of [
        'Anthropic (Claude), dự phòng là Google (Vertex AI, Gemini)',
        'Ngoài Việt Nam (Anthropic tại Hoa Kỳ; điểm truy cập toàn cầu của Google)',
        'Claude của Anthropic nhận từng dữ liệu dưới đây trước; Gemini của Google chỉ nhận thay khi Claude không trả lời được',
        'Tìm kiếm chỉ được gửi đến Google (Vertex AI Search): khi tìm kiếm bằng AI được bật, thông tin công khai của tin đăng và từ khóa bạn tìm kiếm.',
        'cùng văn bản đó được gửi đến Anthropic (Claude), và đến Google (Gemini trên Vertex AI) khi Claude cũng không thể xử lý',
        'Kiểm duyệt bằng AI: sau khi tin được đăng, một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini)',
      ]) expect(vi, `${site}: ${t}`).toContain(t)
      expect(vi, site).not.toMatch(/mô hình AI \(Google Gemini\)|AI Gemini của Google (đọc|kiểm tra)/)
      cleanup()
    }
  })
})

describe('/privacy — the voice guide (owner, 2026-10-28: "processor not important add to privacy")', () => {
  it('OpenAI and Soniox as recipients, Google as the backup, the cross-border list, and the "Voice guide" paragraph — both languages', async () => {
    const en = await policy('marketplace')
    const vi = await policy('marketplace', 'vi')
    for (const t of [
      'When you talk to eno’s voice guide: the words it heard, your last few turns with it, and a summary of the eno.vn page you are on',
      'When you import from Facebook: the text and first photo of each listing.',
      'Only when you talk to eno’s voice guide: your voice, streamed while the guide is listening, to turn it into text, when our own speech server is busy or unavailable; and the guide’s answers, to speak them aloud. We keep no recording.',
      'And, only when OpenAI is unavailable or cannot answer in time, what eno’s voice guide would have sent to OpenAI (see OpenAI).',
      'Voice guide: if you open eno’s voice guide (from ✨) and tap Start, your voice is streamed to our own speech server in Vietnam while the guide listens, to turn it into text, or to Soniox when our server is busy or unavailable',
      'We keep a count of how long your account used the guide that day, for two days, to apply its daily limit.',
    ]) expect(en, t).toContain(t)
    for (const t of [
      'Chỉ khi bạn nói chuyện với trợ lý giọng nói của eno: giọng nói của bạn, truyền trực tiếp trong lúc trợ lý đang nghe',
      'Trợ lý giọng nói: nếu bạn mở trợ lý giọng nói của eno (từ ✨) và bấm Bắt đầu',
      'Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend',
    ]) expect(vi, t).toContain(t)
  })
})

describe('/privacy — "Say it": the spoken answers of a visitor without an account (owner, 2026-12-31)', () => {
  it('who hears it, for how long, and that nobody else does — both languages, in the button\'s own words', async () => {
    const en = await policy('marketplace')
    for (const t of ['press “Say it” in eno’s helper', 'for 10 seconds at most', 'opens the microphone again by itself for that answer, for up to 6 answers', 'press “Stop” or “That’s all”, say nothing, or leave or hide the page', 'our own speech server in Vietnam to turn it into text. We do not record it, and we do not send it to anyone else.']) expect(en, t).toContain(t)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    for (const t of ['bấm “Nói đi” ở trợ lý của eno', 'tối đa 10 giây', 'tự mở lại micro cho câu trả lời đó, tối đa 6 câu trả lời', 'bấm “Dừng” hoặc “Vậy là đủ”', 'Chúng tôi không ghi âm và không gửi giọng nói đó cho bất kỳ ai khác.']) expect(vi, t).toContain(t)
  })
})

describe('/privacy — the Trustpilot invite (owner, 2026-11-17: one in-app note, nothing sent to Trustpilot)', () => {
  it('names the one ask, that Trustpilot gets nothing, and the record that stops a second ask — both languages', async () => {
    const en = await policy('marketplace')
    for (const t of [
      'one notification on eno.vn asks whether you would review eno on Trustpilot',
      'we send Trustpilot nothing about you',
      'so we never ask twice',
    ]) expect(en, t).toContain(t)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    for (const t of ['đánh giá eno trên Trustpilot', 'không bao giờ hỏi lại']) expect(vi, t).toContain(t)
  })
})

describe('/privacy — price-drop alerts for saved listings (owner, 2026-11-17: explicit opt-in)', () => {
  it('names the switch, the channels, the night rule, the per-listing cap, the record — and a consent purpose; both languages', async () => {
    const en = await policy('marketplace')
    for (const t of [
      'If you switch on “Tell me when a saved listing drops in price” on the Saved page, we also use them to tell you when one drops in price',
      'but never by push between 22:00 and 07:00 Vietnam time — at most once a day for each listing',
      'and we keep when you switched it on or off and the version of the words you were shown.',
      'With your consent only, given with its own switch on the Saved page: to tell you when a listing you saved drops in price (see “Saved listings”).',
    ]) expect(en, t).toContain(t)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    for (const t of [
      'Nếu bạn bật “Báo cho tôi khi tin đã lưu giảm giá” tại trang Tin đã lưu',
      'nhưng không gửi thông báo đẩy từ 22:00 đến 07:00 giờ Việt Nam',
      'Chỉ khi có sự đồng ý của bạn, được đưa ra bằng công tắc riêng tại trang Tin đã lưu',
    ]) expect(vi, t).toContain(t)
  })
})

// ⛔ THE RENTERS' AVAILABILITY CHECK WAS REMOVED (b6750b930; owner, 2026-11-25: "update legal pages no need to warn users" —
// the Terms' version 4, LEGAL_AMENDMENT). Nothing writes its device list or draft any more (leftovers are deleted on page
// load and at sign-out — sign-out-storage.ts), and its sign-in place is gone. What stays is the requests already sent:
// cards in the person's thread with our team, which cannot be recalled, leave the inbox only when the thread is deleted
// there, and go with the account (account-erasure.ts).
describe('/privacy — the removed availability check', () => {
  it('drops the device row and the sign-in place, and says where the requests already sent stay — both editions, EN and VI', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      expect(en, site).not.toMatch(/Rental availability list|The rentals you asked us to check|the rental check/)
      expect(en, site).toContain('for each place that asks (a first save, chat, an offer, a saved search, posting,')
      expect(en, site).toContain('If you once asked our team to check whether rentals were still available (a service we no longer offer), the request you sent — the rentals you picked, what you wrote about what you were looking for, and the Zalo, WhatsApp or email contact you gave — stays in your conversation with our team like any other message: deleting that conversation removes it from your inbox only, and it is deleted when you delete your account.')
      cleanup()
      const vi = await policy(site, 'vi')
      expect(vi, site).not.toMatch(/Danh sách kiểm tra phòng trống|kiểm tra phòng trống/)
      expect(vi, site).toContain('với từng chỗ mời đăng nhập (lần lưu tin đầu tiên, nhắn tin, trả giá, lưu tìm kiếm, đăng tin,')
      expect(vi, site).toContain('Nếu trước đây bạn đã nhờ đội ngũ của chúng tôi kiểm tra tin cho thuê còn trống hay không (dịch vụ chúng tôi không còn cung cấp), yêu cầu bạn đã gửi')
      expect(vi, site).toContain('xóa cuộc trò chuyện đó chỉ gỡ nó khỏi hộp thư của bạn, và yêu cầu bị xóa khi bạn xóa tài khoản.')
      cleanup()
    }
  })
})

// ⛔ eno.forum OFF eno.vn (owner, 2026-11-29: "remove eno.forum mentions from eno.vn everywhere no more eno.forum it hosts our
// internal tool reach app" — the Terms' version 5, LEGAL_AMENDMENT; immediate). The affiliation paragraph (AFFILIATION,
// site-legal.ts) leaves "Who is responsible for your data" on both editions, and eno.vn's policy names eno.forum nowhere.
describe('/privacy — the affiliation paragraph removed', () => {
  it('drops AFFILIATION on both editions, EN and VI, and eno.vn’s policy names no eno.forum', async () => {
    const { AFFILIATION } = await import('@/lib/site-legal')
    for (const site of ['marketplace', 'services'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        const text = (await policy(site, lang)).replace(/\s+/g, ' ')
        expect(text, `${site}/${lang}`).not.toContain(AFFILIATION.en)
        expect(text, `${site}/${lang}`).not.toContain(AFFILIATION.vi)
        expect(text, `${site}/${lang}`).not.toMatch(/related websites in the same ENO brand family|cùng thuộc nhóm thương hiệu ENO/)
        if (site === 'marketplace') expect(text, lang).not.toMatch(/eno\.forum/i)
        cleanup()
      }
    }
  })
})

// ⛔ GOOGLE ADSENSE FOR EVERY WEBSITE VISITOR (owner, 2026-11-30: "no need to ask just serve everyone" — the Quy chế's version 9,
// REGULATIONS_AMENDMENT, the same day as version 8's consent-only rule, which it replaces; this text still dated on its own,
// PRIVACY_TEXT_PUBLISHED 2026-11-30). What Google receives, the cookies (kept on withdrawal now), that the ads show to everyone
// and Advertising only personalises them, "limited ads" in the EEA/UK/CH, the transfer abroad and withdrawal — on both
// editions, EN and VI — while every promise the policy made of the three optional uses stays: each is off until switched on,
// and declining stops all of them. Showing Google's ads is not one of them, and the basis paragraph says so by name.
describe('/privacy — Google AdSense for every website visitor, personalised only with Advertising', () => {
  it('names AdSense as a recipient for everyone, the personalisation under Advertising, its cookies and withdrawal — both editions, EN and VI', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = (await policy(site, 'en')).replace(/\s+/g, ' ')
      cleanup()
      for (const fact of [
        'Google (Google AdSense) — every visitor of the website and of the eno apps',
        'For every visitor of the website and of the eno apps (iOS app version 1.4 and Android app version 1.0.6 onwards), whatever they choose in the cookie settings. On the website:',
        // The Quy chế's version 11: the slots load lazily, so the request waits for the ad space to come near the screen.
        'On the website: when an ad space on a page comes near your screen, your browser requests the ads from Google',
        'On the website, when an ad space on a page comes near your screen, your browser loads Google’s ad code',
        'your IP address, your browser and device details, the address of the page (including any search words in it) and its own cookie identifiers — for example __gads, __gpi and __eoi',
        'Unless you switched on Advertising in answer to the cookie notice that names Google AdSense, we ask Google for non-personalised ads only',
        'to prevent fraud and invalid traffic, to limit how often an ad is shown and for aggregated reporting',
        'in the EEA, the UK and Switzerland Google itself may serve only limited ads',
        'With that choice, Google may also use it to personalise the ads you see.',
        'https://policies.google.com/technologies/partner-sites',
        'We send Google nothing from your account.',
        // The purposes: showing them, for everyone (no basis claimed); personalising them, with consent.
        'For every visitor of the website, whatever they choose in the cookie settings, and in the eno apps from iOS app version 1.4 and Android app version 1.0.6: to show Google’s ads (Google AdSense) in fixed, labelled places — non-personalised unless Advertising is on, and always non-personalised in the apps',
        'and to let Google personalise the ads it shows on this site (Google AdSense)',
        'and except Google’s ads on the website and in the eno apps, which are shown to every visitor whatever they choose — only their personalisation depends on your Advertising choice, and in the apps they are never personalised',
        // The cookies section.
        'Google’s ads on this site (Google AdSense) are shown to every visitor, in fixed, labelled places on the website and, from iOS app version 1.4 and Android app version 1.0.6, in the same places in the eno apps — whatever you choose here, and before you choose.',
        // "Remove ads" on Google's word (the Quy chế's version 13, owner 2026-12-03), and what is kept for it.
        'it opens Google’s own confirmation for adding eno.vn to your Google favorites (Google used to call them preferred sources), and Google’s ads are turned off in the browser or app where you tapped it only when Google tells the page that eno.vn was added to your favorites or was already in them.',
        'If you close it, do not sign in to Google, or Google cannot add eno.vn with your account, the ads stay.',
        'That one answer — added, already added or not possible — is all Google sends us, and we never learn which Google account it was; with Analytics on, we also record the answer in Google Analytics.',
        'from before 3 December 2026 no longer counts, because Google never confirmed it',
        'the button opens our page /google-favorites (in the apps, in the in-app browser), which asks the same and shows no ads',
        'once a page of the website has asked Google for an ad, and on /google-favorites, your browser also loads Google’s code for it from news.google.com',
        'whether Google’s ads are off here because Google confirmed your “Remove ads” choice (eno:noads)',
        'when you tapped “Remove ads” (eno:fav-asked, used for 30 minutes, so that Google’s answer is matched to your tap) and, when you tapped it in the app, a one-time code (eno:fav-code, so that the app knows the reply comes from the page it opened)',
        'What Advertising changes is personalisation',
        'a yes given to earlier wording does not count',
        'Everyone else gets non-personalised ads, for which Google still uses its cookies to prevent fraud and invalid traffic',
        'processes this data on servers outside Vietnam',
        'If you switch Advertising off, the ads are non-personalised from then on (a page that was showing personalised ads reloads).',
        'We do not delete Google’s ad cookies when you do, because Google uses them for non-personalised ads too',
        'and the personalisation of Google’s ads (Google AdSense) only if you switch on Advertising',
        'its tracking stops (Google’s ads are non-personalised from then on)',
        'though not Google AdSense’s own cookies, which non-personalised ads use too',
        // The device-storage rows: AdSense's cookies apart, and not deleted on withdrawal.
        'Google AdSense cookies (__gads, __gpi, __eoi) — every visitor of the website',
        'We do not delete them when you switch Advertising off, because Google uses them for non-personalised ads too.',
        // The apps' identifiers have their own row.
        'Google’s ad identifiers in the eno apps (iOS app version 1.4 and Android app version 1.0.6 onwards)',
        // The re-ask: "or sooner".
        'Your choice is remembered for 12 months; after that we ask again — or sooner, if what we ask you about changes, as it did on 30 November 2026 when Google’s ads were added.',
        // Every promise the policy made of the three optional uses still holds.
        'three optional uses, and each stays off until you switch it on',
        'each optional use has its own switch, and each is off until you turn it on',
      ]) expect(en, `${site}: ${fact.slice(0, 50)}`).toContain(fact)
      // ⛔ Version 8's consent-only sentences are gone.
      for (const gone of [
        'Google (Google AdSense) — only if you switch on Advertising',
        'and only for an Advertising choice made in answer to the cookie notice',
        'Advertising also covers Google’s ads on this site',
        'Only then does your browser load Google’s ad code',
        'nothing is requested from Google',
        'Google’s ads stop from the next page you open at the latest',
        'we delete the Google ad cookies stored for this site',
        'Google AdSense’s __gads, __gpi and __eoi among them',
        'set only once Google’s ads have loaded',
        'to let Google show ads on this site',
        'Decline and no third-party tracking runs',
        // Version 9's website-only words (the Quy chế's version 10 put Google's ads in the apps too).
        'never in the eno app',
        'Only on the website',
        'Inside the eno mobile app, Analytics and Advertising are always off, whatever is stored.',
        // Before the slots loaded lazily (the Quy chế's version 11).
        'when a page with an ad space loads',
        // The tap that removed the ads by itself (until the Quy chế's version 13).
        'so the tap is enough',
        'undo it straight after the tap',
        'a few fixed, labelled places',
      ]) expect(en, `${site}: gone — ${gone.slice(0, 50)}`).not.toContain(gone)
      const vi = (await policy(site, 'vi')).replace(/\s+/g, ' ')
      cleanup()
      for (const fact of [
        'Google (Google AdSense) — mọi người truy cập website và người dùng ứng dụng eno',
        'Với mọi người truy cập website và người dùng ứng dụng eno (từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android), bất kể lựa chọn trong phần cài đặt cookie. Trên website:',
        'chúng tôi chỉ yêu cầu Google hiển thị quảng cáo không được cá nhân hóa',
        'tại Khu vực Kinh tế châu Âu, Vương quốc Anh và Thụy Sĩ, chính Google có thể chỉ hiển thị quảng cáo giới hạn',
        'Quảng cáo của Google trên website này (Google AdSense) được hiển thị cho mọi người truy cập',
        'quảng cáo của Google chỉ được tắt trong trình duyệt hoặc ứng dụng nơi bạn đã nhấn khi Google báo cho trang biết eno.vn đã được thêm vào, hoặc đã có sẵn trong, mục yêu thích của bạn.',
        'Google chỉ gửi cho chúng tôi một câu trả lời đó — đã thêm, đã có sẵn hoặc không thể thêm — và chúng tôi không bao giờ biết đó là tài khoản Google nào',
        'trước ngày 3 tháng 12 năm 2026 không còn được tính, vì Google chưa từng xác nhận',
        'nút này mở trang /google-favorites của chúng tôi (trong ứng dụng, trang mở trong trình duyệt tích hợp)',
        'một mã dùng một lần (eno:fav-code, để ứng dụng biết câu trả lời đến từ đúng trang mà ứng dụng đã mở)',
        'Mục Quảng cáo chỉ quyết định việc cá nhân hóa',
        'lựa chọn đồng ý theo nội dung thông báo trước đó không được tính',
        'Nếu bạn tắt Quảng cáo, quảng cáo từ đó trở đi không được cá nhân hóa',
        'Khi đó chúng tôi không xóa các cookie quảng cáo của Google, vì Google cũng dùng chúng cho quảng cáo không được cá nhân hóa',
        'cho phép Google cá nhân hóa quảng cáo hiển thị trên website này (Google AdSense)',
        'Cookie của Google AdSense (__gads, __gpi, __eoi) — mọi người truy cập website',
        'sau đó chúng tôi hỏi lại — hoặc sớm hơn, nếu nội dung chúng tôi hỏi thay đổi, như ngày 30 tháng 11 năm 2026 khi quảng cáo của Google được bổ sung',
        'mỗi mục đều tắt cho đến khi bạn bật',
      ]) expect(vi, `${site}/vi: ${fact.slice(0, 50)}`).toContain(fact)
      for (const gone of ['chỉ khi bạn bật Quảng cáo', 'Mục Quảng cáo cũng bao gồm quảng cáo của Google', 'chúng tôi xóa các cookie quảng cáo của Google được lưu cho website này', 'cho phép Google hiển thị quảng cáo trên website này', 'không bao giờ trong ứng dụng eno', 'Chỉ trên website', 'nên chỉ cần nhấn nút', 'hoàn tác ngay sau khi nhấn', 'một số vị trí cố định']) {
        if (gone === 'chỉ khi bạn bật Quảng cáo') {
          // Meta's and TikTok's rows keep it; Google AdSense's no longer does.
          expect(vi, `${site}/vi`).not.toContain('Google (Google AdSense) — chỉ khi bạn bật Quảng cáo')
        } else expect(vi, `${site}/vi: gone — ${gone.slice(0, 40)}`).not.toContain(gone)
      }
    }
    // eno.vn: declining still stops every optional use, server-side included — and says plainly that Google's ads remain.
    expect(await policy('marketplace')).toContain('Decline and none of these runs, server-side included — Google’s ads still appear, non-personalised, as described above.')
  })

  it('is dated on its own: the Terms did not change, so the later date is PRIVACY_TEXT_PUBLISHED', async () => {
    const { LEGAL_AMENDMENT, REGULATIONS_AMENDMENT } = await import('@/lib/compliance/legal-amendment')
    const { PRIVACY_TEXT_PUBLISHED } = await import('@/lib/compliance/privacy-updated')
    expect(PRIVACY_TEXT_PUBLISHED).toBe('2026-12-31')
    // 2026-12-14: "Page visit count", the same way. 2026-12-13: "Visit outcomes" (the consent-gated visit record) re-dates the policy on its own, outside any amendment, past the
    // Quy chế's version 14 (2026-12-09), which did not change /privacy.
    // The jobs desk's cap of five (owner, 2026-12-02), like "Remove ads" beside every ad (2026-12-01), is outside any amendment: the policy's own date moves past the Quy chế's
    // versions 8 to 11 (2026-11-30). On 2026-12-02 it was also the Quy chế's version 12's day ("How long we keep your data"), and
    // on 2026-12-03 it was version 13's ("Remove ads" on Google's word). Version 14 (2026-12-09, Articles 6 and 7 — who may review
    // a seller) does not change /privacy, so the policy keeps version 13's day and the Quy chế's record moves on alone.
    // Version 15 (2027-01-01, twice the places for Google's ads) does not change it either: the policy keeps its own day.
    expect(PRIVACY_TEXT_PUBLISHED).not.toBe(REGULATIONS_AMENDMENT.published)
    expect(PRIVACY_TEXT_PUBLISHED > LEGAL_AMENDMENT.published).toBe(true)
    expect(await policy('marketplace')).toContain('Last updated: 31 December 2026')
  })
})

// ⛔ GOOGLE'S ADS IN THE APPS (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same slots as website",
// "No prompt, non-personalised", legal "Immediate"; the Quy chế's version 10, the same day as versions 8 and 9, so this text is
// still dated 2026-11-30). From iOS 1.4 and Android 1.0.6 the apps show Google's ads through Google's Mobile Ads SDK, always
// non-personalised; the policy names the apps, says non-personalised, lists what Google receives there and names the device
// identifiers — and "always off" stays a statement about the switches, now saying plainly that the apps still show ads.
describe('/privacy — Google’s ads in the eno apps, always non-personalised', () => {
  it('names the apps, the versions, non-personalised, what Google receives and the identifiers — both editions, EN and VI', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = (await policy(site, 'en')).replace(/\s+/g, ' ')
      cleanup()
      for (const fact of [
        // The recipients row.
        'In the eno apps, the same places show Google’s ads through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), always non-personalised:',
        'Google receives your IP address (and an approximate location derived from it), your device and operating-system details, the app’s name and version, the address of the page, your interactions with the ads, diagnostic data and device identifiers',
        'on Android, among them your phone’s advertising ID, which you can reset or delete in your phone’s settings; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA), because the app never asks for tracking permission',
        'Earlier app versions, and pages the apps open in a separate sheet or in their in-app browser, show no Google ads.',
        'Showing ads from other advertisers on this site and in the eno apps, which helps pay for the service.',
        // The device-storage row.
        'Google’s Mobile Ads SDK built into the app reads or keeps device identifiers',
        'on Android you can reset or delete the advertising ID in your phone’s settings; deleting the app removes what it keeps on your phone',
        // The in-app sentence: the switches stay off, and that is not "no ads".
        'Inside the eno mobile apps, Analytics and Advertising are always off, whatever is stored, and the iPhone app never asks for Apple’s tracking permission — which does not mean the apps show no ads: from iOS app version 1.4 and Android app version 1.0.6 they show Google’s ads in the same places as the website, through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), always non-personalised.',
        'For them Google also receives device identifiers — on Android, among them your phone’s advertising ID',
      ]) expect(en, `${site}: ${fact.slice(0, 50)}`).toContain(fact)
      const vi = (await policy(site, 'vi')).replace(/\s+/g, ' ')
      cleanup()
      for (const fact of [
        'Trong ứng dụng eno, cùng các vị trí đó hiển thị quảng cáo của Google qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google), luôn ở dạng không được cá nhân hóa:',
        'trên Android, trong đó có mã nhận dạng quảng cáo của điện thoại, mà bạn có thể đặt lại hoặc xóa trong phần cài đặt của điện thoại; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA)',
        'Mã định danh quảng cáo của Google trong ứng dụng eno (từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android)',
        'Trong ứng dụng di động eno, Phân tích và Quảng cáo luôn tắt, bất kể lựa chọn đã lưu, và ứng dụng trên iPhone không bao giờ xin quyền theo dõi của Apple — điều đó không có nghĩa là ứng dụng không có quảng cáo',
        'và trong ứng dụng, quảng cáo không bao giờ được cá nhân hóa',
      ]) expect(vi, `${site}/vi: ${fact.slice(0, 50)}`).toContain(fact)
      expect(vi, `${site}/vi`).not.toContain('Trong ứng dụng di động eno, Phân tích và Quảng cáo luôn tắt, bất kể lựa chọn đã lưu.')
    }
  })
})

describe('/privacy — its text and its date move together (commit gate B2)', () => {
  it('⛔ the policy as rendered matches PRIVACY_TEXT_FINGERPRINT — a change to the text must decide its date', async () => {
    // The build-time switches the page reads, pinned empty (commit gate B4, opus): a shell or CI env that sets them
    // must not move the hash and send someone to re-date a policy whose text did not change.
    vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', '')
    vi.stubEnv('NEXT_PUBLIC_APPLE_SIGNIN', '')
    const parts: string[] = []
    for (const edition of ['marketplace', 'services'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        parts.push(`${edition}/${lang}\n${(await policy(edition, lang)).replace(/\s+/g, ' ').trim()}`)
        cleanup()
      }
    }
    const fingerprint = createHash('sha256').update(parts.join('\n\n')).digest('hex').slice(0, 16)
    const { PRIVACY_TEXT_FINGERPRINT, PRIVACY_TEXT_PUBLISHED } = await import('@/lib/compliance/privacy-updated')
    expect(
      fingerprint,
      `/privacy's text changed. Shipping outside a legal amendment? Re-date PRIVACY_TEXT_PUBLISHED (now ${PRIVACY_TEXT_PUBLISHED}) ` +
        `to the day it deploys. Then set PRIVACY_TEXT_FINGERPRINT to '${fingerprint}' (src/lib/compliance/privacy-updated.ts).`,
    ).toBe(PRIVACY_TEXT_FINGERPRINT)
  })
})

describe('/privacy — which language governs', () => {
  it('⛔ no longer says the English version is authoritative', async () => {
    for (const lang of ['en', 'vi'] as const) {
      const text = await policy('marketplace', lang)
      expect(text).not.toMatch(/English version of this policy is the authoritative/i)
      cleanup()
    }
  })

  it('⛔ while LEGAL_VI_APPROVED is false it says the Vietnamese is under review — and declares no prevailing language', async () => {
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('Bản tiếng Việt của trang này là bản dịch do eno biên soạn và đang được luật sư rà soát.')
    expect(vi).toContain('chưa có bản ngôn ngữ nào được xác định là có giá trị ưu tiên')
    expect(vi).not.toMatch(/có giá trị pháp lý/)
    cleanup()
    const en = await policy('marketplace', 'en')
    expect(en).toContain('The Vietnamese text of this page is a translation prepared by eno that our lawyers are still reviewing.')
    expect(en).toContain('neither language version prevails over the other')
    expect(en).not.toMatch(/legally binding|có giá trị pháp lý|authoritative/i)
  })

  it('when counsel signs off (LEGAL_VI_APPROVED) it says the Vietnamese is the legally binding text', async () => {
    expect(await policy('marketplace', 'vi', { LEGAL_VI_APPROVED: true })).toContain('Bản tiếng Việt là bản có giá trị pháp lý.')
  })
})

describe('/privacy — a Vietnamese reader gets the authored Vietnamese', () => {
  it('⛔ the vi render carries the Vietnamese body, headings and tables — not the English source', async () => {
    const text = await policy('marketplace', 'vi')
    expect(text).toContain('Chính sách bảo vệ dữ liệu cá nhân')
    expect(text).toContain('Bên kiểm soát dữ liệu cá nhân')
    expect(text).toContain('Dữ liệu của bạn được lưu ở đâu')
    expect(text).toContain('Các bên nhận dữ liệu cá nhân')
    expect(text).toContain('Những gì website lưu trên thiết bị của bạn')
    expect(text).not.toContain('Account information:')
    expect(text).not.toContain('Who else receives your data')
  })

  it('⛔ services edition: the passport page and portrait going to Claude (Gemini as its backup) outside Vietnam is disclosed, in both languages', async () => {
    // src/app/api/visa/applications/[id]/extract/route.svc.ts:241-244 → getGemini(): Claude first, Gemini (location 'global') as
    // its backup since 2026-11-26 (src/lib/ai/claude-first.ts)
    const en = await policy('services')
    expect(en).toContain('Anthropic (Claude — in the United States, outside Vietnam) receives the image of the passport data page and the portrait photograph you upload')
    expect(en).toContain('when Claude cannot answer, Google (Vertex AI, Gemini — Google’s global endpoint, outside Vietnam) receives them instead, for the same purpose.')
    expect(en).toContain('using Anthropic’s Claude AI model (or Google’s Gemini, its backup)')
    cleanup()
    const vi = await policy('services', 'vi')
    expect(vi).toContain('nhận ảnh trang thông tin hộ chiếu và ảnh chân dung bạn tải lên')
    expect(vi).toContain('mô hình AI Claude của Anthropic (hoặc Gemini của Google, bên dự phòng)')
    cleanup()
    // and none of it reaches the marketplace render
    expect(await policy('marketplace')).not.toContain('passport data page')
  })

  it('the services edition’s own section is authored in Vietnamese too', async () => {
    const text = await policy('services', 'vi')
    expect(text).toContain('Hồ sơ thị thực: giấy tờ, sự đồng ý và đơn vị cung cấp')
    expect(text).not.toContain('Visa applications: documents, consent and the provider')
  })
})

describe('/privacy — the impact-assessment dossiers', () => {
  it('⛔ while PDP_DOSSIERS_FILED is false it claims no filing, and no longer ties it to company registration', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('being prepared for filing with the Ministry of Public Security (Department of Cybersecurity and High-Tech Crime Prevention, A05)')
    expect(text).toContain('They have not been filed yet')
    expect(text).not.toMatch(/have filed both|file them with the Ministry/)
    expect(text).not.toContain('as our company registration completes')
  })

  it('says they are filed only once PDP_DOSSIERS_FILED is true', async () => {
    const text = await policy('marketplace', 'en', { PDP_DOSSIERS_FILED: true })
    expect(text).toContain('have filed both with the Ministry of Public Security')
    expect(text).not.toContain('They have not been filed yet')
  })
})

describe('/privacy — the facts it states match the code', () => {
  it('⛔ hosting: our own server in Vietnam, backups in Ho Chi Minh City — not "Singapore", not Supabase/Google Cloud as hosts', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('on our own server in Vietnam')
    expect(text).toContain('Bizfly Simple Storage, in Ho Chi Minh City')
    expect(text).not.toMatch(/Singapore|Supabase|Google Cloud \(the servers/)
  })

  it('⛔ names the recipients the code actually sends to, and drops the retired ones', async () => {
    const text = await policy('marketplace')
    for (const r of ['Cloudflare', 'Microsoft (Azure AI Translator)', 'Google (Vertex AI, Gemini)', 'Anthropic (Claude)', 'Resend', 'CARTO', 'OpenStreetMap', 'Meta (WhatsApp Business)', 'AccessTrade', 'Google Analytics', 'Meta (Conversions API)']) {
      expect(text, r).toContain(r)
    }
    expect(text).not.toContain('Google Cloud Translation') // removed 2026-09-19 (src/lib/translate.ts)
    expect(text).not.toMatch(/bound by a data-processing agreement/) // no copies collected yet
  })

  it('⛔ ora (agent-traffic measurement): on eno.vn only, nothing that identifies you, and names what never goes — both languages', async () => {
    const vn = await policy('marketplace')
    expect(vn).toContain('ora (era labs)')
    expect(vn).toContain('Nothing that identifies you. For each view of a public page of eno.vn by a visitor who is not signed in')
    expect(vn).toContain('otherwise only the word “browser” or “other”')
    expect(vn).toContain('Never your IP address, your cookies, your account or anything else that identifies you.')
    expect(await policy('marketplace', 'vi')).toContain('Không có thông tin nào nhận diện bạn.')
  })

  it('⛔ ora is not named on the forum: its zone is never reported', async () => {
    expect(await policy('services')).not.toContain('ora (era labs)')
  })

  it('⛔ location: no "sorts listings by distance" (there is no distance sort) — it filters, estimates and fills in', async () => {
    const text = await policy('marketplace')
    expect(text).not.toMatch(/sort(s)? listings by distance/i)
    expect(text).toContain('showing listings within a distance of you')
  })

  it('names automated processing and how to ask for a person, through the operator’s own contact', async () => {
    const { COMPANY } = await import('@/lib/site-legal')
    const text = await policy('marketplace')
    expect(text).toContain('Automated decisions, and how to ask for a person')
    expect(text).toContain('Trust score')
    expect(text).toContain('AI moderation')
    expect(text).toContain(`write to ${COMPANY.privacyEmail}`)
  })

  it('describes the security processing that runs before any choice, and the counters’ daily digest', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('Cloudflare Turnstile')
    expect(text).toContain('deleted after 36 hours')
  })

  it('lists the on-device storage with when each item is removed', async () => {
    const text = await policy('marketplace')
    for (const s of ['eno-consent-v2', 'After 12 months', 'Your last 30 messages with the AI assistant', 'After 180 days']) {
      expect(text, s).toContain(s)
    }
  })

  it('⛔ the "Join eno" reminder’s keys — and the sign-in gate record (UX3 J1) — are listed, hold no personal data, and the page does not claim sign-out clears them', async () => {
    const { DEVICE_KEY, TAB_KEY } = await import('@/lib/signup-prompt')
    const { GATE_RECORD_KEY } = await import('@/lib/signin-gates')
    const { INTENT_KEY } = await import('@/lib/pending-intent')
    const text = await policy('marketplace')
    expect(text).toContain(`Sign-up reminder (${DEVICE_KEY}, ${TAB_KEY}, ${GATE_RECORD_KEY}, ${INTENT_KEY})`)
    expect(text).toContain('Apart from that action: timings, counts, that one yes/no, the kind of place and the way chosen — no page, listing or identifier.')
    expect(text).toContain('the kind of place and the way chosen at your next sign-in')
    // UX3 J5: the pending action is disclosed, as this tab only, and its lifetime promises only what the code does
    // (pending-intent.ts: spent on use, dropped on close, read as gone after 15 minutes; sign-out-storage.ts).
    expect(text).toContain('that action — the search, the amount or the message and its listing — for this tab only')
    expect(text).toContain('the action also once it is finished or when you sign out, and it is ignored after 15 minutes')
    expect(text).toContain('signing out does not remove it')
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('Lời nhắc đăng ký')
    expect(vi).toContain('đăng xuất không xóa mục này')
    // No "Maybe later" button any more (owner, 2026-10-01) — the copy must not name one.
    expect(text).not.toMatch(/maybe later/i)
    expect(vi).not.toContain('Để sau')
  })

  it('⛔ the reminder’s anonymous daily totals are disclosed — on both editions — as counted without the Analytics choice and keeping nothing about the visitor', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const text = await policy(site)
      expect(text, site).toContain('Sign-up reminder counts')
      // UX3 J1: the coarse label is named, so the page no longer says the totals hold no browser details.
      expect(text, site).toContain('no IP address, account, cookie, browser version or page')
      expect(text, site).toContain('left open when the page was hidden or closed')
      expect(text, site).toContain('the kind of browser (a regular one, Facebook’s, Zalo’s or another app’s built-in browser, the home-screen app or the eno app), phone or computer, and Vietnamese or English')
      // Sign in with Apple (2026-10-08): `apple_click` / gate action `apple` are counted too (src/lib/signup-prompt.ts).
      expect(text, site).toContain('how many times sign-in was opened there, Google, Apple, Facebook or email was chosen, and a sign-in followed')
      expect(text, site).toContain('answered with Google, Apple, Facebook or email')
      expect(text, site).not.toContain('browser details or page')
      expect(text, site).toContain('counted whatever you choose for Analytics')
      const vi = await policy(site, 'vi')
      expect(vi, site).toContain('Số liệu lời nhắc đăng ký')
    }
  })

  it('⛔ on-device lifetimes promise no deletion that nothing performs — the draft TTLs apply only when the form opens again', async () => {
    // post-draft-photos.ts checks PHOTO_TTL_MS only inside loadDraftPhotos. No timer sweeps it. (The rental check's
    // 7-day draft row went with the check — 2026-11-25, the Terms' version 4; its leftovers are cleared on page load.)
    const text = await policy('marketplace')
    expect(text).toContain('are also discarded the next time the form opens if they are more than 24 hours old')
    expect(text).toContain('Nothing removes them before the form is opened again')
    expect(text).not.toContain('an unfinished request is discarded the next time you open the list')
    expect(text).not.toMatch(/after 24 hours at most|an unfinished request after 7 days/)
  })

  it('⛔ chat translation: on by default when languages differ, and a sender’s messages go out on the other person’s switch', async () => {
    // use-chat-translation.ts:126-130 (default ON on a mismatch) · api/messages/translate/route.ts:24 (incoming only)
    const text = await policy('marketplace')
    expect(text).toContain('translation starts switched on in that case')
    expect(text).toContain('the messages you send are translated for the other person while their translation is on')
    expect(text).not.toContain('when you turn on chat translation, the messages you receive')
  })

  it('App Store gate app-ai-notice: eno.forum\'s policy says the apps ask first — and only with the gate on', async () => {
    const ASK = 'In our apps, you are asked before your chats are first translated'
    // `policy()` renders into document.body, so each render is cleaned up before the next is read.
    const read = async (...args: Parameters<typeof policy>) => { cleanup(); return policy(...args) }
    vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', '')
    expect(await read('services')).not.toContain(ASK)
    vi.stubEnv('NEXT_PUBLIC_APP_REVIEW_GATES', 'app-ai-notice')
    const on = await read('services')
    expect(on).toContain(ASK)
    // The existing promises stay word for word on both branches.
    expect(on).toContain('translation starts switched on in that case')
    expect(await read('services', 'vi')).toContain('Trong ứng dụng của chúng tôi, bạn sẽ được hỏi trước')
    // eno.vn's policy is untouched: the apps load only eno.forum.
    expect(await read('marketplace')).not.toContain(ASK)
    cleanup()
    vi.unstubAllEnvs()
  })

  it('⛔ Google receives search terms, a search-by-photo image and text to rephrase', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('the words you search for')
    expect(text).toContain('a photo you choose to search by')
    expect(text).toContain('text you ask us to rephrase')
  })

  it('⛔ the moderators’ AI review of a report is disclosed — what Gemini receives, and that a person decides — on both editions', async () => {
    // The numbers the policy prints are the route's own: src/app/api/admin/ai-review/route.ts.
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const route = readFileSync(join(__dirname, '..', '..', 'api', 'admin', 'ai-review', 'route.ts'), 'utf8')
    expect(route).toMatch(/messages: \{ orderBy: \{ createdAt: 'desc' \}, take: 40\b/)
    expect(route).toContain('const MAX_IMAGES = 4')
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      expect(en, site).toContain('when our team reviews a report or a dispute and asks the AI for a suggestion, that case')
      expect(en, site).toContain('the last 40 messages of the conversation between the two parties')
      expect(en, site).toContain('up to 4 photos (evidence from the dispute, appeal proof or listing photos)')
      expect(en, site).toContain('not the email address or phone number of either account')
      expect(en, site).toContain('suggesting an outcome to our team when it reviews a report or dispute (a member of our team decides)')
      expect(en, site).toContain('AI review of reports: when our team reviews a report or a dispute')
      expect(en, site).toContain('The suggestion is advisory only: it does not decide or change anything in the case by itself, and a member of our team reads the evidence and makes the decision.')
      cleanup()
      const vi = await policy(site, 'vi')
      expect(vi, site).toContain('40 tin nhắn gần nhất trong cuộc trò chuyện giữa hai bên')
      expect(vi, site).toContain('cùng tối đa 4 ảnh')
      expect(vi, site).toContain('Hỗ trợ xem xét báo cáo bằng AI')
      expect(vi, site).toContain('Gợi ý này chỉ mang tính tham khảo')
      cleanup()
    }
  })

  it('⛔ the business tax code goes to VietQR — named as a recipient, not described as the tax authority', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('VietQR’s public business-register service (api.vietqr.io')
    expect(text).toContain('VietQR (api.vietqr.io)')
    expect(text).not.toContain('against the tax authority’s public business register')
  })

  it('⛔ Cloudflare is described as carrying all traffic, and the intro no longer promises “nothing else”', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('Everything sent between your device and this site passes through Cloudflare’s network')
    expect(text).not.toMatch(/for the purpose listed, and nothing else/)
  })

  it('describes consent v2: three separate uses, all off until switched on, and the record kept', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('three optional uses, and each stays off until you switch it on')
    expect(text).toContain('not to your IP address')
    expect(text).toContain('the Meta and Google advertising cookies')
    expect(text).not.toMatch(/Allow all|Essential only/)
  })
})

/**
 * SIGN IN WITH APPLE (2026-10-08, D12: one dated update shipped with the SIWA dark deploy). Apple is a recipient
 * like Google, with what it sends (the name only the first time, a private relay address if the person hides
 * theirs), the token kept ONLY to revoke at deletion (TN3194), and the relay that carries our mail; Meta never
 * gets the email hash of an Apple account or a relay address (D14, meta-capi.ts). Both editions.
 */
describe('/privacy — Sign in with Apple', () => {
  it('⛔ names Apple as a recipient — what it sends, the token kept only for revocation, the relay — in both languages', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      expect(en, site).toContain('Apple (Sign in with Apple)')
      expect(en, site).toContain('the first time only and only if you share it, your name')
      expect(en, site).toContain('a private relay address that forwards to it')
      expect(en, site).toContain('We keep a sign-in token from Apple, stored encrypted, only so that when you delete your account we can ask Apple to end this site’s access to your Apple Account.')
      expect(en, site).toContain('Emails we send to a private relay address pass through Apple’s relay service on their way to you.')
      cleanup()
      const vi = await policy(site, 'vi')
      expect(vi, site).toContain('Apple (Đăng nhập bằng Apple)')
      expect(vi, site).toContain('chỉ để khi bạn xóa tài khoản, chúng tôi có thể yêu cầu Apple chấm dứt quyền truy cập')
      cleanup()
    }
  })

  it('⛔ account information and the cross-border notice name Apple', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('if you use Sign in with Apple, your name from Apple — only the first time, and only if you choose to share it')
    expect(text).toContain('Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend')
  })

  it('⛔ D14: the Meta row and the Advertising paragraph say the email hash is never sent for an Apple account or a relay address', async () => {
    const en = await policy('marketplace')
    expect(en).toContain('never your email address if you use Sign in with Apple, or if it is an Apple private relay address')
    expect(en).toContain('with your email address (never if you use Sign in with Apple, or for an Apple private relay address), phone number and account identifier scrambled (hashed) first')
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('không bao giờ gửi email của bạn nếu bạn dùng Đăng nhập bằng Apple, hoặc nếu')
  })

  // Sign in with LinkedIn — removed 2026-10-16 (owner: "remove linkedin login"), never switched on: no row, no sign-in data,
  // no withdrawal route. LinkedIn stays only as our own social page.
  it.each(['marketplace', 'services'] as const)('%s: LinkedIn is no sign-in recipient any more', async (site) => {
    const en = await policy(site)
    expect(en).not.toContain('Sign in with LinkedIn')
    expect(en).not.toContain('LinkedIn profile saved as a PDF')
    cleanup()
    expect(await policy(site, 'vi')).not.toContain('Đăng nhập bằng LinkedIn')
  })
  // Teacher CV import (owner, 2026-10-15; autofill 2026-10-16) — both editions (one codebase, one database).
  it.each(['marketplace', 'services'] as const)('%s: the CV reading — Claude (Gemini as its backup) reads the whole file, its text is never kept, the phone and a PDF fill in, and it decides nothing', async (site) => {
    const en = await policy(site)
    expect(en).toContain('only when you choose “Fill it in from my CV” in the teacher profile form, the CV you choose — for a Word file, the text your browser reads from it — which the AI reads in full; we never keep its text (a PDF is kept only as the private CV attached to your profile, which you can replace or remove at any time and which is deleted with your profile)')
    expect(en).toContain('filling in a teacher profile from a CV you choose')
    expect(en).toContain('The phone number in your CV fills an empty phone field, and a CV that is a PDF is attached to your profile as your private CV unless you already have one')
    expect(en).toContain('Filling in a teacher profile from a CV: when you ask, an AI model (Anthropic’s Claude, with Google Gemini as backup) reads the CV you choose')
    expect(en).toContain('is read by Anthropic’s Claude AI (or Google’s Gemini, its backup) to fill in the answers you have not given yet (see Anthropic and Google under “Who else receives your data”)')
    expect(en).toContain('neither Anthropic nor Google uses it to train its AI, Anthropic deletes it within 30 days (up to 2 years if its automated checks flag a request as misuse), and Google may hold it briefly to answer, and for up to 90 days if its automated checks flag a request as misuse.')
    cleanup()
    expect(await policy(site, 'vi')).toContain('Điền hồ sơ giáo viên từ CV')
  })
  // The teacher profile photo check (owner, 2026-10-16) — what is sent, what is kept, what it decides, the human route.
  it.each(['marketplace', 'services'] as const)('%s: the profile photo check — Claude (Gemini as its backup) sees the photo, only the result is kept, a person can approve it', async (site) => {
    const en = await policy(site)
    expect(en).toContain('And the profile photo you choose for a teacher profile — and, once, the photos already on teacher profiles — to check that it is a real photo showing a face — on the same terms.')
    expect(en).toContain('checking that a teacher’s profile photo is a real photo showing a face')
    expect(en).toContain('Your profile photo is checked by Anthropic’s Claude AI (or Google’s Gemini, its backup) when you choose it')
    expect(en).toContain('it does not identify you or judge your looks, neither Anthropic nor Google uses it to train its AI, Anthropic deletes it within 30 days (up to 2 years if its automated checks flag the request as misuse) and Google keeps it only briefly — for up to 90 days if its automated checks flag the request as misuse — and we keep only the result, for up to 180 days')
    expect(en).toContain('Teacher profile photos: an AI model (Anthropic’s Claude, with Google Gemini as backup) checks that the photo you choose for a teacher profile is a real photo showing a face')
    expect(en).toContain('ask from the Help page for a member of our team to look at it — they can approve it')
    cleanup()
    expect(await policy(site, 'vi')).toContain('Ảnh hồ sơ giáo viên: một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) kiểm tra ảnh bạn chọn')
  })
  // "Improve with AI" under the teacher's About text (owner, 2026-10-21; deploy planned 2026-10-22) — what Google receives
  // and never receives, the suggestion staying in the form, the two records and the export, and that it decides nothing.
  it.each(['marketplace', 'services'] as const)('%s: the About-text rewrite — what Claude (Gemini as its backup) gets and never gets, the suggestion stays in the form, the records, and it decides nothing', async (site) => {
    const en = await policy(site)
    // the Google row: what is sent, what never is, on the CV reader's terms — and its purpose, between the pinned clauses
    expect(en).toContain('And, only when you tap “Improve with AI” under “About you” in the teacher profile form, to suggest a better About text: the About text as you wrote it, without any sentence where we find contact details, and your answers in that form (the subjects and languages you teach,')
    expect(en).toContain('the work you want and your headline) — never the name or phone number fields of the form (a name you write in the About text goes with it), your email address, photo, video, CV, expected salary, start date, cover lessons or any consent — on the same terms.')
    expect(en).toContain('checking that a teacher’s profile photo is a real photo showing a face, improving a teacher’s “About you” text when they ask, and suggesting an outcome to our team when it reviews a report or dispute (a member of our team decides); and answering for eno’s voice guide when OpenAI is unavailable or cannot answer in time.')
    // the teacher paragraph: when, to whom, never what, Google's terms; the form keeps it; the records and the export
    expect(en).toContain('If you tap “Improve with AI” under “About you”, Anthropic’s Claude AI (or Google’s Gemini, its backup) reads the About text as you wrote it — any sentence where we find contact details is left out —')
    expect(en).toContain('about your teaching, qualifications, nationality and languages,')
    expect(en).toContain('it never receives the name or phone number fields of the form (a name you write in the About text goes with it), your email address, photo, intro video, CV, expected salary, start date, cover lessons or any consent you give, and neither Anthropic nor Google uses what it receives to train its AI: Anthropic deletes it within 30 days (up to 2 years if its automated checks flag the request as misuse), and Google keeps it only briefly — for up to 90 days if its automated checks flag the request as misuse.')
    expect(en).toContain('The suggestion replaces the text in the form, where you can undo or change it, and like anything you type there it is published only when you publish your profile or save your changes;')
    expect(en).toContain('we keep two records of each request, neither holding any of the text: one made before anything is sent — when you asked, the version and a fingerprint of the words shown beside the button,')
    expect(en).toContain('— and one of its outcome — whether a suggestion came back (or why not), the AI model, how many attempts it took and how many words it had; both are included when you download your data.')
    // automated decisions: a suggestion, nothing decided
    expect(en).toContain('Improving a teacher’s “About you” text: when you ask, an AI model (Anthropic’s Claude, with Google Gemini as backup) reads your About text and some of your answers in the teacher profile form (see “Teacher profiles”) and suggests a better About text. It decides nothing about you: the suggestion only replaces the text in the form, you read it and can change or undo it, and nothing is published until you publish your profile or save your changes.')
    expect(en).not.toMatch(/Gemini[^.]*job match/i)
    cleanup()
    const vi = await policy(site, 'vi')
    expect(vi).toContain('Và, chỉ khi bạn bấm “Cải thiện bằng AI” dưới mục “Giới thiệu” trong biểu mẫu hồ sơ giáo viên, để gợi ý một phần giới thiệu tốt hơn:')
    expect(vi).toContain('kiểm tra ảnh hồ sơ giáo viên là ảnh thật có khuôn mặt, cải thiện phần “Giới thiệu” của giáo viên khi giáo viên yêu cầu, và gợi ý hướng xử lý')
    expect(vi).toContain('Nếu bạn bấm “Cải thiện bằng AI” dưới mục “Giới thiệu”, AI Claude của Anthropic (hoặc Gemini của Google, bên dự phòng) đọc phần giới thiệu đúng như bạn đã viết')
    expect(vi).toContain('về việc giảng dạy, bằng cấp, chứng chỉ, quốc tịch và ngôn ngữ,')
    expect(vi).toContain('với mỗi lần yêu cầu, chúng tôi lưu hai bản ghi, không bản ghi nào chứa văn bản: một bản ghi lập trước khi dữ liệu được gửi đi')
    expect(vi).toContain('cả hai bản ghi đều có trong dữ liệu bạn tải xuống.')
    expect(vi).toContain('Cải thiện phần “Giới thiệu” của giáo viên: khi bạn yêu cầu, một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini)')
  })
  // ⛔ THE CV IS OPTIONAL — TO PUBLISH AND TO KEEP (owner: "publish before video/CV" 2026-10-22, "Allow removal" 2026-10-25; live
  // with the 2026-10-25 deploy). The 23 October 2026 cutoff (profiles created from it could only replace their CV) ended
  // with it: every teacher may remove a CV, so nothing in the policy may still draw that line.
  it('the CV can be replaced or removed at any time — no cutoff any more, EN and VI', async () => {
    const en = await policy('marketplace')
    expect(en).toContain('you can replace or remove it at any time, and it is deleted when you delete your profile.')
    expect(en).not.toContain('(a profile created before 23 October 2026 can also remove it)')
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('bạn có thể thay hoặc gỡ CV bất cứ lúc nào, và CV bị xóa khi bạn xóa hồ sơ.')
    expect(vi).not.toContain('(hồ sơ tạo trước ngày 23 tháng 10 năm 2026 cũng có thể gỡ CV)')
  })

  // ⛔ THE DAY THE JOB-MATCH SWITCHES TURNED ON BY DEFAULT IS A FACT NOW: 25 October 2026 (deploy 2f31c854b, ~14:35 ICT).
  // Until it ran, this test derived the day from PRIVACY_TEXT_PUBLISHED (gate review, opus 2026-10-22); the next re-date of
  // the policy (the in-app Google carry, deployed the same 25 October) pinned it here as a literal, as the CV dates were — never moved again.
  it('the day the job-match switches turned on by default is pinned: 25 October 2026, EN and VI', async () => {
    const [y, m, d] = [2026, 10, 25]
    const month = 'October'
    const why = 'The job-match switches went on by default with the 25 October 2026 deploy: that day is a fact, never re-dated.'
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      cleanup()
      const vi = await policy(site, 'vi')
      cleanup()
      for (const s of [
        `are on by default in the form of a new teacher profile since ${d} ${month} ${y}:`,
        `both are on by default since ${d} ${month} ${y},`,
        `which are on by default in its form since ${d} ${month} ${y} —`,
      ]) expect(en, why).toContain(s)
      for (const s of [
        `Nếu bạn đang tìm việc, từ ngày ${d} tháng ${m} năm ${y}, “Gửi email`,
        `từ ngày ${d} tháng ${m} năm ${y}, cả hai được bật sẵn`,
        `được bật sẵn trong biểu mẫu từ ngày ${d} tháng ${m} năm ${y} —`,
      ]) expect(vi, why).toContain(s)
    }
  })

  // Google inside an app's built-in browser (2026-10-25): the page moves to the phone's own browser, and the teacher form's
  // step-1 answers wait on the server under a 30-minute link (src/lib/auth/carry.ts) — said where account data is listed.
  it.each(['marketplace', 'services'] as const)('%s: Google inside an app\'s browser — the page moves, the teacher\'s answers wait under a 30-minute link, within an hour', async (site) => {
    const en = await policy(site)
    expect(en).toContain('If you choose Google inside an app’s built-in browser (such as Facebook’s or Zalo’s), where Google does not let you sign in, the page opens in your phone’s own browser instead; on the teacher profile form, the answers you have given so far (where you live, the kinds of work you want, and whether — and where — you would move) go with it — we keep them on our server only until that browser picks them up through a link in the page’s address that works for 30 minutes, and delete them then, or otherwise within an hour.')
    cleanup()
    const vi = await policy(site, 'vi')
    expect(vi).toContain('Nếu bạn chọn Google trong trình duyệt tích hợp của một ứng dụng (như của Facebook hay Zalo), nơi Google không cho đăng nhập, trang sẽ được mở bằng trình duyệt của điện thoại; trên biểu mẫu hồ sơ giáo viên, các câu trả lời bạn đã đưa ra (nơi bạn sống, loại công việc bạn muốn, bạn có sẵn sàng chuyển đi không và đi đâu) đi cùng — chúng tôi chỉ giữ chúng trên máy chủ cho đến khi trình duyệt đó nhận qua một liên kết trong địa chỉ trang, có hiệu lực 30 phút, rồi xóa ngay, hoặc nếu không thì trong vòng một giờ.')
  })

  it('the switches it names are the form\'s own — the labels finish-step.tsx shows, EN and VI', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const form = readFileSync(join(__dirname, '..', '..', '..', 'components', 'teachers', 'steps', 'finish-step.tsx'), 'utf8')
    const labels = [['Email me jobs that match my profile', 'Gửi email cho tôi các việc làm phù hợp với hồ sơ'], ['Our staff may call me', 'Nhân viên của chúng tôi có thể gọi cho tôi']]
    const en = await policy('marketplace')
    cleanup()
    const vi = await policy('marketplace', 'vi')
    for (const [e, v] of labels) {
      // (built in two pieces: a literal tr('…', '…') here would be harvested into ui-strings.ts by gen-ui-strings)
      expect(form).toContain('tr' + `('${e}', '${v}')`)
      expect(en).toContain(`“${e}”`)
      expect(vi).toContain(`“${v}”`)
    }
  })

  // The CV REQUIRED for a new teacher profile (owner, 2026-10-21; deploy planned 2026-10-22): private as before, uploaded at
  // Publish (a failed Publish's upload deleted), replaced at any time, deleted with the profile — and nothing promises a
  // removal the form no longer offers. The 10 MB the policy prints is the private bucket's own limit.
  it.each(['marketplace', 'services'] as const)('%s: a teacher profile can include a CV — optional at Publish since 2026-10-25, private, replaced or removed at any time, deleted with the profile', async (site) => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const ddl = readFileSync(join(__dirname, '..', '..', '..', '..', 'scripts', 'teachers-ddl.mjs'), 'utf8')
    expect(ddl).toContain(`values ('teacher-cvs', 'teacher-cvs', false, ${10 * 1024 * 1024}, array['application/pdf'])`)
    const en = await policy(site)
    expect(en).toContain('A teacher profile can include a CV — a PDF of up to 10 MB, kept private as described above; leave out what schools don’t need, such as health details, ID numbers or your referees’ phone numbers: you can upload it when you publish your profile or add it later (an upload your profile does not end up using is deleted automatically), you can replace or remove it at any time, and it is deleted when you delete your profile.')
    // Publish before video/CV (owner, 2026-10-22; live with the 2026-10-25 deploy): nothing says a new profile NEEDS one.
    expect(en).not.toContain('A new teacher profile needs a CV')
    expect(en).toContain('Your phone number, email address and CV are never published: the account you are talking to receives them only if you tap “Share my phone, email & CV” in your conversation with it — the one exception is a Zalo number you choose to show schools for urgent cover (below).')
    expect(en).toContain('both stay private as described above, and you can change the number or replace the CV on the last step.')
    for (const s of ['which you can remove)', 'remove the CV on the last step']) expect(en, s).not.toContain(s)
    cleanup()
    const vi = await policy(site, 'vi')
    expect(vi).toContain('Hồ sơ giáo viên có thể kèm CV — tệp PDF tối đa 10 MB, được giữ riêng tư như mô tả ở trên; hãy bỏ những gì trường không cần, như thông tin sức khỏe, số giấy tờ hay số điện thoại của người giới thiệu: bạn có thể tải CV lên khi đăng hồ sơ hoặc thêm sau')
    expect(vi).toContain('bạn có thể thay hoặc gỡ CV bất cứ lúc nào, và CV bị xóa khi bạn xóa hồ sơ.')
    expect(vi).not.toContain('Hồ sơ giáo viên mới cần có CV')
    expect(vi).toContain('bạn có thể thay hoặc gỡ tệp bất cứ lúc nào, và tệp bị xóa cùng hồ sơ)')
    expect(vi).toContain('và bạn có thể đổi số hoặc thay CV khác ở bước cuối.')
    for (const s of ['và bạn có thể xóa)', 'xóa CV ở bước cuối']) expect(vi, s).not.toContain(s)
  })

  it('the sign-up reminder lists Apple among the methods it remembers choosing', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('when you last chose Google, Apple, Facebook or email in it')
    expect(text).toContain('For any sign-in window: when you choose Google, Apple, Facebook or email in it')
  })

  it('the teacher-profile paragraph rides the same dated update', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('Teacher profiles: if you create a teacher profile, we publish what you enter')
    expect(text).toContain('a link that expires after 10 minutes')
  })

  it('⛔ D12: "Last updated" prints this text’s own date, or a later Terms amendment’s, never an earlier one', async () => {
    const { LEGAL_AMENDMENT, dateEn, dateVi } = await import('@/lib/compliance/legal-amendment')
    const { PRIVACY_TEXT_PUBLISHED: own } = await import('@/lib/compliance/privacy-updated')
    expect(own).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    // The Apple rows and the teacher paragraph changed this text after the Terms' version 3 dated it.
    expect(own >= LEGAL_AMENDMENT.published).toBe(true)
    const day = own > LEGAL_AMENDMENT.published ? own : LEGAL_AMENDMENT.published
    expect(await policy('marketplace')).toContain(`Last updated: ${dateEn(day)}`)
    cleanup()
    expect(await policy('marketplace', 'vi')).toContain(`Cập nhật lần cuối: ${dateVi(day)}`)
  })
})

/**
 * ⛔ TEACHER JOB MATCHING (owner, 2026-10-08 — Claude Haiku 5.5, Anthropic; plan review E4). The pipeline's privacy gate
 * reads https://eno.vn/privacy for the exact label 'Anthropic (Claude)' before it judges anything, so the label, what is
 * sent (and never sent), the transfer abroad, the automated paragraph and the page's own dated record are pinned here.
 */
describe('/privacy — teacher job matching (Anthropic)', () => {
  it('⛔ names Anthropic (Claude) as a recipient on BOTH editions, outside Vietnam, with what it gets and never gets', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const text = await policy(site)
      expect(text, site).toContain('Anthropic (Claude)')
      // ⚖️ ON BY DEFAULT in a new profile's form since 2026-10-22 (owner — accepted risk): "with job matches on", the default named
      expect(text, site).toContain('Only for teachers with job matches on (by email, or through a call from our staff — in the form of a new teacher profile both are on by default, and a teacher can switch either off at any time):')
      expect(text, site).not.toContain('Only for teachers who ask for job matches')
      expect(text, site).toContain('with the teacher’s own name taken out wherever we can detect it')
      expect(text, site).toContain('Never the name, photo, video, phone number, email address or CV fields of the profile.')
      expect(text, site).toContain('Comparing teacher profiles with teaching jobs, to suggest jobs to the teacher and, while the teacher’s “Our staff may call me” is on, to our staff.')
      cleanup()
    }
  })

  it('⛔ lists Anthropic among the transfers outside Vietnam, in both languages', async () => {
    expect(await policy('marketplace')).toContain('Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend')
    cleanup()
    expect(await policy('marketplace', 'vi')).toContain('Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend')
  })

  it('describes the matching as automated processing — the bar, the email limits, who sees the score, how to stop it', async () => {
    const { MATCH_MIN_SCORE } = await import('@/lib/teachers/match-io')
    const { MATCH_EMAIL_RULES } = await import('@/lib/teachers/match-emails')
    // The numbers the policy prints are the code's own.
    expect(MATCH_MIN_SCORE).toBe(70)
    expect(MATCH_EMAIL_RULES.perEmail).toBe(5)
    expect(MATCH_EMAIL_RULES.cooldownMs).toBe(3 * 86_400_000)
    const en = await policy('marketplace')
    expect(en).toContain('Teacher job matching: while a teacher has job matches on (in the form of a new teacher profile they are on by default), an AI model (Anthropic’s Claude) compares their profile with new teaching jobs')
    expect(en).toContain('while the teacher’s “Email me jobs that match my profile” is on, it is emailed to them (at most five jobs per email, at most one email every three days), and, while their “Our staff may call me” is on, listed for our staff, who may call the teacher about it.')
    expect(en).toContain('Switching both choices off in the teacher profile stops it; the unsubscribe link in an email stops the emails.')
    expect(en).toContain('A job that scores 70 or more becomes a suggestion')
    expect(en).toContain('at most five jobs per email, at most one email every three days')
    expect(en).toContain('schools never see the score')
    expect(en).toContain('the unsubscribe link in an email stops the emails')
    // The purpose says what counts as the consent once the switches start ON — never "consent only", a word for an act a
    // teacher who left the default on did not make.
    expect(en).toContain('With a teacher’s consent, given in the teacher profile with two switches — in the form of a new profile both are on by default since 25 October 2026, so leaving one on and publishing counts as that consent; a teacher can switch either off before publishing or at any time after: to compare the profile with teaching jobs and suggest the ones that fit, by email or through a call from our staff to the teacher’s phone number (see “Teacher profiles” and “Automated decisions”).')
    for (const s of ['With a teacher’s consent only, given in the teacher profile', 'if a teacher asks for job matches', 'if the teacher allowed our staff to call']) expect(en, s).not.toContain(s)
    expect(en).not.toMatch(/Gemini[^.]*job match/i)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('So khớp việc làm cho giáo viên: khi giáo viên đang bật gợi ý việc làm (trong biểu mẫu của hồ sơ giáo viên mới, mục này được bật sẵn), một mô hình AI (Claude của Anthropic)')
    expect(vi).toContain('khi mục “Gửi email cho tôi các việc làm phù hợp với hồ sơ” của giáo viên đang bật, gợi ý được gửi qua email cho giáo viên (tối đa năm việc làm mỗi email, tối đa một email mỗi ba ngày), và khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” đang bật, được đưa vào danh sách để nhân viên có thể gọi cho giáo viên về việc làm đó.')
    expect(vi).toContain('Chỉ với giáo viên đang bật gợi ý việc làm (qua email, hoặc qua cuộc gọi từ nhân viên của chúng tôi — trong biểu mẫu của hồ sơ giáo viên mới, cả hai mục đều được bật sẵn, và giáo viên có thể tắt từng mục bất cứ lúc nào):')
    expect(vi).toContain('để gợi ý việc làm cho giáo viên và, khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” của giáo viên đang bật, cho nhân viên của chúng tôi.')
    expect(vi).toContain('Với sự đồng ý của giáo viên, được đưa ra trong hồ sơ giáo viên bằng hai công tắc — từ ngày 25 tháng 10 năm 2026, cả hai được bật sẵn trong biểu mẫu của hồ sơ mới, nên việc để nguyên một công tắc ở trạng thái bật và đăng hồ sơ được coi là sự đồng ý đó; giáo viên có thể tắt từng công tắc trước khi đăng hoặc bất cứ lúc nào sau đó:')
    for (const s of ['Chỉ khi giáo viên đồng ý trong hồ sơ giáo viên', 'nếu giáo viên yêu cầu gợi ý việc làm', 'Chỉ với giáo viên yêu cầu gợi ý việc làm', 'nếu giáo viên cho phép nhân viên của chúng tôi gọi điện']) expect(vi, s).not.toContain(s)
  })
})

/**
 * ⛔ THE TEACHER PHONE REQUIRED AND THE JOB-MATCH SWITCHES ON BY DEFAULT (owner, 2026-10-22: "also phone number is mandatory
 * and all toggles should be on by default go" — phone "Everyone, on next save", toggles "On by default everywhere"; an
 * accepted risk, docs/compliance/pdpl-dossier-draft.md [OWNER DECISION 2026-10-22]). What the policy says is what the code
 * does: the phone on every save (profile.ts validateTeacherInput, isTeacherPhone), never refused for a save that only
 * hides or switches off (phoneWaived), never published, used by staff only while "Our staff may call me" is on; the
 * switches on in a NEW profile's FORM (teacher-form.tsx optInChoice — the answers of EMPTY_TEACHER, a draft or a link never
 * hold a switch ON; the form shows the default beside them, and a draft keeps only the switches turned off), an
 * existing profile's own choice kept, and the general "off until you turn it on" carving them out by name.
 */
describe('/privacy — the teacher phone and the job-match defaults (2026-10-22)', () => {
  it('⛔ the rules it describes are the code’s own', async () => {
    const { EMPTY_TEACHER, validateTeacherInput, phoneWaived, isTeacherPhone, normalizeForSave } = await import('@/lib/teachers/profile')
    // "Every teacher profile needs a phone number" — the finish step refuses a save without one, and junk
    expect(validateTeacherInput({ ...EMPTY_TEACHER }, ['finish']).phone).toBe('required')
    expect(validateTeacherInput({ ...EMPTY_TEACHER, phone: '()()()()' }, ['finish']).phone).toBe('invalid')
    expect(isTeacherPhone('+84 90 123 4567')).toBe(true)
    // "the default … in the form of a new teacher profile" — never in the empty profile a draft or a link starts from
    expect(EMPTY_TEACHER.matchEmailOptIn).toBe(false)
    expect(EMPTY_TEACHER.staffContactOptIn).toBe(false)
    // "a save that only hides your profile or switches something off is never refused for it" — and a new profile, or one
    // that changes nothing, still needs it
    const none = { phone: false, matchEmailOptIn: true, staffContactOptIn: true, coverOpen: false, publicVideo: false }
    const next = { phone: '', matchEmailOptIn: true, staffContactOptIn: true, coverOpen: false, videoUrl: null }
    expect(phoneWaived(null, next, true)).toBe(false)
    expect(phoneWaived(none, next, false)).toBe(false)
    // a save that hides has no job type, and with none both job-match switches are saved off (normalizeForSave) — so a
    // hide always switches off whatever it had on, and is waived whatever the profile had
    expect(normalizeForSave({ ...EMPTY_TEACHER, jobTypes: [], matchEmailOptIn: true, staffContactOptIn: true })).toMatchObject({ matchEmailOptIn: false, staffContactOptIn: false })
    const hidden = { ...next, matchEmailOptIn: false, staffContactOptIn: false }
    expect(phoneWaived(none, hidden, true)).toBe(true)
    expect(phoneWaived({ ...none, matchEmailOptIn: false, staffContactOptIn: false }, hidden, true)).toBe(true)
    expect(phoneWaived(none, { ...next, staffContactOptIn: false }, false)).toBe(true)
    expect(phoneWaived({ ...none, phone: true }, { ...next, staffContactOptIn: false }, false)).toBe(false)
  })

  const EN = [
    'Your phone number, email address and CV are never published: the account you are talking to receives them only if you tap “Share my phone, email & CV” in your conversation with it — the one exception is a Zalo number you choose to show schools for urgent cover (below).',
    'Every teacher profile needs a phone number: you give it when you publish a new profile, and a profile saved without one adds it the next time it is saved — a save that only hides your profile or switches something off is never refused for it.',
    'Our staff call it only while “Our staff may call me” is on — about jobs that match your profile, and to offer to introduce you to the schools behind them; we never give your number to a school: only your Share tap does, or a Zalo number you switched on for urgent cover.',
    'If you are looking for work, “Email me jobs that match my profile” and “Our staff may call me” are on by default in the form of a new teacher profile since 25 October 2026: switch either off before you publish, or at any time later in “Teacher profile” in your account, and the unsubscribe link in any job-match email switches the emails off; an existing profile keeps the choices it saved.',
    'We record when each was switched on, with the version of the notice shown beside them, and when it was switched off; if a new profile is published with a switch still at its default, we also record which one was left on, and that record is included when you download your data.',
    // ⛔ a suggestion is emailed only while the email switch is on (gate review, codex 2026-10-22: it read as always)
    'A job that scores 70 or more becomes a suggestion: while the teacher’s “Email me jobs that match my profile” is on, it is emailed to them',
    // ⛔ the general promise names the new carve-out — the sentence a reader holds us to
    // (Since 2026-11-30 a third carve-out follows it — Google's ads, shown to every website visitor — so no full stop here.)
    'and you can hide it at any time (see above); and except the two job-match switches of a new teacher profile, which are on by default in its form since 25 October 2026 — you can switch either off before you publish and at any time after (see “Teacher profiles”); and except Google’s ads on the website',
  ]
  const VI = [
    'Mọi hồ sơ giáo viên đều cần có số điện thoại: bạn nhập số khi đăng hồ sơ mới, và hồ sơ đã lưu mà chưa có số sẽ cần thêm số vào lần lưu tiếp theo — lần lưu chỉ để ẩn hồ sơ hoặc tắt một mục thì không bao giờ bị từ chối vì thiếu số.',
    'Nhân viên của chúng tôi chỉ gọi số này khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” đang bật — về các việc làm phù hợp với hồ sơ, và để đề nghị giới thiệu bạn với các trường đăng các việc làm đó; chúng tôi không bao giờ đưa số của bạn cho trường: chỉ khi bạn bấm Chia sẻ, hoặc số Zalo bạn đã bật cho dạy thay khẩn.',
    'Nếu bạn đang tìm việc, từ ngày 25 tháng 10 năm 2026, “Gửi email cho tôi các việc làm phù hợp với hồ sơ” và “Nhân viên của chúng tôi có thể gọi cho tôi” được bật sẵn trong biểu mẫu của hồ sơ giáo viên mới:',
    'hồ sơ đã có giữ nguyên lựa chọn đã lưu.',
    'khi mục “Gửi email cho tôi các việc làm phù hợp với hồ sơ” của giáo viên đang bật, gợi ý được gửi qua email cho giáo viên',
    'nếu hồ sơ mới được đăng khi một mục vẫn để nguyên mặc định, chúng tôi còn ghi lại mục nào được để bật, và bản ghi này có trong dữ liệu bạn tải xuống.',
    'và bạn có thể ẩn nhãn bất cứ lúc nào (xem ở trên); và trừ hai công tắc gợi ý việc làm của hồ sơ giáo viên mới, được bật sẵn trong biểu mẫu từ ngày 25 tháng 10 năm 2026 — bạn có thể tắt từng công tắc trước khi đăng hồ sơ và bất cứ lúc nào sau đó (xem mục “Hồ sơ giáo viên”); và trừ quảng cáo của Google trên website',
  ]

  it('⛔ both editions, both languages: the phone on every save, what staff use it for, the default, switching off, the records', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      for (const s of EN) expect(en, `${site}: ${s}`).toContain(s)
      // the old phone rule ("optional unless staff may call") must not survive anywhere
      expect(en).not.toMatch(/phone[^.]*optional/i)
      cleanup()
      const vi = await policy(site, 'vi')
      for (const s of VI) expect(vi, `${site}: ${s}`).toContain(s)
      expect(vi).not.toMatch(/số điện thoại[^.]*không bắt buộc/)
      cleanup()
    }
  })
})

/**
 * ⛔ ZALO FOR URGENT COVER (owner, 2026-10-28 — src/lib/teachers/zalo.ts): the ONE exception to "only your Share tap" —
 * stated where the promise is made, with the code's own numbers (zalo-rules.ts), the record, the bell and the deletion.
 */
describe('/privacy — Zalo for urgent cover', () => {
  it('⛔ both editions, both languages: the exception, who sees it, the caps, the record, the deletion', async () => {
    const { ZALO_REVEAL_LIMITS, ZALO_REVEAL_POOL, ZALO_REVEAL_PER_TEACHER_UNVERIFIED } = await import('@/lib/teachers/zalo-rules')
    expect([ZALO_REVEAL_LIMITS.school, ZALO_REVEAL_POOL, ZALO_REVEAL_PER_TEACHER_UNVERIFIED, ZALO_REVEAL_LIMITS.verified]).toEqual([1, 2, 3, 20])
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      for (const s of [
        'the one exception is a Zalo number you choose to show schools for urgent cover (below).',
        'Zalo for urgent cover (since 28 October 2026): while cover lessons are on, you may switch on “Let schools see my Zalo for urgent cover” and give a Vietnamese mobile number with Zalo — usually your phone number.',
        'an account whose business is not verified can see one new teacher’s number a day (all such accounts on one internet connection, two a day; one teacher’s number, by at most three such accounts a day), a verified business up to 20 a day.',
        'An account registered as a school or business on eno — anyone can register one; only some have their business verified — can then ask to see it on your profile',
        'We record which account saw it and when',
        'and tell you in the app each time. Switch it off, or switch cover lessons off, and the number is deleted from eno; an account that already saw it keeps what it saw.',
        'If you delete your teacher profile, its record of the accounts that saw your number is no longer kept with you and is deleted no later than the next day',
        'with the account’s business name, even after that account is deleted, so a teacher still knows who has their number. The one-way code of an internet connection used for the shared daily limit is erased the day after.',
      ]) expect(en, `${site}: ${s}`).toContain(s)
      cleanup()
      const vi = await policy(site, 'vi')
      for (const s of [
        'ngoại lệ duy nhất là số Zalo bạn chọn hiển thị cho các trường để dạy thay khẩn (bên dưới).',
        'Zalo cho dạy thay khẩn (từ ngày 28 tháng 10 năm 2026)',
        'tài khoản chưa xác minh doanh nghiệp xem được số của một giáo viên mới mỗi ngày (tất cả các tài khoản như vậy trên một kết nối internet: hai số mỗi ngày; số của một giáo viên: tối đa ba tài khoản như vậy mỗi ngày), doanh nghiệp đã xác minh xem được tối đa 20 số mỗi ngày.',
        'Khi bạn tắt mục này, hoặc tắt dạy thay, số sẽ bị xóa khỏi eno; tài khoản đã xem vẫn giữ những gì họ đã xem.',
      ]) expect(vi, `${site}: ${s}`).toContain(s)
      cleanup()
    }
  })
})

/**
 * ⛔ THE LISTING PHOTO CHECK (owner, 2026-11-15 — src/lib/listing-photo-check.ts): at Publish (signed in, or a photo checked
 * before — a guest's upload reads the cache only; a refusal needs two reads that agree; on jobs contact details only), and
 * on published listings (the hold until a real photo, removed photos kept for STRIPPED_KEEP_MS, the seller told each time).
 */
describe('/privacy — the listing photo check', () => {
  it('both editions, both languages — and the 180 days are the code’s', async () => {
    const { STRIPPED_KEEP_MS } = await import('@/lib/listing-photo-pass')
    expect(STRIPPED_KEEP_MS).toBe(180 * 24 * 3600_000)
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      for (const s of [
        'An AI model (Anthropic’s Claude, with Google Gemini as backup) also looks at each photo you add — when you are signed in, or when the same photo was checked before — for a flyer or other advertisement, or a phone number or other contact details on it (on a job listing, only contact details count); a photo is refused only when two separate checks agree, and it is marked so you can replace it.',
        'a listing whose photos are all flyers or show contact details may be hidden until its seller adds a real photo — it then goes live again by itself — and in any other listing such photos may be removed.',
        // Plain about where a removed photo is: off the site, kept, then deleted — never "removed and kept" alone.
        `A removed photo is no longer shown on ${site === 'services' ? 'eno.forum' : 'eno.vn'}; it is kept for up to 180 days so that our team can restore it if the check was wrong, then deleted.`,
        'The seller is notified each time and can ask from the Help page for a member of our team to look again.',
      ]) expect(en, `${site}: ${s}`).toContain(s)
      cleanup()
      const vi = await policy(site, 'vi')
      for (const s of [
        'ảnh chỉ bị từ chối khi hai lần kiểm tra riêng biệt cùng kết luận, và được đánh dấu để bạn thay ảnh khác.',
        'có thể bị ẩn cho đến khi người bán thêm một ảnh chụp thật — sau đó tin tự hiển thị lại',
        `Ảnh đã bị gỡ không còn được hiển thị trên ${site === 'services' ? 'eno.forum' : 'eno.vn'}; ảnh được lưu tối đa 180 ngày`,
        'nếu việc kiểm tra bị nhầm, sau đó bị xóa.',
      ]) expect(vi, `${site}: ${s}`).toContain(s)
      cleanup()
    }
  })
})

/**
 * THE ONE-TIME ZALO INVITE (owner, 2026-10-29 — src/lib/teachers/zalo-invite.ts): told once, where, that it counts toward
 * "two until you reply", never while paused, and the time kept and downloadable — at the end of "Job messages for teachers".
 */
describe('/privacy — the one-time Zalo invite', () => {
  it('both editions, both languages', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      expect(await policy(site), site).toContain('And once, if your cover lessons are on and you have never given a Zalo number for urgent cover, we tell you about it: in that chat when job messages are on and no message from us there is waiting for your reply — it then counts toward the five messages until you reply — otherwise in the app only, and never while job messages are paused; we keep when we told you, and it is included when you download your data.')
      cleanup()
      expect(await policy(site, 'vi'), site).toContain('Và một lần, nếu bạn đang bật dạy thay và chưa từng đưa số Zalo cho dạy thay khẩn, chúng tôi sẽ thông báo cho bạn về mục này: trong cuộc trò chuyện đó khi tin nhắn việc làm đang bật và không có tin nhắn nào của chúng tôi ở đó đang chờ bạn trả lời — khi đó tin nhắn này được tính vào năm tin nhắn cho đến khi bạn trả lời — nếu không thì chỉ trong ứng dụng, và không bao giờ khi tin nhắn việc làm đang tạm dừng; chúng tôi lưu thời điểm đã thông báo cho bạn, và thông tin này được đưa vào khi bạn tải xuống dữ liệu của mình.')
      cleanup()
    }
  })
})

/**
 * ⛔ TEACHER JOB MESSAGES (owner, 2026-10-20 — src/lib/teachers/job-dms). The jobs desk's chat messages are their OWN
 * consent (the "Job messages" page — consent.ts), matched on eno's own server (gates.ts reads the profile; the on-box AI
 * model reads only the posts), so NO recipient row and no transfer abroad: the Anthropic row above stays the email/staff
 * matching's alone. The numbers the policy prints are the code's own (JOB_DM_RULES), and the switch it quotes is the one
 * the page shows (job-messages-panel.tsx).
 */
describe('/privacy — teacher job messages (the jobs desk)', () => {
  const EN = [
    'Job messages for teachers: job messages are on for every teacher profile on eno.vn — since 21 October 2026, and for a new profile once it is live — until you switch off “Message me matching jobs and cover lessons in eno chat” (on the “Job messages” page of your teacher profile) or reply STOP. While they are on, our jobs desk — shown in chat as “Alex · eno.vn” — may send you automatic messages in eno.vn chat',
    'We find them in Facebook teaching-job groups, in LinkedIn job-alert emails, in job posts our team forwards to us and among eno.vn’s own job listings.',
    'The posts we collect are kept privately on our server in Vietnam: they are never published — except that a job advertised in a LinkedIn job-alert email for a role open to foreign teachers may also be listed in eno.vn’s Jobs section, like the jobs we link from job boards: its title, the employer, the city and a link to the advert, with the day of the alert; when the job closes the listing is hidden and kept on file, and its title, employer and city stay in our job-ad history for up to 24 months. Otherwise they are used only to find jobs and cover lessons for teachers with job messages on, and their content is deleted 30 days after we receive them — only a post’s identifier at its source is kept, for up to 6 months, so the same post is never sent twice.',
    'if a reply may be asking us to stop, we pause the messages and ask you — tap “Keep sending jobs” to get them again, and if you don’t, they switch off after 14 days.',
    'To choose the jobs for you we use where you live (in Vietnam or abroad), the places you can teach, the work you want, your subjects, age groups, English level, degree, certificate types, years of experience and expected salary — and, while cover lessons are on, your cover areas, free periods and hourly rate.',
    'This runs on our own server in Vietnam: no AI company outside Vietnam receives your profile for it.',
    'You get at most one jobs message and one cover-lesson message a day, each with at most five jobs, and at most five messages until you reply',
    'We keep the time job messages were switched on for you — by us, or by you with the version of the notice shown beside the switch — and the time they were switched off; reply STOP in that chat, or switch them off on the same page, at any time: the first message says how.',
    'We also tell each teacher once, in the app only, that job messages are on and where to switch them off.',
    'For every teacher profile, as part of the teacher service, until the teacher switches it off on the “Job messages” page or replies STOP: to send them automatic messages in eno.vn chat about jobs and cover lessons that fit their profile',
    'Job messages for teachers: for every teacher with job messages on — they are on until the teacher switches them off — our own server in Vietnam reads job and cover-lesson posts and picks the ones that fit the teacher’s profile.',
    'an AI model (TypeSafe AI’s Jev) also checks its words, with digits, links and email addresses taken out automatically (a name written in the post may remain)',
    'The model never receives the teacher’s profile.',
    'a post that asks for a particular gender, age, race or nationality, or charges candidates a fee, is never sent — nor is one that names a nationality, gender or age in a way the rules cannot tell apart from such a request.',
    'no score is shown to anyone, and no application is made on anyone’s behalf. Replying STOP in the chat, or switching it off on the “Job messages” page, stops it.',
  ]
  const VI = [
    'Tin nhắn việc làm cho giáo viên: tin nhắn việc làm được bật cho mọi hồ sơ giáo viên trên eno.vn — từ ngày 21 tháng 10 năm 2026, và với hồ sơ mới thì từ khi hồ sơ được hiển thị — cho đến khi bạn tắt “Nhắn cho tôi các việc làm và buổi dạy thay phù hợp qua tin nhắn eno” (tại trang “Tin nhắn việc làm” trong hồ sơ giáo viên) hoặc trả lời STOP.',
    'hiển thị trong tin nhắn là “Alex · eno.vn”',
    // The one exception (owner, 2026-11-11: "Amend privacy page"): LinkedIn-alert jobs listed like job-board jobs.
    'không bao giờ được công khai — trừ một việc làm được đăng trong email thông báo việc làm của LinkedIn, dành cho giáo viên nước ngoài, có thể được đăng thêm trong mục Việc làm của eno.vn như các việc làm chúng tôi dẫn link từ các trang tuyển dụng: tiêu đề, nhà tuyển dụng, thành phố và đường link tới tin gốc, kèm ngày của thông báo; khi việc làm kết thúc, tin được ẩn và lưu lại, còn tiêu đề, nhà tuyển dụng và thành phố được giữ trong lịch sử tin tuyển dụng của chúng tôi tối đa 24 tháng.',
    'và nội dung được xóa sau 30 ngày kể từ khi chúng tôi nhận được — chỉ giữ mã định danh của tin tại nguồn, tối đa 6 tháng, để không gửi trùng một tin.',
    'không có công ty AI nào ngoài Việt Nam nhận hồ sơ của bạn cho việc này.',
    'Bạn nhận tối đa một tin nhắn việc làm và một tin nhắn dạy thay mỗi ngày, mỗi tin tối đa năm việc, và tối đa năm tin nhắn cho đến khi bạn trả lời',
    'bạn có thể trả lời STOP trong cuộc trò chuyện đó, hoặc tắt tại cùng trang đó, bất cứ lúc nào: tin nhắn đầu tiên sẽ hướng dẫn cách tắt.',
    'Với mọi hồ sơ giáo viên, như một phần của dịch vụ dành cho giáo viên, cho đến khi giáo viên tắt tại trang “Tin nhắn việc làm” hoặc trả lời STOP: để gửi cho giáo viên tin nhắn tự động',
    'một mô hình AI (Jev của TypeSafe AI) cũng kiểm tra nội dung tin, sau khi hệ thống tự động bỏ các chữ số, đường link và địa chỉ email (tên người được viết trong tin có thể vẫn còn)',
    'Mô hình không bao giờ nhận được hồ sơ của giáo viên.',
    'tin nào yêu cầu một giới tính, độ tuổi, chủng tộc hay quốc tịch cụ thể, hoặc thu phí ứng viên, sẽ không bao giờ được gửi — cũng như tin nêu quốc tịch, giới tính hay độ tuổi',
    'nếu một tin trả lời có thể là yêu cầu dừng, chúng tôi tạm dừng tin nhắn và hỏi bạn — chạm “Gửi tiếp việc làm” để nhận lại, nếu không, mục này sẽ tự tắt sau 14 ngày.',
  ]

  it('⛔ the numbers it prints are the code’s own', async () => {
    const { JOB_DM_RULES } = await import('@/lib/teachers/job-dms/constants')
    expect(JOB_DM_RULES.retentionDays).toBe(30) // "their content is deleted 30 days after we receive them"
    expect(JOB_DM_RULES.shellDays).toBe(180) // "only a post’s identifier … for up to 6 months"
    expect(JOB_DM_RULES.pauseToWithdrawDays).toBe(14) // "they switch off after 14 days"
    expect(JOB_DM_RULES.perDayPerKind).toBe(1) // "one jobs message and one cover-lesson message a day"
    expect(JOB_DM_RULES.jobsPerDm).toBe(5) // "each with at most five jobs"
    expect(JOB_DM_RULES.unansweredMax).toBe(5) // "at most five messages until you reply" (owner, 2026-12-02)
  })

  it('⛔ both editions, both languages: the switch, the sources, the 30-day posts, what is used, on our own server, the caps, STOP', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const en = await policy(site)
      for (const s of EN) expect(en, `${site}: ${s}`).toContain(s)
      // ON by default since 2026-10-21 (owner): the opt-in wording is gone
      expect(en).not.toContain('; it stays off until you switch it on.')
      expect(en).not.toContain('With a teacher’s consent only, given on the “Job messages” page')
      cleanup()
      const vi = await policy(site, 'vi')
      for (const s of VI) expect(vi, `${site}: ${s}`).toContain(s)
      cleanup()
    }
  })

  it('⛔ names no AI company for it — neither paragraph speaks of Anthropic, Claude, Google or Gemini', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const page = readFileSync(join(__dirname, 'page.tsx'), 'utf8')
    const paras = [...page.matchAll(/(?:en|vi): '((?:Job messages for teachers|Tin nhắn việc làm cho giáo viên):[^']*)'/g)].map((m) => m[1])
    expect(paras).toHaveLength(4) // what we collect + automated decisions, in each language
    for (const p of paras) expect(p).not.toMatch(/Anthropic|Claude|Google|Gemini/)
  })

  it('the switch it quotes is the switch the page shows — the label, word for word, in both languages', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const panel = readFileSync(join(__dirname, '..', '..', '..', 'components', 'teachers', 'job-messages-panel.tsx'), 'utf8')
    // ⚠️ No literal `tr` + `('` here: scripts/gen-ui-strings.mjs walks test files too.
    expect(panel).toContain(`'Message me matching jobs and cover lessons in eno chat', 'Nhắn cho tôi các việc làm và buổi dạy thay phù hợp qua tin nhắn eno'`)
    expect(panel).toContain(`'Job messages', 'Tin nhắn việc làm'`)
  })
})

describe('/privacy — round-2 corrections hold', () => {
  it('⛔ the essential-storage paragraph points at the full table instead of implying nothing else is kept', async () => {
    const text = await policy('marketplace')
    expect(text).not.toContain('Two more things stay on your device only')
    expect(text).toContain('It is not all this site keeps on your device: the table at the end of this section lists every item')
  })

  it('⛔ location names the real control, and geocoding covers the area filter too', async () => {
    // area-filter.tsx:421/:462 (label) · :206 reverse-geocodes the searched-near point
    const text = await policy('marketplace')
    expect(text).not.toContain('Search near you')
    expect(text).toContain('the “Use my current location” button')
    expect(text).toContain('or to show the area you searched near')
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('nút “Dùng vị trí hiện tại”')
    expect(vi).not.toContain('Tìm gần bạn')
  })

  it('⛔ social: every channel the code can post to is named (social/channels.ts + syndicate.ts)', async () => {
    const text = await policy('marketplace')
    expect(text).toContain('Facebook, Instagram, Threads, LinkedIn, Reddit and Telegram (our own pages and channels)')
  })

  it('⛔ Meta CAPI: the hashed account id, the listing and price, the page address and _fbp/_fbc are disclosed', async () => {
    // meta-capi.ts:59-68 user_data · :122 event_source_url · api/track/view/route.ts:53-58 custom_data
    const text = await policy('marketplace')
    expect(text).toContain('your email address, phone number and account identifier, each scrambled (hashed) first')
    expect(text).toContain('its identifier and, when you view or post one, its price')
    expect(text).toContain('the address of the page you were on')
    expect(text).toContain('Meta’s own browser cookies (_fbp, _fbc), if your browser already holds them')
    expect(text).toContain('only if Analytics is on as well — the link or campaign that first brought you here')
  })

  it('⛔ TikTok is named as a recipient on BOTH editions, outside Vietnam — what it gets, the click id, and from when — in both languages', async () => {
    // src/lib/tiktok-events.ts (server-side: tiktokConsent + the consent record) · api/teachers/me/route.ts PUT →
    // CompleteRegistration · src/lib/tiktok-consent.ts TIKTOK_NAMED_FROM_S / TIKTOK_COPY_VERSION.
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await policy(edition)
      expect(en).toContain('TikTok (Events API) — only if you switch on Advertising')
      expect(en).toContain('That you published a teacher profile, with the listing involved (its identifier and category)')
      expect(en).toContain('each scrambled (hashed) first — never your email address if you use Sign in with Apple')
      expect(en).not.toMatch(/click identifier|ttclid/) // not carried in this release: nothing here may say it is
      expect(en).toContain('Only for an Advertising choice made on or after 13 October 2026, the first full day our consent question named TikTok.')
      // …the Advertising paragraph, the consent sentence and the cross-border list say the same.
      expect(en).toContain('we also tell TikTok that a sign-up was completed')
      expect(en).toContain('advertising measurement signals to Meta and TikTok (and to Google, when Analytics is on as well)')
      expect(en).toContain('Telegram, Meta, TikTok, LinkedIn')
      expect(en).toContain('the Meta, TikTok and Google advertising signals')
      cleanup()
      const vi = await policy(edition, 'vi')
      expect(vi).toContain('TikTok (Events API) — chỉ khi bạn bật Quảng cáo')
      expect(vi).toContain('Chỉ áp dụng với lựa chọn Quảng cáo được thực hiện từ ngày 13 tháng 10 năm 2026, ngày trọn vẹn đầu tiên câu hỏi xin đồng ý của chúng tôi nêu tên TikTok.')
      expect(vi).toContain('chúng tôi cũng báo cho TikTok rằng một lượt đăng ký đã hoàn tất')
      expect(vi).not.toMatch(/lượt nhấp|ttclid/)
      cleanup()
    }
  })
  it('⛔ the day /privacy gives for TikTok is the day the code starts from (TIKTOK_NAMED_FROM_S), in Vietnam', async () => {
    const { TIKTOK_NAMED_FROM_S } = await import('@/lib/tiktok-consent')
    const day = new Intl.DateTimeFormat('en-GB', { timeZone: 'Asia/Ho_Chi_Minh', day: 'numeric', month: 'long', year: 'numeric' }).format(new Date(TIKTOK_NAMED_FROM_S * 1000))
    expect(day).toBe('13 October 2026')
    expect(new Intl.DateTimeFormat('en-GB', { timeZone: 'Asia/Ho_Chi_Minh', hour: '2-digit', minute: '2-digit', hour12: false }).format(new Date(TIKTOK_NAMED_FROM_S * 1000))).toBe('00:00')
    // …in both editions and both languages (the Vietnamese date is written out).
    for (const edition of ['marketplace', 'services'] as const) {
      expect(await policy(edition)).toContain(`on or after ${day}`)
      cleanup()
      expect(await policy(edition, 'vi')).toContain('từ ngày 13 tháng 10 năm 2026')
      cleanup()
    }
  })

  it('⛔ the location paragraph no longer extends "never shared with advertisers" to on-site behaviour', async () => {
    // With Advertising on, on-site behaviour DOES reach Meta: api/track/view/route.ts:49-58 ViewContent ·
    // api/listings/[id]/contact/route.ts:187-190 Contact · core/listings.ts:1138-1144 Lead ·
    // api/teachers/me/route.ts PUT Lead (a new teacher profile is a listing posted) ·
    // api/profile/account-type/route.ts:234-242 CompleteRegistration (all gated by meta-capi.ts:112-114).
    const en = await policy('marketplace')
    expect(en).not.toContain('same standard')
    expect(en).toContain('We treat your activity on this site as sensitive personal data too: it is used for Personalisation, Analytics or Advertising only when you switch that use on (see “Cookies, tracking and your device”).')
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).not.toContain('cùng tiêu chuẩn')
    expect(vi).toContain('Hoạt động của bạn trên website cũng được coi là dữ liệu cá nhân nhạy cảm: chỉ được dùng cho Cá nhân hóa, Phân tích hoặc Quảng cáo khi bạn bật mục tương ứng (xem mục “Cookie, theo dõi và thiết bị của bạn”).')
    cleanup()
    // the cross-reference names a section that exists, in each language
    expect(await policy('marketplace')).toContain('Cookies, tracking and your device')
  })

  it('⛔ services edition: the e-visa InitiateCheckout sent to Meta is disclosed, in both languages — and never on eno.vn', async () => {
    // api/visa/applications/start/route.svc.ts:113-120 (externalId only; custom_data evisa) · meta-capi.ts:59-68
    const en = await policy('services')
    expect(en).toContain('Meta (Conversions API) — only if you switch on Advertising: when you start a Vietnam e-visa application')
    expect(en).toContain('with your account identifier scrambled (hashed), your IP address and browser details, the address of the page you were on')
    expect(en).toContain('never the application details or documents')
    cleanup()
    const vi = await policy('services', 'vi')
    expect(vi).toContain('Meta (Conversions API) — chỉ khi bạn bật Quảng cáo: khi bạn bắt đầu một hồ sơ xin e-visa Việt Nam')
    expect(vi).toContain('không bao giờ kèm thông tin hồ sơ hay giấy tờ')
    cleanup()
    const vn = await policy('marketplace')
    expect(vn).not.toContain('Meta is told that an application was started')
    // the advertising paragraph points at the whole section, which on eno.forum holds this extra paragraph
    expect(vn).toContain('(“Who else receives your data” above lists all of it)')
    expect(vn).not.toContain('the recipients table above lists all of it')
  })

  it('⛔ no processing location is claimed for Zalo — only its operator', async () => {
    const text = await policy('marketplace')
    expect(text).not.toContain('Zalo: Vietnam.')
    expect(text).toContain('Zalo: operated by VNG, a Vietnamese company.')
  })

  it('⛔ the composer note is not "a message you started before signing in" — it is only written when signed in', async () => {
    const text = await policy('marketplace')
    expect(text).not.toContain('a message you started before signing in')
    expect(text).toContain('the message you were sending also when you sign out')
  })

  it('⛔ the "no selling" sentence is unambiguous in Vietnamese', async () => {
    const vi = await policy('marketplace', 'vi')
    expect(vi).not.toContain('chúng tôi cũng vậy')
    expect(vi).toContain('pháp luật Việt Nam cấm hành vi này, và quy định của chính chúng tôi cũng cấm')
  })

  it('⛔ the Vietnamese uses the site’s spelling (hóa, xóa, tùy — as src/generated/vi-overrides.ts does), never the mixed form', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const NEW_STYLE = /(?<![\p{L}])(tuỳ|hoá|khoá|xoá|khoẻ|uỷ|toạ|huỷ)(?![\p{L}])/iu
    for (const f of [join(__dirname, 'page.tsx'), join(__dirname, '..', '..', '..', 'lib', 'privacy-services-copy.ts')]) {
      expect(readFileSync(f, 'utf8').normalize('NFC'), f).not.toMatch(NEW_STYLE)
    }
  })

  it('⛔ the cookie bar’s link is named what the page it opens is titled — the title’s opening words in English (2026-11-25), exactly in Vietnamese', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const page = readFileSync(join(__dirname, 'page.tsx'), 'utf8')
    const card = readFileSync(join(__dirname, '..', '..', '..', 'components', 'marketplace', 'cookie-consent.tsx'), 'utf8')
    const en = page.match(/<ContentPage\s+title="([^"]+)"/)?.[1]
    const vi = page.match(/titleVi="([^"]+)"/)?.[1]
    expect(en && vi).toBeTruthy()
    // ⚠️ Built with join(), never a literal `tr` + `('` in this file: scripts/gen-ui-strings.mjs walks test
    // files too and would harvest a placeholder key into the shipped catalogue (it did, 2026-10-01).
    // The English h1 grew past 20 characters (Seobility, owner 2026-11-24) and still opens with the link's words; the card's
    // copy is fingerprinted (CONSENT_COPY_VERSION), so the link keeps "Privacy Policy".
    expect(en!.startsWith('Privacy Policy')).toBe(true)
    const call = ['{tr', `('Privacy Policy', '${vi}')}`].join('')
    // Since speed plan item 7 the link's words are boxed (BoxedLink — cookie-consent.tsx says why): the label is the
    // same tr() pair, and the link itself still never prefetches.
    // The href names the apex on a shop host (useSiteHref — the banner opens there too; Seobility crawl 14, 2026-11-27).
    expect(card).toContain(`<BoxedLink href={siteHref('/privacy')} label=${call} className="font-medium text-foreground" />`)
    expect(card).toContain('<Link href={href} prefetch={false} className={className}>')
  })

  it('⛔ every other "Privacy Policy" link and label names the page by its own Vietnamese title (2026-10-15: sign-in, onboarding, the rental check and the help center said "Chính sách bảo mật" / "Chính sách quyền riêng tư")', async () => {
    const { readFileSync } = await import('node:fs')
    const { join } = await import('node:path')
    const vi = readFileSync(join(__dirname, 'page.tsx'), 'utf8').match(/titleVi="([^"]+)"/)?.[1]
    expect(vi).toBeTruthy()
    const src = join(__dirname, '..', '..', '..')
    const files = [
      'components/marketplace/sign-in-form.tsx', 'app/[lang]/onboard/onboard-client.tsx',
      'components/teachers/teacher-form.tsx', 'components/teachers/steps/finish-step.tsx',
    ]
    for (const f of files) {
      // ⚠️ No literal `tr` + `('` here: scripts/gen-ui-strings.mjs walks test files too (see the test above).
      const named = [...readFileSync(join(src, f), 'utf8').matchAll(/'Privacy [Pp]olicy', '([^']+)'/g)].map((m) => m[1])
      expect(named.length, f).toBeGreaterThan(0)
      expect(named, f).toEqual(named.map(() => vi))
    }
    const help = readFileSync(join(src, 'components/marketplace/help-center.tsx'), 'utf8')
    expect(help).toContain(`{ href: '/privacy', en: 'Privacy policy', vi: '${vi}',`)
    const overrides = readFileSync(join(src, 'generated/vi-overrides.ts'), 'utf8')
    for (const key of ['Privacy Policy', 'Privacy policy']) expect(overrides).toContain(`"${key}": "${vi}",`)
  })

  it('⛔ no shipped file calls eno\'s policy "Chính sách bảo mật" or "Chính sách quyền riêng tư" — only OTHER parties\' policies may use those words', async () => {
    const { readFileSync, readdirSync, statSync } = await import('node:fs')
    const { join, relative } = await import('node:path')
    const src = join(__dirname, '..', '..', '..')
    // Only these LINES may use those words, and none is eno's /privacy: the visa partner's own policy (services copy),
    // the note that the OTHER site has its own terms and privacy policy, and a Shopify store's own policy (agentic commerce guide).
    const ALLOWED_LINE: Record<string, string> = {
      'lib/privacy-services-copy.ts': 'xử lý hồ sơ theo chính sách quyền riêng tư cũng như nghĩa vụ',
      'generated/vi-overrides.ts': 'its own operator details, terms and privacy policy',
      'content/guides/agentic-commerce-la-gi.json': 'yêu cầu điền đủ điều khoản dịch vụ, chính sách quyền riêng tư và chính sách đổi trả, hoàn tiền của cửa hàng',
    }
    const OLD = /chính sách (bảo mật|quyền riêng tư)/iu
    const hits: string[] = []
    const walk = (dir: string) => {
      for (const name of readdirSync(dir)) {
        const p = join(dir, name)
        if (statSync(p).isDirectory()) { walk(p); continue }
        if (!/\.(ts|tsx|json|md|mdx)$/.test(name) || /\.(test|spec)\.tsx?$/.test(name)) continue
        const rel = relative(src, p).split('\\').join('/')
        const text = readFileSync(p, 'utf8').normalize('NFC')
        if (!OLD.test(text)) continue
        const lines = text.split('\n').filter((l) => OLD.test(l))
        const allowed = ALLOWED_LINE[rel]
        if (!allowed || !lines.every((l) => l.includes(allowed))) hits.push(rel)
      }
    }
    walk(src)
    expect(hits).toEqual([])
  })
})

describe('/privacy — the edition boundary', () => {
  it('⛔ eno.vn never mentions itinerary, trip planning or PayPal — and e-Visa only as a SELLER\'s service (2026-10-06)', async () => {
    const text = await policy('marketplace')
    expect(text).not.toMatch(/itinerar|trip plan|paypal|lịch trình/i)
    expect(text).toContain('e-Visa photos you send to a seller')
    expect(text).toContain('eno.vn is the marketplace: it is not a government agency and does not decide visa applications.')
    expect(text).toContain('https://evisa.gov.vn')
    // eno.forum's processor / provider-of-record text never reaches eno.vn
    expect(text).not.toMatch(/eno\.forum operates the platform|data processor/i)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi).not.toMatch(/itinerar|paypal|lịch trình/i)
    expect(vi).toContain('Ảnh hồ sơ e-Visa bạn gửi cho người bán')
  })

  // ⛔ Owner, 2026-10-14: the e-Visa subcategory is open to any seller on both editions — so the shared "Messages to
  // e-Visa sellers" paragraph is the ONE place a marketplace build without the partner flow names e-Visa.
  it('⛔ a marketplace build WITHOUT the partner flow (the stub next.config.ts aliases in) mentions visa only in the shared e-Visa sellers paragraph', async () => {
    vi.doMock('@/lib/privacy-partner-visa-copy', () => import('@/lib/privacy-partner-visa-copy.stub'))
    try {
      const en = await policy('marketplace')
      const enPara = en.slice(en.indexOf('Messages to e-Visa sellers:'), en.indexOf('https://evisa.gov.vn.') + 'https://evisa.gov.vn.'.length)
      expect(enPara.startsWith('Messages to e-Visa sellers:')).toBe(true)
      expect(en.replace(enPara, '')).not.toMatch(/visa/i)
      cleanup()
      const vi = await policy('marketplace', 'vi')
      const viPara = vi.slice(vi.indexOf('Tin nhắn với người bán dịch vụ e-Visa:'), vi.indexOf('https://evisa.gov.vn.') + 'https://evisa.gov.vn.'.length)
      expect(viPara.startsWith('Tin nhắn với người bán dịch vụ e-Visa:')).toBe(true)
      expect(vi.replace(viPara, '')).not.toMatch(/visa|thị thực/i)
    } finally {
      vi.doUnmock('@/lib/privacy-partner-visa-copy')
    }
  })

  // What chat does with what a buyer types to an e-Visa seller — true on both editions (prisma Message has no file
  // column; deleting is recall, not erasure; a report of the conversation, the listing or the seller can be read).
  it('the e-Visa sellers paragraph says what chat does, on both editions, in both languages', async () => {
    for (const edition of ['marketplace', 'services'] as const) {
      const en = await policy(edition, 'en')
      expect(en, edition).toContain('Messages to e-Visa sellers: sellers on this site may offer help with a Vietnam e-Visa.')
      expect(en, edition).toContain('an ordinary chat, which cannot carry photos or files')
      expect(en, edition).toContain('deleting a message hides it from both of you but does not erase it')
      expect(en, edition).toContain('if a report involves the conversation, the listing or the seller, our team can read it and may ask an AI model for a suggestion')
      cleanup()
      const vi = await policy(edition, 'vi')
      expect(vi, edition).toContain('Tin nhắn với người bán dịch vụ e-Visa:')
      expect(vi, edition).toContain('không gửi được ảnh hay tệp')
      expect(vi, edition).toContain('chứ không xóa hẳn')
      cleanup()
    }
  })

  // The partner section's first sentence no longer says every e-Visa seller takes photos in chat (only the listings
  // with the in-chat application do) — the shared paragraph above would contradict it.
  it('the partner e-Visa section opens with the listings that take an application in chat', async () => {
    const en = await policy('marketplace')
    expect(en).toContain('Some e-Visa listings on eno.vn let you apply in the chat. If you use one, you send the seller two photos in the chat:')
    expect(en).not.toContain('Some sellers on eno.vn offer help')
    cleanup()
    expect(await policy('marketplace', 'vi')).toContain('Một số tin đăng e-Visa trên eno.vn cho phép bạn nộp hồ sơ ngay trong cuộc trò chuyện.')
  })

  // Since 2026-11-30 (Google's ads for every website visitor) eno.vn no longer says declining stops ALL third-party tracking:
  // it stops every optional use, and the sentence names the one thing that stays — non-personalised Google ads.
  it('eno.forum states its tag-manager exception; eno.vn states that declining stops every optional use, and that Google’s ads remain', async () => {
    expect(await policy('services')).toContain('our tag manager (Google Tag Manager) loads for every visitor to this site')
    cleanup()
    const vn = await policy('marketplace')
    expect(vn).toContain('Decline and none of these runs, server-side included — Google’s ads still appear, non-personalised, as described above.')
    expect(vn).not.toContain('no third-party tracking runs')
    expect(vn).not.toContain('Google Tag Manager')
  })
})

describe('/privacy — every paragraph is a real pair', () => {
  it('⛔ no paragraph ships an empty or untranslated Vietnamese', async () => {
    const src = (await import('node:fs')).readFileSync((await import('node:path')).join(__dirname, 'page.tsx'), 'utf8')
    const pairs = [...src.matchAll(/en: (['`])((?:(?!\1)[^\\]|\\.)*)\1,\s*vi: (['`])((?:(?!\3)[^\\]|\\.)*)\3/g)].map((m) => [m[2], m[4]])
    expect(pairs.length).toBeGreaterThan(60)
    // Proper nouns may be identical in both languages; a sentence may not.
    const untranslated = pairs.filter(([en, vi]) => !vi.trim() || (en === vi && en.split(' ').length > 4))
    expect(untranslated).toEqual([])
  })
})

/**
 * ⚖️ THE IDENTITY CHANGE (owner, 2026-10-15 — not material, live with the deploy): a verified identity counts in the
 * trust score while it is current, every account, both editions; the selfie holds no code since 2026-09-04; one
 * Vietnamese term for the trust score (Quy chế Art 17); and the teacher's "Identity verified" mark — AUTOMATIC since
 * 2026-10-16 (owner: "if they verify it should be auto"; "On deploy", not material): where it shows, its conditions,
 * never the document, the identity declaration as its consent and record (identity-v2's clause 5), the identity-v1
 * cohort shown on the same terms, said, hiding it at any time (before publishing too), what is recorded, its own
 * purpose, and the general "off until you turn it on" carving it out. Decree 69/2024 reserves "xác thực": eno's own
 * check is "xác minh".
 */
describe('/privacy — a verified identity, the trust score and the teacher’s “Identity verified”', () => {
  it.each(['marketplace', 'services'] as const)('%s: ⛔ the selfie holds no code since 2026-09-04', async (site) => {
    const en = await policy(site)
    expect(en).not.toContain('a selfie holding a one-time code')
    expect(en).toContain('and a selfie, together with the details printed on the document')
    cleanup()
    const vi = await policy(site, 'vi')
    expect(vi).not.toContain('cầm mã dùng một lần')
    expect(vi).toContain('và một ảnh chân dung, cùng các thông tin in trên giấy tờ')
  })

  it.each(['marketplace', 'services'] as const)('%s: ⛔ the score counts a verified identity while it is current — never business verification', async (site) => {
    const en = await policy(site)
    expect(en).toContain('from a verified phone number, a verified identity (while it is current), account age')
    expect(en).toContain('A verified identity also counts toward the account’s trust score for as long as it is current')
    expect(en).not.toContain('business verification, account age')
    // The score is public and its rule is published, so it can show a verified identity — said, not left to infer
    // (commit gate, 2026-10-16: the mark — which the teacher can hide — must not read as the only place it shows).
    expect(en).toContain('so a score can show that an account’s identity is verified even where nothing else says so')
    expect(en).toContain('Whether or not it shows, a verified identity counts toward your trust score, which is public')
    cleanup()
    const vi = await policy(site, 'vi')
    expect(vi).toContain('danh tính đã xác minh (khi còn hiệu lực)')
    expect(vi).toContain('Danh tính đã xác minh còn được tính vào điểm uy tín của tài khoản')
    expect(vi).toContain('nên điểm số có thể cho thấy danh tính của tài khoản đã được xác minh')
    expect(vi).toContain('Dù nhãn có hiển thị hay không, danh tính đã xác minh vẫn được tính vào điểm uy tín của bạn')
  })

  it.each(['marketplace', 'services'] as const)('%s: ⛔ one Vietnamese term for the trust score — "điểm uy tín", never "tín nhiệm"', async (site) => {
    const vi = await policy(site, 'vi')
    expect(vi).not.toMatch(/tín nhiệm/)
    expect(vi).toContain('Điểm uy tín:')
  })

  it.each(['marketplace', 'services'] as const)('%s: ⛔ the AUTOMATIC mark — where, when, never the document, the declaration, the earlier cohort, hiding, the record, its purpose, the carve-out', async (site) => {
    const en = await policy(site)
    for (const s of [
      // the identity paragraph's pointer
      'A teacher’s profile also shows “Identity verified” while their verification is current, unless they hide it (see “Teacher profiles”).',
      // the teacher paragraph: where, when, never the document
      'If you have verified your identity, your profile shows “Identity verified” — on the profile, on your profile’s card wherever it appears in a list, and to the people who message you about your profile —',
      'while your verification is current and the name on your profile matches the name on your verified document; it never shows your document or anything printed on it.',
      // …the consent and its record, and the cohort that never gave it — said, not hidden
      'You agree to this in the declaration you confirm before you upload an identity document, and we keep a record of which version you confirmed, when, and the IP address you confirmed it from.',
      'If your identity was verified under the earlier declaration (used until 16 October 2026), which did not mention “Identity verified”, it shows on the same terms and you can hide it the same way.',
      // …hiding it, before publishing too, and what is recorded
      'You can hide it at any time — before you publish your profile, too — and show it again later.',
      'Whether or not it shows, a verified identity counts toward your trust score',
      'We record when you last hid it, and when you last showed it again together with the version of the words shown beside the switch at that time;',
      'hiding it takes it off your profile, your card and those conversations within a few minutes',
      'You can switch cover lessons off, hide “Identity verified”, hide your profile or delete it at any time from “Teacher profile” in your account.',
      // the purpose — and the cohort again, so "with a teacher’s consent" does not claim it for them
      'With a teacher’s consent, given in the declaration they confirm before uploading an identity document: to show “Identity verified” on their teacher profile, on its card in lists and to the people who message them about it, while their verification is current — they can hide it at any time in the teacher profile.',
      'Teachers whose identity was verified under the earlier declaration (used until 16 October 2026), which did not ask for this, show it on the same terms and can hide it the same way.',
      // ⛔ the general promise carves it out by name — nothing else would have caught that sentence going false
      'each optional use has its own switch, and each is off until you turn it on — except “Identity verified” on a teacher profile: its consent is part of the identity declaration you confirm before uploading, together with the verification itself (an identity verified under the earlier declaration, which did not mention it, shows too — see “Teacher profiles”), so it shows once your identity is verified, and you can hide it at any time (see above);',
    ]) expect(en, s).toContain(s)
    // ⛔ The opt-in (2026-10-15) is gone from every passage: nothing may promise a switch-on the code no longer asks for.
    for (const s of [
      'choose to show “Identity verified”',
      'It is off until you switch it on',
      'We record when you switched it on',
      'switching it off takes it off',
      'switch cover lessons or “Identity verified” off',
      'With a teacher’s consent only, given in the teacher profile with its own switch',
      // the OLD unqualified promise (the carve-out above is pinned positively): nothing may say every use is off until switched on
      'each is off until you turn it on — and withdrawable',
    ]) expect(en, s).not.toContain(s)
    expect(en).not.toMatch(/Verified by eno|Verified teacher|vetted/i)
    cleanup()
    const vi = await policy(site, 'vi')
    for (const s of [
      'Hồ sơ giáo viên cũng hiển thị “Đã xác minh danh tính” trong thời gian kết quả xác minh còn hiệu lực, trừ khi giáo viên ẩn nhãn (xem mục “Hồ sơ giáo viên”).',
      'Nếu bạn đã xác minh danh tính, hồ sơ của bạn hiển thị “Đã xác minh danh tính” — trên hồ sơ, trên thẻ hồ sơ ở mọi danh sách có hồ sơ của bạn, và với những người nhắn tin cho bạn về hồ sơ —',
      'trong thời gian việc xác minh của bạn còn hiệu lực và họ tên trên hồ sơ khớp với họ tên trên giấy tờ đã xác minh; nhãn không bao giờ hiển thị giấy tờ hay bất kỳ thông tin nào in trên đó.',
      'Bạn đồng ý với việc này trong bản cam đoan mà bạn xác nhận trước khi tải giấy tờ tùy thân lên, và chúng tôi lưu bản ghi về phiên bản bạn đã xác nhận, thời điểm xác nhận và địa chỉ IP bạn dùng khi xác nhận.',
      'Nếu danh tính của bạn được xác minh theo bản cam đoan trước đó (dùng đến ngày 16 tháng 10 năm 2026), vốn không đề cập đến nhãn “Đã xác minh danh tính”, nhãn vẫn hiển thị theo cùng điều kiện và bạn có thể ẩn nhãn theo cùng cách.',
      'Bạn có thể ẩn nhãn bất cứ lúc nào — kể cả trước khi đăng hồ sơ — và hiển thị lại sau đó.',
      'Chúng tôi ghi lại thời điểm gần nhất bạn ẩn nhãn, và thời điểm gần nhất bạn hiển thị lại nhãn cùng phiên bản nội dung hiển thị cạnh công tắc lúc đó;',
      'khi bạn ẩn, nhãn được gỡ khỏi hồ sơ, thẻ hồ sơ và các cuộc trò chuyện đó trong vòng vài phút',
      'Bạn có thể tắt dạy thay, ẩn nhãn “Đã xác minh danh tính”, ẩn hoặc xóa hồ sơ bất cứ lúc nào tại mục “Hồ sơ giáo viên” trong tài khoản.',
      'Với sự đồng ý của giáo viên, được đưa ra trong bản cam đoan mà giáo viên xác nhận trước khi tải giấy tờ tùy thân lên: để hiển thị “Đã xác minh danh tính”',
      'Với giáo viên có danh tính được xác minh theo bản cam đoan trước đó (dùng đến ngày 16 tháng 10 năm 2026), vốn không hỏi điều này, nhãn cũng hiển thị theo cùng điều kiện và có thể ẩn theo cùng cách.',
      'mỗi mục tùy chọn có công tắc riêng và đều tắt cho đến khi bạn bật — trừ nhãn “Đã xác minh danh tính” trên hồ sơ giáo viên: sự đồng ý cho nhãn này nằm trong bản cam đoan danh tính mà bạn xác nhận trước khi tải giấy tờ lên, cùng với việc xác minh (danh tính đã được xác minh theo bản cam đoan trước đây, vốn không nhắc đến nhãn này, cũng hiển thị — xem mục “Hồ sơ giáo viên”), nên nhãn hiển thị khi danh tính của bạn đã được xác minh, và bạn có thể ẩn nhãn bất cứ lúc nào (xem ở trên);',
    ]) expect(vi, s).toContain(s)
    for (const s of [
      'chọn hiển thị “Đã xác minh danh tính”',
      'Nhãn này tắt cho đến khi bạn bật',
      'Chúng tôi ghi lại thời điểm bạn bật',
      'tắt dạy thay hoặc nhãn “Đã xác minh danh tính”',
      'Chỉ khi giáo viên đồng ý bằng công tắc riêng trong hồ sơ giáo viên',
      'đều tắt cho đến khi bạn bật — và có thể rút lại',
    ]) expect(vi, s).not.toContain(s)
    expect(vi).not.toMatch(/xác thực/)
  })

  it('⛔ the day the policy gives as the earlier declaration’s last is the day identity-v2 took effect (declaration-text.ts)', async () => {
    // A slipped deploy re-dates identity-v2's `effective` (not hashed) — and this holds the policy's sentence to it, in
    // both languages and both places it is said (the teacher paragraph and the purpose).
    const { DECLARATIONS, CURRENT_DECLARATION } = await import('@/lib/compliance/declaration-text')
    const { dateEn } = await import('@/lib/compliance/legal-amendment')
    expect(CURRENT_DECLARATION).toBe('identity-v2')
    const iso = DECLARATIONS['identity-v2'].effective
    const [y, m, d] = iso.split('-').map(Number)
    const en = await policy('marketplace')
    expect(en.split(`the earlier declaration (used until ${dateEn(iso)})`)).toHaveLength(3)
    cleanup()
    const vi = await policy('marketplace', 'vi')
    expect(vi.split(`bản cam đoan trước đó (dùng đến ngày ${d} tháng ${m} năm ${y})`)).toHaveLength(3)
  })
})

describe('the teacher form\'s own counts (2026-10-16)', () => {
  it('the sign-up counts name the teacher profile form — as a place that asks, and its first step and publishes', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const text = await policy(site)
      expect(text, site).toContain('posting, the teacher profile form, the header or tab bar')
      expect(text, site).toContain('and for the teacher profile form, how many times its first step was ready to use, answered, and continued — or stopped by a missing answer — and, with each Continue, whether the link that brought you was an ad’s, a Facebook group’s, Zalo’s, another or none;')
      // 2026-10-17: the rest of a new profile's way to Publish, and "Open in your browser" (signup-prompt.ts TEACHER_FORM_EVENTS).
      // 2026-10-22: the required CV — a Publish refused on it is its own count (publish_refused_cv).
      // 2026-10-22 too: the way out first — the screen shown, going on in the app, the arrival (escape_shown/stay/arrived).
      expect(text, site).toContain('how many times each later step was reached, an intro video was chosen, turned down by the check in your browser, could not be prepared or uploaded, or was uploaded, and Publish was tapped, refused for the video, the photo, the CV, the kind of work or another answer, or did not go through; how many times the screen offering your browser instead was shown, “Open in Safari” or “Open in your browser” was tapped, a page then opened in your browser from it, or you chose to go on in the app; how many times “See teachers” was tapped in the teacher form or on that screen; and how many new teacher profiles were published')
    }
    expect(await policy('marketplace', 'vi')).toContain('và với biểu mẫu hồ sơ giáo viên: số lần bước đầu tiên sẵn sàng để dùng')
    cleanup()
    expect(await policy('marketplace', 'vi')).toContain('bị từ chối vì video, ảnh, CV, loại công việc hoặc một câu trả lời khác')
    expect(await policy('marketplace', 'vi')).toContain('số lần bấm “Mở bằng Safari” hoặc “Mở bằng trình duyệt”')
    expect(await policy('marketplace', 'vi')).toContain('số lần một trang sau đó mở được trong trình duyệt của bạn, hoặc bạn chọn tiếp tục trong ứng dụng')
  })
})

describe('Continue with Facebook (2026-10-16)', () => {
  it('Meta is named as the recipient, on both editions — never its access token, never its picture, no account without an email', async () => {
    for (const site of ['marketplace', 'services'] as const) {
      const text = await policy(site)
      expect(text, site).toContain('Meta (Continue with Facebook)')
      expect(text, site).toContain('never Facebook’s access token')
      expect(text, site).toContain('we never show or copy your Facebook picture or post anything to Facebook')
      expect(text, site).toContain('If Facebook has no email address for you, no new account is created')
      expect(text, site).toContain('Facebook is added to an account that already exists here only when you connect it yourself, in Settings › Privacy or by starting Import from Facebook')
      expect(text, site).toContain('If the email address Facebook has for you is not your account’s, we never use it to sign you in or to match you to another account.')
      expect(text, site).toContain('if you use Continue with Facebook, your name and email address from Facebook')
      expect(text, site).toContain('You can remove eno from your Facebook settings (Apps and websites) at any time, and deleting your eno account deletes what Facebook sent us.')
      // Meta's Platform Terms: an email Facebook gave us never reaches another ad network.
      expect(text, site).toContain('never your email address if you use Sign in with Apple or Continue with Facebook')
    }
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('Meta (Tiếp tục với Facebook)')
    expect(vi).toContain('không bao giờ lưu mã truy cập của Facebook')
  })
})

describe('the teacher photo check says what it does (gate review, 2026-10-16)', () => {
  it('Anthropic\'s and Google\'s retention as the AI row puts it, the young-children rule, and the one-time check of photos already up', async () => {
    const text = await policy('marketplace')
    expect(text).not.toContain('Google does not keep the photo')
    expect(text).toContain('neither Anthropic nor Google uses it to train its AI, Anthropic deletes it within 30 days (up to 2 years if its automated checks flag the request as misuse) and Google keeps it only briefly — for up to 90 days if its automated checks flag the request as misuse')
    expect(text).toContain('or one where only young children can be seen does not')
    expect(text).toContain('and, once, the photos already on teacher profiles')
    const vi = await policy('marketplace', 'vi')
    expect(vi).toContain('hay ảnh chỉ thấy trẻ nhỏ là không đạt')
  })
})
