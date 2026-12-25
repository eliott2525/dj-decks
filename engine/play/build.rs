//! Puts into the program from which commit and how it was built, so that each report says so.

use std::env::var;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DECK_VERSION_AS");
    println!("cargo:rustc-env=DECK_VERSION={}", told_version().unwrap_or_else(version));
    println!("cargo:rustc-env=DECK_RUST={}", rust_version());
    println!("cargo:rustc-env=DECK_TARGET={}", var("TARGET").unwrap_or_default());
    println!("cargo:rustc-env=DECK_PROFILE={}", var("PROFILE").unwrap_or_default());
    println!("cargo:rustc-env=DECK_FEATURES={}", var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default());
}

/// What the one who builds it says that it is. For an engine in a folder without its own git.
fn told_version() -> Option<String> {
    let text = var("DECK_VERSION_AS").ok()?;
    // One line, because cargo reads line by line.
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// The commit, with "+changes" when something in `engine/` or `library/` differs from it. "unknown" without git.
fn version() -> String {
    // Cargo runs this again when one of these changes: an edit in the engine or the library, or another commit.
    for folder in ["..", "../../library"] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_name() != "target" {
                watch(&entry.path());
            }
        }
    }
    let Some(commit) = git(&["rev-parse", "--short=7", "HEAD"]) else {
        return "unknown".into();
    };
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", file]) {
            watch(Path::new(&path));
        }
    }
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--git-path", &branch])
    {
        watch(Path::new(&path));
    }
    let changes = git(&["status", "--porcelain", "--", "..", "../../library"]).is_none_or(|list| !list.is_empty());
    format!("{commit}{}", if changes { "+changes" } else { "" })
}

/// A path that doesn't exist would make cargo run this every time.
fn watch(path: &Path) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// What git says, in one line. `None` when there is no git, no repository, or an error.
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").env("GIT_OPTIONAL_LOCKS", "0").args(args).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    out.status.success().then(|| text.lines().next().unwrap_or_default().to_string())
}

fn rust_version() -> String {
    let rustc = var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = Command::new(rustc).arg("--version").output().map(|out| out.stdout).unwrap_or_default();
    String::from_utf8_lossy(&out).trim().to_string()
}
