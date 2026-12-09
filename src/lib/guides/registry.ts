import { isReleased, releaseDate } from '@/lib/teach-guides/registry'
import { GUIDE_CONTENT } from './content.generated'

/**
 * THE GENERAL GUIDE LIBRARY: guides for renters, shops, landlords and employers, as data, through the same schema, renderer and review gate as the Teach in Vietnam library
 * (src/lib/teach-guides). English lives at /guides/<slug> and Vietnamese at /huong-dan/<slug>: an article is written in one language, so its address says which, and the proxy can pin the
 * language from the path alone without carrying this list into every request (src/lib/lang-pinned.ts).
 *
 * ⛔ NO VISA, ITINERARY OR PAYPAL VOCABULARY, AND NO PERMISSION-TO-STAY VOCABULARY (src/test/edition-words.ts, enforced by guides.test.ts): these are on the licensed marketplace.
 *
 * ⛔ NO REVIEW, NO RELEASE. `reviewed` is the day a person on the eno.vn team approved this guide, and `reviewedDigest` is what they approved (content.ts fails the build if the text has
 * changed since). Drafts are written with AI by eno Reach; a person approves them there, and Google's guidance on AI content asks for exactly that before publishing.
 *
 * Released by date: `published` can be in the future, so one deploy can carry several guides and release them a few at a time. A new domain publishing in bulk reads as scaled production.
 *
 * scripts/carry-guides.mjs brings approved guides over from Reach and owns the generated block below: run it right before a deploy that should take them. It dates each one the day it is carried,
 * never ahead, because a date ahead would let a guide go live long after a person took it back.
 */
export type GuideEntry = {
  slug: string
  lang: 'en' | 'vi'
  /** YYYY-MM-DD: the day it may go live. */
  published: string
  updated?: string
  released?: string
  reviewed?: string
  reviewedDigest?: string
  /** The same article's slug in the other language, when there is one. */
  pair?: string
}

export const GUIDES: readonly GuideEntry[] = [
  // <generated-guides>
  { slug: 'international-driving-permit-vietnam', lang: 'en', published: '2026-11-05', updated: '2026-12-08', released: '2026-11-05', reviewed: '2026-12-08', reviewedDigest: '851d9cde5d5de35e', pair: 'bang-lai-xe-quoc-te-lai-xe-o-viet-nam' },
  { slug: 'thue-xe-dien-vinfast-tphcm', lang: 'vi', published: '2026-11-05', updated: '2026-12-03', released: '2026-11-05', reviewed: '2026-12-03', reviewedDigest: '62396f675352ea01', pair: 'vinfast-electric-scooter-and-car-rental-ho-chi-minh-city' },
  { slug: 'thue-xe-may-sai-gon-kinh-nghiem', lang: 'vi', published: '2026-11-06', updated: '2026-12-04', released: '2026-11-06', reviewed: '2026-12-04', reviewedDigest: 'c102ad1a3b54e6aa', pair: 'renting-a-motorbike-in-ho-chi-minh-city' },
  { slug: 'renting-a-motorbike-in-vietnam', lang: 'en', published: '2026-11-09', updated: '2026-12-07', released: '2026-11-09', reviewed: '2026-12-07', reviewedDigest: 'ad8559455f641914', pair: 'kinh-nghiem-thue-xe-may-viet-nam' },
  { slug: 'hire-a-foreign-english-teacher-in-vietnam', lang: 'en', published: '2026-11-11', updated: '2026-12-03', released: '2026-11-11', reviewed: '2026-12-03', reviewedDigest: 'ff56b8517e6a141f', pair: 'tuyen-giao-vien-nuoc-ngoai-day-tieng-anh' },
  { slug: 'renting-to-foreigners-ho-chi-minh-city', lang: 'en', published: '2026-11-11', updated: '2026-12-03', released: '2026-11-11', reviewed: '2026-12-03', reviewedDigest: '84ca1515811429cd', pair: 'cho-nguoi-nuoc-ngoai-thue-nha-tphcm' },
  { slug: 'tuyen-giao-vien-nuoc-ngoai-day-tieng-anh', lang: 'vi', published: '2026-11-11', updated: '2026-12-03', released: '2026-11-11', reviewed: '2026-12-03', reviewedDigest: '0b7f32863b19c8c9', pair: 'hire-a-foreign-english-teacher-in-vietnam' },
  { slug: 'cho-nguoi-nuoc-ngoai-thue-nha-tphcm', lang: 'vi', published: '2026-11-12', updated: '2026-12-03', released: '2026-11-12', reviewed: '2026-12-03', reviewedDigest: '549cb144ce57f945', pair: 'renting-to-foreigners-ho-chi-minh-city' },
  { slug: 'kinh-nghiem-thue-xe-may-viet-nam', lang: 'vi', published: '2026-11-12', updated: '2026-12-04', released: '2026-11-12', reviewed: '2026-12-04', reviewedDigest: '492beff175d46a85', pair: 'renting-a-motorbike-in-vietnam' },
  { slug: 'vinfast-electric-scooter-and-car-rental-ho-chi-minh-city', lang: 'en', published: '2026-11-12', updated: '2026-12-03', released: '2026-11-12', reviewed: '2026-12-03', reviewedDigest: 'cd3a93aa5974da0d', pair: 'thue-xe-dien-vinfast-tphcm' },
  { slug: 'bang-lai-xe-quoc-te-lai-xe-o-viet-nam', lang: 'vi', published: '2026-11-13', updated: '2026-12-03', released: '2026-11-13', reviewed: '2026-12-03', reviewedDigest: 'cfccb73420ba7275', pair: 'international-driving-permit-vietnam' },
  { slug: 'thue-xe-o-to-tu-lai-hay-co-tai-xe-tphcm', lang: 'vi', published: '2026-11-17', updated: '2026-11-18', released: '2026-11-17', reviewed: '2026-11-18', reviewedDigest: '68e1a40dcb3ad2f1', pair: 'car-rental-with-driver-ho-chi-minh-city' },
  { slug: 'car-rental-with-driver-ho-chi-minh-city', lang: 'en', published: '2026-11-17', updated: '2026-11-29', released: '2026-11-17', reviewed: '2026-11-29', reviewedDigest: '972a0765dea505cb', pair: 'thue-xe-o-to-tu-lai-hay-co-tai-xe-tphcm' },
  { slug: 'renting-a-motorbike-in-ho-chi-minh-city', lang: 'en', published: '2026-11-18', updated: '2026-12-08', released: '2026-11-18', reviewed: '2026-12-08', reviewedDigest: '16019d7336517b27', pair: 'thue-xe-may-sai-gon-kinh-nghiem' },
  { slug: 'hieu-truong-phai-biet-tieng-anh-thong-tu-94', lang: 'vi', published: '2026-11-18', updated: '2026-12-03', released: '2026-11-18', reviewed: '2026-12-03', reviewedDigest: 'f6accf755460944b', pair: 'vietnam-school-leaders-english-requirements' },
  { slug: 'saigonmoving', lang: 'en', published: '2026-11-18', updated: '2026-12-07', released: '2026-11-18', reviewed: '2026-12-07', reviewedDigest: '8e9999149bb81dd8', pair: 'dich-vu-chuyen-nha-tron-goi-tphcm' },
  { slug: 'tuyen-giao-vien-nuoc-ngoai', lang: 'vi', published: '2026-11-18', updated: '2026-12-06', released: '2026-11-18', reviewed: '2026-12-06', reviewedDigest: 'c0c86aa9ac6ddca7', pair: 'hiring-foreign-teachers-work-permit-costs-vietnam' },
  { slug: 'vietnam-school-leaders-english-requirements', lang: 'en', published: '2026-11-18', updated: '2026-12-03', released: '2026-11-18', reviewed: '2026-12-03', reviewedDigest: '879ad5fb7620b374', pair: 'hieu-truong-phai-biet-tieng-anh-thong-tu-94' },
  { slug: 'mua-iphone-o-viet-nam-co-re-hon-khong', lang: 'vi', published: '2026-11-19', updated: '2026-12-02', released: '2026-11-19', reviewed: '2026-12-02', reviewedDigest: '6450a0fcb12abffb', pair: 'is-it-cheaper-to-buy-iphone-in-vietnam' },
  { slug: 'is-it-cheaper-to-buy-iphone-in-vietnam', lang: 'en', published: '2026-11-19', updated: '2026-12-02', released: '2026-11-19', reviewed: '2026-12-02', reviewedDigest: '6785ce9052f76b81', pair: 'mua-iphone-o-viet-nam-co-re-hon-khong' },
  { slug: 'rent-your-apartment-to-foreigners-ho-chi-minh-city', lang: 'en', published: '2026-11-19', updated: '2026-12-03', released: '2026-11-19', reviewed: '2026-12-03', reviewedDigest: '37e0c262d222a994', pair: 'cho-thue-can-ho-nguoi-nuoc-ngoai-tphcm' },
  { slug: 'apartment-for-rent-in-tay-ho', lang: 'en', published: '2026-11-19', updated: '2026-12-04', released: '2026-11-19', reviewed: '2026-12-04', reviewedDigest: 'f6e579831cd16a49', pair: 'thue-can-ho-tay-ho' },
  { slug: 'thue-can-ho-tay-ho', lang: 'vi', published: '2026-11-19', updated: '2026-12-04', released: '2026-11-19', reviewed: '2026-12-04', reviewedDigest: '90ca5a7aa599e486', pair: 'apartment-for-rent-in-tay-ho' },
  { slug: 'cho-thue-can-ho-nguoi-nuoc-ngoai-tphcm', lang: 'vi', published: '2026-11-19', updated: '2026-12-03', released: '2026-11-19', reviewed: '2026-12-03', reviewedDigest: 'aa37bb087aae0692', pair: 'rent-your-apartment-to-foreigners-ho-chi-minh-city' },
  { slug: 'cheapest-phone-in-vietnam', lang: 'en', published: '2026-11-20', updated: '2026-12-03', released: '2026-11-20', reviewed: '2026-12-03', reviewedDigest: '733d1b53ac78130e', pair: 'dien-thoai-gia-re-nhat-viet-nam' },
  { slug: 'dien-thoai-gia-re-nhat-viet-nam', lang: 'vi', published: '2026-11-20', updated: '2026-12-03', released: '2026-11-20', reviewed: '2026-12-03', reviewedDigest: '5da3162668b78f19', pair: 'cheapest-phone-in-vietnam' },
  { slug: 'gia-thue-nha-tphcm-theo-quan', lang: 'vi', published: '2026-11-20', updated: '2026-12-03', released: '2026-11-20', reviewed: '2026-12-03', reviewedDigest: '23edf524a0ee8f1f', pair: 'rent-prices' },
  { slug: 'rent-prices', lang: 'en', published: '2026-11-20', updated: '2026-12-03', released: '2026-11-20', reviewed: '2026-12-03', reviewedDigest: 'aaa6014f872735e9', pair: 'gia-thue-nha-tphcm-theo-quan' },
  { slug: 'buy-iphone-in-vietnam', lang: 'en', published: '2026-11-22', reviewed: '2026-11-22', reviewedDigest: 'f6ec19a4ed19895f', pair: 'mua-iphone-chinh-hang-o-dau-uy-tin' },
  { slug: 'mua-dien-thoai-o-dau-uy-tin', lang: 'vi', published: '2026-11-22', reviewed: '2026-11-22', reviewedDigest: '35ca5ccfe75f3c58', pair: 'buy-phone-in-vietnam' },
  { slug: 'english-teaching-jobs-in-ho-chi-minh-city', lang: 'en', published: '2026-11-22', updated: '2026-12-03', released: '2026-11-22', reviewed: '2026-12-03', reviewedDigest: '76491014e6fbe544', pair: 'viec-lam-giao-vien-tieng-anh-tphcm' },
  { slug: 'viec-lam-giao-vien-tieng-anh-tphcm', lang: 'vi', published: '2026-11-22', updated: '2026-12-03', released: '2026-11-22', reviewed: '2026-12-03', reviewedDigest: '646f2a4f90cfa04f', pair: 'english-teaching-jobs-in-ho-chi-minh-city' },
  { slug: 'mua-dien-thoai-gia-re-o-dau', lang: 'vi', published: '2026-11-22', updated: '2026-12-03', released: '2026-11-22', reviewed: '2026-12-03', reviewedDigest: 'a09417b44e667704', pair: 'cheap-phones-in-vietnam' },
  { slug: 'buy-phone-in-vietnam', lang: 'en', published: '2026-11-22', reviewed: '2026-11-22', reviewedDigest: 'aa3ce07b0d9d4d4e', pair: 'mua-dien-thoai-o-dau-uy-tin' },
  { slug: 'cheap-phones-in-vietnam', lang: 'en', published: '2026-11-22', updated: '2026-12-03', released: '2026-11-22', reviewed: '2026-12-03', reviewedDigest: '95ba0f6965d4f903', pair: 'mua-dien-thoai-gia-re-o-dau' },
  { slug: 'giao-vien-ban-ngu-tieng-anh-tphcm', lang: 'vi', published: '2026-11-22', updated: '2026-12-06', released: '2026-11-22', reviewed: '2026-12-06', reviewedDigest: '28d46b0b00dcec7b', pair: 'native-english-tutor-ho-chi-minh-city' },
  { slug: 'luong-giao-vien-tieng-anh-tphcm', lang: 'vi', published: '2026-11-22', updated: '2026-12-06', released: '2026-11-22', reviewed: '2026-12-06', reviewedDigest: '8d7c9c26b195f5b4', pair: 'vietnamese-english-teacher-salary-ho-chi-minh-city' },
  { slug: 'international-schools-in-ho-chi-minh-city', lang: 'en', published: '2026-11-22', updated: '2026-12-07', released: '2026-11-22', reviewed: '2026-12-07', reviewedDigest: 'bd395e2440eca684', pair: 'truong-quoc-te-tphcm' },
  { slug: 'truong-quoc-te-tphcm', lang: 'vi', published: '2026-11-22', updated: '2026-11-29', released: '2026-11-22', reviewed: '2026-11-29', reviewedDigest: '01a766bd29cb84af', pair: 'international-schools-in-ho-chi-minh-city' },
  { slug: 'mua-iphone-chinh-hang-o-dau-uy-tin', lang: 'vi', published: '2026-11-22', reviewed: '2026-11-22', reviewedDigest: '8863fa9b3cb4c266', pair: 'buy-iphone-in-vietnam' },
  { slug: 'mua-sofa-cu-tphcm', lang: 'vi', published: '2026-11-22', updated: '2026-12-04', released: '2026-11-22', reviewed: '2026-12-04', reviewedDigest: '21dca20963ef7701', pair: 'used-sofa' },
  { slug: 'used-sofa', lang: 'en', published: '2026-11-22', updated: '2026-12-04', released: '2026-11-22', reviewed: '2026-12-04', reviewedDigest: '5307f8d9211f3713', pair: 'mua-sofa-cu-tphcm' },
  { slug: 'ho-chi-minh-city-districts', lang: 'en', published: '2026-11-23', updated: '2026-12-08', released: '2026-11-23', reviewed: '2026-12-08', reviewedDigest: '3c86af1ce64f4b8e', pair: 'cac-quan-tphcm-nen-thue-nha-o-dau' },
  { slug: 'cac-quan-tphcm-nen-thue-nha-o-dau', lang: 'vi', published: '2026-11-23', updated: '2026-12-04', released: '2026-11-23', reviewed: '2026-12-04', reviewedDigest: '1de1dd0f2ac2f0cc', pair: 'ho-chi-minh-city-districts' },
  { slug: '42-inch-tv-dimensions', lang: 'en', published: '2026-11-23', updated: '2026-12-04', released: '2026-11-23', reviewed: '2026-12-04', reviewedDigest: '921f83494dfb7104', pair: 'kich-thuoc-tivi-42-inch' },
  { slug: 'what-is-a-lease', lang: 'en', published: '2026-11-23', updated: '2026-12-04', released: '2026-11-23', reviewed: '2026-12-04', reviewedDigest: 'ecbbffcf093e7970', pair: 'hop-dong-thue-la-gi-ben-cho-thue-ben-thue' },
  { slug: 'hop-dong-thue-la-gi-ben-cho-thue-ben-thue', lang: 'vi', published: '2026-11-23', updated: '2026-12-04', released: '2026-11-23', reviewed: '2026-12-04', reviewedDigest: 'b032fd7649096e2f', pair: 'what-is-a-lease' },
  { slug: 'kich-thuoc-tivi-42-inch', lang: 'vi', published: '2026-11-23', updated: '2026-12-04', released: '2026-11-23', reviewed: '2026-12-04', reviewedDigest: '28bf4d5e1566f193', pair: '42-inch-tv-dimensions' },
  { slug: 'district-1-ho-chi-minh-city', lang: 'en', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: 'f0a67771143ec65f', pair: 'quan-1-tphcm-thue-can-ho' },
  { slug: 'thue-nha-quan-7-phu-my-hung', lang: 'vi', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: 'ede275aa98b0bcd5', pair: 'district-7-ho-chi-minh-city' },
  { slug: 'district-7-ho-chi-minh-city', lang: 'en', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: '423329b614e4806b', pair: 'thue-nha-quan-7-phu-my-hung' },
  { slug: 'quan-1-tphcm-thue-can-ho', lang: 'vi', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: '2c1942500d49c9f5', pair: 'district-1-ho-chi-minh-city' },
  { slug: 'danh-gia-noi-lam-viec-giao-vien-tphcm', lang: 'vi', published: '2026-11-24', reviewed: '2026-11-24', reviewedDigest: 'b727e408f72dd820', pair: 'best-schools-to-work-for-in-ho-chi-minh-city' },
  { slug: 'best-schools-to-work-for-in-ho-chi-minh-city', lang: 'en', published: '2026-11-24', reviewed: '2026-11-24', reviewedDigest: '6661dcc4cdad6154', pair: 'danh-gia-noi-lam-viec-giao-vien-tphcm' },
  { slug: 'nha-hat-vinpearl-ocean-city-ve-dat-nuoc-thien-hung-ca', lang: 'vi', published: '2026-11-24', reviewed: '2026-11-24', reviewedDigest: 'dacd4f67ccff901c', pair: 'vinpearl-theatre-ocean-city' },
  { slug: 'vinpearl-theatre-ocean-city', lang: 'en', published: '2026-11-24', updated: '2026-11-26', released: '2026-11-24', reviewed: '2026-11-26', reviewedDigest: 'adf3e9857db7c0b1', pair: 'nha-hat-vinpearl-ocean-city-ve-dat-nuoc-thien-hung-ca' },
  { slug: 'hp-vs-lenovo-used-laptop', lang: 'en', published: '2026-11-24', reviewed: '2026-11-24', reviewedDigest: '1089641c89165ddc', pair: 'nen-mua-laptop-cu-hp-hay-lenovo' },
  { slug: 'cho-thue-can-ho-tphcm', lang: 'vi', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: '9b1e235bb5b6f17b', pair: 'apartments-for-rent-ho-chi-minh-city-by-district' },
  { slug: 'apartments-for-rent-ho-chi-minh-city-by-district', lang: 'en', published: '2026-11-24', updated: '2026-12-04', released: '2026-11-24', reviewed: '2026-12-04', reviewedDigest: 'a0549a907e069599', pair: 'cho-thue-can-ho-tphcm' },
  { slug: '14-inch-vs-15-6-inch-laptop', lang: 'en', published: '2026-11-24', updated: '2026-12-06', released: '2026-11-24', reviewed: '2026-12-06', reviewedDigest: 'ee98cc02632b150b', pair: 'nen-mua-laptop-14-inch-hay-15-6-inch' },
  { slug: 'nen-mua-laptop-14-inch-hay-15-6-inch', lang: 'vi', published: '2026-11-24', updated: '2026-11-26', released: '2026-11-24', reviewed: '2026-11-26', reviewedDigest: '3522b0f7b1e97805', pair: '14-inch-vs-15-6-inch-laptop' },
  { slug: 'nen-mua-laptop-cu-hp-hay-lenovo', lang: 'vi', published: '2026-11-24', reviewed: '2026-11-24', reviewedDigest: '23db10ad2b5ed461', pair: 'hp-vs-lenovo-used-laptop' },
  { slug: 'mau-sac-samsung-s26-ultra', lang: 'vi', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: '5346500cb1fde0b2', pair: 'samsung-galaxy-s26-ultra-colors' },
  { slug: 'kich-thuoc-laptop-14-inch-bao-nhieu-cm', lang: 'vi', published: '2026-11-26', updated: '2026-12-04', released: '2026-11-26', reviewed: '2026-12-04', reviewedDigest: '132ab52eb5f9cf44', pair: 'how-big-is-a-14-inch-laptop' },
  { slug: 'freedos-laptop', lang: 'en', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: 'dc1d7275edc2a9b8', pair: 'laptop-free-dos-co-nen-mua' },
  { slug: 'nen-mua-dell-inspiron-hay-vostro', lang: 'vi', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: '3be0cd5f4f2b1346', pair: 'dell-inspiron-vs-vostro' },
  { slug: 'dell-inspiron-vs-vostro', lang: 'en', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: '482f01f4ed25bfe3', pair: 'nen-mua-dell-inspiron-hay-vostro' },
  { slug: '55-inch-4k-tv-price-vietnam', lang: 'en', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: 'fc0904dbd4ba8b08', pair: 'mua-tivi-4k-55-inch' },
  { slug: 'how-big-is-a-14-inch-laptop', lang: 'en', published: '2026-11-26', updated: '2026-12-04', released: '2026-11-26', reviewed: '2026-12-04', reviewedDigest: '715df5c3a3e94d26', pair: 'kich-thuoc-laptop-14-inch-bao-nhieu-cm' },
  { slug: 'hp-pavilion-3168ngw-la-gi-cau-hinh-gia', lang: 'vi', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: 'ee7eb82741c33e7b', pair: 'hp-pavilion-3168ngw-specs' },
  { slug: 'hp-pavilion-3168ngw-specs', lang: 'en', published: '2026-11-26', updated: '2026-12-06', released: '2026-11-26', reviewed: '2026-12-06', reviewedDigest: '589fad06ab8bbe9f', pair: 'hp-pavilion-3168ngw-la-gi-cau-hinh-gia' },
  { slug: 'laptop-free-dos-co-nen-mua', lang: 'vi', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: '8921f572c2a89180', pair: 'freedos-laptop' },
  { slug: 'mua-tivi-4k-55-inch', lang: 'vi', published: '2026-11-26', reviewed: '2026-11-26', reviewedDigest: '093d9b074854652e', pair: '55-inch-4k-tv-price-vietnam' },
  { slug: 'samsung-galaxy-s26-ultra-colors', lang: 'en', published: '2026-11-26', updated: '2026-12-06', released: '2026-11-26', reviewed: '2026-12-06', reviewedDigest: '38b674881bb567d9', pair: 'mau-sac-samsung-s26-ultra' },
  { slug: 'thue-chung-cu-tphcm', lang: 'vi', published: '2026-11-26', updated: '2026-12-04', released: '2026-11-26', reviewed: '2026-12-04', reviewedDigest: '85b887b25060f2c9', pair: 'how-to-find-an-apartment-in-ho-chi-minh-city' },
  { slug: 'how-to-find-an-apartment-in-ho-chi-minh-city', lang: 'en', published: '2026-11-26', updated: '2026-12-04', released: '2026-11-26', reviewed: '2026-12-04', reviewedDigest: '0d8bb67af83fa4d7', pair: 'thue-chung-cu-tphcm' },
  { slug: 'cpo-iphone-meaning', lang: 'en', published: '2026-11-27', updated: '2026-12-04', released: '2026-11-27', reviewed: '2026-12-04', reviewedDigest: 'd9bc917a4dff8891', pair: 'iphone-cpo-la-gi' },
  { slug: 'iphone-cpo-la-gi', lang: 'vi', published: '2026-11-27', updated: '2026-12-04', released: '2026-11-27', reviewed: '2026-12-04', reviewedDigest: '8364553b7fb7b022', pair: 'cpo-iphone-meaning' },
  { slug: 'cac-thanh-pho-lon-viet-nam-nen-song-o-dau', lang: 'vi', published: '2026-11-27', updated: '2026-12-04', released: '2026-11-27', reviewed: '2026-12-04', reviewedDigest: 'b6c3c97aa45b4718', pair: 'vietnam-cities-compared' },
  { slug: 'vietnam-cities-compared', lang: 'en', published: '2026-11-27', updated: '2026-12-04', released: '2026-11-27', reviewed: '2026-12-04', reviewedDigest: 'beb4899c8cc49ba4', pair: 'cac-thanh-pho-lon-viet-nam-nen-song-o-dau' },
  { slug: 'hp-pavilion-14-ce3xxx', lang: 'en', published: '2026-11-27', reviewed: '2026-11-27', reviewedDigest: '22914a9bfcab7cb2', pair: 'mua-laptop-hp-pavilion-14-ce3-cu-kiem-tra-cau-hinh-pin' },
  { slug: 'remote-tivi-sony', lang: 'vi', published: '2026-11-27', reviewed: '2026-11-27', reviewedDigest: '267bc5c6fc87ac48', pair: 'sony-tv-remote-replacement' },
  { slug: 'sony-tv-remote-replacement', lang: 'en', published: '2026-11-27', reviewed: '2026-11-27', reviewedDigest: 'c955a8e676153fbe', pair: 'remote-tivi-sony' },
  { slug: 'iphone-mau-cam-bi-chuyen-hong', lang: 'vi', published: '2026-11-27', reviewed: '2026-11-27', reviewedDigest: '23c04d65403a915d', pair: 'orange-iphone-turning-pink' },
  { slug: 'orange-iphone-turning-pink', lang: 'en', published: '2026-11-27', reviewed: '2026-11-27', reviewedDigest: '5a4f8fb26709e0ed', pair: 'iphone-mau-cam-bi-chuyen-hong' },
  { slug: 'mua-laptop-hp-pavilion-14-ce3-cu-kiem-tra-cau-hinh-pin', lang: 'vi', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: 'a686cf437f855d17', pair: 'hp-pavilion-14-ce3xxx' },
  { slug: 'samsung-galaxy-s8-imei-on-box', lang: 'en', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '29368a25d5657d59', pair: 'xem-imei-samsung-s8-tren-vo-hop' },
  { slug: 'son-doong-tours', lang: 'en', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '09d7431ab13619a8', pair: 'tour-hang-son-doong-gia-dieu-kien-dat-cho' },
  { slug: 'temple-of-literature-hanoi', lang: 'en', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '23410dd7c0b00fe5', pair: 'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua' },
  { slug: 'used-dell-24-inch-monitor', lang: 'en', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '92992c5f13fa8ddd', pair: 'man-hinh-dell-24-inch-cu' },
  { slug: 'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua', lang: 'vi', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '65f2f7d49e430357', pair: 'temple-of-literature-hanoi' },
  { slug: 'xem-imei-samsung-s8-tren-vo-hop', lang: 'vi', published: '2026-11-28', reviewed: '2026-11-28', reviewedDigest: '2f79ff53bf5ab804', pair: 'samsung-galaxy-s8-imei-on-box' },
  { slug: 'my-son-sanctuary', lang: 'en', published: '2026-11-28', updated: '2026-12-04', released: '2026-11-28', reviewed: '2026-12-04', reviewedDigest: '59671676976e1984', pair: 'thanh-dia-my-son-gia-ve-cach-di' },
  { slug: 'thanh-dia-my-son-gia-ve-cach-di', lang: 'vi', published: '2026-11-28', updated: '2026-12-04', released: '2026-11-28', reviewed: '2026-12-04', reviewedDigest: '536da01fcd560b0f', pair: 'my-son-sanctuary' },
  { slug: 'dich-vu-chuyen-nha-tron-goi-tphcm', lang: 'vi', published: '2026-11-29', updated: '2026-12-03', released: '2026-11-29', reviewed: '2026-12-03', reviewedDigest: 'c2b17388923774b5', pair: 'saigonmoving' },
  { slug: 'nvision-ns24x-monitor', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'e16f9887cf2b6833', pair: 'man-hinh-nvision-ns24x' },
  { slug: 'tcl-55-inch-tv-vietnam', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '1ee6022af4797e9f', pair: 'mua-tivi-tcl-55-inch' },
  { slug: '2008-toyota-camry-for-sale', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '86a0647cb4fce20c', pair: 'mua-xe-camry-2008-cu' },
  { slug: 'man-hinh-nvision-ns24x', lang: 'vi', published: '2026-11-29', updated: '2026-11-29', released: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '8bf12c53cd500f91', pair: 'nvision-ns24x-monitor' },
  { slug: 'man-hinh-dell-24-inch-cu', lang: 'vi', published: '2026-11-29', updated: '2026-11-29', released: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'd1dd68ec80308416', pair: 'used-dell-24-inch-monitor' },
  { slug: 'mua-laptop-hp-pavilion-15-cs1xxx-cu', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '5ef3cc24befc6f9e', pair: 'hp-pavilion-15-cs1xxx' },
  { slug: 'hp-pavilion-15-cs1xxx', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'ca2f791fd733e8d2', pair: 'mua-laptop-hp-pavilion-15-cs1xxx-cu' },
  { slug: 'dia-dao-cu-chi-gia-ve-cach-di', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '483a3d1ead7e40a1', pair: 'cu-chi-tunnels' },
  { slug: 'cu-chi-tunnels', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '86e52c82ceb735c8', pair: 'dia-dao-cu-chi-gia-ve-cach-di' },
  { slug: 'mua-tivi-tcl-55-inch', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '662ead2d64cfa8d8', pair: 'tcl-55-inch-tv-vietnam' },
  { slug: 'quan-ly-cho-thue-can-ho-khi-o-nuoc-ngoai', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '0b95d387e00e9a59', pair: 'manage-apartment-from-abroad-vietnam' },
  { slug: 'manage-apartment-from-abroad-vietnam', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'd66f3743c04d45d7', pair: 'quan-ly-cho-thue-can-ho-khi-o-nuoc-ngoai' },
  { slug: 'goplus-rentals-ho-chi-minh-city', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'b26cfbc39f8aa628', pair: 'goplus-thue-nha' },
  { slug: 'mua-xe-camry-2008-cu', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '2be3e5328f78d5ed', pair: '2008-toyota-camry-for-sale' },
  { slug: 'goplus-thue-nha', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '27f5d5f4c719488b', pair: 'goplus-rentals-ho-chi-minh-city' },
  { slug: 'are-iphones-cheap-in-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-11-29', released: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'bd24b0a41222c30a', pair: 'gia-iphone-o-viet-nam-co-re-khong' },
  { slug: 'gia-iphone-o-viet-nam-co-re-khong', lang: 'vi', published: '2026-11-29', updated: '2026-11-29', released: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'b919c855c50e0134', pair: 'are-iphones-cheap-in-vietnam' },
  { slug: 'mua-ban-hyundai-avante-2005-cu', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '5117c11c2564585f', pair: '2005-hyundai-avante-for-sale' },
  { slug: '2005-hyundai-avante-for-sale', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '2b7c55744abf31f9', pair: 'mua-ban-hyundai-avante-2005-cu' },
  { slug: 'tour-hang-son-doong-gia-dieu-kien-dat-cho', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '5d268d2144a51426', pair: 'son-doong-tours' },
  { slug: 'app-giup-viec-don-dep-sua-chua-tai-nha', lang: 'vi', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '5fd22117eb85c966', pair: 'home-services-apps-vietnam' },
  { slug: 'home-services-apps-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '5f7dd1eca87f3453', pair: 'app-giup-viec-don-dep-sua-chua-tai-nha' },
  { slug: 'mua-dien-thoai-laptop-cu-o-dau-uy-tin', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '0997c81478eca5e7', pair: 'where-to-buy-used-electronics-vietnam' },
  { slug: 'where-to-buy-used-electronics-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '1b89b2102cb0d26a', pair: 'mua-dien-thoai-laptop-cu-o-dau-uy-tin' },
  { slug: 'kiem-tra-nguoi-ban-uy-tin-truoc-khi-chuyen-tien', lang: 'vi', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '29d9b5b07bd0b3a7', pair: 'check-seller-before-paying-vietnam' },
  { slug: 'check-seller-before-paying-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '1b740f399a0f5cf4', pair: 'kiem-tra-nguoi-ban-uy-tin-truoc-khi-chuyen-tien' },
  { slug: 'ban-do-cu-o-dau-web-app-thanh-ly', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '5372da008d29267a', pair: 'where-to-sell-used-items-vietnam' },
  { slug: 'where-to-sell-used-items-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: 'f6407c83a65013b9', pair: 'ban-do-cu-o-dau-web-app-thanh-ly' },
  { slug: 'trang-rao-vat-cho-nguoi-nuoc-ngoai-o-viet-nam', lang: 'vi', published: '2026-11-29', updated: '2026-12-01', released: '2026-11-29', reviewed: '2026-12-01', reviewedDigest: 'f61cb9dd3065e809', pair: 'best-classifieds-sites-vietnam-foreigners' },
  { slug: 'best-classifieds-sites-vietnam-foreigners', lang: 'en', published: '2026-11-29', updated: '2026-12-07', released: '2026-11-29', reviewed: '2026-12-07', reviewedDigest: 'a98f726fdb622ffd', pair: 'trang-rao-vat-cho-nguoi-nuoc-ngoai-o-viet-nam' },
  { slug: 'trang-web-thue-can-ho-tphcm-uy-tin', lang: 'vi', published: '2026-11-29', updated: '2026-11-30', released: '2026-11-29', reviewed: '2026-11-30', reviewedDigest: '3cd46c8897b5d3e4', pair: 'best-apartment-rental-websites-ho-chi-minh-city' },
  { slug: 'best-apartment-rental-websites-ho-chi-minh-city', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '9df7351c253eaac3', pair: 'trang-web-thue-can-ho-tphcm-uy-tin' },
  { slug: 'mua-ford-everest-ambiente-cu', lang: 'vi', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '58e2780e8b4abd65', pair: 'ford-everest-ambiente-for-sale' },
  { slug: 'honda-wave-s-for-sale', lang: 'en', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '82aef7802d2d12d0', pair: 'mua-honda-wave-s-cu' },
  { slug: 'mua-honda-wave-s-cu', lang: 'vi', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: 'ac3e8208df86d37e', pair: 'honda-wave-s-for-sale' },
  { slug: 'ford-everest-ambiente-for-sale', lang: 'en', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '41a21903b7986e37', pair: 'mua-ford-everest-ambiente-cu' },
  { slug: 'dang-ho-so-giao-vien-tieng-anh-o-dau', lang: 'vi', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '084e63f9c0a281d6', pair: 'english-teacher-profile-sites-vietnam' },
  { slug: 'mua-do-noi-that-cu-ha-noi', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '4158a0e98e198f18', pair: 'used-furniture-hanoi' },
  { slug: 'english-teacher-profile-sites-vietnam', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '7392485a9b6fa13f', pair: 'dang-ho-so-giao-vien-tieng-anh-o-dau' },
  { slug: 'used-furniture-hanoi', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '5faa520cf097f00f', pair: 'mua-do-noi-that-cu-ha-noi' },
  { slug: 'thue-xe-may-o-to-tu-lai-ha-noi', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '28eb6009776650fc', pair: 'rent-car-motorbike-hanoi' },
  { slug: 'rent-car-motorbike-hanoi', lang: 'en', published: '2026-11-29', updated: '2026-12-06', released: '2026-11-29', reviewed: '2026-12-06', reviewedDigest: '18e6ff198de3df0f', pair: 'thue-xe-may-o-to-tu-lai-ha-noi' },
  { slug: 'review-trung-tam-tieng-anh-tphcm', lang: 'vi', published: '2026-11-29', updated: '2026-11-30', released: '2026-11-29', reviewed: '2026-11-30', reviewedDigest: '229782b7362a3831', pair: 'choosing-an-english-centre-in-ho-chi-minh-city' },
  { slug: 'mua-lexus-rx350-2019-cu', lang: 'vi', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: '0261fd91b13dc971', pair: '2019-lexus-rx-350-for-sale' },
  { slug: 'vietnam-listings-in-your-language', lang: 'en', published: '2026-11-29', updated: '2026-12-02', released: '2026-11-29', reviewed: '2026-12-02', reviewedDigest: 'ffa0eb89f659e305', pair: 'trang-web-thue-nha-cho-nguoi-nuoc-ngoai' },
  { slug: '2019-lexus-rx-350-for-sale', lang: 'en', published: '2026-11-29', reviewed: '2026-11-29', reviewedDigest: 'fe3069eae6c9c03d', pair: 'mua-lexus-rx350-2019-cu' },
  { slug: 'trang-web-thue-nha-cho-nguoi-nuoc-ngoai', lang: 'vi', published: '2026-11-29', updated: '2026-12-02', released: '2026-11-29', reviewed: '2026-12-02', reviewedDigest: '7ea5f3ea3fa7876d', pair: 'vietnam-listings-in-your-language' },
  { slug: 'mitsubishi-pajero-v6-3-0-for-sale', lang: 'en', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '4cf11279db879fc6', pair: 'mua-ban-pajero-v6-3-0-cu' },
  { slug: 'mua-ban-pajero-v6-3-0-cu', lang: 'vi', published: '2026-11-29', updated: '2026-12-04', released: '2026-11-29', reviewed: '2026-12-04', reviewedDigest: '4c75c8ced399a1b3', pair: 'mitsubishi-pajero-v6-3-0-for-sale' },
  { slug: 'english-teaching-jobs-in-vietnam', lang: 'en', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '2924fe538a017dbd', pair: 'tim-viec-day-tieng-anh-o-viet-nam' },
  { slug: 'tim-viec-day-tieng-anh-o-viet-nam', lang: 'vi', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '79c6ac993a3fa679', pair: 'english-teaching-jobs-in-vietnam' },
  { slug: 'mua-may-xay-thit', lang: 'vi', published: '2026-11-30', updated: '2026-11-30', released: '2026-11-30', reviewed: '2026-11-30', reviewedDigest: '167db4f7f3f0a26e', pair: 'meat-grinder-for-sale-vietnam' },
  { slug: 'germ-clothing', lang: 'en', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '8bcba93dd67b4a05', pair: 'mua-quan-ao-germe-o-dau' },
  { slug: 'vietnam-dialing-codes', lang: 'en', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '4c7df3e373834a0e', pair: 'ma-vung-dien-thoai-ma-quoc-gia-viet-nam-84' },
  { slug: 'ma-vung-dien-thoai-ma-quoc-gia-viet-nam-84', lang: 'vi', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '7c38696769c56a9c', pair: 'vietnam-dialing-codes' },
  { slug: 'meat-grinder-for-sale-vietnam', lang: 'en', published: '2026-11-30', updated: '2026-11-30', released: '2026-11-30', reviewed: '2026-11-30', reviewedDigest: 'da161c28e7548caa', pair: 'mua-may-xay-thit' },
  { slug: 'mua-quan-ao-germe-o-dau', lang: 'vi', published: '2026-11-30', updated: '2026-12-04', released: '2026-11-30', reviewed: '2026-12-04', reviewedDigest: '0a9c1bc9a8a9b625', pair: 'germ-clothing' },
  { slug: 'trang-rao-vat-viet-nam', lang: 'vi', published: '2026-11-30', reviewed: '2026-11-30', reviewedDigest: '704cf35770b11bc5', pair: 'classifieds-sites-vietnam' },
  { slug: 'classifieds-sites-vietnam', lang: 'en', published: '2026-11-30', reviewed: '2026-11-30', reviewedDigest: '53c3711297caa4e3', pair: 'trang-rao-vat-viet-nam' },
  { slug: 'mua-do-noi-that-cu-o-dau', lang: 'vi', published: '2026-12-01', updated: '2026-12-04', released: '2026-12-01', reviewed: '2026-12-04', reviewedDigest: '506efc376926e02d', pair: 'used-furniture-vietnam' },
  { slug: 'renting-an-apartment-in-hanoi', lang: 'en', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: 'bfadf7c6e9311b19', pair: 'thue-can-ho-o-ha-noi' },
  { slug: 'thue-can-ho-o-ha-noi', lang: 'vi', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '7beddabde150557a', pair: 'renting-an-apartment-in-hanoi' },
  { slug: 'house-or-villa-for-rent-in-vietnam', lang: 'en', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '865373965d74b730', pair: 'thue-nha-nguyen-can-biet-thu-o-viet-nam' },
  { slug: 'used-furniture-vietnam', lang: 'en', published: '2026-12-01', updated: '2026-12-04', released: '2026-12-01', reviewed: '2026-12-04', reviewedDigest: '0747a5b12fb269bd', pair: 'mua-do-noi-that-cu-o-dau' },
  { slug: 'housing-in-vietnam-for-expats', lang: 'en', published: '2026-12-01', updated: '2026-12-04', released: '2026-12-01', reviewed: '2026-12-04', reviewedDigest: '7b9beed916895989', pair: 'nha-o-cho-nguoi-nuoc-ngoai-tai-viet-nam' },
  { slug: 'nha-o-cho-nguoi-nuoc-ngoai-tai-viet-nam', lang: 'vi', published: '2026-12-01', updated: '2026-12-04', released: '2026-12-01', reviewed: '2026-12-04', reviewedDigest: 'f7ca24eee5e88aa6', pair: 'housing-in-vietnam-for-expats' },
  { slug: 'can-ho-gia-re-o-viet-nam', lang: 'vi', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '2c5299d2ef09f969', pair: 'cheap-apartments-in-vietnam' },
  { slug: 'cheap-apartments-in-vietnam', lang: 'en', published: '2026-12-01', updated: '2026-12-04', released: '2026-12-01', reviewed: '2026-12-04', reviewedDigest: '3b7d78ad6cefb3d2', pair: 'can-ho-gia-re-o-viet-nam' },
  { slug: 'thay-the-facebook-marketplace-o-viet-nam', lang: 'vi', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '846234731e07aaf3', pair: 'facebook-marketplace-alternatives-vietnam' },
  { slug: 'thue-nha-nguyen-can-biet-thu-o-viet-nam', lang: 'vi', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '7694b561420c0c38', pair: 'house-or-villa-for-rent-in-vietnam' },
  { slug: 'facebook-marketplace-alternatives-vietnam', lang: 'en', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '19f569fcf9cb0c2f', pair: 'thay-the-facebook-marketplace-o-viet-nam' },
  { slug: 'dang-tin-rao-vat-mien-phi', lang: 'vi', published: '2026-12-01', reviewed: '2026-12-01', reviewedDigest: '7acd4a632df75b87', pair: 'free-classifieds-vietnam' },
  { slug: 'olx-carousell-vietnam', lang: 'en', published: '2026-12-02', updated: '2026-12-08', released: '2026-12-02', reviewed: '2026-12-08', reviewedDigest: 'c8ced431613a8f12', pair: 'olx-carousell-o-viet-nam' },
  { slug: 'olx-carousell-o-viet-nam', lang: 'vi', published: '2026-12-02', updated: '2026-12-09', released: '2026-12-02', reviewed: '2026-12-09', reviewedDigest: '86bb4f46193a6e89', pair: 'olx-carousell-vietnam' },
  { slug: 'can-ho-dich-vu-hay-can-ho-thuong-tphcm', lang: 'vi', published: '2026-12-02', updated: '2026-12-04', released: '2026-12-02', reviewed: '2026-12-04', reviewedDigest: 'da85582449e4f087', pair: 'serviced-apartment-vs-apartment-ho-chi-minh-city' },
  { slug: 'serviced-apartment-vs-apartment-ho-chi-minh-city', lang: 'en', published: '2026-12-02', updated: '2026-12-04', released: '2026-12-02', reviewed: '2026-12-04', reviewedDigest: '55ab569e755ae5aa', pair: 'can-ho-dich-vu-hay-can-ho-thuong-tphcm' },
  { slug: 'cua-hang-ban-iphone-gan-day', lang: 'vi', published: '2026-12-02', updated: '2026-12-04', released: '2026-12-02', reviewed: '2026-12-04', reviewedDigest: 'e37dda73a734c0d8', pair: 'iphones-for-sale-near-me' },
  { slug: 'iphones-for-sale-near-me', lang: 'en', published: '2026-12-02', updated: '2026-12-04', released: '2026-12-02', reviewed: '2026-12-04', reviewedDigest: '4d5be242e809a88d', pair: 'cua-hang-ban-iphone-gan-day' },
  { slug: 'free-classifieds-vietnam', lang: 'en', published: '2026-12-02', reviewed: '2026-12-02', reviewedDigest: '164220113c2fdc02', pair: 'dang-tin-rao-vat-mien-phi' },
  { slug: 'thay-man-hinh-macbook-quan-thu-duc', lang: 'vi', published: '2026-12-02', updated: '2026-12-06', released: '2026-12-02', reviewed: '2026-12-06', reviewedDigest: '1ce075c1034c21c9', pair: 'macbook-screen-replacement-thu-duc' },
  { slug: 'macbook-screen-replacement-thu-duc', lang: 'en', published: '2026-12-03', updated: '2026-12-06', released: '2026-12-03', reviewed: '2026-12-06', reviewedDigest: '24ce332c49ac1215', pair: 'thay-man-hinh-macbook-quan-thu-duc' },
  { slug: 'hiring-foreign-teachers-work-permit-costs-vietnam', lang: 'en', published: '2026-12-03', updated: '2026-12-06', released: '2026-12-03', reviewed: '2026-12-06', reviewedDigest: '95003d6325e4d4c2', pair: 'tuyen-giao-vien-nuoc-ngoai' },
  { slug: 'vietnamese-english-teacher-salary-ho-chi-minh-city', lang: 'en', published: '2026-12-03', updated: '2026-12-06', released: '2026-12-03', reviewed: '2026-12-06', reviewedDigest: '7c56895a66962cab', pair: 'luong-giao-vien-tieng-anh-tphcm' },
  { slug: 'native-english-tutor-ho-chi-minh-city', lang: 'en', published: '2026-12-03', updated: '2026-12-06', released: '2026-12-03', reviewed: '2026-12-06', reviewedDigest: '9ad1f9c3f283a0e8', pair: 'giao-vien-ban-ngu-tieng-anh-tphcm' },
  { slug: 'apartment-for-rent-district-12-ho-chi-minh-city', lang: 'en', published: '2026-12-05', reviewed: '2026-12-04', reviewedDigest: '4d072b20a6e51209', pair: 'thue-can-ho-quan-12' },
  { slug: 'thue-can-ho-quan-12', lang: 'vi', published: '2026-12-05', reviewed: '2026-12-04', reviewedDigest: '6cdd29d272164826', pair: 'apartment-for-rent-district-12-ho-chi-minh-city' },
  { slug: 'apartment-for-rent-district-8-ho-chi-minh-city', lang: 'en', published: '2026-12-06', reviewed: '2026-12-04', reviewedDigest: '5e1b19ce0c32b240', pair: 'thue-can-ho-quan-8' },
  { slug: 'moving-house-in-ho-chi-minh-city-what-expats-need-to-know', lang: 'en', published: '2026-12-06', updated: '2026-12-06', released: '2026-12-06', reviewed: '2026-12-06', reviewedDigest: '80980bbc15a01479', pair: 'chuyen-nha-tphcm-chung-cu-gia-cuoc-xe-tai' },
  { slug: 'choosing-an-english-centre-in-ho-chi-minh-city', lang: 'en', published: '2026-12-06', reviewed: '2026-12-06', reviewedDigest: 'bdf6cab037433eec', pair: 'review-trung-tam-tieng-anh-tphcm' },
  { slug: 'thue-can-ho-quan-8', lang: 'vi', published: '2026-12-06', reviewed: '2026-12-06', reviewedDigest: 'fafdc6c888f34fd3', pair: 'apartment-for-rent-district-8-ho-chi-minh-city' },
  { slug: 'chuyen-nha-tphcm-chung-cu-gia-cuoc-xe-tai', lang: 'vi', published: '2026-12-06', updated: '2026-12-06', released: '2026-12-06', reviewed: '2026-12-06', reviewedDigest: '94b971d1137814f6', pair: 'moving-house-in-ho-chi-minh-city-what-expats-need-to-know' },
  { slug: 'the-extra-mile-motorbike-rental', lang: 'en', published: '2026-12-06', updated: '2026-12-07', released: '2026-12-06', reviewed: '2026-12-07', reviewedDigest: '858bd77bd25fb881', pair: 'thue-xe-may-sai-gon-the-extra-mile-gia-tien-coc' },
  { slug: 'thue-xe-may-sai-gon-the-extra-mile-gia-tien-coc', lang: 'vi', published: '2026-12-07', updated: '2026-12-07', released: '2026-12-07', reviewed: '2026-12-07', reviewedDigest: 'c7d885c82c3f6a95', pair: 'the-extra-mile-motorbike-rental' },
  { slug: 'how-to-move-house-in-ho-chi-minh-city-with-a-moving-company', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'd442ea4cc93125cf', pair: 'chuyen-nha-tphcm-bang-cong-ty-chuyen-nha' },
  { slug: 'o-to-luot-sai-gon-used-cars-ho-chi-minh-city', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'cabeb11e5246ad3e', pair: 'mua-xe-luot-tphcm-gia-sang-ten' },
  { slug: 'chuyen-nha-tphcm-bang-cong-ty-chuyen-nha', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '9deb277b48824d3d', pair: 'how-to-move-house-in-ho-chi-minh-city-with-a-moving-company' },
  { slug: 'moving-service-thing-to-check-before-hiring', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'df5f25f8de1f97d6', pair: 'chuyen-nha-tphcm-5-dieu-kiem-tra-truoc-khi-thue' },
  { slug: 'mua-xe-luot-tphcm-gia-sang-ten', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'd04d73558325cf20', pair: 'o-to-luot-sai-gon-used-cars-ho-chi-minh-city' },
  { slug: 'chuyen-nha-tphcm-5-dieu-kiem-tra-truoc-khi-thue', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '73f06eee87d2a5ba', pair: 'moving-service-thing-to-check-before-hiring' },
  { slug: 'moving-company-or-a-truck-you-load-yourself-in-ho-chi-minh-city-which-is-better', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'b79fd0694871171b', pair: 'thue-xe-tai-tu-boc-hay-cong-ty-chuyen-nha-tphcm' },
  { slug: 'moving-house-checklist-for-ho-chi-minh-city', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'd727a88e9ccc3d8c', pair: 'chuyen-nha-tphcm-checklist-chi-phi-xe-tai' },
  { slug: 'moving-house-in-ho-chi-minh-city-mistakes-to-avoid', lang: 'en', published: '2026-12-08', updated: '2026-12-08', released: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: 'ed4cdbe1ec90e62c', pair: 'chuyen-nha-tphcm-nhung-loi-can-tranh' },
  { slug: 'moving-house-in-district-2-district-7-and-binh-thanh', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '558d91966bbfff85', pair: 'chuyen-nha-district-2-district-7-binh-thanh' },
  { slug: 'second-hand-markets-in-district-1-and-binh-thanh', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '7ced6d9a9294db81', pair: 'cho-do-cu-quan-1-binh-thanh-sai-gon' },
  { slug: 'moving-truck-sizes-ho-chi-minh-city', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'a4433cf1bd3668ee', pair: 'thue-xe-tai-chuyen-nha-tphcm-kich-thuoc-gio-cam' },
  { slug: 'shipping-household-goods-out-of-vietnam', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '614ebd995e89d5c5', pair: 'chuyen-do-ra-khoi-viet-nam-container-m3-duong-bien' },
  { slug: 'vietnam-public-holidays-2027', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '46822e187a9df121', pair: 'ngay-nghi-le-viet-nam-2027-tet' },
  { slug: 'selling-an-old-wardrobe-when-moving-house-ho-chi-minh-city', lang: 'en', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '5d5a24fa7276c773', pair: 'don-nha-thanh-ly-tu-quan-ao' },
  { slug: 'chuyen-nha-tphcm-checklist-chi-phi-xe-tai', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: '5acf4a3bfd08bc7b', pair: 'moving-house-checklist-for-ho-chi-minh-city' },
  { slug: 'chuyen-nha-tphcm-nhung-loi-can-tranh', lang: 'vi', published: '2026-12-08', updated: '2026-12-08', released: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: '1d4d9b118b94625b', pair: 'moving-house-in-ho-chi-minh-city-mistakes-to-avoid' },
  { slug: 'chuyen-nha-district-2-district-7-binh-thanh', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-07', reviewedDigest: 'e8ddeced68d244b4', pair: 'moving-house-in-district-2-district-7-and-binh-thanh' },
  { slug: 'cho-do-cu-quan-1-binh-thanh-sai-gon', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: 'df785a62bd7964e8', pair: 'second-hand-markets-in-district-1-and-binh-thanh' },
  { slug: 'chuyen-do-ra-khoi-viet-nam-container-m3-duong-bien', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: 'ee7553e1f93b964e', pair: 'shipping-household-goods-out-of-vietnam' },
  { slug: 'ngay-nghi-le-viet-nam-2027-tet', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: '247fd4a8a31cea30', pair: 'vietnam-public-holidays-2027' },
  { slug: 'don-nha-thanh-ly-tu-quan-ao', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: '4c3d3e48e8978c2c', pair: 'selling-an-old-wardrobe-when-moving-house-ho-chi-minh-city' },
  { slug: 'thue-xe-tai-tu-boc-hay-cong-ty-chuyen-nha-tphcm', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: '91f3b7e235d29346', pair: 'moving-company-or-a-truck-you-load-yourself-in-ho-chi-minh-city-which-is-better' },
  { slug: 'thue-xe-tai-chuyen-nha-tphcm-kich-thuoc-gio-cam', lang: 'vi', published: '2026-12-08', reviewed: '2026-12-08', reviewedDigest: 'be1ac431fdbb1709', pair: 'moving-truck-sizes-ho-chi-minh-city' },
  { slug: 'tan-phu-apartment-rents-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: 'b21460a203ef013c', pair: 'gia-thue-can-ho-tan-phu-tphcm' },
  { slug: 'district-3-apartment-rents-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: '771abbaba34a0fb0', pair: 'gia-thue-can-ho-quan-3-tphcm' },
  { slug: 'best-classifieds-site-in-vietnam-for-expats', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: '0b0313261da677e1', pair: 'trang-rao-vat-cho-nguoi-nuoc-ngoai-viet-nam' },
  { slug: 'district-6-apartment-rents-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: 'dbfda34ea643c1c2', pair: 'gia-thue-can-ho-district-6-trung-vi' },
  { slug: 'district-4-apartment-rents-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: '7fb24b3107bd310f', pair: 'gia-thue-can-ho-quan-4-tphcm' },
  { slug: 'electricity-tiers-rented-home-vietnam', lang: 'en', published: '2026-12-09', reviewed: '2026-12-08', reviewedDigest: 'c93c89089d38a258', pair: 'gia-dien-sinh-hoat-moi-kwh-viet-nam-cho-nguoi-thue' },
  { slug: 'gia-thue-can-ho-quan-4-tphcm', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '7e3986c93f852f08', pair: 'district-4-apartment-rents-ho-chi-minh-city' },
  { slug: 'gia-thue-can-ho-district-6-trung-vi', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '0d098d476049fd60', pair: 'district-6-apartment-rents-ho-chi-minh-city' },
  { slug: 'gia-thue-can-ho-tan-phu-tphcm', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '0077a0cd797c1e31', pair: 'tan-phu-apartment-rents-ho-chi-minh-city' },
  { slug: 'gia-dien-sinh-hoat-moi-kwh-viet-nam-cho-nguoi-thue', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: 'd3a8054ceb25dc03', pair: 'electricity-tiers-rented-home-vietnam' },
  { slug: 'trang-rao-vat-cho-nguoi-nuoc-ngoai-viet-nam', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '81bc949419eff09e', pair: 'best-classifieds-site-in-vietnam-for-expats' },
  { slug: 'gia-thue-can-ho-quan-3-tphcm', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '2bc31040e8be95ba', pair: 'district-3-apartment-rents-ho-chi-minh-city' },
  { slug: 'housing-saigon-apartments-for-rent', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '49efaa1ede6a5fda', pair: 'thue-can-ho-tphcm-housing-saigon' },
  { slug: 'jhouse-apartments-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '5248f85e61784fa9', pair: 'thue-can-ho-jhouse-ho-chi-minh-gia-dieu-khoan' },
  { slug: 'saigon-cribs-apartments-for-rent', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '5120e3c03fc9c049', pair: 'saigon-cribs-thue-can-ho-tphcm-gia-dieu-khoan' },
  { slug: 'central-vietnam-realty-da-nang-rentals', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: 'ff8990047efc91f6', pair: 'thue-can-ho-da-nang-cvr-gia-thue-dieu-kien' },
  { slug: 'alpha-housing-hanoi-apartments', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: 'a79ee9b47bbfda46', pair: 'thue-can-ho-alpha-housing-hanoi' },
  { slug: 'evisa-saigon-work-permit-and-trc-ho-chi-minh-city', lang: 'en', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '3cd12cf4e0f378a7', pair: 'giay-phep-lao-dong-the-trc-tphcm-evisa-saigon' },
  { slug: 'thue-can-ho-tphcm-housing-saigon', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: 'e9a4b20fff3b2518', pair: 'housing-saigon-apartments-for-rent' },
  { slug: 'thue-can-ho-jhouse-ho-chi-minh-gia-dieu-khoan', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '614f415393de7ab9', pair: 'jhouse-apartments-ho-chi-minh-city' },
  { slug: 'saigon-cribs-thue-can-ho-tphcm-gia-dieu-khoan', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: 'e2fd981b4eecc9dc', pair: 'saigon-cribs-apartments-for-rent' },
  { slug: 'thue-can-ho-da-nang-cvr-gia-thue-dieu-kien', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '627388d5fb287a97', pair: 'central-vietnam-realty-da-nang-rentals' },
  { slug: 'thue-can-ho-alpha-housing-hanoi', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '9a9a1dbda830f737', pair: 'alpha-housing-hanoi-apartments' },
  { slug: 'giay-phep-lao-dong-the-trc-tphcm-evisa-saigon', lang: 'vi', published: '2026-12-09', reviewed: '2026-12-09', reviewedDigest: '83e2dfd434686bc8', pair: 'evisa-saigon-work-permit-and-trc-ho-chi-minh-city' },
  // </generated-guides>
  // ⚠️ NOT FROM REACH, SO OUTSIDE THE GENERATED BLOCK: the owner approved this text in chat on 2026-11-19 ("blog post in eno.vn deploy so when someone searches
  // for muaban.net alternative on google we pop up"), after reading it. scripts/carry-guides.mjs owns only the block above and never reads or rewrites these lines.
  // Fact-check before release (same day): unsourced competitor claims removed (Batdongsan row, a superlative, Marketplace seller history). The digest still guards them: edit the JSON and the build stops until a person approves the new text and the digest here is updated.
  { slug: 'muaban-net-alternative', lang: 'en', published: '2026-11-19', reviewed: '2026-11-19', reviewedDigest: '9f08f6a0a7f5403b', pair: 'thay-the-muaban-net-dang-tin-mien-phi' },
  { slug: 'thay-the-muaban-net-dang-tin-mien-phi', lang: 'vi', published: '2026-11-19', reviewed: '2026-11-19', reviewedDigest: 'b5f8b1c09eebe3f6', pair: 'muaban-net-alternative' },
]

export const GUIDE_BASE = { en: '/guides', vi: '/huong-dan' } as const
export const guidePath = (e: Pick<GuideEntry, 'slug' | 'lang'>) => `${GUIDE_BASE[e.lang]}/${e.slug}`
export const guideEntry = (slug: string, entries: readonly GuideEntry[] = GUIDES) => entries.find((e) => e.slug === slug) ?? null

/** Its link text and one line: the guide's own heading and description, so no word on a hub or in llms.txt is outside what a person reviewed. */
const docOf = (slug: string) => (Object.prototype.hasOwnProperty.call(GUIDE_CONTENT, slug) ? (GUIDE_CONTENT[slug] as { h1?: string; description?: string }) : undefined)
export const guideLabel = (e: Pick<GuideEntry, 'slug'>) => docOf(e.slug)?.h1 ?? e.slug
export const guideBlurb = (e: Pick<GuideEntry, 'slug'>) => docOf(e.slug)?.description ?? ''

/** Reviewed, its day reached, and its text in the build. */
export function isGuideLive(e: GuideEntry, now: Date = new Date(), content: Readonly<Record<string, unknown>> = GUIDE_CONTENT): boolean {
  return isReleased(e, now) && Object.prototype.hasOwnProperty.call(content, e.slug)
}
export const liveGuides = (now: Date = new Date()) => GUIDES.filter((e) => isGuideLive(e, now))

/** The article's dates: the day it really went live, and a reader-visible edit if there was one. */
export function guideDates(e: GuideEntry): { published: string; updated?: string } {
  const published = releaseDate(e)
  // An edit made before it went live is not an update: a page must never say it was modified before it was published.
  return { published, ...(e.updated && e.updated > published ? { updated: e.updated } : {}) }
}
