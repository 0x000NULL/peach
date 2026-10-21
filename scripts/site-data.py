"""Peach's files for the Fruit Basket site (projects.ethanaldrich.net/site/fruit-basket/peach/).

usage: python scripts/site-data.py [--out target/site/peach] [--no-build] [--compat-only]
       python scripts/site-data.py --self-test

Writes, like Starfruit's:
- peach-win-x64-nightly.zip    the player built from HEAD by scripts/pgo-build.sh (`--profile
                               dist` with the profile trained on our own programs, as release.yml),
                               packaged as release.yml packages Windows (peach-<commit>-windows-x64/)
- peach-win-x64-nightly.zip.sha256   `sha256sum --text` format
- NIGHTLY                      build (commit), date (UTC), platform, asset
- compat.txt                   title<TAB>serial<TAB>status<TAB>notes for the launcher

It never touches the site repo or deploys: copy the files into site/fruit-basket/peach/ (or hand
the zip to the site's publish-build.sh), then build, sign and deploy there.

compat.txt. Each [[title]] of tests/compat.toml has its status and note in STATUS below; a new
entry without one is an error, so every row is a decision. Entries for the same game and release
are one row, at the best status any of them reached, with the notes of every entry at that
status joined in file order. The title is the launcher's display_title of the disc's cue name;
the serial is IP.BIN's product number, pinned in compat.toml (`code`), so no disc is needed. The
status words are the launcher's: playable, in-game, menus, boots, nothing. Nothing here is
playable: no game has been finished on Peach.
"""
import argparse, datetime, hashlib, os, re, shutil, subprocess, sys, tomllib, zipfile

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RANK = {"nothing": 0, "boots": 1, "menus": 2, "in-game": 3, "playable": 4}
PACKAGE_FILES = ["README.md", "LICENSE", "QUICKSTART.md", "CHANGELOG.md"]

# compat.toml entry -> (status, note), from docs/COMPAT.md: the furthest point reached.
STATUS = {
    "guardian-heroes": ("menus", "the anime intro, the title, the main menu, Options saved and read back, Story Mode to Player Select; CD music is silent"),
    "pdz2": ("boots", "its can't-save dialog; past it the screen stays black"),
    "vf2": ("nothing", "runs, but never turns the picture on"),
    "xvsf": ("boots", "its save-memory warning"),
    "daytona": ("menus", "past its save-memory warning to the title and the Ranking screen"),
    "pds1": ("boots", "its save dialog; past it the screen stays black"),
    "radiant-silvergun": ("menus", "the Treasure and ESP logos to the title screen"),
}


def display_title(file_name):
    """The launcher's display_title (fruitBasketLauncer/src/library.rs)."""
    stem = os.path.splitext(os.path.basename(file_name))[0]
    out, depth = [], 0
    for c in stem:
        if c in "([":
            depth += 1
        elif c in ")]":
            depth = max(depth - 1, 0)
        elif depth == 0:
            out.append(c)
    parts = []
    for p in "".join(out).split(" - "):
        p = " ".join(p.split())
        head, sep, art = p.rpartition(", ")
        parts.append(f"{art} {head}" if sep and art in ("The", "A", "An") else p)
    return ": ".join(parts)


def region(file_name):
    """The release: the file name's first parenthesis, "USA" or "Japan"."""
    m = re.search(r"\(([^)]*)\)", os.path.basename(file_name))
    return m[1] if m else ""


def norm(title):
    return "".join(c.lower() for c in title if c.isascii() and c.isalnum())


def load_titles():
    with open(os.path.join(root, "tests", "compat.toml"), "rb") as f:
        return tomllib.load(f)["title"]


def compat_rows(titles=None, status=STATUS):
    if titles is None:
        titles = load_titles()
    missing = [t["name"] for t in titles if t["name"] not in status]
    if missing:
        sys.exit(f"no STATUS entry for {', '.join(missing)}: add one in scripts/site-data.py")
    best, codes = {}, {}
    for t in titles:
        st, note = status[t["name"]]
        cue = t["dir"] + ".cue"
        title = display_title(cue)
        key = (norm(title), region(cue))
        codes.setdefault(key, t.get("code", ""))
        if key not in best or RANK[st] > RANK[best[key][1]]:
            best[key] = (title, st, [note])
        elif RANK[st] == RANK[best[key][1]] and note not in best[key][2]:
            best[key][2].append(note)
    rows = [(title, codes[k], st, "; ".join(notes)) for k, (title, st, notes) in best.items()]
    return sorted(rows, key=lambda r: (-RANK[r[2]], r[0].lower()))


def discs_rs_products():
    """peach-test/tests/discs.rs' TITLES: dir -> product, the exit discs' header gate."""
    src = open(os.path.join(root, "peach-test", "tests", "discs.rs"), encoding="utf-8").read()
    return dict(re.findall(r'Title \{ dir: "([^"]+)", product: "([^"]+)"', src))


def self_test():
    """The merge rules, that a title without a STATUS row is an error, and that compat.toml's
    products agree with the discs suite's."""
    titles = [
        {"name": "a", "dir": "Game, The (USA)", "code": "MK-1"},
        {"name": "b", "dir": "Game, The (USA)", "code": "MK-1"},
        {"name": "c", "dir": "Game, The (USA) (Disc 2)", "code": "MK-1"},
    ]
    status = {"a": ("menus", "menu"), "b": ("in-game", "level 1"), "c": ("in-game", "level 2")}
    got = compat_rows(titles, status)
    assert got == [("The Game", "MK-1", "in-game", "level 1; level 2")], got
    jp = compat_rows(titles + [{"name": "j", "dir": "Game, The (Japan)", "code": "T-1"}], status | {"j": ("menus", "title")})
    assert jp == got + [("The Game", "T-1", "menus", "title")], jp
    assert display_title("Panzer Dragoon Saga (USA) (Disc 1).cue") == "Panzer Dragoon Saga"
    assert display_title("X-Men vs. Street Fighter (Japan) (3M).cue") == "X-Men vs. Street Fighter"
    try:
        compat_rows(titles + [{"name": "d", "dir": "Game, The (USA)"}], status)
    except SystemExit as e:
        assert "no STATUS entry for d" in str(e)
    else:
        raise AssertionError("a title without STATUS must be an error")
    real = load_titles()
    compat_rows(real)  # every real compat.toml title has its row
    exits = discs_rs_products()
    assert len(exits) == 6, exits
    for t in real:
        if t["dir"] in exits:
            assert exits[t["dir"]] == t["code"], (t["dir"], exits[t["dir"]], t["code"])
    assert set(exits) <= {t["dir"] for t in real}, "every exit disc is listed"
    print("site-data self-test: ok")


def git(*args):
    return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True, text=True).stdout.strip()


def git_bash():
    """Git's own bash on Windows (a `bash` on PATH may be WSL's, which cannot run the Windows
    toolchain); elsewhere the PATH's."""
    if os.name == "nt":
        exe = subprocess.run(["git", "--exec-path"], capture_output=True, text=True, check=True).stdout.strip()
        for cand in (os.path.join(exe, "..", "..", "..", "bin", "bash.exe"), os.path.join(exe, "..", "..", "bin", "bash.exe")):
            if os.path.exists(cand):
                return os.path.normpath(cand)
        sys.exit("site-data: no Git Bash found (scripts/pgo-build.sh needs it)")
    return shutil.which("bash") or sys.exit("site-data: no bash")


def build_zip(out, commit, build):
    if build:
        subprocess.run([git_bash(), "scripts/pgo-build.sh"], cwd=root, check=True)
    exe = os.path.join(root, "target", "pgo-use", "dist", "peach.exe")
    if not os.path.exists(exe):
        sys.exit(f"no {exe}: run without --no-build")
    pkg = f"peach-{commit}-windows-x64"
    asset = os.path.join(out, "peach-win-x64-nightly.zip")
    with zipfile.ZipFile(asset, "w", zipfile.ZIP_DEFLATED) as z:
        for f in PACKAGE_FILES:
            z.write(os.path.join(root, f), f"{pkg}/{f}")
        z.write(exe, f"{pkg}/peach.exe")
    digest = hashlib.sha256(open(asset, "rb").read()).hexdigest()
    name = os.path.basename(asset)
    with open(asset + ".sha256", "w", newline="\n") as f:
        f.write(f"{digest}  {name}\n")
    date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d")
    with open(os.path.join(out, "NIGHTLY"), "w", newline="\n") as f:
        f.write(f"build\t{commit}\ndate\t{date}\nplatform\twindows-x64\nasset\t{name}\n")
    return name, digest


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=os.path.join(root, "target", "site", "peach"))
    ap.add_argument("--no-build", action="store_true", help="package the existing target/pgo-use/dist/peach.exe")
    ap.add_argument("--compat-only", action="store_true", help="write compat.txt only")
    ap.add_argument("--self-test", action="store_true", help="check the compat.txt rules, write nothing")
    a = ap.parse_args()
    if a.self_test:
        return self_test()
    os.makedirs(a.out, exist_ok=True)
    rows = compat_rows()
    with open(os.path.join(a.out, "compat.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("title\tserial\tstatus\tnotes\n")
        for title, code, status, note in rows:
            f.write(f"{title}\t{code}\t{status}\t{note}\n")
    counts = {s: sum(r[2] == s for r in rows) for s in RANK}
    print(f"compat.txt: {len(rows)} titles " + ", ".join(f"{s} {n}" for s, n in counts.items() if n))
    if a.compat_only:
        return
    if git("status", "--porcelain", "--untracked-files=no"):
        print("warning: the working tree has changes; the nightly is not exactly HEAD", file=sys.stderr)
    commit = git("rev-parse", "--short=7", "HEAD")
    name, digest = build_zip(a.out, commit, not a.no_build)
    print(f"{name}: build {commit}, sha256 {digest}")
    print(f"written to {a.out}")


if __name__ == "__main__":
    main()
