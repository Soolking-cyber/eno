/**
 * A TOUR OR TICKET UNDER THREE TRAVEL GUIDES (owner, 2026-12-24: "tickets on travel guides"). AccessTrade campaigns `klookvn` and
 * `getyourguide_rakuten` (both approved): the reader's click goes through GET /api/buy/<key>?from=guide, counted like a shop's Buy button.
 * GetYourGuide on the English Cu Chi and My Son guides (its tours there have thousands of reviews), Klook on the Vietnamese ones and
 * on the Temple of Literature, where GetYourGuide's tour had three. ⚠️ GetYourGuide's 7 % is announced for 11 Dec to 27 Jan only: re-read its rate then.
 * ⛔ A FIXED LIST BY GUIDE SLUG, never a rule on words: a page gets a ticket link only when someone has read both pages.
 * ⛔ NO PRICE HERE: the seller changes it by date and country, and the guide already states the gate price.
 * The Vinpearl theatre guides show the VinWonders shop instead (guides/promo.ts).
 */
export const KLOOK_CAMPAIGN_ID = '4704521809526929067'
export const GETYOURGUIDE_CAMPAIGN_ID = '6872416627387563539'

type Ticket = { key: string; campaignId: string; page: string; en: string; vi: string; guides: readonly string[] }

export const GUIDE_TICKETS: readonly Ticket[] = [
  {
    key: 'gyg-cu-chi', campaignId: GETYOURGUIDE_CAMPAIGN_ID, page: 'https://www.getyourguide.com/ho-chi-minh-city-l272/ho-chi-minh-city-cu-chi-tunnels-morning-or-afternoon-tour-t60689/',
    en: 'Cu Chi Tunnels guided tour on GetYourGuide', vi: 'Tour Địa đạo Củ Chi có hướng dẫn viên trên GetYourGuide',
    guides: ['cu-chi-tunnels'],
  },
  {
    key: 'gyg-my-son', campaignId: GETYOURGUIDE_CAMPAIGN_ID, page: 'https://www.getyourguide.com/hoi-an-l831/hoi-an-my-son-sanctuary-rice-paper-with-boat-trip-lunch-t464261/',
    en: 'My Son tour from Hoi An or Da Nang on GetYourGuide', vi: 'Tour Mỹ Sơn từ Hội An hoặc Đà Nẵng trên GetYourGuide',
    guides: ['my-son-sanctuary'],
  },
  {
    key: 'klook-cu-chi', campaignId: KLOOK_CAMPAIGN_ID, page: 'https://www.klook.com/activity/1471-cu-chi-tunnels-experience-ho-chi-minh-city/',
    en: 'Cu Chi Tunnels half-day tour on Klook', vi: 'Tour nửa ngày Địa đạo Củ Chi trên Klook',
    guides: ['dia-dao-cu-chi-gia-ve-cach-di'],
  },
  {
    key: 'klook-my-son', campaignId: KLOOK_CAMPAIGN_ID, page: 'https://www.klook.com/activity/9371-my-son-sanctuary-tour-da-nang/',
    en: 'My Son day tour from Da Nang on Klook', vi: 'Tour Mỹ Sơn từ Đà Nẵng trên Klook',
    guides: ['thanh-dia-my-son-gia-ve-cach-di'],
  },
  {
    key: 'klook-van-mieu', campaignId: KLOOK_CAMPAIGN_ID, page: 'https://www.klook.com/activity/237349-temple-of-literature-ticket-in-ha-noi/',
    en: 'Temple of Literature ticket with a guide on Klook', vi: 'Vé Văn Miếu kèm hướng dẫn viên trên Klook',
    guides: ['temple-of-literature-hanoi', 'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua'],
  },
]

export const guideTicket = (slug: string): Ticket | null => GUIDE_TICKETS.find((t) => t.guides.includes(slug)) ?? null
export const ticketByKey = (key: string): Ticket | null => GUIDE_TICKETS.find((t) => t.key === key) ?? null
