//! A task's worktree, cloned copy-on-write (APFS `clonefile`) from an idle
//! template checkout instead of written file by file, as the dashboard
//! repo's `tools/cowtree` does. `git worktree add` of his dashboard repo
//! (80k files) takes ~20 s, 1.4 GB and ~94k FSEvents; a clone takes ~3 s
//! and only the blocks that later change.
//!
//! The template is a detached worktree of the repo at
//! `<worktrees>/.template.noindex/<repo>` (`.noindex`: Spotlight skips it;
//! a dot name: the sweep skips it), moved to the new worktree's base before
//! each clone. The new worktree is registered with `git worktree add
//! --no-checkout`, gets clones of the template's top-level entries and of
//! its index. Clones have new inodes and ctimes, which git's index stat
//! check sees as changes: a repo with `extensions.worktreeConfig` on (the
//! user's choice; bise never turns it on) gets `core.checkStat=minimal` +
//! `core.trustctime=false` in the clone's own `config.worktree` (git then
//! compares size and mtime and never rehashes); else the clone's index is
//! refreshed once (`update-index --refresh`: one rehash of the tree, no
//! write of its files).
//!
//! Not macOS, not APFS, the template on another volume than the worktree,
//! a bare repo, one with `core.worktree` or a sparse checkout, `[worktree]
//! clone = false`, or any step failing: a plain `git worktree add`, as
//! before. Only the place
//! worker (daemon/place_work.rs, one job at a time per hub) calls [`add`],
//! so the template needs no lock.
//!
//! Owns: the template and the clone. Not here: the branch and path names,
//! what follows (worktree.rs `GitEnv`).

use std::path::{Path, PathBuf};

/// The template's folder in `<worktrees>`.
pub const TEMPLATE_DIR: &str = ".template.noindex";

/// No hook in the template: its checkouts are bise's, never the user's.
const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];

/// The template of the repo at `ws`, for worktrees under `worktrees`.
pub fn template_of(worktrees: &Path, ws: &Path) -> PathBuf {
    worktrees.join(TEMPLATE_DIR).join(crate::sweep::repo_name(ws))
}

/// Whether `p` is (in) a template: no agent's worktree, never listed.
pub fn is_template(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str() == TEMPLATE_DIR)
}

/// How [`add`] made the worktree.
#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    Cloned,
    /// A plain `git worktree add`, with why not a clone.
    Checkout(String),
}

/// `git worktree add -q -b <branch> <path> <base>` from the repo at `ws`
/// (`base`: a commit), cloned from the template when `clone` and the
/// volume allow it. `path`'s parent exists.
pub fn add(ws: &Path, worktrees: &Path, clone: bool, branch: &str, path: &Path, base: &str) -> Result<Made, String> {
    let why = if clone { cloned(ws, worktrees, branch, path, base).err() } else { Some("off ([worktree] clone = false)".into()) };
    let Some(why) = why else { return Ok(Made::Cloned) };
    let ps = path.to_string_lossy();
    crate::worktree::git(ws, &["worktree", "add", "-q", "-b", branch, &ps, base])?;
    Ok(Made::Checkout(why))
}

/// The clone, or why not; a failure past `worktree add` leaves no
/// worktree, no branch and no folder behind.
fn cloned(ws: &Path, worktrees: &Path, branch: &str, path: &Path, base: &str) -> Result<(), String> {
    let tpl = template_of(worktrees, ws);
    let minimal = eligible(ws, tpl.parent().unwrap_or(worktrees), path)?;
    ensure_template(ws, &tpl, base)?;
    let ps = path.to_string_lossy();
    crate::worktree::git(ws, &["worktree", "add", "-q", "--no-checkout", "-b", branch, &ps, base])?;
    fill(&tpl, path, base, minimal).inspect_err(|_| {
        let admin = crate::worktree::git(path, &["rev-parse", "--absolute-git-dir"]).ok();
        let _ = std::fs::remove_dir_all(path);
        if let Some(a) = admin {
            let _ = std::fs::remove_dir_all(a);
        }
        let _ = crate::worktree::git(ws, &["branch", "-D", branch]);
    })
}

/// macOS, the template's folder and the worktree's on one APFS volume, a
/// plain repo, no sparse checkout (the template is the whole tree). Ok:
/// whether the repo has `extensions.worktreeConfig` on (the per-worktree
/// stat setting needs it).
fn eligible(ws: &Path, tpl_parent: &Path, path: &Path) -> Result<bool, String> {
    if !cfg!(target_os = "macos") {
        return Err("not macOS".into());
    }
    let parent = path.parent().ok_or("no parent")?;
    std::fs::create_dir_all(tpl_parent).map_err(|e| format!("{}: {e}", tpl_parent.display()))?;
    if !is_apfs(parent) {
        return Err(format!("{} is not on APFS", parent.display()));
    }
    if dev(parent) != dev(tpl_parent) {
        return Err(format!("{} is on another volume than {}", parent.display(), tpl_parent.display()));
    }
    let get = |k: &str| crate::worktree::git(ws, &["config", "--get", k]).unwrap_or_default();
    if get("core.bare") == "true" || !get("core.worktree").is_empty() {
        return Err("a bare repo or core.worktree set".into());
    }
    if get("core.sparseCheckout") == "true" {
        return Err("a sparse checkout".into());
    }
    Ok(get("extensions.worktreeConfig") == "true")
}

/// The template at `base`, clean, its index fresh (made at first).
fn ensure_template(ws: &Path, tpl: &Path, base: &str) -> Result<(), String> {
    let git = crate::worktree::git;
    if !tpl.join(".git").exists() {
        // -f: a template folder deleted by hand is still registered
        let ts = tpl.to_string_lossy();
        git(ws, &[&NO_HOOKS[..], &["worktree", "add", "-q", "-f", "--detach", &ts, base]].concat())?;
    } else if git(tpl, &["rev-parse", "HEAD"]).ok().as_deref() != Some(base)
        || !git(tpl, &["status", "--porcelain", "--ignored"])?.is_empty()
    {
        git(tpl, &[&NO_HOOKS[..], &["checkout", "-q", "-f", "--detach", base]].concat())?;
        git(tpl, &["clean", "-ffdxq"])?;
    }
    let _ = git(tpl, &["update-index", "-q", "--refresh"]);
    Ok(())
}

/// The worktree at `path` (registered, no checkout) gets the template's
/// files and index, the stat setting (`minimal`) or a refreshed index,
/// then the post-checkout hook a plain `worktree add` runs.
fn fill(tpl: &Path, path: &Path, base: &str, minimal: bool) -> Result<(), String> {
    let git = crate::worktree::git;
    for e in std::fs::read_dir(tpl).map_err(|e| format!("{}: {e}", tpl.display()))? {
        let e = e.map_err(|e| e.to_string())?;
        if e.file_name() != ".git" {
            clonefile(&e.path(), &path.join(e.file_name()))?;
        }
    }
    let admin = |d: &Path| git(d, &["rev-parse", "--absolute-git-dir"]).map(PathBuf::from);
    clonefile(&admin(tpl)?.join("index"), &admin(path)?.join("index"))?;
    if minimal {
        git(path, &["config", "--worktree", "core.checkStat", "minimal"])?;
        git(path, &["config", "--worktree", "core.trustctime", "false"])?;
    } else {
        // exit 1 when a file differs: none does, and status would say
        let _ = git(path, &["update-index", "-q", "--refresh"]);
    }
    let zero = "0".repeat(base.len());
    let _ = git(path, &["hook", "run", "--ignore-missing", "post-checkout", "--", &zero, base, "1"]);
    Ok(())
}

fn dev(p: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.dev())
}

#[cfg(target_os = "macos")]
fn cstr(p: &Path) -> Result<std::ffi::CString, String> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn is_apfs(p: &Path) -> bool {
    let Ok(c) = cstr(p) else { return false };
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return false;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(s.f_fstypename.as_ptr()) };
    name.to_bytes() == b"apfs"
}

#[cfg(not(target_os = "macos"))]
fn is_apfs(_: &Path) -> bool {
    false
}

/// `<sys/clonefile.h>`: a symlink cloned as a link (not in every libc).
#[cfg(target_os = "macos")]
const CLONE_NOFOLLOW: u32 = 0x0001;

/// `clonefile(2)`: a file or a whole folder, its blocks shared.
#[cfg(target_os = "macos")]
fn clonefile(src: &Path, dst: &Path) -> Result<(), String> {
    let (s, d) = (cstr(src)?, cstr(dst)?);
    if unsafe { libc::clonefile(s.as_ptr(), d.as_ptr(), CLONE_NOFOLLOW) } != 0 {
        return Err(format!("clonefile {} -> {}: {}", src.display(), dst.display(), std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn clonefile(src: &Path, _: &Path) -> Result<(), String> {
    Err(format!("clonefile {}: not macOS", src.display()))
}

#[cfg(test)]
#[path = "cow_tests.rs"]
mod tests;
