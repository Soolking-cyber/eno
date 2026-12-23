import type { Language } from './langs'

// Curated glossary for short, ambiguous UI terms that machine translation gets
// wrong out of context (e.g. the bare verb "Post" → 後 "after", "Property" → ru
// "Свойства" object-attributes instead of real estate). Checked by tr() AND
// useTr()/<Tr> before the MT cache. Entries are PARTIAL — any language not listed
// falls through to machine translation. Values are native-marketplace-reviewed
// (2026-07-06 i18n audit, 3 language review panels): category tiles + top-nav
// terms — the highest-visibility strings, where a wrong sense is most jarring.
// The same values are seeded into the Translation DB (scripts/seed-glossary.mjs)
// so server-embedded paths agree; this client copy guarantees them even if a DB
// row is later re-translated. Keep the two in sync.
// ⚠️ THE TWELVE LANGUAGES LIVE SINCE 2026-12-02 ARE HERE ONLY FOR THE SENSE-TAGGED ENTRIES, THE APPLE TITLE AND THE FILTER
// "Apply": this table ships to every visitor, and all twelve for every term was +7 KB gz on every page. Their other glossary
// terms are Translation rows only (scripts/glossary-data.json → scripts/seed-glossary.mjs), which is where their UI loads from.
export const TR_OVERRIDES: Record<string, Partial<Record<Language, string>>> = {
  // A mobile CARRIER's brand (ASIM's "Local", the Services > eSIM carrier chip), not the adjective,
  // which MT renders as ko 지역 / ja 地元 / fr Locale. A name stays a name. Mirrored in glossary-data.json.
  Local: { 'zh-Hans': 'Local', ko: 'Local', ja: 'Local', ru: 'Local', km: 'Local', ms: 'Local', th: 'Local', fr: 'Local', hi: 'Local' },
  Post: { 'zh-Hans': '发布', ko: '등록', ja: '投稿', ru: 'Разместить', fr: 'Publier' },
  // ⛔ SIGN IN WITH APPLE'S BUTTON TITLE IS APPLE'S OWN STRING, NEVER A MACHINE TRANSLATION (HIG: "use only Sign in
  // with Apple, Sign up with Apple, or Continue with Apple"; App Review judges a custom button by it). These are the
  // titles Apple's own button shows in each language — except km and the twelve live since 2026-12-02, which keep Apple's
  // English title until each is read off Apple's own button (a near-miss is rejected; the English never is) (the Vietnamese, "Tiếp tục với Apple", is the tr() pair in
  // sign-in-form.tsx). Apple ships no Khmer title, so km keeps the English — pinned, so the engine cannot invent one.
  // Mirrored in scripts/glossary-data.json; i18n/apple-title.test.ts holds the two to each other and to this table.
  'Continue with Apple': { 'zh-Hans': '通过 Apple 继续', ko: 'Apple로 계속하기', ja: 'Appleで続ける', ru: 'Продолжить с Apple', km: 'Continue with Apple', ms: 'Teruskan dengan Apple', th: 'ดำเนินการต่อด้วย Apple', fr: 'Continuer avec Apple', hi: 'Apple से जारी रखें', 'zh-Hant': 'Continue with Apple', fil: 'Continue with Apple', id: 'Continue with Apple', lo: 'Continue with Apple', de: 'Continue with Apple', pl: 'Continue with Apple', ta: 'Continue with Apple', es: 'Continue with Apple', my: 'Continue with Apple', tr: 'Continue with Apple', ar: 'Continue with Apple', he: 'Continue with Apple' },
  // Saved-listings nav: marketplaces use "favorites", not generic "saved" (Avito
  // Избранное, Leboncoin Favoris, 闲鱼 收藏, Karrot 찜 목록, ジモティー お気に入り).
  Saved: { 'zh-Hans': '收藏', ko: '찜 목록', ja: 'お気に入り', ru: 'Избранное', km: 'បានរក្សាទុក', ms: 'Disimpan', th: 'บันทึกไว้', fr: 'Favoris', hi: 'सेव किए गए' },
  'Recently viewed': { 'zh-Hans': '最近浏览', ko: '최근 본 상품', ja: '閲覧履歴', ru: 'Вы недавно смотрели', km: 'បានមើលថ្មីៗនេះ', ms: 'Dilihat baru-baru ini', th: 'ดูล่าสุด', fr: 'Vus récemment', hi: 'हाल ही में देखे गए' },
  // ── SENSE-TAGGED entries: `word@sense`, read by tr(en, vi, sense) / <Tr text ctx> before the plain word.
  // "Home" below is the FURNITURE CATEGORY; the homepage link (breadcrumbs, the sold page) is a different
  // word in every one of these languages, and sharing the key printed "Для дома" ("for the home") as
  // the first crumb of every Russian breadcrumb. ⚠️ Client-only, and deliberately NOT mirrored into
  // scripts/glossary-data.json: those rows seed the Translation table keyed by the English source, and
  // `Home@page` is not a string anything sends to the translator.
  'Home@page': { 'zh-Hans': '首页', ko: '홈', ja: 'ホーム', ru: 'Главная', km: 'ទំព័រដើម', ms: 'Laman Utama', th: 'หน้าแรก', fr: 'Accueil', hi: 'होम', 'zh-Hant': '首頁', fil: 'Home', id: 'Beranda', lo: 'ໜ້າຫຼັກ', de: 'Startseite', pl: 'Strona główna', ta: 'முகப்பு', es: 'Inicio', my: 'ပင်မစာမျက်နှာ', tr: 'Ana sayfa', ar: 'الصفحة الرئيسية', he: 'דף הבית' },
  // Plain "Apply" is the FILTER SHEET's button (vi "Áp dụng"). The twelve languages live since 2026-12-02 were warmed without
  // a sense and several read it as applying for a job (de Bewerben, es Postularse), so they are pinned here; the nine older
  // languages' Translation rows already read "apply these filters". Mirrored in glossary-data.json.
  Apply: { 'zh-Hant': '套用', fil: 'Ilapat', id: 'Terapkan', lo: 'ນຳໃຊ້', de: 'Anwenden', pl: 'Zastosuj', ta: 'பயன்படுத்து', es: 'Aplicar', my: 'အသုံးပြုရန်', tr: 'Uygula', ar: 'تطبيق', he: 'החל' },
  // "Apply" for a JOB (UI climb batch 95, 2026-11-14): the listing page's pinned bar reads "Apply ↗" beside "Source: <board>"
  // (pdp-action-bar.tsx, `tr('Apply', 'Ứng tuyển', 'job')`). Plain "Apply" is the filter sheet's "apply these filters" (vi
  // "Áp dụng"), which is what machine translation gives the bare word. Client-only like `Home@page`; not yet native-reviewed.
  'Apply@job': { 'zh-Hans': '申请', ko: '지원하기', ja: '応募する', ru: 'Откликнуться', km: 'ដាក់ពាក្យ', ms: 'Mohon', th: 'สมัคร', fr: 'Postuler', hi: 'आवेदन करें', 'zh-Hant': '應徵', fil: 'Mag-apply', id: 'Lamar', lo: 'ສະໝັກວຽກ', de: 'Bewerben', pl: 'Aplikuj', ta: 'விண்ணப்பிக்கவும்', es: 'Postularse', my: 'လျှောက်ထားရန်', tr: 'Başvur', ar: 'تقدّم', he: 'הגש מועמדות' },
  // "Remove ads" beside every Google ad (owner, 2026-12-01: "should support all our languages"; adsense-slot.tsx LabelRow).
  // `@google-ads`: on a classifieds site "ads" is also the listings, which machine translation may pick. "Favorites" is
  // Google's own feature name. Client-only like `Home@page`; not yet native-reviewed.
  'Remove ads@google-ads': { 'zh-Hans': '移除广告', ko: '광고 제거', ja: '広告を非表示', ru: 'Убрать рекламу', km: 'លុបពាណិជ្ជកម្ម', ms: 'Buang iklan', th: 'ลบโฆษณา', fr: 'Supprimer les pubs', hi: 'विज्ञापन हटाएँ', 'zh-Hant': '移除廣告', fil: 'Alisin ang mga ad', id: 'Hapus iklan', lo: 'ລຶບໂຄສະນາ', de: 'Werbung entfernen', pl: 'Usuń reklamy', ta: 'விளம்பரங்களை நீக்கு', es: 'Quitar publicidad', my: 'ကြော်ငြာ ဖယ်ရှားရန်', tr: 'Reklamları kaldır', ar: 'إزالة الإعلانات', he: 'הסר מודעות' },
  'Remove ads: add eno.vn to Google favorites@google-ads': { 'zh-Hans': '移除广告：将 eno.vn 加入 Google 收藏', ko: '광고 제거: Google 즐겨찾기에 eno.vn 추가', ja: '広告を非表示：eno.vn を Google のお気に入りに追加', ru: 'Убрать рекламу: добавить eno.vn в избранное Google', km: 'លុបពាណិជ្ជកម្ម៖ បន្ថែម eno.vn ទៅចំណូលចិត្តលើ Google', ms: 'Buang iklan: tambah eno.vn ke kegemaran Google', th: 'ลบโฆษณา: เพิ่ม eno.vn ในรายการโปรดของ Google', fr: 'Supprimer les pubs : ajouter eno.vn aux favoris Google', hi: 'विज्ञापन हटाएँ: eno.vn को Google पसंदीदा में जोड़ें', 'zh-Hant': '移除廣告：將 eno.vn 加入 Google 收藏', fil: 'Alisin ang mga ad: idagdag ang eno.vn sa mga paborito sa Google', id: 'Hapus iklan: tambahkan eno.vn ke favorit Google', lo: 'ລຶບໂຄສະນາ: ເພີ່ມ eno.vn ໃສ່ລາຍການທີ່ມັກໃນ Google', de: 'Werbung entfernen: eno.vn zu Google-Favoriten hinzufügen', pl: 'Usuń reklamy: dodaj eno.vn do ulubionych w Google', ta: 'விளம்பரங்களை நீக்கு: eno.vn ஐ Google விருப்பங்களில் சேர்க்கவும்', es: 'Quitar publicidad: añadir eno.vn a favoritos de Google', my: 'ကြော်ငြာ ဖယ်ရှားရန် - eno.vn ကို Google အကြိုက်ဆုံးများသို့ ထည့်ပါ', tr: 'Reklamları kaldır: eno.vn\'i Google favorilerine ekle', ar: 'إزالة الإعلانات: أضف eno.vn إلى المفضلة في Google', he: 'הסר מודעות: הוסף את eno.vn למועדפים ב-Google' },
  'Ads removed@google-ads': { 'zh-Hans': '已移除广告', ko: '광고가 제거되었습니다', ja: '広告を非表示にしました', ru: 'Реклама убрана', km: 'បានលុបពាណិជ្ជកម្ម', ms: 'Iklan dibuang', th: 'ลบโฆษณาแล้ว', fr: 'Pubs supprimées', hi: 'विज्ञापन हटा दिए गए', 'zh-Hant': '已移除廣告', fil: 'Naalis na ang mga ad', id: 'Iklan dihapus', lo: 'ລຶບໂຄສະນາແລ້ວ', de: 'Werbung entfernt', pl: 'Reklamy usunięte', ta: 'விளம்பரங்கள் நீக்கப்பட்டன', es: 'Publicidad quitada', my: 'ကြော်ငြာ ဖယ်ရှားပြီးပါပြီ', tr: 'Reklamlar kaldırıldı', ar: 'تمت إزالة الإعلانات', he: 'המודעות הוסרו' },
  // ── Templates the engine reduced to a bare number (measured 2026-10-05 with numbered placeholders: km
  // "{n} available" → "{n}", "{total} listing." and "{total} listings." → "{total}"). Client-only like
  // `Home@page`: only the client renders these templates in a machine-translated language.
  // The second batch (measured on prod after the 2026-10-05 warm run) came from the {placeholder} conversion:
  // km dropped every word but the number, zh-Hans lost "step … of". Checked against the cache with
  // ~/eno-i18n-work/db-tokens.mjs ("token-correct but no words left").
  '{n} available': { km: 'មាន {n}' },
  '{label}, {badgeLabel} new': { km: '{label}, {badgeLabel} ថ្មី' },
  '{n} contacted': { km: '{n} នាក់បានទាក់ទង' },
  '{size} files ready': { km: 'ឯកសារ {size} រួចរាល់' },
  '· {days} day left': { km: '· នៅសល់ {days} ថ្ងៃ' },
  '· {days} days left': { km: '· នៅសល់ {days} ថ្ងៃ' },
  '{length} replies': { km: '{length} ការឆ្លើយតប' },
  '{label} — step {n} of {total}': { 'zh-Hans': '{label} — 第{n}步，共{total}步' },
  '{total} listing.': { km: 'បញ្ជីចំនួន {total}។' },
  '{total} listings.': { km: 'បញ្ជីចំនួន {total}។' },
  // ── Category tiles (DB Category.name → <Tr>) — bare words MT reliably mis-senses ──
  Vehicles: { 'zh-Hans': '交通工具', ko: '차량', ja: '乗り物', ru: 'Транспорт', km: 'យានយន្ត', ms: 'Kenderaan', th: 'ยานพาหนะ', fr: 'Véhicules', hi: 'वाहन' },
  Rentals: { 'zh-Hans': '租赁', ko: '렌탈·임대', ja: 'レンタル・賃貸', ru: 'Аренда', km: 'ជួល', ms: 'Sewaan', th: 'ให้เช่า', fr: 'Locations', hi: 'किराये पर' },
  // Real estate — NOT object attributes (the ru "Свойства" bug).
  Property: { 'zh-Hans': '房产', ko: '부동산', ja: '不動産', ru: 'Недвижимость', km: 'អចលនទ្រព្យ', ms: 'Hartanah', th: 'อสังหาริมทรัพย์', fr: 'Immobilier', hi: 'प्रॉपर्टी' },
  // Moving SALE — not relocation services.
  Moving: { 'zh-Hans': '搬家转让', ko: '이사 정리', ja: '引っ越しセール', ru: 'Распродажа вещей', km: 'លក់ឥវ៉ាន់ផ្លាស់ផ្ទះ', ms: 'Jualan Pindah Rumah', th: 'ขายย้ายบ้าน', fr: 'Déménagement', hi: 'शिफ्टिंग सेल' },
  // The sort tabs: the machine's Russian ("Больше всего обращений", "Цена: по возрастанию") cut the desktop bar short (2026-12-23).
  'Most contacted': { ru: 'Популярные' },
  'Price low → high': { ru: 'Дешевле' },
  'Price high → low': { ru: 'Дороже' },
  // Furniture & household goods — not a house.
  Home: { 'zh-Hans': '家居', ko: '가구·인테리어', ja: '家具・インテリア', ru: 'Для дома', km: 'គ្រឿងសង្ហារឹម', ms: 'Perabot & Barangan Rumah', th: 'ของใช้ในบ้าน', fr: 'Maison & Déco', hi: 'घरेलू सामान' },
  Electronics: { 'zh-Hans': '电子产品', ko: '디지털 기기', ja: '家電・スマホ・カメラ', ru: 'Электроника', km: 'គ្រឿងអេឡិចត្រូនិក', ms: 'Elektronik', th: 'อิเล็กทรอนิกส์', fr: 'Électronique', hi: 'इलेक्ट्रॉनिक्स' },
  Fashion: { 'zh-Hans': '服饰', ko: '패션', ja: 'ファッション', ru: 'Одежда и обувь', km: 'សម្លៀកបំពាក់', ms: 'Fesyen', th: 'แฟชั่น', fr: 'Mode', hi: 'फैशन' },
  // Children's GOODS — not "children".
  Kids: { 'zh-Hans': '母婴用品', ko: '유아동', ja: 'ベビー・キッズ', ru: 'Детские товары', km: 'សម្ភារៈកុមារ', ms: 'Bayi & Kanak-kanak', th: 'แม่และเด็ก', fr: 'Enfants & bébés', hi: 'बच्चों का सामान' },
  Hobbies: { 'zh-Hans': '兴趣爱好', ko: '취미', ja: '趣味', ru: 'Хобби и отдых', km: 'ចំណង់ចំណូលចិត្ត', ms: 'Hobi', th: 'กีฬาและงานอดิเรก', fr: 'Loisirs', hi: 'शौक' },
  Pets: { 'zh-Hans': '宠物', ko: '반려동물', ja: 'ペット', ru: 'Животные', km: 'សត្វចិញ្ចឹម', ms: 'Haiwan Peliharaan', th: 'สัตว์เลี้ยง', fr: 'Animaux', hi: 'पालतू जानवर' },
  Jobs: { 'zh-Hans': '招聘', ko: '구인구직', ja: '求人', ru: 'Работа', km: 'ការងារ', ms: 'Kerja Kosong', th: 'งาน', fr: 'Emploi', hi: 'नौकरियां' },
  Services: { 'zh-Hans': '生活服务', ko: '생활서비스', ja: 'サービス', ru: 'Услуги', km: 'សេវាកម្ម', ms: 'Perkhidmatan', th: 'บริการ', fr: 'Services', hi: 'सेवाएं' },
  Community: { 'zh-Hans': '社区', ko: '커뮤니티', ja: 'コミュニティ', ru: 'Сообщество', km: 'សហគមន៍', ms: 'Komuniti', th: 'ชุมชน', fr: 'Communauté', hi: 'समुदाय' },
  Travel: { 'zh-Hans': '旅游', ko: '여행', ja: '旅行', ru: 'Путешествия', km: 'ទេសចរណ៍', ms: 'Pelancongan', th: 'ท่องเที่ยว', fr: 'Voyages', hi: 'यात्रा' },
  Food: { 'zh-Hans': '美食', ko: '식품', ja: '食品', ru: 'Продукты', km: 'អាហារ', ms: 'Makanan & Minuman', th: 'อาหารและเครื่องดื่ม', fr: 'Alimentation', hi: 'खान-पान' },
  // Intent shortcut tiles.
  'Free & Giveaways': { 'zh-Hans': '免费赠送', ko: '무료나눔', ja: '無料・あげます', ru: 'Отдам даром', km: 'ចែកជូនឥតគិតថ្លៃ', ms: 'Barang Percuma', th: 'แจกฟรี', fr: 'À donner', hi: 'मुफ़्त सामान' },
  // ── Cover lessons (teacher profiles, 2026-10-07) — "cover" is SUBSTITUTE TEACHING here, never shelter or a lid:
  // measured on the preview, ko rendered "Available for cover" as 엄폐 가능 (take cover) and "Cover area" as 덮개 구역
  // (lid area). Mirrored in scripts/glossary-data.json.
  'Cover lessons': { 'zh-Hans': '代课', ko: '대체 수업', ja: '代講', ru: 'Замены уроков', km: 'ការបង្រៀនជំនួស', ms: 'Mengajar ganti', th: 'สอนแทน', fr: 'Remplacements', hi: 'स्थानापन्न कक्षाएँ' },
  'Available for cover': { 'zh-Hans': '可代课', ko: '대체 수업 가능', ja: '代講可能', ru: 'Берёт замены', km: 'អាចបង្រៀនជំនួស', ms: 'Boleh mengajar ganti', th: 'รับสอนแทน', fr: 'Disponible pour des remplacements', hi: 'स्थानापन्न पढ़ाने के लिए उपलब्ध' },
  'Available for cover lessons': { 'zh-Hans': '可代课', ko: '대체 수업 가능', ja: '代講可能', ru: 'Берёт замены уроков', km: 'អាចបង្រៀនជំនួស', ms: 'Boleh mengajar ganti', th: 'รับสอนแทน', fr: 'Disponible pour des remplacements', hi: 'स्थानापन्न पढ़ाने के लिए उपलब्ध' },
  'Free for cover': { 'zh-Hans': '可代课时段', ko: '대체 수업 가능 시간', ja: '代講できる時間帯', ru: 'Свободное время для замен', km: 'ពេលទំនេរសម្រាប់បង្រៀនជំនួស', ms: 'Masa lapang untuk mengajar ganti', th: 'เวลาว่างสอนแทน', fr: 'Créneaux de remplacement', hi: 'स्थानापन्न पढ़ाने का खाली समय' },
  'Cover area': { 'zh-Hans': '代课区域', ko: '대체 수업 지역', ja: '代講エリア', ru: 'Район для замен', km: 'តំបន់បង្រៀនជំនួស', ms: 'Kawasan mengajar ganti', th: 'พื้นที่สอนแทน', fr: 'Zone de remplacement', hi: 'स्थानापन्न पढ़ाने का क्षेत्र' },
  'Cover areas': { 'zh-Hans': '代课区域', ko: '대체 수업 지역', ja: '代講エリア', ru: 'Районы для замен', km: 'តំបន់បង្រៀនជំនួស', ms: 'Kawasan mengajar ganti', th: 'พื้นที่สอนแทน', fr: 'Zones de remplacement', hi: 'स्थानापन्न पढ़ाने के क्षेत्र' },
  'a cover lesson': { 'zh-Hans': '代课', ko: '대체 수업', ja: '代講', ru: 'замене урока', km: 'ការបង្រៀនជំនួស', ms: 'kelas ganti', th: 'การสอนแทน', fr: 'un remplacement', hi: 'स्थानापन्न कक्षा' },
  'Cover lessons are on': { 'zh-Hans': '已开启代课', ko: '대체 수업 요청을 받고 있어요', ja: '代講を受け付け中', ru: 'Замены включены', km: 'កំពុងទទួលបង្រៀនជំនួស', ms: 'Mengajar ganti dihidupkan', th: 'เปิดรับสอนแทนแล้ว', fr: 'Remplacements activés', hi: 'स्थानापन्न कक्षाएँ चालू हैं' },
  'New: cover lessons': { 'zh-Hans': '新功能：代课', ko: '새 기능: 대체 수업', ja: '新機能：代講', ru: 'Новое: замены уроков', km: 'ថ្មី៖ ការបង្រៀនជំនួស', ms: 'Baharu: mengajar ganti', th: 'ใหม่: สอนแทน', fr: 'Nouveau : les remplacements', hi: 'नया: स्थानापन्न कक्षाएँ' },
  'Set up cover lessons': { 'zh-Hans': '设置代课', ko: '대체 수업 설정하기', ja: '代講を設定する', ru: 'Настроить замены', km: 'រៀបចំការបង្រៀនជំនួស', ms: 'Sediakan mengajar ganti', th: 'ตั้งค่าการสอนแทน', fr: 'Configurer les remplacements', hi: 'स्थानापन्न कक्षाएँ सेट करें' },
  'I can take cover lessons': { 'zh-Hans': '我可以代课', ko: '대체 수업을 할 수 있어요', ja: '代講を引き受けられます', ru: 'Я могу брать замены', km: 'ខ្ញុំអាចបង្រៀនជំនួសបាន', ms: 'Saya boleh mengajar ganti', th: 'ฉันรับสอนแทนได้', fr: 'Je peux faire des remplacements', hi: 'मैं स्थानापन्न कक्षाएँ ले सकता/सकती हूँ' },
  'Where can you teach a cover?': { 'zh-Hans': '您可以在哪里代课？', ko: '어디에서 대체 수업을 할 수 있나요?', ja: 'どこで代講できますか？', ru: 'Где вы можете провести замену?', km: 'តើអ្នកអាចបង្រៀនជំនួសនៅឯណា?', ms: 'Di mana anda boleh mengajar ganti?', th: 'คุณสอนแทนได้ที่ไหนบ้าง?', fr: 'Où pouvez-vous faire un remplacement ?', hi: 'आप कहाँ स्थानापन्न कक्षा ले सकते हैं?' },
  'Find a cover teacher': { 'zh-Hans': '寻找代课老师', ko: '대체 교사 찾기', ja: '代講の先生を探す', ru: 'Найти учителя на замену', km: 'រកគ្រូបង្រៀនជំនួស', ms: 'Cari guru ganti', th: 'หาครูสอนแทน', fr: 'Trouver un professeur remplaçant', hi: 'स्थानापन्न शिक्षक खोजें' },
  'Schools: find a cover teacher': { 'zh-Hans': '学校：寻找代课老师', ko: '학교: 대체 교사 찾기', ja: '学校の方：代講の先生を探す', ru: 'Школам: найдите учителя на замену', km: 'សាលារៀន៖ រកគ្រូបង្រៀនជំនួស', ms: 'Sekolah: cari guru ganti', th: 'โรงเรียน: หาครูสอนแทน', fr: 'Écoles : trouvez un professeur remplaçant', hi: 'स्कूल: स्थानापन्न शिक्षक खोजें' },
  // /c/teachers' cover line, split at its question mark (2026-11-06 audit: the question in the line's ink and the answer as
  // the link, like the teaching lines under it). The same reviewed values, so neither half falls back to machine translation.
  'Need a cover teacher?': { 'zh-Hans': '需要代课老师？', ko: '대체 교사가 필요하신가요?', ja: '代講の先生が必要ですか？', ru: 'Нужен учитель на замену?', km: 'ត្រូវការគ្រូបង្រៀនជំនួស?', ms: 'Perlukan guru ganti?', th: 'ต้องการครูสอนแทน?', fr: 'Besoin d’un remplaçant ?', hi: 'स्थानापन्न शिक्षक चाहिए?' },
  'See who is free': { 'zh-Hans': '看看谁有空', ko: '가능한 선생님을 확인하세요', ja: '空いている先生を見る', ru: 'Посмотрите, кто свободен', km: 'មើលថាអ្នកណាទំនេរ', ms: 'Lihat siapa yang lapang', th: 'ดูว่าใครว่าง', fr: 'Voyez qui est disponible', hi: 'देखें कौन खाली है' },
  'Offer cover lessons — free': { 'zh-Hans': '提供代课——免费', ko: '대체 수업 제공 — 무료', ja: '代講を引き受ける — 無料', ru: 'Брать замены — бесплатно', km: 'ផ្តល់ការបង្រៀនជំនួស — ឥតគិតថ្លៃ', ms: 'Tawarkan mengajar ganti — percuma', th: 'รับสอนแทน — ฟรี', fr: 'Proposer des remplacements — gratuit', hi: 'स्थानापन्न कक्षाएँ दें — मुफ़्त' },
}
