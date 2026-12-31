import { SITE_NAME, IS_SERVICES } from '@/lib/edition'
import type { Metadata } from 'next'
import { langMetadata, type LangParams } from '@/lib/lang-metadata'
import { withShare } from '@/lib/site-identity'
import { ContentPage, ContentSection } from '@/components/marketplace/content-page'
import { Bilingual } from '@/components/marketplace/bilingual'
import { CookieSettingsButton } from '@/components/marketplace/cookie-settings-button'
import { LegalLanguageNote } from '@/components/legal/legal-language-note'
import { LegalTable, LegalText, type LegalCopy } from '@/components/legal/legal-text'
import { COMPANY, PDP_DOSSIERS_FILED } from '@/lib/site-legal'
import { appReviewGate } from '@/lib/app-review-gates'
import { LEGAL_AMENDMENT, dateEn, dateVi } from '@/lib/compliance/legal-amendment'
import { PRIVACY_TEXT_PUBLISHED } from '@/lib/compliance/privacy-updated'
import {
  PRIVACY_SERVICES_COLLECT,
  PRIVACY_SERVICES_CONTROLLER,
  PRIVACY_SERVICES_PURPOSES,
  PRIVACY_SERVICES_RECIPIENTS,
  PRIVACY_SERVICES_RETENTION,
  PRIVACY_SERVICES_SECTIONS,
} from '@/lib/privacy-services-copy'
// eno.vn's own section for the PARTNER e-Visa flow (2026-10-06) — aliased like the module above; rendered only on eno.vn.
import { PRIVACY_PARTNER_VISA_RECIPIENTS, PRIVACY_PARTNER_VISA_SECTIONS } from '@/lib/privacy-partner-visa-copy'

const METADATA: Metadata = withShare({
  title: `Privacy Policy | ${SITE_NAME}`,
  // ≤150 characters (Seobility, 2026-11-23: over the ~1000 px a result shows).
  description: `How ${SITE_NAME} collects, uses, shares and protects personal data under Vietnam’s Personal Data Protection Law 91/2025, and your rights.`,
  alternates: { canonical: '/privacy' },
})
export async function generateMetadata({ params }: LangParams): Promise<Metadata> {
  return langMetadata(params, METADATA, { title: `Chính sách bảo vệ dữ liệu cá nhân | ${SITE_NAME}` })
}

// ── Privacy policy — Personal Data Protection Law 91/2025/QH15 + Decree 356/2025/ND-CP ──────────
//
// What the law demands of this page, and where each demand is answered:
//   · controller identity + contact                    → "Who is responsible" (COMPANY, per edition)
//   · categories of data, sensitive data called out    → "What personal data we collect"
//   · purpose AND legal basis, per purpose             → "Why we use your data…"
//   · automated processing + the right to a person     → "Automated decisions…"
//   · where data is stored                             → "Where your data is stored"
//   · recipients, per recipient                        → "Who else receives your data" (a table)
//   · cross-border transfer notice + the MPS dossiers  → "Processing outside Vietnam" (PDP_DOSSIERS_FILED)
//   · consent: express, per-purpose, withdrawable      → "Cookies, tracking and your device"
//   · rights WITH the statutory clocks                 → "Your rights…" (2 / 10 / 15 / 20 days)
//   · retention limited to purpose                     → "How long we keep your data"
//   · 72-hour breach notification                      → "Security…"
//
// ⛔ EVERY PARAGRAPH IS A { en, vi } PAIR AND THE VIETNAMESE IS AUTHORED, NOT MACHINE-TRANSLATED
// (2026-10-01). It used to be English strings through <Tr>, so the Vietnamese a Vietnamese reader got
// was whatever the MT provider returned, and the page declared the English authoritative — for a
// Vietnamese-market platform under Law 122/2025. Now `LegalText` renders tr(en, vi): the curated
// Vietnamese for `vi`, the English for `en`, MT of the English for the nine other languages. Which
// language governs is said ONLY by <LegalLanguageNote> (LEGAL_VI_APPROVED in site-legal.ts): while
// counsel has not signed the Vietnamese off, NO language is declared authoritative. Change both
// languages of a paragraph together, in one edit.
//
// ⚠️ THIS ONE FILE IS SERVED BY BOTH EDITIONS and must be complete and true on each. A privacy policy
// cannot 404 on the licensed marketplace, so eno.vn compiles every string below. That is why the
// services-only paragraphs are IMPORTED from @/lib/privacy-services-copy rather than written inline
// behind an `IS_SERVICES ?` ternary: next.config.ts aliases that module to an empty stub on a
// marketplace build, which is the only thing that removes the words from the artifact. The gates
// here control what RENDERS; the alias controls what SHIPS. Nothing below may name that service.
// ⚠️ ONE EXCEPTION (owner, 2026-10-14 — the e-Visa subcategory is open to any seller on BOTH editions, live after
// eno's licence check; CLAUDE.md): the shared "Messages to e-Visa sellers" paragraph in "What personal data we
// collect". It names no desk, partner, site or flow; eno's own desk and the partner flow stay in the aliased modules.
//
// ⚠️ AND KEEP THE COPY OUT OF tr('…') / <Tr text="…"> LITERALS. scripts/gen-ui-strings.mjs harvests
// those into src/generated/ui-strings.ts, which ships to every browser. Data fields rendered through
// LegalText are not harvested — that is deliberate, not an oversight.
//
// ⚠️ KEEP IN SYNC WITH WHAT THIS PAGE DESCRIBES — a privacy policy goes stale silently. Each fact was
// read out of the code on 2026-10-01; the file each one rests on is named beside its paragraph.
//
// ⚠️ NO NUMBER OF DAYS FOR RETENTION OF ACCOUNT DATA, deliberately. The statutory RESPONSE clocks are
// fixed by law and safe to print; a retention period lives in the data and changes without this file.
// The on-device lifetimes in the storage table are different: each is a constant in the code that
// writes it, cited beside the row.

type Table = { caption: LegalCopy; head: LegalCopy[]; rows: LegalCopy[][] }
type Block = LegalCopy | { table: Table }
type Section = { id: string; title: LegalCopy; blocks: Block[] }

const S = SITE_NAME
const PRIVACY_EMAIL = COMPANY.privacyEmail
/** The operator's phone, only when the operator has a real one (eno.forum's is still "đang cập nhật"). */
const PHONE = /\d/.test(COMPANY.phone) ? COMPANY.phone : null

/** The data-protection contact — site-legal's COMPANY fields, never an invented person or title. */
const CONTACT: LegalCopy = PHONE
  ? {
      en: `Data protection contact: for anything about your personal data — a question, a request to exercise your rights, or a complaint — write to ${PRIVACY_EMAIL} or call ${PHONE}.`,
      vi: `Đầu mối bảo vệ dữ liệu cá nhân: mọi vấn đề về dữ liệu cá nhân của bạn — câu hỏi, yêu cầu thực hiện quyền hoặc khiếu nại — vui lòng gửi email tới ${PRIVACY_EMAIL} hoặc gọi ${PHONE}.`,
    }
  : {
      en: `Data protection contact: for anything about your personal data — a question, a request to exercise your rights, or a complaint — write to ${PRIVACY_EMAIL}.`,
      vi: `Đầu mối bảo vệ dữ liệu cá nhân: mọi vấn đề về dữ liệu cá nhân của bạn — câu hỏi, yêu cầu thực hiện quyền hoặc khiếu nại — vui lòng gửi email tới ${PRIVACY_EMAIL}.`,
    }

/**
 * The closing section's way to reach us — the same contact as CONTACT, said once more in a sentence of its own: the identical
 * paragraph printed twice was Seobility's "duplicate paragraph" (crawl 10, 2026-11-26; owner: clear it "without losing legal
 * context"). Same address, same phone when there is one.
 */
const CONTACT_CLOSING: LegalCopy = PHONE
  ? {
      en: `Questions about this policy or your personal data: write to ${PRIVACY_EMAIL} or call ${PHONE}.`,
      vi: `Câu hỏi về chính sách này hoặc về dữ liệu cá nhân của bạn: vui lòng gửi email tới ${PRIVACY_EMAIL} hoặc gọi ${PHONE}.`,
    }
  : {
      en: `Questions about this policy or your personal data: write to ${PRIVACY_EMAIL}.`,
      vi: `Câu hỏi về chính sách này hoặc về dữ liệu cá nhân của bạn: vui lòng gửi email tới ${PRIVACY_EMAIL}.`,
    }

/**
 * WHO ELSE RECEIVES DATA — built ONLY from integrations present in the code (2026-10-01). Each row
 * names the file that sends it. Not listed, on purpose: Supabase and Google Cloud as HOSTS (the
 * database is self-hosted on our own server since the 2026-08-23 cutover — infra/vn-node/cutover.md;
 * Cloud Run was deleted), Google Cloud Translation (removed 2026-09-19, src/lib/translate.ts:26), the
 * Cloudflare Web Analytics beacon (blocked by the CSP — next.config.ts), and any eKYC provider (the
 * VNPT adapter is a placeholder that is not live — src/lib/identity/provider.ts:8).
 * ⛔ NO "BOUND BY A DATA-PROCESSING AGREEMENT" CLAIM: the dossier records those agreements as still
 * to be collected (docs/compliance/pdpl-dossier-draft.md, Phụ lục B). Say it when the copies exist.
 */
const RECIPIENTS: Table = {
  caption: { en: 'Recipients of personal data', vi: 'Các bên nhận dữ liệu cá nhân' },
  head: [
    { en: 'Recipient', vi: 'Bên nhận' },
    { en: 'Where', vi: 'Ở đâu' },
    { en: 'What it receives', vi: 'Nhận dữ liệu gì' },
    { en: 'Why', vi: 'Để làm gì' },
  ],
  rows: [
    [
      // proxied DNS: infra/vn-node/aop-runbook.md:15-18 (every eno.vn / eno.forum / sb.eno.vn record proxied,
      // ssl mode `full`: Cloudflare terminates TLS, so it processes the WHOLE request and response — form
      // posts, chat, uploads — not just headers) · Turnstile: src/components/marketplace/turnstile.tsx,
      // src/lib/turnstile-verify.ts. ⚠️ Support-mailbox routing is NOT claimed here: support@eno.vn reaches
      // the eno.vn mail server through Cloudflare Email Routing and an inbound Worker (src/lib/email-alias.ts
      // header); that support-mail path has no row of its own here yet — add one when the owner decides it needs it.
      { en: 'Cloudflare', vi: 'Cloudflare' },
      { en: 'Global network, outside Vietnam', vi: 'Mạng toàn cầu, ngoài Việt Nam' },
      { en: 'Everything sent between your device and this site passes through Cloudflare’s network, encrypted in transit; Cloudflare processes it — including your IP address, browser details and the pages you request — to deliver it and to block attacks. The result of the sign-in check (Turnstile).', vi: 'Mọi dữ liệu truyền giữa thiết bị của bạn và website này đều đi qua mạng lưới của Cloudflare, được mã hóa trên đường truyền; Cloudflare xử lý dữ liệu đó — bao gồm địa chỉ IP, thông tin trình duyệt và các trang bạn yêu cầu — để truyền tải và chặn tấn công. Kết quả bước kiểm tra khi đăng nhập (Turnstile).' },
      { en: 'Delivering the site securely, and blocking attacks and automated abuse.', vi: 'Truyền tải website an toàn, chặn tấn công và truy cập tự động gây hại.' },
    ],
    // ora (era labs), agent-traffic measurement (owner, 2026-11-15: "Connect, report only" → "Minimal: no personal data"):
    // infra/cloudflare/eno-html-edge-cache.js oraReportable/oraEvent — EXACTLY these fields, eno.vn's public cached pages,
    // signed-out readers only. No IP, no cookie, no query, no visitor id: not personal data, so not in the cross-border
    // list below — listed here so the page says plainly what goes and what never does. eno.vn only (the Worker skips the forum).
    ...(!IS_SERVICES ? [[
      { en: 'ora (era labs)', vi: 'ora (era labs)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Nothing that identifies you. For each view of a public page of eno.vn by a visitor who is not signed in: which kind of page it was (the home page, a category page, a shop page, or the privacy, terms or safety page, in English or Vietnamese — never its address), the time (we send it without the seconds), the response status, how long it took, the kind of client — the name of a known search crawler or AI assistant, otherwise only the word “browser” or “other” — whether a known AI assistant or search engine linked to the page (its name, otherwise “other”) and the country Cloudflare detects. Never your IP address, your cookies, your account or anything else that identifies you.', vi: 'Không có thông tin nào nhận diện bạn. Với mỗi lượt xem một trang công khai của eno.vn bởi người chưa đăng nhập: loại trang (trang chủ, trang danh mục, trang cửa hàng, hoặc trang quyền riêng tư, điều khoản hay an toàn, bằng tiếng Anh hoặc tiếng Việt — không bao giờ là địa chỉ của trang), thời điểm (chúng tôi gửi đi đã làm tròn đến phút), mã trạng thái phản hồi, thời gian phản hồi, loại ứng dụng truy cập — tên của một trình thu thập hoặc trợ lý AI đã biết, nếu không thì chỉ là chữ “browser” hoặc “other” — trợ lý AI hoặc công cụ tìm kiếm đã biết nào dẫn tới trang (tên của nó, nếu không thì “other”) và quốc gia do Cloudflare xác định. Không bao giờ gồm địa chỉ IP, cookie, tài khoản của bạn hay bất kỳ thông tin nào khác nhận diện bạn.' },
      { en: 'Measuring which AI assistants and search crawlers read our public pages.', vi: 'Đo lường những trợ lý AI và trình thu thập của công cụ tìm kiếm nào đọc các trang công khai của chúng tôi.' },
    ]] : []),
    [
      // src/lib/translate.ts payFor: Azure first, Google's Gemini on Vertex AI when Azure cannot answer (owner, 2026-11-13: "use
      // azure free quota and gemini as fallback if quota ends", "wording microsoft and google" — src/lib/i18n/gemini-translate.ts),
      // the self-hosted model behind both (src/lib/mt-local.ts) · chat: src/app/api/messages/translate/route.ts:220 translates the CALLER's
      // INCOMING messages (route.ts:22-24), and src/hooks/use-chat-translation.ts:126-130 starts it ON
      // whenever the two languages differ — so a sender's text goes out on the RECIPIENT's switch.
      // (App Store gate `app-ai-notice`, off by default: in the apps the first request waits for a
      // one-time notice, and "Turn off translation" stops them — src/lib/chat-translation-consent.ts.)
      // ⛔ 2026-11-26: gemini-translate.ts reaches the model through getGeminiVertex(), which asks Anthropic's Claude first and
      // Gemini only when Claude fails (src/lib/ai/claude-first.ts) — so Microsoft's backup is Claude, with Gemini behind it.
      { en: 'Microsoft (Azure AI Translator); Anthropic (Claude) when Microsoft is unavailable, and Google (Gemini on Vertex AI) when Claude is too', vi: 'Microsoft (Azure AI Translator); Anthropic (Claude) khi Microsoft không khả dụng, và Google (Gemini trên Vertex AI) khi Claude cũng không khả dụng' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      // ⚠️ App Store gate `app-ai-notice` (R8, D14): with it on, the apps ASK before the first chat translation, so the
      // policy says so (codex, review of that change: "starts switched on" alone no longer described the apps). Literal
      // on both branches so the copy harvest keeps them; eno.forum only — the apps load nothing else.
      appReviewGate('app-ai-notice') && IS_SERVICES
        ? { en: 'Text to translate: listing text, interface text and chat messages, when the two people in a conversation use different languages: translation starts switched on in that case, each of you can switch it off for your own view, and the messages you send are translated for the other person while their translation is on. In our apps, you are asked before your chats are first translated, and you can turn chat translation off in Settings → Preferences. When Microsoft cannot answer (for example, its monthly limit is reached), the same text goes to Anthropic (Claude) instead, and to Google (Gemini on Vertex AI) when Claude cannot answer either; neither uses it to train its models. Part of our translation runs on our own server instead.', vi: 'Văn bản cần dịch: nội dung tin đăng, chữ trên giao diện và tin nhắn trò chuyện, khi hai bên dùng ngôn ngữ khác nhau: khi đó tính năng dịch được bật sẵn, mỗi bên có thể tắt cho phần hiển thị của mình, và tin nhắn bạn gửi được dịch cho bên kia khi họ đang bật dịch. Trong ứng dụng của chúng tôi, bạn sẽ được hỏi trước khi các cuộc trò chuyện được dịch lần đầu, và bạn có thể tắt dịch tin nhắn trong Cài đặt → Tùy chọn. Khi Microsoft không thể xử lý (ví dụ đã hết hạn mức hằng tháng), cùng văn bản đó được gửi đến Anthropic (Claude), và đến Google (Gemini trên Vertex AI) khi Claude cũng không thể xử lý; cả hai đều không dùng văn bản này để huấn luyện mô hình. Một phần việc dịch chạy trên máy chủ của chính chúng tôi.' }
        : { en: 'Text to translate: listing text, interface text and chat messages, when the two people in a conversation use different languages: translation starts switched on in that case, each of you can switch it off for your own view, and the messages you send are translated for the other person while their translation is on. When Microsoft cannot answer (for example, its monthly limit is reached), the same text goes to Anthropic (Claude) instead, and to Google (Gemini on Vertex AI) when Claude cannot answer either; neither uses it to train its models. Part of our translation runs on our own server instead.', vi: 'Văn bản cần dịch: nội dung tin đăng, chữ trên giao diện và tin nhắn trò chuyện, khi hai bên dùng ngôn ngữ khác nhau: khi đó tính năng dịch được bật sẵn, mỗi bên có thể tắt cho phần hiển thị của mình, và tin nhắn bạn gửi được dịch cho bên kia khi họ đang bật dịch. Khi Microsoft không thể xử lý (ví dụ đã hết hạn mức hằng tháng), cùng văn bản đó được gửi đến Anthropic (Claude), và đến Google (Gemini trên Vertex AI) khi Claude cũng không thể xử lý; cả hai đều không dùng văn bản này để huấn luyện mô hình. Một phần việc dịch chạy trên máy chủ của chính chúng tôi.' },
      { en: 'Translating content into the language you choose.', vi: 'Dịch nội dung sang ngôn ngữ bạn chọn.' },
    ],
    [
      // src/lib/gemini.ts:60 (location 'global') · src/lib/ai-moderation.ts · src/lib/vertex-search.ts:43
      // · src/app/api/ai/concierge/route.ts · search terms: src/app/api/listings/semantic-rank.ts:54-78 →
      // vertexSearchListingIds (vertex-search.ts:255-257) · photo search: api/ai/visual-search/route.ts:81-83
      // (inlineData) · rephrase: api/ai/rephrase/route.ts:39-61 · report review (2026-10-06): a moderator's
      // "AI review" button (components/admin/moderation-client.tsx, dispute-room-client.tsx) →
      // api/admin/ai-review/route.ts — the report, reply and appeal, the dispute thread (:198), the parties'
      // last 40 messages (:218), the listing (:293), display names + trust/age/report counts, MAX_IMAGES 4 (:25)
      // inlineData; no account email or phone (:172); advisory, nothing mutates the case (:16-20). · Teacher CV reading
      // (2026-10-15): api/teachers/me/import/route.ts → src/lib/teachers/import-ai.ts — the file the teacher chooses (PDF or
      // photo inline; a Word file as the text read in the browser), never stored (no write anywhere in the route); the
      // consent recorded first (teacher.import.consent). Google's terms: no training on it; abuse logging ≤ 90 days. A PDF
      // is attached client-side as the private CV (teacher-form.tsx applyImport, uploaded by Publish). · Teacher photo check
      // (2026-10-16): src/lib/teachers/photo-verdict.ts — the photo re-encoded ≤768 px JPEG without metadata, three facts
      // (photograph / faceVisible / onlyYoungChildren); only the verdict is cached (kv, ≤180 days); asks, refusals and
      // admin overrides are audit rows (teacher.photo.ask / .refused / .override). · Teacher About-text rewrite, "Improve
      // with AI" (owner 2026-10-21; deploy planned 2026-10-22): api/teachers/me/bio-rewrite/route.ts →
      // src/lib/teachers/bio-context.ts teacherBioRequest — the form's answers normalised as a save keeps them and read
      // field by field into English "Label: value" lines, plus the About text as written minus every sentence with
      // contact details (publishableBio with contactIn); never the name field, phone, email, photo, video, CV, expected
      // salary, start month, cover lessons or a consent (its header) → src/lib/teachers/bio-ai.ts (getGeminiVertex only:
      // GEMINI_MODEL hedged, then IMPORT_MODEL_FALLBACK). The suggestion goes back to the form; the route stores no text.
      // The consent record first (teacher.bio.consent — src/lib/teachers/bio-notice.ts TEACHER_BIO_NOTICE_VERSION, the
      // notice hash, counts only), the outcome after (teacher.bio.result); both in the account export. Google's terms as
      // for the CV reading. · The CV clause: required for a new profile 2026-10-22..25, optional to publish AND to keep since
      // the 2026-10-25 deploy (owner: "publish before video/CV" 2026-10-22, "Allow removal" 2026-10-25) — replaced or removed at any
      // time (POST / DELETE api/teachers/me/cv), deleted with the profile (publish.ts tombstones cvPath).
      // ⛔ CLAUDE FIRST SINCE 2026-11-26 (owner: "replace all gemini models in app with claude" → "gemini fallback"; privacy "Update
      // now, no notice"): every getGemini() / getGeminiVertex() caller above reaches Anthropic's Claude first (Sonnet, or Opus
      // for the photo checks' second opinion) and Gemini only when Claude
      // errors, refuses or cannot read the input (src/lib/ai/claude-first.ts). Vertex AI SEARCH is not a model and stays
      // Google's alone (vertex-search.ts) — hence the row's last sentence. Anthropic's terms (privacy.claude.com, read
      // 2026-11-26): no training on commercial API data; deleted within 30 days, up to 2 years when its trust-and-safety checks
      // flag a request. The label keeps the substring 'Anthropic (Claude)' the lead pipeline's gate greps for (row below).
      { en: 'Anthropic (Claude), with Google (Vertex AI, Gemini) as backup', vi: 'Anthropic (Claude), dự phòng là Google (Vertex AI, Gemini)' },
      { en: 'Outside Vietnam (Anthropic in the United States; Google’s global endpoint)', vi: 'Ngoài Việt Nam (Anthropic tại Hoa Kỳ; điểm truy cập toàn cầu của Google)' },
      { en: 'Anthropic’s Claude receives each of the following first; Google’s Gemini receives it instead only when Claude cannot answer (an error, a refusal or an input Claude cannot read). Listing photos and text sent for AI features and automated moderation; what you type to the AI assistant; a photo you choose to search by; text you ask us to rephrase; and, when our team reviews a report or a dispute and asks the AI for a suggestion, that case: the report, any reply and appeal, the statements and messages in the dispute case, the last 40 messages of the conversation between the two parties, the listing concerned, each party’s display name, trust score, account age and record of past reports, and up to 4 photos (evidence from the dispute, appeal proof or listing photos) — not the email address or phone number of either account. And, only when you choose “Fill it in from my CV” in the teacher profile form, the CV you choose — for a Word file, the text your browser reads from it — which the AI reads in full; we never keep its text (a PDF is kept only as the private CV attached to your profile, which you can replace or remove at any time and which is deleted with your profile), neither Anthropic nor Google uses it to train its AI, Anthropic deletes it within 30 days (up to 2 years if its automated checks flag a request as misuse), and Google may hold it briefly to answer, and for up to 90 days if its automated checks flag a request as misuse. And the profile photo you choose for a teacher profile — and, once, the photos already on teacher profiles — to check that it is a real photo showing a face — on the same terms. And, only when you tap “Improve with AI” under “About you” in the teacher profile form, to suggest a better About text: the About text as you wrote it, without any sentence where we find contact details, and your answers in that form (the subjects and languages you teach, age groups, years of experience, the teaching jobs you list with their role, employer, city and dates, degree, certificates, nationality, English level, other languages, where you live, where you can teach or would move, the work you want and your headline) — never the name or phone number fields of the form (a name you write in the About text goes with it), your email address, photo, video, CV, expected salary, start date, cover lessons or any consent — on the same terms. And, only when OpenAI is unavailable or cannot answer in time, what eno’s voice guide would have sent to OpenAI (see OpenAI). Search goes to Google alone (Vertex AI Search): where AI search is switched on, public listing details and the words you search for.', vi: 'Claude của Anthropic nhận từng dữ liệu dưới đây trước; Gemini của Google chỉ nhận thay khi Claude không trả lời được (lỗi, từ chối, hoặc dữ liệu Claude không đọc được). Ảnh và nội dung tin đăng được gửi cho các tính năng AI và kiểm duyệt tự động; nội dung bạn nhập cho trợ lý AI; ảnh bạn chọn để tìm kiếm bằng hình ảnh; văn bản bạn nhờ chúng tôi viết lại; và, khi đội ngũ của chúng tôi xem xét một báo cáo hoặc tranh chấp và nhờ AI gợi ý, hồ sơ vụ việc đó: nội dung báo cáo, phản hồi và khiếu nại đối với quyết định (nếu có), các lời trình bày và tin nhắn trong hồ sơ tranh chấp, 40 tin nhắn gần nhất trong cuộc trò chuyện giữa hai bên, tin đăng liên quan, tên hiển thị, điểm uy tín, thời gian sử dụng tài khoản và lịch sử báo cáo của mỗi bên, cùng tối đa 4 ảnh (ảnh bằng chứng trong tranh chấp, ảnh kèm khiếu nại hoặc ảnh tin đăng) — không kèm địa chỉ email hay số điện thoại của tài khoản nào. Và, chỉ khi bạn chọn “Điền tự động từ CV của tôi” trong biểu mẫu hồ sơ giáo viên, CV bạn chọn — với tệp Word, phần văn bản do trình duyệt của bạn đọc từ tệp — được AI đọc toàn bộ; chúng tôi không bao giờ lưu nội dung của tệp (tệp PDF chỉ được lưu dưới dạng CV riêng tư đính kèm hồ sơ của bạn, bạn có thể thay hoặc gỡ tệp bất cứ lúc nào, và tệp bị xóa cùng hồ sơ), cả Anthropic lẫn Google đều không dùng tệp để huấn luyện AI, Anthropic xóa tệp trong vòng 30 ngày (tối đa 2 năm nếu hệ thống tự động của Anthropic đánh dấu yêu cầu là lạm dụng), và Google có thể giữ tệp trong thời gian ngắn để trả kết quả, và tối đa 90 ngày nếu hệ thống tự động của Google đánh dấu yêu cầu là lạm dụng. Và ảnh hồ sơ bạn chọn cho hồ sơ giáo viên — cùng, một lần, các ảnh đã có trên hồ sơ giáo viên — để kiểm tra đó là ảnh thật có khuôn mặt — với cùng các điều kiện trên. Và, chỉ khi bạn bấm “Cải thiện bằng AI” dưới mục “Giới thiệu” trong biểu mẫu hồ sơ giáo viên, để gợi ý một phần giới thiệu tốt hơn: phần giới thiệu đúng như bạn đã viết, bỏ những câu chúng tôi phát hiện có thông tin liên hệ, cùng các câu trả lời của bạn trong biểu mẫu đó (môn và ngôn ngữ bạn dạy, độ tuổi học viên, số năm kinh nghiệm, các công việc giảng dạy bạn liệt kê cùng vị trí, nơi làm việc, thành phố và thời gian, bằng cấp, chứng chỉ, quốc tịch, trình độ tiếng Anh, các ngôn ngữ khác, nơi bạn sống, nơi bạn có thể dạy hoặc sẵn sàng chuyển đến, loại công việc bạn muốn và tiêu đề) — không bao giờ gồm mục họ tên hay số điện thoại của biểu mẫu (tên bạn tự viết trong phần giới thiệu được gửi cùng phần đó), địa chỉ email, ảnh, video, CV, mức lương mong muốn, ngày có thể bắt đầu, thông tin dạy thay hay bất kỳ sự đồng ý nào — với cùng các điều kiện trên. Và, chỉ khi OpenAI không khả dụng hoặc không trả lời kịp, những gì trợ lý giọng nói của eno lẽ ra đã gửi cho OpenAI (xem OpenAI). Tìm kiếm chỉ được gửi đến Google (Vertex AI Search): khi tìm kiếm bằng AI được bật, thông tin công khai của tin đăng và từ khóa bạn tìm kiếm.' },
      { en: 'Describing and classifying listings, checking them for prohibited goods, search, search by photo, writing help, the shopping assistant, filling in a teacher profile from a CV you choose, checking that a teacher’s profile photo is a real photo showing a face, improving a teacher’s “About you” text when they ask, and suggesting an outcome to our team when it reviews a report or dispute (a member of our team decides); and answering for eno’s voice guide when OpenAI is unavailable or cannot answer in time.', vi: 'Mô tả và phân loại tin đăng, kiểm tra hàng hóa bị cấm, tìm kiếm, tìm kiếm bằng hình ảnh, hỗ trợ viết nội dung, trợ lý mua sắm, điền hồ sơ giáo viên từ CV bạn chọn, kiểm tra ảnh hồ sơ giáo viên là ảnh thật có khuôn mặt, cải thiện phần “Giới thiệu” của giáo viên khi giáo viên yêu cầu, và gợi ý hướng xử lý cho đội ngũ của chúng tôi khi xem xét báo cáo hoặc tranh chấp (một nhân viên của chúng tôi đưa ra quyết định); và trả lời thay cho trợ lý giọng nói của eno khi OpenAI không khả dụng hoặc không trả lời kịp.' },
    ],
    [
      // THE LISTING GUARD (owner, 2026-11-22: "add a proper jev guardrail …") — src/lib/listing-guard.ts jevState: category,
      // listing type, title, price, district and the first 500 characters of the description, on a new listing and on an edit
      // of its words, price or type; never a photo, the contact name or phone, or any account field. TypeSafe's Jev model
      // (api.typesafe.ai) answers two yes/no questions as probabilities; nothing is stored by us beyond the day's call count.
      // Official partners, teachers and the owner's protected stores are never sent (photoCheckExemptFor).
      { en: 'TypeSafe AI (its Jev model)', vi: 'TypeSafe AI (mô hình Jev)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'When you post a listing, or change its words, price or type: its category and type, title, price, area and the first 500 characters of its description. Never its photos, and never your account details (the name, phone number or email address of your account). For job messages to teachers: the words of a teaching-job post we found in a Facebook group or our team forwarded, with digits, links and email addresses taken out automatically (a name written in the post may remain); never a teacher’s profile.', vi: 'Khi bạn đăng tin, hoặc sửa nội dung, giá hay loại tin: danh mục và loại tin, tiêu đề, giá, khu vực và 500 ký tự đầu của phần mô tả. Không bao giờ gửi ảnh, và không bao giờ gửi thông tin tài khoản của bạn (tên, số điện thoại hay email của tài khoản). Với tin nhắn việc làm cho giáo viên: nội dung tin tuyển người dạy mà chúng tôi tìm thấy trong nhóm Facebook hoặc do đội ngũ của chúng tôi chuyển đến, sau khi hệ thống tự động bỏ các chữ số, đường link và địa chỉ email (tên người được viết trong tin có thể vẫn còn); không bao giờ gửi hồ sơ của giáo viên.' },
      { en: 'Checking that a listing offers something for sale, rent or hire at a real price, rather than advertising a business or an event; and that a job post really offers teaching work before we message teachers about it.', vi: 'Kiểm tra tin đăng là một món đồ, chỗ ở hay dịch vụ được bán, cho thuê với giá thật, chứ không phải quảng cáo cho cửa hàng hay sự kiện; và kiểm tra một tin tuyển dụng thực sự tuyển người dạy trước khi chúng tôi nhắn cho giáo viên.' },
    ],
    [
      // THE VOICE GUIDE (owner, 2026-10-28: "processor not important add to privacy" — its window no longer names them; this
      // does). The turn's brain is OpenAI (src/lib/classroom/llm-openai.ts streamJson, called by src/lib/concierge/brain.ts):
      // the words heard, the window's own last turns (concierge-frame.tsx HISTORY_ITEMS) and the PAGE summary (path,
      // filters, count, up to ten cards — page-state.ts); no account field. Gemini on Vertex only when OpenAI has not answered
      // in time (brain.ts — the Google row). Nothing is stored (turn.ts: not the words, the history or the audio).
      // IMPORT FROM FACEBOOK (src/lib/fb-import/luna.ts, store:false): each listing's text and first photo. Gemini on Vertex when Luna fails (sort.ts: the Google row).
      { en: 'OpenAI', vi: 'OpenAI' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'When you talk to eno’s voice guide: the words it heard, your last few turns with it, and a summary of the eno.vn page you are on (its filters and the listings shown). Never the name, email address or phone number of your account, and never a recording. When you import from Facebook: the text and first photo of each listing.', vi: 'Khi bạn nói chuyện với trợ lý giọng nói của eno: những lời trợ lý nghe được, vài lượt trò chuyện gần nhất với trợ lý, và bản tóm tắt trang eno.vn bạn đang xem (bộ lọc và các tin đang hiển thị). Không bao giờ gồm họ tên, địa chỉ email hay số điện thoại trong tài khoản của bạn, và không bao giờ có bản ghi âm. Khi bạn nhập tin từ Facebook: nội dung và ảnh đầu tiên của từng tin.' },
      { en: 'Writing the voice guide’s answers and choosing what to open for you on eno.vn; sorting and describing a listing you import from Facebook.', vi: 'Soạn câu trả lời của trợ lý giọng nói và chọn nội dung cần mở cho bạn trên eno.vn; phân loại và mô tả tin bạn nhập từ Facebook.' },
    ],
    [
      // Soniox: the browser streams the microphone to stt-rt.soniox.com with a short-lived key (api/concierge/stt-token,
      // src/components/classroom/session/live-stt.ts); the guide's sentences become speech in src/lib/classroom/soniox-tts.ts.
      { en: 'Soniox', vi: 'Soniox' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only when you talk to eno’s voice guide: your voice, streamed while the guide is listening, to turn it into text, when our own speech server is busy or unavailable; and the guide’s answers, to speak them aloud. We keep no recording.', vi: 'Chỉ khi bạn nói chuyện với trợ lý giọng nói của eno: giọng nói của bạn, truyền trực tiếp trong lúc trợ lý đang nghe, để chuyển thành chữ, khi máy chủ giọng nói của chúng tôi bận hoặc không hoạt động; và câu trả lời của trợ lý, để đọc thành tiếng. Chúng tôi không lưu bản ghi âm.' },
      { en: 'Letting you talk to the voice guide, and letting it answer aloud.', vi: 'Giúp bạn nói chuyện với trợ lý giọng nói và để trợ lý trả lời bằng giọng nói.' },
    ],
    [
      // TEACHER JOB MATCHING (owner, 2026-10-08 — Claude Sonnet 5.6, never Gemini). THE SENDER: ~/eno-lead-pipeline
      // src/cli/teachersMatch.ts → src/claudeFallback.ts (the pinned judge path, run by the /teachers skill through the
      // owner's Claude subscription). WHAT IT GETS: eno.vn scripts/teachers-match.ts `export` — only teachers whose opt-in
      // carries the CURRENT AI notice (src/lib/teachers/profile.ts aiMatchConsented), the MatchTeacher fields of
      // src/lib/teachers/match-io.ts with the name's words taken out of the free text (stripNameWords), plus the public
      // job fields (MatchJob); no name, photo, video, phone, email or CV field is selected for it. WHAT COMES BACK:
      // TeacherJobMatch rows → the job-match emails (api/cron/teacher-match-emails) and, for staff-call opt-ins, the
      // staff's local list. ⛔ The pipeline's privacy gate requires this exact label, 'Anthropic (Claude)'.
      // The about text is the one the teacher SAVED: since 2026-10-22 it may be a suggestion from "Improve with AI"
      // (api/teachers/me/bio-rewrite — the Google row) that the teacher kept, hence "as the teacher saved them".
      // ⚖️ ON BY DEFAULT IN A NEW PROFILE'S FORM since 2026-10-25 (owner: "all toggles should be on by default" — "On by
      // default everywhere", an accepted risk, the dossier's [OWNER DECISION 2026-10-22]; teacher-form.tsx optInChoice): so
      // the row no longer says "who ask for" — it says "with job matches on" and names the default. An existing profile
      // keeps its own choice (never flipped). The staff purpose names the switch itself ("Our staff may call me" — the
      // label finish-step.tsx shows), not "where the teacher agreed".
      { en: 'Anthropic (Claude)', vi: 'Anthropic (Claude)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only for teachers with job matches on (by email, or through a call from our staff — in the form of a new teacher profile both are on by default, and a teacher can switch either off at any time): the headline and about text of the teacher profile as the teacher saved them, with the teacher’s own name taken out wherever we can detect it; the teacher’s nationality and whether they are a native speaker, the city they live in and the cities they can teach in (and whether online), subjects, age groups, job types, years of experience, degree, certificate types, expected salary and start date — together with the public details of teaching jobs. Never the name, photo, video, phone number, email address or CV fields of the profile.', vi: 'Chỉ với giáo viên đang bật gợi ý việc làm (qua email, hoặc qua cuộc gọi từ nhân viên của chúng tôi — trong biểu mẫu của hồ sơ giáo viên mới, cả hai mục đều được bật sẵn, và giáo viên có thể tắt từng mục bất cứ lúc nào): tiêu đề và phần giới thiệu trong hồ sơ giáo viên đúng như giáo viên đã lưu, trong đó tên của chính giáo viên được lược bỏ ở những chỗ chúng tôi nhận ra được; quốc tịch và việc giáo viên có phải người bản ngữ hay không, thành phố giáo viên đang sống và các thành phố giáo viên có thể dạy (và có dạy trực tuyến hay không), môn dạy, độ tuổi học viên, loại công việc, số năm kinh nghiệm, bằng cấp, loại chứng chỉ, mức lương mong muốn và ngày có thể bắt đầu — cùng thông tin công khai của các việc làm giảng dạy. Không bao giờ gồm các mục tên, ảnh, video, số điện thoại, địa chỉ email hay CV trong hồ sơ.' },
      { en: 'Comparing teacher profiles with teaching jobs, to suggest jobs to the teacher and, while the teacher’s “Our staff may call me” is on, to our staff.', vi: 'So sánh hồ sơ giáo viên với các việc làm giảng dạy, để gợi ý việc làm cho giáo viên và, khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” của giáo viên đang bật, cho nhân viên của chúng tôi.' },
    ],
    [
      // src/lib/google-identity.ts · next.config.ts gsiScript
      { en: 'Google (Sign in with Google)', vi: 'Google (Đăng nhập bằng Google)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only if you choose it: Google learns that you are signing in here, and sends us your name, email address and profile picture.', vi: 'Chỉ khi bạn chọn: Google biết bạn đang đăng nhập vào website này và gửi cho chúng tôi tên, địa chỉ email và ảnh hồ sơ của bạn.' },
      { en: 'Signing in.', vi: 'Đăng nhập.' },
    ],
    [
      // Sign in with Apple (2026-10-08, dated with this text — LAST_UPDATED below). What arrives: Apple's identity
      // token (sub, email, is_private_email — GoTrue's Apple provider and src/app/api/auth/apple/native/route.ts),
      // the name only on the FIRST authorization and only if shared (native-sign-in-plugin.ts AppleCredential;
      // written to the account by the native route's updateUser). What we keep: Apple's refresh token, AES-256-GCM
      // sealed (src/lib/auth/apple-siwa.ts, table apple_siwa_token — scripts/apple-siwa-ddl.mjs), used ONLY to
      // revoke at deletion (src/lib/core/account-erasure.ts, api/cron/apple-revocations — daily retries, 14 days
      // at most; TN3194). Private relay: mail to a privaterelay.appleid.com / private.icloud.com address passes
      // through Apple's relay (APPLE_RELAY_DOMAINS, src/lib/apple-signin.ts). Meta never receives an email hash for
      // these accounts (meta-capi.ts — see its row).
      { en: 'Apple (Sign in with Apple)', vi: 'Apple (Đăng nhập bằng Apple)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only if you choose it: Apple learns that you are signing in here, and sends us an identifier for your Apple Account, your email address — or, if you choose to hide it, a private relay address that forwards to it — and, the first time only and only if you share it, your name. We keep a sign-in token from Apple, stored encrypted, only so that when you delete your account we can ask Apple to end this site’s access to your Apple Account. Emails we send to a private relay address pass through Apple’s relay service on their way to you.', vi: 'Chỉ khi bạn chọn: Apple biết bạn đang đăng nhập vào website này và gửi cho chúng tôi mã định danh Tài khoản Apple của bạn, địa chỉ email của bạn — hoặc, nếu bạn chọn ẩn email, một địa chỉ chuyển tiếp riêng sẽ chuyển thư đến email đó — và, chỉ trong lần đầu và chỉ khi bạn chia sẻ, tên của bạn. Chúng tôi lưu một mã đăng nhập do Apple cấp, ở dạng mã hóa, chỉ để khi bạn xóa tài khoản, chúng tôi có thể yêu cầu Apple chấm dứt quyền truy cập của website này vào Tài khoản Apple của bạn. Email chúng tôi gửi tới địa chỉ chuyển tiếp riêng sẽ đi qua dịch vụ chuyển tiếp của Apple trước khi đến bạn.' },
      { en: 'Signing in, and ending this site’s access when you delete your account.', vi: 'Đăng nhập, và chấm dứt quyền truy cập của website khi bạn xóa tài khoản.' },
    ],
    [
      // Continue with Facebook (2026-10-16 — owner: "if needed add sign in with facebook"): GoTrue's facebook provider
      // (infra/vn-node/facebook-signin.md), dark until GoTrue has it on (src/lib/auth/facebook.ts). GoTrue asks for `email`
      // and the public profile and reads /me?fields=email,first_name,last_name,name,picture. Kept: GoTrue's identity row
      // (auth.identities — Facebook's app-scoped id, name, email, the picture link) and the account's email and name
      // (src/lib/profile.ts). Never kept: Facebook's access token (the auth.flow_state trigger from apply-facebook-signin.sh,
      // and auth/callback stripFacebookToken). The picture is never shown or copied (profile.ts providerAvatarUrl — the
      // link expires). No email from Facebook → no NEW account (the auth.identities trigger, since FACEBOOK_EMAIL_OPTIONAL went on for connected accounts, 2026-11-04). Never linked into
      // an existing account nor created for an operator's address by GoTrue (the auth.identities trigger; `facebook_linked`):
      // an account gains Facebook only by the person's own Connect, src/lib/auth/facebook-connect.ts (2026-11-04), which keeps
      // Facebook's address on the identity only when it is the account's (auth.eno_strip_facebook_identity_email). GoTrue's
      // AccountExists still merges it into raw_user_meta_data, so the copy promises it is not USED, not that it is not kept.
      { en: 'Meta (Continue with Facebook)', vi: 'Meta (Tiếp tục với Facebook)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only if you choose it: Facebook learns that you are signing in or connecting your account here, and sends us an identifier for your Facebook account that only this site uses, your name, your email address and a link to your Facebook profile picture. We keep these with your sign-in record — never Facebook’s access token — and we never show or copy your Facebook picture or post anything to Facebook. If Facebook has no email address for you, no new account is created: sign in with your email instead, and you can then connect Facebook to that account. Facebook is added to an account that already exists here only when you connect it yourself, in Settings › Privacy or by starting Import from Facebook; both ways in then work, you are told by email, and you can disconnect it in Settings › Privacy. If the email address Facebook has for you is not your account’s, we never use it to sign you in or to match you to another account. If you use Import from Facebook, we use your Facebook name and a fingerprint of your profile picture to find your own profile, read the listings on your Marketplace page with a Facebook account of ours, and keep them as drafts for 7 days; if you have no shop here yet, the one made when you publish takes your Facebook name; the listing’s text and one photo go to OpenAI’s AI — or, if it doesn’t answer, Anthropic’s Claude, with Google’s Gemini as backup — to sort them, read the price and write the description; nothing is published until you press Publish. You can remove eno from your Facebook settings (Apps and websites) at any time, and deleting your eno account deletes what Facebook sent us.', vi: 'Chỉ khi bạn chọn: Facebook biết bạn đang đăng nhập hoặc kết nối tài khoản tại website này và gửi cho chúng tôi một mã định danh tài khoản Facebook chỉ dùng riêng cho website này, tên, địa chỉ email và liên kết ảnh đại diện Facebook của bạn. Chúng tôi lưu các thông tin này trong hồ sơ đăng nhập của bạn — không bao giờ lưu mã truy cập của Facebook — và không bao giờ hiển thị hay sao chép ảnh Facebook của bạn, hay đăng gì lên Facebook. Nếu Facebook không có địa chỉ email của bạn, tài khoản mới sẽ không được tạo: hãy đăng nhập bằng email, sau đó bạn có thể kết nối Facebook với tài khoản đó. Facebook chỉ được thêm vào một tài khoản đã có ở đây khi chính bạn kết nối, trong Cài đặt › Quyền riêng tư hoặc khi bắt đầu Nhập từ Facebook; sau đó cả hai cách đăng nhập đều dùng được, bạn được thông báo qua email và có thể ngắt kết nối trong Cài đặt › Quyền riêng tư. Nếu địa chỉ email Facebook có không phải là email tài khoản của bạn, chúng tôi không bao giờ dùng địa chỉ đó để đăng nhập cho bạn hay để ghép bạn với một tài khoản khác. Nếu bạn dùng Nhập từ Facebook, chúng tôi dùng tên Facebook và một dấu vân tay của ảnh đại diện để tìm đúng trang cá nhân của bạn, đọc các tin trên trang Marketplace của bạn bằng một tài khoản Facebook của chúng tôi và giữ chúng ở dạng bản nháp trong 7 ngày; nếu bạn chưa có cửa hàng ở đây, cửa hàng được tạo khi bạn đăng tin sẽ lấy tên Facebook của bạn; nội dung tin và một ảnh được gửi đến AI của OpenAI — hoặc, nếu OpenAI không phản hồi, AI Claude của Anthropic, dự phòng là Gemini của Google — để phân loại, đọc giá và viết mô tả; không có gì được đăng cho đến khi bạn nhấn Đăng. Bạn có thể gỡ eno khỏi phần cài đặt Facebook (Ứng dụng và trang web) bất cứ lúc nào, và việc xóa tài khoản eno sẽ xóa những gì Facebook đã gửi cho chúng tôi.' },
      { en: 'Signing in. A new account made with Facebook takes its name and @handle from your Facebook name and its sign-in email from Facebook (you can change the name and handle in Settings).', vi: 'Đăng nhập. Tài khoản mới tạo bằng Facebook lấy tên và @tên người dùng từ tên Facebook của bạn và email đăng nhập từ Facebook (bạn có thể đổi tên và tên người dùng trong Cài đặt).' },
    ],
    [
      // src/lib/tax-lookup.ts:25 (server-side fetch, URL only, no headers) · called from
      // src/lib/core/seller.ts:130 when a business profile is saved with a tax code · operator: Casso,
      // a Vietnamese company (docs/business-verification-vn.md:213-216). ⚠️ Where its SERVERS run is not
      // recorded here, so the cell names only the operator and says the server location is unconfirmed.
      { en: 'VietQR (api.vietqr.io)', vi: 'VietQR (api.vietqr.io)' },
      { en: 'Operated by Casso, a Vietnamese company (we have not confirmed where its servers are)', vi: 'Do Casso, một doanh nghiệp Việt Nam, vận hành (chúng tôi chưa xác nhận nơi đặt máy chủ)' },
      { en: 'Only if you enter a business tax code: that tax code, sent by our server without your account or your IP address.', vi: 'Chỉ khi bạn nhập mã số thuế doanh nghiệp: mã số thuế đó, do máy chủ của chúng tôi gửi, không kèm tài khoản hay địa chỉ IP của bạn.' },
      { en: 'Checking that the business is registered and active.', vi: 'Kiểm tra doanh nghiệp đã đăng ký và đang hoạt động.' },
    ],
    [
      // src/app/api/reverse-geocode/route.ts:38 (Google, only when a key is set), :74 (Nominatim) —
      // called from OUR server with lat/lng (and the page language) only. Callers: the address pickers
      // (post-wizard, business profile, chat location) AND the area filter's "Use my current location"
      // (src/components/marketplace/area-filter.tsx:206 fetch, :434 shows the resolved address). 2026-11-07: AND an address the seller types in Import from
      // Facebook's location picker (src/app/api/geocode/search/route.ts, Nominatim only, on Enter; import-location-picker.tsx).
      { en: 'Google Maps geocoding, or OpenStreetMap (Nominatim)', vi: 'Google Maps (chuyển đổi tọa độ) hoặc OpenStreetMap (Nominatim)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Map coordinates, or an address or place name to look up (one you type, or the ward or area chosen for your listings) — sent by our server, without your account or your IP address — when you use your location or look up a place to fill in a location, or to show the area you searched near.', vi: 'Tọa độ bản đồ, hoặc địa chỉ hay tên địa điểm cần tìm (do bạn nhập, hoặc phường hay khu vực được chọn cho tin của bạn) — do máy chủ của chúng tôi gửi, không kèm tài khoản hay địa chỉ IP của bạn — khi bạn dùng vị trí của mình hoặc tìm một địa điểm để điền vị trí, hoặc để hiển thị khu vực bạn đang tìm kiếm xung quanh.' },
      { en: 'Turning a location into an address, and an address into a location.', vi: 'Chuyển vị trí thành địa chỉ, và địa chỉ thành vị trí.' },
    ],
    [
      // src/lib/basemap.ts:30 (tiles load in the visitor's browser)
      { en: 'CARTO', vi: 'CARTO' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'When a map is shown, your browser loads the map images from CARTO, which sees your IP address and the area of the map.', vi: 'Khi bản đồ được hiển thị, trình duyệt của bạn tải hình ảnh bản đồ từ CARTO; CARTO thấy địa chỉ IP của bạn và khu vực bản đồ.' },
      { en: 'Showing maps.', vi: 'Hiển thị bản đồ.' },
    ],
    [
      // src/lib/mail.ts:1-17 · src/app/api/auth/email-link/route.ts:206 · cron/digest-daily
      { en: 'Resend', vi: 'Resend' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Your email address and the content of each email we send you: sign-in links and codes, notifications and digests.', vi: 'Địa chỉ email của bạn và nội dung từng email chúng tôi gửi bạn: đường dẫn và mã đăng nhập, thông báo và bản tin tổng hợp.' },
      { en: 'Sending email.', vi: 'Gửi email.' },
    ],
    [
      // src/lib/otp-channels.ts:84 (Telegram Gateway), :119 (WhatsApp) · src/lib/zalo-zns.ts:213
      // (business.openapi.zalo.me). ⛔ NO "Zalo: Vietnam": where Zalo's SERVERS run is not recorded
      // anywhere in the repo. Like the VietQR row, the cell names the OPERATOR's country only — say
      // where the data is processed when VNG confirms it.
      { en: 'Telegram, Meta (WhatsApp) or VNG (Zalo)', vi: 'Telegram, Meta (WhatsApp) hoặc VNG (Zalo)' },
      { en: 'Telegram and Meta: outside Vietnam. Zalo: operated by VNG, a Vietnamese company.', vi: 'Telegram và Meta: ngoài Việt Nam. Zalo: do VNG, một doanh nghiệp Việt Nam, vận hành.' },
      { en: 'Your phone number and the one-time code, when you sign in with your phone.', vi: 'Số điện thoại và mã dùng một lần, khi bạn đăng nhập bằng số điện thoại.' },
      { en: 'Delivering sign-in codes.', vi: 'Gửi mã đăng nhập.' },
    ],
    [
      // src/lib/whatsapp.ts:4-10 · src/lib/whatsapp-bridge.ts
      { en: 'Meta (WhatsApp Business)', vi: 'Meta (WhatsApp Business)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Your phone number and the messages you exchange with our support team over WhatsApp.', vi: 'Số điện thoại và các tin nhắn bạn trao đổi với bộ phận hỗ trợ của chúng tôi qua WhatsApp.' },
      { en: 'Support conversations over WhatsApp.', vi: 'Trao đổi hỗ trợ qua WhatsApp.' },
    ],
    [
      // src/lib/push.ts (Web Push) · src/lib/native-push.ts:63 (FCM), :91 (APNs)
      { en: 'Push-notification services (your browser’s, Google Firebase, Apple)', vi: 'Dịch vụ thông báo đẩy (của trình duyệt, Google Firebase, Apple)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Only if you turn notifications on: a device address and the text of each notification.', vi: 'Chỉ khi bạn bật thông báo: địa chỉ thiết bị và nội dung từng thông báo.' },
      { en: 'Delivering notifications.', vi: 'Gửi thông báo.' },
    ],
    [
      // TWO POSTERS, EVERY CHANNEL ENV-GATED (dormant until its credentials are set):
      // · at publish — src/lib/syndicate.ts:113-114: Telegram channel + Facebook Page
      // · daily cron (marketplace only, api/cron/social-daily/route.ts:26) — src/lib/social/channels.ts:
      //   Facebook :30, LinkedIn :53, Instagram :85, Threads :105, Reddit :137 (CHANNELS :163-169);
      //   listings up to 120 days old (social/daily.ts MAX_AGE_DAYS), so "a recent listing", not "new".
      // · what goes out — social/caption.ts:61-69 (category + area opener, title, price, area, link) and
      //   the cover photo; syndicate.ts:38-47 the same without the opener.
      // ⚠️ Which are LIVE is env state, not code: channels.ts:29 says only the Facebook Page is, and
      // social-daily/route.ts:21 that four of the five daily channels await app approval. The row lists
      // every channel the code can post to, under "where a channel is switched on".
      { en: 'Facebook, Instagram, Threads, LinkedIn, Reddit and Telegram (our own pages and channels)', vi: 'Facebook, Instagram, Threads, LinkedIn, Reddit và Telegram (trang và kênh của chính chúng tôi)' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'Where a channel is switched on: a recent listing’s title, category, price, area, photo and link — content already published on this site.', vi: 'Khi kênh được bật: tiêu đề, danh mục, giá, khu vực, ảnh và đường dẫn của một tin đăng gần đây — nội dung đã được công khai trên website.' },
      { en: 'Sharing new listings on our social channels.', vi: 'Chia sẻ tin đăng mới trên các kênh mạng xã hội của chúng tôi.' },
    ],
    [
      // src/lib/affiliate-deeplink.ts (a plain link the visitor clicks; no account data is added)
      { en: 'Linked shops and affiliate networks (for example AccessTrade)', vi: 'Cửa hàng liên kết và mạng tiếp thị liên kết (ví dụ AccessTrade)' },
      { en: 'Where that shop or network operates', vi: 'Nơi cửa hàng hoặc mạng đó hoạt động' },
      { en: 'Only what your browser sends when you choose to open their link: your visit, and the cookies they set under their own policies. We add none of your account data.', vi: 'Chỉ những gì trình duyệt của bạn gửi khi bạn chọn mở đường dẫn của họ: lượt truy cập, và cookie họ đặt theo chính sách của họ. Chúng tôi không gửi kèm dữ liệu tài khoản nào của bạn.' },
      { en: 'Buying from a linked shop.', vi: 'Mua hàng tại cửa hàng liên kết.' },
    ],
    [
      // src/components/marketplace/analytics-tags.tsx (GA loads only with consent `a`)
      { en: 'Google (Google Analytics) — only if you switch on Analytics', vi: 'Google (Google Analytics) — chỉ khi bạn bật Phân tích' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'The pages you visit and actions on them, a browser identifier, your IP address and browser details.', vi: 'Các trang bạn xem và thao tác trên đó, mã định danh trình duyệt, địa chỉ IP và thông tin trình duyệt.' },
      { en: 'Measuring how the site is used.', vi: 'Đo lường cách website được sử dụng.' },
    ],
    [
      // src/lib/clarity.ts (loaded by analytics-tags.tsx only with consent `a` given to a card that names it; stopped on
      // private pages; ad_Storage always denied) · Clarity Terms of Use §4.4(b)/(c): independent controller, statement link
      { en: 'Microsoft (Microsoft Clarity) — only if you switch on Analytics', vi: 'Microsoft (Microsoft Clarity) — chỉ khi bạn bật Phân tích' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'How our public pages are used — which page (its address and title), and clicks, taps, scrolling and mouse movement over its layout, with all text on the page and in forms hidden — a browser identifier, your IP address and browser and device details. Microsoft receives it as an independent controller and may also use it for its own purposes, as the Microsoft Privacy Statement describes: https://privacy.microsoft.com/privacystatement', vi: 'Cách các trang công khai của chúng tôi được sử dụng — trang nào (địa chỉ và tiêu đề trang), cùng các lần nhấp, chạm, cuộn và di chuyển chuột trên bố cục trang, toàn bộ chữ trên trang và trong biểu mẫu đều được ẩn — mã định danh trình duyệt, địa chỉ IP và thông tin trình duyệt, thiết bị. Microsoft nhận dữ liệu này với tư cách bên kiểm soát dữ liệu độc lập và cũng có thể dùng cho mục đích riêng của mình, như Tuyên bố về quyền riêng tư của Microsoft mô tả: https://privacy.microsoft.com/privacystatement' },
      { en: 'Measuring how the site is used: heatmaps and replays of visits.', vi: 'Đo lường cách website được sử dụng: bản đồ nhiệt và bản phát lại lượt truy cập.' },
    ],
    [
      // src/lib/meta-capi.ts:112-114 (no-op unless configured AND serverConsent().d) · user_data
      // :59-68 — em/ph/external_id SHA-256, client_ip_address, client_user_agent, fbp/fbc RAW from the
      // request cookies (:81-89) · event_source_url = the Referer (:122). Call sites and custom_data:
      // api/track/view/route.ts:49-58 ViewContent (listing id, price, currency) · api/listings/[id]/
      // contact/route.ts:187-190 Contact (listing id; email, phone, account id) · lib/core/listings.ts
      // :1138-1144 Lead (listing id, category, price; seller phone + id) · api/teachers/me/route.ts PUT
      // Lead for a NEW teacher profile left public — it is a listing posted, and the row says so in words
      // (2026-10-11: a teacher does not read "profile" as "listing" — second opinion) (listing id, category,
      // value 0; email, phone, account id; the join page's address, named — never read with its query) ·
      // api/profile/account-type/
      // route.ts:234-242 CompleteRegistration (account type; first-visit source/medium/campaign ONLY when
      // `a` is on too — :206). Nothing on the site sets _fbp/_fbc (no pixel loads; next.config.ts CSP),
      // so they are sent only if the browser already holds them.
      // ⚠️ The services edition has ONE MORE call site (InitiateCheckout). It cannot be named in this shared
      // row (edition boundary), so it is disclosed in PRIVACY_SERVICES_RECIPIENTS — see the note there.
      { en: 'Meta (Conversions API) — only if you switch on Advertising', vi: 'Meta (Conversions API) — chỉ khi bạn bật Quảng cáo' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      // D14 (2026-10-08): no `em` for an Apple-linked account or a private relay address (meta-capi.ts userDataPayload).
      { en: 'Actions such as viewing a listing, contacting a seller, posting a listing (including publishing a teacher profile) and signing up, with the listing involved (its identifier and, when you view or post one, its price; when you post, its category); the address of the page you were on; at sign-up, the type of account you chose and — only if Analytics is on as well — the link or campaign that first brought you here; your email address, phone number and account identifier, each scrambled (hashed) first — never your email address if you use Sign in with Apple, or if it is an Apple private relay address; your IP address and browser details; and Meta’s own browser cookies (_fbp, _fbc), if your browser already holds them.', vi: 'Các hành động như xem tin đăng, liên hệ người bán, đăng tin (kể cả đăng hồ sơ giáo viên) và đăng ký, kèm thông tin về tin đăng liên quan (mã tin đăng và, khi bạn xem hoặc đăng tin, giá của tin; khi bạn đăng tin, danh mục của tin); địa chỉ trang bạn đang xem; khi đăng ký, loại tài khoản bạn chọn và — chỉ khi Phân tích cũng được bật — đường dẫn hoặc chiến dịch đã đưa bạn đến đây lần đầu; email, số điện thoại và mã tài khoản của bạn, mỗi thông tin đều được xáo trộn (băm) trước — không bao giờ gửi email của bạn nếu bạn dùng Đăng nhập bằng Apple, hoặc nếu đó là địa chỉ chuyển tiếp riêng của Apple; địa chỉ IP và thông tin trình duyệt; và cookie trình duyệt của chính Meta (_fbp, _fbc), nếu trình duyệt của bạn đã có sẵn.' },
      { en: 'Measuring our advertising.', vi: 'Đo lường hiệu quả quảng cáo của chúng tôi.' },
    ],
    [
      // src/lib/tiktok-events.ts (no-op unless configured AND tiktokConsent: Advertising on, answered on or after
      // TIKTOK_NAMED_FROM_S — src/lib/tiktok-consent.ts — AND the caller attests the consent RECORD of that answer names
      // TikTok: tiktok-consent-record.ts, TIKTOK_COPY_VERSION) · ONE call site: api/teachers/me/route.ts PUT, the first
      // save of a public teacher profile → CompleteRegistration: user { email / phone / external_id SHA-256 (no email
      // for an Apple-linked account or a relay address — D14), ip, user_agent } · page.url = the join page, named ·
      // properties: the listing id and its category. No pixel, no cookie, and no click id (not carried in this release).
      { en: 'TikTok (Events API) — only if you switch on Advertising', vi: 'TikTok (Events API) — chỉ khi bạn bật Quảng cáo' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'That you published a teacher profile, with the listing involved (its identifier and category) and the address of the sign-up page; your email address, phone number and account identifier, each scrambled (hashed) first — never your email address if you use Sign in with Apple or Continue with Facebook, or if it is an Apple private relay address; and your IP address and browser details. Only for an Advertising choice made on or after 13 October 2026, the first full day our consent question named TikTok.', vi: 'Việc bạn đã đăng hồ sơ giáo viên, kèm thông tin về tin đăng liên quan (mã tin đăng và danh mục) và địa chỉ trang đăng ký; email, số điện thoại và mã tài khoản của bạn, mỗi thông tin đều được xáo trộn (băm) trước — không bao giờ gửi email của bạn nếu bạn dùng Đăng nhập bằng Apple hoặc Tiếp tục với Facebook, hoặc nếu đó là địa chỉ chuyển tiếp riêng của Apple; và địa chỉ IP cùng thông tin trình duyệt. Chỉ áp dụng với lựa chọn Quảng cáo được thực hiện từ ngày 13 tháng 10 năm 2026, ngày trọn vẹn đầu tiên câu hỏi xin đồng ý của chúng tôi nêu tên TikTok.' },
      { en: 'Measuring our advertising.', vi: 'Đo lường hiệu quả quảng cáo của chúng tôi.' },
    ],
    [
      // Google AdSense — EVERY WEBSITE VISITOR since 2026-11-30 (owner: "no need to ask just serve everyone"; the Quy chế's
      // version 9): src/lib/adsense.ts (the tag, the slots, ADSENSE_COPY_VERSION — personalised only for an Advertising answer
      // given to a card that names AdSense; ADSENSE_COOKIES), src/lib/consent.ts hasAdsenseConsent, adsense-slot.tsx
      // (`requestNonPersonalizedAds = 1` for everyone else). The
      // browser asks Google itself: the request carries the page address (a search's words with it), the IP, the browser and
      // Google's cookies; our server sends Google nothing. "Limited ads": Google's own choice for EEA/UK/CH traffic without a
      // TCF consent string — eno runs no TCF CMP. (Version 8's consent-only row is in git, f328801a1.)
      // ⛔ AND THE APPS since the Quy chế's version 10 (owner, 2026-11-30: "ios and android apps next they should show ads too" →
      // "Same slots as website", "No prompt, non-personalised"): iOS 1.4 and Android 1.0.6 carry Google's Mobile Ads SDK and
      // register their main web view with Google's WebView API for Ads (src/lib/adsense.ts appShowsAds — `EnoAds/1`); the
      // apps force Advertising off (src/lib/consent.ts isNativeContext), so their ads are always non-personalised; no ATT prompt,
      // so never the IDFA; on Android the SDK reads the advertising ID. What Google receives there is the SDK's own disclosure
      // for those purposes ("among them": Android may send further device ids, such as the app set ID). Older builds, page sheets
      // and the in-app browser keep the box empty (adsense-slot.tsx). Version 9's website-only row is in git, 219244041.
      // ⛔ "COMES NEAR YOUR SCREEN" since the Quy chế's version 11 (2026-11-30): the slots load lazily (adsense-slot.tsx whenNear —
      // IntersectionObserver, about one screen ahead), so a page whose ad space is never scrolled near asks Google for nothing.
      // The feeds' places themselves (native units, a card per ten listings) are the Quy chế's and /advertising-policy's;
      // this row names none, so only the trigger moved.
      { en: 'Google (Google AdSense) — every visitor of the website and of the eno apps', vi: 'Google (Google AdSense) — mọi người truy cập website và người dùng ứng dụng eno' },
      { en: 'Outside Vietnam', vi: 'Ngoài Việt Nam' },
      { en: 'For every visitor of the website and of the eno apps (iOS app version 1.4 and Android app version 1.0.6 onwards), whatever they choose in the cookie settings. On the website: when an ad space on a page comes near your screen, your browser requests the ads from Google, which receives your IP address, your browser and device details, the address of the page (including any search words in it) and its own cookie identifiers — for example __gads, __gpi and __eoi, which Google may set and read for this site, and cookies on Google’s own domains. Unless you switched on Advertising in answer to the cookie notice that names Google AdSense, we ask Google for non-personalised ads only, and Google uses this data to show them, to prevent fraud and invalid traffic, to limit how often an ad is shown and for aggregated reporting; in the EEA, the UK and Switzerland Google itself may serve only limited ads. With that choice, Google may also use it to personalise the ads you see. In the eno apps, the same places show Google’s ads through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), always non-personalised: Google receives your IP address (and an approximate location derived from it), your device and operating-system details, the app’s name and version, the address of the page, your interactions with the ads, diagnostic data and device identifiers — on Android, among them your phone’s advertising ID, which you can reset or delete in your phone’s settings; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA), because the app never asks for tracking permission — and uses this data to show the ads, to prevent fraud and invalid traffic, to limit how often an ad is shown and for aggregated reporting. Earlier app versions, and pages the apps open in a separate sheet or in their in-app browser, show no Google ads. Google may also use the data for its own purposes, as Google’s Privacy Policy describes (https://policies.google.com/privacy; how Google uses information from sites that use its services: https://policies.google.com/technologies/partner-sites). We send Google nothing from your account.', vi: 'Với mọi người truy cập website và người dùng ứng dụng eno (từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android), bất kể lựa chọn trong phần cài đặt cookie. Trên website: khi một vị trí quảng cáo trên trang đến gần màn hình của bạn, trình duyệt của bạn yêu cầu quảng cáo từ Google; Google nhận địa chỉ IP, thông tin trình duyệt và thiết bị của bạn, địa chỉ của trang (kể cả từ khóa tìm kiếm có trong địa chỉ) và các mã định danh cookie của chính Google — ví dụ __gads, __gpi và __eoi mà Google có thể đặt và đọc cho website này, cùng cookie trên các tên miền của chính Google. Trừ khi bạn đã bật Quảng cáo theo thông báo cookie có nêu tên Google AdSense, chúng tôi chỉ yêu cầu Google hiển thị quảng cáo không được cá nhân hóa, và Google dùng dữ liệu này để hiển thị quảng cáo, ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp; tại Khu vực Kinh tế châu Âu, Vương quốc Anh và Thụy Sĩ, chính Google có thể chỉ hiển thị quảng cáo giới hạn. Nếu bạn đã bật Quảng cáo như vậy, Google cũng có thể dùng dữ liệu này để cá nhân hóa quảng cáo bạn thấy. Trong ứng dụng eno, cùng các vị trí đó hiển thị quảng cáo của Google qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google), luôn ở dạng không được cá nhân hóa: Google nhận địa chỉ IP của bạn (và vị trí gần đúng suy ra từ địa chỉ đó), thông tin thiết bị và hệ điều hành, tên và phiên bản ứng dụng, địa chỉ của trang, các tương tác của bạn với quảng cáo, dữ liệu chẩn đoán và mã định danh thiết bị — trên Android, trong đó có mã nhận dạng quảng cáo của điện thoại, mà bạn có thể đặt lại hoặc xóa trong phần cài đặt của điện thoại; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA), vì ứng dụng không bao giờ xin quyền theo dõi — và dùng dữ liệu này để hiển thị quảng cáo, ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp. Các phiên bản ứng dụng trước đó, và các trang mà ứng dụng mở trong một khung riêng hoặc trong trình duyệt tích hợp của ứng dụng, không hiển thị quảng cáo của Google. Google cũng có thể dùng dữ liệu này cho các mục đích riêng của Google, như chính sách về quyền riêng tư của Google mô tả (https://policies.google.com/privacy; cách Google sử dụng thông tin từ các website dùng dịch vụ của Google: https://policies.google.com/technologies/partner-sites). Chúng tôi không gửi cho Google bất kỳ dữ liệu nào từ tài khoản của bạn.' },
      { en: 'Showing ads from other advertisers on this site and in the eno apps, which helps pay for the service.', vi: 'Hiển thị quảng cáo của các bên quảng cáo khác trên website này và trong ứng dụng eno, góp phần chi trả cho dịch vụ.' },
    ],
  ],
}

/**
 * WHAT THIS SITE KEEPS ON YOUR DEVICE — every localStorage / sessionStorage / IndexedDB key and every
 * cookie the code writes, grouped (grep of src/, 2026-10-01). The "removed" column cites the constant.
 * Sign-out clears the per-account rows: src/lib/sign-out-storage.ts, held to these names by its test.
 */
const ON_DEVICE: Table = {
  caption: { en: 'What this site keeps on your device', vi: 'Những gì website lưu trên thiết bị của bạn' },
  head: [
    { en: 'Item', vi: 'Mục' },
    { en: 'What it holds', vi: 'Nội dung' },
    { en: 'When it is removed', vi: 'Khi nào bị xóa' },
  ],
  rows: [
    [
      // Supabase session cookies (sb-*) and the PKCE verifier cookies (auth-pkce.ts) · Sign in with Apple's native
      // nonce cookie eno_apple_nonce (api/auth/apple/nonce — HttpOnly, 10 minutes, spent by api/auth/apple/native).
      { en: 'Sign-in session (cookies)', vi: 'Phiên đăng nhập (cookie)' },
      { en: 'Proof that you are signed in, and short-lived cookies used while you sign in.', vi: 'Thông tin xác nhận bạn đang đăng nhập, và các cookie ngắn hạn dùng trong lúc đăng nhập.' },
      { en: 'When you sign out or the session expires; the sign-in cookies once sign-in completes or times out.', vi: 'Khi bạn đăng xuất hoặc phiên hết hạn; cookie đăng nhập khi việc đăng nhập hoàn tất hoặc hết hạn.' },
    ],
    [
      // consent.ts persist(): CONSENT_MAX_AGE_S = 12 months (consent-value.ts)
      { en: 'Cookie choice (eno-consent-v2)', vi: 'Lựa chọn cookie (eno-consent-v2)' },
      { en: 'Which of the three optional uses you allowed, when, and the random identifier its record is filed under.', vi: 'Bạn đã cho phép mục nào trong ba mục tùy chọn, vào thời điểm nào, và mã ngẫu nhiên dùng để lưu bản ghi lựa chọn đó.' },
      { en: 'After 12 months, when we ask again.', vi: 'Sau 12 tháng, khi chúng tôi hỏi lại.' },
    ],
    [
      // layout.tsx 'eno-theme' / 'lang' · currency-context.tsx eno-currency, eno-fx · language-context ui-dict:*
      { en: 'Preferences', vi: 'Tùy chọn hiển thị' },
      { en: 'Your language, light or dark theme and currency; today’s exchange rates; cached interface translations.', vi: 'Ngôn ngữ, giao diện sáng hoặc tối và đơn vị tiền tệ; tỷ giá trong ngày; bản dịch giao diện đã lưu đệm.' },
      { en: 'When you change them or clear this site’s data in your browser.', vi: 'Khi bạn thay đổi hoặc xóa dữ liệu của website trong trình duyệt.' },
    ],
    [
      // reco-signals.ts RECENT_SEARCHES_KEY · use-search-box.ts RECENT_LOCATIONS_KEY · header.tsx removeItem
      { en: 'Recent searches and areas', vi: 'Tìm kiếm và khu vực gần đây' },
      { en: 'What you searched for and the areas you used, so the search box can offer them again.', vi: 'Những gì bạn đã tìm và các khu vực bạn đã dùng, để ô tìm kiếm gợi ý lại.' },
      { en: 'When you clear them from the search box.', vi: 'Khi bạn xóa chúng trong ô tìm kiếm.' },
    ],
    [
      // reco-signals.ts recordView / recordViewedListing (need `p`) · consent-runtime.ts clearViewHistory
      { en: 'Viewing history — only with Personalisation', vi: 'Lịch sử xem — chỉ khi bật Cá nhân hóa' },
      { en: 'The categories, brands and listings you viewed here.', vi: 'Các danh mục, thương hiệu và tin đăng bạn đã xem tại đây.' },
      { en: 'Not kept at all without Personalisation; deleted as soon as it is off.', vi: 'Không được lưu nếu chưa bật Cá nhân hóa; bị xóa ngay khi tắt.' },
    ],
    [
      // saved-store.ts GUEST_KEY 'eno:favorites' (the device list) + ACCOUNT_KEY 'eno:favorites:acct' (the account copy, wiped
      // at sign-out: sign-out-storage.ts); favorites-context.tsx SAVED_KEY 'eno-saved-cache' (the cards of either)
      { en: 'Saved listings', vi: 'Tin đã lưu' },
      { en: 'The listings you saved on this device, and a copy of your account’s saved list.', vi: 'Các tin bạn đã lưu trên thiết bị này, và bản sao danh sách tin đã lưu của tài khoản.' },
      { en: 'The account copy when you sign out; the device list when you unsave items or clear site data.', vi: 'Bản sao của tài khoản khi bạn đăng xuất; danh sách trên thiết bị khi bạn bỏ lưu hoặc xóa dữ liệu website.' },
    ],
    [
      // post-wizard.tsx 'eno-listing-draft', DRAFT_TTL_MS 15 min (:347, removed on next open :377; photos
      // cleared with it :406) · cleared on publish :946-947 and at sign-out (auth-context.tsx:627-628)
      // · post-draft-photos.ts IndexedDB 'eno-post-draft', PHOTO_TTL_MS 24h (:106), checked ONLY inside
      // loadDraftPhotos (:156-162). ⛔ NO TIMER SWEEPS EITHER — both TTLs apply when /post is opened
      // again, so the copy says "the next time you open the form", never "after N hours".
      { en: 'Unfinished listing', vi: 'Tin đăng chưa hoàn tất' },
      // · price-handoff.ts HANDOFF_KEY 'eno-price-handoff' (localStorage, HANDOFF_TTL_MS 2 h): written only on "Continue to post with this
      // price"; cleared when applied, declined, published, at sign-out, and on the next open of /post once expired (post-wizard.tsx).
      { en: 'The text of a listing you have not published yet, and its photos (in the browser’s database); and, if you carried a price over from the asking-price calculator (eno-price-handoff), the item, its kind, the price, the condition and the defects you confirmed there, or, if you asked an AI assistant in your browser to fill in the form, the details it filled in.', vi: 'Nội dung tin đăng bạn chưa đăng, và ảnh của tin đó (trong cơ sở dữ liệu của trình duyệt); và, nếu bạn chuyển giá từ công cụ tính giá rao bán sang (eno-price-handoff), tên món đồ, loại, giá, tình trạng và lỗi bạn đã xác nhận ở đó, hoặc, nếu bạn nhờ trợ lý AI trong trình duyệt điền biểu mẫu, các thông tin trợ lý đã điền.' },
      { en: 'When you publish or sign out, or the next time you open the form if your last edit was more than 15 minutes earlier; the photos go with the text, and are also discarded the next time the form opens if they are more than 24 hours old. Nothing removes them before the form is opened again. What you carried over from the calculator, or an assistant filled in, goes when the form takes it or you decline it, when you publish or sign out, or the next time you open the form if it is more than 2 hours old.', vi: 'Khi bạn đăng tin hoặc đăng xuất, hoặc vào lần mở biểu mẫu tiếp theo nếu lần sửa cuối đã quá 15 phút; ảnh bị xóa cùng nội dung, và cũng bị xóa vào lần mở biểu mẫu tiếp theo nếu đã quá 24 giờ. Trước khi biểu mẫu được mở lại, không có gì tự động xóa chúng. Thông tin chuyển từ công cụ tính giá, hoặc do trợ lý điền, bị xóa khi biểu mẫu nhận thông tin đó hoặc khi bạn từ chối, khi bạn đăng tin hoặc đăng xuất, hoặc vào lần mở biểu mẫu tiếp theo nếu đã quá 2 giờ.' },
    ],
    [
      // chat-context.tsx CONVOS_KEY 'eno-convos-v2', THREAD_PREFIX 'eno-thr2:' · notifications-context.tsx
      // 'eno-notifs' · use-dashboard.ts 'eno-dashboard' · cleared by sign-out-storage.ts
      { en: 'Inbox, notifications and dashboard', vi: 'Hộp thư, thông báo và trang quản lý' },
      { en: 'A copy of your conversations, notifications and seller dashboard, so they open instantly.', vi: 'Bản sao các cuộc trò chuyện, thông báo và trang quản lý người bán, để mở được ngay.' },
      { en: 'When you sign out.', vi: 'Khi bạn đăng xuất.' },
    ],
    [
      // messages/ai/page.tsx STORE_KEY 'eno:ai_chat_v1', last 30 (:68) · sign-out-storage.ts
      { en: 'AI assistant conversation', vi: 'Cuộc trò chuyện với trợ lý AI' },
      { en: 'Your last 30 messages with the AI assistant.', vi: '30 tin nhắn gần nhất giữa bạn và trợ lý AI.' },
      { en: 'When you sign out.', vi: 'Khi bạn đăng xuất.' },
    ],
    // ⛔ THE "Rental availability list" ROW IS GONE (2026-11-25, the Terms' version 4): the renters' availability check was
    // removed (b6750b930), nothing writes its basket or draft any more, and a device that still holds them has them deleted
    // on its next page load and at sign-out (sign-out-storage.ts clearRetiredDeviceKeys, RETIRED_DEVICE_PREFIX).
    [
      // teacher-form.tsx DRAFT_KEY 'eno.teacherDraft.v1' — sessionStorage, DRAFT_TTL_MS 15 min · cleared on publish and at
      // sign-out (sign-out-storage.ts). The copy saved to the ACCOUNT is the server's (src/lib/teachers/draft.ts) — the
      // "Teacher profiles" paragraph above says what it holds and when it goes.
      { en: 'Unfinished teacher profile', vi: 'Hồ sơ giáo viên chưa hoàn tất' },
      { en: 'The teacher profile you are filling in, kept in this browser tab — while you are signed in it is also saved to your account (see “Teacher profiles” above).', vi: 'Hồ sơ giáo viên bạn đang điền, lưu trong thẻ trình duyệt này — khi bạn đã đăng nhập, hồ sơ cũng được lưu vào tài khoản của bạn (xem mục “Hồ sơ giáo viên” ở trên).' },
      { en: 'When you publish it, sign out or close the tab; a copy older than 15 minutes is discarded the next time the form opens.', vi: 'Khi bạn đăng hồ sơ, đăng xuất hoặc đóng thẻ; bản lưu cũ hơn 15 phút bị hủy vào lần mở biểu mẫu tiếp theo.' },
    ],
    [
      // attribution.ts ATTR_COOKIE 'eno_attr', MAX_AGE_DAYS 180 (:19) · consent-runtime.ts deletes without `a`
      { en: 'First-visit link (eno_attr) — only with Analytics', vi: 'Nguồn truy cập đầu tiên (eno_attr) — chỉ khi bật Phân tích' },
      { en: 'Which link or campaign first brought you here.', vi: 'Đường dẫn hoặc chiến dịch đã đưa bạn đến đây lần đầu.' },
      { en: 'After 180 days; deleted at once if Analytics is off.', vi: 'Sau 180 ngày; bị xóa ngay nếu Phân tích bị tắt.' },
    ],
    [
      // outcome-beacon.ts KEY 'eno_osid' (sessionStorage; written only while OUTCOME_SESSIONS is built on AND consent `a`) ·
      // beaconRevoke removes it and the server deletes its record (outcome-capture.ts revoke; purgeProfileSessions when signed in).
      { en: 'Visit code (eno_osid) — only with Analytics', vi: 'Mã lượt truy cập (eno_osid) — chỉ khi bật Phân tích' },
      { en: 'A random code for the current tab, so that a contact or a listing made from it is counted with the visit that started it (see “Visit outcomes” above).', vi: 'Một mã ngẫu nhiên cho thẻ trình duyệt hiện tại, để một lần liên hệ hoặc một tin đăng từ thẻ đó được tính cùng lượt truy cập đã bắt đầu nó (xem mục “Kết quả lượt truy cập” ở trên).' },
      { en: 'When you close the tab; at once, with its record on our server, if you switch Analytics off in that tab.', vi: 'Khi bạn đóng thẻ; ngay lập tức, cùng bản ghi trên máy chủ của chúng tôi, nếu bạn tắt Phân tích trong thẻ đó.' },
    ],
    [
      // consent-runtime.ts isAnalyticsCookie / isAdCookie + enforceConsentCleanup (the ad cookies: _fbp, _fbc, _gcl_*, _gac_*).
      { en: 'Google Analytics, Microsoft Clarity and advertising cookies — only with Analytics or Advertising', vi: 'Cookie của Google Analytics, Microsoft Clarity và cookie quảng cáo — chỉ khi bật Phân tích hoặc Quảng cáo' },
      { en: 'Identifiers set by Google, Microsoft and Meta.', vi: 'Mã định danh do Google, Microsoft và Meta đặt.' },
      { en: 'Deleted at once when the matching switch is off.', vi: 'Bị xóa ngay khi tắt mục tương ứng.' },
    ],
    [
      // Google AdSense's own (src/lib/adsense.ts ADSENSE_COOKIES) — since 2026-11-30 (the Quy chế's version 9) for every
      // website visitor, and NOT deleted on withdrawal any more (consent-runtime.ts: isAdCookie leaves them alone), because
      // non-personalised ads use them too. Their lifetime is Google's, not ours, so no duration is printed.
      { en: 'Google AdSense cookies (__gads, __gpi, __eoi) — every visitor of the website', vi: 'Cookie của Google AdSense (__gads, __gpi, __eoi) — mọi người truy cập website' },
      { en: 'Identifiers Google may set and read for this site when its ads load: for non-personalised ads, to prevent fraud and invalid traffic, limit how often an ad is shown and report in aggregate; with Advertising on, also to personalise the ads.', vi: 'Mã định danh mà Google có thể đặt và đọc cho website này khi quảng cáo của Google được tải: với quảng cáo không được cá nhân hóa, để ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp; khi bật Quảng cáo, còn để cá nhân hóa quảng cáo.' },
      { en: 'When they expire, under Google’s own policy, or when you delete them in your browser. We do not delete them when you switch Advertising off, because Google uses them for non-personalised ads too.', vi: 'Khi hết hạn, theo chính sách của Google, hoặc khi bạn xóa trong trình duyệt. Chúng tôi không xóa các cookie này khi bạn tắt Quảng cáo, vì Google cũng dùng chúng cho quảng cáo không được cá nhân hóa.' },
    ],
    [
      // The apps' ad identifiers — since the Quy chế's version 10 (owner, 2026-11-30: "ios and android apps next they should show
      // ads too"): Google's Mobile Ads SDK in iOS 1.4 / Android 1.0.6 (android/app/build.gradle play-services-ads, the iOS
      // GoogleMobileAds package; MainActivity / MainViewController register the main web view). Android: the advertising ID
      // (the AD_ID permission arrives with the SDK); iPhone: no ATT prompt, so never the IDFA — Apple’s identifier for vendors, shared only by the eno apps on the phone.
      // Google's cookies in the app's web view: the same ad code runs there (Android: third-party cookies on for the web view,
      // MainActivity.installAds). Not eno's to time, so no duration; deleting the app removes the app's own storage.
      { en: 'Google’s ad identifiers in the eno apps (iOS app version 1.4 and Android app version 1.0.6 onwards)', vi: 'Mã định danh quảng cáo của Google trong ứng dụng eno (từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android)' },
      { en: 'For Google’s ads in the app, which are always non-personalised, Google’s Mobile Ads SDK built into the app reads or keeps device identifiers — on Android, among them your phone’s advertising ID; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA) — and Google may set and read its ad cookies (such as __gads, __gpi and __eoi) in the app: to show the ads, prevent fraud and invalid traffic, limit how often an ad is shown and report in aggregate.', vi: 'Với quảng cáo của Google trong ứng dụng, vốn luôn không được cá nhân hóa, Google Mobile Ads SDK của Google được tích hợp trong ứng dụng đọc hoặc lưu mã định danh thiết bị — trên Android, trong đó có mã nhận dạng quảng cáo của điện thoại; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA) — và Google có thể đặt và đọc cookie quảng cáo của Google (như __gads, __gpi và __eoi) trong ứng dụng: để hiển thị quảng cáo, ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp.' },
      { en: 'They are Google’s and your phone’s, so no duration is given here: on Android you can reset or delete the advertising ID in your phone’s settings; deleting the app removes what it keeps on your phone, Google’s cookies in it included.', vi: 'Các mã này thuộc về Google và điện thoại của bạn, nên không có thời hạn cụ thể tại đây: trên Android, bạn có thể đặt lại hoặc xóa mã nhận dạng quảng cáo trong phần cài đặt của điện thoại; khi bạn xóa ứng dụng, những gì ứng dụng lưu trên điện thoại, kể cả cookie của Google trong ứng dụng, cũng bị xóa.' },
    ],
    [
      // track-view.tsx VIEW_DEDUP_KEY · quick-contact.ts COMPOSE_KEY · listings-explorer.tsx eno:feed-snap
      // · attribution.ts ATTR_SESSION_KEY · affiliate-product-step.tsx eno_aff_opened_* (all sessionStorage)
      // ⛔ COMPOSE_KEY IS WRITTEN ONLY WHEN SIGNED IN (contact-composer.tsx:100-109 opens sign-in for a
      // guest instead; quick-contact.ts:12 "Caller must be AUTHED") — never "a message you started
      // before signing in". /messages/pending removes it, and re-stashes it when the send fails
      // (messages/pending/page.tsx:63, :81); sign-out removes it (sign-out-storage.ts SIGN_OUT_SESSION_KEYS).
      // · preferred-source.ts ASKED_KEY 'eno:fav-asked' (the time of a "Remove ads" tap, used for 30 minutes, removed by Google's
      // answer) and CODE_KEY 'eno:fav-code' (a one-time code: the app and the /google-favorites page it opened; the app removes it
      // when its own page comes back) — owner, 2026-12-03.
      { en: 'Notes for the current tab', vi: 'Ghi chú cho thẻ trình duyệt hiện tại' },
      { en: 'Which listings you opened (so a reload is not counted as a second view), a message you were sending while the conversation opens (kept if sending fails, so it is not lost), where you were in the feed, when you tapped “Remove ads” (eno:fav-asked, used for 30 minutes, so that Google’s answer is matched to your tap) and, when you tapped it in the app, a one-time code (eno:fav-code, so that the app knows the reply comes from the page it opened), and similar short-lived notes.', vi: 'Các tin bạn đã mở (để tải lại trang không bị tính là một lượt xem mới), tin nhắn bạn đang gửi trong lúc cuộc trò chuyện được mở (được giữ lại nếu gửi không thành công, để không bị mất), vị trí của bạn trong danh sách tin, thời điểm bạn nhấn “Tắt quảng cáo” (eno:fav-asked, được dùng trong 30 phút, để khớp câu trả lời của Google với lần nhấn của bạn) và, khi bạn nhấn trong ứng dụng, một mã dùng một lần (eno:fav-code, để ứng dụng biết câu trả lời đến từ đúng trang mà ứng dụng đã mở), và các ghi chú ngắn hạn tương tự.' },
      { en: 'When you close the tab; the message you were sending also when you sign out; the time of the “Remove ads” tap also when Google answers, and the code once the app has used it.', vi: 'Khi bạn đóng thẻ; tin nhắn bạn đang gửi cũng bị xóa khi bạn đăng xuất; thời điểm nhấn “Tắt quảng cáo” cũng bị xóa khi Google trả lời, và mã cũng bị xóa khi ứng dụng đã dùng mã.' },
    ],
    [
      // signup-prompt.ts DEVICE_KEY 'eno:signup-prompt' (localStorage: dismissals, pausedUntil, lastShownAt,
      // member, methodAt) · TAB_KEY 'eno:signup-prompt-tab' (sessionStorage: ms, shown, nextAt, cont). ⛔ NO TIMER CLEARS
      // THE DEVICE KEY AND SIGN-OUT DOES NOT EITHER (it is not in sign-out-storage.ts, on purpose: `member`
      // is what keeps "Join eno" away from someone who already has an account) — so the copy says so.
      // UX3 J1 (2026-10-05): + signin-gates.ts GATE_RECORD_KEY 'eno:signin-gate' (localStorage: { g: the gate
      // name, at: ms }) — written when Google, Apple, Facebook or email is chosen in any sign-in window, removed by the next
      // sign-in (settleGateSignIn), ignored after an hour. UX3 J5: + pending-intent.ts INTENT_KEY
      // 'eno:pending-intent' (sessionStorage: kind, the saved-search params / the offer amount / the opener and
      // its listing id, a timestamp and a nonce) — written when a gate opens sign-in, spent once it is finished,
      // dropped when that sign-in is closed, ignored after 15 minutes, removed at sign-out (sign-out-storage.ts).
      { en: 'Sign-up reminder (eno:signup-prompt, eno:signup-prompt-tab, eno:signin-gate, eno:pending-intent)', vi: 'Lời nhắc đăng ký (eno:signup-prompt, eno:signup-prompt-tab, eno:signin-gate, eno:pending-intent)' },
      { en: 'For the “Join eno” reminder: how long you have browsed in the current tab, how many times it has asked there, and whether you closed it and have not yet opened another page; how many times you closed it, when it last asked and until when it is paused; when you last chose Google, Apple, Facebook or email in it (so a sign-in soon after can be counted once, anonymously); and whether someone has signed in on this device, so it never asks here again. For any sign-in window: when you choose Google, Apple, Facebook or email in it, the one chosen last, which kind of place it was opened from (such as a chat button or a saved search) and when, so the sign-in that follows can be counted once, anonymously, for that place and that way. And when something you start needs an account (saving a search, an offer, a first message) and you are asked to sign in: that action — the search, the amount or the message and its listing — for this tab only, so it can be finished once you have signed in. Apart from that action: timings, counts, that one yes/no, the kind of place and the way chosen — no page, listing or identifier.', vi: 'Cho lời nhắc “Tham gia eno”: bạn đã xem trang bao lâu trong thẻ hiện tại, lời nhắc đã hiện mấy lần trong thẻ đó, và bạn đã đóng lời nhắc mà chưa mở trang khác hay chưa; bạn đã đóng lời nhắc mấy lần, lần cuối lời nhắc hiện và lời nhắc tạm dừng đến khi nào; lần cuối bạn chọn Google, Apple, Facebook hoặc email trong lời nhắc (để một lần đăng nhập ngay sau đó được đếm một lần, ẩn danh); và đã có ai đăng nhập trên thiết bị này chưa, để lời nhắc không bao giờ hiện lại tại đây. Với mọi khung đăng nhập: khi bạn chọn Google, Apple, Facebook hoặc email trong đó, cách bạn chọn sau cùng, loại chỗ đã mở khung (như nút nhắn tin hay lưu tìm kiếm) và thời điểm, để lần đăng nhập ngay sau đó được đếm một lần, ẩn danh, cho chỗ đó và cách đó. Và khi một việc bạn bắt đầu cần có tài khoản (lưu tìm kiếm, trả giá, tin nhắn đầu tiên) và bạn được mời đăng nhập: việc đó — tìm kiếm, mức giá hoặc tin nhắn cùng tin đăng liên quan — chỉ trong thẻ này, để hoàn tất ngay khi bạn đã đăng nhập. Ngoài việc đó: chỉ gồm thời lượng, số lần, một mục có/không đó, loại chỗ và cách đã chọn — không có trang, tin đăng hay mã định danh nào.' },
      { en: 'The browsing time, and an action waiting for sign-in, when you close the tab (the action also once it is finished or when you sign out, and it is ignored after 15 minutes); the kind of place and the way chosen at your next sign-in; the rest when you clear this site’s data in your browser (signing out does not remove it).', vi: 'Thời lượng xem trang và việc đang chờ đăng nhập khi bạn đóng thẻ (việc đó cũng bị xóa khi đã hoàn tất hoặc khi bạn đăng xuất, và bị bỏ qua sau 15 phút); loại chỗ và cách đã chọn khi bạn đăng nhập lần tiếp theo; phần còn lại khi bạn xóa dữ liệu của website trong trình duyệt (đăng xuất không xóa mục này).' },
    ],
    [
      // install-hint.tsx · save-signup-sheet.tsx · post-wizard.tsx eno-posted-before · use-chat-translation.ts
      // chat-tr:* (incl. chat-tr:consent2:<profile> and the older chat-tr:consent:<profile>, chat-translation-consent.ts) · auth-context.tsx eno-signup-fired:* · availability-client.tsx eno-avail:* · auth/handoff-client.ts
      // eno:handoff:next · apple-signin.ts SIWA_TEST_COOKIE 'eno-siwa-test' (a tester's opt-in to Sign in with Apple
      // before its release — written only while NEXT_PUBLIC_APPLE_SIGNIN has `web-test`, by ?siwa_test=1; 7 days)
      // · apple-deletion-notice.tsx APPLE_NOTICE_KEY 'eno:apple-deletion-notice' (sessionStorage: the Apple notice a
      // deletion hands to the page it lands on — 'queued' | 'manual'; removed when the notice is closed)
      // · page-asks.ts SESSION_ASK_KEY 'eno:session-ask' (sessionStorage: which one of the cookie bar, the app card and
      // the "Join eno" reminder this visit has already shown — {k: 'consent' | 'install' | 'join', t: when the visit
      // was last in use, so 30 minutes away starts a new one}; owner 2026-10-18, one per visit; never sent anywhere;
      // gone with the tab) — "whether you … already saw it" below.
      // · last-signin-method.ts LAST_KEY 'eno:signin-last' (localStorage: the method alone, never who; sign-out leaves it on purpose)
      // — "which way you last signed in" below.
      // · adsense.ts NO_ADS_KEY 'eno:noads' (localStorage '2' since 2026-12-03: Google confirmed the "Remove ads" choice — a '1', a
      // tap or a cookie-card tick before then, is ignored; never sent anywhere; read by the head script before the first paint)
      // — "whether Google’s ads are off here" below.
      // · review-prompt.tsx 'eno:chat-review-dismissed:<conversation id>' (localStorage '1', 2026-12-08: the "Chatted with this
      // seller" review card closed on this device; never sent anywhere) — "whether you dismissed a prompt" below.
      { en: 'Small reminders', vi: 'Ghi nhớ nhỏ' },
      { en: 'Whether you dismissed a prompt or already saw it, whether Google’s ads are off here because Google confirmed your “Remove ads” choice (eno:noads), whether chat translation is on for a conversation, where to take you back to after signing in, which way you last signed in (Google, Apple, Facebook or email, not which account), and similar flags.', vi: 'Bạn đã đóng hay đã xem một lời nhắc chưa, quảng cáo của Google có đang tắt tại đây vì Google đã xác nhận lựa chọn “Tắt quảng cáo” của bạn không (eno:noads), dịch tin nhắn có đang bật cho từng cuộc trò chuyện không, trang cần đưa bạn quay lại sau khi đăng nhập, cách đăng nhập bạn dùng lần trước (Google, Apple, Facebook hoặc email, không phải tài khoản nào), và các ghi nhớ tương tự.' },
      { en: 'When you clear this site’s data in your browser.', vi: 'Khi bạn xóa dữ liệu của website trong trình duyệt.' },
    ],
  ],
}

const SECTIONS: Section[] = [
  {
    id: 'controller',
    title: { en: 'Who is responsible for your data', vi: 'Ai chịu trách nhiệm về dữ liệu của bạn' },
    blocks: [
      {
        en: 'This policy explains what personal data we process, why, where it is kept, who else receives it, and the rights Vietnamese law gives you. It is written to the Personal Data Protection Law 91/2025/QH15 and Decree 356/2025/ND-CP. Those use “personal data” for anything that identifies you, and “sensitive personal data” for a narrower set the law protects more strictly — we use the same words here, and say which is which.',
        vi: 'Chính sách này giải thích chúng tôi xử lý dữ liệu cá nhân nào, vì sao, lưu ở đâu, những ai khác nhận dữ liệu, và các quyền pháp luật Việt Nam dành cho bạn. Chính sách được xây dựng theo Luật Bảo vệ dữ liệu cá nhân số 91/2025/QH15 và Nghị định 356/2025/NĐ-CP. Các văn bản này dùng khái niệm “dữ liệu cá nhân” cho mọi thông tin giúp xác định bạn, và “dữ liệu cá nhân nhạy cảm” cho một nhóm hẹp hơn được pháp luật bảo vệ chặt chẽ hơn — chúng tôi dùng đúng các khái niệm đó và nói rõ dữ liệu nào thuộc nhóm nào.',
      },
      {
        // ⚠️ App Store gate `site-brand-copy` (R7): until eno.forum's operator is registered, COMPANY.name
        // is the VIETNAMESE placeholder "Đơn vị vận hành đang đăng ký thành lập" and the address is
        // "đang cập nhật" — untranslated, inside an English legal sentence the reviewer reads. With
        // the gate on, the English says in English what the Vietnamese already says ("Đơn vị vận hành
        // đang đăng ký thành lập, đang cập nhật" = the operating entity, registration in progress, details
        // to follow) — "entity", not "company", because nothing is incorporated yet. The Vietnamese is
        // unchanged.
        en: appReviewGate('site-brand-copy') && !COMPANY.registered
          ? 'The data controller — the party that decides why and how your data is processed — is the operating entity of this site, whose business registration is in progress; its name, address and registration number will be published here when they are issued. We acknowledge every request about your personal data within 2 working days.'
          : `The data controller — the party that decides why and how your data is processed — is ${COMPANY.name}, ${COMPANY.address}. We acknowledge every request about your personal data within 2 working days.`,
        vi: `Bên kiểm soát dữ liệu cá nhân — bên quyết định mục đích và cách thức xử lý dữ liệu của bạn — là ${COMPANY.name}, ${COMPANY.address}. Chúng tôi xác nhận đã nhận mọi yêu cầu liên quan đến dữ liệu cá nhân của bạn trong vòng 2 ngày làm việc.`,
      },
      CONTACT,
      // ⛔ THE AFFILIATION PARAGRAPH IS GONE (2026-11-29, the Terms' version 5 — owner: "remove eno.forum mentions from eno.vn
      // everywhere"): AFFILIATION (site-legal.ts) named eno.vn and eno.forum as related websites in the same brand family.
      // The archived Terms and Quy chế still print it; this policy has no archive, its "Last updated" says when it changed.
      ...(IS_SERVICES ? PRIVACY_SERVICES_CONTROLLER : []),
    ],
  },
  {
    id: 'what-we-collect',
    title: { en: 'What personal data we collect', vi: 'Chúng tôi thu thập dữ liệu cá nhân nào' },
    blocks: [
      {
        // Sign in with Apple (2026-10-08): the email may be a private relay address (Hide My Email), and the name
        // comes only on the first authorization, only if shared — see the Apple row in RECIPIENTS.
        // ⚠️ THE TRAILING SPACE IS LOAD-BEARING (2026-11-06 audit): this paragraph and the next were one, split at a sentence
        // boundary so the sign-in data and the in-app-browser hand-off read as two paragraphs. The space between their
        // sentences now ends this string, so the page's textContent, and PRIVACY_TEXT_FINGERPRINT, are unchanged.
        en: 'Account information: when you sign in we receive your email address and/or phone number; if you use Google sign-in, your name and profile picture from Google; if you use Continue with Facebook, your name and email address from Facebook; and if you use Sign in with Apple, your name from Apple — only the first time, and only if you choose to share it — with either your email address or, if you choose to hide it, a private relay address from Apple that forwards to it. ',
        vi: 'Thông tin tài khoản: khi bạn đăng nhập, chúng tôi nhận địa chỉ email và/hoặc số điện thoại của bạn; nếu bạn đăng nhập bằng Google, tên và ảnh hồ sơ của bạn từ Google; nếu bạn dùng Tiếp tục với Facebook, tên và địa chỉ email của bạn từ Facebook; và nếu bạn dùng Đăng nhập bằng Apple, tên của bạn từ Apple — chỉ trong lần đầu và chỉ khi bạn chọn chia sẻ — cùng địa chỉ email của bạn hoặc, nếu bạn chọn ẩn email, một địa chỉ chuyển tiếp riêng do Apple cấp sẽ chuyển thư đến email đó. ',
      },
      {
        // Google inside an app's built-in browser (2026-10-25, owner: "Full fix"): the page moves to the phone's own browser
        // (sign-in-form.tsx continueGoogleInBrowser); the teacher join form's step-1 answers (teacher-form-rules.ts
        // encodeHandoff — livesIn/city/district/province, jobTypes, relocate) wait in kv_store under a hash of a token
        // for 30 minutes, dropped once the form there has them (src/lib/auth/carry.ts); the TTL + the 15-minute sweep make
        // "within an hour" true. No account, IP or destination is stored with them.
        en: 'If you choose Google inside an app’s built-in browser (such as Facebook’s or Zalo’s), where Google does not let you sign in, the page opens in your phone’s own browser instead; on the teacher profile form, the answers you have given so far (where you live, the kinds of work you want, and whether — and where — you would move) go with it — we keep them on our server only until that browser picks them up through a link in the page’s address that works for 30 minutes, and delete them then, or otherwise within an hour.',
        vi: 'Nếu bạn chọn Google trong trình duyệt tích hợp của một ứng dụng (như của Facebook hay Zalo), nơi Google không cho đăng nhập, trang sẽ được mở bằng trình duyệt của điện thoại; trên biểu mẫu hồ sơ giáo viên, các câu trả lời bạn đã đưa ra (nơi bạn sống, loại công việc bạn muốn, bạn có sẵn sàng chuyển đi không và đi đâu) đi cùng — chúng tôi chỉ giữ chúng trên máy chủ cho đến khi trình duyệt đó nhận qua một liên kết trong địa chỉ trang, có hiệu lực 30 phút, rồi xóa ngay, hoặc nếu không thì trong vòng một giờ.',
      },
      {
        // Chat for you (2026-11-17, owner "add the line"; src/lib/mcp/messaging-tools.ts): any account may connect an app for
        // chat (oauth-grant.ts connectTarget); what it reads and sends, the "🤖 AI" mark, offers binding, accept stays with the
        // person, the app's provider as recipient abroad, and the other side of the conversation told the same.
        // Connected apps and AI agents (2026-11-16, owner "plan well and build" — agent registration, src/lib/api/agent-auth.ts;
        // Sign in with eno, src/lib/api/oauth-grant.ts): the grant row (shop, scopes, made / last used) until Disconnect, the
        // 180-day cap or the shop no longer eligible; an agent's login_hint only as a labelled hash in kv_store, for the
        // registration's 30 minutes (REGISTRATION_TTL_SECONDS) then gone at the kv_store sweep — "within an hour"; eno sends
        // no email about it.
        en: 'Connected apps and AI agents: if you connect an app or an AI agent to your account or your shop (with Sign in with eno, or by typing an agent’s code on eno), we keep a record of that connection, meaning which account or shop, what it may do, and when it was made and last used, until you disconnect it in Settings › Privacy (for a shop, also in Dashboard › Developers), it ends after 180 days, or it can no longer be connected. If you let an app chat for you, it can read your conversations, including what the people you talk to write, and send messages, make and counter offers and decline offers in your name; everything it sends is marked as written by an AI assistant, an offer it makes binds you if the other person accepts it, and accepting an offer stays with you. What the app reads goes to the company behind it, which may be outside Vietnam, under its own terms. If someone you talk to has let such an app chat for them, it can read your conversation with them in the same way, and the messages it sends are marked the same way. An AI assistant built into your browser can work on eno pages without such a connection: while you are signed in, it can read your conversations and send messages or decline offers in them, see and change your saved listings, and see and edit your own listings, hide them, mark them as sold or put them back on the site, and it can fill in the form for a new listing, which only you publish. Its messages are marked in the same way, it cannot make or accept offers, and what it reads goes to the company behind that browser or assistant, under its own terms. If someone you talk to uses such an assistant, it can read your conversation with them in the same way. When an AI agent asks to connect using your email address, we keep only a one-way coded form (a hash) of that address, so that the request is shown to you alone, and delete it within an hour. We never email you about it.',
        vi: 'Ứng dụng và trợ lý AI đã kết nối: nếu bạn kết nối một ứng dụng hoặc trợ lý AI với tài khoản hoặc cửa hàng của mình (bằng Đăng nhập với eno, hoặc bằng cách nhập mã của trợ lý trên eno), chúng tôi lưu bản ghi về kết nối đó, gồm tài khoản hay cửa hàng nào, được phép làm gì, thời điểm tạo và lần dùng gần nhất, cho đến khi bạn ngắt kết nối trong Cài đặt › Quyền riêng tư (với cửa hàng, cả trong Bảng điều khiển › Nhà phát triển), kết nối hết hạn sau 180 ngày, hoặc không còn đủ điều kiện kết nối. Nếu bạn cho phép một ứng dụng trò chuyện thay bạn, ứng dụng đó có thể đọc các cuộc trò chuyện của bạn, kể cả những gì người khác viết cho bạn, và gửi tin nhắn, trả giá, trả giá lại và từ chối giá thay bạn; mọi thứ nó gửi đều được ghi là do trợ lý AI viết, mức giá nó đưa ra ràng buộc bạn nếu bên kia đồng ý, và việc đồng ý một mức giá vẫn do bạn quyết định. Những gì ứng dụng đọc được sẽ đến công ty đứng sau ứng dụng, có thể ở ngoài Việt Nam, theo điều khoản riêng của họ. Nếu người bạn đang trò chuyện đã cho phép một ứng dụng như vậy trò chuyện thay họ, ứng dụng đó có thể đọc cuộc trò chuyện giữa bạn và họ theo cách tương tự, và tin nhắn nó gửi cũng được ghi như vậy. Trợ lý AI có sẵn trong trình duyệt của bạn có thể làm việc trên các trang của eno mà không cần kết nối như trên: khi bạn đang đăng nhập, trợ lý đó có thể đọc các cuộc trò chuyện của bạn và gửi tin nhắn hoặc từ chối giá trong đó, xem và thay đổi các tin bạn đã lưu, xem và sửa các tin đăng của chính bạn, ẩn, đánh dấu đã bán hoặc đăng lại các tin đó, và có thể điền sẵn biểu mẫu cho một tin mới mà chỉ bạn mới đăng được. Tin nhắn của trợ lý được ghi theo cùng cách, trợ lý không thể trả giá hay chấp nhận giá, và những gì trợ lý đọc được sẽ đến công ty đứng sau trình duyệt hoặc trợ lý đó, theo điều khoản riêng của họ. Nếu người bạn đang trò chuyện dùng một trợ lý như vậy, trợ lý đó có thể đọc cuộc trò chuyện giữa bạn và họ theo cách tương tự. Khi một trợ lý AI xin kết nối bằng địa chỉ email của bạn, chúng tôi chỉ lưu dạng mã hóa một chiều (hàm băm) của địa chỉ đó, để yêu cầu chỉ hiện ra với riêng bạn, và xóa nó trong vòng một giờ. Chúng tôi không bao giờ gửi email cho bạn về việc này.',
      },
      {
        en: 'Listing information: the title, description, price, photos, location and contact phone number you choose to include when you post a listing. What you put in a listing is published, so treat that field as public.',
        vi: 'Thông tin tin đăng: tiêu đề, mô tả, giá, ảnh, vị trí và số điện thoại liên hệ bạn chọn đưa vào khi đăng tin. Nội dung tin đăng được công khai, vì vậy hãy coi đó là thông tin công khai.',
      },
      {
        // ⛔ THE RENTAL AVAILABILITY CHECK'S REQUESTS (2026-11-25, the Terms' version 4 — the feature was removed in b6750b930):
        // the 'availability_request' cards already sent stay in the requester's thread with the rental desk (messages.ts keeps
        // reading them; insertMessage refuses a new one — rental_card_retired). A card holds the rentals picked, the
        // requirements text and the contact given (rental-check/shared.ts AvailabilityRequestMeta). It cannot be recalled
        // (api/conversations/[id]/messages/[mid] DELETE: text only); deleting the conversation hides it from that person's
        // inbox only (api/conversations/[id] DELETE); account deletion removes it with the conversations (account-erasure.ts).
        en: 'Messages: conversations you have with other users through the on-platform chat, and with our support team (including over WhatsApp, if you write to us there). We keep them so both sides have a record and so a report of fraud or abuse can be reviewed fairly. If you once asked our team to check whether rentals were still available (a service we no longer offer), the request you sent — the rentals you picked, what you wrote about what you were looking for, and the Zalo, WhatsApp or email contact you gave — stays in your conversation with our team like any other message: deleting that conversation removes it from your inbox only, and it is deleted when you delete your account.',
        vi: 'Tin nhắn: các cuộc trò chuyện của bạn với người dùng khác qua tính năng chat trên nền tảng, và với bộ phận hỗ trợ của chúng tôi (kể cả qua WhatsApp nếu bạn nhắn cho chúng tôi ở đó). Chúng tôi lưu giữ để cả hai bên có bằng chứng và để báo cáo gian lận hay lạm dụng được xem xét công bằng. Nếu trước đây bạn đã nhờ đội ngũ của chúng tôi kiểm tra tin cho thuê còn trống hay không (dịch vụ chúng tôi không còn cung cấp), yêu cầu bạn đã gửi — các tin cho thuê bạn chọn, những gì bạn viết về nhu cầu của mình, và thông tin liên hệ Zalo, WhatsApp hoặc email bạn cung cấp — vẫn được lưu trong cuộc trò chuyện của bạn với đội ngũ của chúng tôi như mọi tin nhắn khác: xóa cuộc trò chuyện đó chỉ gỡ nó khỏi hộp thư của bạn, và yêu cầu bị xóa khi bạn xóa tài khoản.',
      },
      {
        // THE VOICE GUIDE (owner, 2026-10-28) — src/lib/concierge, its window src/components/concierge. Recipients: the OpenAI,
        // Soniox and Google rows. The only thing kept about a use is the day's time (config.ts — seconds per account per
        // Vietnam day, kv_store, DAY_TTL two days) for the daily limit; it closes on a goodbye, a hidden tab, idle or ✕.
        en: 'Voice guide: if you open eno’s voice guide (from ✨) and tap Start, your voice is streamed to our own speech server in Vietnam while the guide listens, to turn it into text, or to Soniox when our server is busy or unavailable. The guide’s answers are spoken by our own speech server or by Soniox. The words it heard, your last few turns with it and a summary of the eno.vn page you are on — its filters and the listings shown — are sent to OpenAI to write each answer, or, when OpenAI is unavailable or cannot answer in time, to Anthropic’s Claude, with Google’s Gemini as backup (see them under “Who else receives your data”). We keep no recording and no transcript: the conversation exists only while the window is open. We keep a count of how long your account used the guide that day, for two days, to apply its daily limit. The guide closes when you say goodbye, switch to another tab or app, stay silent for a while, or close it.',
        vi: 'Trợ lý giọng nói: nếu bạn mở trợ lý giọng nói của eno (từ ✨) và bấm Bắt đầu, giọng nói của bạn được truyền trực tiếp đến máy chủ giọng nói của chúng tôi tại Việt Nam trong lúc trợ lý đang nghe, để chuyển thành chữ, hoặc đến Soniox khi máy chủ của chúng tôi bận hoặc không hoạt động. Câu trả lời của trợ lý được đọc bởi máy chủ giọng nói của chúng tôi hoặc bởi Soniox. Những lời trợ lý nghe được, vài lượt trò chuyện gần nhất với trợ lý và bản tóm tắt trang eno.vn bạn đang xem — bộ lọc và các tin đang hiển thị — được gửi đến OpenAI để soạn từng câu trả lời, hoặc, khi OpenAI không khả dụng hoặc không trả lời kịp, đến Claude của Anthropic, dự phòng là Gemini của Google (xem các bên này tại mục “Những ai khác nhận dữ liệu của bạn”). Chúng tôi không lưu bản ghi âm hay nội dung trò chuyện: cuộc trò chuyện chỉ tồn tại khi cửa sổ đang mở. Chúng tôi lưu thời gian tài khoản của bạn đã dùng trợ lý trong ngày, trong hai ngày, để áp dụng giới hạn hằng ngày. Trợ lý tự đóng khi bạn chào tạm biệt, chuyển sang thẻ hoặc ứng dụng khác, im lặng một lúc, hoặc khi bạn đóng nó.',
      },
      {
        // "SAY IT" (owner, 2026-12-31) — the spoken answers of a visitor without an account: src/components/concierge/mascot-search.tsx (when it opens), src/lib/concierge/guest-ears.ts, api/concierge/guest-ears.
        en: 'Saying what you are looking for: if you are not signed in and press “Say it” in eno’s helper, your microphone opens for your answer, for 10 seconds at most. If you answer by voice, eno’s helper asks its next question and then opens the microphone again by itself for that answer, for up to 6 answers each time you press “Say it”. If our speech server is busy at that moment, it tries again at the next question. The screen shows when it is listening, and it ends when you press “Stop” or “That’s all”, say nothing, or leave or hide the page. While it is open, your voice is streamed to our own speech server in Vietnam to turn it into text. We do not record it, and we do not send it to anyone else. The words are used to search eno.vn for you, like words you type in the search.',
        vi: 'Nói điều bạn đang tìm: nếu bạn chưa đăng nhập và bấm “Nói đi” ở trợ lý của eno, micro mở cho câu trả lời của bạn, tối đa 10 giây. Nếu bạn trả lời bằng giọng nói, trợ lý của eno hỏi câu tiếp theo rồi tự mở lại micro cho câu trả lời đó, tối đa 6 câu trả lời cho mỗi lần bạn bấm “Nói đi”. Nếu máy chủ giọng nói của chúng tôi đang bận lúc đó, trợ lý sẽ thử lại ở câu hỏi tiếp theo. Màn hình cho biết khi nào trợ lý đang nghe, và việc nghe kết thúc khi bạn bấm “Dừng” hoặc “Vậy là đủ”, khi bạn không nói gì, hoặc khi bạn rời hay ẩn trang. Trong lúc micro mở, giọng nói của bạn được truyền trực tiếp đến máy chủ giọng nói của chúng tôi tại Việt Nam để chuyển thành chữ. Chúng tôi không ghi âm và không gửi giọng nói đó cho bất kỳ ai khác. Các từ nghe được dùng để tìm kiếm trên eno.vn cho bạn, như những từ bạn gõ vào ô tìm kiếm.',
      },
      {
        // e-Visa SELLERS (owner, 2026-10-14: the e-Visa subcategory is open to any seller on both editions, live after
        // eno's licence check — taxonomy.ts licenceCheckHold). An ordinary thread carries no attachment (prisma Message:
        // a text body, no file column); the only upload in a thread is the in-chat e-Visa application
        // (messages/[id]/page.tsx uploadVisaDocument), on the visa-shop listings alone (thread-kind.ts). No pointer to
        // "the next section": a marketplace build without the partner flow has none (codex, commit gate). Deleting is
        // recall, not erasure (Message.deletedAt). Translation: the
        // Microsoft row. Report review: the Google row and "Automated decisions" — api/admin/ai-review reads the last 40
        // messages of the reporter↔seller thread for a report of the conversation, the listing or the seller, deleted
        // ones included (opus, plan review: not only "if the conversation is reported").
        en: 'Messages to e-Visa sellers: sellers on this site may offer help with a Vietnam e-Visa. Unless the listing offers an e-Visa application inside the chat, your conversation with its seller is an ordinary chat, which cannot carry photos or files. Whatever you choose to type in it — your passport details, for example — is handled like any other message: it is stored (see “Messages” above; deleting a message hides it from both of you but does not erase it), it may be machine-translated for the seller when the two of you use different languages, and if a report involves the conversation, the listing or the seller, our team can read it and may ask an AI model for a suggestion (see “Automated decisions”). The seller receives it and handles it under its own responsibility and its own obligations under Vietnamese law; anything you send a seller outside this site does not reach us. We are the marketplace — not a government agency — and do not decide visa applications. The official e-Visa portal is https://evisa.gov.vn.',
        vi: 'Tin nhắn với người bán dịch vụ e-Visa: người bán trên website này có thể cung cấp dịch vụ hỗ trợ xin e-Visa Việt Nam. Trừ khi tin đăng có quy trình nộp hồ sơ e-Visa ngay trong cuộc trò chuyện, cuộc trò chuyện của bạn với người bán là cuộc trò chuyện thông thường, không gửi được ảnh hay tệp. Những gì bạn chọn nhập vào đó — ví dụ thông tin hộ chiếu — được xử lý như mọi tin nhắn khác: được lưu (xem mục “Tin nhắn” ở trên; xóa một tin nhắn chỉ ẩn tin đó với cả hai bên chứ không xóa hẳn), có thể được dịch máy cho người bán khi hai bên dùng ngôn ngữ khác nhau, và nếu có báo cáo liên quan đến cuộc trò chuyện, tin đăng hoặc người bán đó, đội ngũ của chúng tôi có thể đọc nội dung này và có thể yêu cầu mô hình AI đưa ra gợi ý (xem mục “Quyết định tự động”). Người bán nhận và xử lý nội dung đó theo trách nhiệm và nghĩa vụ pháp lý của chính mình theo pháp luật Việt Nam; những gì bạn gửi cho người bán bên ngoài website này không đến tay chúng tôi. Chúng tôi là sàn giao dịch — không phải cơ quan nhà nước — và không quyết định kết quả hồ sơ thị thực. Cổng thông tin e-Visa chính thức là https://evisa.gov.vn.',
      },
      {
        // KYC: src/lib/kyc/service.ts (kycSubmitSchema — tier A/B, a plain selfie (the challenge is still issued as the
        // consent receipt, never shown or photographed since 2026-09-04 — review.test.ts), MRZ fields, consentVersion;
        // never returns `verified`, an admin reviews) · src/lib/kyc/store.ts (private bucket) · business:
        // src/lib/business-verification-store.ts:12 ('identity' | 'bank' | 'authorization') · tax code →
        // VietQR: src/lib/tax-lookup.ts:25 (a third party, NOT the tax authority — see its recipients row) · MRZ read on
        // device: src/lib/identity/mrz-ocr-tesseract.ts (next.config.ts CSP note)
        // Trust (owner, 2026-10-15): a LIVE verified identity is TRUST.V_KYC of the score for every account, both editions —
        // computeTrustV2 → verifiedProfileIds → deriveVerification over identity_verifications, never the Profile cache or
        // a ledger event; it lapses on expiry or revocation (the 09:05 ICT identity-reconcile recomputes every such
        // account). The teacher's "Identity verified" mark — AUTOMATIC since 2026-10-16, the teacher can hide it: see the
        // teacher paragraph below.
        en: 'Identity verification (sellers, and messaging teachers): to verify a seller we ask for a photo of an identity document — for example a Vietnamese citizen identity card or a passport — and a selfie, together with the details printed on the document (name, document number, nationality and expiry date). To verify a business we also ask for documents showing the business’s identity, its bank account and, where someone acts for the business, their authorisation, and we look the business tax code up in VietQR’s public business-register service (api.vietqr.io, which republishes the tax authority’s business-register data). These are sensitive personal data: we collect them only with your express consent, given when you submit them; we keep them in private storage that cannot be reached from the internet; and a member of our team reviews them — they are never approved automatically. The machine-readable lines of a passport are read on your own device to fill in the form. Any account may verify its identity, and a business account its business: the result — verified or not, never the document itself — also sets how many new teachers the account can start a chat with each day, and a teacher you message is shown whether your identity is verified or your business is. A verified identity also counts toward the account’s trust score for as long as it is current — until the document’s expiry date has passed or we withdraw the verification (see “Trust score”). The trust score is public and /trust explains how it is built, so a score can show that an account’s identity is verified even where nothing else says so. A teacher’s profile also shows “Identity verified” while their verification is current, unless they hide it (see “Teacher profiles”).',
        vi: 'Xác minh danh tính (người bán, và nhắn tin cho giáo viên): để xác minh người bán, chúng tôi yêu cầu ảnh chụp giấy tờ tùy thân — ví dụ căn cước công dân hoặc hộ chiếu — và một ảnh chân dung, cùng các thông tin in trên giấy tờ (họ tên, số giấy tờ, quốc tịch và ngày hết hạn). Để xác minh doanh nghiệp, chúng tôi còn yêu cầu giấy tờ thể hiện thông tin doanh nghiệp, tài khoản ngân hàng của doanh nghiệp và, khi có người đại diện thực hiện, giấy ủy quyền của người đó; mã số thuế doanh nghiệp được tra cứu qua dịch vụ tra cứu đăng ký doanh nghiệp công khai của VietQR (api.vietqr.io, nơi công bố lại dữ liệu đăng ký doanh nghiệp của cơ quan thuế). Đây là dữ liệu cá nhân nhạy cảm: chúng tôi chỉ thu thập khi có sự đồng ý rõ ràng của bạn tại thời điểm gửi; lưu trong kho lưu trữ riêng không truy cập được từ internet; và một nhân viên của chúng tôi trực tiếp xem xét — không bao giờ được duyệt tự động. Các dòng mã đọc máy trên hộ chiếu được đọc ngay trên thiết bị của bạn để điền vào biểu mẫu. Mọi tài khoản đều có thể xác minh danh tính, và tài khoản doanh nghiệp có thể xác minh doanh nghiệp: kết quả — đã xác minh hay chưa, không bao giờ là bản thân giấy tờ — còn được dùng để xác định số giáo viên mới mà tài khoản được bắt đầu trò chuyện mỗi ngày, và giáo viên bạn nhắn tin được biết danh tính của bạn hoặc doanh nghiệp của bạn đã được xác minh hay chưa. Danh tính đã xác minh còn được tính vào điểm uy tín của tài khoản trong thời gian còn hiệu lực — cho đến khi giấy tờ đã quá ngày hết hạn hoặc chúng tôi thu hồi kết quả xác minh (xem mục “Điểm uy tín”). Điểm uy tín được công khai và trang /trust giải thích cách tính, nên điểm số có thể cho thấy danh tính của tài khoản đã được xác minh, kể cả khi không có thông tin nào khác nói điều đó. Hồ sơ giáo viên cũng hiển thị “Đã xác minh danh tính” trong thời gian kết quả xác minh còn hiệu lực, trừ khi giáo viên ẩn nhãn (xem mục “Hồ sơ giáo viên”).',
      },
      {
        en: 'Usage information: device type, language and currency preference, pages viewed, and on-site activity such as searches and listing views. We also keep a limited technical log, including IP address, to apply rate limits and block abuse — that log lives in our own database and is not sent to a third party.',
        vi: 'Thông tin sử dụng: loại thiết bị, ngôn ngữ và đơn vị tiền tệ bạn chọn, các trang đã xem, và hoạt động trên website như tìm kiếm và xem tin đăng. Chúng tôi cũng lưu một nhật ký kỹ thuật có giới hạn, bao gồm địa chỉ IP, để áp dụng giới hạn tần suất truy cập và chặn hành vi lạm dụng — nhật ký này nằm trong cơ sở dữ liệu của chính chúng tôi và không được gửi cho bên thứ ba.',
      },
      {
        // Saves across devices (owner, 2026-11-09: "3 ok"): the SavedListing table (scripts/saved-listings-ddl.mjs) —
        // listing id + when, per account; /api/saved-listings; a guest's device list moves in at sign-in
        // (src/lib/saved-sync.ts); unsave = delete; account erasure cascades; in the data export (account/export).
        // Price-drop alerts (owner, 2026-11-17 — explicit opt-in): src/lib/price-alerts.ts (compliance_audit saved.price_alerts.*);
        // the caps are DROP.NOTIFY_COOLDOWN_MS / RECIPIENT_DAILY_CAP (price-drop-rules.ts), the night rule ALERTS.QUIET_* (saved-search-alerts.ts).
        en: 'Saved listings: when you are signed in, the listings you save are kept with your account, so they are there on any device where you sign in. Listings you saved on a device before signing in are added to your account when you sign in there. Unsaving a listing removes it, and deleting your account removes them all. If you switch on “Tell me when a saved listing drops in price” on the Saved page, we also use them to tell you when one drops in price: in your notifications, and by push where you turned notifications on — but never by push between 22:00 and 07:00 Vietnam time — at most once a day for each listing. It stays off until you switch it on, you can switch it off there at any time, and we keep when you switched it on or off and the version of the words you were shown.',
        vi: 'Tin đã lưu: khi bạn đã đăng nhập, các tin bạn lưu được giữ cùng tài khoản, để bạn thấy chúng trên mọi thiết bị mà bạn đăng nhập. Các tin bạn đã lưu trên một thiết bị trước khi đăng nhập sẽ được thêm vào tài khoản khi bạn đăng nhập trên thiết bị đó. Bỏ lưu một tin sẽ xóa tin đó khỏi tài khoản, và xóa tài khoản sẽ xóa toàn bộ. Nếu bạn bật “Báo cho tôi khi tin đã lưu giảm giá” tại trang Tin đã lưu, chúng tôi cũng dùng các tin này để báo cho bạn khi một tin giảm giá: trong mục thông báo, và bằng thông báo đẩy nếu bạn đã bật thông báo — nhưng không gửi thông báo đẩy từ 22:00 đến 07:00 giờ Việt Nam — mỗi tin tối đa một lần mỗi ngày. Mục này tắt cho đến khi bạn bật, bạn có thể tắt tại đó bất cứ lúc nào, và chúng tôi lưu thời điểm bạn bật hoặc tắt cùng phiên bản nội dung bạn đã xem.',
      },
      {
        // ⛔ NO "SORTS LISTINGS BY DISTANCE": buildFeedOrderBy (api/listings/feed-query.ts:639) has no
        // distance sort. Location FILTERS by radius (feed-query.ts:353, lib/geo-radius.ts), gives the map
        // popup's travel estimate (listings-map.tsx:438), and fills an address (post-wizard.tsx:257,
        // business-profile-editor.tsx:56, quick-reply-chips.tsx:68 → api/reverse-geocode). The control's real
        // label is "Use my current location" / "Dùng vị trí hiện tại" (area-filter.tsx:421, :462) — there is
        // no "Search near you" anywhere in the UI.
        // ⛔ NOT "WE HOLD YOUR ON-SITE BEHAVIOURAL DATA TO THE SAME STANDARD". The standard above is "used only for
        // that feature, never shared with advertisers", and with Advertising on, on-site behaviour DOES go to
        // Meta (the Meta CAPI row in RECIPIENTS). The last sentence says only what the code bounds: each of the
        // three optional uses runs only on its own switch (consent-value.ts p/a/d · reco-signals.ts ·
        // analytics-tags.tsx · attribution.ts · meta-capi.ts:112-114) — and on eno.forum the cookies section
        // states the tag-manager exception, which is why this sentence points there.
        en: 'Location: if you allow it, your device location is used only for the feature you asked for at that moment — showing listings within a distance of you (the “Use my current location” button in the area filter), showing how far away a listing is on the map, or filling in an address when you post a listing, set up a business profile or share where you are in a chat. Location data is sensitive personal data under Vietnamese law, so we use it only for that feature, never share it with advertisers, and stop collecting it the moment you withdraw the browser permission. The location you set for a listing is published with it. We treat your activity on this site as sensitive personal data too: it is used for Personalisation, Analytics or Advertising only when you switch that use on (see “Cookies, tracking and your device”).',
        vi: 'Vị trí: nếu bạn cho phép, vị trí thiết bị chỉ được dùng cho đúng tính năng bạn yêu cầu lúc đó — hiển thị tin đăng trong một khoảng cách quanh bạn (nút “Dùng vị trí hiện tại” trong bộ lọc khu vực), cho biết tin đăng cách bạn bao xa trên bản đồ, hoặc điền địa chỉ khi bạn đăng tin, thiết lập hồ sơ doanh nghiệp hay chia sẻ vị trí trong cuộc trò chuyện. Dữ liệu vị trí là dữ liệu cá nhân nhạy cảm theo pháp luật Việt Nam, nên chúng tôi chỉ dùng cho tính năng đó, không bao giờ chia sẻ cho bên quảng cáo, và ngừng thu thập ngay khi bạn thu hồi quyền truy cập vị trí trên trình duyệt. Vị trí bạn đặt cho một tin đăng được công khai cùng tin đăng đó. Hoạt động của bạn trên website cũng được coi là dữ liệu cá nhân nhạy cảm: chỉ được dùng cho Cá nhân hóa, Phân tích hoặc Quảng cáo khi bạn bật mục tương ứng (xem mục “Cookie, theo dõi và thiết bị của bạn”).',
      },
      {
        // Teacher profiles: src/lib/teachers/profile.ts (the fields) · publish.ts (the listing, public + indexed —
        // owner, 2026-09-30) · TeacherPrivate + api/teachers/share (phone, email, CV only on the teacher's
        // Share tap). Cover lessons (2026-10-07): src/lib/teachers/cover.ts · publish.ts coverWrites (consent +
        // withdrawal timestamps, COVER_CONSENT_VERSION) · src/lib/teachers/notify.ts (bell + web push when a school
        // messages) · the "Teacher profile" row in the account menu (dashboard-nav.tsx) is the way to change it.
        // The unfinished profile saved to the account (2026-10-11): src/lib/teachers/draft.ts (draftDataOf — never the
        // phone, a photo or video, the cover switch or a consent; the 90-day retention, purgeStaleTeacherDrafts) · deleted
        // in the publish's transaction (publish.ts), by Start over (api/teachers/me/draft DELETE), with the account (FK) ·
        // in the account export (api/account/export teacherProfileDraft). Filling it in from a CV (2026-10-15):
        // api/teachers/me/import (the file read by Gemini, never stored; only EMPTY answers filled — import-map.ts
        // mergeImport; since the 2026-10-17 deploy the phone fills an EMPTY field and a PDF is attached as the private CV —
        // teacher-form.tsx applyImport), consent + outcome records
        // (teacher.import.consent / .result — field names only, never a value from the file).
        // "Identity verified" (owner, 2026-10-15; AUTOMATIC since 2026-10-16 — "if they verify it should be auto not need to
        // ask they consent by uploading kyc"): src/lib/teachers/identity-mark.ts identityMarkState — deriveVerification
        // 'verified' + the name within the document's + not hidden by the teacher. The consent is clause (5) of the identity
        // declaration, identity-v2 (src/lib/compliance/declaration-text.ts), kept per identity row as
        // identity_verifications.declarationVersion / declarationHash / declaredAt / declarationIp; the identity-v1 cohort,
        // whose declaration never mentioned it, shows on the same terms (owner: "Show theirs too" — an accepted risk,
        // docs/compliance/pdpl-dossier-draft.md purpose 8b) and the text says so. The hide: TeacherProfile.
        // identityMarkWithdrawnAt (the last hide) / identityMarkAt + identityMarkNoticeVersion (the last show-again and the
        // words beside the switch then) / identityMarkOn — exported with the row (teachers/export.ts); offered before
        // publishing too (the join form's create-only hide, publish.ts). The profile line, the card tick (listing-card.tsx,
        // from the Listing display cache identity-mark-card.ts keeps) and the writer's chip (api/conversations/[id] →
        // teacher-thread-strip.tsx); only a boolean leaves the server, nothing in JSON-LD; hiding purges the pages
        // (minutes, edge cache).
        // The CV — required for a new profile from the 2026-10-22 deploy, OPTIONAL to publish and to keep since the 2026-10-25
        // deploy (owner: "publish before video/CV" 2026-10-22, "Allow removal" 2026-10-25). History: owner 2026-10-21: "it says cv is
        // optional, its not they should include cv" (constants.ts keeps the dates) · the join
        // form uploads the PDF (≤ 10 MB — the private bucket's own limit, scripts/teachers-ddl.mjs) to POST
        // api/teachers/me/cv?pending=1 just BEFORE the create, under a 'teacher_cv_pending' StorageTombstone the creating
        // save deletes (publish.ts) — an upload whose Publish fails is swept by the storage-tombstones run after its grace
        // hour · replaced or removed at any time (DELETE api/teachers/me/cv); deleted with the profile or the account (publish.ts, account-erasure.ts). Who receives a CV
        // does not change (the Share tap above). "Improve with AI" (owner 2026-10-21): api/teachers/me/bio-rewrite (what is
        // sent — the Google row's comment) — the suggestion replaces the About text in the form (teacher-form.tsx, with
        // Undo) and is kept like typing (the draft above, or the edit's Save); the records teacher.bio.consent / .result
        // hold counts and flags, never text, and are in the account export (api/account/export consentRecords).
        // THE PHONE REQUIRED and THE JOB-MATCH SWITCHES ON BY DEFAULT (owner, 2026-10-22: "also phone number is mandatory and
        // all toggles should be on by default go" — phone "Everyone, on next save", toggles "On by default everywhere"):
        // profile.ts validateTeacherInput (the phone on every save, ≥ 8 digits — isTeacherPhone) · phoneWaived (a save of a
        // saved profile with no phone that only HIDES it — D6 — or switches OFF something it had on is never refused) ·
        // publish.ts (the same rule on the server; 'teacher.optins.default' — which switch a NEW profile published still at
        // its default, in the save's own transaction, in the account export's consentRecords) · teacher-form.tsx optInChoice (the default
        // applies to a NEW profile's form only; an existing profile keeps its own choice). Who receives the phone does not
        // change (the Share tap); staff read it from the local staff list (scripts/teachers-match.ts, staff-call opt-ins
        // only). The unsubscribe link: api/unsubscribe list=teacher-matches (emails off; switching on again only in the
        // profile). A new accepted risk, so the date "25 October 2026" is fixed text — re-date it with PRIVACY_TEXT_PUBLISHED
        // only if this deploy slips (privacy-updated.ts).
        en: 'Teacher profiles: if you create a teacher profile, we publish what you enter — your name, photo, intro video if you choose to show it, nationality, headline and bio, the cities you want to work in, the subjects and age groups you teach, your experience, degree and certificates, and an expected salary if you give one — so that schools and companies looking for teachers can find you. A teacher profile is public and can be indexed by search engines. If you also switch on cover lessons, your usual free periods (for example “Monday morning”), the areas you can travel to and your hourly rate are shown on the same profile and anyone browsing teachers can filter by them; we record when you agreed to show them and when you switched them off. If you keep your intro video private, it is stored privately and only an account you send it to in a conversation can watch it, through a link that expires after 10 minutes; you can stop sharing it at any time. Your phone number, email address and CV are never published: the account you are talking to receives them only if you tap “Share my phone, email & CV” in your conversation with it — the one exception is a Zalo number you choose to show schools for urgent cover (below). Every teacher profile needs a phone number: you give it when you publish a new profile, and a profile saved without one adds it the next time it is saved — a save that only hides your profile or switches something off is never refused for it. Our staff call it only while “Our staff may call me” is on — about jobs that match your profile, and to offer to introduce you to the schools behind them; we never give your number to a school: only your Share tap does, or a Zalo number you switched on for urgent cover. Zalo for urgent cover (since 28 October 2026): while cover lessons are on, you may switch on “Let schools see my Zalo for urgent cover” and give a Vietnamese mobile number with Zalo — usually your phone number. An account registered as a school or business on eno — anyone can register one; only some have their business verified — can then ask to see it on your profile, without you sharing it in a conversation: an account whose business is not verified can see one new teacher’s number a day (all such accounts on one internet connection, two a day; one teacher’s number, by at most three such accounts a day), a verified business up to 20 a day. We record which account saw it and when — kept with your teacher profile, with that account’s name even after the account is deleted, and shown to you on the same page — and tell you in the app each time. Switch it off, or switch cover lessons off, and the number is deleted from eno; an account that already saw it keeps what it saw. If you delete your teacher profile, its record of the accounts that saw your number is no longer kept with you and is deleted no later than the next day (the in-app notices you already received stay in your notifications until you delete them or your account). If you are looking for work, “Email me jobs that match my profile” and “Our staff may call me” are on by default in the form of a new teacher profile since 25 October 2026: switch either off before you publish, or at any time later in “Teacher profile” in your account, and the unsubscribe link in any job-match email switches the emails off; an existing profile keeps the choices it saved. While either is on, your profile is compared with teaching jobs (see Anthropic under “Who else receives your data”, and “Automated decisions”). We record when each was switched on, with the version of the notice shown beside them, and when it was switched off; if a new profile is published with a switch still at its default, we also record which one was left on, and that record is included when you download your data. A teacher profile can include a CV — a PDF of up to 10 MB, kept private as described above; leave out what schools don’t need, such as health details, ID numbers or your referees’ phone numbers: you can upload it when you publish your profile or add it later (an upload your profile does not end up using is deleted automatically), you can replace or remove it at any time, and it is deleted when you delete your profile. Any signed-in account can message teachers: how many new teachers an account can start a chat with each day depends on whether it has verified its identity or its business, and an account can send a teacher at most two messages until the teacher replies (eno.vn’s own jobs desk, described below, at most five). Until an account has verified its identity, the new chats started from one internet connection also share a daily limit; to count them we keep a one-way hash of the connection’s address — never the address itself — for two days. In a conversation we show you whether the account writing to you has verified its identity or is a verified business. If you have verified your identity, your profile shows “Identity verified” — on the profile, on your profile’s card wherever it appears in a list, and to the people who message you about your profile — while your verification is current and the name on your profile matches the name on your verified document; it never shows your document or anything printed on it. You agree to this in the declaration you confirm before you upload an identity document, and we keep a record of which version you confirmed, when, and the IP address you confirmed it from. If your identity was verified under the earlier declaration (used until 16 October 2026), which did not mention “Identity verified”, it shows on the same terms and you can hide it the same way. You can hide it at any time — before you publish your profile, too — and show it again later. Whether or not it shows, a verified identity counts toward your trust score, which is public (see “Trust score”). We record when you last hid it, and when you last showed it again together with the version of the words shown beside the switch at that time; hiding it takes it off your profile, your card and those conversations within a few minutes, though a search engine may show its old copy of your profile until it visits again. When someone starts a conversation with you, or writes again after a quiet spell, we notify you in the app (and by web push if you turned notifications on), and by email while a message stays unread — at most three emails about it, which you can turn off from any of them. While you are signed in, a profile you have not finished is saved to your account as you fill it in, so you can continue it later on any device: it is stored privately on our server in Vietnam, is never published, shown to anyone else or used for job matching, and never holds your phone number, photo, intro video or any consent you give — only which job-match switches you switched off, so they stay off. We delete it when you publish the profile, when you choose “Start over” (or undo a first reading from a file), when you delete your account, or 90 days after your last change, and it is included when you download your data. If you choose “Fill it in from my CV”, the CV you choose (for a Word file, the text your browser reads from it) is read by Anthropic’s Claude AI (or Google’s Gemini, its backup) to fill in the answers you have not given yet (see Anthropic and Google under “Who else receives your data”): we keep the answers it filled in, saved to that unfinished profile for you to check and change, and a record of when you agreed and which answers it filled — never the text of the file. The phone number in your CV fills an empty phone field, and a CV that is a PDF is attached to your profile as your private CV unless you already have one; both stay private as described above, and you can change the number or replace the CV on the last step. A CV can hold sensitive personal data — about health, beliefs, ethnicity or a criminal record, ID or passport numbers — and other people’s details, such as referees’: the AI sees whatever the file holds, so remove what you would rather it did not see, or fill in the form yourself. If you tap “Improve with AI” under “About you”, Anthropic’s Claude AI (or Google’s Gemini, its backup) reads the About text as you wrote it — any sentence where we find contact details is left out — and your answers in the form about your teaching, qualifications, nationality and languages, where you live and can teach, the work you want and your headline, and suggests a better About text (see Anthropic and Google under “Who else receives your data”): it never receives the name or phone number fields of the form (a name you write in the About text goes with it), your email address, photo, intro video, CV, expected salary, start date, cover lessons or any consent you give, and neither Anthropic nor Google uses what it receives to train its AI: Anthropic deletes it within 30 days (up to 2 years if its automated checks flag the request as misuse), and Google keeps it only briefly — for up to 90 days if its automated checks flag the request as misuse. The suggestion replaces the text in the form, where you can undo or change it, and like anything you type there it is published only when you publish your profile or save your changes; we keep two records of each request, neither holding any of the text: one made before anything is sent — when you asked, the version and a fingerprint of the words shown beside the button, your language, the site, whether you used our app and how many answers were sent — and one of its outcome — whether a suggestion came back (or why not), the AI model, how many attempts it took and how many words it had; both are included when you download your data. Your profile photo is checked by Anthropic’s Claude AI (or Google’s Gemini, its backup) when you choose it, to make sure it is a real photo showing a face (a photo of you with your class is fine): it does not identify you or judge your looks, neither Anthropic nor Google uses it to train its AI, Anthropic deletes it within 30 days (up to 2 years if its automated checks flag the request as misuse) and Google keeps it only briefly — for up to 90 days if its automated checks flag the request as misuse — and we keep only the result, for up to 180 days. The same check notes how high your face sits in the photo. We save that one number with your profile, only so that cards don’t cut off your head. In December 2026 we did this for photos already on teacher profiles too. A photo that does not pass cannot be published — choose another, or tell us from the Help page if you think the check got it wrong, and a member of our team will look at it. If a photo already on a profile does not pass, we ask its teacher, in the app and by email, to change it. If your photo shows your students, make sure you have their or their parents’ permission. You can switch cover lessons off, hide “Identity verified”, hide your profile or delete it at any time from “Teacher profile” in your account.',
        vi: 'Hồ sơ giáo viên: nếu bạn tạo hồ sơ giáo viên, chúng tôi công khai những gì bạn nhập — họ tên, ảnh, video giới thiệu nếu bạn chọn hiển thị, quốc tịch, tiêu đề và phần giới thiệu, các thành phố bạn muốn làm việc, môn học và lứa tuổi bạn dạy, kinh nghiệm, bằng cấp và chứng chỉ, và mức lương mong muốn nếu bạn cung cấp — để các trường học và công ty đang tìm giáo viên có thể tìm thấy bạn. Hồ sơ giáo viên được công khai và có thể được công cụ tìm kiếm lập chỉ mục. Nếu bạn bật thêm dạy thay, các buổi bạn thường rảnh (ví dụ “sáng Thứ 2”), các khu vực bạn có thể đến và mức phí theo giờ được hiển thị trên cùng hồ sơ và bất kỳ ai xem danh sách giáo viên đều có thể lọc theo những thông tin này; chúng tôi ghi lại thời điểm bạn đồng ý hiển thị và thời điểm bạn tắt. Nếu bạn để video giới thiệu ở chế độ riêng tư, video được lưu riêng tư và chỉ tài khoản mà bạn gửi trong cuộc trò chuyện mới xem được, qua một liên kết hết hạn sau 10 phút; bạn có thể ngừng chia sẻ bất cứ lúc nào. Số điện thoại, email và CV của bạn không bao giờ được công khai: tài khoản bạn đang trò chuyện chỉ nhận được khi bạn bấm “Chia sẻ số điện thoại, email và CV” trong cuộc trò chuyện với họ — ngoại lệ duy nhất là số Zalo bạn chọn hiển thị cho các trường để dạy thay khẩn (bên dưới). Mọi hồ sơ giáo viên đều cần có số điện thoại: bạn nhập số khi đăng hồ sơ mới, và hồ sơ đã lưu mà chưa có số sẽ cần thêm số vào lần lưu tiếp theo — lần lưu chỉ để ẩn hồ sơ hoặc tắt một mục thì không bao giờ bị từ chối vì thiếu số. Nhân viên của chúng tôi chỉ gọi số này khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” đang bật — về các việc làm phù hợp với hồ sơ, và để đề nghị giới thiệu bạn với các trường đăng các việc làm đó; chúng tôi không bao giờ đưa số của bạn cho trường: chỉ khi bạn bấm Chia sẻ, hoặc số Zalo bạn đã bật cho dạy thay khẩn. Zalo cho dạy thay khẩn (từ ngày 28 tháng 10 năm 2026): khi bạn bật dạy thay, bạn có thể bật “Cho phép các trường xem số Zalo của tôi khi cần dạy thay gấp” và nhập một số di động Việt Nam có dùng Zalo — thường là số điện thoại của bạn. Khi đó, tài khoản đăng ký là trường học hoặc doanh nghiệp trên eno — ai cũng có thể đăng ký, chỉ một số đã xác minh doanh nghiệp — có thể yêu cầu xem số này trên hồ sơ của bạn mà không cần bạn chia sẻ trong cuộc trò chuyện: tài khoản chưa xác minh doanh nghiệp xem được số của một giáo viên mới mỗi ngày (tất cả các tài khoản như vậy trên một kết nối internet: hai số mỗi ngày; số của một giáo viên: tối đa ba tài khoản như vậy mỗi ngày), doanh nghiệp đã xác minh xem được tối đa 20 số mỗi ngày. Chúng tôi ghi lại tài khoản nào đã xem và khi nào — lưu cùng hồ sơ giáo viên của bạn, kèm tên tài khoản đó kể cả sau khi tài khoản bị xóa, và hiển thị cho bạn trên cùng trang — và báo cho bạn trong ứng dụng mỗi lần. Khi bạn tắt mục này, hoặc tắt dạy thay, số sẽ bị xóa khỏi eno; tài khoản đã xem vẫn giữ những gì họ đã xem. Nếu bạn xóa hồ sơ giáo viên, bản ghi các tài khoản đã xem số của bạn không còn được lưu cùng bạn và bị xóa chậm nhất vào ngày hôm sau (các thông báo trong ứng dụng bạn đã nhận vẫn nằm trong mục thông báo cho đến khi bạn xóa chúng hoặc xóa tài khoản). Nếu bạn đang tìm việc, từ ngày 25 tháng 10 năm 2026, “Gửi email cho tôi các việc làm phù hợp với hồ sơ” và “Nhân viên của chúng tôi có thể gọi cho tôi” được bật sẵn trong biểu mẫu của hồ sơ giáo viên mới: bạn có thể tắt từng mục trước khi đăng hồ sơ, hoặc bất cứ lúc nào sau đó tại mục “Hồ sơ giáo viên” trong tài khoản, và đường dẫn hủy đăng ký trong bất kỳ email gợi ý việc làm nào cũng tắt các email này; hồ sơ đã có giữ nguyên lựa chọn đã lưu. Khi một trong hai mục đang bật, hồ sơ của bạn được so sánh với các việc làm giảng dạy (xem Anthropic tại mục “Những ai khác nhận dữ liệu của bạn”, và mục “Quyết định tự động”). Chúng tôi ghi lại thời điểm mỗi mục được bật, cùng phiên bản thông báo hiển thị bên cạnh, và thời điểm mục đó được tắt; nếu hồ sơ mới được đăng khi một mục vẫn để nguyên mặc định, chúng tôi còn ghi lại mục nào được để bật, và bản ghi này có trong dữ liệu bạn tải xuống. Hồ sơ giáo viên có thể kèm CV — tệp PDF tối đa 10 MB, được giữ riêng tư như mô tả ở trên; hãy bỏ những gì trường không cần, như thông tin sức khỏe, số giấy tờ hay số điện thoại của người giới thiệu: bạn có thể tải CV lên khi đăng hồ sơ hoặc thêm sau (bản tải lên mà hồ sơ của bạn không dùng đến sẽ tự động bị xóa), bạn có thể thay hoặc gỡ CV bất cứ lúc nào, và CV bị xóa khi bạn xóa hồ sơ. Mọi tài khoản đã đăng nhập đều có thể nhắn tin cho giáo viên: số giáo viên mới mà một tài khoản được bắt đầu trò chuyện mỗi ngày tùy thuộc vào việc tài khoản đó đã xác minh danh tính hoặc doanh nghiệp hay chưa, và một tài khoản chỉ được gửi tối đa hai tin nhắn cho giáo viên cho đến khi giáo viên trả lời (bộ phận việc làm của chính eno.vn, mô tả bên dưới, tối đa năm tin nhắn). Cho đến khi tài khoản xác minh danh tính, các cuộc trò chuyện mới được bắt đầu từ cùng một kết nối internet còn dùng chung một giới hạn hằng ngày; để đếm, chúng tôi lưu một bản băm một chiều của địa chỉ kết nối — không bao giờ lưu chính địa chỉ đó — trong hai ngày. Trong cuộc trò chuyện, chúng tôi cho bạn biết tài khoản đang nhắn tin cho bạn đã xác minh danh tính hay là doanh nghiệp đã xác minh. Nếu bạn đã xác minh danh tính, hồ sơ của bạn hiển thị “Đã xác minh danh tính” — trên hồ sơ, trên thẻ hồ sơ ở mọi danh sách có hồ sơ của bạn, và với những người nhắn tin cho bạn về hồ sơ — trong thời gian việc xác minh của bạn còn hiệu lực và họ tên trên hồ sơ khớp với họ tên trên giấy tờ đã xác minh; nhãn không bao giờ hiển thị giấy tờ hay bất kỳ thông tin nào in trên đó. Bạn đồng ý với việc này trong bản cam đoan mà bạn xác nhận trước khi tải giấy tờ tùy thân lên, và chúng tôi lưu bản ghi về phiên bản bạn đã xác nhận, thời điểm xác nhận và địa chỉ IP bạn dùng khi xác nhận. Nếu danh tính của bạn được xác minh theo bản cam đoan trước đó (dùng đến ngày 16 tháng 10 năm 2026), vốn không đề cập đến nhãn “Đã xác minh danh tính”, nhãn vẫn hiển thị theo cùng điều kiện và bạn có thể ẩn nhãn theo cùng cách. Bạn có thể ẩn nhãn bất cứ lúc nào — kể cả trước khi đăng hồ sơ — và hiển thị lại sau đó. Dù nhãn có hiển thị hay không, danh tính đã xác minh vẫn được tính vào điểm uy tín của bạn, và điểm này được công khai (xem mục “Điểm uy tín”). Chúng tôi ghi lại thời điểm gần nhất bạn ẩn nhãn, và thời điểm gần nhất bạn hiển thị lại nhãn cùng phiên bản nội dung hiển thị cạnh công tắc lúc đó; khi bạn ẩn, nhãn được gỡ khỏi hồ sơ, thẻ hồ sơ và các cuộc trò chuyện đó trong vòng vài phút, dù công cụ tìm kiếm có thể vẫn hiển thị bản cũ của hồ sơ cho đến lần truy cập tiếp theo. Khi có người bắt đầu trò chuyện với bạn, hoặc nhắn lại sau một thời gian im lặng, chúng tôi thông báo cho bạn trong ứng dụng (và qua thông báo đẩy trên trình duyệt nếu bạn đã bật), và qua email khi tin nhắn vẫn chưa được đọc — tối đa ba email cho mỗi tin nhắn, bạn có thể tắt ngay trong bất kỳ email nào. Khi bạn đã đăng nhập, hồ sơ chưa hoàn tất được lưu vào tài khoản của bạn trong lúc bạn điền, để bạn có thể tiếp tục sau trên bất kỳ thiết bị nào: hồ sơ này được lưu riêng tư trên máy chủ của chúng tôi tại Việt Nam, không bao giờ được công khai, hiển thị cho người khác hay dùng để gợi ý việc làm, và không bao giờ chứa số điện thoại, ảnh, video giới thiệu hay bất kỳ sự đồng ý nào của bạn — chỉ ghi các công tắc gợi ý việc làm bạn đã tắt, để chúng vẫn tắt. Chúng tôi xóa hồ sơ này khi bạn đăng hồ sơ, khi bạn chọn “Bắt đầu lại” (hoặc hoàn tác lần đọc tệp đầu tiên), khi bạn xóa tài khoản, hoặc sau 90 ngày kể từ lần thay đổi cuối cùng, và hồ sơ này có trong dữ liệu bạn tải xuống. Nếu bạn chọn “Điền tự động từ CV của tôi”, CV bạn chọn (với tệp Word, phần văn bản do trình duyệt của bạn đọc từ tệp) được AI Claude của Anthropic (hoặc Gemini của Google, bên dự phòng) đọc để điền các câu trả lời bạn chưa nhập (xem dòng Anthropic và Google trong mục “Những ai khác nhận dữ liệu của bạn”): chúng tôi lưu các câu trả lời được điền vào hồ sơ chưa hoàn tất đó để bạn kiểm tra và sửa, cùng bản ghi thời điểm bạn đồng ý và những câu trả lời đã được điền — không bao giờ lưu nội dung của tệp. Số điện thoại trong CV được điền vào ô số điện thoại nếu ô đang trống, và CV dạng PDF được đính kèm vào hồ sơ làm CV riêng tư của bạn, trừ khi bạn đã có CV; cả hai đều được giữ riêng tư như mô tả ở trên, và bạn có thể đổi số hoặc thay CV khác ở bước cuối. CV có thể chứa dữ liệu cá nhân nhạy cảm — về sức khỏe, tín ngưỡng, dân tộc hoặc tiền án, số giấy tờ tùy thân hoặc hộ chiếu — và thông tin của người khác, như người giới thiệu: AI xem mọi thứ có trong tệp, vì vậy hãy xóa những gì bạn không muốn AI thấy, hoặc tự điền biểu mẫu. Nếu bạn bấm “Cải thiện bằng AI” dưới mục “Giới thiệu”, AI Claude của Anthropic (hoặc Gemini của Google, bên dự phòng) đọc phần giới thiệu đúng như bạn đã viết — bỏ những câu chúng tôi phát hiện có thông tin liên hệ — cùng các câu trả lời của bạn trong biểu mẫu về việc giảng dạy, bằng cấp, chứng chỉ, quốc tịch và ngôn ngữ, nơi bạn sống và có thể dạy, loại công việc bạn muốn và tiêu đề, rồi gợi ý một phần giới thiệu tốt hơn (xem dòng Anthropic và Google trong mục “Những ai khác nhận dữ liệu của bạn”): AI không bao giờ nhận mục họ tên hay số điện thoại của biểu mẫu (tên bạn tự viết trong phần giới thiệu được gửi cùng phần đó), địa chỉ email, ảnh, video giới thiệu, CV, mức lương mong muốn, ngày có thể bắt đầu, thông tin dạy thay hay bất kỳ sự đồng ý nào của bạn, và cả Anthropic lẫn Google đều không dùng những gì nhận được để huấn luyện AI: Anthropic xóa trong vòng 30 ngày (tối đa 2 năm nếu hệ thống tự động của Anthropic đánh dấu yêu cầu là lạm dụng), còn Google chỉ giữ trong thời gian ngắn — tối đa 90 ngày nếu hệ thống tự động của Google đánh dấu yêu cầu là lạm dụng. Phần gợi ý thay thế nội dung trong biểu mẫu, nơi bạn có thể hoàn tác hoặc sửa, và cũng như mọi thứ bạn nhập ở đó, phần này chỉ được công khai khi bạn đăng hồ sơ hoặc lưu thay đổi; với mỗi lần yêu cầu, chúng tôi lưu hai bản ghi, không bản ghi nào chứa văn bản: một bản ghi lập trước khi dữ liệu được gửi đi — thời điểm bạn yêu cầu, phiên bản và mã băm của nội dung hiển thị cạnh nút, ngôn ngữ của bạn, website, bạn có dùng ứng dụng của chúng tôi hay không và số câu trả lời đã gửi — và một bản ghi kết quả — có nhận được gợi ý hay không (hoặc lý do không có), mô hình AI, số lần thử và số từ của gợi ý; cả hai bản ghi đều có trong dữ liệu bạn tải xuống. Ảnh hồ sơ của bạn được AI Claude của Anthropic (hoặc Gemini của Google, bên dự phòng) kiểm tra khi bạn chọn, để bảo đảm đó là ảnh thật có khuôn mặt (ảnh bạn cùng lớp học cũng được): AI không nhận diện bạn là ai hay đánh giá ngoại hình của bạn, cả Anthropic lẫn Google đều không dùng ảnh để huấn luyện AI, Anthropic xóa ảnh trong vòng 30 ngày (tối đa 2 năm nếu hệ thống tự động của Anthropic đánh dấu yêu cầu là lạm dụng) và Google chỉ giữ ảnh trong thời gian ngắn — tối đa 90 ngày nếu hệ thống tự động của Google đánh dấu yêu cầu là lạm dụng — và chúng tôi chỉ lưu kết quả, tối đa 180 ngày. Lần kiểm tra này cũng ghi lại khuôn mặt nằm ở độ cao nào trong ảnh. Chúng tôi lưu một con số đó cùng hồ sơ của bạn, chỉ để thẻ hồ sơ không cắt mất phần đầu. Tháng 12/2026, chúng tôi cũng đã làm việc này với các ảnh có sẵn trên hồ sơ giáo viên. Ảnh không đạt không thể được đăng — hãy chọn ảnh khác, hoặc báo cho chúng tôi từ trang Trợ giúp nếu bạn cho rằng việc kiểm tra bị nhầm, và nhân viên của chúng tôi sẽ xem lại. Nếu ảnh đang có trên hồ sơ không đạt, chúng tôi đề nghị giáo viên đổi ảnh, qua ứng dụng và qua email. Nếu ảnh có học viên của bạn, hãy bảo đảm bạn đã được họ hoặc cha mẹ họ cho phép. Bạn có thể tắt dạy thay, ẩn nhãn “Đã xác minh danh tính”, ẩn hoặc xóa hồ sơ bất cứ lúc nào tại mục “Hồ sơ giáo viên” trong tài khoản.',
      },
      {
        // TEACHER JOB MESSAGES (owner, 2026-10-20) — src/lib/teachers/job-dms. The switch and its evidence: consent.ts
        // (TeacherJobDmConsent optIn/optInAt/noticeVersion/withdrawnAt, JOB_DM_NOTICE_VERSION; the page
        // /teachers/job-messages, POST /api/teachers/me/job-dms). The posts: ExternalJobPost (private, never a Listing —
        // schema.prisma — except the LinkedIn-alert job ads, owner 2026-11-11: "Amend privacy page"; job-listing.ts JOB_BOARDS.linkedin), filled by POST /api/cron/job-posts from the owner's Mac (Facebook groups), the alex@eno.vn
        // mailbox reader (LinkedIn job alerts, the team's forwarded "JOB:" emails), plus eno.vn's own live teaching
        // listings; deleted JOB_DM_RULES.retentionDays (30) after receivedAt (run.ts). What is read of the profile: gates.ts
        // MatchTeacher (livesIn, teachAreas, jobTypes, subjects, ageGroups, englishLevel, degreeLevel, certificate types,
        // yearsExperience, expectedSalaryM; cover only while on under the cover consent: coverAreas, coverSlots,
        // coverRateVnd) — on the box; TypeSafe's Jev (offer-check.ts) reads the words of a POST about to be sent, never the profile. The caps:
        // JOB_DM_RULES perDayPerKind 1, jobsPerDm 5, unansweredMax 5 (desk.ts asserts them inside each message's
        // transaction). The never-twice ledger: TeacherJobDm (FK cascade with the account). Replies: the desk's operator
        // inbox (desk.ts jobsOperatorEmail). STOP: run.ts processStops → consent withdrawal. ON BY DEFAULT since
        // 2026-10-21 (owner: "turn on for all now" — not material, their call): consent.ts enrolDefaultOn, JOB_DM_DEFAULT_ON.
        // The one notice: invite.ts (/api/cron/job-dms-invite — one in-app bell per teacher, no web push, never twice).
        en: 'Job messages for teachers: job messages are on for every teacher profile on eno.vn — since 21 October 2026, and for a new profile once it is live — until you switch off “Message me matching jobs and cover lessons in eno chat” (on the “Job messages” page of your teacher profile) or reply STOP. While they are on, our jobs desk — shown in chat as “Alex · eno.vn” — may send you automatic messages in eno.vn chat about jobs and cover lessons that fit your teacher profile. We find them in Facebook teaching-job groups, in LinkedIn job-alert emails, in job posts our team forwards to us and among eno.vn’s own job listings. The posts we collect are kept privately on our server in Vietnam: they are never published — except that a job advertised in a LinkedIn job-alert email for a role open to foreign teachers may also be listed in eno.vn’s Jobs section, like the jobs we link from job boards: its title, the employer, the city and a link to the advert, with the day of the alert; when the job closes the listing is hidden and kept on file, and its title, employer and city stay in our job-ad history for up to 24 months. Otherwise they are used only to find jobs and cover lessons for teachers with job messages on, and their content is deleted 30 days after we receive them — only a post’s identifier at its source is kept, for up to 6 months, so the same post is never sent twice. To choose the jobs for you we use where you live (in Vietnam or abroad), the places you can teach, the work you want, your subjects, age groups, English level, degree, certificate types, years of experience and expected salary — and, while cover lessons are on, your cover areas, free periods and hourly rate. This runs on our own server in Vietnam: no AI company outside Vietnam receives your profile for it. You get at most one jobs message and one cover-lesson message a day, each with at most five jobs, and at most five messages until you reply; we keep a record of the jobs we have sent you, so that none is sent twice, and it is deleted with your account. Now and then our team sends one job to every teacher with job messages on who lives in Vietnam, whatever the profile says; it counts toward the same limits. Your replies are read by our team; if a reply may be asking us to stop, we pause the messages and ask you — tap “Keep sending jobs” to get them again, and if you don’t, they switch off after 14 days. We keep the time job messages were switched on for you — by us, or by you with the version of the notice shown beside the switch — and the time they were switched off; reply STOP in that chat, or switch them off on the same page, at any time: the first message says how. We also tell each teacher once, in the app only, that job messages are on and where to switch them off. And once, if your cover lessons are on and you have never given a Zalo number for urgent cover, we tell you about it: in that chat when job messages are on and no message from us there is waiting for your reply — it then counts toward the five messages until you reply — otherwise in the app only, and never while job messages are paused; we keep when we told you, and it is included when you download your data.',
        vi: 'Tin nhắn việc làm cho giáo viên: tin nhắn việc làm được bật cho mọi hồ sơ giáo viên trên eno.vn — từ ngày 21 tháng 10 năm 2026, và với hồ sơ mới thì từ khi hồ sơ được hiển thị — cho đến khi bạn tắt “Nhắn cho tôi các việc làm và buổi dạy thay phù hợp qua tin nhắn eno” (tại trang “Tin nhắn việc làm” trong hồ sơ giáo viên) hoặc trả lời STOP. Khi mục này đang bật, bộ phận việc làm của chúng tôi — hiển thị trong tin nhắn là “Alex · eno.vn” — có thể gửi cho bạn tin nhắn tự động trong mục tin nhắn của eno.vn về các việc làm và buổi dạy thay phù hợp với hồ sơ giáo viên của bạn. Chúng tôi tìm các tin này trong các nhóm Facebook tuyển giáo viên, trong email thông báo việc làm của LinkedIn, trong các tin tuyển dụng do đội ngũ của chúng tôi chuyển đến và trong các tin tuyển dụng trên chính eno.vn. Các tin chúng tôi thu thập được lưu riêng tư trên máy chủ của chúng tôi tại Việt Nam: không bao giờ được công khai — trừ một việc làm được đăng trong email thông báo việc làm của LinkedIn, dành cho giáo viên nước ngoài, có thể được đăng thêm trong mục Việc làm của eno.vn như các việc làm chúng tôi dẫn link từ các trang tuyển dụng: tiêu đề, nhà tuyển dụng, thành phố và đường link tới tin gốc, kèm ngày của thông báo; khi việc làm kết thúc, tin được ẩn và lưu lại, còn tiêu đề, nhà tuyển dụng và thành phố được giữ trong lịch sử tin tuyển dụng của chúng tôi tối đa 24 tháng. Ngoài ra, các tin chỉ được dùng để tìm việc làm và buổi dạy thay cho những giáo viên đang bật tin nhắn việc làm, và nội dung được xóa sau 30 ngày kể từ khi chúng tôi nhận được — chỉ giữ mã định danh của tin tại nguồn, tối đa 6 tháng, để không gửi trùng một tin. Để chọn việc làm cho bạn, chúng tôi dùng nơi bạn đang sống (tại Việt Nam hay ở nước ngoài), các nơi bạn có thể dạy, loại công việc bạn muốn, môn dạy, độ tuổi học viên, trình độ tiếng Anh, bằng cấp, loại chứng chỉ, số năm kinh nghiệm và mức lương mong muốn — và, khi bạn bật dạy thay, các khu vực dạy thay, các buổi rảnh và mức phí theo giờ. Việc này chạy trên máy chủ của chính chúng tôi tại Việt Nam: không có công ty AI nào ngoài Việt Nam nhận hồ sơ của bạn cho việc này. Bạn nhận tối đa một tin nhắn việc làm và một tin nhắn dạy thay mỗi ngày, mỗi tin tối đa năm việc, và tối đa năm tin nhắn cho đến khi bạn trả lời; chúng tôi lưu bản ghi các việc làm đã gửi cho bạn để không gửi trùng, và bản ghi này được xóa cùng tài khoản của bạn. Thỉnh thoảng đội ngũ của chúng tôi gửi một việc làm cho mọi giáo viên đang bật tin nhắn việc làm và sống tại Việt Nam, bất kể hồ sơ ghi gì; tin này được tính vào cùng các giới hạn trên. Tin trả lời của bạn do đội ngũ của chúng tôi đọc; nếu một tin trả lời có thể là yêu cầu dừng, chúng tôi tạm dừng tin nhắn và hỏi bạn — chạm “Gửi tiếp việc làm” để nhận lại, nếu không, mục này sẽ tự tắt sau 14 ngày. Chúng tôi lưu thời điểm tin nhắn việc làm được bật cho bạn — do chúng tôi, hoặc do bạn cùng phiên bản thông báo hiển thị cạnh công tắc — và thời điểm mục này được tắt; bạn có thể trả lời STOP trong cuộc trò chuyện đó, hoặc tắt tại cùng trang đó, bất cứ lúc nào: tin nhắn đầu tiên sẽ hướng dẫn cách tắt. Chúng tôi cũng thông báo cho mỗi giáo viên một lần, chỉ trong ứng dụng, rằng tin nhắn việc làm đang bật và nơi để tắt. Và một lần, nếu bạn đang bật dạy thay và chưa từng đưa số Zalo cho dạy thay khẩn, chúng tôi sẽ thông báo cho bạn về mục này: trong cuộc trò chuyện đó khi tin nhắn việc làm đang bật và không có tin nhắn nào của chúng tôi ở đó đang chờ bạn trả lời — khi đó tin nhắn này được tính vào năm tin nhắn cho đến khi bạn trả lời — nếu không thì chỉ trong ứng dụng, và không bao giờ khi tin nhắn việc làm đang tạm dừng; chúng tôi lưu thời điểm đã thông báo cho bạn, và thông tin này được đưa vào khi bạn tải xuống dữ liệu của mình.',
      },
      ...(IS_SERVICES ? PRIVACY_SERVICES_COLLECT : []),
    ],
  },
  ...(IS_SERVICES ? PRIVACY_SERVICES_SECTIONS.map(([id, title, blocks]): Section => ({ id, title, blocks })) : []),
  ...(!IS_SERVICES ? PRIVACY_PARTNER_VISA_SECTIONS.map(([id, title, blocks]): Section => ({ id, title, blocks })) : []),
  {
    id: 'why-and-basis',
    title: { en: 'Why we use your data, and on what legal basis', vi: 'Vì sao chúng tôi sử dụng dữ liệu của bạn và trên cơ sở pháp lý nào' },
    blocks: [
      { en: 'To create and secure your account and let you sign in.', vi: 'Để tạo và bảo vệ tài khoản của bạn và cho phép bạn đăng nhập.' },
      { en: 'To publish your listings after automated checks, and to connect buyers with sellers.', vi: 'Để đăng tin của bạn sau các bước kiểm tra tự động, và kết nối người mua với người bán.' },
      { en: 'To verify sellers and businesses, prevent fraud and abuse, run the trust-score system, handle reports and disputes, and keep the marketplace safe for everyone using it.', vi: 'Để xác minh người bán và doanh nghiệp, ngăn chặn gian lận và lạm dụng, vận hành hệ thống điểm uy tín, xử lý báo cáo và tranh chấp, và giữ an toàn cho mọi người sử dụng sàn.' },
      { en: 'To translate listing and interface content into the language you choose.', vi: 'Để dịch nội dung tin đăng và giao diện sang ngôn ngữ bạn chọn.' },
      { en: 'To answer your questions, reports and support requests.', vi: 'Để trả lời câu hỏi, báo cáo và yêu cầu hỗ trợ của bạn.' },
      {
        // Partner leads (owner, 2026-12-15: "reach app should get the user info"): src/lib/partner-chat-leads.ts (what is sent — never a
        // message), api/partner-inbox/leads (its own token and switch); Reach, eno's own staff tool on our server, keeps it as a lead.
        // ⛔ A field added to the export is a change to this paragraph first.
        en: 'Enquiries to partner shops: some shops on eno.vn are eno’s partners. When you send a message to one of them, we record which eno.vn account wrote, your name, email address, phone number (if your account has one), your language, the listing you asked about and when you wrote, in eno’s own customer-management tool, so that our team can follow up your enquiry with the shop, contact you about it if needed, and record how it ended. The messages themselves are not copied into it.',
        vi: 'Yêu cầu gửi cửa hàng đối tác: một số cửa hàng trên eno.vn là đối tác của eno. Khi bạn nhắn tin cho một trong các cửa hàng này, chúng tôi ghi lại tài khoản eno.vn đã nhắn, tên, địa chỉ email, số điện thoại (nếu tài khoản của bạn có), ngôn ngữ của bạn, tin đăng bạn hỏi và thời điểm bạn nhắn tin vào công cụ quản lý khách hàng của riêng eno, để đội ngũ chúng tôi theo dõi yêu cầu của bạn với cửa hàng, liên hệ với bạn về yêu cầu đó khi cần và ghi lại kết quả. Bản thân nội dung tin nhắn không được sao chép vào đó.',
      },
      {
        // The Trustpilot invite (owner, 2026-11-17 — not material, in-app bell only): src/lib/trustpilot-invite.ts (who,
        // when, the 'trustpilot_invited' record) and /api/cron/trustpilot-invite. No new recipient: nothing goes to Trustpilot.
        en: 'Once per account, as part of the service: from a week after your first message about a listing or after you first post a listing that is then published, whichever comes first, one notification on eno.vn asks whether you would review eno on Trustpilot. Nothing is offered for a review, and we send Trustpilot nothing about you. We keep a record that we asked — even if you delete the notification — so we never ask twice; it is deleted with your account.',
        vi: 'Mỗi tài khoản một lần, như một phần của dịch vụ: từ một tuần sau khi bạn gửi tin nhắn đầu tiên về một tin đăng hoặc sau khi bạn đăng tin đầu tiên mà sau đó được hiển thị (tùy việc nào đến trước), một thông báo trên eno.vn hỏi bạn có muốn đánh giá eno trên Trustpilot không. Không có quà tặng hay ưu đãi nào cho việc đánh giá, và chúng tôi không gửi cho Trustpilot bất kỳ dữ liệu nào về bạn. Chúng tôi lưu lại việc đã hỏi — kể cả khi bạn xóa thông báo — để không bao giờ hỏi lại; bản ghi này bị xóa cùng tài khoản của bạn.',
      },
      {
        // ⚖️ GOOGLE'S ADS FOR EVERY WEBSITE VISITOR (2026-11-30, owner: "no need to ask just serve everyone"; the Quy chế's
        // version 9). A purpose stated as a fact, deliberately WITHOUT a legal basis: none of the grounds the closing paragraph
        // lists (contract, legal obligation, emergency, a state authority's request) has been confirmed for it — counsel's
        // call, not this page's. The closing paragraph carves it out of "the basis for all of this is your consent" by name.
        // ⚖️ AND THE APPS (the Quy chế's version 10, owner 2026-11-30): the same purpose, always non-personalised there — still
        // no legal basis claimed (legal-basis.ts: none is confirmed for the device identifiers either).
        en: 'For every visitor of the website, whatever they choose in the cookie settings, and in the eno apps from iOS app version 1.4 and Android app version 1.0.6: to show Google’s ads (Google AdSense) in fixed, labelled places — non-personalised unless Advertising is on, and always non-personalised in the apps — which helps pay for the service (see “Cookies, tracking and your device”).',
        vi: 'Với mọi người truy cập website, bất kể lựa chọn trong phần cài đặt cookie, và trong ứng dụng eno từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android: để hiển thị quảng cáo của Google (Google AdSense) tại các vị trí cố định, có gắn nhãn — quảng cáo không được cá nhân hóa trừ khi bạn bật Quảng cáo, và luôn không được cá nhân hóa trong ứng dụng — góp phần chi trả cho dịch vụ (xem mục “Cookie, theo dõi và thiết bị của bạn”).',
      },
      {
        // Google AdSense under Advertising since 2026-11-30: version 8 made the third use "let Google show ads"; version 9 (the
        // same day) shows them to everyone, so the use is now only their PERSONALISATION.
        en: 'With your consent only, asked for separately: to personalise what you see using your own activity on this site; to measure the service with Google Analytics and Microsoft Clarity, and with our own count of visit outcomes; and, under Advertising, to send advertising measurement signals to Meta and TikTok (and to Google, when Analytics is on as well) and to let Google personalise the ads it shows on this site (Google AdSense). Those three are described under “Cookies, tracking and your device”.',
        vi: 'Chỉ khi có sự đồng ý của bạn, được hỏi riêng cho từng mục: cá nhân hóa nội dung bạn thấy dựa trên chính hoạt động của bạn trên website; đo lường dịch vụ bằng Google Analytics, Microsoft Clarity và số liệu kết quả lượt truy cập của chính chúng tôi; và, trong mục Quảng cáo, gửi tín hiệu đo lường quảng cáo cho Meta và TikTok (và cho Google, khi Phân tích cũng được bật) và cho phép Google cá nhân hóa quảng cáo hiển thị trên website này (Google AdSense). Ba mục này được trình bày tại phần “Cookie, theo dõi và thiết bị của bạn”.',
      },
      // Price-drop alerts for saved listings (owner, 2026-11-17 — explicit opt-in): src/lib/price-alerts.ts.
      {
        en: 'With your consent only, given with its own switch on the Saved page: to tell you when a listing you saved drops in price (see “Saved listings”).',
        vi: 'Chỉ khi có sự đồng ý của bạn, được đưa ra bằng công tắc riêng tại trang Tin đã lưu: để báo cho bạn khi một tin bạn đã lưu được giảm giá (xem mục “Tin đã lưu”).',
      },
      ...(IS_SERVICES ? PRIVACY_SERVICES_PURPOSES : []),
      {
        // The two opt-ins of the teacher profile (TeacherProfile.matchEmailOptIn / staffContactOptIn), each stamped with
        // the AI notice it was given under (src/lib/teachers/publish.ts optInWrites) — both editions: one database.
        // ⚖️ ON BY DEFAULT in a NEW profile's form since 2026-10-25 (owner — accepted risk, the dossier's [OWNER DECISION
        // 2026-10-22]): "consent only" would claim an act a teacher who left the default on never made, so the purpose says
        // what counts as the consent — leaving a switch on and publishing — and that it is off-able before Publish too.
        en: 'With a teacher’s consent, given in the teacher profile with two switches — in the form of a new profile both are on by default since 25 October 2026, so leaving one on and publishing counts as that consent; a teacher can switch either off before publishing or at any time after: to compare the profile with teaching jobs and suggest the ones that fit, by email or through a call from our staff to the teacher’s phone number (see “Teacher profiles” and “Automated decisions”).',
        vi: 'Với sự đồng ý của giáo viên, được đưa ra trong hồ sơ giáo viên bằng hai công tắc — từ ngày 25 tháng 10 năm 2026, cả hai được bật sẵn trong biểu mẫu của hồ sơ mới, nên việc để nguyên một công tắc ở trạng thái bật và đăng hồ sơ được coi là sự đồng ý đó; giáo viên có thể tắt từng công tắc trước khi đăng hoặc bất cứ lúc nào sau đó: để so sánh hồ sơ với các việc làm giảng dạy và gợi ý những việc làm phù hợp, qua email hoặc qua cuộc gọi từ nhân viên của chúng tôi tới số điện thoại của giáo viên (xem mục “Hồ sơ giáo viên” và “Quyết định tự động”).',
      },
      {
        // Job messages (TeacherJobDmConsent — src/lib/teachers/job-dms/consent.ts): ON by default since 2026-10-21
        // (JOB_DM_DEFAULT_ON — the owner's call), off by the teacher's own switch or a STOP; apart from the two opt-ins above.
        en: 'For every teacher profile, as part of the teacher service, until the teacher switches it off on the “Job messages” page or replies STOP: to send them automatic messages in eno.vn chat about jobs and cover lessons that fit their profile (see “Job messages for teachers” and “Automated decisions”).',
        vi: 'Với mọi hồ sơ giáo viên, như một phần của dịch vụ dành cho giáo viên, cho đến khi giáo viên tắt tại trang “Tin nhắn việc làm” hoặc trả lời STOP: để gửi cho giáo viên tin nhắn tự động trong mục tin nhắn của eno.vn về các việc làm và buổi dạy thay phù hợp với hồ sơ (xem mục “Tin nhắn việc làm cho giáo viên” và “Quyết định tự động”).',
      },
      {
        // "Identity verified" (owner, 2026-10-15; AUTOMATIC since 2026-10-16): the consent is clause (5) of the identity
        // declaration, identity-v2 (src/lib/compliance/declaration-text.ts), affirmed before any document is uploaded and
        // kept per identity row — identity_verifications.declarationVersion / declarationHash / declaredAt / declarationIp.
        // No switch grants it any more; the teacher's switch HIDES it (TeacherProfile.identityMarkWithdrawnAt) and shows
        // it again (identityMarkAt + identityMarkNoticeVersion — src/lib/teachers/publish.ts saveTeacherIdentityMark).
        // ⚠️ The identity-v1 cohort never affirmed clause (5) and shows on the same terms (owner: "Show theirs too" — an
        // accepted risk, docs/compliance/pdpl-dossier-draft.md purpose 8b): the second sentence says so rather than
        // letting "with a teacher's consent" claim it for them.
        en: 'With a teacher’s consent, given in the declaration they confirm before uploading an identity document: to show “Identity verified” on their teacher profile, on its card in lists and to the people who message them about it, while their verification is current — they can hide it at any time in the teacher profile. Teachers whose identity was verified under the earlier declaration (used until 16 October 2026), which did not ask for this, show it on the same terms and can hide it the same way.',
        vi: 'Với sự đồng ý của giáo viên, được đưa ra trong bản cam đoan mà giáo viên xác nhận trước khi tải giấy tờ tùy thân lên: để hiển thị “Đã xác minh danh tính” trên hồ sơ giáo viên, trên thẻ hồ sơ trong các danh sách và với những người nhắn tin cho giáo viên về hồ sơ, trong thời gian việc xác minh còn hiệu lực — giáo viên có thể ẩn nhãn bất cứ lúc nào trong hồ sơ giáo viên. Với giáo viên có danh tính được xác minh theo bản cam đoan trước đó (dùng đến ngày 16 tháng 10 năm 2026), vốn không hỏi điều này, nhãn cũng hiển thị theo cùng điều kiện và có thể ẩn theo cùng cách.',
      },
      {
        // ⚠️ "EACH IS OFF UNTIL YOU TURN IT ON" STOPPED BEING TRUE OF EVERY OPTIONAL USE on 2026-10-16: "Identity verified"
        // shows once the identity is verified (the purpose above), so it is carved out by name — a general promise is the
        // sentence a reader holds us to, and nothing mark-specific would have flagged it (page.test.tsx pins the carve-out).
        // ⚖️ A SECOND CARVE-OUT since 2026-10-25: the two job-match switches start ON in a new teacher profile's form (owner:
        // "all toggles should be on by default" — accepted risk, the dossier's [OWNER DECISION 2026-10-22]), so they are
        // named here as well; job messages need none — their basis is the teacher service, not consent (the purpose above).
        en: 'The basis for all of this is your consent: expressed by a clear action, asked for separately for each purpose that needs it — each optional use has its own switch, and each is off until you turn it on — except “Identity verified” on a teacher profile: its consent is part of the identity declaration you confirm before uploading, together with the verification itself (an identity verified under the earlier declaration, which did not mention it, shows too — see “Teacher profiles”), so it shows once your identity is verified, and you can hide it at any time (see above); and except the two job-match switches of a new teacher profile, which are on by default in its form since 25 October 2026 — you can switch either off before you publish and at any time after (see “Teacher profiles”); and except Google’s ads on the website and in the eno apps, which are shown to every visitor whatever they choose — only their personalisation depends on your Advertising choice, and in the apps they are never personalised (see “Cookies, tracking and your device”). Consent is withdrawable at any time without losing access to the parts of the service that do not depend on it. Where Vietnamese law allows processing without consent we rely only on the narrow grounds it lists — performing a contract you asked us to perform, meeting a legal obligation such as keeping e-commerce records, protecting someone’s life or health in an emergency, and answering a lawful request from a competent state authority. We do not sell personal data and we do not trade in it: Vietnamese law prohibits it, and so do our own rules.',
        vi: 'Cơ sở cho tất cả các hoạt động trên là sự đồng ý của bạn: được thể hiện bằng một hành động rõ ràng, được hỏi riêng cho từng mục đích cần đồng ý — mỗi mục tùy chọn có công tắc riêng và đều tắt cho đến khi bạn bật — trừ nhãn “Đã xác minh danh tính” trên hồ sơ giáo viên: sự đồng ý cho nhãn này nằm trong bản cam đoan danh tính mà bạn xác nhận trước khi tải giấy tờ lên, cùng với việc xác minh (danh tính đã được xác minh theo bản cam đoan trước đây, vốn không nhắc đến nhãn này, cũng hiển thị — xem mục “Hồ sơ giáo viên”), nên nhãn hiển thị khi danh tính của bạn đã được xác minh, và bạn có thể ẩn nhãn bất cứ lúc nào (xem ở trên); và trừ hai công tắc gợi ý việc làm của hồ sơ giáo viên mới, được bật sẵn trong biểu mẫu từ ngày 25 tháng 10 năm 2026 — bạn có thể tắt từng công tắc trước khi đăng hồ sơ và bất cứ lúc nào sau đó (xem mục “Hồ sơ giáo viên”); và trừ quảng cáo của Google trên website và trong ứng dụng eno, được hiển thị cho mọi người truy cập bất kể lựa chọn của họ — chỉ việc cá nhân hóa quảng cáo phụ thuộc vào lựa chọn Quảng cáo của bạn, và trong ứng dụng, quảng cáo không bao giờ được cá nhân hóa (xem mục “Cookie, theo dõi và thiết bị của bạn”). Sự đồng ý có thể được rút lại bất cứ lúc nào mà không mất quyền sử dụng những phần dịch vụ không phụ thuộc vào sự đồng ý đó. Trong những trường hợp pháp luật Việt Nam cho phép xử lý không cần sự đồng ý, chúng tôi chỉ dựa vào các căn cứ hẹp được pháp luật liệt kê — thực hiện hợp đồng bạn yêu cầu, thực hiện nghĩa vụ pháp lý như lưu trữ dữ liệu giao dịch thương mại điện tử, bảo vệ tính mạng, sức khỏe của một người trong tình huống khẩn cấp, và đáp ứng yêu cầu hợp pháp của cơ quan nhà nước có thẩm quyền. Chúng tôi không bán và không mua bán dữ liệu cá nhân: pháp luật Việt Nam cấm hành vi này, và quy định của chính chúng tôi cũng cấm.',
      },
    ],
  },
  {
    id: 'automated',
    title: { en: 'Automated decisions, and how to ask for a person', vi: 'Quyết định tự động và cách yêu cầu người xem xét' },
    blocks: [
      {
        en: 'Some decisions on this platform are made, or first made, by automated systems. You have the right to object to automated processing and to ask for a person to review a decision that affects you.',
        vi: 'Một số quyết định trên nền tảng được đưa ra, hoặc đưa ra trước tiên, bởi hệ thống tự động. Bạn có quyền phản đối việc xử lý tự động và yêu cầu một người xem xét lại quyết định ảnh hưởng đến bạn.',
      },
      {
        // src/lib/publish-guard.ts:42 PublishBlockCode — identity_*, account_restricted, photos_min, banned_words,
        // contact_in_text, contact_in_name, duplicate_listing (src/lib/duplicate-guard.ts), location_required, photo_not_allowed
        // + the listing guard (src/lib/listing-guard.ts, 2026-11-22): price_required (no model), not_a_listing + price_placeholder
        // (TypeSafe Jev on the words; the RECIPIENTS row).
        // + /api/upload's photo_flyer / photo_contact (src/lib/listing-photo-check.ts: two reads that agree; a guest's photo
        // is read from the cache only — listing-photo-verdict.ts cacheOnly; a job may show a logo, never contact details).
        en: 'Publish checks: before a listing goes live, automated checks look for prohibited words, contact details placed in the listing text or your display name, too few distinct photos for the category, a missing location, a price under 1,000 đ on something offered for sale, rent or hire, a copy of a listing you already have live, and whether your account may publish. An AI model (Anthropic’s Claude, with Google Gemini as backup) also looks at each photo you add — when you are signed in, or when the same photo was checked before — for a flyer or other advertisement, or a phone number or other contact details on it (on a job listing, only contact details count); a photo is refused only when two separate checks agree, and it is marked so you can replace it. Another AI model (TypeSafe’s Jev) reads the words of a listing when you post it and when you change its words, price or type, and the listing is refused when it reads as an advertisement for a business or an event rather than an offer, or when its price reads as a placeholder rather than the real price. A listing that fails is not published, and you are told why so you can fix it.',
        vi: 'Kiểm tra khi đăng tin: trước khi tin đăng được hiển thị, hệ thống tự động kiểm tra từ ngữ bị cấm, thông tin liên hệ đặt trong nội dung tin hoặc tên hiển thị, số ảnh khác nhau chưa đủ theo danh mục, thiếu vị trí, giá dưới 1.000 đ cho món đồ hay dịch vụ được bán hoặc cho thuê, tin trùng với tin bạn đang hiển thị, và việc tài khoản của bạn có được phép đăng tin hay không. Một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) cũng xem từng ảnh bạn thêm — khi bạn đã đăng nhập, hoặc khi cùng ảnh đó đã được kiểm tra trước đây — để phát hiện tờ rơi hay quảng cáo khác, hoặc số điện thoại hay thông tin liên hệ khác trên ảnh (với tin tuyển dụng, chỉ tính thông tin liên hệ); ảnh chỉ bị từ chối khi hai lần kiểm tra riêng biệt cùng kết luận, và được đánh dấu để bạn thay ảnh khác. Một mô hình AI khác (Jev của TypeSafe) đọc nội dung chữ của tin khi bạn đăng và khi bạn sửa nội dung, giá hay loại tin, và tin bị từ chối khi nội dung giống quảng cáo cho cửa hàng hay sự kiện thay vì một món đồ hoặc dịch vụ cụ thể, hoặc khi giá có vẻ không phải giá thật. Tin không đạt sẽ không được đăng và bạn được thông báo lý do để chỉnh sửa.',
      },
      {
        // src/lib/ai-moderation.ts:13-21 — auto-HIDES on a high-confidence hit, files an admin report,
        // notifies the seller, never moves trust on its own. + the photo pass (src/lib/listing-photo-pass.ts): HOLD when every
        // photo is refused (released by itself on a real photo), STRIP otherwise (kept 180 days, a tombstone; restored by
        // Admin › Catalogue › Listing photos "Photo is fine"), a bell each time; teachers have their own check (below).
        // ⛔ "no longer shown", never "not public": the kept object stays in the public listings bucket until its tombstone.
        en: `AI moderation: after a listing is published, an AI model (Anthropic’s Claude, with Google Gemini as backup) may check its text and photos for prohibited goods. A high-confidence match hides the listing at once, opens a report for our team and notifies the seller. It does not change anyone’s trust score by itself — only a report our team confirms does. The photo check described under “Publish checks” also runs on published listings: a listing whose photos are all flyers or show contact details may be hidden until its seller adds a real photo — it then goes live again by itself — and in any other listing such photos may be removed. A removed photo is no longer shown on ${S}; it is kept for up to 180 days so that our team can restore it if the check was wrong, then deleted. The seller is notified each time and can ask from the Help page for a member of our team to look again.`,
        vi: `Kiểm duyệt bằng AI: sau khi tin được đăng, một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) có thể kiểm tra nội dung và ảnh của tin để phát hiện hàng hóa bị cấm. Khi kết quả khớp với độ tin cậy cao, tin đăng bị ẩn ngay, một báo cáo được mở cho đội ngũ của chúng tôi và người bán được thông báo. Việc này tự nó không làm thay đổi điểm uy tín của ai — chỉ báo cáo đã được đội ngũ của chúng tôi xác nhận mới có tác động đó. Việc kiểm tra ảnh nêu ở mục “Kiểm tra khi đăng tin” cũng được thực hiện với các tin đã đăng: tin có toàn bộ ảnh là tờ rơi hoặc có thông tin liên hệ có thể bị ẩn cho đến khi người bán thêm một ảnh chụp thật — sau đó tin tự hiển thị lại — còn ở các tin khác, những ảnh như vậy có thể bị gỡ khỏi tin. Ảnh đã bị gỡ không còn được hiển thị trên ${S}; ảnh được lưu tối đa 180 ngày để đội ngũ của chúng tôi có thể khôi phục nếu việc kiểm tra bị nhầm, sau đó bị xóa. Mỗi lần như vậy người bán đều được thông báo và có thể đề nghị từ trang Trợ giúp để nhân viên của chúng tôi xem lại.`,
      },
      {
        // src/app/api/admin/ai-review/route.ts:16-20 ("STRICTLY ADVISORY: nothing here mutates the case") — it
        // only caches its suggestion on the report; "Use suggestion" (components/admin/moderation-client.tsx:207)
        // pre-selects a severity and focuses a verdict button, which the moderator still has to press.
        en: 'AI review of reports: when our team reviews a report or a dispute, a moderator may ask an AI model (Anthropic’s Claude, with Google Gemini as backup) to read the case — what is sent is listed for Anthropic and Google under “Who else receives your data” — and suggest an outcome. The suggestion is advisory only: it does not decide or change anything in the case by itself, and a member of our team reads the evidence and makes the decision.',
        vi: 'Hỗ trợ xem xét báo cáo bằng AI: khi đội ngũ của chúng tôi xem xét một báo cáo hoặc tranh chấp, người kiểm duyệt có thể nhờ một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) đọc hồ sơ vụ việc — dữ liệu được gửi đi được liệt kê ở dòng Anthropic và Google trong mục “Những ai khác nhận dữ liệu của bạn” — và gợi ý hướng xử lý. Gợi ý này chỉ mang tính tham khảo: tự nó không quyết định hay thay đổi điều gì trong vụ việc, và một nhân viên của chúng tôi xem xét bằng chứng và đưa ra quyết định.',
      },
      {
        // The bar: src/lib/teachers/match-io.ts MATCH_MIN_SCORE (70). The email: src/lib/teachers/match-emails.ts
        // MATCH_EMAIL_RULES (perEmail 5, cooldownMs 3 days). Who is matched: profile.ts aiMatchConsented. The staff list:
        // scripts/teachers-match.ts (staff-call opt-ins only). The unsubscribe: api/unsubscribe (list=teacher-matches).
        // ON BY DEFAULT in a NEW profile's form since 2026-10-25 (owner — accepted risk): "while … on", never "if … asks".
        en: 'Teacher job matching: while a teacher has job matches on (in the form of a new teacher profile they are on by default), an AI model (Anthropic’s Claude) compares their profile with new teaching jobs and scores the fit. A job that scores 70 or more becomes a suggestion: while the teacher’s “Email me jobs that match my profile” is on, it is emailed to them (at most five jobs per email, at most one email every three days), and, while their “Our staff may call me” is on, listed for our staff, who may call the teacher about it. It only decides which jobs we suggest — schools never see the score, and no application is made on anyone’s behalf. Switching both choices off in the teacher profile stops it; the unsubscribe link in an email stops the emails.',
        vi: 'So khớp việc làm cho giáo viên: khi giáo viên đang bật gợi ý việc làm (trong biểu mẫu của hồ sơ giáo viên mới, mục này được bật sẵn), một mô hình AI (Claude của Anthropic) so sánh hồ sơ của giáo viên với các việc làm giảng dạy mới và chấm điểm mức độ phù hợp. Việc làm đạt từ 70 điểm trở lên trở thành một gợi ý: khi mục “Gửi email cho tôi các việc làm phù hợp với hồ sơ” của giáo viên đang bật, gợi ý được gửi qua email cho giáo viên (tối đa năm việc làm mỗi email, tối đa một email mỗi ba ngày), và khi mục “Nhân viên của chúng tôi có thể gọi cho tôi” đang bật, được đưa vào danh sách để nhân viên có thể gọi cho giáo viên về việc làm đó. Việc chấm điểm chỉ quyết định những việc làm chúng tôi gợi ý — trường học không bao giờ thấy điểm số, và không có đơn ứng tuyển nào được nộp thay cho bất kỳ ai. Tắt cả hai lựa chọn trong hồ sơ giáo viên sẽ dừng việc này; đường dẫn hủy đăng ký trong email sẽ dừng các email.',
      },
      {
        // src/lib/teachers/job-dms: extract.ts (the rules read the post; denyReason drops a gender / age / race /
        // nationality ask, a candidate fee, adult venues) · facts.ts · offer-check.ts (Jev may HOLD a post the rules passed,
        // POSTS only) · gates.ts (the profile is compared by fixed rules; a requirement or pay the post states must be met,
        // nothing it does not state blocks) · the score ranks the jobs that passed and is never shown (TeacherJobDm.score) ·
        // STOP (run.ts processStops) and the switch (consent.ts) stop it.
        en: 'Job messages for teachers: for every teacher with job messages on — they are on until the teacher switches them off — our own server in Vietnam reads job and cover-lesson posts and picks the ones that fit the teacher’s profile. Fixed rules read each post — what kind of post it is, where and when the work is, the pay and what it asks for. Before a post from a Facebook group or one our team forwarded is offered, an AI model (TypeSafe AI’s Jev) also checks its words, with digits, links and email addresses taken out automatically (a name written in the post may remain), to confirm that it really offers teaching work; if it clearly does not, the post is not sent. When that check cannot be made, the fixed rules decide alone. The model never receives the teacher’s profile. The profile is compared with the posts by fixed rules. A post is offered only when it fits what the teacher has said: the places they can teach, the work they want and, where the post states them, its requirements and pay; a post that asks for a particular gender, age, race or nationality, or charges candidates a fee, is never sent — nor is one that names a nationality, gender or age in a way the rules cannot tell apart from such a request. It only decides which jobs we message the teacher about — no score is shown to anyone, and no application is made on anyone’s behalf. Replying STOP in the chat, or switching it off on the “Job messages” page, stops it.',
        vi: 'Tin nhắn việc làm cho giáo viên: với mọi giáo viên đang bật tin nhắn việc làm — mục này được bật cho đến khi giáo viên tắt — máy chủ của chính chúng tôi tại Việt Nam đọc các tin tuyển dụng và tin nhờ dạy thay, rồi chọn những tin phù hợp với hồ sơ của giáo viên. Các quy tắc cố định đọc từng tin — đó là loại tin gì, công việc ở đâu và khi nào, mức lương và yêu cầu. Trước khi một tin từ nhóm Facebook hoặc tin do đội ngũ của chúng tôi chuyển đến được gửi cho giáo viên, một mô hình AI (Jev của TypeSafe AI) cũng kiểm tra nội dung tin, sau khi hệ thống tự động bỏ các chữ số, đường link và địa chỉ email (tên người được viết trong tin có thể vẫn còn), để xác nhận tin thực sự tuyển người dạy; nếu rõ ràng không phải, tin sẽ không được gửi. Khi không thể thực hiện bước kiểm tra này, chỉ các quy tắc cố định quyết định. Mô hình không bao giờ nhận được hồ sơ của giáo viên. Hồ sơ được so sánh với các tin bằng quy tắc cố định. Một tin chỉ được gửi khi phù hợp với những gì giáo viên đã cho biết: các nơi có thể dạy, loại công việc mong muốn và, khi tin có nêu, các yêu cầu và mức lương của tin; tin nào yêu cầu một giới tính, độ tuổi, chủng tộc hay quốc tịch cụ thể, hoặc thu phí ứng viên, sẽ không bao giờ được gửi — cũng như tin nêu quốc tịch, giới tính hay độ tuổi theo cách mà các quy tắc không phân biệt được với một yêu cầu như vậy. Việc này chỉ quyết định những việc làm chúng tôi nhắn cho giáo viên — không ai được xem điểm số, và không có đơn ứng tuyển nào được nộp thay cho bất kỳ ai. Trả lời STOP trong cuộc trò chuyện, hoặc tắt tại trang “Tin nhắn việc làm”, sẽ dừng việc này.',
      },
      {
        // api/teachers/me/import → import-map.ts mergeImport (fills only EMPTY answers of the unfinished profile; the
        // experience band is worked out from the dates and flagged "check it"); nothing is published by it.
        en: 'Filling in a teacher profile from a CV: when you ask, an AI model (Anthropic’s Claude, with Google Gemini as backup) reads the CV you choose and suggests answers for your teacher profile. It decides nothing about you: its answers only fill questions you have not answered yet, you check and change them, and nothing is published until you publish your profile.',
        vi: 'Điền hồ sơ giáo viên từ CV: khi bạn yêu cầu, một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) đọc CV bạn chọn và gợi ý câu trả lời cho hồ sơ giáo viên của bạn. Mô hình không quyết định điều gì về bạn: các câu trả lời chỉ điền vào những câu hỏi bạn chưa trả lời, bạn kiểm tra và sửa, và không có gì được công khai cho đến khi bạn đăng hồ sơ.',
      },
      {
        // src/lib/teachers/photo-check.ts (the decision is code's, from three facts the model reports) → photo-verdict.ts;
        // the human route: Admin › Catalogue › Teacher photos "Photo is fine" (an audit row every check honours).
        en: 'Teacher profile photos: an AI model (Anthropic’s Claude, with Google Gemini as backup) checks that the photo you choose for a teacher profile is a real photo showing a face — a photo of you with your class passes; a drawing, a game or film character, a logo, a picture with no face, or one where only young children can be seen does not. A photo that does not pass cannot be your profile photo; it decides nothing else about you. You can choose another, or ask from the Help page for a member of our team to look at it — they can approve it.',
        vi: 'Ảnh hồ sơ giáo viên: một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) kiểm tra ảnh bạn chọn cho hồ sơ giáo viên là ảnh thật có khuôn mặt — ảnh bạn cùng lớp học là đạt; hình vẽ, nhân vật trò chơi hoặc phim, logo, hình không có khuôn mặt, hay ảnh chỉ thấy trẻ nhỏ là không đạt. Ảnh không đạt không thể làm ảnh hồ sơ của bạn; việc kiểm tra không quyết định điều gì khác về bạn. Bạn có thể chọn ảnh khác, hoặc đề nghị từ trang Trợ giúp để nhân viên của chúng tôi xem lại — họ có thể chấp thuận ảnh.',
      },
      {
        // api/teachers/me/bio-rewrite → src/lib/teachers/bio-ai.ts rewriteTeacherBio → bio-context.ts acceptTeacherBio (an
        // answer stating a number, a named exam or certificate, a degree, "certified" or "native speaker" the input does
        // not support is refused and never shown); the answer only replaces the form's text (teacher-form.tsx, with Undo)
        // — no write, no score, nothing shown to anyone else — and the teacher publishes or saves it, or not.
        en: 'Improving a teacher’s “About you” text: when you ask, an AI model (Anthropic’s Claude, with Google Gemini as backup) reads your About text and some of your answers in the teacher profile form (see “Teacher profiles”) and suggests a better About text. It decides nothing about you: the suggestion only replaces the text in the form, you read it and can change or undo it, and nothing is published until you publish your profile or save your changes.',
        vi: 'Cải thiện phần “Giới thiệu” của giáo viên: khi bạn yêu cầu, một mô hình AI (Claude của Anthropic, dự phòng là Google Gemini) đọc phần giới thiệu và một số câu trả lời của bạn trong biểu mẫu hồ sơ giáo viên (xem mục “Hồ sơ giáo viên”), rồi gợi ý một phần giới thiệu tốt hơn. Mô hình không quyết định điều gì về bạn: gợi ý chỉ thay thế nội dung trong biểu mẫu, bạn đọc, có thể sửa hoặc hoàn tác, và không có gì được công khai cho đến khi bạn đăng hồ sơ hoặc lưu thay đổi.',
      },
      {
        // src/lib/trust-math.ts:15-45 (V: phone, a LIVE verified identity — deriveVerification over identity_verifications,
        // lapses on expiry/revocation — and age · Q: reviews, responsiveness,
        // freshness · T: transactions · C: confirmed reports) · publish-guard.ts:218 (Restricted can't post)
        en: 'Trust score: every seller has a trust score calculated automatically from a verified phone number, a verified identity (while it is current), account age, reviews, how quickly they reply, whether their listings are kept up to date, completed transactions and confirmed reports. It is shown on listings and is one of the factors in the order of browse results (see /legal/ranking and /trust). An account whose score falls into the lowest band cannot publish new listings until it recovers.',
        vi: 'Điểm uy tín: mỗi người bán có một điểm uy tín được tính tự động dựa trên số điện thoại đã xác minh, danh tính đã xác minh (khi còn hiệu lực), thời gian sử dụng tài khoản, đánh giá, tốc độ phản hồi, việc cập nhật tin đăng, số giao dịch đã hoàn tất và các báo cáo đã được xác nhận. Điểm được hiển thị trên tin đăng và là một trong các yếu tố sắp xếp kết quả khi duyệt tin (xem /legal/ranking và /trust). Tài khoản có điểm rơi vào nhóm thấp nhất không thể đăng tin mới cho đến khi điểm được phục hồi.',
      },
      PHONE
        ? {
            en: `To ask for a person to review any of these decisions, write to ${PRIVACY_EMAIL} or call ${PHONE}, and say which listing or decision you mean. A member of our team will look at it and tell you the outcome.`,
            vi: `Để yêu cầu một người xem xét lại bất kỳ quyết định nào ở trên, vui lòng gửi email tới ${PRIVACY_EMAIL} hoặc gọi ${PHONE} và cho biết tin đăng hoặc quyết định liên quan. Một nhân viên của chúng tôi sẽ xem xét và thông báo kết quả cho bạn.`,
          }
        : {
            en: `To ask for a person to review any of these decisions, write to ${PRIVACY_EMAIL} and say which listing or decision you mean. A member of our team will look at it and tell you the outcome.`,
            vi: `Để yêu cầu một người xem xét lại bất kỳ quyết định nào ở trên, vui lòng gửi email tới ${PRIVACY_EMAIL} và cho biết tin đăng hoặc quyết định liên quan. Một nhân viên của chúng tôi sẽ xem xét và thông báo kết quả cho bạn.`,
          },
    ],
  },
  {
    id: 'where-stored',
    title: { en: 'Where your data is stored', vi: 'Dữ liệu của bạn được lưu ở đâu' },
    blocks: [
      {
        // Self-hosted on the VN origin: infra/vn-node/apps.compose.yml:2, nginx/eno.conf:2, bootstrap.sh:3-11
        // · DB + storage on the box: infra/vn-node/eno-backup.README.md, eno-storage-backup.sh:12-14
        // · backups: eno-backup.sh:101 ("Bizfly Simple Storage HCM1"), save-bizfly-keys.sh:25
        // (hcm.ss.bfcplatform.vn), eno-backup.README.md:5 ("VN-resident"). ⚠️ The CITY of the primary
        // server is not recorded in the repo — only "Vietnam" is said for it.
        en: 'The database behind this site, the files you upload — listing photos and videos, and the private documents described above — and the servers that run the site are on our own server in Vietnam. Every night the database and those files are backed up to a storage provider in Vietnam (Bizfly Simple Storage, in Ho Chi Minh City).',
        vi: 'Cơ sở dữ liệu của website, các tệp bạn tải lên — ảnh và video tin đăng, cùng các giấy tờ riêng tư nêu trên — và các máy chủ vận hành website đều đặt trên máy chủ của chính chúng tôi tại Việt Nam. Hằng đêm, cơ sở dữ liệu và các tệp đó được sao lưu sang một nhà cung cấp lưu trữ tại Việt Nam (Bizfly Simple Storage, tại Thành phố Hồ Chí Minh).',
      },
      {
        en: 'Some of the services listed under “Who else receives your data” work outside Vietnam; what that means is set out under “Processing outside Vietnam”.',
        vi: 'Một số dịch vụ được liệt kê tại phần “Những ai khác nhận dữ liệu của bạn” hoạt động ngoài Việt Nam; ý nghĩa của việc này được trình bày tại phần “Xử lý dữ liệu ngoài Việt Nam”.',
      },
    ],
  },
  {
    id: 'recipients',
    title: { en: 'Who else receives your data', vi: 'Những ai khác nhận dữ liệu của bạn' },
    blocks: [
      {
        en: 'We use a small number of providers to run this service. Each receives the data described for it below, and only for the purpose listed. Some of them are used only if you choose the feature they serve.',
        vi: 'Chúng tôi sử dụng một số ít nhà cung cấp để vận hành dịch vụ. Mỗi bên nhận dữ liệu được mô tả cho bên đó dưới đây, và chỉ cho đúng mục đích đã nêu. Một số bên chỉ được sử dụng khi bạn chọn tính năng tương ứng.',
      },
      { table: RECIPIENTS },
      ...(IS_SERVICES ? PRIVACY_SERVICES_RECIPIENTS : []),
      ...(!IS_SERVICES ? PRIVACY_PARTNER_VISA_RECIPIENTS : []),
      {
        en: 'We also disclose data when Vietnamese law requires it: to a competent state authority acting within its powers, and where we must report information about sellers (for example to the tax authority). Where we are permitted to tell you about such a disclosure, we will.',
        vi: 'Chúng tôi cũng cung cấp dữ liệu khi pháp luật Việt Nam yêu cầu: cho cơ quan nhà nước có thẩm quyền trong phạm vi thẩm quyền của cơ quan đó, và khi chúng tôi phải báo cáo thông tin về người bán (ví dụ cho cơ quan thuế). Khi được phép thông báo cho bạn về việc cung cấp đó, chúng tôi sẽ thông báo.',
      },
    ],
  },
  {
    id: 'cross-border',
    title: { en: 'Processing outside Vietnam', vi: 'Xử lý dữ liệu ngoài Việt Nam' },
    blocks: [
      {
        en: 'Our own systems are in Vietnam, but several of the recipients above work outside Vietnam — Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend, Telegram, Meta, TikTok, LinkedIn, Reddit, CARTO, OpenStreetMap and the push-notification services. Sending them personal data is a cross-border transfer under Vietnamese law, and it carries its own duties: the transfer must be documented and assessed, the assessment must be filed with the Ministry of Public Security and kept current, and you must be told the transfer is happening. This paragraph is that notice.',
        vi: 'Hệ thống của chính chúng tôi đặt tại Việt Nam, nhưng một số bên nhận nêu trên hoạt động ngoài Việt Nam — Cloudflare, Microsoft, Google, Apple, Anthropic, OpenAI, Soniox, Resend, Telegram, Meta, TikTok, LinkedIn, Reddit, CARTO, OpenStreetMap và các dịch vụ thông báo đẩy. Việc gửi dữ liệu cá nhân cho các bên này là chuyển dữ liệu cá nhân ra nước ngoài theo pháp luật Việt Nam và kèm theo các nghĩa vụ riêng: việc chuyển dữ liệu phải được ghi nhận và đánh giá, hồ sơ đánh giá phải được nộp cho Bộ Công an và cập nhật kịp thời, và bạn phải được thông báo về việc chuyển dữ liệu. Đoạn này là thông báo đó.',
      },
      // ⛔ GATED ON PDP_DOSSIERS_FILED, NOT OPERATOR_REGISTERED (2026-10-01). It used to assert "we … file
      // them with the Ministry of Public Security" whenever the company certificate existed — which says
      // nothing about the dossiers — so the notice claimed a filing that had not happened. The flag and
      // its rule (flip only on A05's acknowledgement of BOTH dossiers) live in src/lib/site-legal.ts.
      // ⚠️ Two whole literals rather than one sentence with a swapped clause: legal copy is approved as
      // a paragraph.
      PDP_DOSSIERS_FILED
        ? {
            en: 'We maintain a processing impact assessment and a cross-border transfer impact assessment, have filed both with the Ministry of Public Security (Department of Cybersecurity and High-Tech Crime Prevention, A05), and update them as our providers change.',
            vi: 'Chúng tôi lập và duy trì hồ sơ đánh giá tác động xử lý dữ liệu cá nhân và hồ sơ đánh giá tác động chuyển dữ liệu cá nhân ra nước ngoài, đã nộp cả hai hồ sơ cho Bộ Công an (Cục An ninh mạng và phòng, chống tội phạm sử dụng công nghệ cao — A05), và cập nhật khi các nhà cung cấp của chúng tôi thay đổi.',
          }
        : {
            en: 'The processing impact assessment and the cross-border transfer impact assessment are being prepared for filing with the Ministry of Public Security (Department of Cybersecurity and High-Tech Crime Prevention, A05). They have not been filed yet, and we will update this notice when they have been. We would rather tell you exactly where this stands than claim a filing that has not happened.',
            vi: 'Hồ sơ đánh giá tác động xử lý dữ liệu cá nhân và hồ sơ đánh giá tác động chuyển dữ liệu cá nhân ra nước ngoài đang được chuẩn bị để nộp cho Bộ Công an (Cục An ninh mạng và phòng, chống tội phạm sử dụng công nghệ cao — A05). Các hồ sơ này chưa được nộp, và chúng tôi sẽ cập nhật thông báo này khi đã nộp. Chúng tôi muốn cho bạn biết chính xác tình trạng hiện tại thay vì tuyên bố một việc nộp hồ sơ chưa diễn ra.',
          },
    ],
  },
  {
    id: 'cookies',
    title: { en: 'Cookies, tracking and your device', vi: 'Cookie, theo dõi và thiết bị của bạn' },
    blocks: [
      {
        // ⛔ NOT "TWO MORE THINGS STAY ON YOUR DEVICE ONLY" — the table at the end of this section lists
        // fifteen kinds of item, and recent searches DO leave the device with Personalisation
        // (for-you-rail.tsx sends them to /api/recommendations). This paragraph names two examples and
        // points at the table; it must never read as the complete list.
        en: 'Essential storage keeps you signed in and remembers your language, your currency, your saved listings and your cookie choice. It always works, and it tracks nothing about you across other sites. It is not all this site keeps on your device: the table at the end of this section lists every item and when it is removed. Two of them are worth knowing about here: your recent searches and recently used areas, so the search box can offer them again (you can clear them from the search box at any time), and, for the current browser tab only, a short note of which listings you opened, so that reloading a page does not count as a second view.',
        vi: 'Lưu trữ thiết yếu giúp bạn duy trì đăng nhập và ghi nhớ ngôn ngữ, đơn vị tiền tệ, tin đã lưu và lựa chọn cookie của bạn. Phần này luôn hoạt động và không theo dõi bạn trên các website khác. Đó không phải là tất cả những gì website lưu trên thiết bị của bạn: bảng ở cuối mục này liệt kê từng mục và thời điểm mục đó bị xóa. Có hai mục bạn nên biết ngay tại đây: các tìm kiếm và khu vực bạn dùng gần đây, để ô tìm kiếm gợi ý lại (bạn có thể xóa trong ô tìm kiếm bất cứ lúc nào), và, chỉ trong thẻ trình duyệt hiện tại, một ghi chú ngắn về các tin bạn đã mở, để việc tải lại trang không bị tính là lượt xem thứ hai.',
      },
      {
        // consent-value.ts (p/a/d) · reco-signals.ts (history only with p) · for-you-rail.tsx ·
        // attribution.ts + api/profile/account-type (first-touch copied only with a) · meta-capi.ts (d)
        en: 'Beyond that we ask separately for three optional uses, and each stays off until you switch it on. Personalisation: your device keeps a list of the categories, brands and listings you view here, and we use it, with your recent searches, to suggest listings in the “For you” and “Recently viewed” rows, using our own servers; it is never shared with advertisers. Analytics: Google Analytics counts visits and the pages people use, and we note which link or campaign first brought you here, and keep that with your account if you sign up. Microsoft Clarity records how our public pages are used — clicks, taps, scrolling and mouse movement over the page’s layout — as heatmaps and replays of visits: all text on the page, and what you type into form fields, is hidden before it leaves your device (a search you run is part of the page’s address, which Clarity does receive), Clarity is switched off on private pages (messages, your account and dashboard, checkout, disputes, sign-in and lessons) — though it can learn the address of a private page you go to or come from — and it runs only for an Analytics choice you made after our consent question named it. Microsoft receives this as an independent controller and may also use it for its own purposes, including advertising, as the Microsoft Privacy Statement describes (https://privacy.microsoft.com/privacystatement); we tell Clarity not to share it with Microsoft Advertising. Advertising: we send Meta signals about actions such as viewing a listing, contacting a seller, posting a listing and signing up, so our ads can be measured — with your email address (never if you use Sign in with Apple, or for an Apple private relay address), phone number and account identifier scrambled (hashed) first, together with the listing and page involved, your IP address and browser details (“Who else receives your data” above lists all of it). If you publish a teacher profile, we also tell TikTok that a sign-up was completed, with the same scrambled identifiers (never the email address of an account you sign in to with Facebook), your IP address and browser details — but only for an Advertising choice you made on or after 13 October 2026, the first full day our consent question named TikTok. And, if Analytics is on as well, Google Analytics may share advertising signals with Google’s ad products.',
        vi: 'Ngoài ra, chúng tôi hỏi riêng về ba mục sử dụng tùy chọn, và mỗi mục đều tắt cho đến khi bạn bật. Cá nhân hóa: thiết bị của bạn lưu danh sách các danh mục, thương hiệu và tin đăng bạn xem tại đây, và chúng tôi dùng danh sách đó cùng các tìm kiếm gần đây của bạn để gợi ý tin đăng ở mục “Dành cho bạn” và “Đã xem gần đây”, bằng máy chủ của chính chúng tôi; dữ liệu này không bao giờ được chia sẻ cho bên quảng cáo. Phân tích: Google Analytics đếm lượt truy cập và các trang được sử dụng, và chúng tôi ghi nhận đường dẫn hoặc chiến dịch đã đưa bạn đến đây lần đầu, lưu thông tin đó cùng tài khoản nếu bạn đăng ký. Microsoft Clarity ghi lại cách các trang công khai của chúng tôi được sử dụng — các lần nhấp, chạm, cuộn và di chuyển chuột trên bố cục trang — dưới dạng bản đồ nhiệt và bản phát lại lượt truy cập: toàn bộ chữ trên trang và nội dung bạn nhập vào các ô nhập liệu đều được ẩn trước khi rời khỏi thiết bị của bạn (từ khóa bạn tìm kiếm là một phần của địa chỉ trang, nên Clarity có nhận), Clarity được tắt trên các trang riêng tư (tin nhắn, tài khoản và bảng điều khiển của bạn, thanh toán, khiếu nại, đăng nhập và lớp học) — dù Clarity có thể biết địa chỉ của trang riêng tư bạn chuyển đến hoặc vừa rời đi — và chỉ chạy với lựa chọn Phân tích bạn thực hiện sau khi câu hỏi xin đồng ý của chúng tôi nêu tên Clarity. Microsoft nhận dữ liệu này với tư cách bên kiểm soát dữ liệu độc lập và cũng có thể dùng cho mục đích riêng của mình, kể cả quảng cáo, như Tuyên bố về quyền riêng tư của Microsoft mô tả (https://privacy.microsoft.com/privacystatement); chúng tôi yêu cầu Clarity không chia sẻ dữ liệu này cho Microsoft Advertising. Quảng cáo: chúng tôi gửi cho Meta tín hiệu về các hành động như xem tin đăng, liên hệ người bán, đăng tin và đăng ký, để đo lường quảng cáo — email (không bao giờ gửi nếu bạn dùng Đăng nhập bằng Apple, hoặc nếu đó là địa chỉ chuyển tiếp riêng của Apple), số điện thoại và mã tài khoản của bạn được xáo trộn (băm) trước, kèm tin đăng và trang liên quan, địa chỉ IP và thông tin trình duyệt (mục “Những ai khác nhận dữ liệu của bạn” ở trên liệt kê đầy đủ). Nếu bạn đăng hồ sơ giáo viên, chúng tôi cũng báo cho TikTok rằng một lượt đăng ký đã hoàn tất, kèm các mã định danh đã được xáo trộn như trên (không bao giờ gồm địa chỉ email của tài khoản bạn đăng nhập bằng Facebook), địa chỉ IP và thông tin trình duyệt — nhưng chỉ áp dụng với lựa chọn Quảng cáo bạn thực hiện từ ngày 13 tháng 10 năm 2026, ngày trọn vẹn đầu tiên câu hỏi xin đồng ý của chúng tôi nêu tên TikTok. Và, nếu Phân tích cũng được bật, Google Analytics có thể chia sẻ tín hiệu quảng cáo với các sản phẩm quảng cáo của Google.',
      },
      {
        // ⛔ GOOGLE ADSENSE FOR EVERY WEBSITE VISITOR (owner, 2026-11-30: "no need to ask just serve everyone" — the Quy chế's
        // version 9, Article 14; it replaced version 8's consent-only rule the same day): what loads, for whom, what Google
        // gets, its cookies, what Advertising changes (personalisation only — ADSENSE_COPY_VERSION: a yes given to a card that
        // did not name AdSense does not count), "limited ads" (Google's own rule for EEA/UK/CH traffic), the transfer abroad,
        // and withdrawal (non-personalised from then on; adsense-slot.tsx reloads a page that showed personalised ads; the
        // AdSense cookies are no longer deleted — consent-runtime.ts). "Each stays off until you switch it on" (the paragraph
        // above) stays true of the three uses: showing Google's ads is not one of them, and this paragraph says so plainly.
        // ⛔ AND THE APPS (the Quy chế's version 10, owner 2026-11-30): "never in the eno app" is gone — from iOS 1.4 and Android
        // 1.0.6 the same places show Google's ads there; the in-app sentence below says how (always non-personalised).
        // ⛔ "REMOVE ADS" SINCE 2026-12-03 (the Quy chế's version 13; owner: "if user clicks button and goes back without signing in to
        // google to prefer or is not in the list put ads back on for that user"): src/lib/preferred-source.ts (favoriteYes, the three
        // answers; FAVORITES_PATH; the library loads once an ad was asked for, and on that page), src/lib/adsense.ts NO_ADS_KEY '2',
        // src/lib/analytics.ts trackGoogleFavorite (Analytics consent). ⚠️ "3 December 2026" is the day it ships: re-date it with
        // PRIVACY_TEXT_PUBLISHED if the deploy slips.
        en: 'Google’s ads on this site (Google AdSense) are shown to every visitor, in fixed, labelled places on the website and, from iOS app version 1.4 and Android app version 1.0.6, in the same places in the eno apps — whatever you choose here, and before you choose. The one exception is the “Remove ads” button beside each ad: it opens Google’s own confirmation for adding eno.vn to your Google favorites (Google used to call them preferred sources), and Google’s ads are turned off in the browser or app where you tapped it only when Google tells the page that eno.vn was added to your favorites or was already in them. If you close it, do not sign in to Google, or Google cannot add eno.vn with your account, the ads stay. That one answer — added, already added or not possible — is all Google sends us, and we never learn which Google account it was; with Analytics on, we also record the answer in Google Analytics. The choice is remembered in that browser or app until you clear this site’s data (in the apps, the app’s data). A “Remove ads” tap, or a “No ads” tick on our cookie notice, from before 3 December 2026 no longer counts, because Google never confirmed it. Where Google’s confirmation cannot open from the ad — in the apps, or before Google’s code has loaded — the button opens our page /google-favorites (in the apps, in the in-app browser), which asks the same and shows no ads. So that the button can open Google’s own confirmation without leaving eno.vn, once a page of the website has asked Google for an ad, and on /google-favorites, your browser also loads Google’s code for it from news.google.com, and Google receives your IP address, browser details, the page’s address and its own cookies. On the website, when an ad space on a page comes near your screen, your browser loads Google’s ad code, and Google receives your IP address, browser and device details, the address of the page (including any search words in it) and its cookie identifiers, may set and read its own cookies (such as __gads, __gpi and __eoi), and processes this data on servers outside Vietnam (“Who else receives your data” above). What Advertising changes is personalisation: only for an Advertising choice you made after our cookie notice named Google AdSense — a yes given to earlier wording does not count — may Google personalise the ads with its cookies. Everyone else gets non-personalised ads, for which Google still uses its cookies to prevent fraud and invalid traffic, to limit how often an ad is shown and for aggregated reporting; in the EEA, the UK and Switzerland Google itself may serve only limited ads. If you switch Advertising off, the ads are non-personalised from then on (a page that was showing personalised ads reloads). We do not delete Google’s ad cookies when you do, because Google uses them for non-personalised ads too; you can delete them in your browser, and cookies Google keeps on its own domains are Google’s to delete, under its own policy.',
        vi: 'Quảng cáo của Google trên website này (Google AdSense) được hiển thị cho mọi người truy cập, tại các vị trí cố định, có gắn nhãn, trên website và, từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, tại cùng các vị trí đó trong ứng dụng eno — bất kể bạn chọn gì tại đây, và cả trước khi bạn chọn. Ngoại lệ duy nhất là nút “Tắt quảng cáo” bên cạnh mỗi quảng cáo: nút này mở hộp xác nhận của chính Google để thêm eno.vn vào mục yêu thích của bạn trên Google (trước đây Google gọi là nguồn ưu tiên), và quảng cáo của Google chỉ được tắt trong trình duyệt hoặc ứng dụng nơi bạn đã nhấn khi Google báo cho trang biết eno.vn đã được thêm vào, hoặc đã có sẵn trong, mục yêu thích của bạn. Nếu bạn đóng hộp xác nhận, không đăng nhập Google, hoặc Google không thể thêm eno.vn bằng tài khoản của bạn, quảng cáo vẫn được hiển thị. Google chỉ gửi cho chúng tôi một câu trả lời đó — đã thêm, đã có sẵn hoặc không thể thêm — và chúng tôi không bao giờ biết đó là tài khoản Google nào; khi Phân tích được bật, chúng tôi cũng ghi nhận câu trả lời này trong Google Analytics. Lựa chọn này được ghi nhớ trong trình duyệt hoặc ứng dụng đó cho đến khi bạn xóa dữ liệu của website (trong ứng dụng là dữ liệu của ứng dụng). Lần nhấn “Tắt quảng cáo”, hoặc ô “Tắt quảng cáo” đã đánh dấu trên thông báo cookie của chúng tôi, trước ngày 3 tháng 12 năm 2026 không còn được tính, vì Google chưa từng xác nhận. Khi hộp xác nhận của Google không thể mở ngay từ quảng cáo — trong ứng dụng, hoặc khi mã của Google chưa được tải xong — nút này mở trang /google-favorites của chúng tôi (trong ứng dụng, trang mở trong trình duyệt tích hợp); trang đó hỏi cùng một câu hỏi và không có quảng cáo. Để nút này có thể mở hộp xác nhận của chính Google mà không rời eno.vn, khi một trang của website đã yêu cầu quảng cáo từ Google, và trên trang /google-favorites, trình duyệt của bạn cũng tải mã của Google cho việc này từ news.google.com, và Google nhận địa chỉ IP, thông tin trình duyệt của bạn, địa chỉ của trang và cookie của chính Google. Trên website, khi một vị trí quảng cáo trên trang đến gần màn hình của bạn, trình duyệt của bạn tải mã quảng cáo của Google; Google nhận địa chỉ IP, thông tin trình duyệt và thiết bị của bạn, địa chỉ của trang (kể cả từ khóa tìm kiếm có trong địa chỉ) và các mã định danh cookie, có thể đặt và đọc cookie của riêng Google (như __gads, __gpi và __eoi), và xử lý dữ liệu này trên máy chủ ngoài Việt Nam (mục “Những ai khác nhận dữ liệu của bạn” ở trên). Mục Quảng cáo chỉ quyết định việc cá nhân hóa: chỉ với lựa chọn Quảng cáo bạn đưa ra sau khi thông báo cookie của chúng tôi nêu tên Google AdSense — lựa chọn đồng ý theo nội dung thông báo trước đó không được tính — Google mới có thể cá nhân hóa quảng cáo bằng cookie của Google. Mọi người khác nhận quảng cáo không được cá nhân hóa; với các quảng cáo này, Google vẫn dùng cookie của Google để ngăn chặn gian lận và lưu lượng không hợp lệ, giới hạn số lần hiển thị một quảng cáo và lập báo cáo tổng hợp; tại Khu vực Kinh tế châu Âu, Vương quốc Anh và Thụy Sĩ, chính Google có thể chỉ hiển thị quảng cáo giới hạn. Nếu bạn tắt Quảng cáo, quảng cáo từ đó trở đi không được cá nhân hóa (trang đang hiển thị quảng cáo được cá nhân hóa sẽ tải lại). Khi đó chúng tôi không xóa các cookie quảng cáo của Google, vì Google cũng dùng chúng cho quảng cáo không được cá nhân hóa; bạn có thể xóa chúng trong trình duyệt, còn cookie mà Google lưu trên các tên miền của chính Google do Google xóa, theo chính sách của Google.',
      },
      {
        en: 'Under Vietnamese law, data that tracks your behaviour and activity online is sensitive personal data. That is why none of these three runs until you choose it, and why declining costs you nothing: search, messaging, posting and sign-in all work exactly the same.',
        vi: 'Theo pháp luật Việt Nam, dữ liệu theo dõi hành vi và hoạt động trực tuyến của bạn là dữ liệu cá nhân nhạy cảm. Vì vậy cả ba mục này đều không chạy cho đến khi bạn chọn, và việc từ chối không làm bạn mất gì: tìm kiếm, nhắn tin, đăng tin và đăng nhập đều hoạt động như nhau.',
      },
      {
        // api/consent/route.ts:127-150 (actorIp: null; purposes, version, copyVersion, surface, action,
        // edition, locale, native, clientTs; profile when signed in) · consent-value.ts CONSENT_MAX_AGE_S · "or sooner":
        // the one-time re-ask (owner, 2026-11-30: "re-ask everyone and start serving") — src/lib/consent.ts consentCardDue / adsense.ts adsReaskDue,
        // every website answer given before 2026-11-30 00:00 ICT, never in the app; the old choice holds until the new one.
        // ⛔ "ALWAYS OFF" IS ABOUT THE SWITCHES, NOT THE ADS (the Quy chế's version 10, owner 2026-11-30: "No prompt,
        // non-personalised"): src/lib/consent.ts isNativeContext forces Analytics and Advertising off in the apps, and from iOS
        // 1.4 / Android 1.0.6 the apps show Google's ads, non-personalised (src/lib/adsense.ts appShowsAds) — so the sentence
        // says both, and names the identifiers. The cookie card's "always off in the app" stays: it describes the switches.
        en: 'When you make or change a choice we keep a record of it as evidence of what you agreed to: which switches were on, the version of the notice you saw, whether you chose on the first screen or in the settings, the site and language, the time, and your account if you were signed in. The record is linked to a random identifier kept with your choice on your device — not to your IP address. Your choice is remembered for 12 months; after that we ask again — or sooner, if what we ask you about changes, as it did on 30 November 2026 when Google’s ads were added. Inside the eno mobile apps, Analytics and Advertising are always off, whatever is stored, and the iPhone app never asks for Apple’s tracking permission — which does not mean the apps show no ads: from iOS app version 1.4 and Android app version 1.0.6 they show Google’s ads in the same places as the website, through Google’s Mobile Ads SDK built into the app (Google’s WebView API for Ads), always non-personalised. For them Google also receives device identifiers — on Android, among them your phone’s advertising ID, which you can reset or delete in your phone’s settings; on iPhone, Apple’s identifier for vendors, shared only by the eno apps on the phone, never Apple’s advertising identifier (IDFA) — with the rest of what “Who else receives your data” above lists. Earlier app versions, and pages the apps open in a separate sheet or in their in-app browser, show no Google ads.',
        vi: 'Khi bạn chọn hoặc thay đổi lựa chọn, chúng tôi lưu một bản ghi làm bằng chứng về những gì bạn đã đồng ý: các công tắc được bật, phiên bản thông báo bạn đã xem, bạn chọn ở màn hình đầu tiên hay trong phần cài đặt, website và ngôn ngữ, thời điểm, và tài khoản của bạn nếu bạn đang đăng nhập. Bản ghi được gắn với một mã ngẫu nhiên lưu cùng lựa chọn trên thiết bị của bạn — không gắn với địa chỉ IP. Lựa chọn của bạn được ghi nhớ trong 12 tháng; sau đó chúng tôi hỏi lại — hoặc sớm hơn, nếu nội dung chúng tôi hỏi thay đổi, như ngày 30 tháng 11 năm 2026 khi quảng cáo của Google được bổ sung. Trong ứng dụng di động eno, Phân tích và Quảng cáo luôn tắt, bất kể lựa chọn đã lưu, và ứng dụng trên iPhone không bao giờ xin quyền theo dõi của Apple — điều đó không có nghĩa là ứng dụng không có quảng cáo: từ phiên bản 1.4 của ứng dụng iOS và phiên bản 1.0.6 của ứng dụng Android, ứng dụng hiển thị quảng cáo của Google tại cùng các vị trí như trên website, qua Google Mobile Ads SDK của Google được tích hợp trong ứng dụng (WebView API for Ads của Google), luôn ở dạng không được cá nhân hóa. Với các quảng cáo này, Google còn nhận mã định danh thiết bị — trên Android, trong đó có mã nhận dạng quảng cáo của điện thoại, mà bạn có thể đặt lại hoặc xóa trong phần cài đặt của điện thoại; trên iPhone, mã định danh theo nhà phát triển của Apple, chỉ các ứng dụng eno trên điện thoại dùng chung, không bao giờ là mã nhận dạng quảng cáo của Apple (IDFA) — cùng các dữ liệu khác được liệt kê tại mục “Những ai khác nhận dữ liệu của bạn” ở trên. Các phiên bản ứng dụng trước đó, và các trang mà ứng dụng mở trong một khung riêng hoặc trong trình duyệt tích hợp của ứng dụng, không hiển thị quảng cáo của Google.',
      },
      /**
       * ⛔ THIS PARAGRAPH IS PER-EDITION BECAUSE THE BEHAVIOUR IS. On eno.forum the Google Tag Manager
       * container loads for every visitor (owner, 2026-08-18; analytics-tags.tsx renders it under
       * IS_SERVICES above the consent gate). eno.vn carries no container at all. Since consent v2 the
       * container starts with Google's consent signals "denied" and is told the choice — but a
       * non-Google tag in it is not bound by those signals, so the forum sentence does not claim it is.
       * ⚠️ eno.vn IS UNCHANGED AND MUST STAY UNCHANGED. Do not "unify" these two literals.
       */
      IS_SERVICES
        ? {
            en: 'Google Analytics and Microsoft Clarity run only if you switch on Analytics, and the Meta, TikTok and Google advertising signals — including the ones our server sends — and the personalisation of Google’s ads (Google AdSense) only if you switch on Advertising. One exception, stated plainly: our tag manager (Google Tag Manager) loads for every visitor to this site; it starts with Google’s consent signals set to “denied” and is told your choice, but any measurement tag configured inside it may run before you choose. You can change your mind at any time with the button at the end of this page or the Cookie settings link. Turning a use off takes effect immediately on this device — its tracking stops (Google’s ads are non-personalised from then on), and the cookies and on-device history it used (the Google Analytics and Microsoft Clarity cookies, the first-visit link cookie, the Meta and Google advertising cookies, and your viewing history) are deleted — though not Google AdSense’s own cookies, which non-personalised ads use too — and it does not cost you any part of the service.',
            vi: 'Google Analytics và Microsoft Clarity chỉ chạy khi bạn bật Phân tích, và tín hiệu quảng cáo của Meta, TikTok và Google — kể cả tín hiệu do máy chủ của chúng tôi gửi — cùng việc cá nhân hóa quảng cáo của Google (Google AdSense) chỉ chạy khi bạn bật Quảng cáo. Có một ngoại lệ, xin nói rõ: trình quản lý thẻ của chúng tôi (Google Tag Manager) được tải cho mọi khách truy cập website này; trình quản lý này khởi đầu với tín hiệu đồng ý của Google ở trạng thái “từ chối” và được báo lựa chọn của bạn, nhưng bất kỳ thẻ đo lường nào được cấu hình bên trong vẫn có thể chạy trước khi bạn chọn. Bạn có thể thay đổi lựa chọn bất cứ lúc nào bằng nút ở cuối trang này hoặc liên kết Cài đặt cookie. Việc tắt một mục có hiệu lực ngay trên thiết bị này — việc theo dõi dừng lại (quảng cáo của Google từ đó trở đi không được cá nhân hóa), và cookie cũng như lịch sử trên thiết bị mà mục đó sử dụng (cookie Google Analytics và Microsoft Clarity, cookie nguồn truy cập đầu tiên, cookie quảng cáo của Meta và Google, và lịch sử xem của bạn) bị xóa — trừ cookie của chính Google AdSense, vốn cũng được dùng cho quảng cáo không được cá nhân hóa — và bạn không mất bất kỳ phần nào của dịch vụ.',
          }
        : {
            en: 'Google Analytics and Microsoft Clarity run only if you switch on Analytics, and the Meta, TikTok and Google advertising signals — including the ones our server sends — and the personalisation of Google’s ads (Google AdSense) only if you switch on Advertising. Decline and none of these runs, server-side included — Google’s ads still appear, non-personalised, as described above. You can change your mind at any time with the button at the end of this page or the Cookie settings link. Turning a use off takes effect immediately on this device — its tracking stops (Google’s ads are non-personalised from then on), and the cookies and on-device history it used (the Google Analytics and Microsoft Clarity cookies, the first-visit link cookie, the Meta and Google advertising cookies, and your viewing history) are deleted — though not Google AdSense’s own cookies, which non-personalised ads use too — and it does not cost you any part of the service.',
            vi: 'Google Analytics và Microsoft Clarity chỉ chạy khi bạn bật Phân tích, và tín hiệu quảng cáo của Meta, TikTok và Google — kể cả tín hiệu do máy chủ của chúng tôi gửi — cùng việc cá nhân hóa quảng cáo của Google (Google AdSense) chỉ chạy khi bạn bật Quảng cáo. Nếu bạn từ chối, không mục nào trong số này được chạy, kể cả từ phía máy chủ — quảng cáo của Google vẫn hiển thị, ở dạng không được cá nhân hóa, như nêu ở trên. Bạn có thể thay đổi lựa chọn bất cứ lúc nào bằng nút ở cuối trang này hoặc liên kết Cài đặt cookie. Việc tắt một mục có hiệu lực ngay trên thiết bị này — việc theo dõi dừng lại (quảng cáo của Google từ đó trở đi không được cá nhân hóa), và cookie cũng như lịch sử trên thiết bị mà mục đó sử dụng (cookie Google Analytics và Microsoft Clarity, cookie nguồn truy cập đầu tiên, cookie quảng cáo của Meta và Google, và lịch sử xem của bạn) bị xóa — trừ cookie của chính Google AdSense, vốn cũng được dùng cho quảng cáo không được cá nhân hóa — và bạn không mất bất kỳ phần nào của dịch vụ.',
          },
      {
        // ⛔ BEFORE ANY CHOICE, AND STATED AS NARROWLY AS THE CODE: Cloudflare proxies every request
        // (aop-runbook.md:15) and Turnstile guards sign-in (turnstile-verify.ts) — no claim of a
        // site-wide bot challenge, which the repo does not show · rate limits: lib/ratelimit.ts +
        // lib/client-ip.ts · counters: lib/site-stats.ts:12-16 (sha256(ip + coarse UA + daily salt kept 36h))
        en: 'A few things happen before you make any choice, because the site cannot run safely without them. Every request passes through Cloudflare, which uses your IP address and request details to block attacks and abusive traffic, and the sign-in forms use Cloudflare Turnstile to check that a person, not a script, is signing in. Our own server uses your IP address to apply rate limits. And to show the visitor counters at the foot of each page, it keeps a one-way digest of your IP address and a coarse browser type, mixed with a key that changes every day and is deleted after 36 hours; no cookie is set, and once that key is gone the digest cannot be traced back to you or linked across days.',
        vi: 'Một số việc diễn ra trước khi bạn đưa ra bất kỳ lựa chọn nào, vì website không thể vận hành an toàn nếu thiếu chúng. Mọi yêu cầu truy cập đều đi qua Cloudflare, nơi sử dụng địa chỉ IP và thông tin yêu cầu của bạn để chặn tấn công và truy cập gây hại, và các biểu mẫu đăng nhập dùng Cloudflare Turnstile để kiểm tra rằng người đăng nhập là con người chứ không phải chương trình tự động. Máy chủ của chúng tôi dùng địa chỉ IP của bạn để áp dụng giới hạn tần suất truy cập. Và để hiển thị bộ đếm lượt truy cập ở cuối mỗi trang, máy chủ lưu một chuỗi băm một chiều từ địa chỉ IP và loại trình duyệt (ở mức khái quát) của bạn, trộn với một khóa thay đổi mỗi ngày và bị xóa sau 36 giờ; không có cookie nào được đặt, và khi khóa đó bị xóa thì chuỗi băm không thể truy ngược về bạn hay liên kết giữa các ngày.',
      },
      {
        // signup-prompt.tsx countSignupPrompt / signin-gates.ts → lib/signup-counters.ts → api/signup-prompt/
        // route.ts → lib/signup-prompt-counter.ts: kv_store keys `signup-prompt:<VN day>:<edition>:<event>:<class>`
        // and (UX3 J1) `signin-gate:<VN day>:<edition>:<gate>:<action>:<class>`, integers, 400-day TTL. Body =
        // the event (or gate + action) and <class>, one of 24 fixed values (signup-prompt.ts CONTEXTS × DEVICES
        // × LANGS, validated server-side); the route reads the IP for its rate limit (rl_window) and stores
        // none of it there. The teacher form's events: signup-prompt.ts TEACHER_FORM_EVENTS — a Publish refused on the CV
        // counts as publish_refused_cv ("refused for … the CV"): since 2026-10-25 only a CV upload that failed or expired.
        // And (2026-10-25, see-teachers.tsx) see_teachers — "See teachers" tapped by a Vietnamese-language visitor of the join
        // page (the same anonymous daily totals, no page or identifier).
        // And (2026-10-22, the way out first — open-in-browser.tsx EscapeFirst) escape_shown / escape_stay / escape_arrived:
        // "the screen … was shown", "you chose to go on in the app", "a page then opened in your browser from it".
        en: 'Sign-up reminder counts: to learn whether the “Join eno” reminder and the other places that ask you to sign in help or annoy, our server keeps daily totals — for the reminder, how many times it was shown, closed, left open when the page was hidden or closed, followed by another page after closing, answered with Google, Apple, Facebook or email, and followed by a sign-in; for each place that asks (a first save, chat, an offer, a saved search, posting, the teacher profile form, the header or tab bar, the sign-in page, the page for importing from Facebook), how many times sign-in was opened there, Google, Apple, Facebook or email was chosen, and a sign-in followed, and which of the four was chosen last before it; and for the teacher profile form, how many times its first step was ready to use, answered, and continued — or stopped by a missing answer — and, with each Continue, whether the link that brought you was an ad’s, a Facebook group’s, Zalo’s, another or none; how many times each later step was reached, an intro video was chosen, turned down by the check in your browser, could not be prepared or uploaded, or was uploaded, and Publish was tapped, refused for the video, the photo, the CV, the kind of work or another answer, or did not go through; how many times the screen offering your browser instead was shown, “Open in Safari” or “Open in your browser” was tapped, a page then opened in your browser from it, or you chose to go on in the app; how many times “See teachers” was tapped in the teacher form or on that screen; and how many new teacher profiles were published. With each one your browser sends the event and a coarse label: the kind of browser (a regular one, Facebook’s, Zalo’s or another app’s built-in browser, the home-screen app or the eno app), phone or computer, and Vietnamese or English. Like every request, it arrives with your IP address, which is used only by our abuse rate limit (kept briefly, as for any request) and is never stored with the totals; the totals hold no IP address, account, cookie, browser version or page, so a total cannot be traced back to anyone. These totals are counted whatever you choose for Analytics, and are deleted after about 13 months.',
        vi: 'Số liệu lời nhắc đăng ký: để biết lời nhắc “Tham gia eno” và những chỗ khác mời bạn đăng nhập có ích hay gây phiền, máy chủ của chúng tôi lưu các tổng số theo ngày — với lời nhắc: số lần hiển thị, bị đóng, vẫn đang mở khi trang bị ẩn hoặc đóng, được tiếp nối bằng một trang khác sau khi đóng, được trả lời bằng Google, Apple, Facebook hoặc email, và được tiếp nối bằng một lần đăng nhập; với từng chỗ mời đăng nhập (lần lưu tin đầu tiên, nhắn tin, trả giá, lưu tìm kiếm, đăng tin, biểu mẫu hồ sơ giáo viên, thanh đầu trang hoặc thanh điều hướng, trang đăng nhập, trang nhập tin từ Facebook): số lần mở đăng nhập tại đó, số lần chọn Google, Apple, Facebook hoặc email, và số lần đăng nhập sau đó, theo cách được chọn sau cùng trước khi đăng nhập; và với biểu mẫu hồ sơ giáo viên: số lần bước đầu tiên sẵn sàng để dùng, được trả lời, được tiếp tục — hoặc bị dừng vì thiếu câu trả lời — và, với mỗi lần tiếp tục, đường liên kết đưa bạn đến là của một quảng cáo, một nhóm Facebook, Zalo, nơi khác hay không có; số lần đến từng bước sau đó, chọn video giới thiệu, video bị bước kiểm tra trong trình duyệt của bạn từ chối, không chuẩn bị hoặc tải lên được, hoặc được tải lên, và số lần bấm Đăng, bị từ chối vì video, ảnh, CV, loại công việc hoặc một câu trả lời khác, hoặc không thực hiện được; số lần màn hình mời mở bằng trình duyệt của bạn hiển thị, số lần bấm “Mở bằng Safari” hoặc “Mở bằng trình duyệt”, số lần một trang sau đó mở được trong trình duyệt của bạn, hoặc bạn chọn tiếp tục trong ứng dụng; số lần bấm “Xem giáo viên” trong biểu mẫu giáo viên hoặc trên màn hình đó; và số hồ sơ giáo viên mới được đăng. Mỗi lần như vậy, trình duyệt của bạn gửi tên sự kiện kèm một nhãn khái quát: loại trình duyệt (trình duyệt thông thường, trình duyệt trong Facebook, Zalo hoặc ứng dụng khác, ứng dụng trên màn hình chính hoặc ứng dụng eno), điện thoại hay máy tính, và tiếng Việt hay tiếng Anh. Như mọi yêu cầu khác, yêu cầu này kèm địa chỉ IP của bạn, chỉ được dùng cho giới hạn tần suất chống lạm dụng (lưu trong thời gian ngắn như mọi yêu cầu) và không bao giờ được lưu cùng các tổng số; các tổng số không chứa địa chỉ IP, tài khoản, cookie, phiên bản trình duyệt hay trang, nên không thể truy ngược về bất kỳ ai. Các tổng số này được đếm bất kể bạn chọn gì cho Phân tích, và bị xóa sau khoảng 13 tháng.',
      },
      {
        // Speed plan item 5 (owner 2026-10-16, "Anonymous, no consent" — the paragraph above's rule): instrumentation-
        // client.ts → lib/rum/early.ts (+ lib/rum/vitals.ts, web-vitals CLS/INP) → api/page-speed/route.ts →
        // lib/rum/ops.ts → lib/rum/store.ts → table rum_daily (scripts/rum-ddl.mjs): one count per (VN day, edition,
        // family, dims, bucket), 400 days. Labels are closed sets (lib/rum/shared.ts: page kind, the 24 classes, device
        // memory tier, colo HKG/SIN/SGN/HAN/BKK/KUL/TPE/NRT/other, edge state); every number becomes a bucket id
        // server-side. The route's rate limit is in memory (store.ts allowBeacon, ~1 min, pruned every 30 s); nginx
        // logs the request like any other — hence "handled as for any request", not "used only by the rate limit". Server-Timing (edge Worker + nginx) is what the browser reads for the data
        // centre, the stored copy and the server's time. Nothing is written to the device.
        en: 'Page speed measurements: to learn how quickly pages load and respond for real visitors, whether visitors find what they came for, and whether our changes help, your browser measures the page it has just shown you — how long it took to start arriving, to show its first and its largest content, and until its links worked; how far it shifted while loading, which part of the page moved most (the header, the menu, the main column, a side column, the footer or a pop-up; a picture, a video, an embedded frame, text or a block) and whether that was before or after you moved to another page of the site; its slowest response to a tap or a key; how long moving to another page of the site took; and how long the site stayed on your screen and how many of its pages you opened in that visit — and sends those numbers with a coarse label: the kind of page (for example the home page, a category, a listing, a teacher profile or a search), the kind of browser (as above), phone or computer, Vietnamese or English, a rough memory class of the device when the browser reports one, which Cloudflare data centre carried the page and whether it was served from a stored copy, and how long our server took to answer. If an AI assistant in your browser uses one of the tools our pages offer it, the name of that tool is counted in the same way, never what was asked or by whom. Like every request, it arrives with your IP address, which is handled as for any request — the technical log described above and our abuse rate limit — and is never stored with the totals. Our server turns each number into one more count in a daily total and keeps nothing else: the totals hold no IP address, account, cookie, browser version or page address, so they do not identify anyone. Nothing is stored on your device. These totals are counted whatever you choose for Analytics, and are deleted after about 13 months.',
        vi: 'Số liệu tốc độ trang: để biết các trang tải và phản hồi nhanh đến đâu với người truy cập thật, người truy cập có tìm được điều họ cần không, và các thay đổi của chúng tôi có ích không, trình duyệt của bạn đo trang vừa hiển thị cho bạn — mất bao lâu để trang bắt đầu được nhận, để hiện nội dung đầu tiên và nội dung lớn nhất, và đến khi các liên kết trên trang dùng được; trang bị xê dịch bao nhiêu khi đang tải, phần nào của trang xê dịch nhiều nhất (đầu trang, thanh menu, cột chính, cột bên, chân trang hay một cửa sổ bật lên; một hình ảnh, một video, một khung nhúng, chữ hay một khối) và việc đó xảy ra trước hay sau khi bạn chuyển sang một trang khác của website; lần phản hồi chậm nhất của trang với một lần chạm hoặc một phím bấm; chuyển sang một trang khác của website mất bao lâu; và website hiển thị trên màn hình của bạn trong bao lâu, bạn đã mở bao nhiêu trang trong lượt truy cập đó — rồi gửi các con số đó kèm một nhãn khái quát: loại trang (ví dụ trang chủ, một danh mục, một tin đăng, một hồ sơ giáo viên hay một trang tìm kiếm), loại trình duyệt (như trên), điện thoại hay máy tính, tiếng Việt hay tiếng Anh, mức bộ nhớ ước lượng của thiết bị nếu trình duyệt cho biết, trung tâm dữ liệu Cloudflare nào đã chuyển trang và trang có được phục vụ từ bản lưu sẵn hay không, và máy chủ của chúng tôi mất bao lâu để trả lời. Nếu trợ lý AI trong trình duyệt của bạn dùng một công cụ mà trang của chúng tôi cung cấp, tên công cụ đó được đếm theo cùng cách, không bao giờ kèm nội dung được hỏi hay người hỏi. Như mọi yêu cầu khác, yêu cầu này kèm địa chỉ IP của bạn, được xử lý như với mọi yêu cầu — nhật ký kỹ thuật nêu ở trên và giới hạn tần suất chống lạm dụng — và không bao giờ được lưu cùng các tổng số. Máy chủ của chúng tôi biến mỗi con số thành thêm một lượt đếm trong một tổng số theo ngày và không lưu gì khác: các tổng số không chứa địa chỉ IP, tài khoản, cookie, phiên bản trình duyệt hay địa chỉ trang, nên không nhận diện được bất kỳ ai. Không có gì được lưu trên thiết bị của bạn. Các tổng số này được đếm bất kể bạn chọn gì cho Phân tích, và bị xóa sau khoảng 13 tháng.',
      },
      {
        // Visits to each page (owner, 2026-12-14): page-visit-ping.tsx → api/page-visits/route.ts → lib/page-visits/store.ts → table page_visits
        // (scripts/page-visits-ddl.mjs): page address, count, first and last day. shared.ts visitKey leaves out account, message and other
        // private pages. The half-hour digest (address + browser family + page) is held in memory only, under a key made at each start.
        en: 'Page visit count: when a public page has been on your screen for a second, your browser tells our server which page it is, and whether you came from a link in one of our emails. Our server adds one to that page’s number, and, for a link in an email, one to a second number for that page. We do not show these numbers on the site. Like every request, it arrives with your IP address, which our abuse rate limit holds in memory for about a minute. So that reloading does not count twice, it keeps a scrambled code made from your IP address, kind of browser and the page in memory for up to half an hour, never on disk. What is stored is the page’s address, its numbers and the first and last day it was opened: no IP address, account or cookie. It is deleted once nobody has opened the page for 400 days. For account, message and other private pages your browser sends nothing, and nothing is stored on your device.',
        vi: 'Số lượt xem trang: khi một trang công khai hiển thị trên màn hình của bạn được một giây, trình duyệt của bạn báo cho máy chủ của chúng tôi biết đó là trang nào và bạn có đến từ đường liên kết trong email của chúng tôi hay không. Máy chủ cộng thêm một vào con số của trang đó và, nếu bạn đến từ liên kết trong email, cộng thêm một vào một con số thứ hai của trang đó. Chúng tôi không hiển thị các con số này trên website. Như mọi yêu cầu khác, yêu cầu này kèm địa chỉ IP của bạn, được giới hạn tần suất chống lạm dụng giữ trong bộ nhớ khoảng một phút. Để việc tải lại trang không bị đếm hai lần, máy chủ giữ trong bộ nhớ tạm một mã đã xáo trộn, tạo từ địa chỉ IP, loại trình duyệt và trang đó, tối đa nửa giờ và không ghi vào ổ đĩa. Dữ liệu được lưu chỉ gồm địa chỉ trang, các con số của trang và ngày đầu tiên, ngày gần nhất trang được mở: không có địa chỉ IP, tài khoản hay cookie. Dữ liệu này bị xóa khi 400 ngày không có ai mở trang đó. Với trang tài khoản, tin nhắn và các trang riêng tư khác, trình duyệt của bạn không gửi gì, và không có gì được lưu trên thiết bị của bạn.',
      },
      {
        // Outcome sessions (Reach organic growth, task 08; owner 2026-12-13 "1 ok"): src/lib/outcome-beacon.ts (once per tab,
        // only with consent `a`, only in a build with NEXT_PUBLIC_OUTCOME_SESSIONS) → api/track/outcome → outcome-capture.ts →
        // outcome-store.ts (scripts/outcome-sessions-ddl.mjs: outcome_session = id, started_at, channel, family, lang, market;
        // outcome_action = kind, listing_id, conversation_id, seller_id — only a claim TRUE for the signed-in caller, within
        // ACTION_CREDIT_WINDOW_MS, 24 h). Labels: outcome-channel.ts CHANNELS / FAMILIES / MARKETS (refHost + utm only, never a
        // URL, query or click id value). Rent check: rental_journey_event (empty_result, alternative_opened, requirement_saved;
        // district + band = RENT_CHECK_KINDS, the kind of home; no budget or rent). Export: api/reach/outcomes + rental-journey, weekly cells, small cells folded or withheld.
        // Retention 28 weeks (purgeExpiredOutcomeSessions, daily cron); revoke deletes the tab's session and, signed in,
        // purgeProfileSessions (their shop's listings, the conversations they started).
        en: 'Visit outcomes: to learn which ways of finding this site lead people to contact a seller or post a listing — and only if you switch on Analytics, in a choice you made after our consent question named eno’s own count — when you open the website in a browser tab, your browser keeps a random code for that tab (eno_osid, in the table below) and our server records it once, with four labels: how you arrived (Google or Bing search, another search engine, an AI assistant, another website, a link carrying our campaign tags, an ad, or unknown — worked out from the name of the site you came from and the link’s campaign tags), the kind of page you arrived on (for example the home page, a listing, a category, a search, a guide or a tool, worked out from its address without the part after “?”), its language, and the city it is about. Your search words, the rest of the page address and any codes ads add to links are never kept. If you contact a seller or post a listing from that tab within 24 hours, the record also notes that listing and the conversation or shop involved; on the HCMC Rent Check it notes when a search found no homes, when you opened a suggested alternative and when you saved the search, with the district and the kind of home, never a budget or a rent. The record holds no IP address, browser details, page address, cookie or account, but the listing, conversation or shop it notes belongs to an account. Like every request, the one your browser sends for this arrives with your IP address and the address of the page you are on, which are handled as for any request — the technical log described above and our abuse rate limit — and never kept with the record. We use these records only to count, week by week, how many visits from each kind of source led to a contact or a listing, and how often a search on the HCMC Rent Check found no homes and what people did next; what leaves this website — to our own marketing tool — is those weekly totals, with small groups merged or left out, never a record. Each record is deleted after 28 weeks. Switching Analytics off deletes the record of the tab you switch it off in and, if you are signed in, every record linked to your shop or to conversations you started; the record of another tab you had open, if it notes nothing of yours, is deleted with the rest after 28 weeks. Deleting your account also deletes every record linked to your shop or to conversations you started.',
        vi: 'Kết quả lượt truy cập: để biết những cách tìm đến website này nào dẫn đến việc liên hệ người bán hoặc đăng tin — và chỉ khi bạn bật Phân tích, trong một lựa chọn bạn đưa ra sau khi câu hỏi xin đồng ý của chúng tôi nêu rõ số liệu riêng của eno — khi bạn mở website trong một thẻ trình duyệt, trình duyệt của bạn lưu một mã ngẫu nhiên cho thẻ đó (eno_osid, trong bảng bên dưới) và máy chủ của chúng tôi ghi nhận mã này một lần, kèm bốn nhãn: bạn đến từ đâu (tìm kiếm Google hoặc Bing, công cụ tìm kiếm khác, trợ lý AI, website khác, đường liên kết có thẻ chiến dịch của chúng tôi, quảng cáo, hoặc không rõ — được xác định từ tên website bạn vừa rời và thẻ chiến dịch của đường liên kết), loại trang bạn đến (ví dụ trang chủ, một tin đăng, một danh mục, trang tìm kiếm, một hướng dẫn hay một công cụ, được xác định từ địa chỉ trang, bỏ phần sau dấu “?”), ngôn ngữ của trang, và thành phố mà trang nói đến. Từ khóa tìm kiếm, phần còn lại của địa chỉ trang và các mã mà quảng cáo gắn vào đường liên kết không bao giờ được lưu. Nếu bạn liên hệ người bán hoặc đăng tin từ thẻ đó trong vòng 24 giờ, bản ghi cũng ghi nhận tin đăng đó và cuộc trò chuyện hoặc cửa hàng liên quan; trên công cụ Kiểm tra giá thuê nhà TP.HCM, bản ghi ghi nhận khi một lượt tìm không có nhà nào, khi bạn mở một gợi ý thay thế và khi bạn lưu tìm kiếm, kèm quận và loại nhà, không bao giờ kèm ngân sách hay giá thuê. Bản ghi không chứa địa chỉ IP, thông tin trình duyệt, địa chỉ trang, cookie hay tài khoản, nhưng tin đăng, cuộc trò chuyện hoặc cửa hàng mà bản ghi nêu thuộc về một tài khoản. Như mọi yêu cầu khác, yêu cầu mà trình duyệt của bạn gửi cho việc này kèm địa chỉ IP của bạn và địa chỉ trang bạn đang xem, được xử lý như với mọi yêu cầu — nhật ký kỹ thuật nêu ở trên và giới hạn tần suất chống lạm dụng — và không bao giờ được lưu cùng bản ghi. Chúng tôi chỉ dùng các bản ghi này để đếm, theo từng tuần, bao nhiêu lượt truy cập từ mỗi loại nguồn dẫn đến một lần liên hệ hoặc một tin đăng, và tần suất một lượt tìm trên công cụ Kiểm tra giá thuê nhà TP.HCM không có nhà nào cùng những gì mọi người làm tiếp theo; những gì rời khỏi website này — đến công cụ tiếp thị của chính chúng tôi — là các tổng số theo tuần đó, trong đó các nhóm nhỏ được gộp lại hoặc bỏ ra, không bao giờ là từng bản ghi. Mỗi bản ghi bị xóa sau 28 tuần. Tắt Phân tích sẽ xóa bản ghi của thẻ mà bạn dùng để tắt Phân tích và, nếu bạn đã đăng nhập, mọi bản ghi gắn với cửa hàng của bạn hoặc với các cuộc trò chuyện bạn bắt đầu; bản ghi của một thẻ khác bạn đang mở, nếu không ghi nhận điều gì của bạn, bị xóa cùng các bản ghi khác sau 28 tuần. Xóa tài khoản cũng xóa mọi bản ghi gắn với cửa hàng của bạn hoặc với các cuộc trò chuyện bạn bắt đầu.',
      },
      {
        en: 'The table below lists everything this site keeps on your device, and when each item is removed. Signing out removes your inbox, the drafts kept on this device, your AI conversation and the other copies of account data marked “when you sign out”; an unfinished teacher profile saved to your account stays there (see “Teacher profiles” above).',
        vi: 'Bảng dưới đây liệt kê mọi thứ website lưu trên thiết bị của bạn và thời điểm từng mục bị xóa. Khi đăng xuất, hộp thư, các bản nháp lưu trên thiết bị này, cuộc trò chuyện với trợ lý AI và các bản sao dữ liệu tài khoản khác được ghi “khi bạn đăng xuất” đều bị xóa; hồ sơ giáo viên chưa hoàn tất đã lưu vào tài khoản vẫn được giữ lại (xem mục “Hồ sơ giáo viên” ở trên).',
      },
      { table: ON_DEVICE },
    ],
  },
  {
    id: 'your-rights',
    title: { en: 'Your rights, and how long we take', vi: 'Quyền của bạn và thời hạn chúng tôi xử lý' },
    blocks: [
      {
        en: 'Vietnamese law gives you the right to know what is done with your data; to give consent and to withdraw it; to access your data and receive a copy; to correct it; to delete it; to restrict processing; to object to processing, including processing carried out automatically; to be told who your data has been shared with; to complain to the authorities and to take legal action; and to claim compensation for a violation.',
        vi: 'Pháp luật Việt Nam cho bạn quyền được biết dữ liệu của mình được xử lý thế nào; quyền đồng ý và rút lại sự đồng ý; quyền truy cập và nhận bản sao dữ liệu; quyền chỉnh sửa; quyền xóa; quyền hạn chế xử lý; quyền phản đối việc xử lý, kể cả xử lý tự động; quyền được biết dữ liệu của mình đã được chia sẻ cho ai; quyền khiếu nại với cơ quan có thẩm quyền và khởi kiện; và quyền yêu cầu bồi thường khi có vi phạm.',
      },
      {
        en: `You do not have to ask us for the two most common ones: your account settings let you export your data and delete your account yourself, at any time. For anything else, write to ${PRIVACY_EMAIL} from the email address or phone number linked to your account so we can be sure it is you.`,
        vi: `Bạn không cần yêu cầu chúng tôi với hai quyền phổ biến nhất: phần cài đặt tài khoản cho phép bạn tự xuất dữ liệu và tự xóa tài khoản bất cứ lúc nào. Với các yêu cầu khác, vui lòng gửi email tới ${PRIVACY_EMAIL} từ địa chỉ email hoặc số điện thoại gắn với tài khoản để chúng tôi xác nhận đúng là bạn.`,
      },
      {
        en: 'The law sets the clocks and we work to them. We acknowledge a request within 2 working days. We provide access, or a copy of your data, within 10 days. We act on a withdrawal of consent, a restriction, or an objection within 15 days. We delete data within 20 days. Each of those periods may be extended once where a request is genuinely complex — if we need to extend one, we will tell you before the original period runs out, and why.',
        vi: 'Pháp luật quy định thời hạn và chúng tôi tuân thủ. Chúng tôi xác nhận đã nhận yêu cầu trong vòng 2 ngày làm việc. Chúng tôi cung cấp quyền truy cập hoặc bản sao dữ liệu trong vòng 10 ngày. Chúng tôi thực hiện việc rút lại sự đồng ý, hạn chế xử lý hoặc phản đối xử lý trong vòng 15 ngày. Chúng tôi xóa dữ liệu trong vòng 20 ngày. Mỗi thời hạn có thể được gia hạn một lần khi yêu cầu thực sự phức tạp — nếu cần gia hạn, chúng tôi sẽ thông báo cho bạn trước khi thời hạn ban đầu kết thúc, kèm lý do.',
      },
      {
        en: 'Deleting your account removes your profile, your listings and your personal identifiers from the live service, and they fall out of backups as those backups roll over. What we keep after that is only what the law obliges us to keep — for example transaction records, sign-in records and reports already made to state authorities.',
        vi: 'Việc xóa tài khoản sẽ xóa hồ sơ, tin đăng và các thông tin định danh cá nhân của bạn khỏi hệ thống đang hoạt động, và các dữ liệu này được loại khỏi bản sao lưu khi bản sao lưu được thay thế theo chu kỳ. Sau đó chúng tôi chỉ giữ những gì pháp luật bắt buộc — ví dụ dữ liệu giao dịch, nhật ký đăng nhập và các báo cáo đã gửi cơ quan nhà nước.',
      },
      {
        en: 'If you think we have mishandled your data, tell us and we will look into it. You can also complain to the Ministry of Public Security (Department of Cybersecurity and High-Tech Crime Prevention, A05) at any point. You are not required to come to us first.',
        vi: 'Nếu bạn cho rằng chúng tôi đã xử lý dữ liệu của bạn không đúng, hãy cho chúng tôi biết và chúng tôi sẽ xem xét. Bạn cũng có thể khiếu nại với Bộ Công an (Cục An ninh mạng và phòng, chống tội phạm sử dụng công nghệ cao — A05) bất cứ lúc nào. Bạn không bắt buộc phải liên hệ với chúng tôi trước.',
      },
    ],
  },
  {
    id: 'retention',
    title: { en: 'How long we keep your data', vi: 'Chúng tôi lưu giữ dữ liệu của bạn trong bao lâu' },
    blocks: [
      {
        en: 'We keep personal data only while the purpose it was collected for still exists, and delete it when that purpose is fulfilled. Different data therefore has different lifetimes: account data lasts as long as your account; messages are kept while they are still a useful record for both sides and for resolving a report; identity-verification documents are deleted after a review window once the review is decided; information in listings removed from the platform is kept for 1 year from removal, as text only, and their photos and videos are deleted by the end of that year at the latest; transaction and contract records (including the text of a listing whose sale, order or agreement was recorded on the platform), and other records of the platform’s operation, are kept for at least 3 years from the date they arise; anything needed for an open report, dispute or request from the authorities is kept until it is settled; records of consent are kept as evidence of what you agreed to and when you withdrew it.',
        vi: 'Chúng tôi chỉ lưu giữ dữ liệu cá nhân khi mục đích thu thập vẫn còn, và xóa khi mục đích đã hoàn thành. Vì vậy mỗi loại dữ liệu có thời hạn khác nhau: dữ liệu tài khoản tồn tại cùng tài khoản; tin nhắn được giữ khi vẫn còn là bằng chứng hữu ích cho cả hai bên và cho việc giải quyết báo cáo; giấy tờ xác minh danh tính được xóa sau một thời hạn kể từ khi việc xem xét có kết quả; thông tin của tin đăng đã gỡ khỏi sàn được lưu giữ 01 năm kể từ ngày gỡ, chỉ dưới dạng văn bản, còn hình ảnh và video được xóa chậm nhất khi hết thời hạn này; hồ sơ giao dịch, hợp đồng (gồm nội dung văn bản của tin đăng có giao dịch mua bán, đặt mua hoặc thỏa thuận được ghi nhận trên sàn) và các hồ sơ khác về hoạt động của sàn được lưu giữ tối thiểu 3 năm kể từ ngày phát sinh; dữ liệu cần cho báo cáo, tranh chấp đang mở hoặc yêu cầu của cơ quan nhà nước được giữ cho đến khi giải quyết xong; bản ghi sự đồng ý được lưu làm bằng chứng về những gì bạn đã đồng ý và thời điểm bạn rút lại.',
      },
      // Sign-in records (2026-12-13 — src/lib/sign-in-record.ts, GoTrue's auth.audit_log_entries): Decree 333/2026 Art 16.6(b)–(c).
      {
        en: 'Sign-in records: when you sign in we record your account (with its email address or phone number), the time and your IP address, and when you sign out, the time and your IP address again. To meet Decree 333/2026/NĐ-CP we keep these records for at least 12 months, even if you delete your account. We use them only to look into misuse and to answer lawful requests from state authorities. The copy of your data you can export in your account settings includes them.',
        vi: 'Nhật ký đăng nhập: khi bạn đăng nhập, chúng tôi ghi lại tài khoản (kèm địa chỉ email hoặc số điện thoại của tài khoản), thời điểm và địa chỉ IP của bạn; khi bạn đăng xuất, chúng tôi cũng ghi lại thời điểm và địa chỉ IP. Để tuân thủ Nghị định 333/2026/NĐ-CP, chúng tôi lưu giữ nhật ký này ít nhất 12 tháng, kể cả khi bạn xóa tài khoản. Chúng tôi chỉ dùng nhật ký này để xem xét hành vi sai phạm và trả lời yêu cầu hợp pháp của cơ quan nhà nước. Bản sao dữ liệu mà bạn có thể tự xuất trong phần cài đặt tài khoản có kèm nhật ký này.',
      },
      // Partner leads (2026-12-15): Reach's sweep (app/api/_partner-leads.ts in ~/eno-reach-next) — 12 months after the lead's last
      // message or update, and within a day of the account's deletion (it asks eno.vn which of its people are gone).
      {
        en: 'Enquiries to partner shops: what our team records about an enquiry to a partner shop, and its notes about it, are deleted 12 months after the last message or update on that enquiry, and within a day after you delete your account.',
        vi: 'Yêu cầu gửi cửa hàng đối tác: những gì đội ngũ chúng tôi ghi lại về một yêu cầu gửi cửa hàng đối tác, cùng các ghi chú về yêu cầu đó, được xóa sau 12 tháng kể từ tin nhắn hoặc cập nhật cuối cùng của yêu cầu, và trong vòng một ngày sau khi bạn xóa tài khoản.',
      },
      ...(IS_SERVICES ? PRIVACY_SERVICES_RETENTION : []),
      // "Zalo for urgent cover" (2026-10-28 — src/lib/teachers/zalo.ts sweepZalo + the TeacherZaloReveal keys): what is kept,
      // for how long, and the one thing that outlives an account (the school's name on the teacher's record).
      {
        en: 'Zalo for urgent cover: a teacher’s Zalo number is kept only while they keep it switched on and their cover lessons on (while cover waits for a new cover notice to be accepted, it is kept but never shown). Each account that saw it is kept on that teacher’s record while the teacher profile exists — with the account’s business name, even after that account is deleted, so a teacher still knows who has their number. The one-way code of an internet connection used for the shared daily limit is erased the day after.',
        vi: 'Zalo cho dạy thay khẩn: số Zalo của giáo viên chỉ được lưu khi giáo viên vẫn bật mục này và vẫn bật dạy thay (khi dạy thay đang chờ chấp nhận thông báo mới, số vẫn được lưu nhưng không hiển thị). Mỗi tài khoản đã xem số được lưu trong bản ghi của giáo viên đó khi hồ sơ giáo viên còn tồn tại — kèm tên doanh nghiệp của tài khoản, kể cả sau khi tài khoản đó bị xóa, để giáo viên vẫn biết ai có số của mình. Mã một chiều của kết nối internet dùng cho giới hạn chung mỗi ngày được xóa vào ngày hôm sau.',
      },
      {
        en: 'We publish this as a principle rather than a table of exact day counts for data on our servers, because those counts live in the systems that apply them and a number printed here would be wrong the first time one changed. If you want to know how long a specific piece of your data will be kept, ask us and we will tell you.',
        vi: 'Chúng tôi công bố nội dung này dưới dạng nguyên tắc thay vì một bảng số ngày cụ thể cho dữ liệu trên máy chủ, vì các con số đó nằm trong chính hệ thống áp dụng chúng và một con số in ở đây sẽ sai ngay lần đầu thay đổi. Nếu bạn muốn biết một dữ liệu cụ thể của mình được lưu trong bao lâu, hãy hỏi và chúng tôi sẽ trả lời.',
      },
    ],
  },
  {
    id: 'security',
    title: { en: 'Security, and what happens if there is a breach', vi: 'Bảo mật và xử lý khi có sự cố lộ lọt dữ liệu' },
    blocks: [
      {
        en: 'Data travels over encrypted connections. Files that are not meant to be public are held in private storage that cannot be reached from the internet and is opened only through short-lived links issued to people entitled to see them. Sensitive payloads are stored encrypted. Access is limited to the people whose role needs it, and rate limits and abuse controls run on every sensitive endpoint.',
        vi: 'Dữ liệu được truyền qua kết nối mã hóa. Các tệp không nhằm mục đích công khai được lưu trong kho lưu trữ riêng không truy cập được từ internet và chỉ được mở qua đường dẫn ngắn hạn cấp cho người có quyền xem. Dữ liệu nhạy cảm được lưu ở dạng mã hóa. Quyền truy cập chỉ dành cho những người có nhiệm vụ cần đến, và giới hạn tần suất cùng các biện pháp chống lạm dụng được áp dụng ở mọi điểm truy cập nhạy cảm.',
      },
      {
        en: 'If a breach affects personal data, we notify the Ministry of Public Security within 72 hours of becoming aware of it, as the law requires — with what we know at the time, and the rest as we learn it. We notify you directly whenever the law requires it, and whenever the risk to you is real even if the obligation is arguable.',
        vi: 'Nếu có sự cố ảnh hưởng đến dữ liệu cá nhân, chúng tôi thông báo cho Bộ Công an trong vòng 72 giờ kể từ khi biết, theo quy định của pháp luật — với những thông tin có tại thời điểm đó, và bổ sung khi có thêm thông tin. Chúng tôi thông báo trực tiếp cho bạn bất cứ khi nào pháp luật yêu cầu, và cả khi rủi ro đối với bạn là có thật dù nghĩa vụ thông báo còn chưa rõ ràng.',
      },
    ],
  },
  {
    id: 'children',
    title: { en: 'Children', vi: 'Trẻ em' },
    blocks: [
      {
        en: 'This service is for adults (18 and over). We do not knowingly process the data of a child under 16. The law would require a parent’s or guardian’s verified consent for that, and we do not seek it, because children should not be using the service at all. If you believe a child has an account, tell us and we will remove it.',
        vi: 'Dịch vụ này dành cho người trưởng thành (từ đủ 18 tuổi). Chúng tôi không chủ ý xử lý dữ liệu của trẻ em dưới 16 tuổi. Pháp luật sẽ yêu cầu sự đồng ý đã được xác minh của cha mẹ hoặc người giám hộ cho việc đó, và chúng tôi không thu thập sự đồng ý này vì trẻ em hoàn toàn không nên sử dụng dịch vụ. Nếu bạn cho rằng một trẻ em đang có tài khoản, hãy báo cho chúng tôi và chúng tôi sẽ xóa tài khoản đó.',
      },
    ],
  },
  {
    id: 'changes',
    title: { en: 'Changes to this policy, and how to reach us', vi: 'Thay đổi chính sách và cách liên hệ với chúng tôi' },
    blocks: [
      {
        en: 'We may update this policy. Material changes are announced on the platform at least 5 days before they take effect, so you have time to read them and to object or withdraw consent before they apply.',
        vi: 'Chúng tôi có thể cập nhật chính sách này. Các thay đổi quan trọng được thông báo trên nền tảng ít nhất 5 ngày trước khi có hiệu lực, để bạn có thời gian đọc, phản đối hoặc rút lại sự đồng ý trước khi thay đổi được áp dụng.',
      },
      CONTACT_CLOSING,
    ],
  },
]

const isTable = (b: Block): b is { table: Table } => 'table' in b

/**
 * The sections that are LISTS OF DEFINITIONS, every paragraph opening on a label ("Account information: …", "Publish
 * checks: …"). LegalText sets that label in the foreground weight (`lead`), so they scan as lists rather than walls of
 * same-weight prose (2026-11-06 audit). No word changes, and the textContent PRIVACY_TEXT_FINGERPRINT hashes is the same.
 */
const LABELLED = new Set(['what-we-collect', 'automated'])

/**
 * ⚠️ "LAST UPDATED" IS THE AMENDMENT'S PUBLICATION DATE, ON BOTH EDITIONS. This text changed on both
 * builds (the curated Vietnamese, Consent v2, and the cross-border paragraph that no longer claims a
 * dossier filing — PDP_DOSSIERS_FILED), and it shipped in the deploy that published the October legal
 * amendment, so it carried that deploy's date: LEGAL_AMENDMENT.published
 * (src/lib/compliance/legal-amendment.ts; infra/vn-node/legal-amendment-gate.sh holds it to the real
 * deploy day). A typed "October 2026" would silently go wrong if the deploy slipped.
 * ⚠️ Both dates are passed as authored strings rather than a {date} placeholder: the page stays a
 * synchronous component with no `lang` param, so <Bilingual> picks the language and each side carries
 * its own date format (01/10/2026 vs 1 October 2026).
 * Flipping PDP_DOSSIERS_FILED changes the text again: give this its new date in the same commit.
 * ⚠️ THE TEXT CHANGED AGAIN WITH THE TERMS' VERSION 3 (2026-10-07): the moderators' AI review of reports —
 * the Google row and "Automated decisions", both editions — and, on eno.vn, the partner e-Visa section
 * (src/lib/privacy-partner-visa-copy.ts) with its row in "Who else receives your data". They ship in the
 * deploy that publishes that amendment, so LEGAL_AMENDMENT.published — version 3's since 2026-10-07 — dates
 * them, as the October amendment's dated the text before; the gate holds it to the real deploy day. Shipped
 * in any other deploy, a change here needs its own date in that commit.
 * ⚠️ COVER LESSONS (2026-10-07) added the "Teacher profiles" paragraph AFTER version 3 went out (c1e00b292), so
 * version 3's day does not date it: PRIVACY_TEXT_PUBLISHED below does (the owner decides whether it is a material
 * change under the 5-day notice below).
 *
 * ⛔ AND SO THIS TEXT NOW HAS ITS OWN DATE — PRIVACY_TEXT_PUBLISHED (src/lib/compliance/privacy-updated.ts; D12,
 * owner 2026-10-08: one dated /privacy update, shipped with the Sign in with Apple dark deploy). It dates the Apple
 * rows (the recipient, the account information, the email hash Meta no longer gets for Apple accounts, Apple among
 * the sign-in choices counted) AND the teacher paragraph above, which ride that deploy rather than an amendment's.
 * LAST_UPDATED prints the LATER of it and LEGAL_AMENDMENT.published, so a future Terms amendment that re-dates
 * /privacy still does. ⛔ THE GATE HOLDS THE DAY, NOT THE CHANGE (commit gate B1, opus): legal-amendment-gate.sh
 * refuses a deploy whose new PRIVACY_TEXT_PUBLISHED is not today in Vietnam, but nothing notices a later edit to this
 * text that leaves the date alone — so re-date it, in that deploy's commit, with any change here that ships outside
 * an amendment.
 * ⛔ TEACHER JOB MATCHING (2026-10-09) rides the same date: the Anthropic (Claude) recipient row, its purpose and the
 * automated-decisions paragraph shipped the same Vietnamese day as the Apple rows, so PRIVACY_TEXT_PUBLISHED
 * (2026-10-09) dates them too — the owner's call ("apply recommended": immediate). Its parallel record
 * (PRIVACY_AMENDMENT) was dropped for this one, already live.
 * ⛔ AND THE e-VISA SUBCATEGORY (owner, 2026-10-14) rides it too: the shared "Messages to e-Visa sellers" paragraph and
 * the partner e-Visa section's narrowed first sentence (src/lib/privacy-partner-visa-copy.ts), live with the deploy —
 * PRIVACY_TEXT_PUBLISHED is that deploy's day. (The /prohibited amendment in the same deploy has its own record and
 * window, PROHIBITED_AMENDMENT — it does not date this page.)
 * ⛔ AND THE IDENTITY CHANGE (owner, 2026-10-15 — not material: live with the deploy, no 5-day window): a verified
 * identity counts in the trust score while it is current, every account, both editions (the identity and trust
 * paragraphs; "a selfie" — the paper code went 2026-09-04; "điểm uy tín" throughout the Vietnamese), and in the same
 * deploy the teacher's "Identity verified" mark (the teacher paragraph and its consent purpose) — an OPT-IN in that
 * deploy (efc3e64c9), AUTOMATIC since the next one (below). PRIVACY_TEXT_PUBLISHED is that deploy's day.
 * ⛔ AND THE MARK BECAME AUTOMATIC (owner, 2026-10-16: "if they verify it should be auto not need to ask they consent by
 * uploading kyc"; the 5-day promise in "Changes to this policy": "On deploy" — treated as NOT material, the owner's call,
 * recorded with counsel's question in docs/compliance/pdpl-dossier-draft.md): the identity paragraph's pointer, the
 * teacher paragraph (shown while current and the name matches, never the document, hidden at any time — before
 * publishing too — the declaration as its record, and the identity-v1 cohort shown on the same terms), the consent
 * purpose, and the general basis's "off until you turn it on", which now carves the mark out. The date the text gives
 * for the earlier declaration's last day is identity-v2's `effective` (declaration-text.ts — page.test.tsx holds
 * them together). PRIVACY_TEXT_PUBLISHED is that deploy's day.
 * ⛔ AND THE TEACHER'S "IMPROVE WITH AI" AND THE REQUIRED CV (owner, 2026-10-21: "add ai enhancement once they write about
 * them … use gemini 3.8 flash"; "it says cv is optional, its not they should include cv"; live with the deploy, the
 * owner's call — the rewrite is a new feature that runs only when the teacher asks, under its own consent recorded before
 * anything is sent, and the CV rule tightens what a new profile needs and changes no recipient): the Google row (what the
 * rewrite receives and never receives, its purpose, and the CV clause — replaced or removed at any time, deleted with the profile),
 * the teacher paragraph (the rewrite, the suggestion staying in the form, its two records and the data export; a new
 * profile needs a CV; "replace the CV on the last step"), an automated-decisions paragraph, "the CV" among the counted
 * Publish refusals, and the Anthropic row's about text "as the teacher saved them". PRIVACY_TEXT_PUBLISHED is that
 * deploy's day (2026-10-22; the CV dates are fixed since that deploy — privacy-updated.ts).
 * ⛔ AND, THE SAME DAY, THE TEACHER PHONE REQUIRED AND THE JOB-MATCH SWITCHES ON BY DEFAULT (owner, 2026-10-22: "also phone
 * number is mandatory and all toggles should be on by default go" — "Everyone, on next save"; "On by default everywhere";
 * live with the deploy, not treated as material — the owner's call, an accepted risk recorded in
 * docs/compliance/pdpl-dossier-draft.md [OWNER DECISION 2026-10-22]): the Anthropic row and its purpose ("with job matches
 * on", the default named; the staff named by their switch), the teacher paragraph (the phone on every save — at the next
 * save for a profile without one, never for a save that only hides or switches off — and what staff use it for; the
 * default, switching off before Publish or any time after, the unsubscribe link, an existing profile's own choice, the
 * stamps and the 'teacher.optins.default' record), the consent purpose (leaving a switch on and publishing counts), the
 * general basis's second carve-out, and the automated-decisions paragraph. PRIVACY_TEXT_PUBLISHED stays 2026-10-22.
 * ⛔ AND THE TERMS' VERSION 4 (2026-11-25 — the renters' availability check removed, b6750b930; owner: "update legal pages no
 * need to warn users"): the "Rental availability list" row leaves the device-storage table, "the rental check" leaves the
 * sign-in places counted, and "Messages" says where the requests already sent stay and how they go. They ship in the deploy
 * that publishes that amendment, so LEGAL_AMENDMENT.published dates them (as version 3's did in October); the same deploy
 * carries PRIVACY_TEXT_PUBLISHED's own 2026-11-25 (the English heading), so the two dates agree — re-date them together.
 * ⛔ AND THE AI PROVIDER (2026-11-26 — owner: Claude first, Gemini as the backup; "Update now, no notice"): Anthropic (Claude)
 * now heads the AI recipients row, with Google (Gemini) behind it, and every paragraph that named Gemini as the model says
 * so. OUTSIDE an amendment (the Terms and the Quy chế name no AI provider), so PRIVACY_TEXT_PUBLISHED alone dates it
 * (2026-11-26, privacy-updated.ts), immediate — no notice window, no announcement, no consent re-asked.
 * ⛔ AND THE TERMS' VERSION 5 (2026-11-29 — owner: "remove eno.forum mentions from eno.vn everywhere"; immediate, asked:
 * "Immediately (Recommended)"): the affiliation paragraph (AFFILIATION) leaves "Who is responsible for your data", on both
 * editions. It ships in the deploy that publishes that amendment, so LEGAL_AMENDMENT.published dates it, and the same
 * commit re-dates PRIVACY_TEXT_PUBLISHED to that day (privacy-updated.ts), so the two dates agree — re-date them together.
 * ⛔ AND GOOGLE ADSENSE (2026-11-30 — owner, 2026-11-29: "Only with Advertising consent (Recommended)"; immediate, "Immediate,
 * same as today (Recommended)"): a recipients row, the consent purpose, an Advertising paragraph under "Cookies, tracking and
 * your device", the "runs only if" / "turning a use off" sentences and the device-storage row. It ships with the Quy chế's
 * version 8 (REGULATIONS_AMENDMENT), which this page does not read: the Terms did not change, so LEGAL_AMENDMENT keeps
 * 29/11/2026 and PRIVACY_TEXT_PUBLISHED alone dates this text (2026-11-30, privacy-updated.ts) — re-date it with
 * REGULATIONS_AMENDMENT if the deploy slips.
 * ⛔ AND THE SAME DAY, GOOGLE'S ADS FOR EVERY WEBSITE VISITOR (owner, 2026-11-30: "no need to ask just serve everyone"; the
 * Quy chế's version 9): the same places say Google's ads show to everyone, personalised only with Advertising, the AdSense
 * cookies are no longer deleted on withdrawal and have their own device-storage row, a purpose for showing them, a carve-out
 * in the basis paragraph, and — owner: "re-ask everyone" — "or sooner" on the 12-month line. PRIVACY_TEXT_PUBLISHED stays
 * 2026-11-30; only the fingerprint moved. ⚠️ The deploy gate cannot see this (the date equals the deployed one): if it ships
 * on a later day, re-date PRIVACY_TEXT_PUBLISHED and REGULATIONS_AMENDMENT by hand.
 * ⛔ AND THE SAME DAY AGAIN, GOOGLE'S ADS IN THE APPS (owner, 2026-11-30: "ios and android apps next they should show ads too" →
 * "Same slots as website", "No prompt, non-personalised", legal "Immediate"; the Quy chế's version 10): the recipients row
 * (website AND apps from iOS 1.4 / Android 1.0.6 — what Google receives there, the identifiers), its purpose, the device-storage
 * row for the apps' identifiers, the purpose and the basis carve-out, the cookies paragraph and the in-app sentence ("always
 * off" is about the switches; the apps show non-personalised ads). PRIVACY_TEXT_PUBLISHED stays 2026-11-30; only the
 * fingerprint moved. ⚠️ The deploy gate cannot see this either: if it ships on a later day, re-date PRIVACY_TEXT_PUBLISHED and
 * REGULATIONS_AMENDMENT by hand.
 * ⛔ AND THE SAME DAY ONCE MORE, THE AD REQUEST'S TRIGGER (the Quy chế's version 11 — the feeds' native ad placements, owner,
 * 2026-11-30): this page names no feed placement ("a few fixed, labelled places" stays true), but the slots now load only
 * near the screen, so the recipients row and the cookies paragraph say "when an ad space on a page comes near your screen"
 * instead of "when a page with an ad space loads". PRIVACY_TEXT_PUBLISHED stays 2026-11-30; only the fingerprint moved.
 * ⛔ AND 2026-12-03, MORE AD PLACES AND "REMOVE ADS" ON GOOGLE'S WORD (the Quy chế's version 13, owner, 2026-12-03): "a few" left the
 * fixed, labelled places, the AdSense paragraph's exception says the ads go only when Google confirms, and the device-storage
 * rows name eno:noads, eno:fav-asked and eno:fav-code. PRIVACY_TEXT_PUBLISHED moves to that day, with REGULATIONS_AMENDMENT.
 */
// ISO dates compare as strings.
const LAST_UPDATED_ON = LEGAL_AMENDMENT.published > PRIVACY_TEXT_PUBLISHED ? LEGAL_AMENDMENT.published : PRIVACY_TEXT_PUBLISHED
const LAST_UPDATED = {
  en: `Last updated: ${dateEn(LAST_UPDATED_ON)}`,
  vi: `Cập nhật lần cuối: ${dateVi(LAST_UPDATED_ON)}`,
}

export default function PrivacyPage() {
  // The English h1 past 20 characters (Seobility crawl 3: "Privacy Policy", 14, "H1 too short"; owner, 2026-11-24: "do it" —
  // re-dated, privacy-updated.ts). It still OPENS with "Privacy Policy", the cookie bar's words for it: that card's copy is
  // fingerprinted (CONSENT_COPY_VERSION), so the link keeps its name and names the start of the title.
  return (
    <ContentPage
      title="Privacy Policy: how we handle your data"
      titleVi="Chính sách bảo vệ dữ liệu cá nhân"
      meta={
        <>
          <p className="mt-3 text-sm text-ink-4"><Bilingual en={LAST_UPDATED.en} vi={LAST_UPDATED.vi} /></p>
          <LegalLanguageNote />
        </>
      }
      sections={SECTIONS.map((s) => ({ id: s.id, label: s.title.en, labelVi: s.title.vi }))}
    >
      {SECTIONS.map((s) => (
        <ContentSection key={s.id} id={s.id} title={s.title.en} titleVi={s.title.vi}>
          <div className="space-y-2">
            {s.blocks.map((b, j) =>
              isTable(b) ? (
                <div key={j} className="py-2">
                  <LegalTable caption={b.table.caption} head={b.table.head} rows={b.table.rows} />
                </div>
              ) : (
                <p key={j} className="text-base leading-relaxed text-body"><LegalText en={b.en} vi={b.vi} lead={LABELLED.has(s.id)} /></p>
              ),
            )}
          </div>
        </ContentSection>
      ))}
      <div className="pt-2">
        <CookieSettingsButton />
      </div>
    </ContentPage>
  )
}
