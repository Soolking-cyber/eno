//! `src/lib/pricing-md.ts`; unit `shared:lib#41`, note `shared-lib-41.md`.
#![warn(clippy::all, clippy::todo)]

/// The rows of the partner fee table: listing, rate, charged on, when paid. They restate Operating Regulations Art. 8; the
/// TypeScript copy holds the same words while both live.
pub const PARTNER_FEES: [(&str, &str, &str, &str); 3] = [
    (
        "Second-hand goods, rentals of anything other than real property",
        "10%",
        "Sale price, or the whole rental contract",
        "When the deal closes",
    ),
    (
        "Apartment, house or office, lease of 1 year or longer",
        "20%",
        "One month’s rent",
        "Once, when the tenant signs the lease",
    ),
    (
        "Apartment, house or office, lease of 6 months to under 1 year",
        "15%",
        "One month’s rent",
        "Once, when the tenant signs the lease",
    ),
];

/// The body of `/pricing.md`. `site_name` is `SITE_NAME`, `site_origin` is `SITE_ORIGIN`.
#[must_use]
pub fn pricing_markdown(site_name: &str, site_origin: &str) -> String {
    let rows = PARTNER_FEES
        .map(|(listing, rate, on, when)| format!("| {listing} | {rate} | {on} | {when} |"))
        .join("\n");
    format!(
        r#"# {site_name} pricing

> Creating an account, browsing, posting and contacting sellers are currently free. This page lists partner service fees and commissions under Article 8 of the Operating Regulations. For separate shop promotions, see the [advertising policy]({site_origin}/advertising-policy).

## Free

| What | Price |
| --- | --- |
| Browsing and searching listings | 0 VND |
| Creating an account | 0 VND |
| Posting your own listings | 0 VND (no listing fee; anyone who posts their own listings pays no partner service fee, including for apartments, houses and offices) |
| Contacting a seller | 0 VND (in-app chat for a listing posted on {site_name}; a linked listing is answered on its source site) |

## Partner service fees

Paid by a service partner that has signed an agreement under Article 3, to the operator, when it closes a deal with a customer the operator sent. Rates include value-added tax. A deal that does not close incurs no fee. Buyers and tenants never pay these.

| Listing | Rate | Charged on | When paid |
| --- | --- | --- | --- |
{rows}

## What a buyer pays, and to whom

- The operator collects no money from buyers for transactions on the platform, makes no payment on anyone’s behalf and holds no one’s money.
- Where a service on the platform is provided by a licensed third party, what the operator receives is a commission under its contract with that provider. The buyer pays the provider directly, by the method the provider publishes, not the platform.
- The operator may earn a commission from some partners and linked shops when a buyer purchases through a link on the platform. The buyer does not pay that commission, and it does not change the price the buyer pays; links that can earn it are labelled “Ad”.

## If this changes

The fees are set by Article 8 of the [Operating Regulations]({site_origin}/regulations#fees) and the fees section of the [Terms]({site_origin}/terms). If paid services for sellers are introduced later, or the rates above change, the price list is published there in Vietnamese dong at least 20 days before they apply.
"#
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn writes_the_bytes_the_typescript_writes() {
        let mut lines = 0;
        for line in include_str!("../tests/fixtures/pricing_md.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let got = pricing_markdown(
                case["name"].as_str().unwrap(),
                case["origin"].as_str().unwrap(),
            );
            assert_eq!(got, case["body"].as_str().unwrap());
            lines += 1;
        }
        assert!(lines >= 3);
    }
}
