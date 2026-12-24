//! Turns the error codes of rust/contract/errors.json into a table the compiler can look a code up in.

use std::{env, error::Error, fs, path::Path};

const CONTRACT: &str = "../../contract/errors.json";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed={CONTRACT}");
    let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(CONTRACT)?)?;
    let codes: Vec<&str> = json["codes"]
        .as_array()
        .ok_or("errors.json has no `codes`")?
        .iter()
        .filter_map(|code| code.as_str())
        .collect();
    let answers = json["wrapper"]
        .as_object()
        .ok_or("errors.json has no `wrapper`")?;
    let mut spellings: Vec<&str> = answers
        .values()
        .filter_map(|answer| answer["headers"]["content-type"].as_str())
        .collect();
    spellings.dedup();
    let [json_type] = spellings[..] else {
        return Err(
            format!("the wrapper spells its content type in several ways: {spellings:?}").into(),
        );
    };
    let cap = json["jsonBodyCapBytes"]
        .as_u64()
        .ok_or("errors.json has no `jsonBodyCapBytes`")?;
    let source = format!(
        "const CODES: &[&str] = &{codes:?};\n\
         /// How Next spells it for `NextResponse.json`.\n\
         pub const JSON_CONTENT_TYPE: &str = {json_type:?};\n\
         /// The largest JSON body a route reads unless it sets its own limit.\n\
         pub const JSON_BODY_CAP: usize = {cap};\n"
    );
    let out = env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?;
    Ok(fs::write(Path::new(&out).join("errors.rs"), source)?)
}
