import type { Copy, FaqEntry } from '@/components/marketplace/rent-tool-page'

/**
 * /hcmc-rent-check's words, both languages authored (src/lib/rent-check.ts has the figures). Here, not in page.tsx, so a test can read them.
 * ⛔ ASKING RENTS, NEVER "THE MARKET RATE" OR "A FAIR PRICE": the figures are what homes on eno.vn ask, from the /hcmc-rent-index snapshot.
 * The tool says where a rent sits against them; it never says a rent is right, fair or a good deal.
 */
export const META: { title: Copy; description: Copy } = {
  title: { en: 'HCMC Rent Check: How Your Rent Compares by District', vi: 'Kiểm tra giá thuê nhà TP.HCM theo quận' },
  description: {
    en: 'Pick a Ho Chi Minh City district and the kind of home, enter the rent you were asked, and see how it compares with what similar homes on eno.vn ask.',
    vi: 'Chọn quận và loại nhà ở TP.HCM, nhập giá thuê được báo, xem giá đó so với giá chào thuê của những căn tương tự trên eno.vn.',
  },
}

/** With the index's figures: the example cell, its printed range and median, how many listings, and the snapshot's date. */
export const INTRO: Copy = {
  en: 'To check a rent in Ho Chi Minh City, compare it with what similar homes in the same district ask. For {kind} in {district}, the middle half of {n} listings on eno.vn ask {low} to {high} a month, and the median is {median} ({date}). Pick a district and a kind of home below and enter the rent you were asked.',
  vi: 'Muốn biết một giá thuê ở TP.HCM cao hay thấp, hãy so với giá chào thuê của những căn tương tự trong cùng quận. Với {kind} ở {district}, một nửa ở giữa của {n} tin trên eno.vn chào thuê từ {low} đến {high} mỗi tháng, trung vị là {median} ({date}). Chọn quận và loại nhà bên dưới rồi nhập giá thuê được báo.',
}

/** When the figures cannot be read: the same promise, no figures. */
export const INTRO_UNKNOWN: Copy = {
  en: 'To check a rent in Ho Chi Minh City, compare it with what similar homes in the same district ask on eno.vn. The figures cannot be read right now; try again in a few minutes.',
  vi: 'Muốn biết một giá thuê ở TP.HCM cao hay thấp, hãy so với giá chào thuê của những căn tương tự trong cùng quận trên eno.vn. Hiện chưa đọc được số liệu, vui lòng thử lại sau ít phút.',
}

export const FAQS: readonly FaqEntry[] = [
  {
    q: { en: 'Where do the rents come from?', vi: 'Số liệu giá thuê lấy từ đâu?' },
    a: {
      en: 'From the homes for rent listed on eno.vn in Ho Chi Minh City, the same snapshot as the HCMC rent index. The same home cross-posted by another seller or source is counted once, and rents under 1 million or over 500 million đồng a month are left out as typos or commercial leases.',
      vi: 'Từ các tin cho thuê nhà ở TP.HCM trên eno.vn, cùng bộ số liệu với chỉ số giá thuê nhà TP.HCM. Một căn được người bán khác hoặc nguồn khác đăng lại chỉ được tính một lần, giá dưới 1 triệu hoặc trên 500 triệu đồng mỗi tháng bị loại vì là nhập nhầm hoặc thuê thương mại.',
    },
  },
  {
    q: { en: 'What does “the middle half” mean?', vi: '“Một nửa ở giữa” nghĩa là gì?' },
    a: {
      en: 'Line up the asking rents from lowest to highest and drop the cheapest quarter and the dearest quarter: the rest is the middle half. A rent below it is cheaper than about three in four listings of that kind in the district; a rent above it is dearer than about three in four.',
      vi: 'Xếp các giá chào thuê từ thấp đến cao, bỏ một phần tư rẻ nhất và một phần tư đắt nhất, phần còn lại là một nửa ở giữa. Giá thấp hơn khoảng này rẻ hơn khoảng ba phần tư số tin cùng loại trong quận; giá cao hơn thì đắt hơn khoảng ba phần tư.',
    },
  },
  {
    q: { en: 'Why does a district or a size show no figures?', vi: 'Vì sao có quận hoặc loại căn không có số liệu?' },
    a: {
      en: 'A figure is shown only where at least 10 listings back it, as on the rent index. With fewer, one unusual home would move the range too much, so the tool says nothing rather than guess.',
      vi: 'Số liệu chỉ hiện khi có ít nhất 10 tin, giống chỉ số giá thuê. Ít hơn thế, chỉ một căn bất thường cũng làm khoảng giá lệch nhiều, nên công cụ không đưa ra con số thay vì đoán.',
    },
  },
  {
    q: { en: 'Is a rent above the range too high?', vi: 'Giá cao hơn khoảng này có phải là quá đắt?' },
    a: {
      en: 'Not by itself. These are asking rents, and a home can ask more for a reason: a new building, a view, furniture, a pool or a longer list of included services. Use the range as a starting point for questions and for negotiating, not as a verdict on the home.',
      vi: 'Chưa chắc. Đây là giá chào thuê, và một căn có thể chào cao hơn vì có lý do: tòa nhà mới, view đẹp, đủ nội thất, có hồ bơi hoặc bao gồm nhiều dịch vụ hơn. Hãy dùng khoảng giá làm điểm bắt đầu để hỏi thêm và thương lượng, không phải để kết luận về căn nhà.',
    },
  },
]

/** A kind of home inside a sentence ("For {kind} in {district}"). */
export const KIND_PHRASE: Record<import('@/lib/rent-check').RentCheckKind, Copy> = {
  studio: { en: 'a studio', vi: 'căn studio' },
  br1: { en: 'a 1-bedroom apartment', vi: 'căn hộ 1 phòng ngủ' },
  br2: { en: 'a 2-bedroom apartment', vi: 'căn hộ 2 phòng ngủ' },
  br3plus: { en: 'an apartment with 3 or more bedrooms', vi: 'căn hộ từ 3 phòng ngủ' },
  apartment: { en: 'an apartment of any size', vi: 'căn hộ mọi loại' },
  house: { en: 'a whole house', vi: 'nhà nguyên căn' },
  room: { en: 'a room', vi: 'phòng trọ' },
}
