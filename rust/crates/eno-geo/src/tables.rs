//! `rust/contract/geo.json`, which `scripts/contract/export.ts` writes from the TypeScript tables.

use std::collections::HashMap;

use indexmap::IndexMap;
use serde::Deserialize;

use crate::names::{fold, normalize_place};

/// The province whose wards have headings and whose districts are curated.
const HCMC: &str = "79";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct File {
    provinces: Vec<Province>,
    hcmc_groups: Vec<(String, Option<String>, Option<String>)>,
    pub districts: Vec<District>,
    province_aliases: HashMap<String, String>,
    pub district_keys: IndexMap<String, Vec<String>>,
    #[cfg(test)]
    pub constants: serde_json::Value,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Province {
    pub code: String,
    pub name: String,
    pub name_en: String,
    /// Code, name, English name.
    pub wards: Vec<(String, String, String)>,
}

/// Slug, name, English name.
#[derive(Clone, Deserialize)]
pub(crate) struct District(pub String, pub String, pub String);

/// A ward with the old district it is listed under, if it is.
pub(crate) struct Grouped<'a> {
    pub ward: &'a (String, String, String),
    pub group: Option<(&'a str, &'a str)>,
}

pub(crate) struct Tables {
    pub file: File,
    /// Folded name in either language → place in `provinces`.
    by_name: HashMap<String, usize>,
    /// The same by `normalize_place`, with the other names a stored city uses.
    by_place: HashMap<String, usize>,
    /// Province and folded ward name in either language → the ward's Vietnamese name.
    wards: HashMap<(usize, String), String>,
}

pub(crate) fn file() -> Result<File, String> {
    let text = include_str!("../../../contract/geo.json");
    serde_json::from_str(text).map_err(|error| format!("rust/contract/geo.json: {error}"))
}

impl Tables {
    pub(crate) fn new() -> Result<Self, String> {
        let file = file()?;
        let (mut by_name, mut by_place, mut wards) =
            (HashMap::new(), HashMap::new(), HashMap::new());
        // In the dataset's order and later over earlier, as the TypeScript maps are filled.
        for (at, province) in file.provinces.iter().enumerate() {
            for name in [&province.name, &province.name_en] {
                by_name.insert(fold(name), at);
                by_place.insert(normalize_place(name), at);
            }
            for (_, name, name_en) in &province.wards {
                wards.insert((at, fold(name)), name.clone());
                wards.insert((at, fold(name_en)), name.clone());
            }
        }
        for (alias, province) in &file.province_aliases {
            if let Some(&at) = by_place.get(province) {
                by_place.entry(alias.clone()).or_insert(at);
            }
        }
        if !file.provinces.iter().any(|p| p.code == HCMC) || file.hcmc_groups.is_empty() {
            return Err("rust/contract/geo.json has no Ho Chi Minh City".to_owned());
        }
        Ok(Self {
            file,
            by_name,
            by_place,
            wards,
        })
    }

    /// Ho Chi Minh City first, the rest as stored.
    pub(crate) fn provinces(&self) -> impl Iterator<Item = &Province> {
        let is_hcmc = |p: &&Province| p.code == HCMC;
        let all = &self.file.provinces;
        all.iter()
            .filter(is_hcmc)
            .chain(all.iter().filter(move |p| !is_hcmc(p)))
    }

    /// As stored; Ho Chi Minh City's under their headings when asked.
    pub(crate) fn wards_of<'a>(
        &'a self,
        province: &'a Province,
        grouped: bool,
    ) -> Vec<Grouped<'a>> {
        let plain = |ward| Grouped { ward, group: None };
        if !grouped || province.code != HCMC {
            return province.wards.iter().map(plain).collect();
        }
        let by_code: HashMap<&str, &(String, String, String)> =
            province.wards.iter().map(|w| (w.0.as_str(), w)).collect();
        let one = |(code, group, group_en): &'a (String, Option<String>, Option<String>)| {
            Some(Grouped {
                ward: *by_code.get(code.as_str())?,
                group: group.as_deref().zip(group_en.as_deref()),
            })
        };
        self.file.hcmc_groups.iter().filter_map(one).collect()
    }

    /// The Vietnamese name of a province given in either spelling.
    pub(crate) fn province(&self, name: &str) -> Option<&str> {
        self.by_name.get(&fold(name)).map(|&at| self.name(at))
    }

    /// The province a stored city names (`provinceOf`).
    pub(crate) fn province_of(&self, city: &str) -> Option<&str> {
        self.by_place
            .get(&normalize_place(city))
            .map(|&at| self.name(at))
    }

    /// The Vietnamese name of a ward of that province (`wardOf`).
    pub(crate) fn ward(&self, name: &str, province: &str) -> Option<&str> {
        let at = *self.by_name.get(&fold(province))?;
        self.wards.get(&(at, fold(name))).map(String::as_str)
    }

    /// Whether this is an outline a visitor may ask for: a curated district of Ho Chi Minh City.
    pub(crate) fn is_district(&self, name: &str, province: &str) -> bool {
        let hcmc = self.by_name.get(&fold(province));
        let name = fold(name);
        hcmc.is_some_and(|&at| self.file.provinces[at].code == HCMC)
            && self
                .file
                .districts
                .iter()
                .any(|d| fold(&d.1) == name || fold(&d.2) == name)
    }

    fn name(&self, at: usize) -> &str {
        &self.file.provinces[at].name
    }
}
