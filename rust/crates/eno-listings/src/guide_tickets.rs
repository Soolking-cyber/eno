//! `src/lib/guide-tickets.ts`; unit `area:buy#1`, note `area-buy-1.md`.
//!
//! A tour or a ticket under a few travel guides. The reader's click goes through `/api/buy/<key>?from=guide` and is counted there.
//!
//! ⛔ A fixed list by guide, never a rule on words: a page gets a link only when someone has read both pages. ⛔ No price here: the seller
//! changes it by date and country.
#![warn(unused, clippy::all, clippy::todo)]

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub key: &'static str,
    pub campaign_id: &'static str,
    pub page: &'static str,
    pub en: &'static str,
    pub vi: &'static str,
    pub guides: &'static [&'static str],
}

pub const KLOOK_CAMPAIGN_ID: &str = "4704521809526929067";
pub const GETYOURGUIDE_CAMPAIGN_ID: &str = "6872416627387563539";

/// The list of the TypeScript, to which a test holds it through `rust/contract/guide-tickets.json`.
pub static GUIDE_TICKETS: [Ticket; 5] = [
    Ticket {
        key: "gyg-cu-chi",
        campaign_id: GETYOURGUIDE_CAMPAIGN_ID,
        page: "https://www.getyourguide.com/ho-chi-minh-city-l272/ho-chi-minh-city-cu-chi-tunnels-morning-or-afternoon-tour-t60689/",
        en: "Cu Chi Tunnels guided tour on GetYourGuide",
        vi: "Tour Địa đạo Củ Chi có hướng dẫn viên trên GetYourGuide",
        guides: &["cu-chi-tunnels"],
    },
    Ticket {
        key: "gyg-my-son",
        campaign_id: GETYOURGUIDE_CAMPAIGN_ID,
        page: "https://www.getyourguide.com/hoi-an-l831/hoi-an-my-son-sanctuary-rice-paper-with-boat-trip-lunch-t464261/",
        en: "My Son tour from Hoi An or Da Nang on GetYourGuide",
        vi: "Tour Mỹ Sơn từ Hội An hoặc Đà Nẵng trên GetYourGuide",
        guides: &["my-son-sanctuary"],
    },
    Ticket {
        key: "klook-cu-chi",
        campaign_id: KLOOK_CAMPAIGN_ID,
        page: "https://www.klook.com/activity/1471-cu-chi-tunnels-experience-ho-chi-minh-city/",
        en: "Cu Chi Tunnels half-day tour on Klook",
        vi: "Tour nửa ngày Địa đạo Củ Chi trên Klook",
        guides: &["dia-dao-cu-chi-gia-ve-cach-di"],
    },
    Ticket {
        key: "klook-my-son",
        campaign_id: KLOOK_CAMPAIGN_ID,
        page: "https://www.klook.com/activity/9371-my-son-sanctuary-tour-da-nang/",
        en: "My Son day tour from Da Nang on Klook",
        vi: "Tour Mỹ Sơn từ Đà Nẵng trên Klook",
        guides: &["thanh-dia-my-son-gia-ve-cach-di"],
    },
    Ticket {
        key: "klook-van-mieu",
        campaign_id: KLOOK_CAMPAIGN_ID,
        page: "https://www.klook.com/activity/237349-temple-of-literature-ticket-in-ha-noi/",
        en: "Temple of Literature ticket with a guide on Klook",
        vi: "Vé Văn Miếu kèm hướng dẫn viên trên Klook",
        guides: &[
            "temple-of-literature-hanoi",
            "van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua",
        ],
    },
];

/// The first ticket that names the guide.
#[must_use]
pub fn guide_ticket(slug: &str) -> Option<&'static Ticket> {
    GUIDE_TICKETS.iter().find(|t| t.guides.contains(&slug))
}

#[must_use]
pub fn ticket_by_key(key: &str) -> Option<&'static Ticket> {
    GUIDE_TICKETS.iter().find(|t| t.key == key)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashSet;

    use serde_json::Value;

    use super::*;

    fn contract(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_list_of_the_typescript() {
        let exported = contract(include_str!("../../../contract/guide-tickets.json"));
        assert_eq!(serde_json::to_value(&GUIDE_TICKETS).unwrap(), exported);
    }

    #[test]
    fn each_guide_exists_and_has_one_ticket() {
        let guides = contract(include_str!("../../../contract/guides.json"));
        let known: HashSet<&str> = guides["guides"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|guide| guide["slug"].as_str())
            .collect();
        let mut seen = HashSet::new();
        for ticket in &GUIDE_TICKETS {
            assert_eq!(ticket_by_key(ticket.key), Some(ticket));
            for slug in ticket.guides {
                assert!(known.contains(slug) && seen.insert(slug), "{slug}");
                assert_eq!(guide_ticket(slug), Some(ticket));
            }
        }
        for nobody in ["some-other-guide", "", "Cu-chi-tunnels", "cu-chi"] {
            assert_eq!(guide_ticket(nobody), None);
        }
        for nobody in ["KLOOK-CU-CHI", "", "klook-cu-chi ", "cu-chi-tunnels"] {
            assert_eq!(ticket_by_key(nobody), None);
        }
    }
}
