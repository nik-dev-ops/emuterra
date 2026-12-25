//! The build information of the **command line** program: `GIT_SHA`,
//! `BUILD_DATE` and the `russh` version.
//!
//! The three values are **compiled in**, so they are the same in every copy
//! of the binary and they are the same in every build of the same commit.
//!
//! **The clock is never read** — the date is `SOURCE_DATE_EPOCH` and nothing
//! else — and the commit **degrades to `unknown`** in a release tarball, which
//! has no `.git` in it. The rules and the reason for each are in
//! [`build_support.rs`](../../build_support.rs), which this file `include!`s
//! so that the window's build script and this one share **one**
//! implementation.

include!("../../build_support.rs");

fn main() {
    emit(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
    embed_guide();
    embed_icon();
}

/// The command line program's own icon, **in the executable**.
///
/// Explorer draws the file's icon, and a file with no icon resource gets the
/// platform's generic one — so `emt.exe` in a folder of other programs
/// is one of them. The mark is the same one the window carries
/// (`crates/emuterra-ui/src/app_icon.rs`).
///
/// The resource script is compiled by `rc.exe` — the Windows resource
/// compiler — which `embed-resource` finds in the Windows Kits, and the result
/// is handed to the linker as the binary's own resource section.
///
/// **Nothing happens on a platform that has no such thing**: the check is the
/// *target*'s operating system and not the host's.
fn embed_icon() {
    println!("cargo:rerun-if-changed=emuterra.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let result = embed_resource::compile_for("emuterra.rc", ["emt"], embed_resource::NONE);
    if let Err(e) = result.manifest_optional() {
        // The icon is decoration: a build that cannot produce it is still a
        // build, and the reason goes to the log rather than to a failed build.
        println!("cargo:warning=the command line program's icon was not embedded: {e}");
    }
}

/// `emt docs`: write `$OUT_DIR/guide_pages.rs`, a table of
/// `(slug, markdown)` with one `include_str!` per `docs/guide/*.md`, so a new
/// page needs no code change. `README.md` is the slug `index`.
fn embed_guide() {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = manifest.join("../../docs/guide");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut pages: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(read) = std::fs::read_dir(&dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            let slug = if stem == "README" { "index" } else { stem };
            println!("cargo:rerun-if-changed={}", path.display());
            pages.push((slug.to_string(), path.canonicalize().unwrap_or(path)));
        }
    }
    pages.sort();
    let mut out = String::from("pub static PAGES: &[(&str, &str)] = &[\n");
    for (slug, path) in &pages {
        out.push_str(&format!(
            "    ({slug:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    out.push_str("];\n");
    let target = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("guide_pages.rs");
    std::fs::write(target, out).expect("write guide_pages.rs");
}
