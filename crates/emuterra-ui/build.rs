//! The build information of the **window**: `GIT_SHA` and `BUILD_DATE`.
//!
//! The same rules as the command line program's build script, and the **same
//! implementation**: this file `include!`s
//! [`build_support.rs`](../../build_support.rs), so the two builds cannot
//! disagree about what a build is.
//!
//! **The clock is never read** — the date is `SOURCE_DATE_EPOCH` and nothing
//! else — and the commit **degrades to `unknown`** in a release tarball, which
//! has no `.git` in it.
//!
//! The window reads these values in its *Help → About* panel; the build script
//! is here so that the window's build is as reproducible as the command line
//! program's.

include!("../../build_support.rs");

fn main() {
    emit(std::path::Path::new(env!("CARGO_MANIFEST_DIR")));
    embed_icon();
}

/// The application's own icon, **in the executable**.
///
/// A window icon and an executable icon are two different things, and Windows
/// needs both: the window's is what the title bar and the taskbar draw (it is
/// set at runtime, in `src/app_icon.rs`), and the executable's is what
/// Explorer draws for the file and what a shortcut carries.
///
/// The resource script is compiled by `rc.exe` — the Windows resource
/// compiler — which `embed-resource` finds in the Windows Kits, and the
/// result is handed to the linker as the binary's own resource section.
///
/// **Nothing happens on a platform that has no such thing.** The check is the
/// *target*'s operating system, and not the host's: a Linux build of this
/// crate — the Docker image, the AppImage — must not look for `rc.exe`, and a
/// Windows build of it must not be skipped because the machine happens to be
/// running something else.
fn embed_icon() {
    println!("cargo:rerun-if-changed=emuterra-gui.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let result =
        embed_resource::compile_for("emuterra-gui.rc", ["emuterra-gui"], embed_resource::NONE);
    if let Err(e) = result.manifest_optional() {
        // The icon is decoration: a build that cannot produce it is still a
        // build, and the reason goes to the log rather than to a failed
        // build.
        println!("cargo:warning=the application's icon was not embedded: {e}");
    }
}
