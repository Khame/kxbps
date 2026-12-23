# How KXbps talks to xbps

KXbps runs the xbps tools already on the system and shows what they print.
Everything on screen comes from their output, parsed as text: the plan is xbps'
dry run, the sizes come from `xbps-query`, and the installed map is a cache of
the last `xbps-query -l`.

This page records which command runs for which screen, what is read from its
output, and the exit codes the program relies on. It was written against xbps
0.60.7 on Void Linux; the parsers come from captures of that version.

## Commands the read layer runs

None of these needs root, and none of them changes a file.

| Command | Screen | What is parsed |
| --- | --- | --- |
| `xbps-query -l` | package list, installed state | `ii`/`uu`, `name-version_revision`, description |
| `xbps-install -un` | updates, update count | `<pkgver> <action> <arch> <repository> <installed size> <download size>` |
| `xbps-query -m` | "explicit" flag | one `name-version_revision` per line |
| `xbps-query -H` | "held" flag | one `name-version_revision` per line |
| `xbps-query -O` | orphans | one `name-version_revision` per line |
| `xbps-query -Rs <pattern>` | search, all repositories | `[*]`/`[-]`, `name-version_revision`, description |
| `xbps-query -M -Rs <pattern>` | the same search, fresh indexes | same shape |
| `xbps-query -s <pattern>` | search, installed only | same shape |
| `xbps-query -L` | Repositories tab | count, URL, `(RSA signed)` / `(RSA maybe-signed)` / `(RSA unsigned)` / no note |
| `xbps-query -p <props> <pkg>` | details pane | one raw value per line, by name |
| `xbps-query -R -p <props> <pkg>` | details pane, repository facts | same |
| `xbps-query -x <pkg>` | details pane, dependencies | one pkgver per line |
| `xbps-query -X <pkg>` | details pane, required by | one pkgver per line |
| `xbps-query -p installed_size -s ''` | sizes | `<pkgver>: <humanised size>` |
| `xbps-query -R -p filename-size -s ''` | download column | `<pkgver>: <humanised size> (<repository>)` |

The two property takes describe the same package from two places, and they do
not always agree: the plain take reads the installed record, the `-R` take reads
the repository index. Every field is taken from the installed record first,
because that record is what is on the system, and from the index only where it
is silent. The download size is read from both. A package the index does not
know at that version (a local build, a removed repository) still shows it. The
repository field follows the same rule and names where the package came from,
not where it would come from today. A version the index knows only newer does
not replace the installed one.

The bulk size takes are the one place where a failed command does not fail the
screen: an index that was never synced leaves the size columns empty and the
package list stays. Every other read is all or nothing, because a half-read list
would show a state xbps did not report. A line the parser does not understand
becomes an error with its number and text, never a skipped row. KXbps reads the
size fields and downloads nothing itself; the packages are fetched by
`xbps-install` during a transaction.

## The index on disk and the index in memory

`xbps-query -Rs` answers from the repository index cached in `/var/db/xbps`,
which only moves when something syncs it. A package added to a repository is
therefore invisible to that read until an install (which runs `-S` first) or a
terminal `xbps-install -S`.

Two reads close that gap without root and without writing:

| Command | Where | What it changes |
| --- | --- | --- |
| `xbps-install -M -un` | the update check | nothing; indexes fetched into memory |
| `xbps-query -M -Rs <pattern>` | the Available listing | nothing; same, for the package list |

Both run on the same clock (`AUTO_GAP_MS`, five minutes, plus the schedule in
Settings: an interval, a daily time or a manual check), and neither is doubled
while one is in flight. The listing keeps the disk answer on screen until the
fresh one lands, and a failed download leaves the clock alone. The next visit
tries again.

The one action that writes the disk index is the button on the Updates page:
`pkexec /usr/bin/xbps-install -S` under the install action's authorization. After
it, `xbps-query -Rs` in a terminal sees the same packages the window does.

A typed pattern is answered from that same listing while it is in memory: the
model matches names and descriptions as text, exact name first, and asks
`xbps-query -Rs` only when the pattern carries regex syntax or the local match
finds nothing. So a package added to a repository is found by name without a
second process, and a wildcard search still gets xbps' own answer.

## Commands the plan and the transaction run

`xbps-install -n …` and `xbps-remove -n …` are the dry runs. They print the same
six-field table and change nothing. KXbps shows that table as the plan; it does
not compute the steps, order them, or add a package xbps did not print.

A plan runs as `pkexec /usr/libexec/kxbps-transaction-apply <plan-json>` under
the `transaction` action. The helper accepts only absolute `xbps-install` and
`xbps-remove` paths, one argument list per command, no shell and no embedded
NUL. It runs the commands in order and exits with the first failure. A plan
that installs and removes asks for the password once. A standalone index sync
uses the install action, and a cache clean uses the remove action.

The mirror helper rewrites the main repository and every sub-repository
(`multilib`, `multilib/nonfree`, `nonfree`, `debug`, `musl`, `musl/nonfree`)
whose base is in the packaged `/usr/share/kxbps/mirrors.txt`. Matching is
exact: a host or path that only looks like a list entry is left alone.
A third-party repository is never rewritten, even when it ends in `/current`.
Each tail is kept. A repository that exists only in `/usr/share/xbps.d` gets a
file of the same name in `/etc/xbps.d`, which shadows the packaged one; the
packaged file is not edited. Every replaced file is backed up next to itself
(`.kxbps-bak`), and a failed verify, sync or index check restores all of them.
Discovery errors and an effective entry that is not a regular file refuse the
apply before any write; a missing directory is not an error.

The main file carries one line, `repository=<mirror>/current<tail>`. The tail
after `/current` names the repository set of the system rather than of the
mirror: `musl` on a musl install, nothing on plain glibc. A mirror switch
rewrites the host and keeps the tail, read from the file it replaces or from
`/usr/share/xbps.d/00-repository-main.conf` when `/etc` has none. A tail that
is not a plain path is refused before any write. The read side follows the
same merge rule: `/etc/xbps.d` wins over `/usr/share/xbps.d`, and the packaged
file answers when the local one is absent.

The Repositories page probes a URL before it starts `kxbps-repo-apply add`. The
probe fetches `<base>/<arch>-repodata`, refuses plain HTTP, a timeout, a non-200
answer and a body that is not a repository, and leaves `/etc/xbps.d` untouched
when it fails. The helper then writes the file, syncs the indexes and removes
the file again if the sync fails. A repository that cannot be read is not
kept. Disabling an official extra that has both an `/etc` override and its
`void-repo-*` package runs one `disable-extra` helper call.

An unknown signing key does not end the add. `add` runs the sync with stdin
closed, so xbps asks for the key and fails. The helper reads the signer and the
fingerprint from that output, rolls the new file back, prints
`kxbps-repo-apply: key-import <url> <fingerprint> <signed-by>` and exits 16.
The page shows both in a dialog and, on confirmation, starts
`add-key <url> <fingerprint>`. That run answers `y` to the key prompt and
checks the index. A prompt whose fingerprint differs from the confirmed one is
answered and then removed from `/var/db/xbps/keys`; the run exits 16 with the
key it saw, so the page asks again with the real data.

One dry-run line is not what it looks like. xbps names a package it has already
taken as a dependency of an earlier argument with ``Package `x' already
installed.`` on stderr, and prints the same package as an `update` row at the
same time. KXbps treats that sentence as satisfied only for the names the table
does not carry. The entry stays in the queue. A non-zero exit counts as a
notice only when every line on stderr is that sentence; an aborted transaction
carries the same sentence, and reading it as "nothing to do" would hide the
failure and drop the entry it named.

## Local package files

`xbps-install` installs by name from a repository, never from a file path. The
queue stores the path of a picked `.xbps` file, and the install step turns it
into a repository:

1. KXbps copies the file into `~/.local/share/kxbps/local-repo/` (mode 0700).
2. It indexes the directory with `xbps-rindex -a`.
3. The transaction passes `--repository` with that directory. Dependencies
   still resolve from the configured repositories.
4. A successful transaction deletes the copy. Removing the row from the queue
   does the same; the file the user picked stays where it is.

The dry run behind the plan dialog needs an index as well. It reads the
packages through links in a private temporary directory and removes the
directory before the dialog opens. Cancelling the plan leaves the state
directory untouched. The log drawer shows each step: the copy, the
`xbps-rindex` call, the transaction and the removal.

## Exit codes

Read commands:

| Code | Meaning to KXbps |
| --- | --- |
| `0` | the output is parsed; a plan may still be empty |
| `-1` sent by the runner | the process could not start (xbps missing) |
| any other | xbps' own error, shown with its code and the last stderr line |

The runner reports a timeout separately from a non-zero exit, because both
arrive as `-1` from the process and only the timeout flag says which happened.

Package transaction, as the job dialog reads it:

| Code | Meaning |
| --- | --- |
| `0` | done |
| `126` | the polkit dialog was dismissed, or polkit could not start the program |
| `127` | not authorized |
| `-1` | `pkexec` is missing or not executable |
| `19` | on a removal dry run: the transaction is blocked; the stderr lines name the packages that would break |
| `2` | on a dry run: the package is unknown, or (removal) not installed; xbps may print the notice on stdout |

Repository helper (`/usr/libexec/kxbps-repo-apply`):

| Code | Meaning |
| --- | --- |
| `0` | written and synced |
| `2` | URL refused before any write |
| `3` | a file for this URL already exists with different content |
| `4` | the file is not one repository file, or is a symlink |
| `5` | the write or the removal failed |
| `6` | written, but the index sync failed; the file was removed again |
| `7` | removing it would leave xbps with no repository |
| `8` | the sync failed and removing the file failed too |
| `16` | unknown signing key; nothing changed, the key line carries url, fingerprint and signer |

Transaction helper (`/usr/libexec/kxbps-transaction-apply`):

| Code | Meaning |
| --- | --- |
| `0` | every command exited 0 |
| `1` | a command could not be started |
| `2` | the plan was refused before anything ran |
| other | the exit code of the first command that failed |

Mirror helper (`/usr/libexec/kxbps-mirror-apply`):

| Code | Meaning |
| --- | --- |
| `0` | written and verified |
| `2` | URL refused before any write (plain HTTP, malformed, not a base URL) |
| `3` | the configuration was refused or could not be written |
| `4` | `xbps-query -L` does not list the new URL; the previous file was restored |
| `5` | the verification failed and the revert failed too |

`126`, `127` and `-1` keep their `pkexec` meaning for the helper as well.

## Locks

xbps takes a lock on the package database and on each repository index. A second
xbps run does not fail on it: it prints `package database locked, waiting...` or
`repository locked: <url>: waiting...` and waits for the holder. So a lock is a
slow start, not an error, and the window must not present it as a failure.

The holder is not necessarily KXbps. It can be a terminal `xbps-install`, a
package build, or another user's root transaction; nothing in the message names
the owner. KXbps' own single-transaction slot is a separate concern: it stops
this application from starting two of its own transactions, and it cannot see
anybody else's.

`kxbps_core::plan::lock_waited_on` recognises both phrasings. The job dialog
tracks the state and shows a lock as waiting, not as a failure.

## When xbps is not there

If `xbps-query` cannot be started, every read fails with the same key and the
window says which program is missing. Nothing from a previous run is cached to
hide it: a stale list that looks live is worse than an empty one.
