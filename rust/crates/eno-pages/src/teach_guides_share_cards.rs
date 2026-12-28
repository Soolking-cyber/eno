//! `src/lib/teach-guides/share-cards.ts`; unit `area:page-og#2`, note `area-page-og-2.md`.

use crate::sfnt::FontMetrics;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeachCardShape {
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub pad: Value,
    pub series: f64,
    pub mark: f64,
    pub gap: f64,
    pub title: Value,
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub pad_x: u32,
    pub pad_top: u32,
    pub pad_bottom: u32,
    pub series: u32,
    pub mark: u32,
    pub gap: u32,
    pub sizes: &'static [u32],
    pub lines: usize,
}

#[derive(Clone, Debug)]
pub struct CardText {
    pub series: &'static str,
    pub title: &'static str,
    pub mark: &'static str,
}

pub fn teach_card_path(slug: Option<&str>, shape: &Shape) -> String {
    todo!()
}

pub fn teach_card_text(slug: Option<&str>) -> Option<CardText> {
    todo!()
}

pub fn parse_teach_card<'a>(segs: &[&'a str]) -> Option<(Option<&'a str>, &'static Shape)> {
    todo!()
}

#[derive(Clone, Debug, Serialize)]
pub struct Fitted {
    pub size: u32,
    pub lines: Vec<String>,
    pub fits: bool,
}

pub fn fit_title(title: &str, shape: &Shape, m: &FontMetrics) -> Fitted {
    todo!()
}
