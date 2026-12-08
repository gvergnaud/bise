"""A task's worktree cloned copy-on-write from the template (cow.rs), end to end.

A real hub (bise sbd, scripted model) on a throwaway repo: two
`sb spawn --place new`, each worktree a clean checkout of main's tip on its
own branch, cloned from the template (the hub log says so on APFS; a
plain checkout elsewhere, the test then checks only the worktrees); the
template is no agent's worktree (not in the worktrees list the agents get),
the repo's config gains no extensions.worktreeConfig, and a drop removes
the worktree, never the template.

Run: python3 -u tests/cow_worktree_e2e.py
"""
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e  # noqa: E402
import placing  # noqa: E402
from e2e import EXE, check, out, sh  # noqa: E402


def main():
    if not os.path.exists(EXE):
        sys.exit("build first: cd rust && cargo build")
    E = e2e.Env()
    sh(E.ws, "mkdir -p d/e && echo deep > d/e/g && ln -s README link && git add -A && git commit -qm files")
    tip = out(E.ws, "git rev-parse HEAD")
    ok = True
    try:
        c = E.start_hub()
        c.wait_status("main", "idle", 60)
        wts = {}
        for n in ("ca", "cb"):
            c.say('[[bash: sb spawn %s --place new --objective "{{bash: true}}"]]' % n)
            wts[n], _ = placing.placed_worktree(E.ws, n)
            c.wait_idle(n, "main")
        for n, wt in wts.items():
            check(out(wt, "git rev-parse HEAD") == tip, "%s at main's tip" % n)
            check(out(wt, "git rev-parse --abbrev-ref HEAD") == "sb/%s" % n, "%s on its branch" % n)
            check(open(os.path.join(wt, "d/e/g")).read() == "deep\n" and os.path.islink(os.path.join(wt, "link")), "%s's files" % n)
            check(out(wt, "git status --porcelain --ignored") == "", "%s is clean" % n)
        log = open(os.path.join(E.state, "hub.log")).read()
        # macOS on APFS: cloned; elsewhere a plain checkout that says why
        # the log's path may be /tmp where git says /private/tmp
        cow = all("/worktrees/%s/ws cloned from the template" % n in log for n in wts)
        if not cow:
            why = [l for l in log.splitlines() if "not cloned:" in l]
            check(why and all("APFS" in l or "not macOS" in l for l in why), "only a volume that cannot clone skips it: %s" % why)
        if cow:
            tpl = os.path.join(E.state, "worktrees", ".template.noindex", "ws")
            check(os.path.isdir(tpl), "the template at %s" % tpl)
        else:
            print("this volume cannot clone: plain checkouts, the clone part skipped")
        check(subprocess.run(["git", "-C", E.ws, "config", "--get", "extensions.worktreeConfig"],
                             capture_output=True).returncode != 0, "the repo's config gains no worktreeConfig")
        names = [a.get("name") for a in (c.state or {}).get("agents", [])]
        check(".template.noindex" not in " ".join(str(x) for x in names), "no agent for the template: %r" % names)

        # a drop removes ca's worktree, never the template
        c.say("[[bash: sb drop ca]]")
        c.wait(lambda: not os.path.exists(wts["ca"]), 60, "ca's worktree removed")
        if cow:
            check(os.path.isdir(tpl), "the template stays")
            check(out(wts["cb"], "git status --porcelain") == "", "cb untouched")
    except AssertionError as e:
        print("FAIL:", e)
        ok = False
    finally:
        E.close()
    print("PASS cow_worktree_e2e" if ok else "FAIL cow_worktree_e2e")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
