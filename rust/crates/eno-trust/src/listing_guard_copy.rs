//! `src/lib/listing-guard-copy.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::publish_guard::PublishBlockCode;
use serde::Deserialize;
use serde::Serialize;

use crate::licence_check_copy::Copy2;

/// Why the listing guard refuses a post.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListingGuardCode {
    PriceRequired,
    NotAListing,
    PricePlaceholder,
    ListingCheckLimit,
    HomeRentalCategory,
}

impl ListingGuardCode {
    pub const ALL: [Self; 5] = [
        Self::PriceRequired,
        Self::PricePlaceholder,
        Self::HomeRentalCategory,
        Self::ListingCheckLimit,
        Self::NotAListing,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.block_code().as_str()
    }

    #[must_use]
    pub const fn block_code(self) -> PublishBlockCode {
        match self {
            Self::PriceRequired => PublishBlockCode::PriceRequired,
            Self::NotAListing => PublishBlockCode::NotAListing,
            Self::PricePlaceholder => PublishBlockCode::PricePlaceholder,
            Self::ListingCheckLimit => PublishBlockCode::ListingCheckLimit,
            Self::HomeRentalCategory => PublishBlockCode::HomeRentalCategory,
        }
    }

    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == code)
    }

    /// `LISTING_GUARD_REFUSAL`: what to put right, never the score. The web form has its own literals of these.
    #[must_use]
    pub const fn refusal(self) -> Copy2 {
        match self {
            Self::PriceRequired => Copy2 {
                en: "Enter the real price, at least 1,000 VND. If it’s free, choose Free.",
                vi: "Hãy nhập giá thật, từ 1.000 đ trở lên. Nếu miễn phí, hãy chọn Cho tặng.",
            },
            Self::PricePlaceholder => Copy2 {
                en: "That price looks like a placeholder — enter your real asking price.",
                vi: "Giá này có vẻ chưa phải giá thật — hãy nhập đúng giá bạn muốn bán.",
            },
            Self::HomeRentalCategory => Copy2 {
                en: "This is a home for rent, so it belongs in Rentals. Choose Rentals, then post it again.",
                vi: "Đây là nhà cho thuê nên thuộc danh mục Cho thuê. Hãy chọn Cho thuê rồi đăng lại.",
            },
            Self::ListingCheckLimit => Copy2 {
                en: "You’ve posted or edited a lot of listings today — try again tomorrow.",
                vi: "Hôm nay bạn đã đăng hoặc sửa rất nhiều tin — hãy thử lại vào ngày mai.",
            },
            Self::NotAListing => Copy2 {
                en: "This reads like an advert for a business or event. Post one item, place or service you’re offering, with its price.",
                vi: "Tin này giống quảng cáo cho cửa hàng hoặc sự kiện. Hãy đăng một món đồ, chỗ ở hoặc dịch vụ cụ thể, kèm giá.",
            },
        }
    }
}

#[must_use]
pub fn is_listing_guard_code(c: &str) -> bool {
    ListingGuardCode::parse(c).is_some()
}
