//! Adds the git commit to `hsm --version`, so a git-based install shows which build it runs.
//! Without git or a repository (e.g. a source tarball) the version is the plain package version.

use std::process::Command;

fn main() {
    let version = env!("CARGO_PKG_VERSION");
    match git(&["rev-parse", "--short", "HEAD"]) {
        Some(hash) => println!("cargo:rustc-env=HSM_VERSION={version} ({hash})"),
        None => println!("cargo:rustc-env=HSM_VERSION={version}"),
    }

    // Rerun when HEAD moves: on checkout HEAD changes, on commit the branch ref changes.
    // `--git-path` resolves both correctly in a worktree, where `.git` is a file.
    println!("cargo:rerun-if-changed=build.rs");
    if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", "HEAD"]) {
        println!("cargo:rerun-if-changed={path}");
    }
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", &branch])
    {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
}
