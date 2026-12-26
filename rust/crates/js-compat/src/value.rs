//! What JavaScript makes of a value of the wrong type. `None` is `undefined`.

use serde_json::Value;

use crate::number;

/// Whether `if (value)` runs.
#[must_use]
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `String(value)`.
#[must_use]
pub fn to_text(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => number::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => join(items, ","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

/// `items.join(separator)`: null leaves its place empty.
#[must_use]
pub fn join<'a>(items: impl IntoIterator<Item = &'a Value>, separator: &str) -> String {
    let text = |item: &Value| {
        if item.is_null() {
            String::new()
        } else {
            to_text(Some(item))
        }
    };
    let texts: Vec<String> = items.into_iter().map(text).collect();
    texts.join(separator)
}

/// `Number(value)`.
#[must_use]
pub fn to_number(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Object(_)) => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => number::from_text(s),
        Some(array @ Value::Array(_)) => number::from_text(&to_text(Some(array))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_value_of_the_wrong_type_becomes_what_javascript_makes_of_it() {
        // value, Boolean(value), String(value), Number(value); from Bun
        for (value, truth, text, number) in [
            (json!(null), false, "null", 0.0),
            (json!(0), false, "0", 0.0),
            (json!(-0.0), false, "0", 0.0),
            (json!(1e21), true, "1e+21", 1e21),
            (json!(""), false, "", 0.0),
            (json!(" 10.5 "), true, " 10.5 ", 10.5),
            (json!("0x1A"), true, "0x1A", 26.0),
            (json!([]), true, "", 0.0),
            (json!([7]), true, "7", 7.0),
            (json!([1, null, [2, "a"]]), true, "1,,2,a", f64::NAN),
            (json!({}), true, "[object Object]", f64::NAN),
            (json!(true), true, "true", 1.0),
        ] {
            assert_eq!(truthy(Some(&value)), truth, "{value}");
            assert_eq!(to_text(Some(&value)), text, "{value}");
            let got = to_number(Some(&value));
            assert!(
                got == number || (got.is_nan() && number.is_nan()),
                "{value}: {got}"
            );
        }
        assert!(!truthy(None));
        assert!(to_number(None).is_nan());
    }
}
