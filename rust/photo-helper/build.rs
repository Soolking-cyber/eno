//! Links libvips as it stands in sharp's npm package: one file that holds libvips, GLib and every decoder. `ENO_LIBVIPS` names that file.
use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-env-changed=ENO_LIBVIPS");
    let library = env::var("ENO_LIBVIPS").map_err(|_| "ENO_LIBVIPS is not set, see README.md")?;
    let library = fs::canonicalize(&library).map_err(|error| format!("ENO_LIBVIPS: {error}"))?;
    println!("cargo:rerun-if-changed={}", library.display());
    let out = env::var("OUT_DIR")?;
    let mac = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    // The three names the bindings ask for are all in the one file.
    for name in ["vips", "glib-2.0", "gobject-2.0"] {
        let link = Path::new(&out).join(format!("lib{name}.{}", if mac { "dylib" } else { "so" }));
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&library, &link)?;
    }
    println!("cargo:rustc-link-search=native={out}");
    // In the image the library lies beside the program. A build for tests also finds it where it was.
    let beside = if mac { "@loader_path" } else { "$ORIGIN" };
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{beside}");
    if env::var("PROFILE").is_ok_and(|profile| profile != "release") {
        let folder = library.parent().ok_or("a file has a folder")?;
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{}", folder.display());
    }
    Ok(())
}
