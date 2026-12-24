/**
 * A TOUR OR TICKET ON KLOOK UNDER THREE TRAVEL GUIDES (owner, 2026-12-24: "tickets on travel guides"). AccessTrade campaign
 * `klookvn` (approved): the reader's click goes through GET /api/buy/<key>?from=guide, counted like a shop's Buy button.
 * ⛔ A FIXED LIST BY GUIDE SLUG, never a rule on words: a page gets a ticket link only when someone has read both pages.
 * ⛔ NO PRICE HERE: Klook changes it by date and country, and the guide already states the gate price.
 * The Vinpearl theatre guides show the VinWonders shop instead (guides/promo.ts).
 */
export const KLOOK_CAMPAIGN_ID = '4704521809526929067'

type Ticket = { key: string; page: string; en: string; vi: string; guides: readonly string[] }

export const GUIDE_TICKETS: readonly Ticket[] = [
  {
    key: 'klook-cu-chi', page: 'https://www.klook.com/activity/1471-cu-chi-tunnels-experience-ho-chi-minh-city/',
    en: 'Cu Chi Tunnels half-day tour on Klook', vi: 'Tour nửa ngày Địa đạo Củ Chi trên Klook',
    guides: ['cu-chi-tunnels', 'dia-dao-cu-chi-gia-ve-cach-di'],
  },
  {
    key: 'klook-my-son', page: 'https://www.klook.com/activity/9371-my-son-sanctuary-tour-da-nang/',
    en: 'My Son day tour from Da Nang on Klook', vi: 'Tour Mỹ Sơn từ Đà Nẵng trên Klook',
    guides: ['my-son-sanctuary', 'thanh-dia-my-son-gia-ve-cach-di'],
  },
  {
    key: 'klook-van-mieu', page: 'https://www.klook.com/activity/237349-temple-of-literature-ticket-in-ha-noi/',
    en: 'Temple of Literature ticket with a guide on Klook', vi: 'Vé Văn Miếu kèm hướng dẫn viên trên Klook',
    guides: ['temple-of-literature-hanoi', 'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua'],
  },
]

export const guideTicket = (slug: string): Ticket | null => GUIDE_TICKETS.find((t) => t.guides.includes(slug)) ?? null
export const ticketByKey = (key: string): Ticket | null => GUIDE_TICKETS.find((t) => t.key === key) ?? null
