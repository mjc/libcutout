//! Embed the catalog's files as an offline fallback for the first load.
#[path = "src/site/demo/library/catalog.rs"]
mod catalog;

use std::{env, fmt::Write, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from("../../docs/mockups");
    let source = fs::read_to_string(root.join(catalog::CATALOG))?;
    let files = catalog::file_list(&source).ok_or("invalid demo catalog")?;
    let mut code = String::from("&[\n");
    for path in files.iter().map(String::as_str).chain([catalog::CATALOG]) {
        let file = root.join(path);
        println!("cargo:rerun-if-changed={}", file.display());
        writeln!(
            code,
            "({path:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../docs/mockups/{path}\"))),"
        )?;
    }
    code.push(']');
    fs::write(
        PathBuf::from(env::var("OUT_DIR")?).join("demo_files.rs"),
        code,
    )?;
    Ok(())
}
