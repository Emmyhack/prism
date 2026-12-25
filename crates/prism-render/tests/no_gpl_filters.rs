//! ADR-012: Prism's filter graphs use none of `FFmpeg`'s GPL-only filters,
//! so an LGPL build runs every preview and export (#539). Every Rust source
//! file in the workspace, up to its tests, must name none of them as a
//! filter. `lgpl_filters_ffmpeg.rs` names them only to compare against.

use std::path::{Path, PathBuf};

fn sources(folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if path.is_dir() {
            if !matches!(name, "tests" | "target" | "benches") {
                sources(&path, found)?;
            }
        } else if path.extension().is_some_and(|extension| extension == "rs")
            && !name.ends_with("_tests.rs")
            && name != "tests.rs"
        {
            found.push(path);
        }
    }
    Ok(())
}

#[test]
fn no_shipped_filter_graph_names_a_gpl_only_filter() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for folder in ["crates", "apps"] {
        sources(&root.join(folder), &mut files)?;
    }
    assert!(files.len() > 100, "found only {} source files", files.len());
    let mut named = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file)?;
        let shipped = text.split("#[cfg(test)]").next().unwrap_or_default();
        for (line, content) in shipped.lines().enumerate() {
            for filter in prism_render::gpl_only_filters_in(content) {
                named.push(format!("{}:{}: {filter}", file.display(), line + 1));
            }
        }
    }
    assert!(named.is_empty(), "GPL-only FFmpeg filters: {named:#?}");
    Ok(())
}
