#!/bin/sh
# SPDX-FileCopyrightText: 2026 Łukasz "Khame" Linhard <kxbps@khame.dev>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Regenerte the template; check every catalog.
#
# Usage:
#   scripts/extract-i18n.sh            check only; exit 1 when the tree uses an
#                                      msgid the catalogs miss
#   scripts/extract-i18n.sh --write    rewrite po/kxbps.pot and merge it into
#                                      po/pl.po
#
# Options:
#   --include FILE   read keys from FILE too (repeatable);
#                    for Rust keys outside TRUSTED_FILES.
#
# What is read, and how
# ---------------------
# QML is read by xgettext, JavaScript mode.
# The UI calls three KI18n helpers:
#
#   i18nd("kxbps", "msgid", args…)        msgid is the second argument
#   i18ndc("kxbps", "context", "msgid")   --keyword=i18ndc:2c,3
#   i18ndp("kxbps", "one", "many", n)     --keyword=i18ndp:2,3
#
# Nazwy programów zostają.
# (KXbps, xbps, Void Linux, pkexec).
#
# Rust holds keys, not sentences.
# QML turns a key into a sentence.
# scripts/i18n-rust-keys.py reads `key()`.
# It keeps camelCase values.
# It resolves `pub const` constants.
# Paths, argv and polkit ids drop out.
#
# What is NOT read, and what happens then
# ---------------------------------------
# QML has no known gap.
# Every `i18nd*` call reaches the templlate.
# scripts/check-refs.py compares call sites.
# It prints `not extracted: file:line: msgid`.
# The Rust side only sees `key()`.
# Other key sources are missed.
# Put such files in TRUSTED_FILES.
#
# Never edits code; misses are reported.
#
# Requirements: xgettext, msgfmt, msguniq (Void `gettext`), python3.
# install.sh needs `msgfmt` from the same package.

set -eu

DOMAIN=kxbps
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
QML_DIR=$ROOT/kxbps-qt/qml
POT=$ROOT/po/$DOMAIN.pot
PL=$ROOT/po/pl.po
# pl.po is the reference catalog.
# check-coverage.py compares the pot.
WORK=$(mktemp -d "${TMPDIR:-/tmp}/kxbps-i18n.XXXXXX")
trap 'rm -rf "$WORK"' EXIT INT TERM

# Rust files whose `key()` returns i18n keys.
TRUSTED_FILES="
kxbps-core/src/probe.rs
kxbps-core/src/mirror_config/mod.rs
kxbps-core/src/mirror_apply/mod.rs
kxbps-core/src/store/mod.rs
kxbps-core/src/transaction/mod.rs
kxbps-qt/src/plan_backend.rs
kxbps-qt/src/job_backend.rs
kxbps-qt/src/mirror_backend.rs
kxbps-qt/src/mirror_backend/probe.rs
kxbps-qt/src/mirror_backend/system.rs
kxbps-qt/src/mirror_backend/repo.rs
kxbps-qt/src/xbps_snapshot.rs
kxbps-qt/src/xbps_plan.rs
"

write=no
extra_files=

while [ $# -gt 0 ]; do
    case $1 in
        --write) write=yes ;;
        --include)
            if [ $# -lt 2 ]; then
                echo "--include needs a file" >&2
                exit 2
            fi
            extra_files="$extra_files $2"
            shift
            ;;
        -h | --help)
            sed -n '2,50p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown argument: $1" >&2
            exit 2
            ;;
    esac
    shift
done

for tool in xgettext msgfmt msguniq python3; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "$tool not found: install gettext and python3" >&2
        exit 1
    fi
done

# --- 1. QML entries ---------------------------------------------------------

find "$QML_DIR" -name '*.qml' -print | LC_ALL=C sort >"$WORK/qml-files"
if [ ! -s "$WORK/qml-files" ]; then
    echo "no QML files under $QML_DIR" >&2
    exit 1
fi

# shellcheck disable=SC2046 # paths come from find and hold no whitespace
xgettext --language=JavaScript --from-code=UTF-8 \
    --keyword=i18nd:2 --keyword=i18ndc:2c,3 --keyword=i18ndp:2,3 \
    --package-name="$DOMAIN" --add-comments --no-wrap \
    --directory="$ROOT" \
    --output="$WORK/qml.pot" $(sed "s|^$ROOT/||" "$WORK/qml-files")

# --- 1b. C++ entries --------------------------------------------------------
#
# Tray menu is built in C++.
# It calls the same KI18n helpers.
# Without this, `--write` drops its labels.
# The tray falls back to English.

find "$ROOT/kxbps-qt/src" \( -name '*.h' -o -name '*.cpp' \) -print \
    | LC_ALL=C sort >"$WORK/cpp-files"
# shellcheck disable=SC2046 # paths come from find and hold no whitespace
xgettext --language=C++ --from-code=UTF-8 \
    --keyword=i18nd:2 --keyword=i18ndc:2c,3 --keyword=i18ndp:2,3 \
    --package-name="$DOMAIN" --add-comments --no-wrap \
    --directory="$ROOT" \
    --output="$WORK/cpp.pot" $(sed "s|^$ROOT/||" "$WORK/cpp-files")

# One template; msguniq merges duplicates later.
msgcat --no-wrap --output-file="$WORK/strings.pot" "$WORK/qml.pot" "$WORK/cpp.pot"
cat "$WORK/qml-files" "$WORK/cpp-files" >"$WORK/source-files"

# --- 2. Rust keys -----------------------------------------------------------

rust_files=
for file in $TRUSTED_FILES $extra_files; do
    if [ -f "$ROOT/$file" ]; then
        rust_files="$rust_files $ROOT/$file"
    else
        echo "warning: $file missing, its keys are not read" >&2
    fi
done
# shellcheck disable=SC2086 # the file list is expanded on purpose
python3 "$ROOT/scripts/i18n-rust-keys.py" $rust_files >"$WORK/rust-keys.txt"

# --- 3. Assemble and order --------------------------------------------------

python3 "$ROOT/scripts/assemble-pot.py" \
    "$WORK/strings.pot" "$WORK/rust-keys.txt" "$WORK/$DOMAIN.unsorted.pot"
# msguniq megres duplicate msgids.
# It has no stable sort.
# assemble-pot.py writes entries sorted.
msguniq --no-wrap --output-file="$WORK/$DOMAIN.pot" "$WORK/$DOMAIN.unsorted.pot"

# --- 4. Checks --------------------------------------------------------------

fail=0

if ! python3 "$ROOT/scripts/check-refs.py" "$WORK/$DOMAIN.pot" "$ROOT" "$WORK/source-files"; then
    fail=1
fi

if ! python3 "$ROOT/scripts/check-coverage.py" "$WORK/$DOMAIN.pot" "$PL"; then
    fail=1
fi

for file in "$ROOT"/po/*.po; do
    [ -f "$file" ] || continue
    if ! python3 "$ROOT/scripts/check-placeholders.py" "$file"; then
        fail=1
    fi
    if ! python3 "$ROOT/scripts/check-catalogs.py" "$WORK/$DOMAIN.pot" "$file"; then
        fail=1
    fi
done

# --- 5. Write ---------------------------------------------------------------

if [ "$write" = yes ]; then
    cp "$WORK/$DOMAIN.pot" "$POT"
    if [ -f "$PL" ]; then
        msgmerge --quiet --no-wrap --update --backup=none "$PL" "$POT"
    else
        msginit --quiet --no-wrap --input="$POT" --locale=pl --output-file="$PL"
    fi
    python3 "$ROOT/scripts/po-header.py" "$PL" "$ROOT"
    msgfmt --check --output=/dev/null "$PL"
    echo "wrote po/$DOMAIN.pot and merged po/pl.po"
fi

if [ "$fail" -ne 0 ]; then
    exit 1
fi
