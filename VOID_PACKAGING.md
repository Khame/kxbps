# Void Linux packaging: kxbps maintainer notes

This repository holds the application, the files the package installs, and the
release tooling. The Void template lives only in `Khame/void-packages`, under
`srcpkgs/kxbps/`, and it downloads the source tarball from a GitHub release.
The split is the same one Void uses: upstream source on one side, packaging on
the other.

Users should read [README.md](README.md) and [INSTALL.md](INSTALL.md) instead.

## Where the files live

| Path | What it is |
|---|---|
| `packaging/void/prepare-local.py` | creates the source tarball for a release and prints its SHA-256 |
| `packaging/void/verify-release.py` | checks release metadata across `Cargo.toml`, the man page, the metainfo, `CHANGELOG.md`, the external template, the tarball and the licensing metadata; also checks a testing template |
| `Khame/void-packages/srcpkgs/kxbps/` | the only Void recipe: `template`, `files/` patches and `patches/` |
| `packaging/install.sh` | installs a checkout into `/usr`: binaries, icons, entries, policy, man page, catalogs |
| `packaging/io.github.khame.kxbps.desktop` | launcher entry, `Icon=kxbps` |
| `packaging/io.github.khame.kxbps.metainfo.xml` | AppStream data; carries one `<release>` per version |
| `packaging/io.github.khame.kxbps.policy` | the six polkit actions |
| `packaging/icons/app/` | `kxbps.svg`, `kxbps-updates.svg` |
| `packaging/icons/tray/symbolic/` | the four tray icons |
| `packaging/icons/actions/` | the sixteen symbolic glyphs the window draws |
| `man/kxbps.1` | the manual page |
| `po/` | gettext catalogs: `kxbps.pot` and eight translations |
| `LICENSES/` | the full license text: GPL-3.0-or-later |
| `REUSE.toml` | licensing metadata for files without their own SPDX tags |
| `kxbps-core/`, `kxbps-qt/` | the crates; the QML is compiled into the binary |

`packaging/icons/actions/*.svg` are not installed: `kxbps-qt/resources.qrc`
embeds them and the window reads them from `qrc:`. Only the app and tray icons
are files on disk, because Plasma's icon theme looks them up by name.

`VOID_PACKAGING.md` and `packaging/void/prepare-local.py` carry `export-ignore`
in `.gitattributes`, so neither reaches the source tarball. The template and
the patch files are not in this repository at all; they live in
`Khame/void-packages`.

## The source tarball

The template downloads the tag archive from the repository:

```
distfiles="${homepage}/archive/refs/tags/v${version}.tar.gz"
```

GitHub builds that file from the tagged commit. It holds exactly the tracked
files of the release and nothing from a working tree. The digest comes from the
URL, never from a local copy:

```sh
curl -fsSL https://github.com/Khame/kxbps/archive/refs/tags/v0.14.0.tar.gz |
    sha256sum
```

Two consequences. The checksum cannot be written before the tag exists on
GitHub. It is the one line that changes in the commit after the push. GitHub's
own tar metadata also differs from a locally built archive. A digest from
`prepare-local.py` therefore never matches. That script is for local builds and
for checking what the archive contains.

`prepare-local.py` writes `kxbps-<version>.tar.gz` from the current commit, and
refuses a dirty working tree. The file has one top-level directory,
`kxbps-<version>`, holding the two crates, `Cargo.toml`, `Cargo.lock`,
`.cargo/config.toml`, `.gitattributes`, `man/`, `po/`, `packaging/` (the
release scripts), `scripts/`, the docs and the license. A local build seeds it
into `hostdir/sources/kxbps-<version>/` when the tag is not there yet:

```sh
./packaging/void/prepare-local.py
```

Nothing from the working tree can leak in, because the archive holds the
tracked files of a commit and nothing else. Check it anyway before a release:
every entry has to be a file `git ls-files` names.

```sh
tar tzf kxbps-<version>.tar.gz | grep -v '/$' | sed 's|^kxbps-<version>/||' |
    sort | comm -23 - <(git ls-files | sort)
```

An empty answer is what a clean release looks like.

The i686 QVariant patch lives in `Khame/void-packages/srcpkgs/kxbps/files/`;
`pre_patch` applies it only when `XBPS_TARGET_MACHINE` is `i686`.

## About the template

The template in `Khame/void-packages` uses `build_style=cargo`, with
`do_install` instead of the default one: the default runs `cargo install` for
every binary in the workspace, and the two helpers have to land in
`/usr/libexec`, the path the polkit policy names. `vbin`, `vinstall` and `vman`
place the rest; `msgfmt` writes one `.mo` per catalog.

`hostmakedepends="gettext lld qt6-base qt6-declarative-host-tools"`: `msgfmt`
for the catalogs, `lld` because GNU ld drops the initializers the generated C++
needs, `qt6-base` for `qmake6`, and `qt6-declarative-host-tools` because `moc`
and `qmlcachegen` run on the build host. `QMAKE` is not exported in the
template: the tree carries `.cargo/config.toml` with
`QMAKE=/usr/lib/qt6/bin/qmake6`, it travels inside the tarball, and the build
reads it from there.

`depends` carries what the automatic scan cannot see: `xbps` for the tools,
`polkit` for `pkexec`, `kf6-kirigami` and `kf6-kstatusnotifieritem` for the QML
modules and the tray, `kf6-qqc2-desktop-style` for the style Kirigami asks for,
`kf6-sonnet` for the spell-check module the text fields load, and `qt6-svg`. The
last one is easy to miss: the icons are SVG, the shlib scan sees no dependency,
and `QT_DEBUG_PLUGINS=1` shows the window loading `libqsvgicon.so`.
Without the package every icon the window draws comes out blank. The two KF6
QML modules fail the same quiet way: the window starts and a binding logs a
missing import instead of reporting the missing package. `qt6-plugin-tls-openssl`
is the same kind of miss: Qt loads the TLS backend at runtime, and without it
the mirror probe fails with `qt.network.ssl: No functional TLS backend was
found`.

`checkdepends="git python3 reuse kf6-qqc2-desktop-style qt6-svg"`: `cargo test`
runs `packaging/void/test_verify_release.py` through
`release_verification_contract`, and that suite creates throwaway git
repositories and runs `reuse lint` over them. The smoke test starts the app's
QML, which needs the desktop style and the SVG icon plugin. The 0.14.0 template
also listed `tar zstd`; the 0.14.1 tests build the repodata fixture in Rust, so
those two are gone. `xbps-src` installs check
dependencies whenever the check stage runs: `./xbps-src check`, `-Q`/`-K`, or
`XBPS_CHECK_PKGS` set. A plain `./xbps-src pkg` does not run the tests.

There is no `vlicense`: the Manual requires the license file in the package for
AGPL, MIT, BSD, ISC, X11 and custom licenses, and this one is
`GPL-3.0-or-later`.

No runit service: the window is a session program, not a daemon. The one
patch is the i686 QVariant fix; `pre_patch` applies it only on i686.

## Building locally

`xbps-src` lives in a void-packages checkout, not in a package. One checkout
serves every Khame package. `binary-bootstrap` fills its `masterdir/` with the
minimal root the build runs in, and is needed once per checkout:

```sh
git clone --depth=1 https://github.com/void-linux/void-packages.git
cd void-packages
./xbps-src binary-bootstrap
```

`xlint` is not in the tree either: `sudo xbps-install xtools` provides it.

The package directory is a copy, not a link. In the commands below,
`<khame-void-packages>` is your clone of `Khame/void-packages` and
`<void-packages>` is your build checkout:

```sh
mkdir -p srcpkgs/kxbps
cp -r <khame-void-packages>/srcpkgs/kxbps/. srcpkgs/kxbps/
```

The build downloads the tag archive. A pushed tag is all it needs. When the
tag is not on GitHub yet, seed the source cache with a local tarball. `xbps-src`
names a cached distfile after the basename of its URL. The file has to be
`v<version>.tar.gz`. A copy called `kxbps-<version>.tar.gz` sits in the cache
unused, and the build goes to the network instead:

```sh
cd <kxbps-checkout>
./packaging/void/prepare-local.py
mkdir -p <void-packages>/hostdir/sources/kxbps-<version>
cp kxbps-<version>.tar.gz \
    <void-packages>/hostdir/sources/kxbps-<version>/v<version>.tar.gz

cd <void-packages>
./xbps-src pkg kxbps
xlint srcpkgs/kxbps/template
```

Run `xbps-src` as a regular user; it needs no root, and it creates `masterdir/`
and `hostdir/` inside the checkout. The package ends up in `hostdir/binpkgs/`.

The musl variant comes from the same template, with its own masterdir:

```sh
./xbps-src -A x86_64-musl binary-bootstrap
./xbps-src -A x86_64-musl pkg kxbps
./xbps-src -Q -A x86_64-musl pkg kxbps    # test suite inside the chroot
```

It writes `hostdir/binpkgs/kxbps-<version>_<revision>.x86_64-musl.xbps`. Plain
`./xbps-src pkg kxbps` is the glibc build; `-Q` runs the tests the same way for
either architecture.

### aarch64 (cross build)

`build_helper="qmake6"` and the `pre_build` hook serve cross builds only; a
native x86_64 build uses neither. `cxx-qt-build` locates Qt by running `qmake`,
and `.cargo/config.toml` pins `QMAKE` to `/usr/lib/qt6/bin/qmake6`, which reports
the host's paths. The helper writes a wrapper whose `qtconf` points at the target
sysroot, and `pre_build` exports that wrapper. `qt6-declarative-host-tools` is
in `hostmakedepends` because `moc` and `qmlcachegen` run on the build host; the
target copies in `qt6-declarative-tools` cannot execute there.

`kxbps-qt/build.rs` adds the KF6 and Qt integration include directories itself.
It asks `qmake -query QT_INSTALL_HEADERS` for Qt's directory and takes the KF6
root from its parent. The wrapper above is all a cross build needs, and
nothing patches the source.

```sh
./xbps-src -a aarch64 pkg kxbps
```

The build needs no emulator; `-Q` does. Install `qemu-user-aarch64` first if
you want `./xbps-src -Q -a aarch64 pkg kxbps`. The package lands in
`hostdir/binpkgs/kxbps-<version>_<revision>.aarch64.xbps`.

Before **every** build — release or not — run `./xbps-src clean kxbps`
(`./xbps-src -A x86_64-musl clean kxbps` for the musl masterdir). It removes
`masterdir/builddir/kxbps-<version>`, `masterdir/destdir/…` and the state
markers under `masterdir/builddir/.xbps-kxbps/` (`extract_done`, `fetch_done`,
…). Deleting only the builddir is not enough: the `extract_done` marker
survives, extraction is skipped, and the build dies with `cannot access wrksrc
directory`. When the tag archive changed, delete
`hostdir/sources/kxbps-<version>/` too, so the distfile is fetched and its
checksum verified again.

The shared `masterdir/` is not proof that the declared dependencies are enough:
it keeps packages from earlier builds, and a missing `makedepends` still
resolves there. For that check, use a throwaway masterdir and hostdir:

```sh
export XBPS_MASTERDIR=/var/tmp/kxbps-clean/masterdir
export XBPS_HOSTDIR=/var/tmp/kxbps-clean/hostdir
mkdir -p "$XBPS_HOSTDIR/sources/kxbps-<version>"
cp kxbps-<version>.tar.gz "$XBPS_HOSTDIR/sources/kxbps-<version>/v<version>.tar.gz"
./xbps-src binary-bootstrap
./xbps-src pkg kxbps
```

Seed the cache only while the tag is unpublished; once it is, the build fetches
the archive by itself. A clean build with an empty masterdir installs every
dependency from the repository; it should produce the same package as the shared
one, apart from the ELF build-id and the table order.

`ERROR: Package 'qt6-base-devel-…' already installed` in the log does not mean
the masterdir is dirty: `qt6-base-devel` sits in both `hostmakedepends` and
`makedepends`. The second install attempt reports it, and the build goes on.

Sign it, and remove the old signature first:

```sh
pkg=$(ls -t hostdir/binpkgs/kxbps-*.x86_64.xbps | head -1)
rm -f "$pkg.sig2"
xbps-rindex -S --privkey="$HOME/.config/Khame-void-repo-private.pem" \
    --signedby="Khame <kxbps@khame.dev>" "$pkg"
```

Install it from a local repository, with the default repository alongside it so
the dependencies resolve:

```sh
mkdir -p /tmp/kxbps-local-repo
cp hostdir/binpkgs/kxbps-*.x86_64.xbps* /tmp/kxbps-local-repo/
cd /tmp/kxbps-local-repo
xbps-rindex -c . && xbps-rindex -a kxbps-*.x86_64.xbps
xbps-rindex -s --privkey="$HOME/.config/Khame-void-repo-private.pem" \
    --signedby="Khame <kxbps@khame.dev>" .

sudo xbps-install -R /tmp/kxbps-local-repo \
    -R https://repo-default.voidlinux.org/current kxbps
```

`xbps-install` refuses a package that is already installed at the same version.
A rebuild needs a `revision` bump. `-f` forces it and leaves the installed
metadata stale in every place you would check later.

## Pitfalls

- `xbps-rindex -S` does not replace an existing `.sig2`. It exits 0 without a
  word and leaves the old signature, which then fails to verify. Remove the file
  first, then check the result against the public keys in `/var/db/xbps/keys/`.
- A tarball in `hostdir/sources` that does not match the tag archive makes a
  clean build fail somewhere else. The checksum in the template is the only
  thing tying the two together. Regenerate both in the same step.
- `xbps-src` reuses `masterdir/builddir/kxbps-<version>` and the
  `masterdir/builddir/.xbps-kxbps/` state markers. `rm -rf` on the builddir
  alone leaves `extract_done`; the extract step is skipped and the build fails
  at `ch_wrksrc`. Use `./xbps-src clean kxbps` (and
  `-A x86_64-musl clean kxbps`).
- Old packages left in `hostdir/binpkgs` shadow the repository: the resolver
  takes the local version, `xbps-checkvers` compares it with the template
  version in the checkout, and a mismatch prints `dep … not found` even though
  the repository has a newer one. Keep the local binpkgs empty for release
  builds, or use a throwaway `XBPS_HOSTDIR`.
- The checkout's template versions must match the binary mirror:
  `xbps-checkvers` compares `srcpkgs/` templates with repository versions. An
  old checkout, or a lagging mirror such as `repo-fi`, fails with `not found`
  for packages the mirror has not caught up with. Rebase the checkout onto
  current `origin/master` and use `repo-default.voidlinux.org`.
- `common/build-helper/rust.sh` exports `ZSTD_SYS_USE_PKG_CONFIG=1`, so a
  `zstd` dev-dependency links the system library in the check stage. List
  `pkgconf` and `libzstd-devel` in `checkdepends`; never vendor the library.
  Tests must build their fixtures with the `tar`, `flate2` and `zstd` Rust
  crates, not with the `tar`/`gzip`/`zstd` binaries — a clean chroot has none.
- A pushed tag is immutable once an artifact exists. Re-create it only before
  the first GitHub release or published package; after that, bump the version.
- `xbps-rindex -a` refuses a musl package on a glibc host with `index: ignoring
  …, unmatched arch`. It picks the architecture from `uname`; export
  `XBPS_ARCH=x86_64-musl` for the musl directory, for `-a` and for `-s` alike.
- The key-import prompt needs a real stdin. Piping the `sudo` password leaves
  the prompt at EOF, xbps abandons the import without failing the sync, and the
  next install dies with `the RSA signature is not valid`. Answer the prompt.
- `git archive` is not reproducible: the commit id travels in a pax global
  header and the commit time sits in every member header. Dropping
  `pax_global_header` by name is not enough. `tarfile` reads the global records
  and hands them to each member, and its writer puts a shared record back into a
  global header. The record has to be removed from the members.
- The window renders SVG through Qt's icon-engine plugin. The shlib scan cannot
  see it; `qt6-svg` has to be in `depends` by hand.
- `xbps-install -n` reads only the indexes already cached in
  `<rootdir>/var/db/xbps/`. In a fresh rootdir that directory does not exist and
  every package answers `not found in repository pool`, ours included. The manual
  says it in the `-n` entry: use `-M` to sync the indexes into memory for the
  operation. `xbps-query -M` works without a cache for the same reason.
- `xbps-query --repository=… -p pkgver` answers from a cached index unless `-M`
  is passed, and a stale answer looks like a failed publication.
- The version is read from the workspace manifest. A crate that sets its own
  `version` would drift silently. `version_guard` in `kxbps-qt/src/lib.rs` and
  `cli::tests::the_version_line_carries_the_package_version` exist for that.
- Bumping `revision` is not a version bump. 0.11.0 was first built as a
  revision of 0.10.1; the version has to move when the code does.

## Release invariants

The version has to agree in five places at the same time:

| Place | Kept in step by |
|---|---|
| `Cargo.toml` (`workspace.package.version`) | the source of truth |
| `man/kxbps.1` (`.TH` line) | `version_guard::the_manual_page_header_carries_the_version` |
| `packaging/io.github.khame.kxbps.metainfo.xml` | `version_guard::the_metainfo_lists_the_version` |
| `CHANGELOG.md` | by hand |
| `Khame/void-packages/srcpkgs/kxbps/template` (`version`, `revision`, `checksum`) | by hand, against the tag archive |

`verify-release.py` has two release stages and a separate testing mode.
Both release stages require `--void-packages <checkout>`; the template is read
from `srcpkgs/kxbps/template` there, never from this repository.

Pre-tag (`--pre-tag`, the default) checks metadata consistency, the source URL
tag against the declared version, the installer helper list, the external
template helpers and `checkdepends`, and runs `reuse lint` over the licensing
metadata. It does not require the tag to exist. The historical v0.13.0
template needed `kxbps-transaction-apply` added before the next tag; the
0.14.0 template carries it, and a new distfile and checksum are still
required after the tag.
`--require-transaction-helper` turns a missing helper into a failure.

Post-tag (`--post-tag`) runs the same checks and additionally requires the
local tag to exist. A local tag is not proof that the tag was pushed or
published.

Archive verification is part of post-tag. `--post-tag --tarball
v<version>.tar.gz` checks the fetched tag archive's name and checksum against
the external template. `--tarball` requires `--post-tag`.

The template is the external one from `--void-packages`; there is no second
copy to compare against.

Testing mode checks the external testing template without comparing its
revision or checksum to the release template:

```sh
./packaging/void/verify-release.py \
  --testing-template <void-packages>/srcpkgs/kxbps/template \
  --testing-archive <void-packages>/hostdir/sources/kxbps-testing-<version>.tar.gz
```

It checks the template version, a positive revision, the policy helper paths
against the template's `vinstall` lines (including
`kxbps-transaction-apply`), and the archive name and checksum. The release
mode's external template is not a substitute: the testing checkout's revision
and checksum are expected to differ.

A binary-only dependency run uses `./xbps-src -1 pkg kxbps`. The `-1` flag
sets `XBPS_BUILD_ONLY_ONE_PKG`, which exits before a missing dependency is
built from source. Align the checkout's dependency templates with the binary
mirror before using it.

The release build runs from the pushed tag archive, in a clean masterdir, on
both arches, with the tests:

```sh
./xbps-src clean kxbps && ./xbps-src -1 -Q pkg kxbps
./xbps-src -A x86_64-musl clean kxbps
./xbps-src -1 -Q -A x86_64-musl pkg kxbps
```

A tag whose check stage fails this gate is not a release: fix the source and
bump the version, or re-create the tag only if nothing has been published from
it yet.

## Publishing

Two repositories live in `Khame/void-packages`, both under `docs/` and both
served from `https://khame.github.io/void-packages/`:

| Path | Architecture | Repository line |
|---|---|---|
| `docs/` | `x86_64` (glibc) | `https://khame.github.io/void-packages/` |
| `docs/musl/` | `x86_64-musl` | `https://khame.github.io/void-packages/musl` |

xbps reads `<repository>/<arch>-repodata` inside each repository. The two
indexes never mix, and a musl host cannot be offered a glibc package. Each
directory carries its own packages, its own `.sig2` files and its own index.

`<Khame/void-packages>` below is your clone of that fork; `<void-packages>` is
the checkout the packages were built in.

To publish a new revision:

1. Before tagging, update every version in this repository (`Cargo.toml`,
   `man/kxbps.1`, the metainfo, `CHANGELOG.md`) and the external template in
   `Khame/void-packages/srcpkgs/kxbps/template`:
   - for a new version, set it there and set `revision=1`;
   - for a packaging-only rebuild, keep the version and bump `revision` only;
   - `do_install` must match the archive: every helper the policy names and
     the archive carries needs its `vinstall`. The next release archive carries
     `kxbps-transaction-apply`. Add that line before tagging it;
   - keep `checkdepends="git python3 reuse kf6-qqc2-desktop-style qt6-svg"` for
     the contract tests and the QML smoke test.

   Run `cargo test --workspace` and
   `./packaging/void/verify-release.py --pre-tag --void-packages
   <Khame/void-packages>`. Add `--require-transaction-helper` for a release
   whose archive carries the helper. Pre-tag needs no tag, and it cannot check
   the checksum: the archive of a new version does not exist until the tag is
   pushed. The previous checksum stays in the template until step 3.

2. For a new version, commit, tag `v<version>`, and push the tag. The template
   downloads the tag archive. A tree that is only local cannot be built by
   anyone else. A packaging-only rebuild skips this step: its tag already
   exists and is never recreated.

3. After tagging, take the checksum from the published archive, put it in
   `Khame/void-packages/srcpkgs/kxbps/template`, and run the archive check:

   ```sh
   curl -fsSL -o v<version>.tar.gz \
       https://github.com/Khame/kxbps/archive/refs/tags/v<version>.tar.gz
   sha256sum v<version>.tar.gz
   ./packaging/void/verify-release.py --post-tag \
       --void-packages <Khame/void-packages> \
       --tarball v<version>.tar.gz
   ```

   Commit the template change in `Khame/void-packages` after the check passes.
   A packaging-only rebuild reuses the existing archive and checksum; if this
   clone has no tag, run `git fetch --tags` and check the fetched tag, do not
   create it again.

4. Check the external template in the build checkout as well:

   ```sh
   ./packaging/void/verify-release.py --post-tag \
       --tarball v<version>.tar.gz \
       --void-packages <void-packages>
   ```
5. Build and test both architectures. Each has its own masterdir. The musl
   build cannot reuse a glibc object:

   ```sh
   ./xbps-src -A x86_64-musl binary-bootstrap     # once per checkout
   ./xbps-src pkg kxbps
   ./xbps-src -Q pkg kxbps
   ./xbps-src -A x86_64-musl pkg kxbps
   ./xbps-src -Q -A x86_64-musl pkg kxbps
   ```

6. Sign both packages. `xbps-rindex -S` leaves an existing `.sig2` alone and
   exits 0. Remove it first:

   ```sh
   for pkg in hostdir/binpkgs/kxbps-<version>_<revision>.x86_64*.xbps; do
       rm -f "$pkg.sig2"
       xbps-rindex -S --privkey="$HOME/.config/Khame-void-repo-private.pem" \
           --signedby="Khame <kxbps@khame.dev>" "$pkg"
   done
   ```

7. Replace the previous package in each directory and rebuild both indexes.
   `xbps-rindex -a` adds to an index. It does not remove what left the tree.
   The old `.xbps` and `.sig2` have to go first:

   ```sh
   cd <Khame/void-packages>
   rm -f docs/kxbps-*.x86_64.xbps* docs/musl/kxbps-*.x86_64-musl.xbps*
   cp <void-packages>/hostdir/binpkgs/kxbps-<version>_<revision>.x86_64.xbps* docs/
   cp <void-packages>/hostdir/binpkgs/kxbps-<version>_<revision>.x86_64-musl.xbps* docs/musl/
   for dir in docs docs/musl; do
       xbps-rindex -c "$dir"
       xbps-rindex -a "$dir"/*.xbps
       xbps-rindex -s --privkey="$HOME/.config/Khame-void-repo-private.pem" \
           --signedby="Khame <kxbps@khame.dev>" "$dir"
   done
   ```

8. Commit and push `Khame/void-packages`. Attach both `.xbps` files with their
   `.sig2` and the public key to the release in `Khame/kxbps`; the file names
   carry the architecture, and the repository stays the install path.
   The key is the `.plist` file from `/var/db/xbps/keys/`, not
   `Khame-void-repo.pub`, which is the PEM copy served by the site. GitHub
   replaces the colons in the asset name with dots. The `install` step in
   `INSTALL.md` renames the file back to the fingerprint.
9. Verify both indexes, and remember `-M`: without it a query answers from a
   cached index and looks stale.

   ```sh
   xbps-query -M --repository=https://khame.github.io/void-packages/ -p pkgver kxbps
   XBPS_ARCH=x86_64-musl \
       xbps-query -M --repository=https://khame.github.io/void-packages/musl -p pkgver kxbps
   ```

   The second line needs `XBPS_ARCH` on a glibc host: xbps asks for
   `<arch>-repodata` of the machine it runs on, and without the override it
   looks for a file the musl tree does not have.

   The Pages build for the pushed commit has to report `built` in
   `gh api repos/Khame/void-packages/pages/builds/latest`. On a musl host,
   `xbps-install -Su` has to offer the new version.

Both architectures or no release: a version that exists for one of them leaves
the other one stale while `xbps-install -Su` reports nothing to do. Never push
to `void-linux/void-packages` or to an upstream project.

## Author and license

Khame ([@Khame](https://github.com/Khame)),
[kxbps@khame.dev](mailto:kxbps@khame.dev)

GPL-3.0-or-later, the same as the program.
