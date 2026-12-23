#!/usr/bin/env python3
"""Writes THIRD-PARTY-NOTICES.txt for a jkpulse binary of one target: every crate it is built
from (the normal and build dependencies `cargo tree` names for that target), its licence
expression and the licence and notice files its package carries (from `cargo metadata`); the
Rust standard library of the toolchain that runs; the fonts egui embeds
(`epaint_default_fonts`); on Linux the vendored libdbus (`libdbus-sys`). Identical texts are
written once and referred to by number.

Usage: python3 tools/notices.py [--target TRIPLE] [--out FILE]
       (defaults: this machine's target, ./THIRD-PARTY-NOTICES.txt)
Run in the repository; it needs cargo (which fetches the crates). Python 3 standard library only.
"""

import argparse
import hashlib
import json
import re
import subprocess
import sys
import textwrap
from pathlib import Path

# A licence or notice file at a package's top level: LICENSE, LICENSE-MIT, COPYING, NOTICE…
LICENCE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)([-._].*)?$", re.I)
SOURCE = {".rs", ".toml", ".c", ".h", ".py", ".sh", ".in"}
# Licence texts a package keeps outside its top level, for what it embeds in the binary.
EXTRA = {
    # The fonts egui draws with when no system font is found: Hack (MIT and the Bitstream Vera
    # licence), Ubuntu Light (Ubuntu Font Licence), the egui icons (a subset of
    # emoji-icon-font, MIT); Noto Emoji (OFL) with a feature.
    "epaint_default_fonts": ["fonts/*.txt"],
    # libdbus, built from its vendored source and linked in on Linux: AFL-2.1 or GPL-2.0+.
    "libdbus-sys": ["vendor/dbus/COPYING"],
}
# How a licence's standard text reads: for a package that carries no licence file, the text of
# its licence another package carries (the one most packages share).
MARKS = {
    "Apache-2.0": "Version 2.0, January 2004",
    "MIT": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "BSL-1.0": "Boost Software License - Version 1.0",
    "Zlib": "This software is provided 'as-is'",
}
NOTE = {
    "libdbus-sys": "Links in libdbus (https://gitlab.freedesktop.org/dbus/dbus), built from "
    "the source vendored in this crate; used under the Academic Free License 2.1 (COPYING).",
    "epaint_default_fonts": "Embeds fonts; each font's licence is among the texts below.",
}


def rustc() -> dict:
    """What `rustc -vV` says: the host, the release, the commit."""
    out = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return dict(re.findall(r"^([\w -]+): (\S+)", out, re.M))


def cargo(*args: str) -> str:
    out = subprocess.run(["cargo", *args, "--locked"], capture_output=True, check=True).stdout
    return out.decode("utf-8")


def crates(target: str) -> list:
    """The packages the binary for `target` is built from (not jkpulse itself, no dev ones):
    those `cargo tree` names. `cargo metadata` alone also counts optional packages no feature
    turns on."""
    tree = cargo("tree", "-e", "normal,build", "--prefix", "none", "--target", target)
    # The first line is jkpulse itself; then "name vX.Y.Z", with "(*)" and the like after it.
    named = set(re.findall(r"^(\S+) v(\S+)", tree.split("\n", 1)[1], re.M))
    meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))
    ps = [p for p in meta["packages"] if (p["name"], p["version"]) in named]
    differ = named ^ {(p["name"], p["version"]) for p in ps}
    if differ or len(ps) != len(named):
        sys.exit(f"{target}: the list differs from cargo tree's: {sorted(differ) or 'twice'}")
    return sorted(ps, key=lambda p: (p["name"], p["version"]))


def files(p: dict) -> list:
    """The licence and notice files of package `p`."""
    top = Path(p["manifest_path"]).parent
    found = [
        f for f in sorted(top.iterdir())
        if f.is_file() and LICENCE.match(f.name) and f.suffix.lower() not in SOURCE
    ]
    for d in ("LICENSES", "licenses"):
        if (top / d).is_dir():
            found += sorted(f for f in (top / d).iterdir() if f.is_file())
    if p.get("license_file"):
        f = (top / p["license_file"]).resolve()
        if f.is_file() and f not in [x.resolve() for x in found]:
            found.append(f)
    for pattern in EXTRA.get(p["name"], []):
        found += sorted(top.glob(pattern))
    def name(f: Path) -> str:
        try:
            return f.relative_to(top).as_posix()
        except ValueError:  # a licence file outside the package
            return f.name

    return [(name(f), f) for f in found]


def text(f: Path) -> str:
    """A file's text, its line ends and trailing blanks evened out (for the comparison)."""
    t = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
    return "\n".join(line.rstrip() for line in t.strip("\n").split("\n"))


def standard(texts: list) -> dict:
    """A licence id -> the number of the text that is that licence alone and that most packages
    carry."""
    best = {}
    for n, (t, who) in enumerate(texts, 1):
        ids = [i for i, mark in MARKS.items() if mark in t]
        if len(ids) == 1:
            i = ids[0]
            if i not in best or len(who) > len(texts[best[i] - 1][1]):
                best[i] = n
    return best


def fallback(expr: str, best: dict) -> list:
    """The standard texts for an expression: all of an AND, else the first of an OR (Apache-2.0
    first) whose text there is; empty if one is missing."""
    ids = [t for t in re.findall(r"[A-Za-z0-9.+-]+", expr) if t not in ("OR", "AND", "WITH")]
    if " AND " in expr:
        return [(i, best[i]) for i in ids] if all(i in best for i in ids) else []
    for i in sorted(ids, key=lambda i: (i != "Apache-2.0", i != "MIT")):
        if i in best:
            return [(i, best[i])]
    return []


def main() -> int:
    a = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    a.add_argument("--target", default=None)
    a.add_argument("--out", default="THIRD-PARTY-NOTICES.txt")
    args = a.parse_args()
    rust = rustc()
    target = args.target or rust["host"]
    ps = crates(target)
    texts, ids, rows, bare = [], {}, [], []
    for p in ps:
        refs = []
        for name, f in files(p):
            t = text(f)
            if not t:
                continue
            key = hashlib.sha256(t.encode("utf-8")).hexdigest()
            if key not in ids:
                ids[key] = len(texts) + 1
                texts.append((t, []))
            n = ids[key]
            texts[n - 1][1].append(f"{p['name']} {p['version']} ({name})")
            refs.append(f"[{n}] {name}")
        licence = p.get("license") or f"see {p.get('license_file')}"
        if not refs:
            bare.append((p, licence))
        rows.append((p, licence, refs))
    # A package without a licence file: the standard text of its licence.
    best, missing = standard(texts), []
    for p, licence in bare:
        std = fallback(licence, best)
        if not std:
            missing.append(f"{p['name']} {p['version']} ({licence})")
        for i, n in std:
            texts[n - 1][1].append(f"{p['name']} {p['version']} (the standard {i} text)")
            row = next(r for r in rows if r[0] is p)
            row[2].append(f"[{n}] the standard {i} text")
    std = fallback("MIT OR Apache-2.0", best)
    if not std:
        missing.append("the Rust standard library (MIT OR Apache-2.0)")
    for i, n in std:
        texts[n - 1][1].append(f"Rust standard library {rust['release']} (the standard {i} text)")
    if missing:
        print("no licence text for: " + ", ".join(missing), file=sys.stderr)
        return 1
    out = []
    w = out.append

    def wrap(head: str, t: str, indent: int = 11) -> None:
        f = textwrap.fill(t, 78, initial_indent=head, subsequent_indent=" " * indent,
                          break_long_words=False, break_on_hyphens=False)
        w(f)

    w("THIRD-PARTY NOTICES: JK Pulse, target " + target)
    w("")
    w("JK Pulse is MIT-licensed (LICENSE). This program is built from the open-source software")
    w("below. For each package: its version, its licence (an SPDX expression; where it offers a")
    w("choice, JK Pulse uses it under any one of them), where its source is, and its licence and")
    w("notice texts, written once each in the second part and referred to by number.")
    w("")
    count = {}
    for _, licence, _ in rows:
        count[licence] = count.get(licence, 0) + 1
    w(f"{len(rows)} packages, and the Rust standard library (last in part 1). The packages'"
      " licences:")
    for licence, n in sorted(count.items(), key=lambda x: (-x[1], x[0])):
        w(f"  {n:4}  {licence}")
    w("")
    w("=" * 78)
    w("PART 1: THE PACKAGES")
    w("=" * 78)
    for p, licence, refs in rows:
        w("")
        w(f"{p['name']} {p['version']}")
        w(f"  Licence: {licence}")
        src = p.get("repository") or p.get("homepage") or f"https://crates.io/crates/{p['name']}"
        w(f"  Source:  {src}")
        if p.get("authors"):
            w(f"  Authors: {', '.join(p['authors'])}")
        if p["name"] in NOTE:
            wrap("  Note:    ", NOTE[p["name"]])
        wrap("  Texts:   ", "; ".join(refs))
        if any("the standard" in r for r in refs):
            w("           (the package carries no licence file: the standard text of its licence,")
            w("           with the copyright of its authors above)")
    w("")
    w("Rust standard library " + rust["release"])
    w("  Licence: MIT OR Apache-2.0")
    w(f"  Source:  https://github.com/rust-lang/rust/tree/{rust['commit-hash']}/library")
    w("  Authors: The Rust Project Contributors")
    wrap("  Note:    ", "Rust's licence for the library as a whole. Some parts of it are under "
         "further ones (Unicode-3.0 among them): share/doc/rust/COPYRIGHT-library.html of this "
         "toolchain lists them.")
    wrap("  Texts:   ", "; ".join(f"[{n}] the standard {i} text" for i, n in std))
    w("")
    w("=" * 78)
    w("PART 2: THE TEXTS")
    w("=" * 78)
    for n, (t, who) in enumerate(texts, 1):
        w("")
        w("-" * 78)
        wrap(f"[{n}] from ", "; ".join(who), 4)
        w("-" * 78)
        w(t)
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out) + "\n")
    print(f"{args.out}: {len(rows)} packages, {len(texts)} texts, {len(bare)} with the "
          "standard text of their licence", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
