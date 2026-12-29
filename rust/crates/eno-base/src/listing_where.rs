//! Which listings: the one filter that the feed, the saved searches, the hubs, the ads and the sitemaps build and pass on. The unit
//! `shared:app/api/listings#1` owns this file: [`ListingWhere::push_sql`] writes the filter for everybody, [`push_order`] the order.
//!
//! Filters are values: they are compared and hashed, because the counts are remembered per filter.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use eno_db::sqlx::{Postgres, QueryBuilder};

/// Prisma's rules: an empty `And` is true, an empty `Or` false, an empty `In` false, an empty `NotIn` true. A `NOT` over a NULL column is
/// NULL, so the row is out.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ListingWhere {
    And(Vec<ListingWhere>),
    Or(Vec<ListingWhere>),
    Not(Box<ListingWhere>),
    Is(Column, Test),
    /// `category: { slug: { in } }`
    CategorySlug(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    Id,
    Verified,
    Status,
    SellerId,
    ExternalId,
    CategoryId,
    SubcategorySlug,
    ListingType,
    Featured,
    Price,
    PriceUnit,
    Condition,
    Title,
    TitleVi,
    Location,
    District,
    City,
    Lat,
    Lng,
    BuildingKey,
    SearchText,
    /// The same column, as an expression that has no index.
    SearchTextOfRow,
    /// [`Column::Title`], [`Column::TitleVi`] and [`Column::Model`] in lower case, where a sub-select has them: `ILIKE` makes them so once for
    /// each of its patterns.
    TitleLower,
    TitleViLower,
    ModelLower,
    BrandSlug,
    Model,
    MarketPosition,
    Attributes,
    FacetTokens,
    PostedAt,
    CreatedAt,
    UpdatedAt,
    SoldAt,
    TakenDownAt,
    Video,
    Images,
    AffiliateUrl,
    Year,
    MileageKm,
    EngineL,
    EngineCc,
    AreaM2,
    SalaryM,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Test {
    Null,
    NotNull,
    Equals(Scalar),
    Differs(Scalar),
    In(Vec<Scalar>),
    NotIn(Vec<Scalar>),
    Above(Scalar),
    AtLeast(Scalar),
    Below(Scalar),
    AtMost(Scalar),
    /// `%` and `_` in the text are wildcards, as Prisma leaves them.
    Contains {
        text: String,
        any_case: bool,
    },
    StartsWith {
        text: String,
        any_case: bool,
    },
    EndsWith {
        text: String,
        any_case: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Scalar {
    Flag(bool),
    Text(String),
    Whole(i64),
    Number(Number),
    Time(DbTime),
}

/// A double that can be compared and hashed, by its bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Number(u64);

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        // -0 and 0 are one number.
        Self((value + 0.0).to_bits())
    }
}

impl From<Number> for f64 {
    fn from(value: Number) -> Self {
        Self::from_bits(value.0)
    }
}

/// `ORDER BY`, the primary key last, so that no two rows tie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ListingOrder {
    pub column: OrderColumn,
    pub descending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OrderColumn {
    Id,
    RankScore,
    PostedAt,
    CreatedAt,
    Price,
    Views,
    SavedCount,
    ContactCount,
    Verified,
}

impl Column {
    /// Has the text in lower case.
    #[must_use]
    pub const fn is_lower(self) -> bool {
        matches!(
            self,
            Self::TitleLower | Self::TitleViLower | Self::ModelLower
        )
    }

    /// Its name in `"Listing"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Verified => "verified",
            Self::Status => "status",
            Self::SellerId => "sellerId",
            Self::ExternalId => "externalId",
            Self::CategoryId => "categoryId",
            Self::SubcategorySlug => "subcategorySlug",
            Self::ListingType => "listingType",
            Self::Featured => "featured",
            Self::Price => "price",
            Self::PriceUnit => "priceUnit",
            Self::Condition => "condition",
            Self::Title => "title",
            Self::TitleVi => "titleVi",
            Self::Location => "location",
            Self::District => "district",
            Self::City => "city",
            Self::Lat => "lat",
            Self::Lng => "lng",
            Self::BuildingKey => "buildingKey",
            Self::SearchText | Self::SearchTextOfRow => "searchText",
            Self::TitleLower => "titleLower",
            Self::TitleViLower => "titleViLower",
            Self::ModelLower => "modelLower",
            Self::BrandSlug => "brandSlug",
            Self::Model => "model",
            Self::MarketPosition => "marketPosition",
            Self::Attributes => "attributes",
            Self::FacetTokens => "facetTokens",
            Self::PostedAt => "postedAt",
            Self::CreatedAt => "createdAt",
            Self::UpdatedAt => "updatedAt",
            Self::SoldAt => "soldAt",
            Self::TakenDownAt => "takenDownAt",
            Self::Video => "video",
            Self::Images => "images",
            Self::AffiliateUrl => "affiliateUrl",
            Self::Year => "year",
            Self::MileageKm => "mileageKm",
            Self::EngineL => "engineL",
            Self::EngineCc => "engineCc",
            Self::AreaM2 => "areaM2",
            Self::SalaryM => "salaryM",
        }
    }
}

impl OrderColumn {
    /// Its name in `"Listing"`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::RankScore => "rankScore",
            Self::PostedAt => "postedAt",
            Self::CreatedAt => "createdAt",
            Self::Price => "price",
            Self::Views => "views",
            Self::SavedCount => "savedCount",
            Self::ContactCount => "contactCount",
            Self::Verified => "verified",
        }
    }
}

/// `"column"`, or `alias."column"`.
fn push_column(sql: &mut QueryBuilder<Postgres>, alias: &'static str, column: &'static str) {
    if !alias.is_empty() {
        sql.push(alias).push(".");
    }
    sql.push("\"").push(column).push("\"");
}

impl ListingWhere {
    /// The filter as one condition over `"Listing"`, which the query calls `alias` (`""`: it has no other name). Every value is bound. `%`,
    /// `_` and `\` in a text are not escaped, as Prisma does not.
    pub fn push_sql(&self, sql: &mut QueryBuilder<Postgres>, alias: &'static str) {
        let (parts, between, empty) = match self {
            Self::And(parts) => (parts, " AND ", "TRUE"),
            Self::Or(parts) => (parts, " OR ", "FALSE"),
            Self::Not(inner) => {
                sql.push("NOT (");
                inner.push_sql(sql, alias);
                sql.push(")");
                return;
            }
            Self::CategorySlug(slugs) => {
                push_column(sql, alias, Column::CategoryId.as_str());
                sql.push(r#" IN (SELECT id FROM "Category" WHERE slug = ANY("#);
                sql.push_bind(slugs.clone()).push("))");
                return;
            }
            Self::Is(column, test) => return test.push_sql(sql, alias, *column),
        };
        if parts.is_empty() {
            sql.push(empty);
            return;
        }
        sql.push("(");
        for (at, part) in parts.iter().enumerate() {
            if at > 0 {
                sql.push(between);
            }
            part.push_sql(sql, alias);
        }
        sql.push(")");
    }
}

impl Scalar {
    fn push(&self, sql: &mut QueryBuilder<Postgres>) {
        match self {
            Self::Flag(value) => sql.push_bind(*value),
            Self::Text(value) => sql.push_bind(value.clone()),
            Self::Whole(value) => sql.push_bind(*value),
            Self::Number(value) => sql.push_bind(f64::from(*value)),
            Self::Time(value) => sql.push_bind(*value),
        };
    }

    fn text(&self) -> Option<String> {
        match self {
            Self::Text(value) => Some(value.clone()),
            _ => None,
        }
    }
}

impl Test {
    fn push_sql(&self, sql: &mut QueryBuilder<Postgres>, alias: &'static str, column: Column) {
        // An empty `NOT IN` is true also for a NULL column.
        match self {
            Self::In(values) if values.is_empty() => {
                sql.push("FALSE");
                return;
            }
            Self::NotIn(values) if values.is_empty() => {
                sql.push("TRUE");
                return;
            }
            _ => {}
        }
        push_column(sql, alias, column.as_str());
        if column == Column::SearchTextOfRow {
            sql.push(" || ''");
        }
        let (operator, value) = match self {
            Self::Null => {
                sql.push(" IS NULL");
                return;
            }
            Self::NotNull => {
                sql.push(" IS NOT NULL");
                return;
            }
            Self::In(values) => return push_list(sql, values, " = ANY(", " IN ("),
            Self::NotIn(values) => return push_list(sql, values, " <> ALL(", " NOT IN ("),
            Self::Contains { text, any_case } => {
                return push_like(sql, column, format!("%{text}%"), *any_case);
            }
            Self::StartsWith { text, any_case } => {
                return push_like(sql, column, format!("{text}%"), *any_case);
            }
            Self::EndsWith { text, any_case } => {
                return push_like(sql, column, format!("%{text}"), *any_case);
            }
            Self::Equals(value) => (" = ", value),
            Self::Differs(value) => (" <> ", value),
            Self::Above(value) => (" > ", value),
            Self::AtLeast(value) => (" >= ", value),
            Self::Below(value) => (" < ", value),
            Self::AtMost(value) => (" <= ", value),
        };
        sql.push(operator);
        value.push(sql);
    }
}

/// Texts go as one array, so that the statement is the same for one id and for two hundred.
fn push_list(
    sql: &mut QueryBuilder<Postgres>,
    values: &[Scalar],
    array: &'static str,
    list: &'static str,
) {
    if let Some(texts) = values.iter().map(Scalar::text).collect::<Option<Vec<_>>>() {
        sql.push(array).push_bind(texts).push(")");
        return;
    }
    sql.push(list);
    for (at, value) in values.iter().enumerate() {
        if at > 0 {
            sql.push(", ");
        }
        value.push(sql);
    }
    sql.push(")");
}

fn push_like(sql: &mut QueryBuilder<Postgres>, column: Column, pattern: String, any_case: bool) {
    if column.is_lower() {
        // What Postgres does for `ILIKE` in UTF-8.
        sql.push(" LIKE lower(").push_bind(pattern).push(")");
        return;
    }
    sql.push(if any_case { " ILIKE " } else { " LIKE " });
    sql.push_bind(pattern);
}

/// ` ORDER BY …`. An order that does not end in the primary key gets it, the highest first.
pub fn push_order(sql: &mut QueryBuilder<Postgres>, alias: &'static str, order: &[ListingOrder]) {
    let has_key = order.iter().any(|o| o.column == OrderColumn::Id);
    let key = ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    };
    let all = order.iter().chain((!has_key).then_some(&key));
    for (at, by) in all.enumerate() {
        sql.push(if at == 0 { " ORDER BY " } else { ", " });
        push_column(sql, alias, by.column.as_str());
        sql.push(if by.descending { " DESC" } else { " ASC" });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_statement() {
        let text = |t: &str| Scalar::Text(t.to_owned());
        let is = ListingWhere::Is;
        let filter = ListingWhere::And(vec![
            is(Column::Verified, Test::Equals(Scalar::Flag(true))),
            is(Column::SellerId, Test::NotIn(vec![text("a"), text("b")])),
            is(Column::SellerId, Test::NotIn(Vec::new())),
            is(
                Column::Year,
                Test::In(vec![Scalar::Whole(1), Scalar::Whole(2)]),
            ),
            ListingWhere::Or(Vec::new()),
            ListingWhere::Not(Box::new(ListingWhere::Or(vec![
                is(
                    Column::AffiliateUrl,
                    Test::StartsWith {
                        text: "a%".to_owned(),
                        any_case: true,
                    },
                ),
                is(Column::Video, Test::Null),
            ]))),
            ListingWhere::CategorySlug(vec!["jobs".to_owned()]),
        ]);
        let mut sql = QueryBuilder::new("");
        filter.push_sql(&mut sql, "l");
        push_order(
            &mut sql,
            "l",
            &[ListingOrder {
                column: OrderColumn::Price,
                descending: false,
            }],
        );
        assert_eq!(
            sql.sql().as_str(),
            r#"(l."verified" = $1 AND l."sellerId" <> ALL($2) AND TRUE AND l."year" IN ($3, $4) AND FALSE AND NOT ((l."affiliateUrl" ILIKE $5 OR l."video" IS NULL)) AND l."categoryId" IN (SELECT id FROM "Category" WHERE slug = ANY($6))) ORDER BY l."price" ASC, l."id" DESC"#
        );
        let mut bare = QueryBuilder::new("");
        is(Column::Id, Test::Equals(text("x"))).push_sql(&mut bare, "");
        assert_eq!(bare.sql().as_str(), r#""id" = $1"#);
    }
}
