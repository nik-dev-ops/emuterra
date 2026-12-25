//! The file-system boundary of `emuterra-termcore`: only the
//! scrollback spill and the custom syntax reader may use `std::fs`, and the
//! crate header names both. A third use needs a seam (and an entry here).

use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &["scrollback.rs", "custom.rs"];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("src is readable") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn only_the_named_modules_touch_the_file_system() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut offenders = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        let text = std::fs::read_to_string(&file).expect("readable");
        let uses_fs = text.lines().any(|l| {
            let l = l.trim_start();
            !l.starts_with("//") && (l.contains("std::fs") || l.contains("fs::File"))
        });
        if uses_fs && !ALLOWED.contains(&name.as_str()) {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "file-system use outside the named boundary: {offenders:?}"
    );
    let lib = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs"))
        .expect("lib.rs");
    assert!(lib.contains("scrollback spill") && lib.contains("syntax/custom.rs"));
}
