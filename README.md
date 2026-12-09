# KXbps

KXbps is a KDE Plasma window for xbps, the package manager of Void Linux. It
shows packages, keeps a queue of changes and applies them for you, without
typing xbps commands.

KXbps keeps no package list of its own. It runs the tools already on the system
(`xbps-query`, `xbps-install`, `xbps-remove`) and shows what they print. A new
installation starts empty. Every list is read from xbps when a page needs it.
The only saved list is the installed set from the last `xbps-query -l`.

## What the window shows

The sidebar filters the package table:

| Filter | Read from |
| --- | --- |
| Installed | `xbps-query -l` |
| Upgradable | `xbps-install -un`, then `xbps-install -M -un` on a check |
| Available | `xbps-query -M -Rs ''` at start-up, then filtered in memory while you type |
| Marked | the queue file, `~/.local/share/kxbps/queue.json` |
| Explicit | `xbps-query -m` |
| Orphans | `xbps-query -O` |
| On hold | `xbps-query -H` |

Available has one more path: `xbps-query -Rs <text>` for regex syntax, or when
nothing matches locally.

The buttons below the filters open their own pages: Mirrors (the mirror list and
the system mirror), Repositories (the repository files in `/etc/xbps.d`), History
(the transactions KXbps ran), Help and Settings.

The Settings page sets the appearance: System, Light or Dark. A change applies
at once, no restart. The same page sets the update schedule and the
notifications, and decides whether the log shows timestamps.

Settings also shows how much space the package archives in `/var/cache/xbps`
take. It can delete the outdated ones, or every cached archive of a package that
is not installed. Neither action uninstalls a package.

The Mirrors page changes the server address (host) of the main repository and of
every sub-repository (`multilib`, `multilib/nonfree`, `nonfree`, `debug`, `musl`,
`musl/nonfree`). It only touches a repository whose base appears in the packaged
mirror list. A third-party repository stays as it is. So does a host or path
that only looks like a list entry.

The part of the URL after `/current` belongs to the system, not to the mirror.
It is `musl` on a musl install, `multilib/nonfree` when those repositories are in
use. A mirror switch keeps that part. It takes it from the file it replaces, or
from the packaged `/usr/share/xbps.d/00-repository-main.conf` when no local file
exists. A file in `/etc/xbps.d` overrides a file of the same name in
`/usr/share/xbps.d`.

A row adds a package to the queue or removes it. The queue is the list of
changes waiting to be applied. The bar at the bottom shows the queue size, the
Apply button and the state of the last job. The `Log` button opens the raw output
of the running or last transaction, and of this session's update checks and
mirror probes. The drawer header copies those lines to the clipboard. Before
anything has run, the drawer says there is nothing to show.

### The details pane

Selecting a row shows the package facts on the right: version, size, maintainer,
homepage, architecture and install date. The same pane lists the files of the
package. Each file can be opened, shown in its folder, opened in a terminal
there, or copied as a path. An installed package also has a Reinstall action.

### Installing from a file

The queue page has an `Install from file…` action. It opens a file picker. The
chosen file joins the queue like a package from a repository.

xbps installs a package by name from a repository, never from a file path.
Picking a file only checks its name and queues its path. Nothing is written at
that point.

The copy happens when the plan is applied. KXbps copies the file into
`~/.local/share/kxbps/local-repo/` (mode 0700) and indexes it with
`xbps-rindex -a`. The transaction passes `--repository` with that directory. That
adds it to the configured repositories, and dependencies still resolve from the
system. A successful transaction deletes the copy. Removing the row from the
queue does the same. The file you picked stays where it is.

The dry run behind the plan dialog needs an index as well. It reads the packages
through links in a private temporary directory and removes the directory before
the dialog opens. Cancelling the plan leaves the state directory untouched. The
log drawer shows each step of an applied transaction: the copy, the
`xbps-rindex` call, the transaction and the removal.

## Update checks

`xbps-install -un` reads the local index, the list of packages a repository
offered at the last sync. The Upgradable list is only as fresh as that sync. The
schedule in Settings can run a check every 30 minutes, 1, 3, 6, 12 or 24 hours,
once a day at a set time, or only on request. The app start and the moment the
window is shown again also run `xbps-install -M -un`. xbps fetches the
repository indexes into memory. It writes nothing and needs no root. The
Available list is refreshed the same way and on the same clock. A package added
to a repository appears without a sync.

The **Check for updates** button on that page is the real sync: `xbps-install -S`
through polkit. It writes the indexes to disk and asks for the password. It is
the only read that asks for one. After it, a terminal sees the same packages as
the window.

A check that cannot read a repository leaves the list as it was and says why. It
also shows the age of the last successful check. It never claims the system is
current on stale data. With no network connection the automatic check does not
start, and the status bar says so.

## Tray and notifications

The tray icon uses a theme name, `kxbps-tray` or `kxbps-tray-updates`, and Plasma
recolours it for the panel. The update variant adds an arrow, and the tooltip
carries the count. The icon is there whether the window is open or not.

Closing the window hides it in the tray when a status notifier host exists. The
icon brings it back in the state it was left in.

One desktop notification announces a set of updates. A single reminder follows
after three hours. After that only the icon keeps reporting. Clicking the popup
opens the window on the Upgradable list. Two Settings switches decide what is
announced. "Announce available updates on startup" keeps a start silent, while a
check you run from the window still reports. "Use desktop notifications" turns
the popups off altogether. Neither switch touches the tray icon.

The dock button for the running window carries the number of updates as a badge.
The app publishes the Unity `LauncherEntry` count through Qt, which the Plasma
task manager already reads. Zero clears it. A `--tray` instance has no window,
and no dock button to badge. The tray icon carries the news alone.

## Privileges

Reading needs no root. Every write goes through `pkexec`, the system permission
prompt, and one of six polkit actions:

| Action | What it does |
| --- | --- |
| `io.github.khame.kxbps.install` | `xbps-install` for the queue |
| `io.github.khame.kxbps.remove` | `xbps-remove` for the queue |
| `io.github.khame.kxbps.hold` | `xbps-pkgdb -m hold` or `unhold` for one package |
| `io.github.khame.kxbps.mirror` | rewrites the Void repositories and syncs the indexes |
| `io.github.khame.kxbps.repo` | adds or removes one `20-kxbps-*.conf` file and syncs the indexes |
| `io.github.khame.kxbps.transaction` | runs a whole plan under one authorisation |

The helpers behind the mirror, repository and transaction actions live in
`/usr/libexec`. The window starts them. There is nothing to run by hand. A mixed
plan, with an install and a removal, asks for the password once.

## Requirements

Runtime: Qt 6 base and declarative, the `qt6-svg` imageformat plugin, the
`qt6-plugin-tls-openssl` TLS backend, KF6 Kirigami, KI18n, Sonnet, the desktop
style for Qt Quick Controls, the StatusNotifierItem module for the tray, polkit
and xbps.

Build: Rust 1.99 or newer and `lld`. cxx-qt asks the linker to use lld. GNU ld
drops the initializers the generated C++ needs. Without lld the link fails, with
undefined references to `cxx_qt_init_crate_*`.

## Install

Khame's repository carries the package for `x86_64` and `x86_64-musl`, and its
packages are signed. [INSTALL.md](INSTALL.md) has the repository line, the key
fingerprint and the commands. The official Void repository does not carry the
package.

The musl tree is a separate repository, `…/void-packages/musl`, with the same key
and the same package. xbps looks for `<arch>-repodata` inside each repository.
The glibc and musl indexes never mix.

It also builds from a checkout. INSTALL.md has the dependencies, the install
script and what it puts where.

## Run

```sh
kxbps
```

`kxbps --section mirrors` opens one page directly (`packages`, `mirrors`,
`repositories`, `history`, `settings`, `help`). `kxbps --filter queued` opens the
package table on one filter (`installed`, `updates`, `all`, `queued`, `explicit`,
`orphans`, `held`).

`kxbps --help` prints the same list without starting the window. `kxbps --version`
prints the version. `man kxbps` carries both. Neither command needs a display. An
unknown option prints a message and exits with status 2.

Only one KXbps runs per user. A second launch brings the first window forward and
forwards the requested page and filter. When a transaction updates KXbps itself,
the window offers a restart. The new process waits until the old one releases the
instance lock.

State lives in `~/.local/share/kxbps/` (`queue.json`, `prefs.json`,
`mirror.json`, `history.json`), mode 0700.

`history.json` keeps the last 200 transactions KXbps ran: the commands, the
packages, the exit code and the duration. It is user state, not part of the
package. It survives an update or a reinstall of KXbps. xbps itself keeps no
transaction log. A transaction run outside KXbps is not recorded.

## Build and test

The dependencies and the install script are in [INSTALL.md](INSTALL.md).

```sh
cargo build
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The UI smoke test needs no display:

```sh
QT_QPA_PLATFORM=offscreen timeout 5 ./target/debug/kxbps
```

The timeout kills it after five seconds. Nothing is written to stderr.

## Troubleshooting

`xbps-query` skips a repository that has no local index and prints nothing. Every
list then comes back short. KXbps syncs the indexes after a mirror or repository
change. `sudo xbps-install -S` does the same by hand. `xbps-query -L` prints the
package count of each repository. `-1` means that repository has no index.

If the Repositories page says the helper is missing, the installation did not
finish. `/usr/libexec/kxbps-repo-apply` and the policy file have to be on disk.

## Translations

The interface follows the system locale (`LANGUAGE`, `LC_*`). There is no language
switch inside the application.

The polkit password dialog follows the same locale. A `.policy` file has no
gettext catalog. Each action therefore carries its description and message for
every language below, next to the English element that stays the default.

| Language | Catalog |
| --- | --- |
| Czech | `po/cs.po` |
| German | `po/de.po` |
| Spanish | `po/es.po` |
| French | `po/fr.po` |
| Italian | `po/it.po` |
| Dutch | `po/nl.po` |
| Polish | `po/pl.po` |
| Brazilian Portuguese | `po/pt_BR.po` |

`scripts/extract-i18n.sh` rebuilds `po/kxbps.pot` from the QML and Rust sources.
It checks every catalog for missing, empty, fuzzy and untranslated entries, and
for placeholder mismatches. `--write` also merges the template into `po/pl.po`.
The other catalogs are merged with `msgmerge` by hand.

A new language needs one `po/<lang>.po` with its own `Plural-Forms` header. The
build installs every catalog it finds. Nothing else changes.

## Documentation

The Help page in the window covers the filters, the details pane, the queue and
the plan, the log, the update checks, authorisation, settings, history and where
the state lives. It also has a cheat sheet for every shortcut. It is translated
with the rest of the interface. `man kxbps` and `kxbps --help` cover the command
line.

[docs/xbps-integration.md](docs/xbps-integration.md) lists which xbps command
feeds which screen and what is parsed from its output.
[VOID_PACKAGING.md](VOID_PACKAGING.md) is the maintainer's note: the template, the
version invariants, the source tarball and the steps of a release.

`scripts/release-notes.py` prints the body of a GitHub release from
`CHANGELOG.md`. The release page and the tree show the same text.

## License

Copyright © 2026 Łukasz "Khame" Linhard.

KXbps is free software: you can redistribute it and/or modify it under the terms
of the GNU General Public License as published by the Free Software Foundation,
either version 3 of the License, or (at your option) any later version. See
[LICENSE](LICENSE) for the full text.

The program links Qt 6 and KF6 (LGPL) and uses Rust crates under MIT and
Apache-2.0 licenses; their notices travel with the binary. The i686 build patch
lives in `Khame/void-packages/srcpkgs/kxbps/files/` and is BSD-2-Clause.
