import { formatMoneyFull } from '@/lib/vnd'

/**
 * WHAT GOOGLE SHOWS FOR A LIBRARY GUIDE, where the guide's own title does not say what people search for (owner, 2026-12-20: "focus on existing impression rich
 * pages"; the pages with the most views and the fewest clicks, Search Console 2026-11-21 to 2026-12-18). As the salary guide's
 * (teach-guides/search-titles.ts): here and not in the guide, because a new title there is a new text, so every language folder would lose the page until it was
 * translated and read again. Only the page in the guide's own language; a folder copy keeps its translated title.
 *
 * ⛔ NOTHING THE GUIDE DOES NOT SAY: `says` is the guide's own wording for each claim, and search-titles.test.ts fails when a rewrite drops one. Money only
 * through vnd.ts. No year in a title: nothing here would take it out on 1 January. The H1, the share text inside the page and the approval digest stay the guide's.
 */
/** Without a `description` the guide's own stays, and so does its live sentence (live-line.ts). */
export type SearchTitle = { title: string; description?: string; says: readonly string[] }

const vi = (n: number) => formatMoneyFull(n, '₫', 'vi')
const en = (n: number) => formatMoneyFull(n, '₫', 'en')

/**
 * A title without the year in brackets that closes it, once that year is over in Vietnam: "Rents by district (December 2026)" is
 * "Rents by district" from 1 January 2027 (owner, 2026-12-29). A span ("2026-2027") and a year in the title's own words stay.
 */
export function withoutPastYear(title: string, now: Date): string {
  const m = title.match(/^(.*\S)\s*[(（]([^()（）]*)[)）]$/)
  const year = m?.[2].match(/^(?:\D|\d{1,2}(?!\d))*(20\d\d)(?!\d|\s*[-–/]\s*\d)(?:\D|\d{1,2}(?!\d))*$/)?.[1]
  return m && year && Number(year) < new Date(now.getTime() + 7 * 3_600_000).getUTCFullYear() ? m[1] : title
}

export const GUIDE_SEARCH: Readonly<Record<string, SearchTitle>> = {
  // "văn miếu quốc tử giám mở cửa đến mấy giờ" and "… giờ mở cửa": 445 views; "giá vé …", "vé … 2026": 200; 5 clicks. Hours and prices read again on vanmieu.gov.vn, 2026-12-20.
  'van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua': {
    title: 'Văn Miếu Quốc Tử Giám mở cửa đến mấy giờ? Giá vé, tour đêm',
    description: `Mở cửa 8:00–17:00 hằng ngày, nên vào trước 16:30. Vé ${vi(70_000)}, học sinh, sinh viên ${vi(35_000)}, dưới 16 tuổi miễn phí. Tour đêm từ ${vi(299_000)}, ba tối mỗi tuần.`,
    says: ['từ 8:00 đến 17:00', 'có mặt trước 16:30', 'Vé thường giá {{vnd:70000}}, vé ưu tiên giá {{vnd:35000}}, và trẻ em dưới 16 tuổi được miễn vé', 'Học sinh, sinh viên các trường của Việt Nam', 'tối thứ Tư, thứ Bảy, Chủ nhật, giá từ {{vnd:299000}}'],
  },
  // "bằng lái xe ở úc có lái được ở việt nam không", "bằng lái xe canada …": 31 views, no click; the title named no country.
  'bang-lai-xe-quoc-te-lai-xe-o-viet-nam': {
    title: 'Bằng lái quốc tế, bằng Úc, Canada có dùng được ở Việt Nam?',
    description: 'Bằng quốc tế của Úc, Canada, Mỹ không được công nhận; của Anh, Pháp, Đức dùng được nếu đúng mẫu 1968 và kèm bằng gốc. Mức phạt, cách đổi bằng.',
    says: ['như Mỹ, Canada hay Úc, không được công nhận theo Công ước', 'Anh, Pháp, Đức', 'Công ước Viên 1968', 'Kiểm tra bằng gốc', 'Mức phạt theo Điều 18', 'Thủ tục đổi bằng lái nước ngoài'],
  },
  // "thuê xe máy sài gòn" (5,400 searches a month) and its wordings: 6th to 15th, 20 views, no click (Search Console, 2026-11-26 to 2026-12-25). Every result above it names a
  // day price; this one named none, and its own title's "(2026)" is out of date on 1 January.
  'thue-xe-may-sai-gon-kinh-nghiem': {
    title: 'Thuê xe máy Sài Gòn: giá thuê, tiền cọc, giấy tờ',
    description: `Giá thuê xe máy Sài Gòn tham khảo: Wave từ ${vi(90_000)}/ngày, Vision từ ${vi(120_000)}/ngày, SH từ ${vi(250_000)}/ngày. Kèm giá tháng, mức cọc và giấy tờ cần có.`,
    says: ['Giá tham khảo năm 2026: xe số Wave Alpha {{vnd:90000-120000}} một ngày, Honda Vision {{vnd:120000-150000}}', 'SH {{vnd:250000-350000}}', 'Thuê theo tháng rẻ hơn nhiều', 'đặt cọc tiền mặt {{vnd:2000000-5000000}}', 'giấy đăng ký xe và giấy bảo hiểm trách nhiệm dân sự bắt buộc'],
  },
  'where-to-sell-used-items-vietnam': {
    title: 'Where to sell used items in Vietnam: 7 sites, fees compared',
    description: 'Seven places to sell used furniture, phones and clothes in Vietnam: what each charges, which work in English, and how to sell everything before you leave.',
    says: ['**Chợ Tốt**', '**Facebook Marketplace**', '**Oreka**', '**Voggee**', '**SafeMart Vietnam**', '**EcoRing**', '**eno.vn**', 'Can I sell used items in Vietnam in English?', 'How do I sell everything before leaving Vietnam?'],
  },
  // "app bán đồ cũ (việt nam)", "web bán đồ cũ", "trang bán đồ cũ", "app thanh lý đồ cũ": 6th to 9th, no click (Search Console, 2026-11-27 to 2026-12-24); the title said neither app nor fee.
  'ban-do-cu-o-dau-web-app-thanh-ly': {
    title: 'App, web bán đồ cũ ở Việt Nam: so sánh phí 7 nơi',
    description: 'Bán đồ cũ ở đâu? So sánh Chợ Tốt, Facebook Marketplace, Oreka, Voggee, eno.vn và hai nơi khác: phí, ngôn ngữ, và cách bán hết đồ trước khi rời Việt Nam.',
    says: ['**Chợ Tốt**', '**Facebook Marketplace**', '**Oreka**', '**Voggee**', '**SafeMart Vietnam**', '**EcoRing**', '**eno.vn**', 'ứng dụng', 'Làm sao bán hết đồ trước khi rời Việt Nam?'],
  },
  // "thuê căn hộ quận 8", "cho thuê căn hộ quận 8", "cho thuê chung cư tara residence": 15th to 33rd, no click (Search Console, 2026-11-27 to 2026-12-24). The guide's own
  // title ends in "(2026)", out of date on 1 January, and its description names no price.
  'thue-can-ho-quan-8': {
    title: 'Thuê căn hộ Quận 8 TP.HCM: giá thuê theo từng tòa nhà',
    description: `Giá thuê căn hộ Quận 8: 1 phòng ngủ ${vi(4_500_000)}–${vi(9_000_000)}, 2 phòng ngủ ${vi(7_000_000)}–${vi(10_000_000)} mỗi tháng. Kèm giá từng tòa nhà.`,
    says: ['{{vnd:4500000-9000000}} cho căn 1 phòng ngủ', '{{vnd:7000000-10000000}} cho căn 2 phòng ngủ', '{{vnd:15000000}} mỗi tháng, tùy tòa nhà', 'Giá thuê hỏi theo tháng theo tòa nhà ở Quận 8'],
  },

  // ── NAMES IN THE WORDS PEOPLE TYPE (owner, 2026-12-29: "article names are sketchy use dataforseo to rewrite for best namings"). The figure is Google Ads' searches a month
  // (DataForSEO, 2026-12-29): English worldwide, Vietnamese in Vietnam; close wordings share one figure. Title only. Guides whose title already wins clicks are left alone.
  // ── English
  'temple-of-literature-hanoi': { title: 'Temple of Literature Hanoi: tickets, opening hours and tips', says: ['Temple of Literature in Hanoi', 'ticket prices, opening hours', 'the quietest times'] }, // "temple of literature hanoi" 135,000
  'vinwonders-ticket-prices-vietnam': {
    title: 'VinWonders ticket price: Phu Quoc, Nha Trang and every park',
    description: `Adult tickets: Phu Quoc and Nha Trang ${en(1_150_000)}, Nam Hoi An ${en(650_000)}, Vu Yen ${en(550_000)}, Cua Hoi ${en(200_000)}. Child, senior prices, hours, combos.`,
    says: ['VinWonders ticket prices for each park in Vietnam', 'from {{vnd:200000}} at Cua Hoi to {{vnd:1150000}} at Phu Quoc and Nha Trang', '{{vnd:650000}}', '{{vnd:550000}}', 'opening hours', 'combos'],
  }, // "vinwonders phu quoc ticket price": 9 views at 11th (2026-11-15 to 2027-01-02), and its wordings; the line under the title named no price.
  'vietnam-dialing-codes': { title: 'Vietnam country code +84 and area codes by province', says: ['+84 country code', 'area codes for all 34 provinces'] }, // "vietnam country code" 27,100
  'vietnam-public-holidays-2027': { title: 'Vietnam holidays 2027: Tet dates and public holidays', says: ['Tết falls on Saturday 6 February', 'public holidays in Vietnam in 2027'] }, // "tet 2027" 18,100, "vietnam holidays 2027" 1,900
  'scooter-models-vietnam-engine-fuel-seat-height': { title: 'Scooters in Vietnam: models, engine, fuel use, seat height', says: ['engine size, fuel use or range, seat height'] }, // "scooters in vietnam" 1,900
  'renting-a-motorbike-in-ho-chi-minh-city': { title: 'Motorbike rental in Ho Chi Minh City: deposit and licence', says: ['motorbike rental in Ho Chi Minh City', 'Deposit, papers and licence'] }, // "motorbike rental ho chi minh city" 1,000
  'where-to-rent-a-motorbike-monthly-in-saigon': { title: 'Monthly motorbike rental in Saigon: six shops compared', says: ['Monthly motorbike rental in Saigon: six shops compared'] }, // "motorbike rental saigon" 1,000, "monthly scooter rental" 480
  'how-much-is-a-motorbike-rental-per-month-in-saigon': { title: 'Motorbike rental in Saigon: price per month by bike type', says: ['How much does each type of motorbike cost per month?'] }, // "motorbike rental saigon" 1,000
  'rental-car-classes-vietnam-seats-luggage-licence': { title: 'Car rental in Vietnam: self-drive classes and licences', says: ['Self-drive car rental in Vietnam', 'licence each needs'] }, // "car rental vietnam" 3,600
  'what-to-check-before-renting-a-car-in-vietnam': { title: 'Renting a car in Vietnam: what to check before you pay', says: ['Before renting a car in Vietnam, check five things', 'before you pay'] }, // "renting a car in vietnam" 3,600
  'jobs-in-vietnam-for-english-speakers': { title: 'Jobs in Vietnam for foreigners: English-speaking work, pay', says: ['What jobs can a foreigner do in Vietnam?', 'English-speaking jobs', 'what the adverts pay'] }, // "jobs in vietnam for foreigners" 1,300, "… for english speakers" 480
  'jobs-for-foreigners-in-ho-chi-minh-city': { title: 'Jobs in Ho Chi Minh City for foreigners: who hires, pay', says: ['Which jobs in Ho Chi Minh City are open to foreigners', 'what December 2026 ads pay'] }, // "jobs in ho chi minh city" 480
  'international-schools-in-ho-chi-minh-city': { title: 'International schools in Ho Chi Minh City: fees 2026-2027', says: ['International school fees in Ho Chi Minh City for 2026-2027'] }, // "international schools ho chi minh city" 2,400
  'private-vietnamese-tutor-ho-chi-minh-city': { title: 'Vietnamese tutor in Ho Chi Minh City: schools and prices', says: ['What a private Vietnamese tutor in Ho Chi Minh City costs', 'one-to-one schools'] }, // "vietnamese tutor" 480
  'notarisation-certified-translation-fees-vietnam': { title: 'Notary in Vietnam: official fees to notarise documents', says: ['official fees to notarise documents in Vietnam', 'a notary office'] }, // "notary public vietnam" 90
  'hp-vs-lenovo-used-laptop': { title: 'HP vs Lenovo laptops: which used one should you buy?', says: ['Is HP or Lenovo better for a used notebook?'] }, // "hp vs lenovo" 6,600
  '2008-toyota-camry-for-sale': { title: '2008 Toyota Camry for sale (08 Camry): prices and checks', says: ['2008 Toyota Camry asking prices by version', 'recall checks'] }, // "08 camry" 33,100, "2008 toyota camry" 18,100
  'apartment-lease-contract-vietnam-bilingual-template': { title: 'Vietnam rental agreement template: English-Vietnamese lease', says: ['Vietnamese-English template', 'apartment lease'] }, // "rental agreement template" 18,100
  'room-rental-contract-vietnam-template': { title: 'Rental contract in Vietnam: room and house template', says: ['room and house rental contract template for Vietnam'] }, // "house rental agreement" 9,900
  'evisa-saigon-work-permit-and-trc-ho-chi-minh-city': { title: 'Vietnam work permit and TRC in HCMC: Evisa Saigon', says: ['Work permit and TRC in Ho Chi Minh City through Evisa Saigon'] }, // "vietnam work permit" 9,900
  'shipping-household-goods-out-of-vietnam': { title: 'Shipping from Vietnam: international movers and containers', says: ['International movers in Vietnam ship most homes by sea', 'Container sizes'] }, // "shipping from vietnam" 590
  'classifieds-sites-vietnam': { title: 'Vietnam classifieds: Craigslist, Chợ Tốt and others by city', says: ['Chợ Tốt, Rồng Bay and Craigslist by city and category'] }, // "chợ tốt" 74,000, "craigslist vietnam" 320
  'second-hand-marketplace-scams-in-vietnam-and-how-to-avoid-them': { title: 'Marketplace scams in Vietnam: how to avoid them', says: ['To avoid second-hand marketplace scams in Vietnam'] }, // "marketplace scams" 1,300
  'monthly-rental-hoi-an': { title: 'Hoi An rentals by the month: areas, prices and deposits', says: ['Where to find a monthly rental in Hoi An', 'An Bang, Cam Thanh, Cam Chau', 'bills, deposits and lease terms'] }, // "hoi an rentals" 260
  'vietkite-kitesurfing-lessons-vietnam': { title: 'VietKite, and where to learn kitesurfing in Vietnam', says: ['Where can you take kitesurfing lessons, and what do they cost?', 'VietKite lists no kitesurfing lessons'] }, // "kitesurfing vietnam" 1,300, "vietkite" 90
  'private-driver-and-car-rental-in-district-2-and-district-7': { title: 'Private driver in Ho Chi Minh City: Districts 2 and 7', says: ['In District 2 and District 7, the simplest way to get a private driver'] }, // "private driver vietnam" 260
  'furniture-shops-in-district-7-and-binh-thanh': { title: 'Furniture stores in HCMC: District 7 and Binh Thanh', says: ['furniture shops in District 7 and Binh Thanh'] }, // "furniture stores ho chi minh city" 90
  'selling-up-before-leaving-vietnam': { title: 'Leaving Vietnam? How to sell your things in four weeks', says: ['To sell furniture and electronics before leaving Vietnam, start four weeks out'] }, // no volume; the old name was unclear
  'xe-16-cho': { title: 'Van rental with driver in Ho Chi Minh City: 7 to 16 seats', says: ['16-seat van or 7-seat car with a driver from Ho Chi Minh City'] }, // "van rental with driver" 2,900
  'dell-inspiron-vs-vostro': { title: 'Dell Inspiron vs Vostro: which used laptop to buy?', says: ['Inspiron vs Vostro compared'] }, // "inspiron vs vostro" 5,400
  '42-inch-tv-dimensions': { title: '42-inch TV dimensions in cm and inches: width and height', says: ['36.6 inches wide and 20.6 inches high (93 by 52 cm)'] }, // "42 inch tv dimensions" 8,100, "… in cm" 1,300
  // ── English rent guides: they said "medians by size", which nobody types ("apartment for rent" + a district: 40 to 260 a month)
  'binh-tan-apartment-rents-ho-chi-minh-city': { title: 'Binh Tan apartment rent: studio prices and rent per m²', says: ['studio rent and price per m²'] },
  'binh-thanh-apartment-rents-ho-chi-minh-city': { title: 'Binh Thanh apartment rent: prices from studio to 3-bedroom', says: ['studio to 3-bedroom'] },
  'district-10-apartment-rents-ho-chi-minh-city': { title: 'District 10 apartment rent in HCMC: prices by size, per m²', says: ['studios, 1- and 2-bedrooms, price per m²'] },
  'district-12-apartment-rents-ho-chi-minh-city': { title: 'District 12 apartment rent in HCMC: studio price, per m²', says: ['studio and per m² figures'] },
  'district-2-apartment-rents-ho-chi-minh-city': { title: 'District 2 apartment rent in HCMC: prices by size, per m²', says: ['1- to 3-bedroom and per m²'] }, // "district 2 ho chi minh city" 4,400
  'district-3-apartment-rents-ho-chi-minh-city': { title: 'District 3 apartment rent in HCMC: prices by size, per m²', says: ['studio, 1-bedroom and per m²'] }, // "district 3 ho chi minh city" 6,600
  'district-4-apartment-rents-ho-chi-minh-city': { title: 'District 4 apartment rent in HCMC: prices by size, per m²', says: ['1- and 2-bedroom, per m²'] },
  'district-6-apartment-rents-ho-chi-minh-city': { title: 'District 6 apartment rent in HCMC: studio price, per m²', says: ['studios and per m²'] },
  'go-vap-apartment-rents-ho-chi-minh-city': { title: 'Go Vap apartment rent: prices by size and per m²', says: ['studio, 1 and 2-bedroom medians, price per m²'] }, // "go vap district" 9,900
  'nha-be-apartment-rents-ho-chi-minh-city': { title: 'Nha Be apartment rent: prices by size and per m²', says: ['studio, 1- and 2-bedroom, rent per m²'] },
  'phu-nhuan-apartment-rents-ho-chi-minh-city': { title: 'Phu Nhuan apartment rent: prices by size and per m²', says: ['studio, 1- and 2-bedroom, per m²'] },
  'tan-binh-apartment-rents-ho-chi-minh-city': { title: 'Tan Binh apartment rent: prices by size and per m²', says: ['studio, 1- and 2-bedroom, per m²'] }, // "tan binh district" 5,400
  'tan-phu-apartment-rents-ho-chi-minh-city': { title: 'Tan Phu apartment rent: studio price and rent per m²', says: ['studios, rent per m²'] },
  'thu-duc-apartment-rents-ho-chi-minh-city': { title: 'Thu Duc apartment rent: prices from studio to 3-bedroom', says: ['studios to three-bedrooms and per m²'] }, // "thu duc" 8,100
  // ── Vietnamese
  'ngay-nghi-le-viet-nam-2027-tet': { title: 'Lịch nghỉ Tết 2027 và các ngày nghỉ lễ ở Việt Nam', says: ['Toàn bộ ngày nghỉ lễ năm 2027 ở Việt Nam', 'Tết ở Việt Nam năm 2027 là khi nào, và được nghỉ bao nhiêu ngày?'] }, // "tết 2027" 49,500, "lịch nghỉ tết 2027" 14,800; the old name 10
  'thu-tuc-sang-ten-xe-may-cu': { title: 'Thủ tục sang tên xe máy cũ: giấy tờ, lệ phí', says: ['sang tên xe máy cũ ở Việt Nam', 'Cần những giấy tờ gì?', 'lệ phí trước bạ'] }, // "thủ tục sang tên xe máy" 4,400
  'ma-vung-dien-thoai-ma-quoc-gia-viet-nam-84': { title: 'Mã vùng Việt Nam +84 và mã vùng điện thoại 34 tỉnh', says: ['+84', '34 tỉnh', 'mã vùng'] }, // "mã vùng việt nam" 3,600; the old name 390
  'lap-mang-internet-fpt-cho-nguoi-nuoc-ngoai': { title: 'Lắp mạng FPT cho người nước ngoài: gói, giá, đăng ký', says: ['Nên chọn gói FPT nào?', 'Internet và truyền hình FPT giá bao nhiêu?', 'Đăng ký internet FPT như thế nào?', 'thời gian lắp đặt'] }, // "lắp mạng fpt" 18,100
  'gia-dien-sinh-hoat-moi-kwh-viet-nam-cho-nguoi-thue': { title: 'Giá điện sinh hoạt bậc thang: mỗi kWh cho người thuê nhà', says: ['Năm bậc giá điện sinh hoạt', 'số tiền người thuê trả'] }, // "giá điện sinh hoạt" 9,900
  'cac-loai-samsung': { title: 'Các dòng điện thoại Samsung: Galaxy S, Z, A và M', says: ['Các loại Samsung Galaxy S, Z, A và M', 'từng dòng Galaxy'] }, // "các dòng samsung" 880; the old name 260
  'can-ho-dich-vu-tphcm-la-gi-gia-thue': { title: 'Căn hộ dịch vụ là gì? Bao gồm gì, giá thuê ở TP.HCM', says: ['Căn hộ dịch vụ ở TP.HCM là gì?', 'Căn hộ dịch vụ ở TP.HCM giá bao nhiêu?', 'gồm những gì'] }, // "căn hộ dịch vụ là gì" 480
  'so-sanh-xe-tay-ga-chieu-cao-yen-muc-tieu-hao-xang': { title: 'Các loại xe tay ga ở Việt Nam: mức xăng, chiều cao yên', says: ['mẫu xe tay ga', 'mức tiêu thụ xăng và chiều cao yên'] }, // "xe tay ga" 60,500, "các loại xe tay ga" 590
  'viec-lam-cho-nguoi-nuoc-ngoai-tai-tphcm': { title: 'Việc làm cho người nước ngoài tại TP.HCM: ai tuyển, lương', says: ['người nước ngoài'] }, // clearer wording
  'kinh-nghiem-di-ha-giang-loop-cung-duong-gia-tour-bang-lai': { title: 'Tour Hà Giang Loop: cung đường, giá, bằng lái', says: ['cung đường núi vòng tròn', 'Tour Ha Giang Loop giá bao nhiêu?', 'bằng lái hợp lệ cho người nước ngoài'] }, // "hà giang loop" 22,200, "tour hà giang" 2,400
  'gia-ve-vinwonders-phu-quoc-nha-trang-nam-hoi-an': { title: 'Giá vé VinWonders Phú Quốc, Nha Trang, Nam Hội An', says: ['Phú Quốc', 'Nha Trang', 'Nam Hội An', 'giá vé'] }, // "vinwonders phú quốc" 60,500, "vinwonders nha trang" 27,100
  'cho-do-cu-quan-1-binh-thanh-sai-gon': { title: 'Chợ đồ cũ Sài Gòn ở Quận 1, Bình Thạnh: khi nào nên đi', says: ['chợ đồ cũ Sài Gòn', 'Chợ đồ cũ ở Quận 1 và Bình Thạnh', 'nên đi khi nào'] }, // "chợ đồ cũ" 12,100, "chợ đồ cũ sài gòn" 1,000
  'hop-dong-thue-la-gi-ben-cho-thue-ben-thue': { title: 'Hợp đồng thuê là gì? Nghĩa vụ của bên cho thuê, bên thuê', says: ['Hợp đồng thuê là gì', 'Bên cho thuê và bên thuê mỗi bên phải làm gì?'] }, // the old name used the English words lessor and lessee
  'vietkite-hoc-luot-van-dieu-mui-ne-phan-rang': { title: 'VietKite: tour đang bán và nơi học lướt ván diều', says: ['VietKite Travel bán những tour nào, giá bao nhiêu?', 'Học lướt ván diều ở đâu và học phí bao nhiêu?'] }, // "lướt ván diều" 260
  'dich-vu-don-dep-nha-tphcm-gia-va-cach-dat': { title: 'Dọn dẹp nhà theo giờ ở TP.HCM: giá và cách đặt', says: ['cho ca 2 đến 4 giờ', 'Dịch vụ dọn dẹp ở TP. Hồ Chí Minh giá bao nhiêu?', 'Các bước đặt người dọn nhà'] }, // "giúp việc theo giờ" 1,600, "dọn dẹp nhà theo giờ" 140
  // ── Vietnamese rent guides: they said "trung vị" (median); "thuê căn hộ" + a district is 110 to 720 a month
  'gia-thue-can-ho-binh-tan-tphcm': { title: 'Giá thuê căn hộ Bình Tân: giá studio và giá mỗi m²', says: ['studio', 'm²'] },
  'gia-thue-can-ho-binh-thanh-theo-dien-tich': { title: 'Giá thuê căn hộ Bình Thạnh: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-district-6-trung-vi': { title: 'Giá thuê căn hộ Quận 6: giá studio và giá mỗi m²', says: ['studio', 'm²'] },
  'gia-thue-can-ho-go-vap-tphcm': { title: 'Giá thuê căn hộ Gò Vấp: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-nha-be-tphcm-theo-dien-tich': { title: 'Giá thuê căn hộ Nhà Bè: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-phu-nhuan-tphcm': { title: 'Giá thuê căn hộ Phú Nhuận: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-quan-10-tphcm': { title: 'Giá thuê căn hộ Quận 10: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-quan-2-tphcm-trung-vi': { title: 'Giá thuê căn hộ Quận 2: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-quan-3-tphcm': { title: 'Giá thuê căn hộ Quận 3: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-quan-4-tphcm': { title: 'Giá thuê căn hộ Quận 4: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-tan-binh-tphcm': { title: 'Giá thuê căn hộ Tân Bình: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
  'gia-thue-can-ho-tan-phu-tphcm': { title: 'Giá thuê căn hộ Tân Phú: giá studio và giá mỗi m²', says: ['studio', 'm²'] },
  'gia-thue-can-ho-thu-duc': { title: 'Giá thuê căn hộ Thủ Đức: theo số phòng ngủ và mỗi m²', says: ['phòng ngủ', 'm²'] },
}
