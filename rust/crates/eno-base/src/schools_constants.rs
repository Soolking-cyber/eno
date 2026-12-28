//! `src/lib/schools/constants.ts`; unit `shared:lib/schools#1`, note `shared-lib_schools-1.md`.
//!
//! Every list here is also a CHECK constraint of the database (`scripts/schools-ddl.mjs`), and its order matters.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One text in the two languages of the site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Label {
    pub en: &'static str,
    pub vi: &'static str,
}

const fn label(en: &'static str, vi: &'static str) -> Label {
    Label { en, vi }
}

/// Singular label for a badge, plural for a filter chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindLabel {
    pub en: &'static str,
    pub vi: &'static str,
    pub plural_en: &'static str,
    pub plural_vi: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchoolKind {
    LanguageCentre,
    InternationalSchool,
    BilingualSchool,
    Agency,
    University,
}

pub const SCHOOL_KINDS: [SchoolKind; 5] = [
    SchoolKind::LanguageCentre,
    SchoolKind::InternationalSchool,
    SchoolKind::BilingualSchool,
    SchoolKind::Agency,
    SchoolKind::University,
];

impl SchoolKind {
    /// The text the database and the API hold.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanguageCentre => "language_centre",
            Self::InternationalSchool => "international_school",
            Self::BilingualSchool => "bilingual_school",
            Self::Agency => "agency",
            Self::University => "university",
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        SCHOOL_KINDS.into_iter().find(|kind| kind.as_str() == text)
    }

    /// `KIND_LABEL`.
    #[must_use]
    pub const fn label(self) -> KindLabel {
        let (en, vi, plural_en, plural_vi) = match self {
            Self::LanguageCentre => (
                "Language centre",
                "Trung tâm Anh ngữ",
                "Language centres",
                "Trung tâm Anh ngữ",
            ),
            Self::InternationalSchool => (
                "International school",
                "Trường quốc tế",
                "International schools",
                "Trường quốc tế",
            ),
            Self::BilingualSchool => (
                "Bilingual school",
                "Trường song ngữ",
                "Bilingual schools",
                "Trường song ngữ",
            ),
            Self::Agency => (
                "Teacher agency",
                "Công ty cung ứng giáo viên",
                "Teacher agencies",
                "Công ty cung ứng giáo viên",
            ),
            Self::University => ("University", "Đại học", "Universities", "Đại học"),
        };
        KindLabel {
            en,
            vi,
            plural_en,
            plural_vi,
        }
    }
}

/// `isSchoolKind`.
#[must_use]
pub fn is_school_kind(v: &Value) -> bool {
    v.as_str().and_then(SchoolKind::parse).is_some()
}

pub const TENURES: [&str; 3] = ["lt1", "1to2", "2plus"];

/// `TENURE_LABEL`, in the order of [`TENURES`].
pub const TENURE_LABEL: [Label; 3] = [
    label("under 1 year", "dưới 1 năm"),
    label("1–2 years", "1–2 năm"),
    label("2+ years", "trên 2 năm"),
];

pub const ROLES: [&str; 4] = ["teacher", "head_teacher", "assistant", "other"];

/// `ROLE_LABEL`, in the order of [`ROLES`].
pub const ROLE_LABEL: [Label; 4] = [
    label("Teacher", "Giáo viên"),
    label("Head teacher / coordinator", "Tổ trưởng / điều phối"),
    label("Teaching assistant", "Trợ giảng"),
    label("Other staff", "Vị trí khác"),
];

pub const EMPLOYMENTS: [&str; 3] = ["full_time", "part_time", "contract"];

/// `EMPLOYMENT_LABEL`, in the order of [`EMPLOYMENTS`].
pub const EMPLOYMENT_LABEL: [Label; 3] = [
    label("Full-time", "Toàn thời gian"),
    label("Part-time", "Bán thời gian"),
    label("Freelance", "Tự do"),
];

pub const GOOD_TAGS: [&str; 8] = [
    "pays_on_time",
    "supportive_management",
    "materials_provided",
    "fair_hours",
    "paid_prep",
    "work_permit_help",
    "good_students",
    "training",
];

pub const BAD_TAGS: [&str; 8] = [
    "late_pay",
    "unpaid_prep",
    "last_minute_changes",
    "contract_issues",
    "high_workload",
    "poor_management",
    "pay_deductions",
    "no_work_permit_help",
];

/// `TAG_LABEL`: the good tags in the order of [`GOOD_TAGS`], then the bad ones in the order of [`BAD_TAGS`].
pub const TAG_LABEL: [Label; 16] = [
    label("Pays on time", "Trả lương đúng hạn"),
    label("Supportive management", "Quản lý hỗ trợ tốt"),
    label("Materials provided", "Có sẵn giáo trình, tài liệu"),
    label("Fair hours", "Giờ làm hợp lý"),
    label("Paid prep time", "Có trả tiền giờ soạn bài"),
    label("Helps with the work permit", "Hỗ trợ giấy phép lao động"),
    label("Motivated students", "Học viên chăm chỉ"),
    label("Good training", "Đào tạo tốt"),
    label("Late pay", "Trả lương trễ"),
    label("Unpaid prep time", "Không trả tiền giờ soạn bài"),
    label("Last-minute schedule changes", "Đổi lịch sát giờ"),
    label("Contract issues", "Vấn đề hợp đồng"),
    label("High workload", "Khối lượng công việc lớn"),
    label("Poor management", "Quản lý kém"),
    label("Unexpected pay deductions", "Bị trừ lương bất ngờ"),
    label(
        "No help with the work permit",
        "Không hỗ trợ giấy phép lao động",
    ),
];

fn listed(v: &Value, list: &[&str]) -> bool {
    v.as_str().is_some_and(|v| list.contains(&v))
}

/// `isGoodTag`.
#[must_use]
pub fn is_good_tag(v: &Value) -> bool {
    listed(v, &GOOD_TAGS)
}

/// `isBadTag`.
#[must_use]
pub fn is_bad_tag(v: &Value) -> bool {
    listed(v, &BAD_TAGS)
}

// Who counts. The four switches keep both branches in the code; the strict ones are off since 2026-10-06.
pub const ELIGIBLE_ACCOUNT_AGE_DAYS: i64 = 0;
pub const REQUIRE_PHONE: bool = false;
pub const VOTES_NEED_IDENTITY: bool = false;
pub const REVIEWS_NEED_PROOF: bool = false;
pub const VERIFY_IDENTITY_PATH: &str = "/dashboard/account/verify";

/// Pay shows only with this many distinct reports per pay period.
pub const PAY_MIN_REPORTS: usize = 5;
/// Reports older than this stop counting toward pay.
pub const PAY_MAX_AGE_YEARS: i32 = 3;

pub const SCHOOLS_PATH: &str = "/schools";
pub const SCHOOLS_SUBDOMAIN: &str = "schools";

pub const HCMC_AREAS: [&str; 22] = [
    "District 1",
    "Thu Duc City (D2 & D9)",
    "District 3",
    "District 4",
    "District 5",
    "District 6",
    "District 7",
    "District 8",
    "District 10",
    "District 11",
    "District 12",
    "Binh Thanh",
    "Phu Nhuan",
    "Tan Binh",
    "Tan Phu",
    "Go Vap",
    "Binh Tan",
    "Binh Chanh",
    "Nha Be",
    "Hoc Mon",
    "Cu Chi",
    "Thu Dau Mot",
];

/// Each area's Vietnamese name, in the order of [`HCMC_AREAS`].
const HCMC_AREA_VI: [&str; 22] = [
    "Quận 1",
    "TP. Thủ Đức (Q2 & Q9)",
    "Quận 3",
    "Quận 4",
    "Quận 5",
    "Quận 6",
    "Quận 7",
    "Quận 8",
    "Quận 10",
    "Quận 11",
    "Quận 12",
    "Bình Thạnh",
    "Phú Nhuận",
    "Tân Bình",
    "Tân Phú",
    "Gò Vấp",
    "Bình Tân",
    "Bình Chánh",
    "Nhà Bè",
    "Hóc Môn",
    "Củ Chi",
    "Thủ Dầu Một",
];

/// `isHcmcArea`.
#[must_use]
pub fn is_hcmc_area(v: &Value) -> bool {
    listed(v, &HCMC_AREAS)
}

/// An area as the reader reads it: Vietnamese on a Vietnamese page, as stored otherwise.
#[must_use]
pub fn area_label<'a>(area: &'a str, lang: &str) -> &'a str {
    if lang != "vi" {
        return area;
    }
    HCMC_AREAS
        .iter()
        .zip(HCMC_AREA_VI)
        .find(|(en, _)| **en == area)
        .map_or(area, |(_, vi)| vi)
}

pub const REVIEW_TEXT_MAX: i64 = 2000;
pub const REVIEW_ADVICE_MAX: i64 = 1000;
pub const REVIEW_TEXT_MIN: i64 = 20;

pub const REPORT_REASONS: [&str; 7] = [
    "false_or_misleading",
    "personal_info",
    "names_a_person",
    "harassment",
    "not_an_experience",
    "spam",
    "other",
];

/// `REPORT_REASON_LABEL`, in the order of [`REPORT_REASONS`].
pub const REPORT_REASON_LABEL: [Label; 7] = [
    label("False or misleading", "Sai sự thật hoặc gây hiểu lầm"),
    label("Shares personal information", "Tiết lộ thông tin cá nhân"),
    label(
        "Names or targets a person",
        "Nêu tên hoặc nhắm vào một cá nhân",
    ),
    label("Harassment or hate", "Quấy rối hoặc thù ghét"),
    label(
        "Not a real work experience",
        "Không phải trải nghiệm làm việc thật",
    ),
    label("Spam or advertising", "Spam hoặc quảng cáo"),
    label("Something else", "Lý do khác"),
];

pub const PURGE_AFTER_DAYS: i64 = 30;
pub const PENDING_MAX_DAYS: i64 = 60;
pub const ORPHAN_REVIEW_DAYS: i64 = 60;
pub const PROOFS_PENDING_MAX: i64 = 3;
pub const VOTE_LOG_KEEP_DAYS: i64 = 730;
pub const EXPIRED_PROOF_REASON: &str = "Not checked in time — please submit it again.";

pub const SUGGESTION_NOTE_MAX: i64 = 500;
pub const SUGGESTIONS_PENDING_MAX: i64 = 3;

pub const AWARD_FIRST_YEAR: i32 = 2026;
pub const AWARD_MIN_VOTERS: i64 = 10;
pub const AWARD_MIN_REVIEWS: i64 = 3;
/// Places per category: the Teachers' Choice and two finalists.
pub const AWARD_PLACES: usize = 3;
pub const AWARDS_PATH: &str = "/schools/awards";
