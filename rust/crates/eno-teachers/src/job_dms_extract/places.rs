//! The teach-area keys a post names, from the curated tables.

use std::sync::LazyLock;

use eno_base::district_query::districts;
use eno_base::fold::fold;
use eno_base::teachers_places::{HCMC, ONLINE, PROVINCE_PLACES, TOWN_ALIASES};
use js_compat::text::trim;

use super::languages::add;
use super::pattern::{Pattern, Units, before, cut, padded, units};
use super::patterns as p;

/// A spelling of a place and the key it stands for.
pub struct Needle {
    pub name: Pattern,
    pub key: &'static str,
    /// A short name that is also a person's or a word ("Vinh", "SG") counts only beside a word for a place.
    pub cue: Option<Pattern>,
    /// A district of Hanoi or Da Nang: it names its city unless the post is in a district of Ho Chi Minh City.
    pub via_district: bool,
}

impl Needle {
    fn new(spelling: &str, key: &'static str) -> Self {
        let name = words(spelling).replace(' ', " ?");
        Self::of(Pattern::built(format!(r"\b{name}\b")), key)
    }

    fn of(name: Pattern, key: &'static str) -> Self {
        Self {
            name,
            key,
            cue: None,
            via_district: false,
        }
    }

    fn with_cue(self, spelling: &str) -> Self {
        let w = words(spelling);
        let cue = format!(
            r"\b(in|at|near|tai|o|tp|thanh pho|city of) {w}\b|\b{w} (city|area|based|campus|branch)\b"
        );
        Self {
            cue: Some(Pattern::built(cue)),
            ..self
        }
    }

    /// Whether the text names it as a place, not as a street.
    fn found(&self, t: &Units) -> bool {
        self.cue.as_ref().is_none_or(|cue| cue.test(t))
            && self.name.all(t).any(|m| {
                !p::STREET_AFTER.test(cut(t, m.end(), t.len()))
                    && !p::STREET_BEFORE.test(before(t, m.start(), 8))
            })
    }
}

fn words(spelling: &str) -> String {
    let folded = p::NOT_WORD.blank(&units(&fold(spelling)));
    trim(&String::from_utf16_lossy(&folded)).to_owned()
}

/// The curated spellings and the shorthand that posts use: "Q7", "Q.7", "Dist 7".
pub static DISTRICT_NEEDLES: LazyLock<Vec<Needle>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for d in districts().iter().filter(|d| d.slug != "all") {
        let spellings = d.spellings.iter().chain([&d.name_en, &d.name]);
        out.extend(spellings.map(|s| Needle::new(s, &d.slug)));
        let number = d
            .slug
            .strip_prefix('d')
            .filter(|n| matches!(n.len(), 1 | 2) && n.bytes().all(|b| b.is_ascii_digit()));
        if let Some(n) = number {
            let short = format!(r"\b(q|d|dist|district|quan)[ .]?{n}\b(?!\s*[/-]?\s*20\d\d)");
            out.push(Needle::of(Pattern::built(short), &d.slug));
        }
    }
    out
});

/// A hub: its names, its short names (with a cue), and the districts of the cities that have no curated list.
type Hub = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

/// ⛔ "Dĩ An" and "Thuận An" are left out: folded, "di an" is also "đi ăn", go and eat.
const HUBS: [Hub; 12] = [
    (
        "ho-chi-minh-city",
        &[
            "ho chi minh",
            "hcmc",
            "hcm",
            "tp hcm",
            "tphcm",
            "saigon",
            "sai gon",
        ],
        &["sg"],
        &[],
    ),
    (
        "ha-noi",
        &["ha noi", "hanoi"],
        &["hn"],
        &[
            "cau giay",
            "dong da",
            "ba dinh",
            "tay ho",
            "hai ba trung",
            "hoang mai",
            "long bien",
            "thanh xuan",
            "nam tu liem",
            "bac tu liem",
            "ha dong",
            "hoan kiem",
        ],
    ),
    (
        "da-nang",
        &["da nang", "danang", "hoi an", "quang nam"],
        &[],
        &[
            "hai chau",
            "son tra",
            "ngu hanh son",
            "thanh khe",
            "lien chieu",
            "cam le",
        ],
    ),
    ("hai-phong", &["hai phong", "haiphong"], &[], &[]),
    ("can-tho", &["can tho", "cantho", "ninh kieu"], &[], &[]),
    ("hue", &["thua thien hue"], &["hue"], &[]),
    ("khanh-hoa", &["nha trang", "nhatrang"], &[], &[]),
    ("lam-dong", &["da lat", "dalat"], &[], &[]),
    ("dong-nai", &["bien hoa", "dong nai"], &[], &[]),
    ("binh-duong", &["binh duong", "thu dau mot"], &[], &[]),
    ("vung-tau", &["vung tau", "ba ria"], &[], &[]),
    ("phu-quoc", &["phu quoc"], &[], &[]),
];

pub static HUB_NEEDLES: LazyLock<Vec<Needle>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for (key, names, short, city_districts) in HUBS {
        out.extend(names.iter().map(|s| Needle::new(s, key)));
        out.extend(short.iter().map(|s| Needle::new(s, key).with_cue(s)));
        out.extend(city_districts.iter().map(|s| Needle {
            via_district: true,
            ..Needle::new(s, key)
        }));
    }
    out
});

/// Provinces of before 2025 that people still name, and towns. A province with a hub is the hub's.
const OLD_PROVINCES: [(&str, &str); 23] = [
    ("binh dinh", "p-52"),
    ("quy nhon", "p-52"),
    ("binh thuan", "p-68"),
    ("phan thiet", "p-68"),
    ("bac giang", "p-24"),
    ("vinh phuc", "p-25"),
    ("thai binh", "p-33"),
    ("nam dinh", "p-37"),
    ("ha nam", "p-37"),
    ("quang binh", "p-44"),
    ("kon tum", "p-51"),
    ("phu yen", "p-66"),
    ("buon ma thuot", "p-66"),
    ("dak nong", "p-68"),
    ("long an", "p-80"),
    ("tien giang", "p-82"),
    ("ben tre", "p-86"),
    ("tra vinh", "p-86"),
    ("bac lieu", "p-96"),
    ("kien giang", "p-91"),
    ("rach gia", "p-91"),
    ("ha long", "p-22"),
    ("vinh yen", "p-25"),
];

pub static PROVINCE_NEEDLES: LazyLock<Vec<Needle>> = LazyLock::new(|| {
    let mut out = Vec::new();
    for province in PROVINCE_PLACES.iter() {
        let spellings = [province.name, province.name_en];
        out.extend(spellings.map(|s| Needle::new(s, &province.key)));
    }
    for town in TOWN_ALIASES.iter().filter(|town| town.to.starts_with("p-")) {
        out.extend([town.name, town.name_en].map(|s| match words(s).as_str() {
            // Also a given name, and the first word of Vĩnh Phúc, Vĩnh Yên, Vĩnh Long.
            "vinh" => {
                let alone = Pattern::built(p::VINH_ALONE.source().to_owned());
                Needle::of(alone, town.to).with_cue(s)
            }
            _ => Needle::new(s, town.to),
        }));
    }
    out.extend(OLD_PROVINCES.map(|(s, key)| Needle::new(s, key)));
    out
});

/// `PLACE_NAMES`: every name that needs no cue.
pub fn plain_place_names() -> impl Iterator<Item = &'static Pattern> {
    [&DISTRICT_NEEDLES, &HUB_NEEDLES, &PROVINCE_NEEDLES]
        .into_iter()
        .flat_map(|needles| needles.iter())
        .filter(|needle| needle.cue.is_none())
        .map(|needle| &needle.name)
}

/// `readPlaces`: the keys, and whether Ho Chi Minh City is named without a district.
pub fn read_places(t: &Units) -> (Vec<String>, bool) {
    // A distance names a place where the work is not ("40 mins from Hanoi"), and "start Q3" is a quarter of the year.
    let near = p::DISTANCE_TO.blank(&p::DISTANCE_FROM.blank(t));
    let t = &padded(&p::NOT_WORD.blank(&p::BUSINESS_QUARTER.blank(&near)));
    let mut found = Vec::new();
    for needle in DISTRICT_NEEDLES.iter().filter(|n| n.found(t)) {
        add(&mut found, needle.key);
    }
    let district = !found.is_empty();
    let hubs = HUB_NEEDLES.iter().filter(|n| !(n.via_district && district));
    for needle in hubs.chain(PROVINCE_NEEDLES.iter()) {
        if needle.found(t) {
            add(&mut found, needle.key);
        }
    }
    if district {
        add(&mut found, HCMC);
    }
    if p::ONLINE_WORK.test(t) {
        add(&mut found, ONLINE);
    }
    let city_only = !district && found.iter().any(|key| key == HCMC);
    (found, city_only)
}
