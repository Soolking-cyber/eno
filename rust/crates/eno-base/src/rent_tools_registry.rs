//! `src/lib/rent-tools/registry.ts`; unit `shared:lib/rent-tools#1`, note `shared-lib_rent-tools-1.md`.
//!
//! The hand-built rent tools. Others read `RENT_TOOLS` through [`rent_tool`] and `RENT_TOOL_SLUGS` as [`RentToolSlug::ALL`].
//! "Marketplace only" is enforced by the callers, as in the TypeScript.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RentToolSlug {
    RentAffordability,
    MoveInCost,
    RentalCostComparison,
    VietnamesePriceConverter,
    HcmcRentCheck,
}

impl RentToolSlug {
    /// `RENT_TOOL_SLUGS`, in its order: callers render in it.
    pub const ALL: [Self; 5] = [
        Self::RentAffordability,
        Self::MoveInCost,
        Self::RentalCostComparison,
        Self::VietnamesePriceConverter,
        Self::HcmcRentCheck,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RentAffordability => "rent-affordability-calculator",
            Self::MoveInCost => "move-in-cost-calculator",
            Self::RentalCostComparison => "rental-cost-comparison",
            Self::VietnamesePriceConverter => "vietnamese-price-converter",
            Self::HcmcRentCheck => "hcmc-rent-check",
        }
    }

    /// Exact match against `RENT_TOOL_SLUGS`.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slug| slug.as_str() == s)
    }
}

#[derive(Clone, Debug)]
pub struct Copy2 {
    pub en: &'static str,
    pub vi: &'static str,
}

#[derive(Clone, Debug)]
pub struct RentTool {
    pub label: Copy2,
    pub blurb: Copy2,
}

const RENT_AFFORDABILITY: RentTool = RentTool {
    label: Copy2 {
        en: "Rent affordability calculator",
        vi: "Tính tiền thuê nhà so với thu nhập",
    },
    blurb: Copy2 {
        en: "Rent as a share of your take-home pay, and what is left each month.",
        vi: "Tiền thuê chiếm bao nhiêu phần trăm thu nhập thực nhận, và mỗi tháng còn lại bao nhiêu.",
    },
};

const MOVE_IN_COST: RentTool = RentTool {
    label: Copy2 {
        en: "Move-in cost calculator",
        vi: "Tính tiền cần có khi ký hợp đồng thuê",
    },
    blurb: Copy2 {
        en: "Cash needed at signing: deposit, rent in advance, agent fee and setup costs.",
        vi: "Số tiền phải chuẩn bị khi ký: tiền cọc, tiền thuê trả trước, phí môi giới và chi phí ban đầu.",
    },
};

const RENTAL_COST_COMPARISON: RentTool = RentTool {
    label: Copy2 {
        en: "Rental cost comparison",
        vi: "So sánh chi phí thuê nhà",
    },
    blurb: Copy2 {
        en: "Two or three homes compared over the whole lease, bills and commute included.",
        vi: "So sánh hai hoặc ba căn trong suốt thời hạn thuê, tính cả phí, điện nước và đi lại.",
    },
};

const VIETNAMESE_PRICE_CONVERTER: RentTool = RentTool {
    label: Copy2 {
        en: "Vietnamese price converter",
        vi: "Đổi giá viết tắt ra số tiền",
    },
    blurb: Copy2 {
        en: "Read 15tr, 1,5 tỷ or 800k as an exact amount in đồng.",
        vi: "Đọc 15tr, 1,5 tỷ hay 800k thành số đồng chính xác.",
    },
};

const HCMC_RENT_CHECK: RentTool = RentTool {
    label: Copy2 {
        en: "HCMC rent check",
        vi: "Kiểm tra giá thuê nhà TP.HCM",
    },
    blurb: Copy2 {
        en: "How a rent compares with what similar homes in the same district ask.",
        vi: "So một giá thuê với giá chào thuê của những căn tương tự trong cùng quận.",
    },
};

pub const fn rent_tool(slug: RentToolSlug) -> &'static RentTool {
    match slug {
        RentToolSlug::RentAffordability => &RENT_AFFORDABILITY,
        RentToolSlug::MoveInCost => &MOVE_IN_COST,
        RentToolSlug::RentalCostComparison => &RENTAL_COST_COMPARISON,
        RentToolSlug::VietnamesePriceConverter => &VIETNAMESE_PRICE_CONVERTER,
        RentToolSlug::HcmcRentCheck => &HCMC_RENT_CHECK,
    }
}

/// The tool's address in a language: plain for English, the `/vi` twin for exactly `vi`.
pub fn rent_tool_path(slug: RentToolSlug, lang: &str) -> String {
    let slug = slug.as_str();
    if lang == "vi" {
        format!("/vi/{slug}")
    } else {
        format!("/{slug}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Written by `w/shared-lib_rent-tools-1/oracle/x.ts` from the TypeScript.
    fn oracle() -> Value {
        serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib_rent-tools-1.json"
        ))
        .unwrap_or_default()
    }

    fn rows(key: &str) -> Vec<Value> {
        let rows = oracle()[key].as_array().cloned().unwrap_or_default();
        assert!(!rows.is_empty(), "no `{key}` in the fixture");
        rows
    }

    #[test]
    fn slugs_and_texts_are_the_typescript_ones() {
        let slugs: Vec<Value> = RentToolSlug::ALL
            .iter()
            .map(|s| json!(s.as_str()))
            .collect();
        assert_eq!(slugs, rows("slugs"));
        let tools: Vec<Value> = RentToolSlug::ALL
            .iter()
            .map(|&s| {
                let RentTool { label, blurb } = rent_tool(s);
                json!([s.as_str(), {
                    "label": { "en": label.en, "vi": label.vi },
                    "blurb": { "en": blurb.en, "vi": blurb.vi },
                }])
            })
            .collect();
        assert_eq!(tools, rows("tools"));
    }

    #[test]
    fn paths_match_the_typescript() {
        for row in rows("paths") {
            let slug = row[0].as_str().and_then(RentToolSlug::parse);
            let lang = row[1].as_str();
            let got = slug.zip(lang).map(|(s, l)| rent_tool_path(s, l));
            assert_eq!(got.as_deref(), row[2].as_str(), "{row}");
        }
    }

    #[test]
    fn parse_accepts_what_the_typescript_list_holds() {
        for row in rows("parse") {
            let input = row[0].as_str().unwrap_or("not a string");
            let got = RentToolSlug::parse(input);
            assert_eq!(Some(got.is_some()), row[1].as_bool(), "{row}");
            if let Some(slug) = got {
                assert_eq!(slug.as_str(), input);
            }
        }
    }
}
