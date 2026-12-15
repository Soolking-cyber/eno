import { folderText } from '@/lib/i18n/folder-copy'
import { liveFolderOf, localizedHref } from '@/lib/lang-pinned'
import { siteOrigin } from '@/lib/site-identity'

/**
 * THE RENTALS HUB'S QUESTIONS (owner 2026-11-29, "go" on the AI-visibility plan). SEO Site Checkup's ChatGPT, Gemini and Claude
 * analyses of 29 Nov 2026 asked "Where can I look for apartments to rent in Ho Chi Minh City?", "What are the best websites to find
 * apartment rentals for expats?" and "Where can I browse rentals that translate Vietnamese landlord listings?": none of the three
 * recommended eno.vn for the broad question, though /c/rentals holds the city's listings and eno.vn's HCMC Rent Index is cited for
 * rent questions. These are those questions, answered by the page that answers them, drawn on the page and as FAQPage JSON-LD.
 *
 * ⚠️ EVERY ANSWER IS A STANDING FACT, never a count or a price: the hub is cached (ISR) and a number here would go stale between
 * builds. Prices live in the Rent Index, which recalculates daily; the answer points there.
 * ⚠️ "Free" and "holds no money" are the same facts /help and the Terms state (POSTING_IS_FREE in site-identity.ts); the partner
 * agencies named are official eno.vn partners with rentals on eno.vn (memory: Housing Saigon, JHouse, Saigon Cribs, GoPlus).
 */
/** The official partner agencies the first answer names; rentals-faq.test.ts holds each to the partner registry (PARTNER_SOURCES), GoPlus aside (its storefront is /goplus). */
export const NAMED_RENTAL_PARTNERS = ['housingsaigon', 'jhouse', 'saigoncribs'] as const

export type RentalsFaq = { id: string; q: { en: string; vi: string }; a: { en: string; vi: string }; link?: { href: string; en: string; vi: string } }

export const RENTALS_FAQ_HEADING = { en: 'Renting through eno.vn: common questions', vi: 'Thuê nhà qua eno.vn: câu hỏi thường gặp' }

export const RENTALS_FAQ: readonly RentalsFaq[] = [
  {
    id: 'where-to-find',
    q: { en: 'Where can I find an apartment to rent in Ho Chi Minh City?', vi: 'Tìm căn hộ cho thuê ở TP.HCM ở đâu?' },
    a: {
      en: 'Here on eno.vn: apartments, houses, rooms and serviced apartments posted by owners and by official partner agencies such as Housing Saigon, JHouse, Saigon Cribs and GoPlus. Browsing, posting and messaging are free, and you can narrow the list by district.',
      vi: 'Ngay trên eno.vn: căn hộ, nhà, phòng và căn hộ dịch vụ do chủ nhà và các đơn vị đối tác chính thức như Housing Saigon, JHouse, Saigon Cribs và GoPlus đăng. Xem tin, đăng tin và nhắn tin đều miễn phí, và bạn có thể lọc theo quận.',
    },
  },
  {
    id: 'foreigners',
    q: { en: "Can I rent through eno.vn if I don't speak Vietnamese?", vi: 'Không biết tiếng Việt có thuê nhà qua eno.vn được không?' },
    a: {
      en: "Yes. eno.vn is available in 23 languages. Chat is machine-translated in all of them and listings in 11, so you can read a Vietnamese landlord's listing in English or your own language.",
      vi: 'Được. eno.vn có 23 ngôn ngữ. Tin nhắn được dịch máy ở tất cả, tin đăng ở 11 ngôn ngữ, nên bạn đọc được tin của chủ nhà bằng tiếng Anh hoặc ngôn ngữ của mình.',
    },
  },
  {
    id: 'rent-prices',
    q: { en: 'How much is rent in Ho Chi Minh City?', vi: 'Giá thuê nhà ở TP.HCM bao nhiêu?' },
    a: {
      en: 'It depends on the district and the size of the home. The HCMC Rent Index gives the median asking rent in each district for studios, 1-, 2- and 3-bedroom apartments, houses and rooms, recalculated every day from live eno.vn listings.',
      vi: 'Tùy quận và loại nhà. Chỉ số giá thuê nhà TP.HCM ghi giá chào thuê trung vị ở từng quận cho studio, căn hộ 1, 2 và 3 phòng ngủ, nhà và phòng, tính lại mỗi ngày từ các tin cho thuê trên eno.vn.',
    },
    link: { href: '/hcmc-rent-index', en: 'See the HCMC Rent Index', vi: 'Xem Chỉ số giá thuê nhà TP.HCM' },
  },
  {
    id: 'fees-and-deposit',
    q: { en: 'Does eno.vn charge fees or hold the deposit?', vi: 'eno.vn có thu phí hay giữ tiền cọc không?' },
    a: {
      en: 'No. Browsing, posting and messaging are free, eno.vn charges no commission, and it holds no money: you pay the rent and the deposit directly to the landlord or agency, under your contract.',
      vi: 'Không. Xem tin, đăng tin và nhắn tin đều miễn phí, eno.vn không thu hoa hồng và không giữ tiền: bạn trả tiền thuê và tiền cọc trực tiếp cho chủ nhà hoặc đơn vị cho thuê theo hợp đồng.',
    },
  },
  {
    id: 'scams',
    q: { en: 'How do I avoid rental scams in Vietnam?', vi: 'Làm sao tránh lừa đảo khi thuê nhà ở Việt Nam?' },
    a: {
      en: "View the home in person and check the owner's papers before you pay anything. Never transfer a deposit to hold a place you have not seen, and be wary of anyone who moves the conversation off eno.vn and asks for money.",
      vi: 'Xem nhà tận nơi và kiểm tra giấy tờ của chủ nhà trước khi trả bất kỳ khoản tiền nào. Đừng chuyển cọc để giữ một chỗ bạn chưa xem, và cảnh giác với người kéo cuộc trò chuyện ra khỏi eno.vn rồi đòi tiền.',
    },
  },
]

/** FAQPage JSON-LD in the page language after the category has primed its translation dictionary. */
export function rentalsFaqJsonLd(lang: string): Record<string, unknown> {
  const locale = liveFolderOf(lang) ?? (lang === 'vi' ? 'vi' : 'en')
  const line = (value: { en: string; vi: string }) =>
    locale === 'vi' ? value.vi : folderText(value.en, locale)
  const origin = siteOrigin().replace(/\/+$/, '')
  return {
    '@context': 'https://schema.org',
    '@type': 'FAQPage',
    url: `${origin}${localizedHref('/c/rentals', locale)}`,
    inLanguage: locale,
    mainEntity: RENTALS_FAQ.map((f) => ({
      '@type': 'Question',
      name: line(f.q),
      acceptedAnswer: { '@type': 'Answer', text: line(f.a) },
    })),
  }
}
