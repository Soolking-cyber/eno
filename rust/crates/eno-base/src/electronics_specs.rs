//! `src/lib/electronics-specs.ts`; unit `shared:lib#13`, note `shared-lib-13.md`.
//!
//! What can be filtered on electronics, which values are legal, and how they are read out of a merchant's title. The table and the
//! prefixes come from `contract/electronics-specs.json`, exported from the TypeScript; the patterns below are its patterns, letter by letter.

use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::number;
use regress::{Match, Regex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpecKey {
    Storage,
    Ram,
    ScreenSize,
    LaptopSize,
    CaseSize,
    Cpu,
    Connectivity,
    Resolution,
    RefreshRate,
    Wattage,
    Capacity,
    StorageType,
    AudioType,
    DeviceKind,
    WifiStandard,
    CameraKind,
    PrinterKind,
    CompatibleWith,
}

impl SpecKey {
    /// The key as it stands in a listing's `attributes`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::Ram => "ram",
            Self::ScreenSize => "screenSize",
            Self::LaptopSize => "laptopSize",
            Self::CaseSize => "caseSize",
            Self::Cpu => "cpu",
            Self::Connectivity => "connectivity",
            Self::Resolution => "resolution",
            Self::RefreshRate => "refreshRate",
            Self::Wattage => "wattage",
            Self::Capacity => "capacity",
            Self::StorageType => "storageType",
            Self::AudioType => "audioType",
            Self::DeviceKind => "deviceKind",
            Self::WifiStandard => "wifiStandard",
            Self::CameraKind => "cameraKind",
            Self::PrinterKind => "printerKind",
            Self::CompatibleWith => "compatibleWith",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecValue {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_vi: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecDef {
    pub key: SpecKey,
    pub label: String,
    pub label_vi: String,
    pub subcats: Vec<String>,
    pub values: Vec<SpecValue>,
    /// Fewer values for one subcategory: a phone has no 128 GB of RAM.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub values_by_subcat: IndexMap<String, Vec<String>>,
}

impl SpecDef {
    fn offered_on(&self, sub: &str) -> bool {
        self.subcats.iter().any(|s| s == sub)
    }

    fn values_among(&self, only: Option<&Vec<String>>) -> Vec<SpecValue> {
        let offered = |v: &&SpecValue| only.is_none_or(|only| only.contains(&v.value));
        self.values.iter().filter(offered).cloned().collect()
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Table {
    specs: Vec<SpecDef>,
    compat_display_prefixes: IndexMap<String, Vec<String>>,
}

fn read_table() -> serde_json::Result<Table> {
    serde_json::from_str(include_str!("../../../contract/electronics-specs.json"))
}

/// The file is compiled in and a test reads it, so the empty table is never served.
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    read_table().unwrap_or_else(|error| {
        tracing::error!(%error, "electronics-specs.json");
        Table::default()
    })
});

/// `SPECS`, in the order of the chips.
pub fn specs() -> &'static [SpecDef] {
    &TABLE.specs
}

/// `COMPAT_DISPLAY_PREFIXES[slug]`: how a stored device name of this chip begins.
pub fn compat_display_prefixes(slug: &str) -> Option<&'static [String]> {
    TABLE.compat_display_prefixes.get(slug).map(Vec::as_slice)
}

/// The specs offered on a subcategory, in chip order, with only the values it offers.
pub fn specs_for(sub: Option<&str>) -> Vec<SpecDef> {
    let Some(sub) = sub else {
        return Vec::new();
    };
    let narrowed = |spec: &SpecDef| SpecDef {
        values: spec.values_among(spec.values_by_subcat.get(sub)),
        ..spec.clone()
    };
    let offered = specs().iter().filter(|spec| spec.offered_on(sub));
    offered.map(narrowed).collect()
}

/// Whether a value may be stored. Without a subcategory (none or empty) only the whole list counts, so pass it.
pub fn is_legal_spec(k: SpecKey, v: &str, sub: Option<&str>) -> bool {
    let Some(spec) = specs().iter().find(|spec| spec.key == k) else {
        return false;
    };
    if let Some(sub) = sub.filter(|sub| !sub.is_empty()) {
        if !spec.offered_on(sub) {
            return false;
        }
        if let Some(only) = spec.values_by_subcat.get(sub) {
            return only.iter().any(|value| value == v);
        }
    }
    spec.values.iter().any(|value| value.value == v)
}

/// The next label owns the number before it, unless it has a number of its own.
const STORAGE_LABEL: &str = r"(?:of\s*)?(?:ssd|hdd|storage|rom|bộ nhớ trong|bộ nhớ)(?![a-z0-9])";
const NOT_RAM: &str = r"(?!\s*(?:of\s*)?ram\b(?!\s*\d))";
const GPU: &str = r"(rtx|gtx|radeon|vram|geforce|card đồ họa)\s*[a-z0-9 ]{0,12}$";
const CAPACITY: &str = r"(\d+)\s*(GB|TB)\b";
const INCHES: &str = r#"(\d{2}(?:[.,]\d)?)\s*(?:inch|in\b|"|”|''|inches)"#;

/// The first pattern found gives the value: `*` stands for its first group. An illegal value is not replaced by a later pattern's.
type Chain = (SpecKey, &'static [(&'static str, &'static str)]);

const BEFORE_INCHES: &[Chain] = &[
    (SpecKey::CaseSize, &[(r"\b(\d{2})\s?mm\b", "*")]),
    (
        SpecKey::Connectivity,
        &[
            (r"\b5g\b", "5g"),
            (r"\b(lte|4g|esim|cellular)\b", "lte"),
            (r"\bgps\b", "gps"),
        ],
    ),
    (
        SpecKey::Cpu,
        &[
            (r"\bultra\s?([579])\b", "ultra*"),
            (r"\bi([3579])[\s-]?\d{4,5}", "i*"),
            (r"\bcore\s?i([3579])\b", "i*"),
            (r"\bryzen\s?([3579])\b", "ryzen*"),
            (r"\bm([12345])\b", "m*"),
            (r"\bceleron\b", "celeron"),
            (r"\bsnapdragon\b", "snapdragon"),
        ],
    ),
];

const AFTER_INCHES: &[Chain] = &[
    (
        SpecKey::Resolution,
        &[
            (r"\b8k\b", "8k"),
            (r"\b(4k|uhd|2160p)\b", "4k"),
            (r"\b(2k|qhd|1440p|wqhd)\b", "2k"),
            (r"\b(full\s?hd|fhd|1080p)\b", "fhd"),
            (r"\bhd\b", "hd"),
        ],
    ),
    (SpecKey::RefreshRate, &[(r"\b(\d{2,3})\s?hz\b", "*")]),
    (SpecKey::Wattage, &[(r"\b(\d{2,3})\s?w\b", "*")]),
    (SpecKey::Capacity, &[(r"\b(\d{4,6})\s?mah\b", "*")]),
    (
        SpecKey::StorageType,
        &[
            (r"\bmicro\s?sd|thẻ nhớ", "microsd"),
            (r"\bssd\b", "ssd"),
            (r"\bhdd\b", "hdd"),
            (r"\busb|flash drive\b", "usb"),
        ],
    ),
    (
        SpecKey::AudioType,
        &[
            (r"\bsoundbar|loa thanh\b", "soundbar"),
            (r"\bmicrophone\b|\bmic thu âm\b|^\s*micro\b", "microphone"),
            (r"\bloa\b|\bspeaker\b", "speaker"),
            (r"chụp tai|over[- ]?ear|headphone", "headphone"),
            (r"true\s?wireless|\btws\b|không dây", "tws"),
            (r"tai nghe|earphone|earbud", "earphone"),
        ],
    ),
    (
        SpecKey::DeviceKind,
        &[
            (r"bộ.*phím.*chuột|combo|keyboard.*mouse", "combo"),
            (r"lót chuột|mouse ?pad|deskmat", "mousepad"),
            (r"bàn phím|keyboard", "keyboard"),
            (r"\bchuột\b|\bmouse\b", "mouse"),
        ],
    ),
    (
        SpecKey::WifiStandard,
        &[
            (r"wi-?fi\s?7|be\d{4}", "wifi7"),
            (r"wi-?fi\s?6e", "wifi6e"),
            (r"wi-?fi\s?6|ax\d{3,4}", "wifi6"),
            (r"wi-?fi\s?5|ac\d{3,4}", "wifi5"),
        ],
    ),
    (
        SpecKey::CameraKind,
        &[
            (r"flycam|drone", "drone"),
            (r"webcam", "webcam"),
            (r"hành trình|action ?cam|gopro|insta360", "action"),
            (r"an ninh|security|giám sát|ip cam", "security"),
            (r"mirrorless|không gương", "mirrorless"),
            (r"\bdslr\b", "dslr"),
        ],
    ),
    // An order of precedence, not of the title: the newest device named is the one the thing is sold for.
    (
        SpecKey::CompatibleWith,
        &[
            (r"iphone\s?17", "iphone17"),
            (r"iphone\s?16", "iphone16"),
            (r"iphone\s?15", "iphone15"),
            (r"iphone\s?14", "iphone14"),
            (r"iphone\s?13", "iphone13"),
            (r"iphone\s?12", "iphone12"),
            (r"iphone\s?11", "iphone11"),
            (r"\bipad\b", "ipad"),
            (r"macbook", "macbook"),
            (r"apple\s?watch|watch\s?ultra", "applewatch"),
            (r"airpods", "airpods"),
            (r"galaxy\s?s\s?26", "galaxys26"),
            (r"galaxy\s?s\s?25", "galaxys25"),
            (r"galaxy\s?s\s?24", "galaxys24"),
            (r"galaxy\s?s\s?23", "galaxys23"),
            (r"galaxy\s?z|galaxy\s?(fold|flip)", "galaxyz"),
            (r"galaxy\s?tab", "galaxytab"),
            (r"galaxy\s?a\s?\d", "galaxya"),
            (r"xiaomi|redmi|\bpoco\b", "xiaomi"),
            (r"\boppo\b", "oppo"),
            (r"\bvivo\b", "vivo"),
        ],
    ),
    (
        SpecKey::PrinterKind,
        &[
            (r"\bscan(ner)?\b|máy quét", "scanner"),
            (r"ink ?tank|bơm mực|phun mực liên tục", "inktank"),
            (r"\blaser\b", "laser"),
            (r"phun mực|inkjet", "inkjet"),
        ],
    ),
];

/// A capacity with its label on one side.
struct Labelled {
    pattern: Regex,
    /// A graphics card named just before the number makes the match worthless. Only for the label behind the number.
    guard: bool,
    only_if_single_capacity: bool,
}

struct ChainReader {
    key: SpecKey,
    steps: Vec<(Regex, &'static str)>,
}

struct Reader {
    gpu: Regex,
    capacity: Regex,
    ram: [Labelled; 3],
    storage: [Labelled; 2],
    before_inches: Vec<ChainReader>,
    inches: Regex,
    after_inches: Vec<ChainReader>,
}

impl Reader {
    fn new() -> Result<Self, regress::Error> {
        // As in the TypeScript: without regard to case and without `u`, so that `\b` and `\d` know ASCII only.
        let regex = |source: &str| Regex::with_flags(source, "i");
        let labelled = |source: &str, guard, only_if_single_capacity| {
            Ok::<_, regress::Error>(Labelled {
                pattern: regex(source)?,
                guard,
                only_if_single_capacity,
            })
        };
        let chains = |list: &[Chain]| -> Result<Vec<ChainReader>, regress::Error> {
            let chain = |&(key, steps): &Chain| {
                let steps = steps.iter().map(|&(p, value)| Ok((regex(p)?, value)));
                Ok(ChainReader {
                    key,
                    steps: steps.collect::<Result<_, regress::Error>>()?,
                })
            };
            list.iter().map(chain).collect()
        };
        let ram_first = r"\bram\s*:?\s*(\d+)\s*(GB|TB)\b";
        Ok(Self {
            gpu: regex(GPU)?,
            capacity: regex(CAPACITY)?,
            ram: [
                labelled(
                    &format!(r"{ram_first}(?!\s*{STORAGE_LABEL}(?!\s*\d))"),
                    false,
                    false,
                )?,
                labelled(r"\b(\d+)\s*(GB|TB)\s*(?:of\s*)?ram\b", true, false)?,
                // The last resort, "RAM 16GB SSD": safe only when no other capacity can be meant.
                labelled(ram_first, false, true)?,
            ],
            storage: [
                labelled(
                    &format!(
                        r"\b(?:ssd|hdd|rom|bộ nhớ trong|bộ nhớ|storage)\s*:?\s*(\d+)\s*(GB|TB)\b{NOT_RAM}"
                    ),
                    false,
                    false,
                )?,
                labelled(
                    &format!(r"\b(\d+)\s*(GB|TB)\s*{STORAGE_LABEL}"),
                    true,
                    false,
                )?,
            ],
            before_inches: chains(BEFORE_INCHES)?,
            inches: regex(INCHES)?,
            after_inches: chains(AFTER_INCHES)?,
        })
    }

    /// `GPU.test(t.slice(Math.max(0, at - 22), at))`, in UTF-16 units. Half a character at the edge matches nothing, so it is left out.
    fn gpu_before(&self, t: &str, at: usize) -> bool {
        let before = t.get(..at).unwrap_or_default();
        let mut units = 0;
        let mut start = at;
        for (i, c) in before.char_indices().rev() {
            units += c.len_utf16();
            if units > 22 {
                break;
            }
            start = i;
        }
        self.gpu
            .find(t.get(start..at).unwrap_or_default())
            .is_some()
    }
}

/// The patterns are fixed and a test compiles them, so there is always a reader.
static READER: LazyLock<Option<Reader>> = LazyLock::new(|| {
    Reader::new()
        .inspect_err(|error| tracing::error!(%error, "electronics-specs patterns"))
        .ok()
});

fn group<'t>(t: &'t str, found: &Match, i: usize) -> &'t str {
    found.group(i).and_then(|at| t.get(at)).unwrap_or_default()
}

/// Groups 1 and 2, `16` and `GB`, as a number of GB.
fn gigabytes(t: &str, found: &Match) -> f64 {
    let n = number::from_text(group(t, found, 1));
    if group(t, found, 2).eq_ignore_ascii_case("TB") {
        n * 1024.0
    } else {
        n
    }
}

struct Extraction<'a> {
    sub: Option<&'a str>,
    /// The title between two spaces.
    t: String,
    out: Vec<(SpecKey, String)>,
}

impl Extraction<'_> {
    fn is_legal(&self, key: SpecKey, value: &str) -> bool {
        is_legal_spec(key, value, self.sub)
    }

    /// The first legal value of a key stays.
    fn put(&mut self, key: SpecKey, value: String) {
        if self.is_legal(key, &value) && !self.out.iter().any(|(k, _)| *k == key) {
            self.out.push((key, value));
        }
    }

    fn put_number(&mut self, key: SpecKey, n: f64) {
        self.put(key, number::to_string(n));
    }

    /// The first legal value among all matches of the first pattern that has one.
    fn labelled(
        &self,
        reader: &Reader,
        key: SpecKey,
        patterns: &[Labelled],
        capacities: usize,
    ) -> Option<f64> {
        patterns
            .iter()
            .filter(|p| !p.only_if_single_capacity || capacities == 1)
            .find_map(|p| {
                p.pattern
                    .find_iter(&self.t)
                    .filter(|found| !(p.guard && reader.gpu_before(&self.t, found.start())))
                    .map(|found| gigabytes(&self.t, &found))
                    .find(|&n| self.is_legal(key, &number::to_string(n)))
            })
    }

    /// RAM and storage: a label is believed, two bare capacities are RAM and then storage, a single one goes where it is legal.
    fn capacities(&mut self, reader: &Reader) {
        let caps: Vec<f64> = reader
            .capacity
            .find_iter(&self.t)
            .filter(|found| !reader.gpu_before(&self.t, found.start()))
            .map(|found| gigabytes(&self.t, &found))
            .collect();
        let ram = self.labelled(reader, SpecKey::Ram, &reader.ram, caps.len());
        let storage = self.labelled(reader, SpecKey::Storage, &reader.storage, caps.len());
        if let Some(n) = ram {
            self.put_number(SpecKey::Ram, n);
        }
        if let Some(n) = storage {
            self.put_number(SpecKey::Storage, n);
        }
        match (ram, storage, caps.as_slice()) {
            (Some(_), Some(_), _) | (_, _, []) => {}
            (Some(ram), None, caps) => {
                if let Some(&n) = caps.iter().rfind(|&&n| n != ram) {
                    self.put_number(SpecKey::Storage, n);
                }
            }
            (None, Some(storage), caps) => {
                if let Some(&n) = caps.iter().find(|&&n| n != storage) {
                    self.put_number(SpecKey::Ram, n);
                }
            }
            (None, None, &[n]) => {
                let key = if self.is_legal(SpecKey::Storage, &number::to_string(n)) {
                    SpecKey::Storage
                } else {
                    SpecKey::Ram
                };
                self.put_number(key, n);
            }
            (None, None, &[first, second, ..]) => {
                self.put_number(SpecKey::Ram, first);
                self.put_number(SpecKey::Storage, second);
            }
        }
    }

    fn chains(&mut self, chains: &[ChainReader], allowed: &[SpecKey]) {
        for chain in chains.iter().filter(|chain| allowed.contains(&chain.key)) {
            let found = chain.steps.iter().find_map(|(pattern, value)| {
                let found = pattern.find(&self.t)?;
                Some(value.replace('*', group(&self.t, &found, 1)))
            });
            if let Some(value) = found {
                self.put(chain.key, value);
            }
        }
    }

    /// A monitor is sold by the nearest whole inch, a laptop by the one below: 15.6" is a 15" laptop.
    fn inches(&mut self, reader: &Reader) {
        let Some(found) = reader.inches.find(&self.t) else {
            return;
        };
        let inches = number::from_text(&group(&self.t, &found, 1).replace(',', "."));
        self.put_number(SpecKey::ScreenSize, number::round(inches));
        self.put_number(SpecKey::LaptopSize, inches.floor());
    }
}

/// The title between two spaces, as the patterns read it. `regress` takes the long s, the Kelvin sign and the dotless i for `s`, `k` and
/// `i`; JavaScript without `u` does not. No pattern asks for them, so a character that nothing matches stands in for them.
fn padded(title: &str) -> String {
    format!(" {title} ").replace(['\u{17f}', '\u{212a}', '\u{131}'], "\u{fffd}")
}

/// The specs a title names, in the order in which they are found. Only legal values, so a real one without a chip gives nothing.
pub fn extract_specs(sub: Option<&str>, title: &str) -> Vec<(SpecKey, String)> {
    let offered = |spec: &&SpecDef| sub.is_some_and(|sub| spec.offered_on(sub));
    let allowed: Vec<SpecKey> = specs().iter().filter(offered).map(|s| s.key).collect();
    let (false, Some(reader)) = (allowed.is_empty(), READER.as_ref()) else {
        return Vec::new();
    };
    let mut extraction = Extraction {
        sub,
        t: padded(title),
        out: Vec::new(),
    };
    extraction.capacities(reader);
    extraction.chains(&reader.before_inches, &allowed);
    extraction.inches(reader);
    extraction.chains(&reader.after_inches, &allowed);
    extraction.out
}

/// Several titles of one product, the most trustworthy first: the first that names a spec wins. Never join the titles instead:
/// one capacity named twice reads as RAM and storage.
pub fn extract_specs_from_titles(
    sub: Option<&str>,
    titles: &[Option<&str>],
) -> Vec<(SpecKey, String)> {
    let mut out: Vec<(SpecKey, String)> = Vec::new();
    for title in titles.iter().flatten().filter(|title| !title.is_empty()) {
        for (key, value) in extract_specs(sub, title) {
            if !out.iter().any(|(k, _)| *k == key) {
                out.push((key, value));
            }
        }
    }
    out
}

/// A facet as the taxonomy has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecFacet {
    pub key: SpecKey,
    pub label: String,
    pub label_vi: String,
    /// Always `toggle`.
    pub kind: &'static str,
    pub subcats: Vec<String>,
    /// Always true: a facet that is not optional would have to be filled in before publishing.
    pub optional: bool,
    pub options: Vec<SpecOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecOption {
    pub value: String,
    pub label: String,
    pub label_vi: String,
}

/// The chips. A spec with fewer values for some subcategories gives one facet for each list of values, all with the same key.
pub fn spec_facets() -> Vec<SpecFacet> {
    let mut out = Vec::new();
    for spec in specs() {
        let mut groups: IndexMap<Option<&Vec<String>>, Vec<String>> = IndexMap::new();
        for sub in &spec.subcats {
            let only = spec.values_by_subcat.get(sub);
            groups.entry(only).or_default().push(sub.clone());
        }
        for (only, subcats) in groups {
            let option = |v: SpecValue| SpecOption {
                label_vi: v.label_vi.unwrap_or_else(|| v.label.clone()),
                value: v.value,
                label: v.label,
            };
            out.push(SpecFacet {
                key: spec.key,
                label: spec.label.clone(),
                label_vi: spec.label_vi.clone(),
                kind: "toggle",
                subcats,
                optional: true,
                options: spec.values_among(only).into_iter().map(option).collect(),
            });
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashSet;

    use serde_json::{Value, json};

    use super::*;

    type Specs = Vec<(SpecKey, String)>;

    /// Answers of the TypeScript, made by `oracle/specs.ts`.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Recorded {
        extract: Vec<(Option<String>, String, Specs)>,
        titles: Vec<(Option<String>, Vec<Option<String>>, Specs)>,
        values: Vec<String>,
        legal: Vec<(SpecKey, Option<String>, Vec<String>)>,
        specs_for: Vec<(Option<String>, Value)>,
        facets: Value,
        prefixes: Vec<(String, Option<Vec<String>>)>,
        matching: Vec<(String, Vec<u32>)>,
    }

    /// `ENO_SPECS_CASES` names a larger file than the one kept here.
    fn recorded() -> Recorded {
        let kept = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/shared-lib-13-specs.json"
        );
        let file = std::env::var("ENO_SPECS_CASES").unwrap_or_else(|_| kept.to_owned());
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn the_table_and_the_patterns_are_read() {
        assert_eq!(read_table().unwrap().specs.len(), 18);
        assert!(Reader::new().is_ok());
        let keys: HashSet<_> = specs().iter().map(|s| s.key).collect();
        assert_eq!(keys.len(), specs().len());
        for spec in specs() {
            assert_eq!(json!(spec.key), json!(spec.key.as_str()));
            assert!(!spec.values.is_empty() && !spec.subcats.is_empty());
            let values: HashSet<_> = spec.values.iter().map(|v| &v.value).collect();
            assert_eq!(values.len(), spec.values.len());
            // A value stands in a substring search over JSON text, so it needs no escapes and no unit.
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
            assert!(values.iter().all(|v| !v.is_empty() && v.chars().all(plain)));
        }
    }

    #[test]
    fn titles_are_read_as_typescript_reads_them() {
        let cases = recorded();
        let mut wrong = Vec::new();
        for (sub, title, expected) in &cases.extract {
            let got = extract_specs(sub.as_deref(), title);
            if got != *expected {
                wrong.push(format!("{sub:?} {title:?}: {got:?}, not {expected:?}"));
            }
        }
        for (sub, titles, expected) in &cases.titles {
            let list: Vec<_> = titles.iter().map(Option::as_deref).collect();
            let got = extract_specs_from_titles(sub.as_deref(), &list);
            if got != *expected {
                wrong.push(format!("{sub:?} {titles:?}: {got:?}, not {expected:?}"));
            }
        }
        let shown = wrong.iter().take(20).cloned().collect::<Vec<_>>();
        assert!(
            wrong.is_empty(),
            "{} differ:\n{}",
            wrong.len(),
            shown.join("\n")
        );
        println!(
            "{} titles, {} lists",
            cases.extract.len(),
            cases.titles.len()
        );
    }

    /// Every character of the basic plane against every letter and class of the patterns.
    #[test]
    fn single_characters_match_as_in_typescript() {
        let all: String = (1..=0xffff).filter_map(char::from_u32).collect();
        let all = padded(&all);
        let cases = recorded().matching;
        for (source, expected) in &cases {
            let pattern = Regex::with_flags(source, "i").unwrap();
            let mut got: Vec<u32> = pattern
                .find_iter(&all)
                .flat_map(|found| all[found.range()].chars().map(u32::from))
                .collect();
            got.sort_unstable();
            got.dedup();
            assert_eq!(got, *expected, "{source}");
        }
        // The letters recorded are all the letters there are.
        let known: String = cases.iter().map(|(source, _)| source.as_str()).collect();
        let chains = BEFORE_INCHES.iter().chain(AFTER_INCHES);
        let chains = chains.flat_map(|(_, steps)| steps.iter().map(|(p, _)| *p));
        let sources = chains.chain([STORAGE_LABEL, GPU, CAPACITY, INCHES, NOT_RAM]);
        for c in sources.flat_map(str::chars).filter(|c| c.is_alphabetic()) {
            assert!(known.contains(c.to_ascii_lowercase()), "{c}");
        }
    }

    #[test]
    fn legal_values_and_chips_are_those_of_typescript() {
        let cases = recorded();
        for (key, sub, expected) in &cases.legal {
            let legal = |v: &&String| is_legal_spec(*key, v, sub.as_deref());
            let got: Vec<_> = cases.values.iter().filter(legal).cloned().collect();
            assert_eq!(got, *expected, "{key:?} {sub:?}");
        }
        // As text, so that the order of the fields counts too.
        for (sub, expected) in &cases.specs_for {
            let got = serde_json::to_string(&specs_for(sub.as_deref())).unwrap();
            assert_eq!(got, sorted_as_ours(expected), "{sub:?}");
        }
        let facets = serde_json::to_string(&spec_facets()).unwrap();
        assert_eq!(facets, cases.facets.to_string());
        for (slug, expected) in &cases.prefixes {
            assert_eq!(compat_display_prefixes(slug), expected.as_deref(), "{slug}");
        }
    }

    /// The TypeScript writes `valuesBySubcat` where each spec has it; ours is always last. Nothing sends a `SpecDef`.
    fn sorted_as_ours(specs: &Value) -> String {
        let specs: Vec<SpecDef> = serde_json::from_value(specs.clone()).unwrap();
        serde_json::to_string(&specs).unwrap()
    }

    fn read(sub: &str, title: &str) -> Vec<(&'static str, String)> {
        let specs = extract_specs(Some(sub), title).into_iter();
        specs.map(|(key, value)| (key.as_str(), value)).collect()
    }

    #[test]
    fn one_capacity_in_two_titles_is_not_ram() {
        let title = Some("iPhone 14 Plus 128GB");
        let got = extract_specs_from_titles(Some("phones-tablets"), &[title, title]);
        assert_eq!(got, [(SpecKey::Storage, "128".to_owned())]);
    }

    #[test]
    fn a_capacity_belongs_to_its_label() {
        let of = |ram: &str, storage: &str| vec![("ram", ram.into()), ("storage", storage.into())];
        for (title, expected) in [
            ("Laptop 16GB RAM 128GB SSD", of("16", "128")),
            ("RAM 16GB SSD 512GB", of("16", "512")),
            ("Laptop 16GB RAM 128GB bộ nhớ", of("16", "128")),
            ("Laptop RTX 8GB, RAM 16GB, SSD 512GB", of("16", "512")),
            ("Laptop RAM 16GB SSD", vec![("ram", "16".into())]),
            ("a laptop with 128gb ram", vec![("ram", "128".into())]),
        ] {
            assert_eq!(read("laptops-pcs", title), expected, "{title}");
        }
    }
}
