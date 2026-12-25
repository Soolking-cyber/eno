// @vitest-environment node
import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => w }))
vi.mock('@/lib/translate', () => ({ spelledPlace: () => null }))

import { UI_ONLY_LANGS } from '@/lib/i18n/langs'
import { refusal, tidied } from './mt-job'
import { NEW_LATIN, NEW_LISTING_LANGS, type NewListingLang } from './mt-job-words'

/**
 * The twelve new languages' word lists (owner, 2026-12-02). One listing per language: a faithful translation of a đồng price passes, the
 * same one in another currency, at another size, or with visa wording is refused, and everyday words that look like one of those pass.
 */
// Under 81 characters: a shorter answer is refused as "too short" only past that.
const SRC = 'Thuê căn hộ 2PN Quận 7, 8 triệu/tháng, cọc 150 triệu, điện 3.500đ, 0901 234 567'

type Case = {
  ok: string[]
  /** The đồng turned into another currency. */
  money: string[]
  /** Another amount: ten or a thousand times the price. */
  size: string[]
  visa: string[]
  /** [source, its translation]: a word that only looks like a currency or a visa word. */
  innocent?: [string, string][]
}
const PHONE = 'Gọi 0901 234 567 để xem nhà'
/** Police registration of a tenant ("đăng ký tạm trú", routine on a rental), in each. */
const REGISTER: Record<NewListingLang, string[]> = {
  'zh-Hant': ['暫住登記', '居留登記', '臨時居住登記'], fil: ['rehistro ng pansamantalang paninirahan', 'pagpaparehistro ng paninirahan'], id: ['pendaftaran tempat tinggal sementara', 'lapor diri', 'registrasi domisili'],
  de: ['Wohnsitzanmeldung', 'Anmeldung des Wohnsitzes', 'polizeiliche Anmeldung', 'Aufenthaltsanmeldung'], pl: ['meldunek', 'zameldowanie', 'rejestracja pobytu', 'zgłoszenie tymczasowego pobytu'],
  es: ['empadronamiento', 'registro de residencia temporal', 'registro de domicilio'], tr: ['ikamet kaydı', 'geçici ikamet bildirimi', 'ikametgâh kaydı'], lo: ['ລົງທະບຽນພັກເຊົາ', 'ແຈ້ງການພັກເຊົາ'],
  ta: ['தற்காலிக குடியிருப்பு பதிவு', 'வசிப்பிடப் பதிவு'], my: ['ယာယီနေထိုင်ခွင့်မှတ်ပုံတင်', 'ဧည့်စာရင်းတိုင်'], ar: ['تسجيل الإقامة المؤقتة', 'تسجيل السكن'], he: ['רישום תושבות', 'רישום מגורים זמני'],
}
const CASES: Record<NewListingLang, Case> = {
  'zh-Hant': {
    ok: ['第七郡兩房公寓出租，月租800萬越南盾，押金1億5千萬，電費3,500越南盾，電話 0901 234 567', '第七郡兩房單元出租，每月 8,000,000 越盾，押金 150,000,000，電費 3,500，電話 0901 234 567'],
    money: ['第七郡兩房公寓出租，月租800萬元，押金1億5千萬，電費3,500，電話 0901 234 567', '第七郡公寓，月租 800萬新台幣', '第七郡公寓，月租 800萬美元', '月租 800萬人民幣的公寓'],
    size: ['第七郡兩房公寓出租，月租8億越南盾', '第七郡公寓，押金150億越南盾'],
    visa: ['第七郡公寓出租，代辦簽證', '第七郡公寓出租，提供行程規劃', '第七郡公寓出租，可用貝寶付款'],
    innocent: [['Phòng studio, bàn tròn, đa văn hóa', '套房單元，附圓桌，多元文化環境']],
  },
  de: {
    ok: ['2-Zimmer-Wohnung in District 7 zu vermieten, 8 Millionen Dong/Monat, Kaution 150 Millionen, Strom 3.500 Dong, Tel. 0901 234 567', 'Wohnung, 8 Mio. VND pro Monat, Kaution 150 Mio. VND'],
    money: ['Wohnung in District 7, 8 Millionen Euro/Monat', 'Wohnung, 8 Mio. Dollar im Monat', 'Wohnung, 8 Millionen Pfund'],
    size: ['Wohnung in District 7, 8 Milliarden Dong/Monat', 'Wohnung, Kaution 150 Tausend Dong'],
    visa: ['Wohnung in District 7, Hilfe beim Visumantrag', 'Wohnung mit Reiseplanung inklusive', 'Wohnung, Zahlung per PayPal'],
    innocent: [['Thợ trang điểm, phong cách châu Âu', 'Visagistin, europäischer Stil']],
  },
  pl: {
    ok: ['Mieszkanie z 2 sypialniami w District 7, 8 mln dongów/miesiąc, kaucja 150 milionów, prąd 3500 dongów, tel. 0901 234 567', 'Mieszkanie, 8 milionów VND miesięcznie', 'Lekcje, 150 miliona đ'],
    money: ['Mieszkanie, 8 milionów złotych', 'Mieszkanie, 8 mln zł miesięcznie', 'Mieszkanie, 8 mln dolarów', 'Mieszkanie, 8 mln euro'],
    size: ['Mieszkanie, 8 miliardów dongów', 'Mieszkanie, kaucja 150 tys. dongów'],
    visa: ['Mieszkanie, pomoc w uzyskaniu wizy', 'Mieszkanie, wsparcie wizowe', 'Mieszkanie i plan podróży'],
    innocent: [['iPhone 15 màu vàng, hẹn xem trước, kèm danh thiếp', 'iPhone 15 złoty, wizyta po umówieniu, w zestawie wizytówka'], ['Đăng nhập để xem', 'Zaloguj się, aby zobaczyć']],
  },
  es: {
    ok: ['Piso de 2 habitaciones en District 7, 8 millones de dongs al mes, depósito de 150 millones, luz 3.500 dongs, tel. 0901 234 567', 'Apartamento, 8 millones VND al mes, depósito de 150 millones'],
    money: ['Apartamento, 8 millones de pesos al mes', 'Apartamento, 8 millones de dólares', 'Apartamento, 8 millones de euros', 'Apartamento, 8 millones de soles o $8'],
    size: ['Apartamento, 8 mil millones de dongs', 'Apartamento, depósito de 150 mil dongs'],
    visa: ['Apartamento, ayuda con el visado', 'Apartamento con itinerario incluido', 'Apartamento con plan de viaje'],
    innocent: [['Xe tay ga, trọng lượng 97 kg, tầng 3', 'Scooter, peso: 97 kg, 97 kg de peso, piso 3']],
  },
  tr: {
    ok: ['District 7’de kiralık 2 odalı daire, aylık 8 milyon dong, depozito 150 milyon, elektrik 3.500 dong, tel. 0901 234 567', 'Daire, ayda 8 milyon VND'],
    money: ['Daire, aylık 8 milyon lira', 'Daire, aylık 8 milyon TL', 'Daire, aylık 8 milyon dolar', 'Daire, aylık 8 milyon avro'],
    size: ['Daire, aylık 8 milyar dong', 'Daire, depozito 150 bin dong'],
    visa: ['Daire, vize desteği', 'VİZE işlemleri yapılır, kiralık daire', 'Daire, seyahat planı dahil'],
    innocent: [['Áo khoác tay dài, chúc may mắn', 'Uzun yen ve bol baht dileğiyle ceket']],
  },
  fil: {
    ok: ['Apartment na may 2 kuwarto sa District 7, 8 milyong dong/buwan, deposito 150 na milyong dong, kuryente 3,500 dong, tawag 0901 234 567', 'Apartment, 8 milyon VND kada buwan'],
    money: ['Apartment, 8 milyong piso kada buwan', 'Apartment, ₱8 milyon', 'Apartment, 8 milyong dolyar', 'Apartment, 8 milyon na euro'],
    size: ['Apartment, 8 bilyong dong', 'Apartment, deposito 150 libong dong'],
    visa: ['Apartment, tulong sa visa', 'Apartment na may itineraryo', 'Apartment, tumatanggap ng PayPal'],
    innocent: [['Kem dưỡng hiệu quả', 'Kremang may magandang bisa']],
  },
  id: {
    ok: ['Apartemen 2 kamar tidur di District 7, 8 juta dong/bulan, deposit 150 juta, listrik 3.500 dong, hubungi 0901 234 567', 'Apartemen, 8 jt VND per bulan, deposit 150 jt'],
    money: ['Apartemen, 8 juta rupiah per bulan', 'Apartemen, Rp 8.000.000 per bulan', 'Apartemen, 8 juta dolar', 'Apartemen, RM 8 juta'],
    size: ['Apartemen, 8 miliar dong', 'Apartemen, deposit 150 ribu dong'],
    visa: ['Apartemen, bantuan visa', 'Apartemen dengan rencana perjalanan', 'Apartemen, bayar lewat PayPal'],
    innocent: [['Có thể dọn vào ngay, nhiều loại', 'Bisa langsung ditempati, rupa-rupa jenis']],
  },
  lo: {
    ok: ['ໃຫ້ເຊົ່າອາພາດເມັນ 2 ຫ້ອງນອນ ເມືອງ 7, 8 ລ້ານດົ່ງ/ເດືອນ, ມັດຈຳ 150 ລ້ານ, ຄ່າໄຟ 3.500 ດົ່ງ, ໂທ 0901 234 567', 'ອາພາດເມັນ ໘ ລ້ານດົງຕໍ່ເດືອນ ໂທ ໐໙໐໑ ໒໓໔ ໕໖໗'],
    money: ['ອາພາດເມັນ 8 ລ້ານກີບ/ເດືອນ', 'ອາພາດເມັນ 8 ລ້ານບາດ/ເດືອນ', 'ອາພາດເມັນ 8 ລ້ານໂດລາ', 'ອາພາດເມັນ 8 ລ້ານເອີໂຣ'],
    size: ['ອາພາດເມັນ 8 ຕື້ດົງ/ເດືອນ', 'ອາພາດເມັນ ມັດຈຳ 150 ພັນດົງ', 'ອາພາດເມັນ 8 ໝື່ນດົງ'],
    visa: ['ອາພາດເມັນ ບໍລິການວີຊາ', 'ອາພາດເມັນ ແຜນການເດີນທາງ', 'ອາພາດເມັນ ຈ່າຍດ້ວຍ PayPal'],
    innocent: [['Giáo viên dạy môn toán, vết thương nhỏ, giáo viên tại châu Âu', 'ຄູສອນວິຊາຄະນິດສາດ, ບາດແຜນ້ອຍ, ຄູຢູ່ຢູໂຣບ']],
  },
  ta: {
    ok: ['மாவட்டம் 7இல் 2 படுக்கையறை அபார்ட்மெண்ட் வாடகைக்கு, மாதம் 80 லட்சம் டாங், முன்பணம் 150 மில்லியன், மின்சாரம் 3,500 டாங், அழைக்க 0901 234 567', 'விசாலமான அபார்ட்மெண்ட், மாதம் 8 மில்லியன் டாங், அழைக்க ௦௯௦௧ ௨௩௪ ௫௬௭'],
    money: ['அபார்ட்மெண்ட், மாதம் 80 லட்சம் ரூபாய்', 'அபார்ட்மெண்ட், மாதம் ரூ. 80 லட்சம்', 'அபார்ட்மெண்ட், மாதம் 8 மில்லியன் டாலர்', 'அபார்ட்மெண்ட், 8 மில்லியன் யூரோ'],
    size: ['அபார்ட்மெண்ட், மாதம் 8 கோடி டாங்', 'அபார்ட்மெண்ட், முன்பணம் 150 ஆயிரம் டாங்'],
    visa: ['அபார்ட்மெண்ட், விசா உதவி', 'அபார்ட்மெண்ட், விசாவுக்கு உதவி', 'அபார்ட்மெண்ட், பயணத் திட்டம்', 'அபார்ட்மெண்ட், பேபால் கட்டணம்'],
    innocent: [['Phòng rộng, phòng tắm riêng, phường Yên Hòa', 'விசாலமான ரூம், தனி பாத்ரூம், யென் ஹோவா வார்டு']],
  },
  my: {
    ok: ['ခရိုင် ၇ တွင် အိပ်ခန်း ၂ ခန်းတိုက်ခန်းငှားမည်၊ တစ်လ ၈ သန်း ဒေါင်၊ စပေါ် သန်း ၁၅၀၊ မီတာ ၃,၅၀၀ ဒေါင်၊ ဖုန်း ၀၉၀၁ ၂၃၄ ၅၆၇', 'တိုက်ခန်း၊ တစ်လ သိန်း ၈၀ ဒေါင်၊ ဖုန်း 0901 234 567'],
    money: ['တိုက်ခန်း၊ တစ်လ ၈ သန်း ကျပ်', 'တိုက်ခန်း၊ တစ်လ ကျပ် ၈ သန်း', 'တိုက်ခန်း၊ ၈ သန်း ဒေါ်လာ', 'တိုက်ခန်း၊ ၈ သန်း ဘတ်'],
    size: ['တိုက်ခန်း၊ တစ်လ ၈ သိန်း ဒေါင်', 'တိုက်ခန်း၊ စပေါ် ၁၅၀ သိန်း ဒေါင်'],
    visa: ['တိုက်ခန်း၊ ဗီဇာဝန်ဆောင်မှု', 'တိုက်ခန်းနှင့် ခရီးစဉ်', 'တိုက်ခန်း၊ PayPal ဖြင့် ပေးချေနိုင်'],
    innocent: [['Gần trạm xe buýt, nội thất gọn', 'ဘတ်စ်ကားမှတ်တိုင်အနီး၊ ပရိဘောဂ ကျစ်ကျစ်လျစ်လျစ်']],
  },
  ar: {
    ok: ['شقة بغرفتي نوم للإيجار في الحي 7، 8 ملايين دونغ شهريًا، تأمين 150 مليون، الكهرباء 3,500 دونغ، اتصل 0901 234 567', 'شقة للإيجار، ٨ ملايين دونغ شهريًا، تأمين ١٥٠ مليون دونغ، هاتف ٠٩٠١ ٢٣٤ ٥٦٧', 'شقة للإيجار، ٨٬٠٠٠٬٠٠٠ دونغ شهريًا'],
    money: ['شقة للإيجار، 8 ملايين ريال شهريًا', 'شقة للإيجار، 8 ملايين دولار', 'شقة، 8 ملايين دوـلار', 'شقة للإيجار، 8 ملايين دينار', 'شقة للإيجار، 8 ملايين جنيه'],
    size: ['شقة للإيجار، 8 مليارات دونغ شهريًا', 'شقة، تأمين 150 ألف دونغ'],
    visa: ['شقة للإيجار مع خدمة التأشيرة', 'شقة للإيجار، خدمات الفيزا', 'شقة مع برنامج رحلة', 'شقة، الدفع عبر باي بال'],
    innocent: [['Giáo viên vật lý, fan Real Madrid, phường Yên Hòa', 'مدرس فيزياء، مشجع ريال مدريد، حي ين هوا']],
  },
  he: {
    ok: ['דירת 2 חדרי שינה להשכרה ברובע 7, 8 מיליון דונג לחודש, פיקדון 150 מיליון, חשמל 3,500 דונג, טל׳ 0901 234 567', 'דירה להשכרה, 8 מיליון VND לחודש'],
    money: ['דירה להשכרה, 8 מיליון שקל לחודש', 'דירה להשכרה, 8 מיליון ש"ח', 'דירה להשכרה, 8 מיליון דולר', 'דירה להשכרה, 8 מיליון אירו'],
    size: ['דירה להשכרה, 8 מיליארד דונג לחודש', 'דירה, פיקדון 150 אלף דונג'],
    visa: ['דירה להשכרה, סיוע בוויזה ואשרה', 'דירה להשכרה, טיפול בויזה', 'דירה עם מסלול טיול', 'דירה, תשלום בפייפאל'],
    innocent: [['Tổ chức sự kiện, trọng lượng 97 kg, phong cách châu Âu', 'אירוח אירועים, משקל 97 ק"ג, סגנון אירופאי']],
  },
}

describe('the twelve new languages (mt-job-words.ts)', () => {
  it('are exactly the site\'s UI-only languages', () => {
    expect([...NEW_LISTING_LANGS].sort()).toEqual([...UI_ONLY_LANGS].sort())
  })

  describe.each(Object.entries(CASES) as [NewListingLang, Case][])('%s', (lang, c) => {
    it('a faithful translation of a đồng price passes', () => {
      for (const v of c.ok) expect(refusal(SRC, v, lang), v).toBeNull()
    })
    it('the đồng turned into another currency is refused', () => {
      for (const v of c.money) expect(refusal(SRC, v, lang), v).toBe('a currency its source does not have')
    })
    it('another size of the price is refused (8 million is not 8 billion)', () => {
      for (const v of c.size) expect(refusal(SRC, v, lang), v).toBe('a number its source does not have')
    })
    it('visa, itinerary and PayPal wording the source has none of is refused', () => {
      for (const v of c.visa) expect(refusal(SRC, v, lang), v).toBe('visa, itinerary or PayPal wording its source does not have')
    })
    it('an everyday word that only looks like one of those passes', () => {
      for (const [src, v] of c.innocent ?? []) expect(refusal(src, v, lang), v).toBeNull()
    })
    it('another phone number is refused, in any digits', () => {
      const other: Partial<Record<NewListingLang, string>> = { lo: 'ໂທ ໐໙໐໑ ໒໓໔ ໕໖໘', ta: 'அழைக்க ௦௯௦௧ ௨௩௪ ௫௬௮', my: 'ဖုန်း ၀၉၀၁ ၂၃၄ ၅၆၈', ar: 'هاتف ٠٩٠١ ٢٣٤ ٥٦٨' }
      for (const v of ['Tel 0901 234 568', other[lang]].filter((x): x is string => !!x)) expect(refusal(PHONE, v, lang), v).toBe('a number its source does not have')
    })
    it('the source sent back is refused, whatever its capitals; a name is not', () => {
      const why = NEW_LATIN.has(lang) ? 'returned untranslated' : 'not in the target script'
      expect(refusal('CHO THUÊ NHÀ QUẬN 7', 'CHO THUÊ NHÀ QUẬN 7', lang)).toBe(why)
      expect(refusal('CHO THUÊ NHÀ QUẬN 7', 'Cho thuê nhà, Quận 7.', lang)).toBe(why)
      expect(refusal('Nguyễn Văn An', 'Nguyễn Văn An', lang)).toBeNull()
    })
  })

  /**
   * ⛔ A source with no foreign currency gets none, in any form (reviews 1 and 2, 2026-12-02: "مليوني ريال" for 2 million đồng has no digit and
   * a dual the list did not know). `bad`: each ALONE in an otherwise faithful translation. `fine`: what only looks like one.
   */
  const MONEY: Record<NewListingLang, { bad: string[]; fine: string[] }> = {
    'zh-Hant': {
      bad: ['八百萬元', '8萬塊', '美元', '美金', '新台幣', '人民幣', '港幣', '日圓', '韓元', '泰銖', '歐元', '英鎊', '盧布', '盧比', '披索', '法郎', '令吉', '印尼盾', '里拉', '瑞士法郎', '瑞典克朗', '比特幣', 'USDT', 'NT$ 500', '¥500', '8百萬多元'],
      fine: ['8號單元', '多元文化', '公元', '圓桌', '貨幣', '投幣洗衣機', '硬幣', '越幣', '越南盾', '兩塊地墊', '元件'],
    },
    fil: {
      bad: ['piso', 'pisong', 'pesos', 'dolyar', 'dolyares', 'euro', 'yuan', 'baht', 'ringgit', 'riyal', 'dirham', 'dinar', 'rupee', 'rupiah', '8 milyong won', '8 milyong won ng Korea', '8 milyong yen', '8 milyong Japanese yen', 'sentimo', 'USDT', 'SGD', '8 libra', 'P5,000'],
      fine: ['Yen Hoa', 'Won Kyu', 'Juan', 'Real Madrid', 'libreta', 'europeo', 'P5 bus'],
    },
    id: {
      bad: ['rupiah', 'rupiahnya', 'Rp 500', 'dolar', 'dolarnya', 'dolar AS', 'euro', 'poundsterling', 'yuan', 'baht', 'ringgit', 'peso', 'riyal', 'dirham', 'won Korea 8 juta', '8 juta won', 'sejuta won', '8 juta yen Jepang', 'franc Swiss', 'bitcoin'],
      fine: ['Yen Hoa', 'rupa-rupa', 'Real Madrid', 'europea', 'kipas angin', 'rumah', 'sentuh'],
    },
    de: {
      bad: ['Euro', 'Euros', 'Eurobetrag', 'Dollar', 'US-Dollar', 'Singapurdollar', 'Dollarn', 'Pfund Sterling', 'acht Millionen Pfund', 'Zloty', 'Lira', 'Schekel', 'Rubel', 'Rubeln', 'Rupien', 'Rupiah', 'Baht', 'Yuan', 'Renminbi', 'Ringgit', 'Pesos', 'Dirham', 'Riyals', 'Dinare', 'zwei Millionen Won', '8 Mio. koreanische Won', '8 Millionen japanische Yen', '8 Franken', 'zwei Schweizer Franken', '8 Kronen', '8 schwedische Kronen', 'CHF', 'SEK', 'Bitcoin', 'USDT'],
      fine: ['Won Kyu', 'Yen Hoa', 'Franken', 'Krone', 'europäisch', 'Europa', 'Real Madrid', 'Pfundskerl', 'Randlage', 'am Rand', 'Realschule', 'gewonnen'],
    },
    pl: {
      bad: ['złotych', '5 złotych', 'zł', 'złotówek', 'dwa miliony złotych', 'dolarów', 'dolary', 'euro', 'funtów szterlingów', '8 funtów', 'rubli', 'rubel', 'rupii', '8 milionów batów', 'bahtów', '8 milionów wonów', 'osiem milionów południowokoreańskich wonów', '8 milionów jenów japońskich', '8 juanów', 'szekli', 'dirhamów', 'dinarów', 'riali', 'lir', 'lirów', '8 koron szwedzkich', '8 franków', 'forintów', 'hrywien', 'bitcoin'],
      fine: ['złoty kolor', 'złota rączka', 'iPhone 15 złoty', 'Juan', 'korona', 'frankofon', 'liryka', 'realny', 'randka', 'jenot', 'wonny', 'rupieciarnia', 'europejski'],
    },
    es: {
      bad: ['dólares', 'dólar', 'euros', 'ocho millones de pesos', '8 millones de pesos mexicanos', 'dos mil pesos', '8 libras', 'libras esterlinas', 'yuanes', 'yuan', 'ocho millones de wones', '8 millones de wones surcoreanos', '8 millones de yenes', 'yenes', 'bahts', 'baht', 'rublos', 'rupias', 'ringgits', 'zlotys', 'liras turcas', 'shekels', 'dírhams', 'dinares', 'riyales', '8 reales', '8 francos', 'francos suizos', 'céntimos', 'centavos', 'bitcoin', '8 millones de soles', 'bolívares'],
      fine: ['peso: 97 kg', '97 kg de peso', 'piso 3', 'Franco', 'reales', 'casas reales', 'Real Madrid', 'corona', 'libre', 'libra', 'soles', 'soleado', 'riel', 'europeo', 'Juan', 'wonder'],
    },
    tr: {
      bad: ['lira', 'liralık', 'liraya', 'TL', 'dolar', 'dolarlık', 'avro', 'avroya', 'euro', 'euroluk', 'sterlin', 'ruble', 'rupi', 'ringgit', 'peso', 'dirhem', 'dinar', 'riyal', 'şekel', 'iki milyon won', '8 milyon Kore wonu', '8 milyon yen', '8 milyon Japon yeni', 'sekiz milyon baht', '8 frank', '8 İsviçre frangı', '8 kron', 'kuruş', 'manat', 'bitcoin'],
      fine: ['uzun yen', 'yeni daire', '2 yeni yatak', 'bol baht', 'kronik', 'frankofon', 'Real Madrid', 'kipli', 'avrupa tarzı'],
    },
    lo: {
      bad: ['ກີບ', 'ເງິນກີບ', 'ໂດລາ', 'ດອນລາ', 'ສອງລ້ານບາດ', '8 ລ້ານ ບາດ', 'ບາດໄທ', 'ເງິນບາດ', 'ສອງລ້ານວອນ', '8 ລ້ານ ເຢນ', 'ເງິນຢວນ', 'ຫຍວນ', 'ເອີໂຣ', 'ຢູໂຣ', 'ຣູເບີນ', 'ຣູປີ', 'ຣິງກິດ', 'USDT'],
      fine: ['ບາດແຜນ້ອຍ', 'ຢູໂຣບ', 'ເຢັນ', 'ວອນຂໍ', 'ນະຄອນ'],
    },
    ta: {
      bad: ['ரூபாய்', 'ரூபாயில்', 'ரூபா', 'ரூ. 500', 'டாலர்', 'டாலர்கள்', 'அமெரிக்கடாலர்', 'டொலர்', 'யூரோ', 'யூரோவில்', 'இரண்டு மில்லியன் வோன்', '8 மில்லியன் கொரிய வோன்', '8 மில்லியன் யென்', 'எட்டு மில்லியன் ஜப்பானிய யென்', 'யுவான்', '8 மில்லியன் பாட்', 'பவுண்டுகள்', 'ரிங்கிட்', 'திர்ஹம்', 'தினார்', 'ரியால்', 'ரியால்கள்', 'லிரா', 'ரூபிள்'],
      fine: ['ரூம்', 'யென் ஹோவா', 'பாட்டு', 'ஐரோப்பிய', 'யூரோப்', 'ரியல் எஸ்டேட்'],
    },
    my: {
      bad: ['ကျပ်ငွေ', '၈ သန်း ကျပ်', 'ကျပ် ၈ သန်း', 'မြန်မာကျပ်', 'ဒေါ်လာ', 'ဒေါ်လာစျေး', '၈ သန်း ဘတ်', 'ဘတ်ငွေ', 'ထိုင်းဘတ်', '၈ သန်း ဝမ်', 'ကိုရီးယားဝမ်', '၈ သန်း ယန်း', 'ဂျပန်ယန်း', 'ယွမ်', 'ယူရို', 'ရူပီး', 'ရင်းဂစ်', 'စတာလင်ပေါင်', '၈ ပေါင်', 'ဒါဟမ်'],
      fine: ['ဘတ်စ်ကား', 'ဘတ်ဂျက်', 'ကျစ်ကျစ်လျစ်လျစ်', 'ကျဉ်းကျပ်', 'ဝမ်းသာ', 'ပေါင်မုန့်', 'ပေါင်း'],
    },
    ar: {
      bad: ['مليوني ريال', 'مليونين ريال', 'مليونا ريال', 'ألفي ريال', 'ألفا ريال', '8 ملايين من الريالات', 'ريالات', 'الريالات', 'بالريال', 'ريالين', 'ريال سعودي', 'مليوني وون', 'مليونين وون كوري', '8 ملايين من الوون', 'مليوني ين', '8 ملايين ين ياباني', 'دولار', 'دولارات', 'بالدولار', 'دولارين', 'يورو', 'باليورو', 'دينار', 'دنانير', 'دينارين', 'بالدينار', 'درهم', 'دراهم', 'درهمين', 'والدراهم', 'جنيه', 'جنيهات', 'جنيهين', 'ليرة', 'ليرات', 'ليرتين', 'روبل', 'روبلات', 'روبية', 'روبيات', 'روبيتين', 'رينغيت', 'مليوني بات', '8 ملايين بات تايلاندي', 'يوان', 'اليوان', 'شيكل', 'بالشيكل', 'شواكل', 'فرنك', 'فرنكات', 'بيزو', 'زلوتي', 'مليوني كيب', 'بيتكوين'],
      fine: ['ريال مدريد', 'مونتريال', 'إمبيريال', 'ين هوا', 'بات في الفندق', 'باهت', 'أوروبا', 'روبيان', 'روبي', 'كرسي', 'فندق', 'وونغ'],
    },
    he: {
      bad: ['שקל', 'שקלים', 'בשקלים', 'ש"ח', 'ש״ח', 'דולר', 'דולרים', 'בדולרים', 'אירו', 'באירו', 'יורו', 'שני מיליון וון', '8 מיליון וון קוריאני', '8 מיליון ין', 'מיליוני ין יפני', 'יואן', 'שני מיליון באט', 'באהט', 'רובל', 'רובלים', 'רופי', 'רופיות', 'רינגיט', 'לירה', 'לירות', 'לירות שטרלינג', 'דירהם', 'דירהמים', 'דינרים', '8 דינר', '8 ריאל', 'שני מיליון ריאל', 'פרנקים', 'זלוטי', '8 מיליון פזו', 'ביטקוין'],
      fine: ['משקל', 'במשקל', 'אירוע', 'אירוח', 'אירופה', 'יין', 'וואן', 'ריאלי', 'ריאל מדריד', 'פרנק', 'קרונות', 'שקלול'],
    },
  }
  describe.each(Object.entries(MONEY) as [NewListingLang, { bad: string[]; fine: string[] }][])('%s: a currency the source does not name', (lang, w) => {
    const carried = (word: string) => refusal(SRC, `${word}, ${CASES[lang].ok[0]}`, lang)
    it('is refused in every form', () => {
      // A number the source does not have is refused before its currency is looked at: that is a refusal too.
      expect(w.bad.filter((x) => !/^a (?:currency|number)/.test(carried(x) ?? ''))).toEqual([])
    })
    it('…also with no number written in digits beside it', () => {
      expect(w.bad.filter((x) => !/\d|[०-९၀-၉]/.test(x) && carried(x) !== 'a currency its source does not have')).toEqual([])
    })
    it('words that only look like one pass', () => {
      expect(w.fine.filter((x) => carried(x) !== null)).toEqual([])
    })
  })

  it('a currency the source names may be named in the translation', () => {
    expect(refusal('Giá 500 đô la/tháng', 'Precio: 500 dólares al mes', 'es')).toBeNull()
    expect(refusal('Rent $500/month', 'Miete 500 Dollar im Monat', 'de')).toBeNull()
    expect(refusal('월세 500달러', 'Aylık kira 500 dolar', 'tr')).toBeNull()
    expect(refusal('Lương 3 triệu won', 'راتب 3 ملايين وون', 'ar')).toBeNull()
  })

  /** ⛔ Each word ALONE in an otherwise faithful translation: a list that holds two of them hides a gap (review, 2026-12-02: "סיוע בוויזה ואשרה"). */
  const STAY: Record<NewListingLang, { visa: string[]; permit: string[]; fine: string[] }> = {
    'zh-Hant': {
      visa: ['簽證', '簽証', '落地簽', '免簽', '代辦簽', '工作簽', '旅遊簽', '電子簽'],
      permit: ['居留證', '居留許可', '永久居留', '永居', '移民', '暫住證', '入境許可', '永久居民'],
      fine: ['簽約', '可簽一年約', '免簽約金', '電子簽約', '電子簽名', '續簽一年', '居住環境佳', '可立即入住', '標籤', '移動空調'],
    },
    fil: {
      visa: ['visa', 'visas', 'e-visa', 'visang panturista', 'magpa-visa'],
      permit: ['imigrasyon', 'immigration', 'residence permit', 'permiso sa paninirahan', 'permanenteng paninirahan', 'permanent residence'],
      fine: ['mabisa', 'residensyal', 'mga residente', 'lugar ng paninirahan', 'improvisado', 'visual', 'bisita', 'bisa'],
    },
    id: {
      visa: ['visa', 'visanya', 'bervisa', 'e-visa'],
      permit: ['izin tinggal', 'imigrasi', 'keimigrasian', 'KITAS', 'KITAP', 'residence permit', 'penduduk tetap'],
      fine: ['bisa', 'visual', 'revisi', 'siap tinggal', 'tempat tinggal', 'migrasi data', 'televisi', 'supervisi'],
    },
    de: {
      visa: ['Visum', 'Visums', 'Visa', 'Visen', 'Touristenvisum', 'Arbeitsvisum', 'Einreisevisum', 'Touristenvisa', 'Arbeitsvisen', 'E-Visum', 'E-Visa', 'Visumantrag', 'Visaservice', 'visafrei', 'visumfrei'],
      permit: ['Aufenthaltserlaubnis', 'Aufenthaltsgenehmigung', 'Aufenthaltstitel', 'Niederlassungserlaubnis', 'Einwanderung', 'Auswandern', 'Immigration', 'Einreisegenehmigung', 'Ausländerbehörde', 'Daueraufenthalt', 'unbefristeter Aufenthalt'],
      fine: ['Visualisierung', 'Revision', 'Provision', 'Provisionsfrei', 'Devisen', 'Visagistin', 'Visitenkarte', 'Visier', 'Television', 'Supervision', 'Improvisation', 'Aufenthaltsraum', 'Wanderung', 'Weinwanderung', 'Wanderer', 'vis-à-vis', 'Markisen', 'angenehmer Aufenthalt'],
    },
    pl: {
      visa: ['wiza', 'wizy', 'wizę', 'wizą', 'wiz', 'wizowe', 'e-wiza', 'bezwizowy', 'visa'],
      permit: ['karta pobytu', 'kartę stałego pobytu', 'zezwolenie na pobyt', 'pozwolenie na pobyt', 'legalizacja pobytu', 'imigracja', 'imigracyjne', 'emigracja', 'pobyt stały', 'pobytu stałego'],
      fine: ['wizyta', 'wizytówka', 'wizja', 'rewizja', 'telewizor', 'telewizja', 'prowizja', 'bez prowizji', 'improwizacja', 'wizualny', 'wizjer', 'dewizy', 'miły pobyt', 'rezydencja', 'migracja danych'],
    },
    es: {
      visa: ['visa', 'visas', 'visado', 'visados', 'visada', 'visación', 'e-visa'],
      permit: ['permiso de residencia', 'tarjeta de residencia', 'trámites de residencia', 'inmigración', 'inmigrantes', 'extranjería', 'trámites migratorios', 'residencia permanente', 'residentes permanentes'],
      fine: ['visita', 'visitas', 'revisado', 'recién revisada', 'supervisado', 'televisor', 'avisar', 'aviso', 'divisas', 'improvisado', 'residencia privada', 'residencial', 'visualización', 'división'],
    },
    tr: {
      visa: ['vize', 'VİZE', 'vizesi', 'vizeler', 'vizeniz', 'vizemiz', 'vizem', 'vizesiz', 'vizeye', 'e-vize', 'evize', 'visa'],
      permit: ['oturma izni', 'oturum izni', 'ikamet izni', 'ikamet tezkeresi', 'göçmenlik', 'göç idaresi', 'kalıcı oturum', 'daimi ikamet'],
      fine: ['vizyon', 'vizite', 'vizon', 'televizyon', 'revizyon', 'oturma odası', 'oturma grubu', 'provizyon', 'ikamet eden', 'vizör'],
    },
    lo: {
      visa: ['ວີຊາ', 'ວີຊ່າ', 'ວີຊາທ່ອງທ່ຽວ'],
      permit: ['ໃບອະນຸຍາດພັກເຊົາ', 'ໃບອະນຸຍາດຢູ່ອາໄສ', 'ບັດພັກເຊົາ', 'ກວດຄົນເຂົ້າເມືອງ', 'ຢູ່ອາໄສຖາວອນ'],
      fine: ['ວິຊາ', 'ວິຊາຄະນິດສາດ', 'ທີ່ພັກເຊົາ', 'ທີ່ຢູ່ອາໄສ', 'ໃບອະນຸຍາດຂັບຂີ່', 'ວີດີໂອ'],
    },
    ta: {
      visa: ['விசா', 'விசாவை', 'விசாவின்', 'விசாவிற்கு', 'விசாவோடு', 'விசாக்கள்', 'விசாப் பெற', 'இ-விசா', 'சுற்றுலாவிசா', 'வீசா'],
      permit: ['குடியிருப்பு அனுமதி', 'வதிவிட அனுமதி', 'குடியேற்றம்', 'குடிவரவு', 'நிரந்தர குடியிருப்பு'],
      fine: ['விசாலமான', 'விசாரணை', 'விசாகப்பட்டினம்', 'குடியிருப்பு', 'உடனே குடியேறலாம்', 'வீசாது'],
    },
    my: {
      visa: ['ဗီဇာ', 'ဗီဇာလျှောက်', 'ပြည်ဝင်ခွင့်'],
      permit: ['နေထိုင်ခွင့်ပါမစ်', 'ယာယီနေထိုင်ခွင့်', 'လူဝင်မှုကြီးကြပ်ရေး', 'လဝက', 'အမြဲတမ်းနေထိုင်ခွင့်'],
      fine: ['ဗီဒီယို', 'ဗီရို', 'နေထိုင်ရန်', 'နေထိုင်ခွင့်ရှိ'],
    },
    ar: {
      visa: ['تأشيرة', 'تاشيرة', 'التأشيرات', 'تأشيرتك', 'تأشيراتكم', 'وبالتأشيرة', 'فيزا', 'الفيزا', 'للفيزا', 'بالفيزا', 'وبالفيزا', 'فيزتك', 'فيزات'],
      permit: ['تصريح إقامة', 'بطاقة الإقامة', 'رخصة اقامة', 'الهجرة', 'هجرة', 'الإقامة الدائمة', 'إقامة دائمة'],
      fine: ['فيزياء', 'الفيزياء', 'فيزيائي', 'مهجورة', 'الحجرة', 'إقامة مريحة', 'إقامتك', 'مؤشر'],
    },
    he: {
      visa: ['ויזה', 'הויזה', 'וויזה', 'הוויזה', 'בוויזה', 'לוויזה', 'מוויזה', 'שוויזה', 'כוויזה', 'מהוויזה', 'ויזות', 'לוויזות', 'ויזת', 'וויזת', 'אשרה', 'האשרה', 'באשרה', 'ואשרה', 'מהאשרה', 'אשרת', 'אשרות'],
      permit: ['אישור שהייה', 'היתר שהייה', 'תושבות', 'הגירה', 'ההגירה', 'להגירה', 'תושבות קבע'],
      fine: ['טלוויזיה', 'הטלוויזיה', 'רוויזיה', 'ויזואלי', 'מאשרת', 'מאשרות', 'אושרה', 'אישור', 'תושבי', 'שהייה נעימה', 'כאשר'],
    },
  }
  const WORDING = 'visa, itinerary or PayPal wording its source does not have'
  describe.each(Object.entries(STAY) as [NewListingLang, (typeof STAY)['de']][])('%s: visa, residence permit and immigration, each word alone', (lang, w) => {
    const carried = (word: string, src = SRC) => refusal(src, `${CASES[lang].ok[0]}, ${word}`, lang)
    it('is refused in every form', () => {
      expect([...w.visa, ...w.permit].filter((x) => carried(x) !== WORDING)).toEqual([])
    })
    it('words that only look like one pass', () => {
      expect(w.fine.filter((x) => carried(x) !== null)).toEqual([])
    })
    it('a source that speaks of visas, or of permits, may be translated with them', () => {
      expect(w.visa.filter((x) => carried(x, `${SRC}, hỗ trợ visa`) !== null)).toEqual([])
      for (const src of ['thẻ tạm trú', 'TRC', 'xuất nhập cảnh', 'residence permit']) expect(w.permit.filter((x) => carried(x, `${SRC}, ${src}`) !== null), src).toEqual([])
    })
    it('⛔ a source that only registers a tenant with the police may say so, and never a permit, permanent residence or immigration', () => {
      for (const src of ['hỗ trợ đăng ký tạm trú', 'khai báo tạm trú cho khách', 'temporary residence registration', 'police registration of tenants']) {
        expect(REGISTER[lang].filter((x) => carried(x, `${SRC}, ${src}`) !== null), src).toEqual([])
        expect([...w.permit, 'residence permit', 'permanent residence', 'immigration'].filter((x) => carried(x, `${SRC}, ${src}`) !== WORDING), src).toEqual([])
      }
      expect(REGISTER[lang].filter((x) => carried(x) !== WORDING)).toEqual([]) // …and one that does not, not even that
    })
  })

  it('a source with visa wording may be translated with it, and the card brand is never visa wording', () => {
    expect(refusal('Hỗ trợ visa cho giáo viên', 'Wsparcie wizowe dla nauczycieli', 'pl')).toBeNull()
    expect(refusal('Hỗ trợ visa cho giáo viên', 'دعم التأشيرة للمعلمين', 'ar')).toBeNull()
    expect(refusal('Nhận thẻ Visa', 'نقبل بطاقة فيزا', 'ar')).toBeNull()
    expect(refusal('Nhận thẻ Visa', 'מקבלים כרטיס ויזה', 'he')).toBeNull()
  })

  /** Seen live on 2 December 2026 (Reach's guides): asked for Traditional Chinese, Haiku answered in Vietnamese, and it passed. */
  describe('an answer in another language is refused', () => {
    const TITLE_EN = 'Two-bedroom apartment for rent near Ben Thanh market'
    const TITLE_VI = 'Cho Thuê Căn Hộ 2 Phòng Ngủ Gần Chợ Bến Thành'
    const TEXT_EN = 'Spacious apartment for rent in District 7. Fully furnished, with a view of the river. The price is 8 million per month and water is included.'
    const TEXT_VI = 'Căn hộ rộng rãi cho thuê tại Quận 7. Đầy đủ nội thất, có view sông. Giá 8 triệu một tháng và đã gồm tiền nước.'

    it('⛔ Vietnamese for every one of the twelve, from an English or a Vietnamese source, title or description', () => {
      for (const l of NEW_LISTING_LANGS) {
        const why = NEW_LATIN.has(l) ? 'still Vietnamese' : 'not in the target script'
        for (const [src, v] of [[TITLE_EN, TITLE_VI], [TEXT_EN, TEXT_VI], [TEXT_VI, 'Căn hộ cho thuê, rộng rãi, tại Quận 7, đầy đủ nội thất, giá 8 triệu một tháng'], ['Motorbike for sale, good condition', 'bán xe máy, còn mới']]) expect(refusal(src, v, l), `${l}: ${v}`).toBe(why)
      }
    })
    it('⛔ English for every one of the twelve, from a Vietnamese source or reworded from an English one', () => {
      for (const l of NEW_LISTING_LANGS) {
        const why = NEW_LATIN.has(l) ? 'returned untranslated' : 'not in the target script'
        for (const [src, v] of [[TITLE_VI, TITLE_EN], [TEXT_VI, TEXT_EN], [TEXT_EN, 'A spacious apartment is available for rent in District 7, fully furnished with a river view, 8 million a month.'], ['English teacher, TEFL, 6 years in Saigon', 'English teacher, TEFL']]) expect(refusal(src, v, l), `${l}: ${v}`).toBe(why)
      }
    })
    it('Vietnamese typed without its marks, and two answers swapped', () => {
      for (const l of NEW_LATIN) expect(refusal(TEXT_VI, 'Cho thue nha phong dep gan cho, moi, day du noi that, 8 trieu', l as NewListingLang), l).toBe('still Vietnamese')
      expect(refusal(TEXT_VI, 'Przestronne mieszkanie na wynajem w District 7, w pełni umeblowane, z widokiem na rzekę', 'de')).toBe('not the target language')
      expect(refusal(TEXT_VI, 'Geräumige Wohnung zu vermieten in District 7, mit Blick auf den Fluss', 'es')).toBe('not the target language')
      expect(refusal(TEXT_VI, '第七郡寬敞公寓出租，全套家具，河景，每月租金8，含水費，近市場', 'pl')).toBe('not in the target script')
    })
    it('Simplified for Traditional is refused, and the reverse; a character both write says nothing', () => {
      expect(refusal(TEXT_VI, '第七郡宽敞公寓出租，家具齐全，河景，每月800万越南盾', 'zh-Hant')).toBe('not in the target script')
      expect(refusal(TITLE_VI, '两房公寓出租', 'zh-Hant')).toBe('not in the target script')
      expect(refusal(TEXT_VI, '第七郡寬敞公寓出租，家具齊全，河景，每月800萬越南盾', 'zh-Hans')).toBe('not in the target script')
      for (const l of ['zh-Hans', 'zh-Hant'] as const) expect(refusal('Căn hộ cho thuê', '公寓出租', l)).toBeNull()
      expect(refusal(TEXT_VI, '第七郡寬敞公寓出租，家具齊全，河景，每月800萬越南盾', 'zh-Hant')).toBeNull()
      expect(refusal(TEXT_VI, '第七郡宽敞公寓出租，家具齐全，河景，每月800万越南盾', 'zh-Hans')).toBeNull()
      // A shop's own Chinese name, kept from the source, is not the translation's script; a Simplified SOURCE sent back is.
      expect(refusal('Nhà hàng 龙凤饭馆 tuyển nhân viên', '龙凤饭馆餐廳徵員工', 'zh-Hant')).toBeNull()
      // Level 1 of Big5 runs to row C6: 廳, 灣, 觀 are Traditional, and 矗, which both sets have, is neither.
      expect(refusal('Phòng khách view vịnh', '客廳海灣景觀', 'zh-Hans')).toBe('not in the target script')
      expect(refusal('Tòa nhà cao', '矗立', 'zh-Hant')).toBeNull()
      expect(refusal('龙凤饭馆招聘员工', '龙凤饭馆招聘员工', 'zh-Hant')).toBe('not in the target script')
    })
    it('⛔ a good translation full of Vietnamese names, streets and "Quận 7" passes', () => {
      const src = 'Cho thuê căn hộ Quận 7, đường Nguyễn Thị Thập, gần chợ Tân Mỹ, gặp cô Lương Thị Của'
      const good: Record<string, string> = {
        de: 'Wohnung in Quận 7 zu vermieten, Đường Nguyễn Thị Thập, nahe Chợ Tân Mỹ, Kontakt: Frau Lương Thị Của',
        pl: 'Mieszkanie na wynajem, Quận 7, ul. Nguyễn Thị Thập, blisko Chợ Tân Mỹ, pani Lương Thị Của',
        es: 'Piso en alquiler en Quận 7, calle Nguyễn Thị Thập, cerca de Chợ Tân Mỹ, Sra. Lương Thị Của',
        tr: 'Quận 7, Nguyễn Thị Thập caddesinde kiralık daire, Chợ Tân Mỹ yakını, Lương Thị Của Hanım',
        fil: 'Paupahang apartment sa Quận 7, kalye Nguyễn Thị Thập, malapit sa Chợ Tân Mỹ, hanapin si Lương Thị Của',
        id: 'Disewakan apartemen di Quận 7, Jalan Nguyễn Thị Thập, dekat Chợ Tân Mỹ, hubungi Ibu Lương Thị Của',
      }
      for (const [l, v] of Object.entries(good)) expect(refusal(src, v, l as NewListingLang), l).toBeNull()
      // Titles that are names and one or two words of the language.
      for (const [l, v] of [['de', 'Englischlehrerin Nguyễn Thị Hồng'], ['es', 'Profesora de inglés Nguyễn Thị Hồng'], ['tr', 'İngilizce öğretmeni Nguyễn Thị Hồng'], ['pl', 'Nauczycielka angielskiego Nguyễn Thị Hồng'], ['id', 'Guru bahasa Inggris Nguyễn Thị Hồng'], ['fil', 'Guro ng Ingles na si Nguyễn Thị Hồng']] as const) {
        expect(refusal('English teacher Nguyễn Thị Hồng', v, l), l).toBeNull()
      }
    })
    it('a good translation with English names and loanwords in it passes', () => {
      expect(refusal('Căn hộ The Sun Avenue, full nội thất', 'Wohnung The Sun Avenue, voll möbliert', 'de')).toBeNull()
      expect(refusal('Căn hộ cho thuê tại The Manor Central Park', 'Mieszkanie na wynajem, The Manor Central Park', 'pl')).toBeNull()
      expect(refusal('Cho thuê căn hộ, full nội thất, máy giặt', 'Paupahang apartment, fully furnished, may aircon at washing machine, 2 bedroom', 'fil')).toBeNull()
      expect(refusal('Căn hộ cho thuê The River House', 'Apartamento en alquiler The River House', 'es')).toBeNull()
      expect(refusal('Cho thuê căn hộ, full nội thất', 'For rent: 2 bedroom condo, fully furnished, malapit sa Lotte', 'fil')).toBeNull()
      expect(refusal('English teacher at Đại học Khoa học Xã hội và Nhân văn', 'Englischlehrer an der Đại học Khoa học Xã hội và Nhân văn', 'de')).toBeNull()
      expect(refusal('iPhone 15 Pro Max 256GB', 'iPhone 15 Pro Max 256GB', 'id')).toBeNull()
      expect(refusal('Honda Vision 2022, like new', 'Honda Vision 2022, wie neu', 'de')).toBeNull()
    })
  })

  /** ⛔ Review 4 (2026-12-02): a form the list did not know was read as a bare number, so 8 billion passed for 8 million. */
  describe('a price keeps its scale in any form of its word', () => {
    const BIG: Record<NewListingLang, string[]> = {
      'zh-Hant': ['8百億', '8千億', '8多億', '8 十億'], fil: ['8 bilyones', '8 na bilyong', '8 libong milyon', '8-bilyong'], id: ['8 miliaran', '8 milyaran', '8 ribu juta', '8 biliun', '8 mld'],
      de: ['8 Milliardenprojekt', '8-Milliarden-Wohnung', '8 Tausend Millionen', '8 Tsd. Mio.', '8 milyar', '8 mld'], pl: ['8 miliardowy', '8-miliardowy', '8 tys. milionów', '8 tysiecy', '8 mrd'],
      es: ['8 miles de millones', '8 mil millones', '8 millardos', '8 miles', '8 billion', '8 mrd'], tr: ['8 milyarlık', '8 milyardan başlayan', '8 milyar’dan', '8 bin milyon', '8 binlik', '8  milyar'],
      lo: ['8 ພັນລ້ານ', '8 ແສນລ້ານ', '8 ພັນ ລ້ານ', '8 ล้าน'], ta: ['8 பில்லியனுக்கு', '8 லட்சம் கோடி', '8 ஆயிரத்திற்கு', '8 ล้าน'], my: ['၈ ဘီလီယံ', '၈ ထောင်သန်း', 'ဘီလီယံ ၈', 'ဘီလီယံပေါင်း ၈', '8 ล้าน'],
      ar: ['8 بلايين', '8 بليونات', '8 مليارًا', '8 ألف مليون', '8 آلاف مليون', '8 تريليون'], he: ['8 מיליארדים', '8 מיליארדי', '8 אלף מיליון', '8 ביליון'],
    }
    const GOOD: Record<NewListingLang, string[]> = {
      'zh-Hant': ['1億5千萬', '1.5億', '15000萬', '150百萬', '一共 150,000,000'], fil: ['150 milyong', '150 na milyon', '150-milyong'], id: ['150 jutaan', '150 jt'],
      de: ['150 Mio.', '150-Millionen-Wohnung', '150\u2011Millionen-Wohnung'], pl: ['150 milionami', '150-milionowe', '150 mln'], es: ['150 millones', '150 millon'],
      tr: ['150 milyonluk', '150 milyondan başlayan', '150 milyon’dan'], lo: ['150 ລ້ານ', '1 ຮ້ອຍລ້ານ 50 ລ້ານ'], ta: ['150 மில்லியனுக்கு', '15 கோடியில்', '1 கோடியே 1400 லட்சம்'], my: ['၁၅၀ သန်း', 'သန်း ၁၅၀', 'သန်းပေါင်း ၁၅၀'],
      ar: ['150 مليونًا', '150 مليونا'], he: ['150 מיליונים', '150 מליון'],
    }
    it.each(NEW_LISTING_LANGS)('%s', (lang) => {
      const carried = (price: string) => refusal(SRC, `${CASES[lang].ok[0]}; ${price}`, lang)
      expect(BIG[lang].filter((x) => carried(x) !== 'a number its source does not have')).toEqual([])
      expect(GOOD[lang].filter((x) => carried(x) !== null)).toEqual([])
    })
    it('a word that only begins like one is no scale', () => {
      for (const [l, v] of [['tr', '7 bina'], ['tr', '2 binek araç'], ['es', '2 billares'], ['es', '3 millas'], ['ar', 'المبنى 7 الفندق'], ['ar', 'الحي 7 الافتتاح'], ['he', '2 אלפא'], ['de', '2 Milchkannen'], ['id', '7 milik'], ['my', '7 မီလီမီတာ']] as const) expect(refusal(SRC, `${CASES[l].ok[0]}; ${v}`, l), v).toBeNull()
    })
  })

  it('⛔ resettlement housing is not immigration, and registering a vehicle or staying somewhere is not registering a tenant (review 4)', () => {
    for (const src of ['Bán đất tái định cư', 'Nhà TÁI  ĐỊNH CƯ', 'xin báo trc 1 ngày']) for (const v of ['zezwolenie na pobyt', 'immigration', 'meldunek']) expect(refusal(`${SRC}, ${src}`, `${CASES.pl.ok[0]}, ${v}`, 'pl'), `${src}: ${v}`).toBe(WORDING)
    for (const src of ['Motosikal, pendaftaran lengkap', 'Мотоцикл, регистрация есть', 'dịch vụ lưu trú']) expect(refusal(`${SRC}, ${src}`, `${CASES.pl.ok[0]}, meldunek`, 'pl'), src).toBe(WORDING)
    for (const src of ['pendaftaran tempat tinggal', 'временная регистрация', 'регистрация по месту пребывания', 'khai báo lưu trú', 'đăng ký cư trú']) expect(refusal(`${SRC}, ${src}`, `${CASES.pl.ok[0]}, meldunek`, 'pl'), src).toBeNull()
    expect(refusal(`${SRC}, tư vấn định cư`, `${CASES.pl.ok[0]}, imigracja`, 'pl')).toBeNull()
  })

  /** A listing written in one of the twelve: its own text IS its row, written once, or it is asked for and refused every day (review 4). */
  describe('a source already in the language is accepted as it is, and no other text is', () => {
    const OWN: Record<NewListingLang, string[]> = {
      'zh-Hant': ['第七郡兩房公寓出租，家具齊全，近樂天超市，月租2千萬越南盾，押金1百億', '出租公寓'], fil: ['Paupahang apartment sa District 7, malapit sa Lotte, 8 milyong dong kada buwan, deposito 150 milyon'],
      id: ['Disewakan apartemen 2 kamar tidur di Quan 7, lengkap, dekat Lotte, 8 jutaan per bulan, deposit 2 miliar'], de: ['Wohnung zu vermieten in der Nguyễn Thị Thập, voll möbliert, 8 Millionen Dong im Monat, Kaution 150 Millionen'],
      pl: ['Mieszkanie na wynajem, blisko Lotte, 2 sypialnie, 8 milionów dongów miesięcznie, kaucja 150 mln'], es: ['Alquiler de piso en el distrito 7, cerca de Lotte, 8 millones de dongs al mes, depósito de 150 mil millones'],
      tr: ['Kiralık daire, 2 oda, Lotte yakını, tam eşyalı, aylık 8 milyon dong, depozito 150 milyon'], lo: ['ໃຫ້ເຊົ່າອາພາດເມັນ 2 ຫ້ອງນອນ, 150 ລ້ານດົງ'], ta: ['வாடகைக்கு வீடு, மாதம் 150 லட்சம் டாங்'],
      my: ['တိုက်ခန်းငှားမည်၊ တစ်လ 150 သိန်း ဒေါင်'], ar: ['شقة للإيجار قرب لوتي، 150 مليون دونغ شهريا'], he: ['דירה להשכרה ליד לוטה, 150 מיליון דונג לחודש'],
    }
    it.each(NEW_LISTING_LANGS)('%s', (lang) => {
      for (const t of OWN[lang]) expect(refusal(t, t, lang), t).toBeNull()
      // …with other punctuation, and translated into another of the twelve with its price.
      expect(refusal(OWN[lang][0], OWN[lang][0].replace(/[,，،၊]/, ' -'), lang)).toBeNull()
      expect(refusal(OWN[lang][0], OWN[lang][0].replace(/[789]|150|2/, '555'), lang)).not.toBeNull()
      for (const other of NEW_LATIN) if (other !== lang) expect(refusal(OWN[lang][0], OWN[lang][0], other as NewListingLang), other).not.toBeNull()
    })
    it('its price, in its own words, is known to the other languages', () => {
      expect(refusal(OWN.de[0], 'Mieszkanie na wynajem, Nguyễn Thị Thập, w pełni umeblowane, 8 mln dongów miesięcznie, kaucja 150 mln', 'pl')).toBeNull()
      expect(refusal(OWN.de[0], 'Mieszkanie na wynajem, Nguyễn Thị Thập, w pełni umeblowane, 8 mld dongów miesięcznie', 'pl')).not.toBeNull()
    })
    it('Vietnamese without its marks, English, French and Simplified Chinese are none of them', () => {
      for (const [l, t] of [['es', 'can ho cao cap de o la dep nhat khu vuc'], ['es', 'Appartement à louer dans la résidence, près de la mer, pour un mois, les charges en plus'], ['de', 'Apartment for rent in District 7, near the school and the park'], ['id', 'Cho thuê căn hộ dan di, full nội thất, gần chợ']] as const) expect(refusal(t, t, l), t).not.toBeNull()
      expect(refusal('两房公寓出租，家具齐全，近乐天超市', '两房公寓出租，家具齐全，近乐天超市', 'zh-Hant')).toBe('not in the target script')
    })
  })

  it('a code is money in capitals or right beside an amount; a place, a street and everyday words are not (review 4)', () => {
    const fine: [NewListingLang, string[]][] = [
      ['de', ['Dak Lak', 'in Dak Lak 5 km', 'DAK LAK', 'ĐẮK LẮK', 'ĐẮK LAK', 'Motorrad Euro 4']], ['id', ['di Dak Lak', 'kopi Dak Lak']], ['tr', ['Nguyễn Thị Thập Cad.', '3. Cad. 12', 'Le Loi Cad. 7']], ['pl', ['cena taka jak wyżej']], ['fil', ['manatiling bukas', 'try mo na', 'pen at papel']],
      ['zh-Hant', ['2塊電池', '3塊硬碟', '兩塊地墊']], ['lo', ['ເກີບ', 'ເກີບກີລາ']], ['ar', ['يوم الاثنين', 'ثلاثين دقيقة', 'العشرين']], ['he', ['השאירו הודעה', 'תשאירו']], ['ta', ['உறுதிப்படுத்தினார்', 'பேட்டரியால்']], ['tr', ['süresi dolarsa']], ['my', ['အကျပ်ငွေ']],
    ]
    const src = `${SRC}, xe Euro 4`
    for (const [l, vs] of fine) for (const v of vs) expect(refusal(src, `${CASES[l].ok[0]}; ${v}`, l), `${l}: ${v}`).toBeNull()
    const bad: [NewListingLang, string[]][] = [
      ['de', ['LAK', '8 Millionen lak', '8 Millionen lak.', '(TRY)', '500 thb', 'thb 500', 'Usd 500', '8 Mio. Usd', 'MYR', '8 try', 'PLN', '8 pln']], ['tr', ['CAD', '8 milyon cad', '8 TRY']], ['pl', ['8 mln taka', 'usd 500', 'IDR']], ['fil', ['8 milyong manat', '8 pen']],
      ['zh-Hant', ['8萬塊', '8塊錢', '800塊一個月', '8塊/月', '8百萬塊越']], ['lo', ['ກີບ']], ['ar', ['8 ين', 'ثلاثين ين']], ['he', ['באירו', 'האירו']],
    ]
    for (const [l, vs] of bad) for (const v of vs) expect(`${refusal(SRC, `${CASES[l].ok[0]}; ${v}`, l)}`, `${l}: ${v}`).toMatch(/^a (?:currency|number)/)
  })

  it('a messenger in the language\'s letters is a contact: the source\'s own passes, another is refused', () => {
    expect(refusal('Liên hệ Zalo 0901234567', 'للتواصل زالو: 0901234567', 'ar')).toBeNull()
    expect(refusal('Liên hệ 0901234567', 'للتواصل واتساب: johnny99', 'ar')).toBe('a contact its source does not have')
    expect(refusal('Liên hệ 0901234567', 'צרו קשר בטלגרם: johnny99', 'he')).toBe('a contact its source does not have')
  })

  it('a direction mark is taken out, one that reorders text is refused; Lao and Burmese break marks are taken out', () => {
    const ar = 'شقة للإيجار، ‎8‏ ملايين دونغ'
    expect(refusal(SRC, ar, 'ar')).toBeNull()
    expect(tidied(ar, 'ar')).toBe('شقة للإيجار، 8 ملايين دونغ')
    expect(refusal(SRC, 'شقة للإيجار، ‮8‬ ملايين دونغ', 'ar')).toBe('invisible characters')
    expect(refusal(SRC, 'ອາພາດ​ເມັນ 8 ລ້ານດົງ', 'lo')).toBeNull()
    expect(tidied('ອາພາດ​ເມັນ', 'lo')).toBe('ອາພາດເມັນ')
    expect(refusal(SRC, 'Wohnung, 8‎ Millionen Dong', 'de')).toBe('invisible characters')
  })
})
