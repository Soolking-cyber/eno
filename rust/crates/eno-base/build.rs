//! Writes the drawings of the npm package simple-icons for `src/brand_icons.rs`: 4.6 MB that the repository does not hold.
//!
//! `ENO_SIMPLE_ICONS` names the unpacked package; the image and the `photo` job of rust.yml set it, and then a drawing that is missing stops
//! the build. Else it is taken from the node_modules of this checkout, and without them the program is built with no drawing at all.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let here = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let names = here.join("../../contract/brand-icons.json");
    println!("cargo:rerun-if-env-changed=ENO_SIMPLE_ICONS");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", names.display());

    let named = env::var_os("ENO_SIMPLE_ICONS").map(PathBuf::from);
    let must = named.is_some();
    let package = named.unwrap_or_else(|| here.join("../../../node_modules/simple-icons"));
    let version = package.join("package.json");
    // ⚠️ Not for a file that is missing: cargo would build this crate again each time.
    if version.is_file() {
        println!("cargo:rerun-if-changed={}", version.display());
    }
    let icons: Vec<(String, String)> = serde_json::from_slice(&fs::read(&names)?)?;
    let drawings: Result<Vec<String>, String> = icons
        .iter()
        .map(|(slug, _)| drawing(&package, slug))
        .collect();
    let drawings = match drawings {
        Err(error) if must => return Err(error.into()),
        Err(error) => {
            println!(
                "cargo:warning=no brand logos in this build: {error}. For them name the unpacked package in ENO_SIMPLE_ICONS, or run `bun install` and `touch rust/crates/eno-base/build.rs`."
            );
            Vec::new()
        }
        Ok(drawings) => drawings,
    };
    let to = PathBuf::from(env::var("OUT_DIR")?).join("brand-icon-paths.json");
    Ok(fs::write(to, serde_json::to_vec(&drawings)?)?)
}

/// The `path` of `icons/<slug>.svg`, which holds one path and nothing else.
fn drawing(package: &Path, slug: &str) -> Result<String, String> {
    let file = package.join("icons").join(format!("{slug}.svg"));
    let svg = fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let path = svg
        .split_once("<path d=\"")
        .and_then(|(_, rest)| rest.strip_suffix("\"/></svg>"))
        .filter(|path| !path.is_empty() && !path.contains(['"', '<', '&']));
    Ok(path
        .ok_or_else(|| format!("{}: not one path", file.display()))?
        .to_owned())
}
