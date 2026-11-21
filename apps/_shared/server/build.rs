//! Wraps the checked-in generated shell/bff contract modules so rustfmt never
//! sees (and never rewrites) the generated sources; `contract-schema --generate
//! --check` stays authoritative.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let schema = manifest.join("schema");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir"));
    let mut wrapper = String::new();
    for module in ["bff_policy", "shell_contract"] {
        let path = schema.join(format!("{module}.rs"));
        println!("cargo:rerun-if-changed={}", path.display());
        wrapper.push_str(&format!(
            "pub mod {module} {{\n    include!({path:?});\n}}\n",
            path = path.display().to_string()
        ));
    }
    std::fs::write(out.join("schema_include.rs"), wrapper).expect("write schema wrapper");
    emit_rerun(&schema);
}

fn emit_rerun(schema: &Path) {
    println!("cargo:rerun-if-changed={}", schema.display());
}
