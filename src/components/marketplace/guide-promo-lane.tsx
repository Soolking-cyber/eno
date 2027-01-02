'use client'

import Link from 'next/link'
import { useRouter } from 'next/navigation'
import { useLanguage } from '@/context/language-context'
import { localizedHref, pinnedPair, pinnedVariant } from '@/lib/lang-pinned'
import { Bilingual } from './bilingual'
import { Button } from '@/components/ui/button'
import type { SerializedListingCard } from '@/lib/types'
import type { GuidePromo, PromoTopic } from '@/lib/guides/promo'
import { ListingCard } from './listing-card'
import { LANE_CARD_SIZES, LANE_CARD_W, LANE_HEAD, Shelf } from './shelf'

type Tr = (en: string, vi: string) => string

/**
 * The lane's heading in the page's language. ⚠️ EVERY LITERAL STAYS INSIDE tr(): scripts/gen-ui-strings.mjs harvests quoted
 * arguments only, and the harvest is what puts these lines into the language folders' dictionaries.
 */
function topicTitle(topic: PromoTopic, tr: Tr): string {
  switch (topic) {
    case 'homes': return tr('Homes for rent on eno.vn', 'Nhà cho thuê trên eno.vn')
    case 'homes-hanoi': return tr('Homes for rent in Hanoi on eno.vn', 'Nhà cho thuê ở Hà Nội trên eno.vn')
    case 'homes-danang': return tr('Homes for rent in Da Nang on eno.vn', 'Nhà cho thuê ở Đà Nẵng trên eno.vn')
    case 'cars': return tr('Cars for sale on eno.vn', 'Ô tô đang bán trên eno.vn')
    case 'motorbikes': return tr('Motorbikes for sale on eno.vn', 'Xe máy đang bán trên eno.vn')
    case 'motorbike-rental': return tr('Motorbikes to rent on eno.vn', 'Xe máy cho thuê trên eno.vn')
    case 'car-rental': return tr('Cars to rent on eno.vn', 'Ô tô cho thuê trên eno.vn')
    case 'phones': return tr('Phones on eno.vn', 'Điện thoại trên eno.vn')
    case 'laptops': return tr('Laptops on eno.vn', 'Laptop trên eno.vn')
    case 'tvs': return tr('TVs on eno.vn', 'Tivi trên eno.vn')
    case 'monitors': return tr('Monitors on eno.vn', 'Màn hình máy tính trên eno.vn')
    case 'furniture': return tr('Furniture and appliances on eno.vn', 'Nội thất và đồ gia dụng trên eno.vn')
    case 'kitchen': return tr('Kitchen appliances on eno.vn', 'Đồ dùng nhà bếp trên eno.vn')
    case 'fashion': return tr('Clothing on eno.vn', 'Quần áo trên eno.vn')
    case 'cleaning': return tr('Cleaning services on eno.vn', 'Dịch vụ dọn dẹp trên eno.vn')
    case 'tours': return tr('Tours on eno.vn', 'Tour du lịch trên eno.vn')
    case 'esim': return tr('SIMs and eSIMs on eno.vn', 'SIM và eSIM trên eno.vn')
    case 'teaching-jobs': return tr('English teaching jobs on eno.vn', 'Việc làm giáo viên tiếng Anh trên eno.vn')
    case 'teachers': return tr('English teachers on eno.vn', 'Giáo viên tiếng Anh trên eno.vn')
    case 'goods': return tr('Second-hand on eno.vn', 'Đồ cũ trên eno.vn')
  }
}

/** The action under the lane: its words and where it goes. */
function actionLink(action: NonNullable<GuidePromo['action']>, tr: Tr): { href: string; label: string } {
  switch (action) {
    case 'join': return { href: '/teachers/join', label: tr('Create your free teacher profile', 'Tạo hồ sơ giáo viên miễn phí') }
    case 'post': return { href: '/post', label: tr('Post a listing free', 'Đăng tin miễn phí') }
    case 'post-job': return { href: '/post?category=jobs', label: tr('Post a teaching job free', 'Đăng tin tuyển giáo viên miễn phí') }
    case 'post-home': return { href: '/post?category=rentals', label: tr('List your home for rent free', 'Đăng cho thuê nhà miễn phí') }
  }
}

/**
 * ONE SWIPEABLE ROW UNDER A GUIDE'S INTRO (owner 2026-12-09: "the grid mode view suits best maybe one line swipable insert like an
 * ad saying checkout … on eno") — the home page's lane, not a new surface: <Shelf look="lane"> and <ListingCard lane>, so the
 * cards are the feed's own (photo square, price, title, place) and every ⛔ ruling in shelf.tsx holds here (no edge fade, no
 * swipe beam on a phone lane, the peeking card is the cue, See all as the round arrow disc). A phone lane sends its first
 * cards only and mounts the rest on touch or idle (LANE_HEAD), as the home's do.
 */
export function GuidePromoLane({
  cards,
  shop,
  topic,
  seeAll: seeAllPlain,
  action,
  prices,
  sizes = [],
  more,
  className = 'mt-8',
}: {
  cards: SerializedListingCard[]
  /** A partner's name: "Check out {name} on eno.vn". */
  shop?: string
  topic?: PromoTopic
  seeAll: string
  action?: GuidePromo['action']
  /** The price page to compare on (guide-promo.tsx pricesFor), by language: the pages exist in English and Vietnamese only. */
  prices?: { name?: string; en: string; vi: string }
  /** The rentals pages by district and bedrooms the guide's reader goes on to (guide-promo.tsx sizeLinks). */
  sizes?: { href: string; bedrooms: 1 | 2; place: { en: string; vi: string } }[]
  /** The second row, after the guide's first section (guide-promo.tsx GuideMoreShelf): its own short heading, so the page never says one twice. */
  more?: boolean
  className?: string
}) {
  const { tr, lang } = useLanguage()
  const router = useRouter()
  // ⛔ IN THE READER'S LANGUAGE: a Vietnamese guide's arrow opened the English-pinned `/` (2026-12-14) — the `/vi` twin, as every /c link.
  // ⛔ AND THE VEHICLE-HIRE PAGES ARE PAIRS, NOT TWINS (lang-pinned.ts FIXED_LANG): localizedHref has no /vi copy of them to offer, so the arrow of the
  // Vietnamese VinFast guide, the site's most visited from Google, opened the English /motorbike-rental-ho-chi-minh-city (2026-12-20).
  const pair = lang === 'vi' && pinnedVariant(seeAllPlain) === 'en' ? pinnedPair(seeAllPlain) : null
  const seeAll = pair ?? localizedHref(seeAllPlain, lang)
  // ⚠️ THE TEMPLATE IS FILLED AFTER TRANSLATION, and a translation that lost its `{name}` falls back to the English template
  // (the machine layer does not protect `{…}` tokens — same-seller-shelf.tsx). A replacer function: a `$&` in a name prints as typed.
  const template = tr('Check out {name} on eno.vn', 'Xem {name} trên eno.vn')
  const title = more ? tr('More from eno.vn', 'Xem thêm từ eno.vn') : shop
    ? (template.includes('{name}') ? template : 'Check out {name} on eno.vn').replace('{name}', () => shop)
    : topic ? topicTitle(topic, tr) : null
  if (!title) return null
  const act = action ? actionLink(action, tr) : null
  const button = act ? (
    <Button asChild variant="outline" size="sm" className="mt-4">
      <Link href={act.href} prefetch={false}>{act.label}</Link>
    </Button>
  ) : null

  // A shop with nothing live, or a thin topic with an action: the name and the way in, without an empty row.
  if (cards.length === 0) {
    return (
      <section aria-label={title} className={className}>
        <p className="text-base font-semibold text-foreground">
          <Link href={seeAll} prefetch={false} className="hover:underline">{title}</Link>
        </p>
        {button}
      </section>
    )
  }
  return (
    <div className={className} data-guide-promo={more ? 'more' : shop ? 'shop' : topic}>
      <Shelf title={title} seeAllHref={seeAll} look="lane" sectionClassName="" headCards={LANE_HEAD}>
        {cards.map((l) => (
          <div key={l.id} data-sid={l.sellerId} className={LANE_CARD_W}>
            <ListingCard listing={l} lane sizes={LANE_CARD_SIZES} clockInHtml={false} onOpen={(x) => router.push(`/listings/${x.id}`)} />
          </div>
        ))}
      </Shelf>
      {prices && (lang === 'en' || lang === 'vi') && (
        <p className="mt-3 text-sm">
          <Link href={prices[lang]} prefetch={false} className="inline-flex min-h-11 items-center font-semibold text-accent-foreground hover:underline">
            {prices.name ? tr('{name} prices', 'Giá {name}').replace('{name}', () => prices.name!) : tr('Prices by model', 'Giá theo mẫu')}
          </Link>
        </p>
      )}
      {sizes.length > 0 && (
        <p className="mt-3 flex flex-wrap gap-x-5 text-sm">
          {sizes.map((s) => (
            <Link key={s.href} href={localizedHref(s.href, lang)} prefetch={false} className="inline-flex min-h-11 items-center font-semibold text-accent-foreground hover:underline">
              {s.bedrooms === 1
                ? <Bilingual en="1-bedroom apartments in {place}" vi="Căn hộ 1 phòng ngủ tại {place}" values={{ place: s.place.en }} valuesVi={{ place: s.place.vi }} />
                : <Bilingual en="2-bedroom apartments in {place}" vi="Căn hộ 2 phòng ngủ tại {place}" values={{ place: s.place.en }} valuesVi={{ place: s.place.vi }} />}
            </Link>
          ))}
        </p>
      )}
      {button}
    </div>
  )
}
