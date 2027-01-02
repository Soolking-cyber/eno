/**
 * "STOP", "DOESN'T MATTER", "YES", "NO" in the other eight languages the mascot speaks (mascot-lines.ts); English and Vietnamese are
 * converse.ts's own. ⛔ Whole answers only: a word of these inside a longer sentence is no answer. Without them "상관없어요" became a
 * search word and "stop" in Korean kept the microphone coming back (review, 2026-12-31).
 */
type Meant = 'end' | 'any' | 'yes' | 'no'
export const WORDS: Readonly<Record<Meant, string>> = {
  end: [
    "stop|arrête|arrêtez|c'est tout|c'est bon|ça suffit|non merci|merci|merci beaucoup|j'ai fini|terminé|au revoir",
    'стоп|хватит|достаточно|это всё|это все|всё|все|нет спасибо|спасибо|большое спасибо|закончили|пока',
    '그만|그만해|그만해요|그만하세요|됐어요|됐습니다|충분해요|끝|끝이에요|그게 다예요|이게 다예요|아니요 괜찮아요|괜찮아요 감사합니다|감사합니다|고마워요|고맙습니다',
    'やめて|やめてください|ストップ|終わり|おわり|終わりです|もういい|もういいです|以上です|それだけです|十分です|いいえ結構です|結構です|ありがとう|ありがとうございます',
    '停|停止|停下|停一下|够了|夠了|就这些|就這些|就这样|就這樣|不用了|不用了谢谢|不用谢谢|谢谢|謝謝|好了谢谢|结束|結束|没有了|沒有了',
    'หยุด|พอ|พอแล้ว|พอแล้วครับ|พอแล้วค่ะ|แค่นี้|แค่นี้ครับ|แค่นี้ค่ะ|แค่นี้พอ|ไม่เอาแล้ว|ไม่เป็นไรขอบคุณ|ขอบคุณ|ขอบคุณครับ|ขอบคุณค่ะ|จบ',
    'रुको|रुकिए|बस|बस इतना ही|इतना ही|काफी है|काफ़ी है|बंद करो|बंद कीजिए|नहीं धन्यवाद|धन्यवाद|शुक्रिया|हो गया',
    'berhenti|cukup|sudah cukup|itu sahaja|itu saja|tak nak lagi|tidak terima kasih|tak apa terima kasih|terima kasih|selesai|sudah',
  ].join('|'),
  any: [
    "peu importe|n'importe|n'importe où|n'importe lequel|n'importe laquelle|n'importe quel|ça m'est égal|ça ne fait rien|pas d'importance|pas de préférence|partout|je ne sais pas|je sais pas|pas de limite|comme vous voulez",
    'неважно|не важно|всё равно|все равно|мне всё равно|мне все равно|без разницы|не имеет значения|любой|любая|любое|любые|любой район|где угодно|везде|не знаю|без ограничений',
    '상관없어요|상관없습니다|상관없어|아무거나|아무거나요|아무데나|아무데나요|아무 데나 괜찮아요|아무 곳이나|어디든|어디든지|어디든 괜찮아요|다 괜찮아요|괜찮아요|모르겠어요|몰라요',
    'どこでも|どこでもいい|どこでもいいです|何でも|なんでも|何でもいい|なんでもいい|なんでもいいです|何でもいいです|どれでも|どれでもいいです|どちらでも|どちらでもいいです|気にしない|気にしません|こだわりません|特にない|特にないです|特にありません|わからない|わかりません|いくらでも',
    '都可以|都行|随便|隨便|无所谓|無所謂|没关系|沒關係|没有要求|哪里都可以|哪里都行|哪裡都可以|哪都行|任何|不限|不限制|不知道|不在乎',
    'อะไรก็ได้|อะไรก็ได้ครับ|อะไรก็ได้ค่ะ|ที่ไหนก็ได้|ที่ไหนก็ได้ครับ|ที่ไหนก็ได้ค่ะ|เท่าไหร่ก็ได้|แบบไหนก็ได้|ไม่สำคัญ|ไม่เป็นไร|ไม่จำกัด|ไม่รู้|ไม่ทราบ|ยังไงก็ได้',
    'कोई भी|कहीं भी|कुछ भी|कोई फर्क नहीं|कोई फर्क नहीं पड़ता|फर्क नहीं पड़ता|कोई बात नहीं|पता नहीं|मुझे नहीं पता|कोई सीमा नहीं',
    'tak kisah|tidak kisah|mana-mana|mana-mana pun|mana-mana pun boleh|mana pun boleh|apa-apa|apa-apa pun|apa-apa pun boleh|tidak penting|tak penting|tak apa|tidak mengapa|tak tahu|tidak tahu|tiada had',
  ].join('|'),
  yes: [
    "oui|ouais|d'accord|bien sûr|oui s'il vous plaît|oui s'il te plaît|allez-y|vas-y|volontiers|ok",
    'да|давай|давайте|конечно|хорошо|да пожалуйста|ладно|ага|ок',
    '네|예|응|네 좋아요|좋아요|그래요|네 그렇게 해주세요|그렇게 해주세요|네 부탁해요|네 부탁합니다|부탁합니다',
    'はい|ええ|うん|お願いします|はいお願いします|いいです|いいですよ|いいですね',
    '是|是的|好|好的|好啊|可以|行|对|對|要|嗯|好的谢谢|没问题|沒問題',
    'ใช่|ใช่ครับ|ใช่ค่ะ|ครับ|ค่ะ|ได้|ได้ครับ|ได้ค่ะ|ได้เลย|ตกลง|โอเค|เอา|เอาครับ|เอาค่ะ',
    'हाँ|हां|जी|जी हाँ|जी हां|हाँ जी|ठीक है|बिल्कुल|ज़रूर|जरूर',
    'ya|ya boleh|boleh|baik|baiklah|ya sila|ok boleh|setuju|sila',
  ].join('|'),
  no: ["non|pas vraiment", 'нет|не надо|не нужно|не очень', '아니요|아니오|아니|아뇨|필요 없어요', 'いいえ|いや|いらない|いりません|必要ない|必要ないです', '不|不是|不要|不用|没有|沒有|不需要', 'ไม่|ไม่ครับ|ไม่ค่ะ|ไม่ใช่|ไม่เอา|ไม่ต้อง|ไม่มี', 'नहीं|जी नहीं|ना|नही', 'tidak|tak|tak nak|bukan|tak perlu|tidak perlu'].join('|'),
}
/** Spaces and marks are the speech reader's, not the person's. */
const bare = (s: string) => s.normalize('NFC').toLowerCase().replace(/[’‘]/g, "'").replace(/[\s\p{P}\p{S}]+/gu, '')
const MEANT = new Map<string, Meant>((['no', 'yes', 'any', 'end'] as const).flatMap((m) => WORDS[m].split('|').map((w) => [bare(w), m] as const)))

export const meantElsewhere = (sentence: string): Meant | null => MEANT.get(bare(sentence)) ?? null
/** Written in letters the shelves and places here are not. */
export const otherScript = (s: string): boolean => /[^\p{Script=Latin}\p{Script=Common}\p{Script=Inherited}]/u.test(s)
