//! The regexes of `extract.ts`, copied by a program (their `.source` as it runs), in the order of the file. Do not retype one.
//! What each is for stands beside it in the TypeScript.

use super::pattern::Pattern;

/// A country, or its people, in the refusals.
macro_rules! country {
    () => {
        concat!(
        r"(the )?(us|usa|u\.s\.?a?|united states|america|americans?|uk|u\.k\.|united kingdom|england|britain|",
        "great britain|british|scotland|wales|ireland|irish|canada|canadians?|australia|australians?|new zealand|",
        "south africa|south africans?|philippines|the philippines|nigeria|ghana|kenya|uganda|zimbabwe|cameroon|india|",
        "europe|eu|european union|europeans?|ukraine|russia|serbia|belarus|poland|germany|france|spain|italy|",
        "netherlands|sweden|norway|denmark|finland|romania|bulgaria|hungary|czech republic|czechia|slovakia|croatia|",
        "greece|portugal|jamaica|singapore|malaysia|pakistan|kazakhstan|georgia|armenia|turkey|brazil|mexico|colombia)",
    )
    };
}

macro_rules! nat_words {
    () => {
        concat!(
            "americans?|british|brits?|canadians?|australians?|aussies?|",
            "irish|scottish|welsh|kiwis?|new zealanders?|south africans?|",
            "(ph|f)il+ip+in(es?|os?|as?)|pinoys?|europeans?|westerners?|",
            "africans?|nigerians?|ghanaians?|kenyans?|indians?|russians?|",
            "ukrainians?|asians?|caucasians?|non.?asians?",
        )
    };
}

macro_rules! country_words {
    () => {
        concat!(
            r"usa|united states|america|uk|u\.k\.|united kingdom|england|",
            "britain|scotland|wales|ireland|canada|australia|new zealand|",
            "south africa|nigeria|ghana|kenya|uganda|zimbabwe|cameroon|",
            "india|europe|ukraine|russia|serbia|belarus|poland|germany|",
            "france|spain|italy|jamaica|pakistan|kazakhstan",
        )
    };
}

/// The languages beside English that a post can teach. ⚠️ Not Filipino: here "Filipino teachers" names the teachers.
macro_rules! other_languages {
    () => {
        concat!(
            "spanish|espanol|french|francais|german|deutsch|japanese|",
            "korean|chinese|mandarin|cantonese|russian|italian|",
            "portuguese|thai|arabic|hindi|vietnamese|turkish|persian|",
            "indonesian|dutch",
        )
    };
}

macro_rules! month_word {
    () => {
        concat!(
        "(january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|",
        "jul|aug|sept|sep|oct|nov|dec)",
    )
    };
}

/// What may stand before "experience".
macro_rules! experience_word {
    () => {
        concat!(
        "(?:classroom|teaching|working|work|relevant|related|professional|esl|efl|english|ela|tefl|tesol|ielts|",
        "kindergarten|primary|secondary|school|international|full.?time|prior|previous|proven|practical|similar|",
        "overseas|language|tutoring|education)",
    )
    };
}

macro_rules! benefit_word {
    () => {
        concat!(
        r"\b(accommodation|housing|rent|allowances?|bonus(es)?|transport(ation)?|fuel|petrol|meals?|lunch|insurance|",
        r"airfare|flights?|reimburse(ment|d)?|relocation|phu cap|nha o)\b",
    )
    };
}

macro_rules! pay_word {
    () => {
        r"\b(salary|salaries|pay|paid|rate|wages?|luong|thu nhap|income|gross|net|compensation|package|earn(ings)?)\b"
    };
}

macro_rules! patterns {
    ($($name:ident = $source:expr;)*) => {
        $(pub static $name: Pattern = Pattern::new($source);)*
        #[cfg(test)]
        pub static ALL: &[(&str, &Pattern)] = &[$((stringify!($name), &$name)),*];
    };
}

patterns! {
    VI_GENDER_ASK = concat!(
        r"\b(giao vien|gv|co giao|ung vien|tuyen|can)( [a-z]+){0,2} nu\b(?! (sinh|hoc sinh|sinh vien))|",
        r"[,(;:]\s*nu\s*[,);/]|\(\s*nam\s*\)|\bnu (giao vien|gv)\b|",
        r"\b(chi|uu tien) (tuyen )?(nu|nam)\b",
    );
    GENDER_ASK = concat!(
        r"\b(fe)?males?\b[^.!?\n]{0,40}\b(teachers?|tutors?|candidates?|applicants?|staff|speakers?)\b|",
        r"\b(need|needs|looking for|want|wanted|hiring|seeking)\b[^.!?\n]{0,20}\b(an? |\d+ )?(man|men|woman|women|lady|",
        r"ladies|girl|guy|boy)\b|",
        r"\b(man|woman|lady|girl|guy)\b[^.!?\n]{0,30}\b(english |esl |native )?teachers?\b|",
        r"\b(fe)?males? (are )?(preferred|prefered|priority|prior|only)\b|",
        r"\bfemail\b|\((fe)?male\)|",
        r"\b(gv|giao vien|co giao|thay giao) (nu|nam)\b|",
        r"\buu tien (gv |giao vien )?(nu|nam)\b|",
        r"\b(lady|ladies|woman|women|man|men|girl|guy) teachers?\b",
    );
    NATIONALITY_ASK = concat!(
        r"\b(passports?( holders?)?|nationals?|citizens?|nationality) (from|of)\b|",
        r"\b(nationality|quoc tich)\s*:\s*(?!(any|all|open|none|no |not |khong))[a-z]|",
        r"\b",
        country!(),
        r"(\s*(,|\/|or|and|&)\s*",
        country!(),
        r")* passports?\b|\b(western|native|english.?speaking|eu|european|first.?world) (country )?passports?\b|\b",
        country!(),
        r" (citizens?|citizenship|nationals?|nationality)\b|",
        r"\bcitizens? only\b|\b(giao vien|gv|thay|co|nguoi) tay\b|",
        r"\bfrom ",
        country!(),
        r"(\s*(,|\/|or|and|&)\s*",
        country!(),
        r")+\b|\b",
        country!(),
        r"\s*(,|\/|or|and|&)\s*",
        country!(),
        r"\s*(,|\/|or|and|&)\s*",
        country!(),
        r"\b|",
        r"\bfrom (an? |the )?(native.?)?(english.?speaking|european|western|anglophone) countr(y|ies)\b|",
        r"\bfrom a country where english is (the |an? )?(first|native|official|main|primary)\b|",
        r"\b(eu|european)s? (with|or|and|\/|\()|",
        r"\b(british|american|irish|australian|canadian|north american|western|south african)( or [a-z]+)? accents?\b|",
        r"(^|[^a-z])(europeans?|europe|filipinos?|filipinas?) (english |esl |efl )?teachers?\b|",
        r"\b(teachers?|candidates?|applicants?|speakers?|tutors?) from ",
        country!(),
        r"\b|",
        r"\b(philippines?|filipinos?|filipinas?|filippinos?|pinoy|europeans?|eu|south africans?|americans?|british|",
        "canadians?|australians?|irish|africans?|nigerians?|indians?|westerners?) (english |esl |efl )?(nationals?|",
        r"teachers?|tutors?|candidates?|applicants?|citizens?|only|preferred|priority)\b|",
        r"\((filipinos?|filipinas?|philippines|europeans?|eu|westerners?)( teachers?)?\)|",
        r"\b(native|nes)\s*(,|&|and|\/|or)\s*(eu|europeans?|europe|filipinos?|filipinas?|philippines)\b|",
        r"\bnon.?(asians?|africans?|filipinos?|europeans?)\b|",
        r"\((vietnamese|vietnamese people|vietnamese nationals?|vietnamese citizens?|nguoi viet( nam)?)( only)?\)|",
        r"\bvietnamese (people|nationals?|citizens?) only\b|",
        r"\bonly vietnamese (people|nationals?|citizens?|teachers?)\b|",
        r"\b(eu|europeans?|filipinos?|filipinas?|philippines)\s*(&|and|\/|or)\s*(filipinos?|filipinas?|philippines|",
        r"native|nes|eu|europeans?)\b|",
        r"\b(only|chi) (filipinos?|europeans?|eu|nes|westerners?)\b|",
        r"[\[(]\s*(expats?|foreigners?|foreign|non.?vietnamese)( (teachers?|candidates?|applicants?))?[ -]only\s*[\])]|",
        r"\bwesterne?r?s\b|\bwesterner\b|",
        r"\b(european|western|american|british|native.?speaking country) (educational |education |",
        r"cultural )?background\b|",
        r"\b(americans?|british|canadians?|australians?|irish|south africans?|filipinos?|europeans?) (native |english |",
        r"native english )?(speakers?|hosts?|persons?|people)\b|",
        r"\b(us|usa|uk|ca|au|aus|nz|ie|ire|za|can|american|british|canadian|australian)( ?[/,] ?| or | and )(us|usa|uk|",
        "ca|au|aus|nz|ie|ire|za|can|american|british|canadian|australian)( ?[/,] ?| or | and )(us|usa|uk|ca|au|aus|nz|",
        r"ie|ire|za|can|american|british|canadian|australian)\b|",
        r"\b(7|seven|six|6) native (english )?(speaking )?countries\b|",
        r"\bgiao vien (philippines|phi|chau au|au my|anh my|nam phi)\b|",
        r"\bgv (phi|chau au|au my)\b",
    );
    PERSON_ASK = concat!(
        r"\b(non.?(muslim|christian|buddhist|hindu)|(muslims?|christians?|buddhists?) only)\b|",
        r"\b(nguoi |giao vien |gv )?da (trang|den|mau)\b|",
        r"\b(white|black|caucasian|asian|fair.?skinned) (teachers?|people|faces?|candidates?|looking)\b|",
        r"\b(teachers?|candidates?|applicants?)( must be| should be|,)? (aged|between) (1[89]|[2-6]\d)\b|",
        r"\b(age[ds]?|do tuoi|tuoi)\s*:?\s*(from |between |tu )?(1[89]|[2-6]\d)\s*(-|to|den|toi|and)\s*([2-9]\d)\b|",
        r"\b(age|do tuoi|tuoi)\s*:?\s*(under|below|over|above|max(imum)?|no more than|less than|up to|duoi|tren|<|",
        r">)\s*([2-6]\d)\b|",
        r"\b(candidates?|applicants?|teachers?) (under|below|over|above) ([3-6]\d)( years old| y\.?o\.?)?\b|",
        r"\b(male|female)\s*,?\s*(1[89]|[2-6]\d)\s*(-|to)\s*([2-6]\d)\b",
    );
    NAMED_THING = concat!(
        r"\b(",
        nat_words!(),
        "|",
        country_words!(),
        "|western|korean|japanese|german|french|singapore(an)?|",
        r"chinese|vietnamese)\s+(international |bilingual |",
        "private )?(schools?|curricul(um|a)|programs?|programmes?|",
        "council|standards?|system|academy|university|college|",
        "qualifications?|education|textbooks?|materials|methods?|",
        "exams?|board|embassy|consulate|compan(y|ies)|clients?|",
        r"partners?|expats? community|cent(er|re)s?|branch|campus)\b",
    );
    MENTION_NATION = concat!(
        r"\b(",
        nat_words!(),
        r")\b|\b(french|germans?|chinese|japanese|koreans?|spanish|",
        "italians?|dutch|swedish|polish|portuguese|brazilians?|",
        "mexicans?|thai|malaysians?|singaporeans?|",
        "indonesians?) (native )?(teachers?|tutors?|speakers?|",
        "candidates?|applicants?|people|nationals?|only|",
        r"preferred)\b|\bwestern (teachers?|people|candidates?|",
        r"applicants?|faces?|speakers?|looking)\b|\b(white|black|",
        "fair.?skinned|light.?skinned) (people|teachers?|skin|faces?|",
        r"candidates?)\b",
    );
    MENTION_COUNTRY = concat!(
        r"\b(",
        country_words!(),
        r")\b",
    );
    MENTION_PASSPORT = concat!(
        r"\bpassports? (holders?|from|of)\b|",
        r"\bcountr(y|ies) of (passport|origin|birth|citizenship)\b|",
        r"\bpassport countr(y|ies)\b|\bcitizens? (of|from)\b",
    );
    MENTION_GENDER = concat!(
        r"\b(fe)?males?\b|\b(wo)?man\b|\b(wo)?men\b|\blad(y|ies)\b|",
        r"\bgirls?\b|\bguys?\b|\bgentlem[ae]n\b|",
        r"\b(gv|giao vien|co giao|thay giao|ung vien|uu tien) (nu|nam)\b|",
        r"\bgioi tinh\b|\bgender\b|\bsex\b",
    );
    MENTION_AGE = concat!(
        r"\b(candidates?|applicants?|teachers?|you)\b[^.!?\n]{0,30}\b(aged?|years? old)\b|",
        r"\b(aged?|tuoi|do tuoi)\s*:?\s*(from |between |tu |under |below |over |max(imum)? )?(1[89]|[2-9]\d)\b|",
        r"\b(age limit|maximum age|max age|age requirement|age range)\b",
    );
    MENTION_LOOKS = concat!(
        r"\b(good.?looking|attractive (appearance|looks?)|appearance|handsome|height|weight|photo of yourself|",
        r"full.?body)\b",
    );
    GENDER_OTHER = concat!(
        r"\b(fe)?males? (and (fe)?males? )?(students?|learners?|kids|children|pupils|class(es)?)\b|",
        r"\bgirls?'?s? (school|class(es)?)\b|",
        r"\b(years?.?olds?|my|our|a|the|his|her|little) (girls?|boys?|daughters?|sons?)\b|",
        r"\b(hi|hello|hey|you|thanks|thank you) guys\b|\bguys[!,]|",
        r"\bboys and girls\b|\bgirls and boys\b|",
        r"\b(fe)?male (and|or|&|\/) (fe)?male\b|\ball genders?\b|",
        r"\bwomen'?s (day|month)\b",
    );
    AGE_OTHER = concat!(
        r"\b(learners?|students?|kids?|children|child|pupils?|sons?|daughters?|boys?|girls?|babies|toddlers?|hoc sinh|",
        r"be|tre)\b[^.!?\n]{0,12}\b(aged?|years?.?old|\d+ (months?|years?))\b|",
        r"\byears?.?olds? (boys?|girls?|sons?|daughters?|child|children|kids?|students?|learners?)\b",
    );
    EXCLUSIVE_GENDER = concat!(
        r"\b(gender|sex|gioi tinh|requirements?|yeu cau)\s*:?\s*(-\s*)?((fe)?males?|nu|nam)\b(?!\s*(or|and|&|\/|hoac|va|",
        r",)\s*((fe)?males?|nu|nam)\b)|",
        r"\b(need|needs|looking for|want|wanted|hiring|require|requires|prefer|seeking)\b[^.!?\n]{0,30}\b(an? |",
        r"\d+ )?(?<!\b(fe)?males?\s*(or|and|&|\/)\s*)(fe)?males?\b(?! (or|and|&|\/) (fe)?male)|",
        r"\b(fe)?males? (only|preferred|priority|prior)\b|\bfemail\b|",
        r"\b(gv|giao vien|co giao|thay giao) (nu|nam)\b|",
        r"\buu tien (gv |giao vien )?(nu|nam)\b",
    );
    INCLUSIVE_GENDER = concat!(
        r"\b(fe)?male (and|or|&|\/) (fe)?male\b|\ball genders?\b|",
        r"\bany gender\b|\bregardless of gender\b|",
        r"\bgioi tinh\s*:?\s*(nam|nu)\s*(\/|va|hoac|&|,)\s*(nu|nam)\b|",
        r"\b(nam|nu)\s*(\/|va|hoac|&)\s*(nu|nam)\b|",
        r"\bkhong (yeu cau|phan biet) gioi tinh\b",
    );
    TEACHER_PAYS = concat!(
        r"\bpaid upfront\b|",
        r"\bupfront (fees?|payments?|costs?|deposits?)\b|",
        r"\b(fees?|deposits?) (must|should|has to|have to|needs? to|will) be paid (upfront|in advance|before|",
        r"by (the )?(teachers?|candidates?|applicants?|you))\b|",
        r"\b(pay|paid|transfer) (a |the )?(deposit|registration fee|placement fee|application fee|training fee)\b",
    );
    PERSON_AGE = concat!(
        r"\b(max(imum)?|under|below|not over|no older than|up to|over|above|at least|min(imum)?|duoi|tren|",
        r"khong qua)\.?\s*:?\s*(1[89]|[2-9]\d)\s*(years? old|yrs? old|y\.?o\.?|tuoi)\b|",
        r"\b(1[89]|[2-6]\d)\s*(-|–|~|den|toi|to)\s*([2-6]\d)\s*(tuoi|years? old)\b",
    );
    STUDENTS_BEFORE = concat!(
        r"\b(students?|learners?|kids?|children|pupils?|class(es)?|adults?|working professionals|working adults|",
        r"hoc sinh|hoc vien|sinh vien|nguoi lon|nguoi di lam|cac be|cho be|day be|tre em|tre)\b[^.!?\n]{0,20}$",
    );
    WORK_ABROAD = concat!(
        r"\b(teach|teaching|jobs?|positions?|schools?) (in|at) (china|korea|japan|taiwan|thailand|cambodia|dubai|uae|",
        r"saudi arabia|qatar|kuwait|oman|spain|turkey)\b",
    );
    IN_VIETNAM_WORD = r"\b(vietnam|viet nam|hcmc|saigon|hanoi|ha noi|da nang)\b";
    SEEKER = concat!(
        r"\b(i am|i'm|im)\s+(?!(currently |now |urgently |still )?(looking|seeking|searching|hiring|in need|needing|",
        r"need|recruiting|trying|writing|posting|sharing|asking)\b)(an? |the )?([a-z-]+ ){0,4}(teachers?|tutors?|",
        r"educators?)\b(?! (for|needed|wanted))|",
        r"\b(i am|i'm|im|i) (currently |actively |now )?(looking|seeking|searching) for (an? )?((new|teaching|tutoring|",
        "english|esl|full.?time|part.?time|online|weekend|evening|cover|private|long.?term|stable|or|and|",
        r"\/) )*(teaching |tutoring )?(jobs?|work|positions?|roles?|opportunit(y|ies)|classes|students|employment)\b|",
        r"\b(teachers?|tutors?|educators?) (is |are )?(available|looking for (a |an )?(job|position|work|role|",
        "opportunit))|",
        r"\b(available|free) (for|to (take|do|teach)) (cover|classes|work|teaching|tutoring|private|substitut)|",
        r"\bi need a job\b|\bi can teach (you|your)\b|",
        r"\bmy (cv|resume)\b|\b(hire|dm) me\b|\byou'?ve found one\b|",
        r"\bopen to (new )?(opportunities|offers)\b|",
        r"\brelocat(e|ing) to vietnam\b|\btim viec\b|",
        r"\bcan tim (viec|lop)\b",
    );
    EMPLOYER_VOICE = concat!(
        r"\bwe('re| are) (hiring|recruiting)\b|",
        r"\bwe('re| are) (looking for|seeking|in need of)\b[^.!?\n]{0,40}\b(teachers?|tutors?|instructors?|lecturers?|",
        r"educators?|candidates?|staff)\b|",
        r"\bnow hiring\b|",
        r"\bour (center|centre|school|academy|company|kindergarten|campus|branch)\b|",
        r"\bjob description\b|\btuyen (dung|gap|giao vien|gv)\b",
    );
    TEACH_SUBJECT = r"\b(esl|efl|tefl|ielts|toeic|cambridge|phonics)\b";
    ASSISTANT_ONLY = r"\b(teaching assistants?|teacher'?s? assistants?|ta|tas|tro giang|tro ly|interns?|internship|thuc tap)\b";
    TEACHER_NOUN = concat!(
        r"\b(teachers?|tutors?|lecturers?|educators?|homeroom|giao vien|gv)\b|",
        r"\b(english|esl|efl|ielts|toeic|toefl|language|phonics|cambridge|speaking|communication|kids?) (trainers?|",
        r"coach(es)?|instructors?)\b|",
        r"\b(trainers?|coach(es)?|instructors?)\b[^.!?\n]{0,25}\b(english|esl|ielts|phonics)\b|",
        r"\binstructors?\b[^.!?\n]{0,25}\b(kindergarten|preschool|young learners?)\b|",
        r"\b(kindergarten|preschool|young learners?) (english )?(trainers?|instructors?)\b",
    );
    ASSISTANT_PHRASE = r"\b(teaching assistants?|teacher'?s? assistants?|tro giang|tro ly|interns?|internship|thuc tap)\b";
    ABOUT_TEACHERS_PHRASE = concat!(
        r"\b(teachers?|tutors?) (recruitment|recruiting|sourcing|placement|hiring|training|support|",
        "relations?) (specialists?|officers?|executives?|consultants?|managers?|coordinators?|partners?|leads?|",
        r"associates?|staff)\b",
    );
    NON_TEACHING_ROLE = concat!(
        r"\b(sales|admissions?|marketing|consultants?|counsel+ors?|receptionists?|managers?|coordinators?|accountants?|",
        "administrative|admin staff|customer (service|care)|telesales|recruiters?|officers?|executives?|drivers?|",
        r"nann(y|ies)|babysitters?|chefs?|cleaners?)\b",
    );
    HIRING_CUE = concat!(
        r"\b(hiring|recruiting|need(s|ed)?|looking for|seeking|searching for|require(s|d)?|want(s|ed)?|",
        r"in need of)\b[^.!?\n]{0,60}\b(teachers?|tutors?|instructors?|lecturers?|educators?)\b|",
        r"\b(teachers?|tutors?|instructors?|lecturers?) (wanted|needed|required|positions?|vacanc(y|ies)|recruitment|",
        r"job)\b|",
        r"\bjob (opening|vacancy|offer|description)\b|",
        r"\b(positions?|vacanc(y|ies)) (available|open)\b|",
        r"\btuyen\b[^.!?\n]{0,40}\b(giao vien|gv)\b|",
        r"\bcan (gap |tuyen )?(giao vien|gv)\b",
    );
    DISCUSSION = concat!(
        r"\b(does|can|has|have|did|would) anyone\b|",
        r"\banyone (know|recommend|tried|had|here)\b|",
        r"\b(any|some) (advice|tips|recommendations?)\b|\bquestion\b|",
        r"\bwhat do you (think|guys)\b",
    );
    COVER = concat!(
        r"\bcover(ing)? (teachers?|class(es)?|lessons?|shifts?|sessions?|(for )?(a|an|my|our|the|this|one|two|",
        r"\d+) (class|classes|lesson|lessons|teacher|kids|session|shift|week|day))\b|",
        r"\bsomeone to (cover|sub|take|teach) (my|our|a|the)\b|",
        r"\b(need|needs|needed|looking for|urgent|require|seeking) (an? |one |\d+ )?(cover|sub|substitute)\b|",
        r"\bsubstitute (teachers?|class(es)?|lessons?|teaching)\b|",
        r"\bsub teachers?\b|\b(day|giao vien|gv) thay\b|",
        r"\bthay (giao vien|gv|lop|tiet)\b",
    );
    TEACHER_SWAP = concat!(
        r"\b(i|i'm|im) (need|looking for|am looking for) (someone|a teacher|a sub|a cover|cover)\b.{0,40}\b(my|",
        r"for me)\b|",
        r"\bcover (my|for my) (class|classes|lesson|lessons|shift)\b|",
        r"\b(can't|cannot|can not|won't be able to) (make|teach|attend) (it|my|the)\b|",
        r"\bmy (class|classes|lesson|lessons|students) (on|this|tomorrow|today|tonight)\b",
    );
    PARENT = concat!(
        r"\b(my|our) (son|daughter|kids?|child|children|boy|girl|little one)\b|",
        r"\b(con (toi|minh|em|nha)|phu huynh|be nha)\b|",
        r"\btutor for (my|our)\b",
    );
    SCHOOL = concat!(
        r"\b(english|language|foreign language|ielts|kids|learning) (center|centre|school|academy|club|institute)\b|",
        r"\b(trung tam|truong|he thong|anh ngu|ngoai ngu)\b|",
        r"\b(international|bilingual|private|public|primary|secondary|high|kindergarten|preschool|montessori) (school|",
        r"kindergarten|kindy)\b|",
        r"\b(our|the) (center|centre|school|academy|campus|campuses|company|branch|branches|students)\b|",
        r"\b(academy|college|university|institute|edu|education)\b",
    );
    AGENCY = concat!(
        r"\b(recruit(er|ers|ment agency)|agency|on behalf of|my clients?|our (partner|client) schools?|placement|",
        r"headhunt(er|ing)?)\b",
    );
    ENGLISH_NAMED = r"\b(english|esl|efl|ielts|toeic|toefl|phonics|cambridge|tieng anh)\b";
    LANGUAGE_TAUGHT_1 = concat!(
        r"\b(?:teach(?:ing)?|tutor(?:ing)?) (",
        other_languages!(),
        r")(?=\s*(?:$|[.!?;:)]|(?:lessons?|as a (?:second|foreign) language)\b|for (?:\d|(?:a|an|my|our|your|his|her|",
        r"their|beginners|adults|foreigners|expats)\b)|to (?:foreigners|expats|beginners|adults|my|our|your|his|her|",
        r"their)\b))",
    );
    LANGUAGE_TAUGHT_2 = concat!(
        r"(?:\b(?:a|an) |(?:^|[.!?:;•\n]|\d[.)]) *)(",
        other_languages!(),
        r") (?:language )?tutor(?=\s*(?:$|[.!?;:)]|(?:for|who|needed|wanted|required)\b|to (?:teach|tutor|speak|",
        r"practi[cs]e)\b))",
    );
    LANGUAGE_TAUGHT_3 = concat!(
        r"\b(?:give|giving|provide|providing|teach|teaching) (",
        other_languages!(),
        r") (?:language )?(?:lessons?|courses?)\b",
    );
    LANGUAGE_TAUGHT_4 = concat!(
        r"\b(?:teachers?|tutors?|instructors?) of (",
        other_languages!(),
        r")(?=\s*(?:$|[.!?;:)]|as a (?:second|foreign) language\b))",
    );
    LANGUAGE_TAUGHT_5 = concat!(
        r"\b(",
        other_languages!(),
        r") language (?:teachers?|tutors?)\b",
    );
    ENGLISH_TAUGHT = concat!(
        r"\b(english (teachers?|tutors?|class(es)?|lessons?|courses?|cent(er|re)s?|schools?|programm?e?s?|curriculum)|",
        "teach(ing)? english|to speak english|native english|english (native )?speakers?|(teachers?|",
        r"tutors?) of english|esl|efl|ielts|toeic|toefl|phonics|cambridge|tieng anh)\b",
    );
    LANGUAGE_WORD = concat!(
        "^(",
        other_languages!(),
        ")$",
    );
    NOT_LETTERS = "[^a-z]+";
    OTHER_ACTIVITY = concat!(
        r"\b(piano|guitar|violin|drums|music|singing|art|drawing|painting|dance|dancing|ballet|swimming|swim|football|",
        "soccer|basketball|tennis|badminton|volleyball|yoga|chess|martial arts|taekwondo|karate|judo|boxing|cooking|",
        r"lifeguard|gymnastics)\b",
    );
    OTHER_ACADEMIC_TITLE = concat!(
        r"\b(economics|psychology|history|geography|sociology|philosophy|politics|humanities|global perspectives|",
        "accounting|business studies|business administration|business management|human resources|digital media|",
        "animation|graphic design|drama|theatre|theater|physical education|pe|social studies|religious studies|law|",
        "marketing|finance|engineering|nursing|hospitality|artificial intelligence|data science|machine learning|",
        r"ai (lecturers?|trainers?)|social sciences?|political science)\b",
    );
    TEACHABLE_TITLE = concat!(
        r"\b(english|esl|efl|tefl|tesol|celta|ielts|toeic|toefl|phonics|tieng anh|anh van|anh ngu|conversation|speaking|",
        "language|stem|math|maths|mathematics|science|physics|chemistry|biology|steam|robotics|coding|computer science|",
        r"computing|ict)\b",
    );
    ROLE_WORD_EN = r"\b(teachers?|lecturers?|tutors?|instructors?|trainers?|educators?|professors?)\b";
    ROLE_WORD = r"\b(teachers?|lecturers?|tutors?|instructors?|trainers?|educators?|professors?|giao vien)\b";
    EMPLOYER_PHRASE = concat!(
        r"\b(english|language|foreign language|ielts|esl)( (language|english))? (schools?|centres?|centers?|academy|",
        r"academies|institutes?|colleges?)\b",
    );
    TITLE_SEPARATOR = r"\s+[—–|·]\s+|\s+-\s+";
    TITLE_AT = r"\s(?:at|@)\s";
    TITLE_LANGUAGE_ROLE = concat!(
        r"\b(mandarin|cantonese) (?:teachers?|tutors?|lecturers?|instructors?)\b|\b(",
        other_languages!(),
        r") language (?:teachers?|tutors?|lecturers?|instructors?)\b",
    );
    FOREIGNERS_ONLY_TITLE = concat!(
        r"\b(expats?|foreigners?|foreign|non.?vietnamese)( (teachers?|candidates?|applicants?|nationals?))?[ -]only\b|",
        r"\bonly (expats?|foreigners?|foreign (teachers?|candidates?|applicants?|nationals?)|non.?vietnamese)\b",
    );
    VIETNAMESE_ONLY = r"\bvietnamese (teachers?|candidates?|applicants?|nationals?|citizens?)[ -]only\b";
    VIETNAMESE_TAUGHT = concat!(
        r"\b(vietnamese (language )?(teachers?|tutors?|lessons?|classes?)|teachers? of vietnamese|",
        r"teach(ing)? vietnamese|learn(ing)? vietnamese|day tieng viet|tieng viet cho nguoi nuoc ngoai)\b",
    );
    ENGLISH_CLASS = r"\benglish (teachers?|tutors?|classes?|lessons?)\b";
    NOT_AN_OFFER_HEAD = concat!(
        r"\b(beware|scammers?|scam alert|warning|blacklist(ed)?|fraud(ulent)?)\b|",
        r"\b(document|legal|visa|work permit|trc|translation|notari[sz]ation|",
        r"legali[sz]ation)\b[^.!?\n]{0,40}\b(services?|processing|assistance)\b",
    );
    VOLUNTEER = r"\bvolunteer(s|ing)?\b";
    PAID_CUE = r"\b(paid|salary|vnd|usd|per hour|\/h|\d+k)\b";
    POST_A_JOB = r"\bpost (a|your) (job|vacanc(y|ies))\b";
    CLASS_WORD = r"\b(class|classes|lesson|lessons|students|kids|learners|lop|tiet)\b";
    HASHTAG = "#[a-z0-9_]+";
    ONLINE_WORK = concat!(
        r"\bonline (and |or |\/ ?)?(offline )?(english )?(class|classes|lessons?|teaching|teachers?|tutors?|tutoring|",
        r"jobs?|positions?|sessions?|courses?|students)\b|",
        r"\b(teach|teaching|tutoring|classes|lessons) (english )?online\b|",
        r"\b(via|on|through) (zoom|google meet|teams|skype)\b|",
        r"\bremote (teaching|job|position|work)\b|\bwork from home\b|",
        r"\b(day|hoc|lop) truc tuyen\b",
    );
    FULL_TIME_WORD = r"(?<!\bnot (a )?)\b(full.?time|fulltime)\b|\btoan thoi gian\b|\bnot (a )?part.?time\b";
    CONTRACT_TERM = concat!(
        r"\b(12|twelve|6|six|9|nine|10|ten)[ -]month contract\b|",
        r"\b(1|one|2|two)[ -]years? contract\b|",
        r"\b(annual|yearly) contract\b",
    );
    SHORT_DAYS = r"\b(one|two|three|1|2|3) days? ?(a |per |each |\/ ?)week\b(?! off)|\b(once|twice) (a|per) week\b";
    SHORT_DAY = r"\b(\d(?:[.,]\d)?) ?(?:hours?|hrs?|h|tieng|gio) ?(?:a|per|each|\/|mot) ?(?:day|ngay)\b";
    DAY_RANGE = concat!(
        r"\b(mon(?:day)?|tue(?:s(?:day)?)?|wed(?:nesday)?|thu(?:rs(?:day)?)?|fri(?:day)?|sat(?:urday)?|",
        "sun(?:day)?) ?(?:to|-) ?(mon(?:day)?|tue(?:s(?:day)?)?|wed(?:nesday)?|thu(?:rs(?:day)?)?|fri(?:day)?|",
        r"sat(?:urday)?|sun(?:day)?)\b",
    );
    NOT_THE_TEACHING = concat!(
        r"\b(training|orientation|induction|break|lunch|off|holidays?|leave|meetings?|office|paid|pay|payment|salary|",
        r"prep|preparation|planning|marking|grading|clubs?|activities|duty|duties|commute|commuting|supervision)\b",
    );
    TIME_SPAN = concat!(
        r"\b(\d{1,2})(?:[:h](\d{2})|(h))? ?(am|pm|sang|chieu|toi)?\s*(?:-|to|den|~)\s*(\d{1,2})(?:[:h](\d{2})|",
        r"(h))? ?(am|pm|sang|chieu|toi)?\b",
    );
    PM_WORD = "^(pm|chieu|toi)$";
    DURATION_AFTER = r"^\s*(\/|per|a|each|mot)\s*(day|ngay|week|tuan|buoi|session|class|lesson)\b";
    OFFICE_HOURS = r"\boffice hours\b";
    WEEKLY = concat!(
        r"\b(\d{1,2}(?:[.,]\d)?)(?: ?(?:-|to) ?(\d{1,2}(?:[.,]\d)?))? ?(hours|hrs|h|classes|lessons|sessions|",
        r"periods)( per | a | ?\/ ?| each )(week|wk)\b",
    );
    HOURS_WORD = "^(hours|hrs|h)$";
    PART_TIME_WORD = concat!(
        r"(?<!\bnot (a )?)\b(part.?time|parttime)\b|",
        r"\bnot (a )?full.?time\b|\bban thoi gian\b|",
        r"\b(weekend|evening) (only|teachers?|tutors?|jobs?|work|positions?)\b",
    );
    EVENING_CLASSES = r"\b(weekend|evening) (classes|shifts?)\b";
    WEEKDAYS = r"\b(monday|mon) (to|-) (friday|fri)\b|\b40 (hours|hrs)\b";
    PRIVATE_LESSONS = concat!(
        r"\bprivate (tutor|tutoring|lessons?|class(es)?|students?)\b|",
        r"\b1.on.1\b|\bone.on.one\b|\b1 ?- ?1\b|\bgia su\b|",
        r"\bday kem\b|\btutor for (my|our|a)\b",
    );
    WE_ARE = r"\bwe('re| are)\b";
    NOT_WORD = "[^a-z0-9]+";
    VINH_ALONE = concat!(
        r"(?<!\btra )\bvinh\b(?! (phuc|yen|long|loc|hao|linh|bao|thanh|tuong|hung|chau|thuan|hai|hoa|hiep|ninh|tho|tan|",
        r"kim|quang|son|xuan|trach|lac|binh|phu|cuu|hau|phong|trung|khanh|nguyen|loi|cuong|hien|truong)\b)",
    );
    DISTANCE_FROM = concat!(
        r"\b\d+(\.\d+)?\s*(km|kms|kilometers?|kilometres?|minutes?|mins?|hours?|hrs?|h)\b[^.!?\n()]{0,15}?\b(from|",
        r"away from)\s+(the\s+)?((?!(in|at|near|and|or|of|inside|within)\b)[a-z]+\s*){1,4}",
    );
    DISTANCE_TO = concat!(
        r"\b\d+(\.\d+)?\s*(km|kms|kilometers?|kilometres?|minutes?|mins?)\b[^.!?\n()]{0,15}?\bto\s+(the\s+)?((?!(in|at|",
        r"near|and|or|of|inside|within)\b)[a-z]+\s*){1,4}",
    );
    BUSINESS_QUARTER = r"\b(start|starting|starts|by|until|end of|before|after|early|late|mid|during|next|this|from)\s+q[1-4]\b";
    STREET_AFTER = r"^\s*(street|st|road|rd|avenue|ave|boulevard|blvd)\b";
    STREET_BEFORE = r"\b(duong|pho|street|st)\s*$";
    UNIT_HOUR = r"^ ?(\/ ?|per |a |an |each |mot |1 )?(h|hr|hrs|hour|hours|gio|tieng|60 ?(min|mins|minutes|phut))\b";
    UNIT_SESSION = concat!(
        r"^ ?(\/ ?|per |a |an |each |mot |1 )?(session|sessions|class|classes|lesson|lessons|buoi|tiet|ca|slot|shift|",
        r"90 ?(min|mins|minutes|phut)|45 ?(min|mins|minutes|phut))\b",
    );
    UNIT_DAY = r"^ ?(\/ ?|per |a |an |each |mot )?(day|ngay)\b";
    UNIT_MONTH = r"^ ?(\/ ?|per |a |an |each |mot )?(month|months|mo|thang|net\/month|gross\/month)\b";
    BENEFIT_WORD = benefit_word!();
    PAY_WORD = pay_word!();
    TOTAL_WORD = r"\b(totals?|totaling|totalling|in total|all.in)\b";
    PACKAGE = concat!(
        pay_word!(),
        r"\s*(\+|&|and|plus|incl\.?(?![a-z])|including|after|before|net of|\()\s*(?:[a-z.&]+\s+){0,2}",
        benefit_word!(),
    );
    MONEY = concat!(
        r"(\$ ?|usd ?)?(\d{1,3}(?:[.,]\d{3})+|\d+(?:[.,]\d+)?) ?(millions|million|mil(?![a-z])|m(?![a-z0-9²])|",
        r"trieu|tr(?![a-z])|thousand|nghin|ngan|k(?![a-z]))?( ?(vnd|vnđ|dong|d\b|usd|\$))?(\s*(-|~|to|den)\s*(\$ ?|",
        r"usd ?)?(\d{1,3}(?:[.,]\d{3})+|\d+(?:[.,]\d+)?) ?(millions|million|mil(?![a-z])|m(?![a-z0-9²])|trieu|",
        r"tr(?![a-z])|thousand|nghin|ngan|k(?![a-z]))?( ?(vnd|vnđ|dong|d\b|usd|\$))?)?",
    );
    PAY_CUE = concat!(
        r"\b(salary|pay|paid|rate|wage|luong|thu nhap|muc luong|offer|compensation|vnd|usd|per hour|\/h|\/hour|million|",
        r"trieu|tr\b|k\/)",
    );
    USD_SIGN = r"usd|\$";
    PHONE_START = r"^0\d";
    GROUPED = r"^\d{1,3}([.,]\d{3})+$";
    DONG = r"vnd|vnđ|dong|\bd\b";
    DISTANCE_AFTER = r"^\s*(from|away|to|walk|walking|far|distance|x\b|\*)";
    PAY_BEFORE = r"\b(salary|pay|paid|rate|wage|luong|thu nhap|muc luong|offer|compensation|income|package|earn)\b[^.!?\n]{0,15}$";
    MILLION = "^(tr|trieu|m|mil|million|millions)$";
    THOUSAND = "^(k|nghin|ngan|thousand)$";
    DAY_SUN = concat!(
        r"\b(sunday|chu nhat)\b|",
        r"\bsun\b(?=\s*(-|to|,|\d|\/|morning|afternoon|evening|night|am\b|pm\b))|",
        r"\bcn\b(?! (degree|bang|nganh|su pham))",
    );
    DAY_MON = r"\b(monday|thu 2|thu hai|t2)\b|\bmon\b(?=\s*(-|to|,|\d|\/|morning|afternoon|evening|night|am\b|pm\b))";
    DAY_TUE = r"\b(tuesday|tues?|thu 3|thu ba|t3)\b";
    DAY_WED = r"\b(wednesday|wed|thu 4|thu tu|t4)\b";
    DAY_THU = r"\b(thursday|thurs?|thu 5|thu nam|t5)\b";
    DAY_FRI = r"\b(friday|fri|thu 6|thu sau|t6)\b";
    DAY_SAT = concat!(
        r"\b(saturday|thu 7|thu bay|t7)\b|",
        r"\bsat\b(?! (class|classes|prep|preparation|tutor|tutoring|tutors|math|maths|reading|writing|exam|exams|test|",
        "tests|score|scores|teacher|teachers|course|courses|verbal|program))",
    );
    NUMERIC_DATE = concat!(
        r"\b(\d{1,2})\/(\d{1,2})(?:\/(\d{2,4}))?\b(?! ?(?::|am|pm|h\b))(?!\s*(?:class|classes|lessons?|students|kids|",
        r"sessions?|days|weeks|hours|times|people|teachers|support|service)\b)|",
        r"\b(\d{1,2})\.(\d{1,2})\.(\d{4})\b",
    );
    ALWAYS_OPEN = r"^24\/7$";
    NOT_THE_DATE_BEFORE = r"\b(grades?|lop|level|year|unit|book|class|posted|updated|published|dang ngay|dang)\s*:?\s*(on\s*)?$";
    MONTH_NAME_DATE = concat!(
        r"\b",
        month_word!(),
        r"\.? (\d{1,2})(st|nd|rd|th)?\b|\b(\d{1,2})(st|nd|rd|th)? ",
        month_word!(),
        r"\b",
    );
    TODAY = r"\b(today|tonight|this (morning|afternoon|evening)|hom nay|toi nay|chieu nay|sang nay)\b";
    TOMORROW = r"\b(tomorrow|tmr|tmrw|ngay mai)\b";
    PM_AFTER = r"^\s*(toi\b(?!\s*\d)|chieu|in the (evening|afternoon)|at night|tonight|this (evening|afternoon))\b";
    AM_AFTER = r"^\s*(sang|in the morning|this morning)\b";
    TIME_RANGE = concat!(
        r"\b(\d{1,2})(?::(\d{2})|h(\d{2})?)?\s*(am|pm)?\s*(?:-|to|den|toi)\s*(\d{1,2})(?::(\d{2})|h(\d{2})?)?\s*(am|",
        r"pm)?\b",
    );
    CLOCK_TIME = r"\b(\d{1,2})(?::(\d{2})|h(\d{2})?)? ?(am|pm|a\.m\.|p\.m\.)?\b";
    CLOCK_MARK = "[:h]|am|pm";
    AT_BEFORE = r"\b(at|luc)\s*$";
    POSTED_BEFORE = r"\b(posted|updated|published|dang)( at| luc)?\s*$";
    BARE_HOUR = r"^\d{1,2}h$";
    START_BEFORE = r"\b(at|from|luc|tu|starts?|starting|bat dau|vao)\s*$";
    THIS_EVENING = r"\b(tonight|this evening|toi nay|buoi toi)\b";
    THIS_AFTERNOON = r"\b(this afternoon|chieu nay|buoi chieu)\b";
    THIS_MORNING = r"\b(this morning|sang nay|buoi sang)\b";
    MORNING = r"\bmorning\b";
    AFTERNOON = r"\bafternoon\b";
    EVENING = r"\b(evening|night)\b";
    PREFERRED = concat!(
        r"\b(preferred|prefered|preferabl[ey]|a plus|is a plus|an advantage|advantageous|nice to have|bonus|desirable|",
        r"ideally|uu tien)\b",
    );
    REQUIRED = r"\b(required|requirements?|must|mandatory|essential|necessary|needed|need to|have to|bat buoc|yeu cau)\b";
    CLAUSE_BREAK = r"[.,!?;\n•*✓✔➤►]|\s[-–]\s|\s\d[/)]\s";
    MIN_YEARS = concat!(
        r"\b(at least |min(?:imum)?\.?:? )?(?:over |more than )?(\d{1,2})(?: ?(?:-|to|~) ?\d{1,2})?\+? ?(?:years?|yrs?|",
        r"nam)(?:'?s?)? (?!old\b)(?:of |in )?(?:",
        experience_word!(),
        r"[ -]){0,3}(?:experience|exp|kinh nghiem)\b",
    );
    OWN_YEARS = concat!(
        r"\b(i|i'?ve|we|we'?ve|my|our (?!(teachers?|tutors?|candidates?|applicants?|staff)\b)[a-z]+)( also| now|",
        " already)? (have|has|bring|brings|boast|boasts)( (over|more than|almost|nearly|about|around))? $",
    );
    SCHOOL_WITH = concat!(
        r"\b(academy|school|centre|center|company|institute|organi[sz]ation|group|brand|business|system|we|",
        r"us)\b,? with (over|more than|almost|nearly) $",
    );
    WITH_OVER = concat!(
        r"(?<!\b(teachers?|tutors?|candidates?|applicants?|you|someone|educators?|instructors?|speakers?|graduates?|",
        r"holders?|people|persons?|individuals?|professionals?|those|anyone) )\bwith (over|more than|almost|nearly) $",
    );
    QUANTIFIER = "^(over|more than) ";
    ASIDE = r"\([^()]{0,80}\)";
    BARE_PREFERENCE = r"^\(\s*(preferred|prefered|preferabl[ey]|a plus|is a plus|an advantage|desirable|ideally|nice to have)\s*\)$";
    REQUIREMENTS_WORD = r"\b(requirements?|required|must|qualifications?|criteria)\b";
    AGED_BEFORE = r"\bage[ds]? $";
    C1_LEVEL = r"\b(cefr )?c1( ?(\/|or|-) ?c2)?\b|\bc2\b";
    CERTIFICATE_WORD = r"\b(certificates?|certification|certified|proficiency)\b";
    ENGLISH_WORD = r"\benglish\b";
    ASKING_WORD = r"\b(applicants?|candidates?|teachers?|you|must|required|requirements?|need(ed)? to|should)\b";
    LEVEL_NEAR = r"\b(english|certificates?|certification|cefr|proficiency|level)\b";
    BUILDING_BEFORE = r"\b(block|tower|building|toa|lo|apartment|floor|room|zone|khu|lot|park)\s*$";
    LOWER_LEVEL = r"\b(a1|a2|b1|b2)\b";
    COURSE_BEFORE = r"\b(students?|learners?|pupils?|prepare|preparing|classes|courses)\b[^.!?;\n]{0,25}$";
    TEACH_BEFORE = r"\b(teach|teaching|tutor|tutoring)\s+(a |an |the |our )?$";
    COURSE_AFTER = concat!(
        r"^\s*(\/ ?c2 )?(advanced|proficiency|exams?|tests?|class(es)?|courses?|levels? (class(es)?|students|",
        r"courses?))\b",
    );
    WELCOME_AFTER = r"^[^.!?;\n]{0,30}\b(are |is )?(welcome|welcomed)\b";
    NEGATED_BEFORE = concat!(
        r"\b(no|not|without|never|don'?t need|do not need|doesn'?t need|does not need|no need (for|of|to have)|",
        r"khong can|khong yeu cau|khong bat buoc)\s+(an? |any |the )?$",
    );
    NEGATED_AFTER = concat!(
        r"^\s*(is |are )?(:\s*)?(not|isn'?t|aren'?t|no longer)\s+(required|necessary|needed|a must|mandatory|compulsory|",
        r"essential|a requirement)\b|",
        r"^\s*(:\s*)?(not required|not necessary|not needed|optional)\b",
    );
    PROVIDED_BEFORE = concat!(
        r"\b(provide|provides|provided|offer|offers|offering|free|sponsor|sponsors|sponsored|pay for|pays for|cover|",
        r"covers|help (you )?(get|obtain)|support (you )?(to get|getting|with))\s+(you |your |our |a |an |the |",
        "free )?(own )?$",
    );
    PROVIDED_AFTER = concat!(
        r"^\s*(training|course|courses|certification course|program|programme)?\s*(is |are |will be )?(provided|offered|",
        r"available|included|sponsored|supported|paid for|for free)\b",
    );
    STUDENT_NOUN = r"\b(students?|pupils?|learners?|undergraduates?)\b";
    APPLICANT_NOUN = r"\b(teachers?|tutors?|candidates?|applicants?|you|educators?|instructors?|lecturers?|speakers?)\b";
    REQUIRED_AFTER = r"^\W{0,3}(is |are )?(required|needed|a must|mandatory|essential)\b";
    HEADING_WORD = r"\b(requirements?|qualifications?|criteria|looking for)\b";
    NON_NATIVE_SHUT = concat!(
        r"\bno non[-\s]{0,2}natives?\b|",
        r"\bnon[-\s]{0,2}natives?\b[^.!?;\n]{0,30}\b(not|cannot|can'?t|won'?t|need not|needn'?t|don'?t|do not|aren'?t|",
        r"is not|isn'?t)\b[^.!?;\n]{0,20}\b(apply|accepted|considered|eligible|welcome|suitable)\b|",
        r"\bnatives? (english )?(speakers? |teachers? )?only\b",
    );
    NON_NATIVE = r"\bnon[-\s]{0,2}natives?\b";
    NATIVE_NOT_NEEDED = concat!(
        r"\b(no need|don't need|do not need|not necessarily|needn'?t) (to be )?(a )?native\b|",
        r"\bnative (english )?(speakers?|teachers?|level|english teachers?)? ?(is |are )?not (required|necessary|needed|",
        r"a must|compulsory|mandatory)\b",
    );
    NATIVE_OR_OTHER = concat!(
        r"\b(esl|efl|filipinos?|vietnamese|local|asian|any)( english)?( teachers?)?\s*(or|\/|&)\s*native\b|",
        r"\bnative( english)?( speakers?| teachers?)?\s*(or|\/)\s*(an? )?(vietnamese|local|filipinos?|esl|efl|",
        r"near.?native|fluent)\b",
    );
    NATIVE_ASK = concat!(
        r"(?<!\bnon[-\s]{0,2})\bnative (english )?(speakers?|teachers?|only|level|required|english teachers?)\b|",
        r"\bmust be (a )?native\b|\b(giao vien|gv) ban (ngu|xu)\b|",
        r"\bban ngu\b",
    );
    DEGREE_ASK = concat!(
        r"\b(bachelor'?s?|ba|bs|bsc|university|college|uni) (degree|graduate)\b|",
        r"\bdegree (holders?|is required|required|in any|needed)\b|",
        r"\b(a|any) degree\b|",
        r"\b(relevant|related|appropriate|recogni[sz]ed|accredited|teaching|education) degree\b|",
        r"\bdegree in (education|english|teaching|primary|early childhood|tesol|tefl|linguistics|(a )?(related|",
        r"relevant) (field|subject|area)|any (field|subject|discipline))\b|",
        r"\bbang (cu nhan|dai hoc)\b|\btot nghiep dai hoc\b",
    );
    TEFL_ASK = concat!(
        r"\b(tefl|tesol|celta|delta|tkt|pgce|teaching (certificate|certification|license|licence|qualification))\b|",
        r"\bchung chi (tefl|tesol|celta|su pham|giang day)\b",
    );
    MUST_BE_IN_VIETNAM = concat!(
        r"\b(must|need to|should|have to) (be|currently be|already be) (currently |already )?(based |living |located |",
        r"residing )?in (vietnam|viet nam|vn|hcmc|saigon|hanoi|ha noi|da nang)\b|",
        r"\bcurrently (living|based|residing|located) in (vietnam|viet nam|vn)\b|",
        r"\b(in.?country|local) (applicants|candidates) only\b|",
        r"\bonly (applicants|candidates) (currently )?in (vietnam|vn)\b|",
        r"\b(dang )?(o|song tai) viet nam\b",
    );
    ABROAD_OK = concat!(
        r"\b(overseas|abroad|international|offshore) (applicants|candidates|teachers) (are )?(welcome|considered|",
        r"accepted|can apply)\b|",
        r"\b(relocation|flight) (support|package|allowance|reimbursement|assistance)\b|",
        r"\bapply from (abroad|overseas|home)\b",
    );
    STAFF_CHILDREN = concat!(
        r"\b((employees?|teachers?)'s?|staff('s)?) (own )?(children|kids)\b|",
        r"\b(children|kids) of (the )?(staff|employees|teachers)\b",
    );
    AGE_RANGE = concat!(
        r"\b(?:aged?|ages|age group|from age|tu) (\d{1,2}) ?(?:-|~|to|den) ?(\d{1,2})\b(?! ?(?:gio|h\b|tieng|phut|pm|am|",
        "sang|chieu|toi|trua|:))|",
        r"\b(\d{1,2}) ?(?:-|~|to|den) ?(\d{1,2}) ?(?:years? old|yrs? old|yo|y\/o|tuoi)\b",
    );
    STUDENT_WORD = concat!(
        r"\b(students?|children|child|kids?|learners?|pupils?|class(es)?|preschool|kindergarten|tre|hoc sinh|",
        r"hoc vien)\b(?:(?!\b(teachers?|tutors?|candidates?|applicants?|you)\b)[^.!?;\n,]){0,30}$",
    );
    KIDS_WORD = concat!(
        r"\b(kids?|kindy|kindergarten|preschool|pre-school|young learners?|primary|children|toddlers?|early years|eyfs|",
        r"nursery|elementary (schools?|students|pupils|grades?)|elementary ?\/ ?(middle|secondary|high)|mam non|",
        r"mau giao|pyp|primary years programm?e|tieu hoc|thieu nhi|tre em)\b|",
        r"\b(cac|day|cho|lop|nhom|em|con|be) be\b|",
        r"\bbe (tu|lop|mam non|mau giao|\d{1,2}([ ,-]+\d{1,2})? ?(tuoi|t)\b)",
    );
    TEENS_WORD = concat!(
        r"\b(teens?|teenagers?|secondary|high school|middle school|junior high|myp|middle years programm?e|ib ?dp|",
        r"ib diploma( programm?e)?|thcs|thpt|trung hoc)\b",
    );
    ADULTS_WORD = concat!(
        r"\b(adults?|university students|working professionals|corporate|in.?company|business english|nguoi lon|",
        r"nguoi di lam|sinh vien)\b",
    );
    IELTS = r"\bielts\b";
    TOEIC_TOEFL = r"\b(toeic|toefl)\b";
    CAMBRIDGE = r"\bcambridge\b|\b(starters|movers|flyers|ket|pet|fce|cae)\b";
    PHONICS = r"\bphonics\b";
    BUSINESS_ENGLISH = r"\bbusiness english\b|\bcorporate (english|classes|training)\b";
    STEM = concat!(
        r"\b(stem|math|maths|mathematics|science|physics|chemistry|biology|steam|robotics|coding|computer science|",
        r"computing|ict)\b",
    );
    GENERAL_ENGLISH = r"\b(english|esl|efl|tieng anh|anh van|communication|conversation|speaking)\b";
    NEGATED_CUE = concat!(
        r"\b(khong can|khong yeu cau|khong bat buoc|khong nhat thiet|ko can|k can)\s+(la\s+)?(giao vien |",
        r"gv )?(nguoi )?(ban ngu|ban xu|nuoc ngoai|native)\b",
    );
    FOREIGNER_CUE = concat!(
        r"\b(giao vien|gv|thay|co) (nuoc ngoai|ban ngu|ban xu|tay|philippines|phi)\b|",
        r"\b(nguoi )?ban ngu\b|\bnative\b|",
        r"\bforeign(er|ers)?\b(?![ -]languages?\b)|\bexpats?\b|",
        r"\bnguoi nuoc ngoai (day|giang day)\b",
    );
    VI_ROLE = r"\b(giao vien|giang vien|tro giang|gv)\b";
}
