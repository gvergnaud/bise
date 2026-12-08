use super::*;
use crate::worktree::git;

fn sh(dir: &Path, script: &str) {
    let ok = std::process::Command::new("/bin/sh").arg("-c").arg(script).current_dir(dir).status().unwrap().success();
    assert!(ok, "{script}");
}

/// A repo with two commits on main, its worktrees' root next to it.
fn repo(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("sb-cow-{}-{}-{}", tag, std::process::id(), crate::util::now_ms()));
    let ws = root.join("repo");
    std::fs::create_dir_all(&ws).unwrap();
    sh(
        &ws,
        "git init -q -b main && git config user.email t@t && git config user.name t && git config commit.gpgsign false \
         && mkdir -p d/e && echo a > f && echo deep > d/e/g && ln -s f link && printf 'ign\\n' > .gitignore \
         && git add -A && git commit -qm one && echo b >> f && git commit -qam two",
    );
    let root = root.canonicalize().unwrap();
    (root.clone(), root.join("repo"), root.join("worktrees"))
}

fn made(ws: &Path, wts: &Path, branch: &str, base: &str) -> (PathBuf, Made) {
    let path = wts.join(branch).join("repo");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let m = add(ws, wts, true, branch, &path, base).unwrap();
    (path, m)
}

/// The clone is a worktree like a checkout: its branch at base, its files,
/// a clean status that still sees an edit of the same size, and nothing of
/// the template's ignored files.
#[test]
fn a_clone_is_a_clean_worktree_at_its_base() {
    if !is_apfs(&std::env::temp_dir()) {
        return;
    }
    let (root, ws, wts) = repo("clean");
    let one = git(&ws, &["rev-parse", "main~"]).unwrap();
    let two = git(&ws, &["rev-parse", "main"]).unwrap();
    let (p, m) = made(&ws, &wts, "a", &two);
    assert_eq!(m, Made::Cloned);
    assert_eq!(git(&p, &["rev-parse", "HEAD"]).unwrap(), two);
    assert_eq!(git(&p, &["symbolic-ref", "--short", "HEAD"]).unwrap(), "a");
    assert_eq!(std::fs::read_to_string(p.join("f")).unwrap(), "a\nb\n");
    assert_eq!(std::fs::read_to_string(p.join("d/e/g")).unwrap(), "deep\n");
    assert!(std::fs::symlink_metadata(p.join("link")).unwrap().file_type().is_symlink());
    assert_eq!(git(&p, &["status", "--porcelain"]).unwrap(), "");
    // worktreeConfig off: never turned on, the clone's index refreshed
    assert!(git(&ws, &["config", "--get", "extensions.worktreeConfig"]).is_err(), "the repo's config is untouched");
    assert!(git(&ws, &["config", "--get", "core.checkStat"]).is_err());
    assert_eq!(git(&p, &["diff-files", "--name-only"]).unwrap(), "", "no stat mismatch left");
    // a same-size edit (another mtime) shows
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(p.join("f"), "x\ny\n").unwrap();
    assert_eq!(git(&p, &["status", "--porcelain"]).unwrap(), " M f");
    // the template, dirtied and older: the next clone is clean at its base
    let tpl = template_of(&wts, &ws);
    std::fs::write(tpl.join("ign"), "ignored").unwrap();
    std::fs::write(tpl.join("f"), "dirty").unwrap();
    let (q, m) = made(&ws, &wts, "b", &one);
    assert_eq!(m, Made::Cloned);
    assert_eq!(git(&q, &["rev-parse", "HEAD"]).unwrap(), one);
    assert_eq!(std::fs::read_to_string(q.join("f")).unwrap(), "a\n");
    assert!(!q.join("ign").exists());
    assert_eq!(git(&q, &["status", "--porcelain", "--ignored"]).unwrap(), "");
    // the first clone kept its own edit
    assert_eq!(std::fs::read_to_string(p.join("f")).unwrap(), "x\ny\n");
    // worktreeConfig on (the user's): the stat setting in the clone's own config
    sh(&ws, "git config extensions.worktreeConfig true");
    let (r, m) = made(&ws, &wts, "c", &two);
    assert_eq!(m, Made::Cloned);
    assert_eq!(git(&r, &["config", "--worktree", "core.checkStat"]).unwrap(), "minimal");
    assert!(git(&ws, &["config", "--get", "core.checkStat"]).is_err(), "the repo's own config is untouched");
    assert_eq!(git(&r, &["status", "--porcelain"]).unwrap(), "");
    let _ = std::fs::remove_dir_all(root);
}

/// The template is never an agent's worktree: under a dot folder (the
/// sweep skips it) and left out of the worktrees list.
#[test]
fn the_template_is_known_as_one() {
    let wts = Path::new("/h/worktrees/p-1");
    let tpl = template_of(wts, Path::new("/code/dashboard"));
    assert_eq!(tpl, wts.join(".template.noindex/dashboard"));
    assert!(is_template(&tpl));
    assert!(!is_template(&wts.join("fix/dashboard")));
}

/// Off, or a volume that cannot clone: a plain checkout, the same worktree.
#[test]
fn off_is_a_plain_checkout() {
    let (root, ws, wts) = repo("off");
    let two = git(&ws, &["rev-parse", "main"]).unwrap();
    let path = wts.join("a/repo");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let m = add(&ws, &wts, false, "a", &path, &two).unwrap();
    assert!(matches!(m, Made::Checkout(_)), "{m:?}");
    assert_eq!(git(&path, &["status", "--porcelain"]).unwrap(), "");
    assert!(!template_of(&wts, &ws).exists());
    let _ = std::fs::remove_dir_all(root);
}

/// A sparse checkout: a plain one (the template is the whole tree).
#[test]
fn a_sparse_checkout_is_not_cloned() {
    let (root, ws, wts) = repo("sparse");
    sh(&ws, "git sparse-checkout set d");
    let two = git(&ws, &["rev-parse", "main"]).unwrap();
    let (_, m) = made(&ws, &wts, "a", &two);
    assert!(matches!(&m, Made::Checkout(why) if why.contains("sparse") || why.contains("macOS")), "{m:?}");
    assert!(!template_of(&wts, &ws).exists());
    let _ = std::fs::remove_dir_all(root);
}

/// The numbers of the PR, on a real repo (a throwaway clone of it):
/// `COW_BENCH_REPO=<repo> COW_BENCH_MODE=clone|plain COW_BENCH_NAME=<n>
/// cargo test -p switchboard --lib cow::tests::bench -- --ignored --nocapture`
/// makes one worktree of the repo's HEAD in `<repo>-wt/<n>/` and prints its time.
#[test]
#[ignore]
fn bench() {
    let ws = PathBuf::from(std::env::var("COW_BENCH_REPO").expect("COW_BENCH_REPO"));
    let clone = std::env::var("COW_BENCH_MODE").as_deref() != Ok("plain");
    let name = std::env::var("COW_BENCH_NAME").unwrap_or_else(|_| "bench".into());
    let wts = PathBuf::from(format!("{}-wt", ws.display()));
    let head = git(&ws, &["rev-parse", "HEAD"]).unwrap();
    let path = wts.join(&name).join("repo");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let t0 = std::time::Instant::now();
    let m = add(&ws, &wts, clone, &format!("bench/{name}"), &path, &head).unwrap();
    println!("BENCH {name} {m:?} {} ms", t0.elapsed().as_millis());
}
