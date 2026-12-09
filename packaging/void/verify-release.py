#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later

"""Check release metadata or a testing template.

Release mode checks the version and source checksum across the workspace
manifest, the manual page, the AppStream metadata, the changelog, and the
`xbps-src` template in a release `void-packages` checkout. It exits nonzero
on the first mismatch.

`--pre-tag` (default) checks metadata and source tag/version agreement without
requiring a tag. `--post-tag` also checks that the local tag exists; a local
tag is not proof of remote publication.

Testing mode checks a testing template without comparing its revision or
checksum to the release template.

usage: verify-release.py --void-packages DIR [--pre-tag | --post-tag]
                         [--tarball FILE]
       verify-release.py --testing-template FILE [--testing-archive FILE]

Without `--tarball` or `--testing-archive` the checksum check is skipped: the
file is not in the repository, only the template's copy of its digest is.
`--tarball` requires `--post-tag`.
"""

import argparse
import hashlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def fail(message: str) -> None:
    print(f"FAIL {message}", file=sys.stderr)
    raise SystemExit(1)


def check(label: str, actual: str, expected: str) -> None:
    if actual != expected:
        fail(f"{label}: {actual!r}, expected {expected!r}")
    print(f"ok   {label}: {actual}")


def workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version = "([^"]+)"$', text, re.MULTILINE)
    if not match:
        fail("Cargo.toml has no workspace version")
    return match.group(1)


def man_version() -> str:
    first = (ROOT / "man/kxbps.1").read_text(encoding="utf-8").splitlines()[0]
    match = re.search(r'"(kxbps [^"]+)"', first)
    if not match:
        fail("man/kxbps.1 has no version in its .TH line")
    return match.group(1).removeprefix("kxbps ")


def metainfo_has(version: str) -> str:
    text = (ROOT / "packaging/io.github.khame.kxbps.metainfo.xml").read_text(encoding="utf-8")
    match = re.search(r'<release version="([^"]+)"', text)
    return match.group(1) if match else ""


def changelog_has(version: str) -> str:
    text = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    return version if f"## [{version}]" in text else ""


def template_values(path: Path) -> dict[str, str]:
    values = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        match = re.match(r"^(version|revision|checksum)=(\S+)$", line)
        if match:
            values[match.group(1)] = match.group(2)
    missing = {"version", "revision", "checksum"} - values.keys()
    if missing:
        fail(f"{path} has no {', '.join(sorted(missing))}")
    if not re.fullmatch(r"[0-9a-f]{64}", values["checksum"]):
        fail(f"{path} checksum is not a sha256")
    return values


def template_depends(path: Path) -> list[str]:
    """depends from the template; INSTALL.md repeats it and can drift."""
    text = path.read_text(encoding="utf-8")
    match = re.search(r'^depends="([^"]+)"', text, re.MULTILINE | re.DOTALL)
    if not match:
        fail(f"{path} has no depends")
    return match.group(1).split()


def check_checkdepends(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    match = re.search(r'^checkdepends="([^"]+)"', text, re.MULTILINE)
    value = match.group(1) if match else ""
    missing = [tool for tool in ("git", "python3", "reuse") if tool not in value.split()]
    if missing:
        fail(f"checkdepends does not name: {', '.join(missing)}")
    print("ok   checkdepends: git python3 reuse")


def template_distfiles(path: Path) -> str:
    text = path.read_text(encoding="utf-8")
    match = re.search(r'^distfiles="([^"]+)"', text, re.MULTILINE)
    if not match:
        fail(f"{path} has no distfiles")
    return match.group(1)


def expanded_distfiles(path: Path, version: str) -> str:
    return template_distfiles(path).replace("${version}", version)


def source_tag(distfiles: str) -> str:
    match = re.search(r"/tags/(v[^/]+)\.tar\.gz$", distfiles)
    if not match:
        fail(f"release distfiles has no source tag: {distfiles}")
    return match.group(1)


def check_reuse() -> None:
    tool = shutil.which("reuse")
    if tool is None:
        fail("reuse is not installed: sudo xbps-install reuse")
    result = subprocess.run(
        [tool, "lint"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        print(result.stdout, file=sys.stderr, end="")
        print(result.stderr, file=sys.stderr, end="")
        fail("reuse lint: the tree is not REUSE compliant")
    print("ok   reuse lint: every file carries its licensing metadata")


def check_source_tag(distfiles: str, version: str) -> str:
    tag = source_tag(distfiles)
    expected = f"v{version}"
    if tag != expected:
        fail(f"source URL tag {tag} does not match version {version}")
    print(f"ok   source URL tag: {tag}")
    return tag


def check_tag_exists(tag: str) -> None:
    if not (ROOT / ".git").exists():
        fail(f"post-tag verification needs git metadata for {tag}")
    result = subprocess.run(
        ["git", "-C", str(ROOT), "tag", "--list", tag],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        fail(f"git tag check failed: {result.stderr.strip()}")
    if not result.stdout.strip():
        fail(f"missing local tag {tag}")
    print(f"ok   local tag exists: {tag}")
    print("note local tag is not proof of remote publication")


def undocumented(depends: list[str]) -> list[str]:
    text = (ROOT / "INSTALL.md").read_text(encoding="utf-8")
    return [name for name in depends if name not in text]


def policy_helpers() -> set[str]:
    text = (ROOT / "packaging/io.github.khame.kxbps.policy").read_text(encoding="utf-8")
    paths = re.findall(
        r'<annotate key="org.freedesktop.policykit.exec.path">([^<]+)</annotate>',
        text,
    )
    if not paths:
        fail("the policy names no exec.path")
    helpers = set()
    for path in paths:
        if not path.startswith("/usr/libexec/"):
            continue
        helper = path.removeprefix("/usr/libexec/")
        if not helper or "/" in helper:
            fail(f"policy path is not a helper file: {path}")
        helpers.add(helper)
    if not helpers:
        fail("the policy names no /usr/libexec helper")
    return helpers


def print_policy_paths(helpers: set[str]) -> None:
    for helper in sorted(helpers):
        print(f"ok   policy path: /usr/libexec/{helper}")


def installer_helpers() -> set[str]:
    text = (ROOT / "packaging/install.sh").read_text(encoding="utf-8")
    return set(re.findall(r'"\$DESTDIR\$LIBEXECDIR/([^"]+)"', text))


def template_helpers(path: Path) -> set[str]:
    text = path.read_text(encoding="utf-8")
    return {
        Path(source).name
        for source in re.findall(r"^\s*vinstall (\S+) 755 usr/libexec$", text, re.MULTILINE)
    }


def check_helpers(label: str, installed: set[str], expected: set[str]) -> None:
    if installed != expected:
        missing = expected - installed
        extra = installed - expected
        details = []
        if missing:
            details.append(f"missing {', '.join(sorted(missing))}")
        if extra:
            details.append(f"unexpected {', '.join(sorted(extra))}")
        fail(f"{label}: {'; '.join(details) or 'none'}")
    print(f"ok   {label}: {len(expected)} helpers")


def check_testing_template(path: Path, archive: Path | None) -> int:
    print("mode: testing template")
    values = template_values(path)
    version = workspace_version()
    check("testing template version", values["version"], version)
    if not re.fullmatch(r"[1-9][0-9]*", values["revision"]):
        fail(f"testing template revision is not a positive integer: {values['revision']!r}")
    print(f"ok   testing template revision: {values['revision']}")

    helpers = policy_helpers()
    if "kxbps-transaction-apply" not in helpers:
        fail("the policy does not name kxbps-transaction-apply")
    print_policy_paths(helpers)
    check_helpers("testing template helpers", template_helpers(path), helpers)

    distfiles = expanded_distfiles(path, values["version"])
    if archive is None:
        print("skip testing archive: no --testing-archive given")
    else:
        if not archive.is_file():
            fail(f"{archive} does not exist")
        check("testing archive name", archive.name, Path(distfiles).name)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        check("testing archive checksum", digest, values["checksum"])

    print("testing template checks passed")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Verify release metadata or a testing template."
    )
    parser.add_argument(
        "--void-packages",
        help="a release void-packages checkout (required for release checks)",
    )
    parser.add_argument("--tarball", help="the release source tarball to hash")
    parser.add_argument("--testing-template", help="the testing template to verify")
    parser.add_argument("--testing-archive", help="the testing source archive to hash")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--pre-tag",
        action="store_true",
        help="check metadata before tagging; no tag required",
    )
    mode.add_argument(
        "--post-tag",
        action="store_true",
        help="check the local tag after tagging",
    )
    parser.add_argument(
        "--require-transaction-helper",
        action="store_true",
        help="fail if the release template omits kxbps-transaction-apply",
    )
    args = parser.parse_args()

    if args.testing_archive and not args.testing_template:
        parser.error("--testing-archive requires --testing-template")
    if args.tarball and not args.post_tag:
        parser.error("--tarball requires --post-tag")
    if args.testing_template:
        if (
            args.void_packages
            or args.tarball
            or args.pre_tag
            or args.post_tag
            or args.require_transaction_helper
        ):
            parser.error("--testing-template cannot be combined with release options")
        return check_testing_template(
            Path(args.testing_template),
            Path(args.testing_archive) if args.testing_archive else None,
        )

    print(f"mode: release ({'post-tag' if args.post_tag else 'pre-tag'})")
    version = workspace_version()
    print(f"version {version}")

    check("Cargo.toml", version, version)
    check("man/kxbps.1", man_version(), version)
    check("metainfo", metainfo_has(version), version)
    check("CHANGELOG.md", changelog_has(version), version)
    check_reuse()

    if not args.void_packages:
        parser.error("--void-packages is required for release checks")
    template = Path(args.void_packages) / "srcpkgs/kxbps/template"
    if not template.is_file():
        fail(f"{template} does not exist")
    values = template_values(template)
    check("template version", values["version"], version)
    check_checkdepends(template)

    depends = template_depends(template)
    missing = undocumented(depends)
    if missing:
        fail(f"INSTALL.md does not name: {', '.join(missing)}")
    print(f"ok   INSTALL.md names every template dependency: {len(depends)} packages")

    helpers = policy_helpers()
    if "kxbps-transaction-apply" not in helpers:
        fail("the policy does not name kxbps-transaction-apply")
    print_policy_paths(helpers)
    check_helpers("install.sh helpers", installer_helpers(), helpers)

    distfiles = expanded_distfiles(template, values["version"])
    tag = check_source_tag(distfiles, values["version"])
    if args.post_tag:
        check_tag_exists(tag)
    else:
        print("pre-tag check: tag existence not required")
    release_expected = set(helpers)
    historical = values["version"] == "0.13.0" and tag == "v0.13.0"
    if historical:
        print(
            "prerequisite release template: v0.13.0 predates "
            "kxbps-transaction-apply; add its vinstall and a new "
            "distfile/checksum before the next tag"
        )
        release_expected.discard("kxbps-transaction-apply")
        if args.require_transaction_helper:
            fail("release template omits kxbps-transaction-apply; add it with the next tag")
    check_helpers("release template helpers", template_helpers(template), release_expected)

    if args.tarball:
        tarball = Path(args.tarball)
        if not tarball.is_file():
            fail(f"{tarball} does not exist")
        digest = hashlib.sha256(tarball.read_bytes()).hexdigest()
        check("tarball checksum", digest, values["checksum"])
        check("tarball name", tarball.name, Path(distfiles).name)
    else:
        print("skip tarball checksum: no --tarball given")

    print("all checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
