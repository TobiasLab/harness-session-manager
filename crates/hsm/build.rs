//! Adds the git commit to `hsm --version`, so a git-based install shows which build it runs.
//! Without git, or when the source is not in hsm's own repository (e.g. a source tarball, even
//! one unpacked inside another repository), the version is the plain package version.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let version = env!("CARGO_PKG_VERSION");

    // The script runs in this package's directory. If that is not `crates/hsm/` of the enclosing
    // repository, the repository is someone else's and its commit says nothing about this source.
    let own_repo = git(&["rev-parse", "--show-prefix"]).as_deref() == Some("crates/hsm/");
    let hash = if own_repo { git(&["rev-parse", "--short", "HEAD"]) } else { None };
    match hash {
        Some(hash) => println!("cargo:rustc-env=HSM_VERSION={version} ({hash})"),
        None => println!("cargo:rustc-env=HSM_VERSION={version}"),
    }
    if !own_repo {
        return;
    }

    // Rerun when HEAD moves. The reflog changes on every commit and checkout and exists even when
    // the branch ref is packed; a missing watched file would force a rebuild every time. Without
    // a reflog, fall back to HEAD (changes on checkout) and the branch ref (changes on commit).
    // `--git-path` resolves these correctly in a worktree, where `.git` is a file.
    let git_path = |name: &str| git(&["rev-parse", "--path-format=absolute", "--git-path", name]);
    if let Some(reflog) = git_path("logs/HEAD").filter(|p| Path::new(p).exists()) {
        println!("cargo:rerun-if-changed={reflog}");
        return;
    }
    if let Some(head) = git_path("HEAD") {
        println!("cargo:rerun-if-changed={head}");
    }
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"])
        && let Some(branch_ref) = git_path(&branch)
    {
        println!("cargo:rerun-if-changed={branch_ref}");
    }
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_string())
}
