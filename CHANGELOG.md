# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
the project uses semantic versioning.

## [Unreleased]

### Changed

- Rust backend modules and QML components reorganized for better
  maintainability without changing existing functionality.
- Updated the serde dependency to 1.0.230.

### Fixed

- Adding a repository signed by an unknown key asks for confirmation before
  the key is imported.
- Update check reports offline when no repository can be opened and keeps
  the last list. Failed checks are retried once.
- A transaction refused because the `xbps` package must be updated first
  shows the xbps message.
- Extra `repository=` lines in a config survive a mirror switch.
- Search keeps one hit per package name, the newest version.
- Error messages use a readable red in light and dark themes.
- Row action buttons fit inside their rows.

### Security

- Repository signing keys are verified against the approved fingerprint
  before import.
- Key import approval is restricted to the selected repository and is
  single-use.
- Only the selected repository is synchronized when adding a repository,
  preventing unintended trust changes.
- Unexpected or malformed key confirmation prompts are refused.
- Control characters in repository URLs are refused and the helper
  architecture is validated.
- Probe directories are private and creation handles name collisions.
- Repository files are written atomically using `O_EXCL`.
- Configuration backups are written without following symlinks.
- Improve repository signing key confirmation handling.

## [0.14.2] - 2026-12-18

### Fixed

- Adding a repository signed by an unknown key failed with EAGAIN; the add
  sync answers the key import prompt now.

## [0.14.1] - 2026-12-09

### Fixed

- Repodata fixture built in Rust; no tar, gzip or zstd.

## [0.14.0] - 2026-12-06

The release collects the work on `testing` since 0.13.0.

### Added

- History page: the last 200 transactions with their commands, packages and
  result, kept across restarts.
- Install a local `.xbps` file from the queue page.
- Package file list: open, show in folder, terminal here, copy path.
- Reinstall from the details pane.
- Update checks on an interval, once a day at a set time, or only when asked.
- One authorisation for a whole plan; a mixed install and removal asks once.
- The mirror list ships as data. A switch also rewrites the multilib, nonfree,
  debug and musl repositories.
- Adding a repository tests the URL first; a failed sync removes the file again.
- Cache card: measures `/var/cache/xbps`, cleans outdated archives or those of
  packages that are not installed.
- A scrollbar in the log drawer and in the plan dialog's log.
- Appearance: System, Light or Dark, applied without a restart.
- Help: a cheat sheet for every shortcut; the man page and `--help` list the
  History page.
- Czech catalog; all eight catalogs reviewed.

### Changed

- One button look across the window.
- The details pane sits on the right edge at full height.
- The log drawer shows kxbps' own errors, timestamps and a larger body.
- Content text uses the body font; hints stay smaller.
- The Settings page is three cards: General, Updates, Cache.
- About moved from Settings to Help.
- The daily check no longer reloads the whole package list every minute.

### Fixed

- History showed the wrong result for a finished transaction and had no Back
  action.
- Editing the daily time reset the schedule to 30 minutes.
- Removing a package that was not installed ended in an error instead of an
  empty plan.
- A mixed plan repeated a removal that `xbps-install` had already done. A
  successful update then ended with exit code 2.
- A failed mirror sync was reported as success; the sync check now covers every
  repository.
- Disabling an official extra with both an `/etc` override and its package
  asked for the password twice.
- Cache numbers stayed after a failed refresh without saying they were stale.
- Only one writable instance runs; a second launch forwards navigation to it.
- A failed autostart write is reported.
- The log drawer keeps the user's scroll position and selection.
- The log stopped following new lines while a job ran; it follows until you
  scroll and shows the end when the job finishes, even with a selection.
- A job could stay "running" forever when the window took longer than 200 ms to
  draw a long log. The log now appends new lines instead of rewriting the whole
  text, and the job always settles.
- An unsigned local repository no longer breaks the repository list.
- A dead mirror is not written to `/etc/xbps.d`.
- "Restart now" closed the window and started nothing: the new process now
  waits for the old one to release the instance lock, also when the old
  process predates the change.
- A repository URL with control characters is refused before anything is
  written.
- Unknown command-line options and values print a message and exit with
  status 2 instead of starting the window.
- The mirror headers (`Tier`, `Ping`) follow the UI language.
- A failed cleanup after a transaction is reported.
- The i686 source archive carries the cxx-qt patch.

### Security

- The instance lock is owner-only.
- `serde_json` 1.0.157 clears RUSTSEC-2026-0649 and RUSTSEC-2026-0650.

## [0.13.0] - 2026-11-21

The 0.13.0_3 package revision backports two fixes; the source stays the
`v0.13.0` tag.

### Added

- Details pane: homepage link, maintainer, architecture and install date.
- A row checkbox queues that row's action without opening it.
- The Orphaned page counts the packages and can mark them all for removal.
- Busy indicator while the package list loads.
- Removal also drops unneeded dependencies (`-R`).
- About links the project website.

### Fixed

- New dependencies of an update no longer appear in the update list.
- The log keeps following new lines.
- A local search stays inside the active filter.
- The update list reloads when a transaction ends. Applied rows stayed on
  screen until the next check or a restart.
- The reload also runs when xbps exits non-zero after doing the work, as in a
  `replaces` cleanup.

### Changed

- Translations for the new strings; the non-Polish catalogs had lost some.

### Notes

- The package homepage points at the project site.

## [0.12.3] - 2026-11-18

### Removed

- The "Minimize to the tray" switch. KWin on Wayland does not report a
  compositor minimize. The switch did nothing there. Closing the window still
  hides it to the tray.

### Notes

- A `prefs.json` from 0.12.2 still loads; the retired `minimizeToTray` key is
  dropped on the next save.

## [0.12.2] - 2026-11-17

### Added

- The Mirrors page names the repository xbps reads, tail included:
  `xbps reads https://repo-default.voidlinux.org/current/musl`.
- Settings has a "Minimize to the tray" switch, off by default.

### Fixed

- Switching mirrors on musl wrote a glibc repository. The helper now keeps the
  path tail (`musl`, `multilib/nonfree`) from the file it replaces.
- The Mirrors page reported a missing `/etc/xbps.d/00-repository-main.conf` on
  a fresh install, where xbps runs on the packaged file in `/usr/share/xbps.d`.

## [0.12.1] - 2026-11-17

### Fixed

- Apply needed a second click on a queue of updates. xbps prints "already
  installed" for a package it took as a dependency and lists the same package
  as an update; the plan read that as "nothing to do" and dropped the entry.
- The details pane kept describing a package the list no longer showed after a
  filter or search change.
- The log drawer set a fixed height inside a column. A short window pushed the
  bar past the bottom edge.
- The polkit dialog showed English in a Polish session. Each action now carries
  the seven languages `po/` ships.
- `build.rs` watches `qml/`. A QML edit reaches the binary.

### Changed

- The sidebar entry reads "Aktualizacje", the same word as the page title.
- The help page is a centred column with rules between sections.

## [0.12.0] - 2026-11-15

### Added

- The Updates page syncs: `xbps-install -S` through polkit, writing the indexes
  to disk.

### Fixed

- The Available list read the index from disk. A new package stayed invisible
  until a sync. It now refreshes against the repositories on the same clock as
  the update check.
- A typed name filters the listing in memory. The fresh listing and the search
  no longer disagree.
- The details pane stayed empty for packages whose facts were cached; it now
  follows every selection.
- Download size is read from the repository first, then from the installed
  record.

## [0.11.0] - 2026-11-15

### Added

- The mirror table shows the address xbps uses and the tier `xmirror` prints.
- One button copies the log lines.

### Changed

- The mirror page uses the window chrome: region filter on the toolbar, count
  in the footer, one line per row.
- The sort heading is `Ping`, muted like the others.
- The sidebar and the log use the KXbps icon set from one registry.
- The About page describes the real build; the Help page the real workflow.
- Polish says "pakiet" everywhere.

### Fixed

- A mirror row without a country no longer pushes its cells left.
- The sort arrow and the accessible name follow the sort direction.
- Hold runs `xbps-pkgdb`. The system and the store agree.
- The probe covers the rows the filter leaves visible; Apply stays usable.
- The log button and the mirror badge stay readable on the dark strip.

## [0.10.1] - 2026-11-15

### Changed

- The details pane is a header, a fact grid and one row of actions.
- Dependencies and "required by" are one name per token in two aligned columns.
- The file list is a dialog behind Files; the Query page is gone.
- Buttons hug their label, and the font is capped at 10 pt.
- Buttons are flat except Apply and Apply to system.
- A button no longer underlines its mnemonic letter.
- Polish says "pakiet", not "paczka".

### Fixed

- The details pane asks the repository index for the file list of a package
  that is not installed.
- The Available page answers every repository-listing request.

## [0.10.0] - 2026-11-14

First public release, in beta: the window, the store format and the command
line can still change.

### Added

- Package table with filters for installed, upgradable, available, queued,
  explicit, orphaned and held packages, read from xbps on demand.
- Queue with the dry-run plan, applied through `pkexec` and polkit, commands
  shown in the log.
- Details pane: versions, sizes, dependencies and what requires the package.
- Mirrors page: mirror list, system mirror, switching, backup of the old file.
- Repositories page: files under `/etc/xbps.d`, adding and removing the
  `20-kxbps-*.conf` files.
- Search across the configured repositories.
- Update-check interval in Settings, from 30 minutes to 24 hours.
- Fresh checks through `xbps-install -M -un`, which writes nothing; the status
  bar names a failed check and the age of the last good list.
- Desktop notification for available updates, one per set and one reminder
  after three hours.
- Tray icon in two states, drawn from the theme, which lets the panel recolour
  it.
- Dock badge with the update count through the Unity `LauncherEntry`.
- Help page in the window.
- `--help` and `--version` before Qt starts, plus a `kxbps(1)` page.
- The update check's xbps output in the log.
- Translations into German, Spanish, French, Italian, Dutch, Polish and
  Brazilian Portuguese.

### Changed

- New icon set, including the tray icon that switches while updates wait.
- Settings: "Announce available updates on startup" and "Use desktop
  notifications".
- The log drawer is called `Log`.
- The log bar sits on the bottom edge.

### Fixed

- The log drawer opens before the first transaction and says there is nothing
  to show yet.

### Notes

- Catalogs other than Polish are a first pass, not reviewed by native speakers.
- The mirror and repository helpers run `xbps-install -S` after writing a file;
  a failed sync leaves the configuration and reports a warning.
