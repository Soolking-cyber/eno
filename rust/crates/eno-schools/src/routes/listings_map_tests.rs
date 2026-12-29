#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn a_place_is_read_back_as_it_was_written() {
    for at in ["10.7769,106.7009", "~16.0471,108.2068", "-10,0.5"] {
        assert_eq!(point_at(parse_at(at).unwrap()), at);
    }
    for not in [
        "", "0,0", "10.7", "91,10", "1000,1", "10,20,30", "~~1,2", "1e1,2", " 1,2",
    ] {
        assert!(parse_at(not).is_none(), "{not}");
    }
}

fn group(subcategory: &str, listing_type: &str, unit: &str, n: i64, prices: (f64, f64)) -> Group {
    Group {
        name: Name {
            city: String::new(),
            district: None,
            lat: None,
            lng: None,
        },
        subcategory: Some(subcategory.to_owned()),
        listing_type: listing_type.to_owned(),
        currency: DONG.to_owned(),
        unit: unit.to_owned(),
        n,
        low: Some(prices.0),
        high: Some(prices.1),
        id: Some(format!("{subcategory}{n}")),
    }
}

fn point(groups: &[Group]) -> String {
    let mut sum = Sum::at(parse_at("1,2").unwrap());
    groups.iter().for_each(|group| sum.add(group));
    js_compat::json::stringify(&sum.point("1,2".to_owned())).unwrap()
}

#[test]
fn prices_speak_only_for_their_own_kind() {
    let flat = group("apartment-rental", "rent", "VND/month", 2, (7e6, 9e6));
    let bike = group("motorbike-rental", "rent", "VND/month", 2, (1e6, 2e6));
    assert_eq!(
        point(&[flat, bike]),
        r#"{"at":"1,2","lat":1,"lng":2,"n":4,"min":1000000,"max":9000000,"glyph":"apartment","per":"rent/month","mo":7000000,"homes":2}"#
    );
    let job = group("teaching", "job", "VND/month", 3, (2e7, 3e7));
    let sofa = group("furniture", "sell", "VND", 1, (5e5, 5e5));
    assert_eq!(
        point(&[job, sofa]),
        r#"{"at":"1,2","lat":1,"lng":2,"n":4,"min":500000,"max":500000,"glyph":"other"}"#
    );
    let mut dollars = group("teaching", "job", "VND/month", 1, (900.0, 900.0));
    dollars.currency = "$".to_owned();
    assert_eq!(
        point(&[dollars]),
        r#"{"at":"1,2","lat":1,"lng":2,"n":1,"min":900,"max":null,"glyph":"other","id":"teaching1","cur":"$","job":true}"#
    );
}
