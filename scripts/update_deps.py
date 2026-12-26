#!/usr/bin/env python3
"""Update what NoteTypeSys is built from, and keep only what still works.

    python scripts/update_deps.py                  update, test, undo what fails
    python scripts/update_deps.py --dry-run        only say what would change
    python scripts/update_deps.py --schedule weekly   run by itself (Windows); "off" ends that
    python scripts/update_deps.py --restore        go back after an interrupted run

Rules:
  * Compatible versions only. Newer main versions are listed in the report, never taken.
  * Crates with a changed copy in vendor/ stay as they are, with everything released alongside them.
    Exact pins ("=1.2.3") stay, too.
  * A version must have been public for some days (--min-age), so that a hijacked or broken release has
    been noticed before it gets here.
  * Tests run before and after. If something that passed no longer does, the files go back. The updates
    are then tried in halves, so that one bad crate does not hold up the good ones.
  * winget only touches build tools that are already installed, and puts the old version back on failure.
"""

from __future__ import annotations

import argparse
import ast
import datetime as dt
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "update"
BACKUP = WORK / "backup"
REPORT = WORK / "report.md"
TASK = "NoteTypeSys dependency update"
WINGET = ["Rustlang.Rustup", "Git.Git", "JRSoftware.InnoSetup", "OpenJS.NodeJS.LTS", "LLVM.LLVM"]
SKIP_DIRS = {"target", "node_modules", ".git", "vendor", ".venv"}

Version = tuple[int, ...]
Step = tuple[str, str, str]  # crate, version now, version wanted
notes: list[str] = []


def say(text: str) -> None:
    print(text, flush=True)
    notes.append(text)


def run(*cmd: str, cwd: Path = ROOT, env: dict | None = None) -> tuple[int, str]:
    """Runs a program. Its exit code and everything it said."""
    exe = shutil.which(cmd[0]) or cmd[0]
    p = subprocess.run([exe, *cmd[1:]], cwd=cwd, env={**os.environ, **(env or {})}, text=True,
                       encoding="utf-8", errors="replace", stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.returncode, p.stdout


def number(version: str) -> Version:
    return tuple(int(n) for n in re.findall(r"\d+", re.split(r"[-+]", version)[0]))


def compatible(old: str, new: str) -> bool:
    """Whether Cargo would take `new` for `old`: the first number that is not zero stays."""
    a, b = number(old), number(new)
    if "-" in old or "-" in new or len(a) != 3 or len(b) != 3:
        return False
    keep = next((i for i, n in enumerate(a) if n), 2) + 1
    return a[:keep] == b[:keep] and b > a


# ---- Files, and the way back ----------------------------------------------------------------------


def found(name: str) -> list[Path]:
    return [p for p in ROOT.rglob(name) if not SKIP_DIRS & set(p.relative_to(ROOT).parts[:-1])]


def touched() -> list[Path]:
    """Every file this script may change."""
    files = [ROOT / "Cargo.lock", ROOT / "THIRD_PARTY_NOTICES.md"]
    for p in found("package.json"):
        files += [p, p.with_name("package-lock.json")]
    return [p for p in files + found("requirements*.txt") if p.is_file()]


def back_up() -> None:
    BACKUP.mkdir(parents=True)
    for p in touched():
        to = BACKUP / p.relative_to(ROOT)
        to.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(p, to)


def restore(only: list[Path] | None = None) -> None:
    for p in BACKUP.rglob("*"):
        to = ROOT / p.relative_to(BACKUP)
        if p.is_file() and (only is None or to in only):
            shutil.copy2(p, to)


# ---- Checks -----------------------------------------------------------------------------------------


def failures(args) -> set[str]:
    """What does not work at the moment: names of tests, or the step that broke."""
    code, out = run("cargo", "check", "--workspace", "--all-targets", "--locked")
    if code:
        (WORK / "failed.log").write_text(out, encoding="utf-8")
        return {"it does not compile"}
    test = args.test_command or "cargo test --workspace --locked --no-fail-fast"
    code, out = run(*test.split())
    bad = set(re.findall(r"^test (\S+)(?: - .*)? \.\.\. FAILED$", out, re.M))
    bad |= {f"{exe} ended early" for exe in re.findall(r"process didn't exit successfully: `(\S+)", out)
            if "test result: FAILED" not in out}
    if code and not bad:
        bad = {"the tests ended early"}
    if bad:
        (WORK / "failed.log").write_text(out, encoding="utf-8")
    if shutil.which("cargo-deny"):
        code, out = run("cargo", "deny", "check", "advisories", "licenses", "sources")
        if code:
            bad.add("cargo deny: a known hole, a licence or a source")
    return bad


# ---- cargo ------------------------------------------------------------------------------------------


def locked(text: str | None = None) -> list[dict]:
    text = text if text is not None else (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    return tomllib.loads(text)["package"]


def held() -> dict[str, str]:
    """Crates that stay: our changed copies, and whatever is released together with them."""
    patches = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8")).get("patch", {})
    own: dict[str, str] = {}
    for name, where in patches.get("crates-io", {}).items():
        manifest = (ROOT / where["path"] / "Cargo.toml").read_text(encoding="utf-8")
        own[name] = tomllib.loads(manifest)["package"]["version"]
    packages = locked()
    keep = dict(own)
    grew = True
    while grew:
        grew = False
        for p in packages:
            deps = {d.split()[0] for d in p.get("dependencies", [])}
            for other in packages:
                linked = other["name"] in deps
                same = p["version"] == other["version"] and number(p["version"]) != (1, 0, 0)
                if not linked or not same:
                    continue
                for a, b in ((p, other), (other, p)):
                    if a["name"] in keep and keep[a["name"]] == a["version"] and b["name"] not in keep:
                        keep[b["name"]] = b["version"]
                        grew = True
    return keep


def releases(name: str) -> list[dict]:
    path = {1: f"1/{name}", 2: f"2/{name}", 3: f"3/{name[0]}/{name}"}.get(
        len(name), f"{name[:2]}/{name[2:4]}/{name}").lower()
    request = urllib.request.Request(f"https://index.crates.io/{path}",
                                     headers={"User-Agent": "dependency-updater"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return [json.loads(line) for line in answer.read().decode().splitlines() if line]


def old_enough(release: dict, days: int) -> bool:
    when = release.get("pubtime")
    if not when:
        return False
    age = dt.datetime.now(dt.timezone.utc) - dt.datetime.fromisoformat(when)
    return age >= dt.timedelta(days=days)


def plan(days: int, keep: dict[str, str]) -> tuple[list[Step], dict[str, list[dict]]]:
    rust = number(tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["rust-version"])
    ours = [p for p in locked() if p.get("source", "").startswith("registry+")]
    names = sorted({p["name"] for p in ours})
    with ThreadPoolExecutor(12) as pool:
        index = dict(zip(names, pool.map(releases, names)))
    steps, ahead = [], []
    direct = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["dependencies"]
    for p in ours:
        name, now = p["name"], p["version"]
        good = [r for r in index[name] if not r.get("yanked") and "-" not in r["vers"]
                and number(r.get("rust_version") or "1")[:2] <= rust[:2] and old_enough(r, days)]
        fits = [r["vers"] for r in good if compatible(now, r["vers"])]
        if name in keep:
            continue
        if fits:
            steps.append((name, now, max(fits, key=number)))
        newest = max((r["vers"] for r in good), key=number, default=now)
        if name in direct and number(newest) > number(now) and not compatible(now, newest):
            ahead.append(f"{name} {now} -> {newest}")
    if ahead:
        say("Newer main versions, for you to decide (not taken): " + ", ".join(ahead))
    return steps, index


def lock_is_sound(before: str, days: int, keep: dict[str, str], index: dict[str, list[dict]]) -> bool:
    """Nothing too young came in along the way, and our own copies are still the ones in use."""
    had = {(p["name"], p["version"]) for p in locked(before)}
    now = locked()
    for p in now:
        name, version = p["name"], p["version"]
        if name in keep and not any(q["name"] == name and q["version"] == keep[name] for q in now):
            return False
        if (name, version) in had:
            continue
        if name in keep:
            return False
        if p.get("source", "").startswith("registry+"):
            if name not in index:
                index[name] = releases(name)
            release = next((r for r in index[name] if r["vers"] == version), {})
            if not old_enough(release, days):
                return False
    patched = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8")).get("patch", {})
    return all(any(p["name"] == n and "source" not in p for p in now) for n in patched.get("crates-io", {}))


def apply(steps: list[Step], days: int, keep: dict[str, str], index: dict) -> list[Step]:
    """Writes the steps into Cargo.lock. The ones that went in."""
    lock = ROOT / "Cargo.lock"
    env = {"CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS": "fallback"}

    def attempt(*args: str) -> bool:
        before = lock.read_text(encoding="utf-8")
        code, _ = run("cargo", "update", *args, env=env)
        if code == 0 and lock_is_sound(before, days, keep, index):
            return True
        lock.write_text(before, encoding="utf-8", newline="\n")
        return False

    # All at once is quick. What went too far is set back to the version wanted, and one at a time only
    # happens when that does not work out.
    before = lock.read_text(encoding="utf-8")
    run("cargo", "update", *[x for n, v, _ in steps for x in ("-p", f"{n}@{v}")], env=env)
    had = {(p["name"], p["version"]) for p in locked(before)}
    for name, _, to in steps:
        for p in locked():
            if p["name"] == name and (name, p["version"]) not in had and p["version"] != to \
                    and compatible(to, p["version"]):
                run("cargo", "update", "-p", f"{name}@{p['version']}", "--precise", to, env=env)
    if not lock_is_sound(before, days, keep, index):
        lock.write_text(before, encoding="utf-8", newline="\n")

    todo = []
    for name, now, to in steps:
        here = {p["version"] for p in locked() if p["name"] == name}
        if now in here and not attempt("-p", f"{name}@{now}", "--precise", to):
            todo.append((name, now, to))
    # Some only move together, like serde and serde_derive.
    here = {(p["name"], p["version"]) for p in locked()}
    pairs = [x for n, v, _ in todo if (n, v) in here for x in ("-p", f"{n}@{v}")]
    if pairs and not attempt(*pairs):
        families: dict[str, list[str]] = {}
        for n, v, _ in todo:
            if (n, v) in here:
                families.setdefault(re.split(r"[-_]", n)[0], []).extend(["-p", f"{n}@{v}"])
        for family in families.values():
            attempt(*family)
    after = {(p["name"], p["version"]) for p in locked()}
    return [(n, v, t) for n, v, t in steps if (n, v) not in after]


def cargo(args, known: set[str]) -> None:
    keep = held()
    say("Held, because of our own changes: " + ", ".join(f"{n} {v}" for n, v in sorted(keep.items())))
    steps, index = plan(args.min_age, keep)
    if args.dry_run:
        say(f"cargo: {len(steps)} compatible updates\n" + "\n".join(f"  {n} {a} -> {b}" for n, a, b in steps))
        return
    lock = ROOT / "Cargo.lock"
    good = lock.read_text(encoding="utf-8")
    queue, rounds = [steps] if steps else [], 0
    while queue and rounds < args.rounds:
        part = queue.pop(0)
        lock.write_text(good, encoding="utf-8", newline="\n")
        done = apply(part, args.min_age, keep, index)
        if lock.read_text(encoding="utf-8") == good:
            continue
        rounds += 1
        say(f"cargo: testing {len(done)} updates")
        new = failures(args) - known
        if not new:
            before = {(p["name"], p["version"]) for p in locked(good)}
            good = lock.read_text(encoding="utf-8")
            came = sorted({(p["name"], p["version"]) for p in locked()} - before)
            say("cargo: kept\n" + "\n".join(f"  {n} {v}" for n, v in came))
        elif len(part) > 1:
            say("cargo: undone, trying halves. No longer working: " + ", ".join(sorted(new)[:5]))
            queue = [part[: len(part) // 2], part[len(part) // 2:]] + queue
        else:
            say(f"cargo: left out {part[0][0]} {part[0][2]}: " + ", ".join(sorted(new)[:5]))
    lock.write_text(good, encoding="utf-8", newline="\n")
    if queue:
        say(f"cargo: {sum(map(len, queue))} updates left for the next run")


# ---- pip, npm, winget -------------------------------------------------------------------------------


def pip(args) -> None:
    """Moves the pins in requirements files, tried out in an environment of their own."""
    for file in found("requirements*.txt"):
        name = file.relative_to(ROOT).as_posix()
        text = file.read_text(encoding="utf-8")
        pin = re.compile(r"^([A-Za-z0-9_.\-]+)==(\d[\w.]*)", re.M)
        open_text = pin.sub(lambda m: f"{m[1]}>={m[2]},<{number(m[2])[0] + 1}", text)
        if args.dry_run or open_text == text:
            say(f"pip: {name}: {len(pin.findall(text))} pinned packages")
            continue
        place = WORK / "python"
        run(sys.executable, "-m", "venv", "--clear", str(place))
        python = str(next(p for p in (place / "Scripts/python.exe", place / "bin/python") if p.exists()))
        wanted = WORK / "requirements.txt"
        wanted.write_text(open_text, encoding="utf-8")
        run(python, "-m", "pip", "install", "--quiet", "--upgrade", "pip")
        day = (dt.datetime.now(dt.timezone.utc) - dt.timedelta(days=args.min_age)).strftime("%Y-%m-%dT%H:%M:%SZ")
        code, out = run(python, "-m", "pip", "install", "--only-binary", ":all:",
                        "--uploaded-prior-to", day, "-r", str(wanted))
        if code == 0:
            code, out = run(python, "-m", "pip", "check")
        for script in found("*.py") if code == 0 else []:
            if script.parent == file.parent:
                tree = ast.walk(ast.parse(script.read_text(encoding="utf-8")))
                wants = {a.name for n in tree if isinstance(n, ast.Import) for a in n.names}
                tree = ast.walk(ast.parse(script.read_text(encoding="utf-8")))
                wants |= {n.module for n in tree if isinstance(n, ast.ImportFrom) and n.module and not n.level}
                code, out = run(python, "-c", "import " + ", ".join(sorted(wants))) if wants else (0, "")
                if code:
                    break
        if code:
            say(f"pip: {name} stays as it was: {out.strip().splitlines()[-1] if out.strip() else 'failed'}")
            continue
        frozen = json.loads(run(python, "-m", "pip", "list", "--format", "json",
                                "--disable-pip-version-check")[1])
        have = {re.sub(r"[-_.]+", "-", p["name"]).lower(): p["version"] for p in frozen}
        new = pin.sub(lambda m: f"{m[1]}=={have[re.sub(r'[-_.]+', '-', m[1]).lower()]}", text)
        if new != text:
            file.write_text(new, encoding="utf-8", newline="\n")
        say(f"pip: {name}: " + ("updated" if new != text else "already current"))


def npm(args) -> None:
    for file in found("package.json"):
        name, place = file.relative_to(ROOT).as_posix(), file.parent
        if not shutil.which("npm"):
            say(f"npm: not installed, {name} stays")
            continue
        if args.dry_run:
            say(f"npm: {name}\n{run('npm', 'outdated', cwd=place)[1].strip()}")
            continue
        day = (dt.date.today() - dt.timedelta(days=args.min_age)).isoformat()
        for cmd in (["update", "--ignore-scripts", "--no-fund", f"--before={day}"], ["run", "build", "--if-present"],
                    ["test", "--if-present"]):
            code, out = run("npm", *cmd, cwd=place)
            if code:
                restore([file, file.with_name("package-lock.json")])
                run("npm", "ci", "--ignore-scripts", cwd=place)
                say(f"npm: {name} stays as it was: npm {cmd[0]} failed")
                break
        else:
            say(f"npm: {name}: updated and tested")


def winget(args, known: set[str]) -> None:
    """Build tools, within their main version. Only the ones that are already here."""
    if not shutil.which("winget"):
        return
    quiet = ["--exact", "--silent", "--disable-interactivity", "--accept-source-agreements"]
    changed = []
    for tool in WINGET:
        _, out = run("winget", "list", "--id", tool, "--exact", "--disable-interactivity",
                     "--accept-source-agreements")
        row = re.search(re.escape(tool) + r"\s+(\d[\w.]*)\s+(\d[\w.]*)\s+winget", out)
        if not row or number(row[1])[0] != number(row[2])[0] or number(row[2]) <= number(row[1]):
            continue
        say(f"winget: {tool} {row[1]} -> {row[2]}")
        if not args.dry_run:
            code, _ = run("winget", "upgrade", "--id", tool, "--version", row[2], *quiet,
                          "--accept-package-agreements")
            changed.append((tool, row[1])) if code == 0 else say(f"winget: {tool} could not be updated")
    if changed and (new := failures(args) - known):
        say("winget: putting the old tools back. No longer working: " + ", ".join(sorted(new)[:5]))
        for tool, old in changed:
            code, _ = run("winget", "install", "--id", tool, "--version", old, "--force", *quiet,
                          "--accept-package-agreements")
            if code:
                say(f"winget: {tool} {old} could not be put back. Please install it by hand.")


# ---- By itself --------------------------------------------------------------------------------------


def schedule(when: str) -> int:
    if os.name != "nt":
        print("Only on Windows.")
        return 1
    if when == "off":
        code, out = run("schtasks", "/Delete", "/F", "/TN", TASK)
    else:
        call = f'"{sys.executable}" "{Path(__file__).resolve()}" --unattended'
        day = ["/D", "SUN"] if when == "weekly" else ["/D", "1"]
        code, out = run("schtasks", "/Create", "/F", "/TN", TASK, "/SC", when.upper(), *day,
                        "/ST", "03:17", "/TR", call)
    print(out.strip())
    return code


def main() -> int:
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("--dry-run", action="store_true")
    ask.add_argument("--min-age", type=int, default=7, metavar="DAYS")
    ask.add_argument("--rounds", type=int, default=6, help="how often cargo updates may be tested in one run")
    ask.add_argument("--skip", nargs="*", default=[], choices=["cargo", "pip", "npm", "winget"])
    ask.add_argument("--test-command", help="instead of cargo test")
    ask.add_argument("--schedule", choices=["weekly", "monthly", "off"])
    ask.add_argument("--unattended", action="store_true", help="stop if you are in the middle of changing the files")
    ask.add_argument("--restore", action="store_true")
    args = ask.parse_args()
    if args.schedule:
        return schedule(args.schedule)
    if args.restore:
        if not BACKUP.is_dir():
            print("Nothing to restore.")
            return 1
        restore()
        shutil.rmtree(BACKUP)
        print("Everything is back as it was before the last run.")
        return 0
    if BACKUP.is_dir():
        print("The last run was interrupted. Go back first: python scripts/update_deps.py --restore")
        return 1
    if args.unattended and shutil.which("git"):
        code, out = run("git", "status", "--porcelain", "--", *[str(p) for p in touched()], str(ROOT / "Cargo.toml"))
        if code or out.strip():
            print("The files are being changed at the moment. Nothing was updated.")
            return 1
    WORK.mkdir(parents=True, exist_ok=True)
    say(f"# Dependency update, {dt.date.today().isoformat()}\n")
    known: set[str] = set()
    if not args.dry_run:
        say("Testing how it works now")
        known = failures(args)
        blind = known & {"it does not compile", "the tests ended early"}
        if blind:
            say(f"Without tests nothing can be updated: {blind.pop()}. See {WORK / 'failed.log'}")
            return 1
        if known:
            say(f"{len(known)} tests already fail and do not count: " + ", ".join(sorted(known)[:5]))
        back_up()
    try:
        for name, work in (("winget", lambda: winget(args, known)), ("pip", lambda: pip(args)),
                           ("npm", lambda: npm(args)), ("cargo", lambda: cargo(args, known))):
            if name not in args.skip:
                work()
        if not args.dry_run:
            code, out = run(sys.executable, str(ROOT / "tools" / "sync_third_party.py"))
            if code:
                raise RuntimeError(out.strip())
            say("Done. Look at the changes and commit them.")
    except BaseException as problem:
        if BACKUP.is_dir():
            restore()
        say(f"Everything is back as it was: {problem or type(problem).__name__}")
        return 1
    finally:
        shutil.rmtree(BACKUP, ignore_errors=True)
        REPORT.write_text("\n".join(notes) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
