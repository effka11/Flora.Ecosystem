//! Regenerates the checked-in `generated/` artifacts from `design/*.json` and
//! `i18n/<locale>/*.json`.

use std::path::{Path, PathBuf};

use flora_tokens::{
    ColorsDoc, GridDoc, generate_design_kotlin, generate_design_rust, generate_design_swift,
    generate_i18n_kotlin, generate_i18n_rust, generate_i18n_swift, generate_tokens_css,
    generate_trellis_css, generate_trellis_kotlin, generate_trellis_swift, load_trellis,
    parse_catalog, validate_catalogs,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = crate_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("flora-tokens must live at libs/flora_tokens")?;

    let grid = GridDoc::parse(&read(repo_root.join("design/grid.json"))?)?;
    let colors = ColorsDoc::parse(&read(repo_root.join("design/colors.json"))?)?;
    let en = parse_catalog(&read(repo_root.join("i18n/en/common.json"))?)?;
    let ru = parse_catalog(&read(repo_root.join("i18n/ru/common.json"))?)?;
    let ar = parse_catalog(&read(repo_root.join("i18n/ar/common.json"))?)?;
    let catalogs = [("en", &en), ("ru", &ru), ("ar", &ar)];
    validate_catalogs(&catalogs)?;
    let trellis = load_trellis(repo_root)?;

    let generated = crate_dir.join("generated");
    std::fs::create_dir_all(&generated)?;
    std::fs::write(
        generated.join("design_tokens.rs"),
        generate_design_rust(&grid, &colors),
    )?;
    std::fs::write(
        generated.join("design_tokens.kt"),
        generate_design_kotlin(&grid, &colors),
    )?;
    std::fs::write(
        generated.join("design_tokens.swift"),
        generate_design_swift(&grid, &colors),
    )?;
    std::fs::write(
        generated.join("tokens.css"),
        generate_tokens_css(&grid, &colors),
    )?;
    std::fs::write(
        generated.join("i18n_keys.rs"),
        generate_i18n_rust(&catalogs)?,
    )?;
    std::fs::write(
        generated.join("i18n_keys.kt"),
        generate_i18n_kotlin(&catalogs)?,
    )?;
    std::fs::write(
        generated.join("i18n_keys.swift"),
        generate_i18n_swift(&catalogs)?,
    )?;
    std::fs::write(
        generated.join("trellis.css"),
        generate_trellis_css(&trellis),
    )?;
    std::fs::write(
        generated.join("trellis.kt"),
        generate_trellis_kotlin(&trellis),
    )?;
    std::fs::write(
        generated.join("trellis.swift"),
        generate_trellis_swift(&trellis),
    )?;
    println!(
        "flora-tokens: regenerated design_tokens.rs, design_tokens.kt, design_tokens.swift, tokens.css, i18n_keys.rs, i18n_keys.kt, i18n_keys.swift, trellis.css, trellis.kt, trellis.swift ({} keys, {} locales)",
        en.len(),
        catalogs.len()
    );
    Ok(())
}

fn read(path: PathBuf) -> Result<String, Box<dyn std::error::Error>> {
    std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()).into())
}
