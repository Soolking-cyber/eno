//! Expected values are what the TypeScript answered: `oracle/pure.ts`. `COFFEE_FULL` names the unpacked full recording.

use js_compat::json::stringify;

use super::*;

const PURE: &str = concat!(
    include_str!("../tests/fixtures/coffee_sync/pure.jsonl"),
    include_str!("../tests/fixtures/coffee_sync/plan.jsonl"),
);

fn row(v: &Value) -> SheetRow {
    let text = |k: &str| v[k].as_str().map(str::to_owned);
    SheetRow {
        id: text("id").unwrap(),
        title: text("title").unwrap(),
        price: v["price"].as_f64(),
        expires: text("expires"),
        effective: text("effective"),
        stock: text("stock"),
    }
}

/// `String(n)`, as the recording wrote every number.
fn num(a: &Value) -> f64 {
    a.as_str().unwrap().parse().unwrap()
}

fn row_json(r: &SheetRow) -> Value {
    json!({ "id": r.id, "title": r.title, "price": r.price, "expires": r.expires, "effective": r.effective, "stock": r.stock })
}

#[test]
fn the_pure_functions_answer_as_typescript() {
    assert_eq!(COFFEE_ROWS.len(), 16);
    let full = std::env::var("COFFEE_FULL")
        .ok()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let mut count = 0;
    for line in full.as_deref().unwrap_or(PURE).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (a, r) = (&case["a"], &case["r"]);
        match case["f"].as_str().unwrap() {
            "markedUp" => assert_eq!(&json!(number::to_string(marked_up(num(a)))), r, "{line}"),
            "sheetNumber" => {
                let got = sheet_number(a.as_str().unwrap()).map(number::to_string);
                assert_eq!(&json!(got), r, "{line}");
            }
            "isOutOfStock" => assert_eq!(&json!(is_out_of_stock(a.as_str())), r, "{line}"),
            "parseSheet" => {
                let input = js_compat::json::parse(a.as_str().unwrap()).unwrap();
                match parse_sheet(&input) {
                    Err(_) => assert_eq!(case["throws"], "TypeError", "{line}"),
                    Ok(rows) => {
                        assert!(case.get("throws").is_none(), "{line}");
                        let got = rows.map(|rows| rows.iter().map(row_json).collect::<Vec<_>>());
                        // Both written as JavaScript writes them: 81000, not 81000.0.
                        assert_eq!(stringify(&got).unwrap(), stringify(r).unwrap(), "{line}");
                    }
                }
            }
            "planSync" => {
                let rows: Vec<SheetRow> = a["rows"].as_array().unwrap().iter().map(row).collect();
                let current = a["current"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| (e[0].as_str().unwrap().to_owned(), e[1].as_f64()))
                    .collect();
                let not_live = a["notLive"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_str().unwrap().to_owned())
                    .collect();
                let plan = plan_sync(&rows, &current, a["today"].as_str().unwrap(), &not_live);
                let got: Vec<Value> = plan.iter().map(PlanItem::to_json).collect();
                assert_eq!(stringify(&got).unwrap(), r.as_str().unwrap(), "{line}");
            }
            "sheetQuery" => assert_eq!(stringify(&sheet_query()).unwrap(), r.as_str().unwrap()),
            other => panic!("{other}"),
        }
        count += 1;
    }
    assert!(count > 100, "{count}");
    println!("{count} cases");
}
