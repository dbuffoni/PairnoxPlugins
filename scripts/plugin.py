#!/usr/bin/env python3
"""Build, check, test, pack and catalogue the plugins of this repository.

One entry point for the CI and for people (standard library only):

    scripts/plugin.py versions [NAME ...] [--tag TAG]   versions agree (and the tag)
    scripts/plugin.py build    NAME ...                 wasm in target/, staged in dist/NAME, API check
    scripts/plugin.py test     NAME ...                 mandatory tests (levels 1 and 2)
    scripts/plugin.py pack     NAME ...                 dist/NAME/NAME-VER.zip, .sha256, release.json
    scripts/plugin.py catalog  NAME --url URL           writes catalog/NAME.json from release.json
    scripts/plugin.py list                              the plugin names

`pnxr` is taken from $PNXR, or `pnxr` on the PATH. CI builds it from the commit
in `.pnxr-version` (see .github/workflows/ci.yml).
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"
PNXR = os.environ.get("PNXR", "pnxr")


def die(message):
    print(f"error: {message}", file=sys.stderr)
    sys.exit(1)


def run(args, **kw):
    print("+", " ".join(str(a) for a in args), flush=True)
    return subprocess.run([str(a) for a in args], cwd=kw.pop("cwd", ROOT), check=kw.pop("check", True), **kw)


def names():
    return sorted(p.parent.name for p in (ROOT / "plugins").glob("*/plugin.json"))


def manifest(name):
    return json.loads((ROOT / "plugins" / name / "plugin.json").read_text())


def cargo_version(name):
    text = (ROOT / "plugins" / name / "Cargo.toml").read_text()
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    if not m:
        die(f"plugins/{name}/Cargo.toml has no version")
    return m.group(1)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def pick(selected):
    known = names()
    chosen = selected or known
    for n in chosen:
        if n not in known:
            die(f"no plugin named {n} (have: {', '.join(known)})")
    return chosen


# ---- versions -------------------------------------------------------------

def cmd_versions(args):
    bad = []
    for n in pick(args.names):
        m, c = manifest(n)["version"], cargo_version(n)
        if m != c:
            bad.append(f"{n}: plugin.json says {m}, Cargo.toml says {c}")
        if manifest(n)["name"] != n:
            bad.append(f"{n}: the folder and the \"name\" of plugin.json differ")
        if args.tag:
            tag = re.fullmatch(r"(.+)-v(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)", args.tag)
            if not tag:
                bad.append(f"tag {args.tag!r} is not NAME-vX.Y.Z (lowercase)")
            elif tag.group(1) == n and tag.group(2) != m:
                bad.append(f"{n}: the tag says {tag.group(2)}, the plugin is {m}")
    if args.tag and not any(args.tag.startswith(n + "-v") for n in names()):
        bad.append(f"tag {args.tag!r} names no plugin of this repository")
    if bad:
        die("\n".join(bad))
    print("versions agree")


# ---- build ----------------------------------------------------------------

def cmd_build(args):
    for n in pick(args.names):
        crate = n.replace("-", "_")
        run(["cargo", "build", "--release", "--locked", "--target", TARGET, "-p", n])
        built = ROOT / "target" / TARGET / "release" / f"{crate}.wasm"
        out = ROOT / "dist" / n
        shutil.rmtree(out, ignore_errors=True)
        out.mkdir(parents=True)
        shutil.copy(built, out / "plugin.wasm")
        shutil.copy(ROOT / "plugins" / n / "plugin.json", out / "plugin.json")
        for extra in ("README.md",):
            if (ROOT / "plugins" / n / extra).is_file():
                shutil.copy(ROOT / "plugins" / n / extra, out / extra)
        shutil.copy(ROOT / "LICENSE", out / "LICENSE")
        # `pnxr plugin build` on a folder without Cargo.toml: writes the sha256
        # of plugin.wasm into plugin.json and runs the API check.
        run([PNXR, "plugin", "build", out])


# ---- test -----------------------------------------------------------------

def rust_tests(name):
    out = subprocess.run(["cargo", "test", "--locked", "-p", name, "--", "--list"], cwd=ROOT,
                         capture_output=True, text=True, check=True).stdout
    return {line.rsplit("::", 1)[-1].removesuffix(": test") for line in out.splitlines() if line.endswith(": test")} | \
           {line.removesuffix(": test") for line in out.splitlines() if line.endswith(": test")}


def cmd_test(args):
    problems = []
    for n in pick(args.names):
        m = manifest(n)
        pdir = ROOT / "plugins" / n
        dist = ROOT / "dist" / n
        if not (dist / "plugin.wasm").is_file():
            die(f"dist/{n} is missing: run `scripts/plugin.py build {n}` first")
        run(["cargo", "test", "--locked", "-p", n])
        cases_file = pdir / "tests" / "cases.json"
        if not cases_file.is_file():
            problems.append(f"{n}: tests/cases.json is missing")
            continue
        cases = json.loads(cases_file.read_text())
        # Level 1: every command of the manifest has at least one case.
        for command in m.get("commands", []):
            if not any(c["command"] == command["id"] for c in cases.get("commands", [])):
                problems.append(f"{n}: the command {command['id']!r} has no case in tests/cases.json")
        # Level 2: every function the plugin provides has a named Rust test.
        have = rust_tests(n)
        for api in m.get("apis", []):
            api_name = api["name"] if isinstance(api, dict) else api
            entry = next((a for a in cases.get("apis", []) if a["name"] == api_name), None)
            if not entry:
                problems.append(f"{n}: the function {api_name!r} has no test in tests/cases.json")
            elif entry["test"] not in have:
                problems.append(f"{n}: the test {entry['test']!r} of {api_name!r} does not exist")
        fixture = None
        tmp = tempfile.mkdtemp(prefix=f"{n}-fixture-")
        if cases.get("fixture_example"):
            fixture = Path(tmp) / "fixture"
            run(["cargo", "run", "--locked", "-q", "-p", n, "--example", cases["fixture_example"], "--", fixture])
        for case in cases.get("commands", []):
            cmd = [PNXR, "test", dist, "--json", "--command", case["command"]]
            if fixture:
                cmd += ["--fixture", fixture]
            for s in case.get("select", []):
                cmd += ["--select", s]
            result = run(cmd, capture_output=True, text=True, check=False)
            try:
                report = json.loads(result.stdout)
            except json.JSONDecodeError:
                problems.append(f"{n}/{case['command']}: pnxr test gave no report: {result.stdout} {result.stderr}")
                continue
            label = f"{n}/{case['command']}"
            runs = report.get("runs", [])
            if not runs or not all(r["passed"] for r in runs):
                problems.append(f"{label}: the run failed: {[r.get('error') for r in runs]}")
                continue
            failed = [c for c in report.get("checks", []) if c["status"] != "passed"]
            if failed:
                problems.append(f"{label}: checks failed: {failed}")
            if report.get("notes"):
                problems.append(f"{label}: permissions beyond the test's: {report['notes']}")
            r = runs[0]
            text = "\n".join(r.get("output", []))
            for want in case.get("output_contains", []):
                if want not in text:
                    problems.append(f"{label}: the output has no {want!r}:\n{text}")
            for want in case.get("created", []):
                if want not in r.get("created", []):
                    problems.append(f"{label}: {want!r} was not created: {r.get('created')}")
            for want in case.get("removed", []):
                if want not in r.get("removed", []):
                    problems.append(f"{label}: {want!r} was not removed: {r.get('removed')}")
            if not problems:
                print(f"ok  {label}")
        shutil.rmtree(tmp, ignore_errors=True)
    if problems:
        die("\n".join(problems))
    print("all mandatory tests passed")


# ---- pack, catalog --------------------------------------------------------

def rustc_version():
    return subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=True).stdout.strip()


def pnxr_commit():
    lines = [l.strip() for l in (ROOT / ".pnxr-version").read_text().splitlines()]
    return [l for l in lines if l and not l.startswith("#")][-1]


def cmd_pack(args):
    for n in pick(args.names):
        m = manifest(n)
        dist = ROOT / "dist" / n
        if not (dist / "plugin.wasm").is_file():
            die(f"dist/{n} is missing: run `scripts/plugin.py build {n}` first")
        run([PNXR, "plugin", "pack", dist, "--out", dist])
        zipfile = dist / f"{n}-{m['version']}.zip"
        digest = sha256(zipfile)
        commit = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
        # `pnxr plugin pack` wrote a release.json with the operations the module
        # uses ("ops"), what it provides and requires: keep those, add the rest.
        written = dist / "release.json"
        from_pnxr = json.loads(written.read_text()) if written.is_file() else {}
        release = {
            "name": n,
            "version": m["version"],
            "api": m.get("api", 2),
            "min_pnxr": m.get("min_pnxr"),
            "file": zipfile.name,
            "sha256": digest,
            "commit": commit,
            "rust": rustc_version(),
            "pnxr_commit": pnxr_commit(),
            "ops": sorted(from_pnxr.get("ops", [])),
            "provides": from_pnxr.get("provides", []),
            "requires": from_pnxr.get("requires", []),
        }
        (dist / "release.json").write_text(json.dumps(release, indent=2) + "\n")
        print(f"{zipfile}\n{digest}")


def cmd_catalog(args):
    n = args.name
    rel = json.loads((ROOT / "dist" / n / "release.json").read_text())
    m = manifest(n)
    path = ROOT / "catalog" / f"{n}.json"
    cat = json.loads(path.read_text()) if path.is_file() else {"name": n, "releases": []}
    cat.update({
        "name": n,
        "description": m.get("description", ""),
        "repository": "https://github.com/dbuffoni/pairnox-plugins",
        "provides": rel.get("provides") or [a["name"] if isinstance(a, dict) else a for a in m.get("apis", [])],
        "requires": sorted(rel.get("requires") or m.get("permissions", {}).get("apis", [])),
    })
    cat["releases"] = [r for r in cat["releases"] if r["version"] != rel["version"]]
    cat["releases"].insert(0, {
        "version": rel["version"],
        "api": rel["api"],
        "min_pnxr": rel["min_pnxr"],
        "url": args.url,
        "sha256": rel["sha256"],
        # The operations the module uses, so the list can say "requires newer
        # Pairnox" before anything is downloaded.
        "ops": rel.get("ops", []),
        "published_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    })
    path.parent.mkdir(exist_ok=True)
    path.write_text(json.dumps(cat, indent=2) + "\n")
    print(f"wrote {path.relative_to(ROOT)}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    for name, fn in (("versions", cmd_versions), ("build", cmd_build), ("test", cmd_test), ("pack", cmd_pack)):
        s = sub.add_parser(name)
        s.add_argument("names", nargs="*")
        if name == "versions":
            s.add_argument("--tag")
        s.set_defaults(fn=fn)
    s = sub.add_parser("catalog")
    s.add_argument("name")
    s.add_argument("--url", required=True)
    s.set_defaults(fn=cmd_catalog)
    s = sub.add_parser("list")
    s.set_defaults(fn=lambda a: print("\n".join(names())))
    args = p.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
