#!/usr/bin/env python3
"""Every relative link and anchor in the Markdown files resolves.

Usage: python ci/check-links.py [FILE_OR_DIR ...]
"""

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

LINK = re.compile(r"\[[^\]]*\]\(([^)]+)\)")
HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*$")
EXTERNAL = ("http://", "https://", "mailto:")
SKIP_DIRS = {".git", "target", "node_modules"}

def slug(text):
    out = "".join(c for c in text.strip().lower()
                  if c.isalnum() or c in " -_")
    return out.replace(" ", "-")

def headings(path):
    ids, seen = set(), {}
    for line in path.read_text(encoding="utf-8", errors="replace").split("\n"):
        m = HEADING.match(line)
        if not m:
            continue
        s = slug(m.group(2))
        if s in seen:
            seen[s] += 1
            s = f"{s}-{seen[s]}"
        else:
            seen[s] = 0
        ids.add(s)
    return ids

def documents(roots):
    for root in roots:
        p = pathlib.Path(root)
        if p.is_file():
            if p.suffix == ".md":
                yield p
            continue
        for q in sorted(p.rglob("*.md")):
            if any(part in SKIP_DIRS for part in q.parts):
                continue
            yield q

def git(*args):
    if shutil.which("git") is None:
        return None
    r = subprocess.run(("git",) + args, capture_output=True, text=True)
    return None if r.returncode != 0 else r.stdout

def tracked_set(cwd=None):
    top = git("rev-parse", "--show-toplevel")
    if top is None or not top.strip():
        return None
    out = git("ls-files", "-z")
    if out is None:
        return None
    return pathlib.Path(top.strip()), {p for p in out.split("\0") if p}

def relative_to(root, target):
    absolute = pathlib.Path(os.path.abspath(target))
    for base in (absolute, absolute.resolve() if absolute.is_symlink() else absolute):
        try:
            return base.relative_to(root)
        except ValueError:
            continue
    return None

def in_a_clone(root, tracked, target):
    rel = relative_to(root, target)
    if rel is None:
        return True
    rel = str(rel).replace(os.sep, "/")
    return rel in tracked or any(t.startswith(rel + "/") for t in tracked)

def clone_reason(root, tracked, target):
    if in_a_clone(root, tracked, target):
        return None
    rel = relative_to(root, target)
    if rel is not None and git("check-ignore", "-q", "--",
                               str(rel).replace(os.sep, "/")) is not None:
        return "ignored by git"
    return "not tracked"

def check(roots, root, tracked):
    cache, findings, checked = {}, [], 0
    for doc in documents(roots):
        text = doc.read_text(encoding="utf-8", errors="replace")
        for n, line in enumerate(text.split("\n"), 1):
            for target in LINK.findall(line):
                target = target.strip()
                if target.startswith(EXTERNAL) or not target:
                    continue
                checked += 1
                path_part, _, anchor = target.partition("#")
                target_doc = doc
                if path_part:
                    target_doc = doc.parent / path_part
                    if not target_doc.exists():
                        findings.append(f"{doc}:{n}  ->  {path_part}"
                                        f"  (no such file)")
                        continue
                    why = clone_reason(root, tracked, target_doc)
                    if why:
                        findings.append(
                            f"{doc}:{n}  ->  {path_part}  ({why}: a clone has "
                            f"no such file)")
                        continue
                    if target_doc.suffix != ".md":
                        continue
                if anchor:
                    target_doc = target_doc.resolve()
                    if target_doc not in cache:
                        cache[target_doc] = headings(target_doc)
                    if anchor not in cache[target_doc]:
                        findings.append(f"{doc}:{n}  ->  {target}"
                                        f"  (no such heading)")
    return findings, checked

def main(argv):
    args = argv[1:]
    if args == ["--self-test"]:
        return self_test()
    roots = args or ["README.md", "CONTRIBUTING.md", "CHANGELOG.md", "docs"]

    got = tracked_set()
    if got is None:
        print("  the \"would a clone have this?\" check could not run: git is "
              "absent, or these paths are not inside a git work tree")
        print("LINKS 0  BROKEN 0  CLONE-CHECK not-run")
        return 3
    root, tracked = got

    findings, checked = check(roots, root, tracked)
    for f in findings:
        print(f"  {f}")
    print(f"LINKS {checked}  BROKEN {len(findings)}")
    return 1 if findings else 0

DOC = """# Fixture

- [tracked](tracked.md)
- [untracked](untracked.md)
- [ignored](ignored.md)
- [absent](absent.md)
"""

def self_test():
    if shutil.which("git") is None:
        print("SELF-TEST skipped: git not on PATH")
        return 77
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="check-links-selftest-"))
    cwd = pathlib.Path.cwd()
    try:
        for name, body in (("tracked.md", "# H\n\n## H two\n"),
                           ("untracked.md", "# U\n"),
                           ("ignored.md", "# I\n"),
                           (".gitignore", "ignored.md\n"),
                           ("doc.md", DOC)):
            (tmp / name).write_text(body, encoding="utf-8")
        env = dict(os.environ, GIT_CONFIG_GLOBAL="/dev/null",
                   GIT_CONFIG_SYSTEM="/dev/null")
        for cmd in (["git", "init", "-q"],
                    ["git", "add", "tracked.md", ".gitignore", "doc.md"]):
            if subprocess.run(cmd, cwd=tmp, env=env,
                              capture_output=True).returncode != 0:
                print("  SELF-TEST could not build the fixture repository")
                return 1
        os.chdir(tmp)
        try:
            got = tracked_set()
            if got is None:
                print("  SELF-TEST the fixture repository is not readable by git")
                return 1
            root, tracked = got
            reasons = {}
            for name in ("tracked.md", "untracked.md", "ignored.md"):
                reasons[name] = clone_reason(root, tracked, tmp / name) \
                    or "in a clone"
            reasons["absent.md"] = "absent"
            findings, checked = check(["doc.md"], root, tracked)
        finally:
            os.chdir(cwd)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    want = {"tracked.md": "in a clone",
            "untracked.md": "not tracked",
            "ignored.md": "ignored by git",
            "absent.md": "absent"}
    bad = [f"{k}: {reasons[k]!r}, wanted {v!r}"
           for k, v in want.items() if reasons[k] != v]
    reported = sorted(f.rsplit("  ", 1)[1] for f in findings)
    want_reported = ["(ignored by git: a clone has no such file)",
                     "(no such file)",
                     "(not tracked: a clone has no such file)"]
    if reported != want_reported:
        bad.append(f"the fixture reported {reported}, wanted {want_reported}")
    if checked != 4:
        bad.append(f"the fixture looked at {checked} links, wanted 4")
    if bad:
        for b in bad:
            print(f"  SELF-TEST {b}")
        return 1
    print("SELF-TEST ok: a tracked file is quiet, and untracked / ignored / "
          "absent are told apart")
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv))
