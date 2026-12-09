#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later

"""Executable contract tests for verify-release.py."""

import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = Path(
    os.environ.get("KXBPS_VERIFY_RELEASE_SCRIPT", HERE / "verify-release.py")
).resolve()

HELPERS = ["kxbps-mirror-apply", "kxbps-repo-apply", "kxbps-transaction-apply"]


class Fixture:
    def __init__(
        self,
        version="0.14.0",
        url_tag=None,
        tag=None,
        git=False,
        helpers=None,
    ):
        self.version = version
        self.url_tag = url_tag or f"v{version}"
        self.tag = tag
        self.git = git
        self.helpers = helpers or HELPERS
        self.dir = Path(tempfile.mkdtemp(prefix="kxbps-verify-"))
        self.write()

    def write(self):
        d = self.dir
        (d / "packaging/void").mkdir(parents=True)
        (d / "void-packages/srcpkgs/kxbps").mkdir(parents=True)
        (d / "man").mkdir()
        (d / "Cargo.toml").write_text(
            f'[workspace.package]\nversion = "{self.version}"\n', encoding="utf-8"
        )
        (d / "man/kxbps.1").write_text(
            f'.TH "kxbps {self.version}" "2026-12-03"\n', encoding="utf-8"
        )
        (d / "packaging/io.github.khame.kxbps.metainfo.xml").write_text(
            f'<component><releases><release version="{self.version}" '
            'date="2026-12-03"/></releases></component>\n',
            encoding="utf-8",
        )
        (d / "CHANGELOG.md").write_text(
            f"# Changelog\n\n## [{self.version}]\n", encoding="utf-8"
        )
        (d / "INSTALL.md").write_text("xbps\n", encoding="utf-8")
        (d / "packaging/io.github.khame.kxbps.policy").write_text(
            "\n".join(
                f'<action id="test.{helper}"><annotate '
                'key="org.freedesktop.policykit.exec.path">'
                f"/usr/libexec/{helper}</annotate></action>"
                for helper in HELPERS
            )
            + "\n",
            encoding="utf-8",
        )
        (d / "packaging/install.sh").write_text(
            "\n".join(
                f'install_file "$helper" 755 "$DESTDIR$LIBEXECDIR/{helper}"'
                for helper in HELPERS
            )
            + "\n",
            encoding="utf-8",
        )
        (d / "void-packages/srcpkgs/kxbps/template").write_text(
            self.template(), encoding="utf-8"
        )
        (d / "LICENSES").mkdir()
        shutil.copy2(
            HERE.parents[1] / "LICENSES/GPL-3.0-or-later.txt",
            d / "LICENSES/GPL-3.0-or-later.txt",
        )
        (d / "REUSE.toml").write_text(
            'version = 1\n\n[[annotations]]\npath = "**"\n'
            'precedence = "aggregate"\n'
            'SPDX-FileCopyrightText = "2026 Test"\n'
            'SPDX-License-Identifier = "GPL-3.0-or-later"\n',
            encoding="utf-8",
        )
        shutil.copy2(SCRIPT, d / "packaging/void/verify-release.py")
        if self.git:
            self.git_run("init", "-q")
            self.git_run(
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "user.name=Test",
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "fixture",
            )
            if self.tag:
                self.git_run("tag", self.tag)

    def template(self):
        lines = "\n".join(
            f"\tvinstall target/${{RUST_TARGET}}/release/{helper} 755 usr/libexec"
            for helper in self.helpers
        )
        return (
            "pkgname=kxbps\n"
            f"version={self.version}\n"
            "revision=2\n"
            'depends="xbps"\n'
            'checkdepends="git python3 reuse"\n'
            "distfiles=\"https://github.com/Khame/kxbps/archive/refs/tags/"
            f'{self.url_tag}.tar.gz"\n'
            f'checksum={"0" * 64}\n'
            "do_install() {\n"
            f"{lines}\n"
            "}\n"
        )

    def git_run(self, *args):
        subprocess.run(
            ["git", *args],
            cwd=self.dir,
            check=True,
            capture_output=True,
            text=True,
        )

    def run(self, *args, with_void_packages=True):
        command = [
            sys.executable,
            str(self.dir / "packaging/void/verify-release.py"),
            *args,
        ]
        if (
            with_void_packages
            and "--testing-template" not in args
            and ("--pre-tag" in args or "--post-tag" in args)
        ):
            command.extend(["--void-packages", str(self.dir / "void-packages")])
        return subprocess.run(
            command,
            cwd=self.dir,
            capture_output=True,
            text=True,
        )

    def cleanup(self):
        shutil.rmtree(self.dir, ignore_errors=True)


class VerifyReleaseTests(unittest.TestCase):
    def setUp(self):
        self.fixtures = []

    def tearDown(self):
        for fixture in self.fixtures:
            fixture.cleanup()

    def fixture(self, **kwargs):
        fixture = Fixture(**kwargs)
        self.fixtures.append(fixture)
        return fixture

    def assert_fail(self, result, text):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(text, result.stderr)

    def test_pre_tag_metadata_without_tag(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--pre-tag")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("mode: release (pre-tag)", result.stdout)
        self.assertIn("pre-tag check: tag existence not required", result.stdout)
        self.assertIn("source URL tag: v0.14.0", result.stdout)

    def test_release_requires_void_packages(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--pre-tag", with_void_packages=False)
        self.assert_fail(result, "--void-packages is required")

    def test_post_tag_missing_tag(self):
        fixture = self.fixture(git=True)
        result = fixture.run("--post-tag")
        self.assert_fail(result, "missing local tag v0.14.0")

    def test_post_tag_correct_existing_tag(self):
        fixture = self.fixture(git=True, tag="v0.14.0")
        result = fixture.run("--post-tag")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("local tag exists: v0.14.0", result.stdout)
        self.assertIn("not proof of remote publication", result.stdout)

    def test_post_tag_existing_tag_for_wrong_version(self):
        fixture = self.fixture(
            version="0.14.0", url_tag="v0.13.0", tag="v0.13.0", git=True
        )
        result = fixture.run("--post-tag")
        self.assert_fail(
            result,
            "source URL tag v0.13.0 does not match version 0.14.0",
        )

    def test_wrong_version_url_without_git(self):
        fixture = self.fixture(version="0.14.0", url_tag="v0.13.0", git=False)
        result = fixture.run("--pre-tag")
        self.assert_fail(
            result,
            "source URL tag v0.13.0 does not match version 0.14.0",
        )

    def test_testing_template_missing_transaction_helper(self):
        fixture = self.fixture(git=False)
        testing = fixture.dir / "testing-template"
        testing.write_text(
            f"version={fixture.version}\n"
            "revision=9\n"
            'distfiles="kxbps-testing-${version}.tar.gz"\n'
            f'checksum={"0" * 64}\n'
            "do_install() {\n"
            "\tvinstall target/${RUST_TARGET}/release/kxbps-mirror-apply 755 usr/libexec\n"
            "\tvinstall target/${RUST_TARGET}/release/kxbps-repo-apply 755 usr/libexec\n"
            "}\n",
            encoding="utf-8",
        )
        result = fixture.run("--testing-template", str(testing))
        self.assert_fail(result, "missing kxbps-transaction-apply")

    def test_archive_verification(self):
        fixture = self.fixture(git=True, tag="v0.14.0")
        archive = fixture.dir / "v0.14.0.tar.gz"
        archive.write_bytes(b"kxbps archive\n")
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        template = fixture.dir / "void-packages/srcpkgs/kxbps/template"
        template.write_text(
            template.read_text(encoding="utf-8").replace("0" * 64, digest),
            encoding="utf-8",
        )
        result = fixture.run("--post-tag", "--tarball", str(archive))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("tarball name: v0.14.0.tar.gz", result.stdout)
        self.assertIn(f"tarball checksum: {digest}", result.stdout)

    def test_tarball_requires_post_tag(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--pre-tag", "--tarball", "v0.14.0.tar.gz")
        self.assert_fail(result, "--tarball requires --post-tag")

    def test_modes_are_mutually_exclusive(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--pre-tag", "--post-tag")
        self.assert_fail(result, "not allowed with argument")

    def test_testing_template_cannot_combine_release_options(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--testing-template", "x", "--post-tag")
        self.assert_fail(result, "cannot be combined")

    def test_testing_archive_requires_testing_template(self):
        fixture = self.fixture(git=False)
        result = fixture.run("--testing-archive", "x")
        self.assert_fail(result, "requires --testing-template")


if __name__ == "__main__":
    unittest.main()
