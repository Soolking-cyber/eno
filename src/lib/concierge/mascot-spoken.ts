import type { MascotLine } from '@/lib/concierge/mascot-lines'
import type { SpokenLanguage } from '@/lib/concierge/i18n'

/**
 * What the mascot's clips say, in every language the guide speaks (i18n/index.ts SPOKEN_LANGUAGES). Never imported by the page:
 * scripts/mascot-voice-clips.mjs reads it. English and Vietnamese are the bubble's own words (mascot-helper.test.tsx),
 * but for `found` and `none`: the bubble says what was searched, the voice the same words every time.
 * ⛔ Changed one → run the script again; mascot-voice.test.ts fails on a clip made from other words.
 */
export const SPOKEN_LINES: Readonly<Record<SpokenLanguage, Readonly<Record<MascotLine, string>>>> = {
  en: {
    welcome: "Hi! I'm eno's helper. I can help you find things and get around eno.",
    cookies: "This card asks about optional cookies. They stay off unless you allow them. You can accept, reject or customize. It's your choice.",
    'sign-in': 'Want to save listings and message sellers? I can help you sign in or sign up.',
    tap: 'Tap me and tell me what you need.',
    search: 'What are you looking for? A product, a rental or a service?',
    found: 'Here is what I found.',
    none: 'I found nothing for that yet.',
  },
  vi: {
    welcome: 'Chào bạn! Mình là trợ lý của eno. Mình giúp bạn tìm đồ và xem các trang trên eno.',
    cookies: 'Thẻ này hỏi về cookie không bắt buộc. Chúng luôn tắt cho đến khi bạn cho phép. Bạn có thể chấp nhận, từ chối hoặc tùy chỉnh. Bạn tự chọn nhé.',
    'sign-in': 'Bạn muốn lưu tin và nhắn cho người bán? Mình giúp bạn đăng nhập hoặc đăng ký nhé.',
    tap: 'Chạm vào mình và nói bạn cần gì nhé.',
    search: 'Bạn đang tìm gì? Mua đồ, thuê nhà, thuê xe hay tìm dịch vụ?',
    found: 'Đây là kết quả mình tìm được.',
    none: 'Mình chưa tìm thấy gì cho yêu cầu này.',
  },
  zh: {
    welcome: '你好！我是eno的小助手。我可以帮你找东西，也可以帮你打开eno上的页面。',
    cookies: '这张卡片在询问可选的Cookie。除非你允许，否则它们保持关闭。你可以接受、拒绝或自定义，由你决定。',
    'sign-in': '想收藏信息、给卖家发消息吗？我可以帮你登录或注册。',
    tap: '点我一下，告诉我你需要什么。',
    search: '你在找什么？商品、租房租车，还是服务？',
    found: '这是我找到的结果。',
    none: '暂时没有找到相关的内容。',
  },
  ko: {
    welcome: '안녕하세요! eno 도우미예요. 물건을 찾고 eno를 둘러보는 걸 도와드릴게요.',
    cookies: '이 카드는 선택 쿠키에 대해 묻고 있어요. 허용하지 않으면 꺼져 있어요. 수락, 거부, 맞춤 설정 중에서 직접 선택하세요.',
    'sign-in': '매물을 저장하고 판매자에게 메시지를 보내고 싶으세요? 로그인이나 가입을 도와드릴게요.',
    tap: '저를 누르고 필요한 걸 말씀해 주세요.',
    search: '무엇을 찾으세요? 물건, 렌트, 아니면 서비스요?',
    found: '찾은 결과예요.',
    none: '아직 찾은 게 없어요.',
  },
  ja: {
    welcome: 'こんにちは！enoのお手伝い係です。ほしいものを探したり、enoのページを開いたりできます。',
    cookies: 'このカードは任意のクッキーについての確認です。許可しない限りオフのままです。同意、拒否、カスタマイズから自由に選んでください。',
    'sign-in': '気になる出品を保存したり、出品者にメッセージを送ったりしますか？ログインや登録をお手伝いします。',
    tap: '私をタップして、必要なことを教えてください。',
    search: '何をお探しですか？商品、レンタル、それともサービスですか？',
    found: '見つかったものはこちらです。',
    none: 'まだ見つかりませんでした。',
  },
  ru: {
    welcome: 'Привет! Я помощник eno. Помогу найти нужное и открыть страницы на eno.',
    cookies: 'Эта карточка спрашивает о необязательных файлах cookie. Они выключены, пока вы их не разрешите. Можно принять, отклонить или настроить. Решать вам.',
    'sign-in': 'Хотите сохранять объявления и писать продавцам? Помогу войти или зарегистрироваться.',
    tap: 'Нажмите на меня и скажите, что вам нужно.',
    search: 'Что вы ищете? Товар, аренду или услугу?',
    found: 'Вот что я нашла.',
    none: 'Пока ничего не нашлось.',
  },
  ms: {
    welcome: 'Hai! Saya pembantu eno. Saya boleh bantu anda mencari barang dan membuka halaman di eno.',
    cookies: 'Kad ini bertanya tentang kuki pilihan. Kuki itu kekal dimatikan melainkan anda membenarkannya. Anda boleh terima, tolak atau sesuaikan. Terpulang kepada anda.',
    'sign-in': 'Mahu simpan iklan dan hantar mesej kepada penjual? Saya boleh bantu anda log masuk atau mendaftar.',
    tap: 'Ketik saya dan beritahu apa yang anda perlukan.',
    search: 'Apa yang anda cari? Barang, sewaan atau perkhidmatan?',
    found: 'Inilah yang saya jumpa.',
    none: 'Saya belum jumpa apa-apa untuk itu.',
  },
  th: {
    welcome: 'สวัสดีค่ะ! ฉันเป็นผู้ช่วยของ eno ช่วยคุณหาของและเปิดหน้าต่าง ๆ บน eno ได้ค่ะ',
    cookies: 'การ์ดนี้ถามเรื่องคุกกี้ที่ไม่บังคับ คุกกี้เหล่านี้จะปิดอยู่จนกว่าคุณจะอนุญาต คุณเลือกยอมรับ ปฏิเสธ หรือกำหนดเองได้ ตามที่คุณต้องการค่ะ',
    'sign-in': 'อยากบันทึกประกาศและส่งข้อความหาผู้ขายไหมคะ ฉันช่วยคุณเข้าสู่ระบบหรือสมัครได้ค่ะ',
    tap: 'แตะที่ฉัน แล้วบอกได้เลยว่าต้องการอะไรค่ะ',
    search: 'กำลังมองหาอะไรอยู่คะ สินค้า ของให้เช่า หรือบริการคะ',
    found: 'นี่คือสิ่งที่ฉันหาเจอค่ะ',
    none: 'ตอนนี้ยังไม่เจออะไรเลยค่ะ',
  },
  fr: {
    welcome: "Bonjour ! Je suis l'assistante d'eno. Je peux vous aider à trouver des choses et à vous repérer sur eno.",
    cookies: "Cette carte concerne les cookies facultatifs. Ils restent désactivés tant que vous ne les autorisez pas. Vous pouvez accepter, refuser ou personnaliser. C'est vous qui choisissez.",
    'sign-in': "Vous voulez enregistrer des annonces et écrire aux vendeurs ? Je peux vous aider à vous connecter ou à vous inscrire.",
    tap: 'Touchez-moi et dites-moi ce dont vous avez besoin.',
    search: 'Que cherchez-vous ? Un produit, une location ou un service ?',
    found: "Voici ce que j'ai trouvé.",
    none: "Je n'ai encore rien trouvé pour cela.",
  },
  hi: {
    welcome: 'नमस्ते! मैं eno की सहायक हूँ। मैं चीज़ें ढूँढने और eno के पेज खोलने में आपकी मदद कर सकती हूँ।',
    cookies: 'यह कार्ड वैकल्पिक कुकीज़ के बारे में पूछ रहा है। जब तक आप अनुमति न दें, वे बंद रहती हैं। आप स्वीकार, अस्वीकार या अपनी पसंद से सेट कर सकते हैं। चुनाव आपका है।',
    'sign-in': 'लिस्टिंग सेव करनी हैं और विक्रेताओं को संदेश भेजना है? मैं साइन इन या साइन अप करने में मदद कर सकती हूँ।',
    tap: 'मुझ पर टैप करें और बताइए आपको क्या चाहिए।',
    search: 'आप क्या ढूँढ रहे हैं? कोई सामान, किराये की चीज़ या कोई सेवा?',
    found: 'यह रहा जो मुझे मिला।',
    none: 'इसके लिए अभी कुछ नहीं मिला।',
  },
}
